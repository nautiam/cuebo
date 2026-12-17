# Kế hoạch 12: nhiều thiết bị âm thanh cùng lúc (LTC trên thiết bị khác)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ngoài thiết bị phát nhạc, Cuebo mở thêm tối đa hai thiết bị âm thanh để phát LTC. LTC trên các thiết bị đó vẫn khớp khung với nhạc mà khán giả nghe, dù đồng hồ các thiết bị trôi nhau.

**Architecture:**
- **Khe 1** là thiết bị nhạc và làm đồng hồ chuẩn, như hôm nay. **Khe 2 và 3** mỗi khe chạy một `LtcRenderer` trong callback của chính thiết bị đó.
- Mỗi callback đọc `TimeMap` của khe 1 (không khóa), giữ `Smoother` cho đồng hồ của mình, rồi đổi "mẫu này tới tai lúc nào" thành vị trí nhạc. Sau đó nó gọi `render_ltc`, vốn là hàm thuần theo vị trí.
- Khi lệch từ một mẫu trở lên, renderer trượt nguyên mẫu (phương án A của đề xuất). Không resample, không đổi tốc độ nhạc.
- MTC, Art-Net và Chase vẫn bám khe 1, không đổi.

**Tech Stack:** Rust (`engine`: cpal 0.18; vỏ Tauri `cuebo`), React 19 + TypeScript + Zustand + i18next, Vitest.

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md` mục 9, giai đoạn 3 ("nhiều thiết bị âm thanh cùng lúc"). Đề xuất có phân tích code hiện tại, các phương án và cách kiểm thử: `cuebo-kiro/plan12-multidevice-input.md` (Kiro, ngoài repo); người làm đọc mục 1, 3 và 4 của đề xuất. Tài liệu CuePoints đọc ngày 17/12: trang `docs/audio-output` và `docs/timecode`.

## Global Constraints

Chủ dự án duyệt 17 mặc định của đề xuất ngày 17/12. Sau khi đọc tài liệu CuePoints, điều phối chỉnh một điểm (ruling, đã ghi sổ):
- **Theo CuePoints: tối đa 3 khe thiết bị.** Mỗi khe có thiết bị riêng, bảng kênh riêng và một nút bật/tắt. CuePoints cho mỗi kênh chọn Mute, nhạc trái, nhạc phải, nhạc mono hay LTC.
- **Trong kế hoạch này, nhạc chỉ phát ở khe 1** (mặc định câu 1). Bảng kênh của khe 2 và 3 chỉ có `Mute` và `LTC` (câu 11). Nhạc trên khe 2 và 3 để kế hoạch sau, vì nhạc trượt mẫu sẽ nghe ra tiếng; ghi vào known-differences.

Các mặc định đã duyệt:
- Đồng hồ chuẩn là khe 1 (thiết bị nhạc).
- Dung sai: cạnh khung LTC trên khe 2 và 3 nằm trong **±1 ms** quanh cạnh khung của nhạc ở tai người nghe, p99 trong 30 phút, hai đồng hồ lệch ±200 ppm.
- Mỗi khe 2 và 3 có `LTC delay (ms)` −250..250, mặc định 0, để bù độ trễ mà cpal báo sai.
- **Mất thiết bị:**
  - mất khe 1: tạm dừng như hôm nay, LTC các khe khác dừng theo;
  - mất khe 2 hay 3: nhạc vẫn phát, thanh dưới báo đỏ "LTC device disconnected" (cả trong Show Mode);
  - cắm lại cùng thiết bị thì tự mở lại, LTC tiếp đúng khung của vị trí đang phát;
  - không bao giờ tự chọn thiết bị khác thay.
- **Lưu:** trong cài đặt của máy (`settings.json`), không trong dự án; lược đồ dự án không đổi.
- **Show Mode:** đổi hay tắt khe 2 và 3 vẫn cho phép, có hỏi xác nhận khi đang phát, không dừng nhạc. Đổi khe 1 thì tạm dừng như hôm nay.
- **Thiết bị trùng:** khe 2 hay 3 chọn đúng thiết bị của khe 1 thì không mở luồng mới; khe đó bị bỏ qua và Settings báo "Same device as slot 1: set LTC on its channels".
- Tốc độ mẫu các khe được khác nhau; LTC tạo ở tốc độ của khe đó.
- MTC và Art-Net không đổi.
- Tài liệu "cách tạm" bằng thiết bị tổng hợp (macOS Aggregate Device, PipeWire combine) được viết ngay ở T0, ghi rõ chưa thử máy thật.
- ASIO ngoài phạm vi.
- Đo trên máy thật để cuối, ghi vào hardware-checklist.

**Nhãn theo CuePoints:**
- trạng thái khe: "Connected · N output channels", "Not connected · last seen with N channels", "No device";
- mục Settings tên "Audio Output";
- khe mất thiết bị vẫn giữ bảng kênh.

Ràng buộc chung:
- **Chế độ một thiết bị (khe 2 và 3 tắt) không đổi một bit.** Mọi test cũ của `core.rs`, `engine.rs`, `outputs/*` chạy nguyên văn.
- Callback của `LtcRenderer` không cấp phát, không khóa, không in log.
- Không thêm dependency.
- Comment ít, ngắn, tiếng Anh, chỉ nói lý do. Commit tiếng Việt, `git commit -s`, không dòng AI. Kiro không chạy cargo.
- Máy đang tải: chạy các bước nặng khi load dưới 16; vitest `--maxWorkers=6`.

## Review Focus

1. **Trôi dài:** LTC khe 2 khớp nhạc sau 1 giờ và 3 giờ ảo ở ±200 ppm, mọi cặp 44,1/48 kHz, mọi frame rate (24, 25, 29.97 DF, 30). Test ở T1 và T2.
2. **Dừng, tua, chuyển track tự động, Chase nhảy:**
   - không khung trùng, không mất khung;
   - không LTC sai khung;
   - LTC không vượt điểm dừng quá nửa khung.
   Test ở T2.
3. **Callback và tắt máy:** callback khe 2 và 3 không cấp phát, không khóa; tắt Cuebo khi đang phát thì mọi luồng thoát sạch. Test ở T3.
4. **Mất và cắm lại từng khe:** không chuyển sang thiết bị khác; mất khe 2 không dừng nhạc; trạng thái và thanh dưới đúng. Test ở T3 (lõi), T6 (giao diện).
5. **Cài đặt cũ và hỏng:** file cài đặt cũ (chỉ có `device`) mở đúng như hôm nay; khe hỏng về mặc định riêng nó; tên thiết bị trùng khe 1. Test ở T4.

---

## Phân công và thứ tự

| Task | Ai | Phụ thuộc | Nhánh |
|---|---|---|---|
| T0 Tài liệu cách tạm (thiết bị tổng hợp) | Kiro | — | `feat/multidevice-docs0` |
| T1 Spike và hạ tầng: `FakeClock` lệch ppm, thiết bị null, đo phương án A | W0 | sau kế hoạch 11 T3 | `feat/multidevice-spike` |
| T2 `LtcRenderer` | W0 | T1 | `feat/multidevice-ltc` |
| T3 Vòng đời nhiều khe trong `Engine` | W0 | T2 | `feat/multidevice-engine` |
| T4 Vỏ: cài đặt, apply, trạng thái | W1 | T3 (API trong kế hoạch) | `feat/multidevice-shell` |
| T5 Cổng TS và mô hình cài đặt | Kiro | DTO dưới đây | `feat/multidevice-port` |
| T6 Giao diện Settings › Audio Output, thanh dưới | Kiro | T5 | `feat/multidevice-ui` |
| T7 Docs, CHANGELOG | Kiro | sửa chữ sau T6 | `feat/multidevice-docs` |
| Lượt cuối | W0 | tất cả | — |

Nhánh tích hợp: `feat/multidevice` (worktree `cuebo-kiro/p12-int`), cắt từ `feat/osc` (đã có kế hoạch 9 và 10). Kế hoạch 11 T3 và T4b sửa `engine.rs` và `audio.rs`, nên gộp `feat/osc` vào trước khi bắt đầu T1 và T4.

Review: code thường. Điều phối rà từng task; lượt toàn nhánh cuối là một lượt.

---

## DTO và API chốt (để T4, T5, T6 làm song song)

**Lõi (`cuebo_engine`):**

```rust
pub const MAX_LTC_SLOTS: usize = 2; // slots 2 and 3
pub struct LtcSlot { pub device: String, pub routes: Vec<ChannelSource>, pub delay_ms: i32 }
impl Engine {
    pub fn set_ltc_slots(&self, slots: Vec<Option<LtcSlot>>); // index 0 = slot 2; None = off
    pub fn set_ltc_slots_with(&self, /* fake Devices for tests */);
}
// EngineStatus.ltc_slots: Vec<LtcSlotStatus { state: Off | Running | Lost | Failed | SameAsMusic,
//     device: Option<OpenDevice>, last_channels: Option<u16> }>
```

**Cài đặt** (`settings.json`, khóa `audioOutput`; trường cũ giữ nguyên):

```json
{ "device": null, "routes": {}, "volumeDb": 0,
  "ltcSlots": [ { "enabled": false, "device": null, "delayMs": 0 },
                { "enabled": false, "device": null, "delayMs": 0 } ] }
```

- `ltcSlots` luôn có đúng 2 phần tử sau khi đọc: thiếu thì thêm, thừa thì cắt.
- Bảng kênh của khe 2 và 3 lưu chung trong `routes[tên thiết bị]`. Nguồn khác `Mute` hay `Ltc` bị đổi thành `Mute` khi áp cho khe 2 và 3.
- `delayMs` ngoài −250..250 thì về 0.

**Trạng thái gửi giao diện:** `ltcSlots: [{ state: "off" | "running" | "lost" | "failed" | "sameAsMusic", device: { name, channels, sampleRate } | null, lastChannels: number | null }]`.

---

### Task 0: Tài liệu cách tạm (Kiro)

**Files:** `docs/user-guide.md`, `docs/vi/huong-dan-su-dung.md`, `docs/known-differences.md`, `docs/parity/vo-ung-dung.md`, `docs/hardware-checklist.md`.

- Mục "Two audio interfaces today" nói về:
  - macOS Aggregate Device: Audio MIDI Setup, bật Drift Correction cho thiết bị không phải đồng hồ chính; thứ tự các thiết bị quyết số kênh;
  - PipeWire combine-sink;
  - trên Windows chưa có cách tạm;
  - Cuebo thấy thiết bị tổng hợp như một thiết bị nhiều kênh.
  Ghi rõ "not tried on real hardware yet".
- known-differences:
  - nhạc chỉ phát ở khe 1;
  - không có ASIO;
  - LTC có thể vượt điểm dừng tối đa nửa khung.
- hardware-checklist: thêm danh sách thử máy thật ở mục 4 của đề xuất.
- [ ] Commit `docs: cách tạm dùng hai thiết bị âm thanh qua thiết bị tổng hợp`.

### Task 1: Spike và hạ tầng (W0)

**Files:** `crates/engine/src/{timemap,silent,device}.rs` (chỉ thêm điểm nối cho test), `crates/engine/tests/multidevice.rs` (mới).

- `FakeClock { ppm: f64, latency: Duration, block: usize, jitter: Duration }` chạy renderer theo thời gian ảo, không ngủ thật.
- `NullDevice` ghi mẫu ra mảng. `LtcDecoder` (crate `timecode`) đọc lại và so cạnh khung với `nanos_at` của khe 1.
- Dựng một `LtcRenderer` thử theo phương án A, rồi đo lỗi p99 và lỗi lớn nhất ở 0, ±100, ±200 ppm trong 30 phút ảo, 44,1 và 48 kHz, 4 frame rate.
- **Chốt:** đạt ±1 ms p99 thì đi tiếp A; không đạt thì báo điều phối kèm số đo trước khi làm phương án B (luồng cầu).
- [ ] **Step 1:** test hồi quy: chế độ một thiết bị cho đúng các vector LTC hiện có. Expected: PASS ngay (khóa trạng thái cũ).
- [ ] **Step 2:** test đo trôi. Expected: FAIL (chưa có renderer), rồi PASS với spike.
- [ ] **Step 3:** ghi số đo vào `cuebo-kiro/p12-t1-report.md`. Commit `test(engine): đồng hồ giả lệch ppm và đo LTC trên thiết bị thứ hai`.

### Task 2: `LtcRenderer` (W0)

**Files:** `crates/engine/src/ltc_out.rs` (mới), `core.rs`, `timemap.rs`, `crates/engine/tests/multidevice.rs`.

**Quy tắc:**
- Hàng đợi lệnh riêng mang frame rate, offset, gain (Mute LTC và mức LTC hiện có), routing, `loads` và `generation`.
- `generation` đổi (tua, nạp track) thì bắt đầu lại ở cạnh khung kế của vị trí mới, như `ltc_from`.
- Chuyển track tự động đổi rate và offset đúng tại mẫu chuyển, dùng `loads` như `Feed`.
- Không vẽ vượt vị trí dừng mà khe 1 đã công bố.
- Chase nhảy thì xử lý như tua.
- `delay_ms` dời thời điểm nghe.
- [ ] **Step 1:** test viết trước theo Review Focus 1 và 2:
  - 1 giờ và 3 giờ ở ±200 ppm;
  - dừng giữa khung;
  - tua tới và lùi;
  - chuyển track sang rate khác;
  - Chase nhảy 3 khung;
  - delay ±20 ms;
  - Mute LTC.
  Expected: FAIL.
- [ ] **Step 2–4:** sáu kiểm tra. Expected: exit 0.
- [ ] **Step 5:** Commit `feat(engine): LTC trên thiết bị âm thanh thứ hai, bám đồng hồ thiết bị nhạc`.

### Task 3: Vòng đời nhiều khe (W0)

**Files:** `crates/engine/src/{engine,device,lib}.rs`, `crates/engine/tests/multidevice.rs`.

- `set_ltc_slots` theo API chốt. Mỗi khe có `Opened`, `Health` và watchdog riêng (`DEVICE_SILENCE` 2 s).
- Mất khe 2 hay 3 thì `Lost`, giữ `last_channels`, và thử mở lại mỗi giây theo đúng tên thiết bị. Nhạc không bị `hold()`.
- Khe trùng thiết bị khe 1 thì `SameAsMusic`, không mở luồng.
- Đổi thiết bị khe 1 thì các khe khác bám lại `TimeMap` mới.
- `Engine` drop thì đóng mọi luồng.
- [ ] **Step 1:** test viết trước:
  - mất rồi có lại khe 2 khi đang phát, nhạc không dừng và LTC đúng khung sau khi có lại;
  - mất khe 1 thì LTC khe 2 dừng;
  - `SameAsMusic`;
  - đổi khe 2 khi đang phát;
  - tắt Engine khi đang phát;
  - không cấp phát trong callback (đếm bằng allocator đếm trong test, nếu crate đã có cách; không thì kiểm bằng rà code và ghi vào báo cáo).
  Expected: FAIL.
- [ ] **Step 2–4:** sáu kiểm tra.
- [ ] **Step 5:** Commit `feat(engine): mở, mất và mở lại thiết bị LTC thứ hai và thứ ba`.

### Task 4: Vỏ (W1)

**Files:** `app/src-tauri/src/{settings,audio}.rs`, `fixtures/settings-default.json`.

- Đọc và ghi `audioOutput.ltcSlots` theo DTO; file cũ thì có 2 khe tắt.
- `apply()` chỉ gọi `set_ltc_slots` khi phần `ltcSlots`, hay routing của thiết bị trong khe, thay đổi; không gọi `set_device`.
- Dịch `EngineStatus.ltc_slots` sang payload.
- [ ] **Step 1:** test:
  - khứ hồi;
  - file cũ;
  - khe hỏng về mặc định riêng khe đó;
  - `delayMs` 300 về 0;
  - routing khe 2 có `Left` thì áp thành `Mute`;
  - `apply` với `FakeEngine` không đụng thiết bị nhạc;
  - dịch trạng thái.
- [ ] **Step 2–4:** sáu kiểm tra.
- [ ] **Step 5:** Commit `feat(app): cài đặt và trạng thái các khe LTC`.

### Task 5: Cổng TS (Kiro)

**Files:** `app/src/backend/*`, `app/src/settings/*`.

- Kiểu `ltcSlots` (cài đặt và trạng thái) theo DTO, cùng mặc định.
- `MemoryAudio` mô phỏng được trạng thái khe để T6 test.
- [ ] Vitest: kiểu khớp `fixtures/settings-default.json`; file cũ; mặc định. Commit `feat(app): cổng TS cho các khe LTC`.

### Task 6: Giao diện (Kiro)

**Files:** `app/src/panels/AudioSettings.tsx` (đổi tên mục thành "Audio Output" / "Đầu ra âm thanh"), `app/src/transport/*`, `app/src/i18n/*`.

- Ba khe theo kiểu CuePoints: ô chọn thiết bị và nút bật/tắt. Khe 1 là thiết bị nhạc, như ô hiện có.
- Khe 2 và 3: bảng kênh chỉ có Mute và LTC, và LTC delay (ms).
- Dòng trạng thái theo nhãn CuePoints ở Global Constraints. `sameAsMusic` thì có lời giải thích.
- Thanh dưới báo đỏ "LTC device disconnected" khi có khe `lost` hay `failed`, kể cả trong Show Mode.
- Show Mode: đổi khe 2 và 3 khi đang phát thì hỏi xác nhận.
- [ ] Vitest:
  - ba khe hiện đúng;
  - bảng kênh khe 2 chỉ có hai lựa chọn;
  - thanh dưới báo khi mất khe;
  - Show Mode hỏi xác nhận;
  - i18n đủ.
  Commit `feat(ui): Settings › Audio Output với ba khe thiết bị`.

### Task 7: Docs (Kiro)

- user-guide (en, vi): ba khe, LTC delay, mất thiết bị, cách đo.
- known-differences, parity, hardware-checklist, architecture, roadmap, CHANGELOG.
- Bỏ chữ "cách tạm" ở T0 khi nó không còn là cách duy nhất.

### Lượt cuối (W0)

Rà toàn nhánh `feat/multidevice`, chú ý Review Focus 1–5. Ghi vào `cuebo-kiro/review-plan12.md`. Sáu kiểm tra trên nhánh tích hợp.
