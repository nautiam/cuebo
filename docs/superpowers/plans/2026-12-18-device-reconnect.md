# Kế hoạch 22: mất thiết bị âm thanh giữa show, cắm lại thì chạy tiếp

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Thiết bị của khe nào mất giữa show thì show vẫn chạy. Cắm lại đúng thiết bị đó thì Cuebo tự mở lại, không phải bấm gì và không phải cấu hình lại.

**Architecture:**
- **Luồng `cuebo-devices`** (module `device_watch`, xong ở T1a) đọc tên thiết bị mỗi giây. Nó chỉ chạy khi engine báo đang thiếu thiết bị, và báo `Found` vào hộp thư của engine. Luồng điều khiển chỉ mở thiết bị khi tên đang chờ có mặt.
- **Khe 1** có trạng thái riêng như khe 2/3. Mất thiết bị lúc đang phát thì transport chạy tiếp theo đồng hồ im lặng; cắm lại thì nhạc vào đúng chỗ với fade-in 5 ms (T2).
- **Khe 2/3 và LTC vào** dùng chung luồng dò, thay cho `devices.list()` mỗi giây trên luồng điều khiển.
- **Cài đặt** không bao giờ bị ghi vì mất thiết bị.

**Tech Stack:** Rust (`cuebo-engine`: cpal 0.18.2; vỏ Tauri `cuebo`), React 19 + TypeScript + Zustand + i18next, Vitest.

**Spec:**
- Đề xuất: `cuebo-kiro/plan22-reconnect-input.md` (W1, 18/12, ngoài repo). Người làm đọc mục 1–4.
- Chủ dự án duyệt cả 9 câu ở mục 6 theo mặc định ngày 18/12.
- Ghi chép điều phối và các ruling: `.superpowers/sdd/plan22/orchestrator-notes.md`.
- Câu M8 (System default khi lúc đầu không có thiết bị): `cuebo-kiro/plan22-t1a-report.md`.
- Mã đã có:
  - module dò: `feat/device-watch` 3beaf69 (T1a);
  - docs: `feat/reconnect-docs` 0360daf;
  - main e431a57 đã có `reopen_chosen` cho Chase (d9963c8) và `CHASE_DEVICE_RETRY` (e431a57).

## Global Constraints

Các quyết định đã duyệt (số câu theo mục 6 của đề xuất):
1. **Khe 1 mất lúc đang phát: transport chạy tiếp theo đồng hồ hệ thống (B).**
   - Timecode chạy tiếp: LTC khe 2/3 còn thiết bị, MTC, Art-Net. Cue và OSC cũng chạy tiếp. Chỉ nhạc khe 1 và LTC nằm trên chính thiết bị mất là im.
   - Trước khi có T2, cách tạm là A: dừng như hôm nay, và cắm lại thì tự gắn thiết bị.
2. **Cắm lại thì tự gắn lại**, cả khi đang dừng lẫn đang phát. Không có nút nào.
3. **Nhạc vào lại có fade-in 5 ms.** Đây chính là ramp sẵn có của `core` (`engine_rate / 200` mẫu, `restart_sound`), không thêm fade mới.
4. **System default theo thiết bị mặc định mới ngay, trên cả ba nền tảng.**
   - Windows: `StreamInvalidated` khi đang dùng mặc định thì mở lại ngay, không chờ nhịp dò.
   - Cũng mở lại ngay khi `StreamInvalidated` vì đổi tần số mẫu của thiết bị có tên.
5. **Nhịp dò:**
   - 1 s (`WATCH_EVERY`), trên luồng riêng, chỉ khi có khe thiếu thiết bị;
   - chỉ đọc tên và id, không gọi `supported_output_configs`.
6. **Khớp tên:**
   - khớp đúng tên trước;
   - sau đó tới cùng id dưới cùng tên gốc;
   - sau đó tới tên gốc khi chỉ có đúng một thiết bị mang tên đó;
   - có hai thì vẫn Not connected.
   - **Ruling in_use:** lượt khớp theo tên gốc không nhận thiết bị đang được khe khác dùng hay vừa được khớp. Module T1a đã làm và có test `a_twin_used_by_another_slot_is_not_taken`.
7. **LTC vào (timecode in) cũng tự mở lại** khi thiết bị trở lại.
8. **Không có thông báo "đã kết nối lại".** Câu báo lỗi tự mất, và mỗi lần đổi trạng thái được ghi một dòng vào log của app (stderr, như các `eprintln!` của vỏ hôm nay).
9. **Mở Cuebo khi thiết bị đã lưu chưa cắm:** khe 1 Not connected, chạy theo đồng hồ im lặng, cắm vào thì tự mở. Không tự chuyển sang thiết bị khác.

Ràng buộc chung:
- **Không đổi cài đặt:** `audio_output.device`, `routes` theo tên và `ltcSlots` giữ nguyên. Định tuyến được gửi lại khi tên khớp, như `install()` hôm nay.
- **Callback âm thanh:** không cấp phát, không khoá, không in log. Mọi việc mới chạy trên luồng điều khiển hay trên `cuebo-devices`.
- **Luồng điều khiển:** không gọi `devices.list()` theo nhịp nữa. `list()` chỉ còn cho Settings (Refresh) và cho lần mở do người dùng chọn.
- **Không thêm dependency, không thêm lệnh Tauri.** Số lệnh không đổi; chỉ status có thêm trường.
- **Test:**
  - mọi test bằng thiết bị giả (`Devices` + `DeviceNames` giả), không cần phần cứng;
  - test có ngủ thật thì biên ít nhất vài giây so với ngưỡng, vì máy hay chạy load trên 16;
  - test cũ của `tests/devices.rs`, `tests/multidevice.rs` và `tests/ltc_slots.rs` chạy nguyên văn, trừ những test ghi rõ ở T2 là đổi hành vi.
- **Comment, commit, kiểm tra:**
  - comment ít, ngắn, tiếng Anh, chỉ nói lý do;
  - commit tiếng Việt bằng `git commit -s`, không có dòng AI;
  - sáu lệnh kiểm tra của `CLAUDE.md`, chạy khi load dưới 16, `CARGO_BUILD_JOBS=4`, mỗi worktree một `CARGO_TARGET_DIR` riêng.
- **Máy thật** để cuối; danh sách ở mục 7 của đề xuất, đưa vào `docs/hardware-checklist.md`.

## Review Focus

1. **Không tự đổi thiết bị:**
   - Hai thiết bị trùng tên, hậu tố đổi sau khi cắm lại: nhận khi chỉ có một ứng viên; có hai thì không nhận.
   - Thiết bị đang dùng ở khe khác không bao giờ bị giao cho tên đang chờ.
   - Chọn thiết bị có tên thì không bao giờ rơi sang System default.
2. **Vị trí khi chạy tiếp (T2):**
   - Sau khi mất, vị trí đi tiếp theo đồng hồ hệ thống, không đứng chờ 2 s watchdog.
   - Khi cắm lại, nhạc vào đúng vị trí đang chạy (lệch dưới 20 ms), không tính thời gian mở thiết bị vào vị trí.
   - Chase vẫn chase suốt quá trình.
3. **Luồng điều khiển không bị chặn theo nhịp:**
   - Khe 2/3 mất lâu thì luồng điều khiển không còn liệt kê thiết bị mỗi giây.
   - Một thiết bị có tên mà không mở được thì chỉ thử lại mỗi giây một lần, không dồn.
4. **Không có gì chạy khi đủ thiết bị:** không thiếu khe nào thì `cuebo-devices` ngủ trên condvar và không đọc danh sách.
5. **Trạng thái và câu báo:**
   - Khe 1 hiện Not connected lúc mất và lúc mở app thiếu thiết bị.
   - Câu báo tự mất khi thiết bị về.
   - Log có đúng một dòng cho mỗi lần đổi trạng thái.
   - Cài đặt không đổi một byte.
6. **KH17, KH18, KH20 (T2):**
   - Track dài ở tần số khác được nạp lại mà không chặn luồng điều khiển.
   - Ba nguồn của KH18 vẫn khớp vị trí sau khi gắn lại.
   - Khe 2/3 theo đồng hồ mới mà không đóng stream của chính chúng (KH20).

---

## Phân công và thứ tự

| Task | Ai | Phụ thuộc | Nhánh | Rà |
|---|---|---|---|---|
| T1a Module dò `device_watch` | W1 | — | `feat/device-watch` | **xong**, 3beaf69 |
| T1a2 Cờ `default_output` trong module dò (câu M8) | W1 | T1a | `feat/device-watch` | 2 |
| T1b Nối module dò vào engine: khe 1, khe 2/3, System default, lúc khởi động | W2 | KH17 và KH18 vào main; T1a2 | `feat/reconnect-engine` | 2 |
| T1c LTC vào tự mở lại | W1 | T1b | `feat/reconnect-ltc-in` | 2 |
| T2 Khe 1 mất thì chạy tiếp (B) | W0 | KH20 vào main; T1b | `feat/reconnect-run-on` | 2 |
| T3a Vỏ: status khe 1, log | W1 | type của T1b (commit đầu) | `feat/reconnect-shell` | 2 |
| T3b Trang: dòng khe 1, câu báo thanh dưới, i18n | W2 | DTO dưới đây | `feat/reconnect-ui` | 2 |
| T4 Docs theo mã, bước 1 theo A, bước 2 theo B | Kiro | bước 1: T1b, T1c, T3b; bước 2: T2 | `feat/reconnect-docs` (đã có 0360daf) | 1 mỗi bước |
| Lượt cuối | điều phối chọn | tất cả | — | 1 |

**Làm trước được ngay (từ main e431a57):**
- T1a2: chỉ đụng `crates/engine/src/device_watch.rs` và test của nó, chưa nối engine.
- T3b: chỉ đụng trang. `musicSlot` là trường tuỳ chọn trong `port.ts`, và `MemoryAudio` mô phỏng nó.

**Chờ KH17 và KH18 vào main:** T1b, rồi T1c và T3a.
- T1b sửa `reopen`, `install`, `open_ltc` và `ltc_tick` trong `engine.rs`.
- KH17 (cache PCM, nạp lại theo tần số mới) và KH18 (nguồn khe phụ trong `install_track`) cũng sửa đúng các hàm đó.

**Chờ KH20 vào main:** T2.
- T2 bỏ `hold()` trên đường mất thiết bị, và cho khe 2/3 đổi đồng hồ mà không đóng stream.
- Phần sau dùng `FollowTap` và follower của KH20 (`feat/slot-follow`).
- Nếu KH20 T3 (mở khe đầy đủ trong engine) sửa `install()` cùng lúc, điều phối chọn gộp phần khe 2/3 của T2 vào KH20 T3.

**Nhánh tích hợp:** `feat/device-reconnect` (worktree `cuebo-kiro/p22-int`), cắt từ main sau khi KH17 và KH18 vào. Các nhánh trên gộp vào đó bằng `--no-ff --signoff`.

**Review:** code thường, rà từng task 2 lượt; docs 1 lượt. Đã rà từng task thì lượt toàn nhánh cuối là 1 lượt. Re-review chỉ xem diff vừa sửa.

---

## DTO và API chốt (để T3a, T3b làm song song với T1b)

**Lõi (`cuebo_engine`):**

```rust
// device_watch (T1a, plus T1a2)
pub struct Wanted {
    pub outputs: Vec<String>,
    pub inputs: Vec<String>,
    pub outputs_in_use: Vec<String>,
    pub inputs_in_use: Vec<String>,
    /// T1a2: slot 1 is on System default and has no device.
    pub default_output: bool,
}
pub enum Kind { Output, Input, DefaultOutput } // T1a2 adds DefaultOutput; wanted and device are "" for it

// engine (T1b)
pub trait Devices: DeviceNames + Send + Sync { /* list, open, open_ltc as today */ }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MusicSlotState {
    #[default]
    Running,      // on the chosen device (or on System default's device)
    NotConnected, // the chosen device is not listed; Cuebo waits for it
    Failed,       // listed but would not open; tried again every second
    NoDevice,     // System default and the system has no output device
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MusicSlotStatus {
    pub state: MusicSlotState,
    /// The name Cuebo waits for; None is System default.
    pub wanted: Option<String>,
    pub last_channels: Option<u16>,
}
// EngineStatus.music_slot: MusicSlotStatus
```

- `EngineStatus.device` (thiết bị đang mở) và `problem` giữ nguyên nghĩa. `problem` vẫn là `DeviceLost` hay `DeviceOpen` để thanh dưới có lý do khi rê chuột.
- `Health` thêm cách báo `StreamInvalidated` riêng: `Health::invalidate(why)`, đọc bằng `Health::invalidated()`. `device.rs` đổi lỗi đó sang hàm mới thay vì `lose`. Engine mở lại ngay thiết bị đã chọn, không chờ nhịp dò.
- `TimecodeSource` (T1c) thêm hai hàm có mặc định. Nguồn LTC của `inputs/ltc.rs` cài cả hai; MTC và Art-Net giữ mặc định.

  ```rust
  /// The input device it reads, for a source that can lose one.
  fn input_device(&self) -> Option<String> { None }
  /// Opens its device again, under the name it is listed as now; false if it still will not open.
  fn reopen(&mut self, _device: &str) -> bool { false }
  ```

**Trạng thái gửi trang** (`StatusPayload.musicSlot`, camelCase):

```ts
musicSlot?: {
  state: "running" | "notConnected" | "failed" | "noDevice";
  wanted: string | null;      // null = System default
  lastChannels: number | null;
};
```

Engine cũ không có trường này, nên trang coi thiếu là `running`.

**Câu báo (T3b, en; bản vi theo cùng khoá):**
- Audio Settings, dòng dưới ô chọn thiết bị khe 1:
  - `notConnected`: "Not connected · waiting for {{name}}" (System default không chờ theo tên: không có thiết bị thì là `noDevice`);
  - `failed`: "Could not open the device · Cuebo tries again every second";
  - `noDevice`: "No audio device · Cuebo opens one when it is plugged in".
- Thanh dưới, cả trong Show Mode, chọn theo transport:
  - đang phát: "Audio device disconnected: music is silent, timecode runs on";
  - đang dừng: "Audio device disconnected: press Play once it is back" (cách A gắn lại thiết bị nhưng không tự phát; đến T2 thì xem lại câu này).
  Trước T2 thì mất thiết bị là dừng, nên chỉ thấy câu thứ hai. Trang không cần biết T2 đã vào hay chưa.

---

### Task 1a2: cờ System default trong module dò (W1)

**Files:** `crates/engine/src/device_watch.rs`, `crates/engine/tests/device_watch.rs`.

**Interfaces:** `Wanted.default_output`, `Kind::DefaultOutput` (theo DTO). `DeviceNames` thêm `fn default_output(&self) -> Option<String>`; `CpalNames` gọi `default_output_device()`, hàm này không mở thiết bị.

**Quy tắc:**
- **Windows, macOS:** báo khi `default_output()` trả Some.
- **ALSA:** `default_output()` luôn có `default`, nên dùng `cfg(target_os = "linux")` ở `CpalNames` để trả None, và báo khi danh sách tên thiết bị ra khác lần nhìn trước. Lần nhìn đầu chỉ ghi nhớ danh sách.
- Báo một lần rồi tắt cờ, như một tên đã tìm thấy. Engine bật lại bằng `want` nếu mở không được.

- [ ] **Step 1:** test viết trước, mong FAIL:
  - host giả không có thiết bị và cờ bật, rồi thêm một thiết bị: báo đúng một `DefaultOutput`;
  - host giả kiểu ALSA có `default` mà danh sách trống: không báo cho tới khi danh sách đổi;
  - cờ tắt và không có tên nào được chờ: không đọc danh sách (đếm lần gọi `outputs()`).
- [ ] **Step 2:** cài, test PASS; sáu lệnh kiểm tra.
- [ ] **Step 3:** commit `feat(engine): luồng dò báo khi System default có thiết bị (kế hoạch 22 T1a2)`.

### Task 1b: nối module dò vào engine (W2)

**Files:**
- `crates/engine/src/engine.rs`: `Message::DeviceFound`, `Health`, `reopen`, `install`, `open_ltc`, `ltc_tick`, `tick`, `status`;
- `crates/engine/src/device.rs`: `Cpal` cài `DeviceNames` qua `CpalNames`, và `StreamInvalidated` gọi `health.invalidate`;
- `crates/engine/src/lib.rs`: xuất `MusicSlotState`, `MusicSlotStatus`;
- `crates/engine/tests/devices.rs`, `crates/engine/tests/multidevice.rs`, `crates/engine/tests/ltc_slots.rs`.

**Quy tắc:**
- `Engine` sở hữu một `DeviceWatch`. Callback `found` gửi `Message::DeviceFound(Found)` vào hộp thư; đóng engine thì Drop dừng luồng.
- Sau mỗi lần trạng thái khe đổi, engine gọi `want()` với:
  - tên đang chờ của khe 1 khi `NotConnected` hay `Failed`;
  - tên đang chờ của khe 2/3 khi `Lost` hay `Failed`;
  - `outputs_in_use` là tên đang mở ở các khe khác;
  - `default_output` khi khe 1 ở System default và `NoDevice`.
  Tên `Failed` vẫn nằm trong `outputs`: luồng dò thấy nó mỗi nhịp, nên engine thử lại mỗi giây một lần.
- **Khe 1 mất** (`device_gone`), trong T1b vẫn đi đường hôm nay: `reopen(None)` rồi dừng. Khe 1 vào `NotConnected` nếu tên không còn trong danh sách, ngược lại vào `Failed`. Lần kiểm này dùng `DeviceNames::outputs()`, không dùng `list()`.
- **Nhận `Found` cho khe 1:**
  - đang dừng: `reopen(Some(chosen))`, lấy tên thiết bị đã khớp (có thể khác hậu tố);
  - đang phát trên đồng hồ im lặng, tức Chase hoặc Play khi thiếu thiết bị: giữ tin lại và mở khi transport dừng. T2 bỏ giới hạn này.
- **Khe 2/3:** `open_ltc` bỏ tham số `listed` và không gọi `devices.list()` nữa.
  - Mở ngay theo tên. Lỗi "no output device is named" thì `Lost`; lỗi khác thì `Failed`.
  - `ltc_retry_at` và `LTC_RETRY` được thay bằng `Found`.
- **StreamInvalidated** (`health.invalidated()`): mở lại ngay thiết bị đã chọn, cả khi đang dùng System default. Mở không được thì về đường mất ở trên.
- **Lúc khởi động** mà thiết bị đã chọn không có: `NotConnected`, hoặc `NoDevice` với System default; chạy theo đồng hồ im lặng (câu 9).
- **Không đổi:** `reopen_chosen` và `CHASE_DEVICE_RETRY` của main vẫn giữ cho lần Play tay hay chase đầu tiên.

- [ ] **Step 1:** test viết trước, mong FAIL:
  - `a_lost_device_comes_back_by_itself_when_stopped`: mất, rồi tên trở lại trong `DeviceNames` giả. Trong 3 s thì `status.device` có tên, `music_slot.state == Running` và `opens == 2`.
  - `starting_without_the_device_says_not_connected_and_opens_it_when_plugged`.
  - `system_default_with_no_device_opens_the_first_one_plugged`.
  - `a_device_listed_that_will_not_open_is_tried_once_a_second`: `opens` sau 2,5 s nằm trong 2..=4, state `Failed`.
  - `a_lost_ltc_slot_does_not_list_devices_every_second`: đếm `list()` của `Devices` giả trong 3 s khe 2 mất; nhiều nhất 1 lần.
  - `nothing_is_read_while_every_device_is_there`: đếm `outputs()` trong 2,5 s; bằng 0.
  - `a_twin_used_by_slot_2_is_not_given_to_slot_1`.
  - `stream_invalidated_opens_again_without_waiting`: `opens == 2` trong 300 ms.
  - `found_while_playing_on_silence_waits_until_stopped` (tạm, T2 đổi).
- [ ] **Step 2:** cài, test PASS; test cũ của `devices.rs`, `multidevice.rs` và `ltc_slots.rs` chạy nguyên văn.
- [ ] **Step 3:** sáu lệnh kiểm tra.
- [ ] **Step 4:** commit `feat(engine): tự mở lại thiết bị khi nó trở lại (kế hoạch 22 T1b)`. Commit đầu của nhánh chỉ thêm `MusicSlotState` và `MusicSlotStatus` để T3a bắt đầu.

### Task 1c: LTC vào tự mở lại (W1)

**Files:** `crates/engine/src/chase.rs` (`TimecodeSource`), `crates/engine/src/inputs/ltc.rs`, `crates/engine/src/engine.rs` (`chase_tick`, `want`), `crates/engine/tests/chase.rs` hay một test mới cạnh nó.

**Quy tắc:**
- Nguồn báo `InputProblem::InputDevice` và có `input_device()` thì tên đó vào `Wanted.inputs`.
- `Found { kind: Input }` thì engine gọi `source.reopen(&found.device)` trên luồng điều khiển.
  - Tên đã khớp có thể khác hậu tố, như LTC ra (`open_ltc_as`). Nguồn mở theo tên đó và giữ tên mới khi mở được.
  - Được: problem về None, Chase nghe tiếp.
  - Không được: `want` lại, nên thử lại ở nhịp sau.
- Nguồn LTC giữ tên thiết bị và kênh để mở lại chính nó. Vỏ không phải mở lại.
- Điều phối duyệt đổi chữ ký (18/12): `reopen(&mut self, device: &str)` thay cho `reopen(&mut self)`.

- [ ] **Step 1:** test viết trước, mong FAIL: nguồn giả mất thiết bị, rồi tên trở lại trong `DeviceNames` giả. `reopen` được gọi đúng một lần; `timecode_in.problem` về None. Thêm: LTC vào dùng "USB Audio #2", watch báo Found với device "USB Audio"; `reopen` được gọi một lần với "USB Audio", problem về None, `input_device()` trả "USB Audio".
- [ ] **Step 2:** cài; sáu lệnh kiểm tra.
- [ ] **Step 3:** commit `feat(engine): LTC vào tự mở lại khi thiết bị trở lại (kế hoạch 22 T1c)`.

### Task 2: khe 1 mất thì chạy tiếp (W0)

> Sau KH20, phần đổi của task này nằm ở `2026-12-18-device-reconnect-t2.md`, và thắng chỗ nào khác dưới đây.

**Files:** `crates/engine/src/engine.rs` (`tick`, `reopen`, `install`, `hold`), phần khe 2/3 của KH20 (`FollowTap`, follower), `crates/engine/tests/devices.rs`, `crates/engine/tests/multidevice.rs`.

**Quy tắc:**
- **Mất → im lặng mà không dừng:**
  - không gọi `hold()`;
  - lấy vị trí từ time map tại `Instant::now()`, vì smoother đã ngoại suy qua khoảng watchdog;
  - dựng đồng hồ im lặng rồi `install` tại vị trí đó, kèm Play nếu đang phát.
- **Im lặng → thiết bị mà không dừng:**
  - mở stream thiết bị trước;
  - đọc vị trí của đồng hồ im lặng ngay sau khi mở xong;
  - rồi mới `install` cùng Play. Fade-in là ramp của `core`.
- **Khe 2/3** đổi nguồn theo sang đồng hồ mới, không đóng stream của chính chúng. Hôm nay `install()` đặt `out = None` cho mọi khe; T2 bỏ việc đó khi khe vẫn sống.
- **Chase:** vẫn ở Driver::Chase suốt quá trình; `Found` lúc đang chase thì gắn lại ngay.
- **Track dài (KH17):** nạp lại theo tần số mới không chặn luồng điều khiển. Nhạc vào khi phần nạp xong, timecode thì không chờ.
- **Khe phụ (KH18):** ba nguồn seek cùng vị trí sau khi gắn lại.
- **Độ trễ chung D (KH20):** tính lại khi khe 1 đổi thiết bị hay về đồng hồ im lặng.
- Test T1b `found_while_playing_on_silence_waits_until_stopped` đổi thành `found_while_playing_reattaches_at_once`.

- [ ] **Step 1:** test viết trước, mong FAIL:
  - `slot_1_lost_while_playing_runs_on`: 1,5 s sau khi mất, vẫn Playing và vị trí đi thêm 1,5 s (±100 ms);
  - `slot_1_back_while_playing_comes_in_where_the_playhead_is`: lệch dưới 20 ms so với vị trí ngoại suy; khối đầu bắt đầu từ mức 0;
  - `mtc_and_artnet_run_on_while_slot_1_is_lost`: số khung gửi đi tăng đều;
  - `an_ltc_slot_is_not_reopened_when_slot_1_changes_clock`: `opens` của thiết bị khe 2 không đổi;
  - `a_chase_runs_on_and_reattaches`;
  - `lost_by_the_watchdog_does_not_stand_still_for_2_s`;
  - KH17: track dài ở 44,1 kHz gắn lại, luồng điều khiển không bị chặn quá 50 ms;
  - KH18: ba nguồn khớp vị trí sau khi gắn lại.
- [ ] **Step 2:** cài; sáu lệnh kiểm tra.
- [ ] **Step 3:** commit `feat(engine): khe 1 mất thì transport chạy tiếp theo đồng hồ hệ thống (kế hoạch 22 T2)`.

### Task 3a: vỏ (W1)

**Files:** `app/src-tauri/src/audio.rs` (`StatusPayload`, `status_payload`, chỗ nhận `EngineEvent::Status`), test trong cùng file.

**Quy tắc:**
- `StatusPayload.music_slot` theo DTO.
- Ghi một dòng `eprintln!` mỗi lần `music_slot.state` hay trạng thái một khe 2/3 đổi, kèm tên thiết bị. Không ghi khi trạng thái không đổi.
  - Ví dụ: "Cuebo: audio device X is not connected", "Cuebo: audio device X is back".
  - Phần chọn dòng log là hàm thuần `device_log(before, after) -> Option<String>`, để test được.
- Không ghi cài đặt, không gọi `set_device` vì mất thiết bị.

- [ ] **Step 1:** test viết trước, mong FAIL:
  - `status_carries_the_music_slot`, cả bốn state;
  - `device_log` cho mất, về, và không đổi (None);
  - mất thiết bị không làm `apply` gọi `set_device` (đếm trên `FakeEngine`).
- [ ] **Step 2:** sáu lệnh kiểm tra.
- [ ] **Step 3:** commit `feat(shell): trạng thái khe 1 và log khi thiết bị mất hay trở lại (kế hoạch 22 T3a)`.

### Task 3b: trang (W2)

**Files:** `app/src/backend/port.ts`, `app/src/backend/memory.ts`, `app/src/panels/AudioSettings.tsx`, `app/src/panels/TransportBar.tsx` (`EngineNotice`), `app/src/i18n/en.json`, `app/src/i18n/vi.json`, test cạnh từng file.

**Quy tắc:**
- `musicSlot` tuỳ chọn trong `EngineStatus`; thiếu là `running`.
- Dòng khe 1 trong Audio Settings và câu thanh dưới theo DTO.
- Ô chọn vẫn giữ tên cũ kèm "(not connected)" như hôm nay.
- Câu báo hiện cả trong Show Mode và tự mất khi về `running`.
- `MemoryAudio` có cách đặt `musicSlot` cho test.

- [ ] **Step 1:** test viết trước, mong FAIL:
  - dòng khe 1 cho bốn state và cho System default;
  - thanh dưới: đang phát hay đang dừng, cả Show Mode, mất khi `running`;
  - thiếu `musicSlot` thì không có câu báo;
  - i18n đủ khoá en/vi.
- [ ] **Step 2:** sáu lệnh kiểm tra.
- [ ] **Step 3:** commit `feat(ui): khe 1 hiện Not connected và câu báo khi thiết bị mất (kế hoạch 22 T3b)`.

### Task 4: docs theo mã (Kiro)

**Files:** các file của 0360daf (`CHANGELOG.md`, `docs/architecture.md`, `docs/hardware-checklist.md`, `docs/known-differences.md`, `docs/parity/vo-ung-dung.md`, `docs/user-guide.md`, `docs/vi/huong-dan-su-dung.md`).

- Bỏ "(not yet in the code)" và các dấu `<!-- KH22 -->` khi phần đó đã vào nhánh tích hợp.
- Chữ câu báo khớp i18n của T3b.
- M8: System default lúc mở app không có thiết bị.
- Mục `<!-- T4 -->` "Cuebo tries again every second" khớp hành vi `Failed` của T1b.
- `hardware-checklist`: mục 7 của đề xuất, cùng "Windows: System default rồi cắm tai nghe" và "đổi tần số lúc đang phát".
- [ ] Commit `docs: mất và cắm lại thiết bị theo mã (kế hoạch 22 T4)`.

### Lượt cuối

Gộp main hai lần (câu 2 đã chốt):
- **Lần 1, cách A:** T1a2, T1b, T1c, T3a, T3b và bước 1 của T4. Rà toàn nhánh `feat/device-reconnect` một lượt, chú ý Review Focus 1, 3, 4, 5. Ghi vào `cuebo-kiro/review-plan22-a.md`.
- **Lần 2, cách B:** T2 và bước 2 của T4, trên nhánh mới cắt từ main. Rà một lượt, chú ý Review Focus 2 và 6, xem kỹ đường chạy tiếp khi mất thiết bị. Ghi vào `cuebo-kiro/review-plan22-final.md`.

Mỗi lần: chạy sáu lệnh trên nhánh tích hợp, rồi gộp main bằng `git merge --no-ff --signoff`.

---

## Đã chốt

Điều phối chốt ngày 18/12:
1. **Status khe 1 là trường riêng `musicSlot`,** không mở rộng `problem`. Hai thứ khác nghĩa, và trang đọc trường riêng dễ hơn.
2. **Gộp main trước T2.** Cách tạm A (dừng khi mất, cắm lại thì tự gắn) đã tốt hơn hôm nay, và chưa có bản phát hành nào trước T2. T4 tách hai bước: bước 1 viết docs theo A, bước 2 viết theo B sau khi có T2.
3. **W2 làm T1b.** W0 còn KH18 T2, lõi KH20 và KH22 T2.
4. **T2 rà 2 lượt,** theo bảng của `CLAUDE.md` (code thường). Lượt rà cuối của KH22 xem kỹ đường chạy tiếp khi mất thiết bị.
