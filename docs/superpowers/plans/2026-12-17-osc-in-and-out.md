# Kế hoạch 11: OSC ra và vào, cột OSC và COMMAND

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Khi một cue tới, Cuebo gửi thông điệp OSC của cue (hay của loại cue) tới các máy nhận, đúng lúc nghe thấy nhạc. Cuebo cũng nhận một bộ lệnh OSC nhỏ để điều khiển phát từ máy khác. Cue có thêm hai cột OSC và COMMAND như CuePoints.

**Architecture:**
- Crate thuần `crates/osc` mã hóa và đọc gói OSC 1.0, và đọc cú pháp ô OSC.
- Giao diện thay các chỗ giữ chỗ (`{CueLabel}`…) rồi gửi danh sách sự kiện dạng chữ cho vỏ Tauri. Vỏ đọc cú pháp, mã hóa, rồi giao cho lõi.
- Lõi gửi gói theo cùng đồng hồ với LTC, MTC, Art-Net.
- OSC vào: vỏ nghe UDP, lọc, rồi phát sự kiện `osc://command` cho giao diện. Giao diện chạy lệnh qua đúng đường phím tắt.

**Tech Stack:** Rust (`osc` mới, `project`, `engine`, vỏ Tauri `cuebo`; `std::net::UdpSocket`), React 19 + TypeScript + Zustand + i18next, Vitest.

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md` mục 9 giai đoạn 3 ("OSC vào/ra và cột OSC, COMMAND"). Đề xuất chi tiết: `cuebo-kiro/plan11-osc-input.md` (Kiro, ngoài repo). Tài liệu CuePoints đã đọc ngày 17/12: trang `docs/osc` và `docs/cues`.

## Global Constraints

Chủ dự án duyệt 14 mặc định của đề xuất ngày 17/12. Sau khi đọc tài liệu CuePoints, điều phối chỉnh ba điểm (ruling, đã ghi sổ):
- **COMMAND không được Cuebo chạy.** Như CuePoints, đó là một ô chữ cho bàn nhận. Nó đi theo file xuất CSV và dùng được làm chỗ giữ chỗ `{Command}` trong thông điệp OSC. Bỏ sự kiện `cue://command` của đề xuất.
- **Tối đa 5 đích OSC ra** (CuePoints: năm kết nối), thay vì 4.
- **Loại cue có thông điệp OSC mặc định.** Ô OSC của cue khác rỗng thì thay mặc định của loại, như CuePoints. Thêm chỗ giữ chỗ như CuePoints: `{CueID}` (số cue), `{CueType}`, `{CueLabel}`, `{Command}`, `{Note}`, `{PositionSeconds}`, `{PositionHHMMSSFF}`, `{Fade}`, `{OutFade}`, không phân biệt hoa thường.

Các mặc định đã duyệt:
- Không dùng crate OSC ngoài. Không thêm dependency nào, Rust hay npm.
- OSC vào có trong kế hoạch này, **tắt sẵn**. Chỉ nhận bảng lệnh ở Task 4. Không có lệnh sửa dự án, đổi cài đặt hay bật tắt Show Mode.
- Cổng nghe mặc định 8000. Giao diện nghe mặc định là "This computer only" (127.0.0.1). Allowed senders để trống thì nhận từ mọi địa chỉ tới được giao diện đã chọn.
- Chỉ UDP; TCP và SLIP để sau. Không gửi trạng thái ngược lại.
- **Send OSC tắt sẵn**, nằm trong Settings của máy, không trong file dự án. Mở dự án có cue OSC mà Send OSC đang bật thì hiện "Dự án này gửi OSC tới <các đích>".
- Offset (ms) cho từng đích, từ −250 đến 250, mặc định 0.
- Tua vượt qua cue thì không gửi cue đó. Tua lùi rồi phát thì gửi lại các cue sau điểm mới. Tua lùi dưới 0,5 giây (lần seek lại của Chase) không gửi lại.
- Tên cột: `OSC` và `COMMAND`.

Ràng buộc chung:
- Gói từ mạng là không tin được: bộ đệm 1024 byte, giới hạn ở Task 1, không panic, không cấp phát theo chiều dài khai.
- Một ô OSC sai cú pháp không bao giờ được gửi. Ô OSC dài tối đa 512 ký tự.
- File dự án không bao giờ chứa địa chỉ máy nhận.
- Comment ít, ngắn, tiếng Anh, chỉ nói lý do. Commit tiếng Việt, `git commit -s`, không dòng ghi công AI.
- Kiro không chạy cargo; điều phối chạy kiểm thử Rust cho Kiro.

## Review Focus

1. **Gói OSC hỏng hay thù địch** tới cổng nghe (cắt cụt, chiều dài khai sai, bundle lồng sâu, 64 KiB, kiểu lạ, gửi dồn): bỏ gói, đếm, không panic. Quá 50 lệnh/giây từ một địa chỉ thì bỏ. Kiểm thử ở T1 và T4.
2. **Vòng gửi nhận:** một đích ra trùng giao diện và cổng đang nghe thì Settings từ chối, và vỏ cũng từ chối. Gói từ socket gửi của chính Cuebo bị bỏ. Kiểm thử ở T4.
3. **File dự án của người khác có cue OSC:** không gửi gì khi Send OSC tắt. Bật thì có thông báo lúc mở. Không có cách nào để file nêu địa chỉ máy nhận. Kiểm thử ở T6.
4. **Tua, dừng, chuyển track, Chase:**
   - không gửi đôi, không bỏ sót;
   - dừng rồi phát tiếp đúng chỗ không gửi lại cue nằm đúng vị trí dừng;
   - track kế tự chuyển thì gửi cue của track kế từ mẫu đầu.
   Kiểm thử ở T3.
5. **Ký tự lạ trong ô và chỗ giữ chỗ:** nhãn có dấu nháy, Unicode hay khoảng trắng chèn qua `{CueLabel}` không được làm vỡ cú pháp. Giá trị thay vào luôn thành một tham số chuỗi. Kiểm thử ở T1b (Rust) và T5 (TS) trên cùng file vector.

---

## Phân công và thứ tự

| Task | Ai | Phụ thuộc | Nhánh |
|---|---|---|---|
| T1 Mã hóa và đọc gói OSC (việc 61, đang làm) | Kiro | — | `feat/osc-codec` (từ main; gộp vào `feat/osc` sẽ cần bắt kịp) |
| T1b Cú pháp ô và chỗ giữ chỗ, file vector | Kiro | T1 | `feat/osc-syntax` |
| T2 Lược đồ: `Cue.osc`, `Cue.command`, `CueType.osc`, dự án v5, mẫu v2 | W0 | — | `feat/osc-schema` |
| T3 Lịch gửi OSC trong lõi | W0 | T1 (kiểu) | `feat/osc-engine` |
| T4 Vỏ Tauri: cài đặt, `osc_set_events`, OSC vào | W1 | T1, T1b, T3 | `feat/osc-shell` |
| T5 Cổng TS, mô hình, cú pháp TS, chỗ giữ chỗ, cột CSV | Kiro | T1b (vector), T2 (DTO) | `feat/osc-port` |
| T6 Giao diện | Kiro | T5 | `feat/osc-ui` |
| T7 Docs và CHANGELOG | Kiro | sửa chữ sau T6 | `feat/osc-docs` |
| Lượt cuối | W0 | tất cả | — |

Nhánh tích hợp: `feat/osc` (worktree `cuebo-kiro/p11-int`), cắt từ `feat/chase`. Vì vậy dự án lên **v5** (kế hoạch 9 đã là v4).

Review: nghe mạng và file lạ gửi gói ra mạng là việc bảo mật. Điều phối rà từng task, rồi một lượt toàn nhánh có chú ý bảo mật.

---

### Task 1: Mã hóa và đọc gói OSC (Kiro, việc 61)

**Files:** `crates/osc/**` (mới), `Cargo.toml` của workspace, `fixtures/osc-vectors.json` (phần `packets`).

**Interfaces:** Kiro chốt và ghi ở đầu báo cáo việc 61; điều phối chép vào đây khi gộp. Yêu cầu:
- `Arg { Int(i32), Float(f32), Str(String), True, False }`;
- `Message { address, args }`;
- `encode(&Message, &mut Vec<u8>) -> Result<(), EncodeError>`;
- `decode(&[u8]) -> Result<Vec<Message>, DecodeError>`, bundle được trải phẳng.

Giới hạn khi đọc: gói ≤ 1024 byte, ≤ 16 tham số, chuỗi ≤ 256 byte, địa chỉ ≤ 256 byte, bundle lồng ≤ 4 tầng.

### Task 1b: Cú pháp ô và chỗ giữ chỗ (Kiro)

**Files:** `crates/osc/src/syntax.rs`, `fixtures/osc-vectors.json` (phần `cells`, `placeholders`).

**Interfaces:**
- `pub fn parse_cell(text: &str) -> Result<(Option<String> /* [name] */, Message), CellError { at: usize, kind }>`.
- Cú pháp: `[tên]` tùy chọn ở đầu, rồi `/địa-chỉ`, rồi các tham số tách bằng khoảng trắng.
  - `12` và `-3` là int; `1.5` là float, dùng dấu chấm, không dùng dấu phẩy.
  - `"hai chữ"` là chuỗi, trong đó `\"` là dấu nháy; từ trần là chuỗi.
  - `true` và `false` là T và F.
  - Số ngoài i32 là lỗi.
- Chỗ giữ chỗ được thay **trước** khi đọc, ở phía TS (T5). Giá trị thay vào luôn được bọc thành chuỗi có nháy, có thoát dấu nháy. Ngoại lệ là `{PositionSeconds}`, `{Fade}`, `{OutFade}`: chúng là số, thành float; không có fade thì `0`.
- File vector có ba phần dùng chung cho Rust và TS:
  - `cells`: chữ vào, rồi thông điệp hay lỗi kèm vị trí;
  - `placeholders`: mẫu cộng cue giả, rồi chữ sau khi thay;
  - `packets`: phần của việc 61.
- [ ] **Step 1:** test bảng từ file vector: dấu nháy, dấu chấm và dấu phẩy, `true`, số âm, số rất lớn, Unicode, `[tên]`, ô rỗng, chỉ có `[tên]`. Expected: FAIL.
- [ ] **Step 2–4:** điều phối chạy `cargo test -p cuebo-osc --release` và clippy. Expected: FAIL rồi pass.
- [ ] **Step 5:** Commit `feat(osc): cú pháp ô OSC và vector dùng chung`.

### Task 2: Lược đồ file (W0)

**Files:** `crates/project/src/{model,io,template}.rs`, `fixtures/project-v5.cuebo`, `fixtures/template-v2.*` (theo cách đặt tên hiện có).

**Interfaces:**
- `Cue.osc: String`, `Cue.command: String`, `CueType.osc: String`. Cả ba `#[serde(default)]`, mặc định `""`, JSON camelCase.
- `SCHEMA_VERSION = 5`. File v1–v4 mở được, lưu thành v5; v6 bị từ chối.
- Mẫu (template): `SCHEMA_VERSION` lên 2, mang `osc` của loại. Nhận cả 1 và 2 khi đọc, luôn ghi 2.
- Giới hạn khi đọc: `osc` và `command` dài quá 512 ký tự thì file bị từ chối như các lỗi kiểm tra khác (dùng `validate` có sẵn).
- [ ] **Step 1:** test:
  - v4 mở với các trường rỗng;
  - v5 khứ hồi;
  - v6 bị từ chối;
  - mẫu v1 mở với `osc` rỗng, mẫu v2 khứ hồi;
  - ô 513 ký tự bị từ chối.
  Expected: FAIL.
- [ ] **Step 2–4:** sáu kiểm tra. Expected: exit 0.
- [ ] **Step 5:** Commit `feat(project): lược đồ v5, cue có OSC và COMMAND, loại cue có OSC mặc định`.

### Task 3: Lịch gửi OSC trong lõi (W0)

**Files:** `crates/engine/src/outputs/{osc,sender,mod}.rs`, `crates/engine/src/engine.rs`, `lib.rs`, `crates/engine/tests/osc_out.rs`.

**Interfaces:**

```rust
pub struct OscEvent { pub sample: i64, pub dest: u8, pub bytes: Vec<u8> } // bytes.len() <= 1024
pub struct OscDestination { pub target: SocketAddrV4, pub interface: Option<Ipv4Addr>, pub offset_ms: i32 }
impl Engine {
    pub fn set_osc_events(&self, track_id: &str, events: Vec<OscEvent>); // sorted by sample, stable
    pub fn set_osc(&self, enabled: bool, muted: bool, destinations: Vec<OscDestination>); // at most 5
    pub fn set_osc_with(&self, /* fake sink for tests */);
}
// EngineStatus.osc: Vec<OscOutStatus { state: Off | Sending | Failed, sent: u64, missed: u64 }>
```

**Quy tắc:**
- Dùng đúng cơ chế thời gian của `TimecodeSender`: `Smoother::nanos_at`, `spin_sleep`, dựng lại lịch khi `Anchor.generation` đổi, `SwitchWatch` cho track kế.
- Tổng quát hóa `Schedule::next_packet` thành `Option`. Chạy lại toàn bộ test hiện có của `sender.rs`, `mtc.rs`, `artnet.rs` trước khi viết lịch OSC.
- Quy tắc gửi theo Global Constraints:
  - tua không gửi cue bị nhảy qua;
  - tua lùi ≥ 0,5 s rồi phát thì gửi lại;
  - dừng rồi phát tiếp đúng chỗ không gửi lại;
  - cue cùng mẫu gửi theo thứ tự danh sách.
- Mỗi thông điệp là một gói UDP riêng.
- Gửi lỗi không dừng luồng; tăng `missed`.
- `muted` thì không gửi mà vẫn đi lịch, nên bỏ mute giữa chừng không gửi bù.
- [ ] **Step 1:** `tests/osc_out.rs` trên đồng hồ im lặng với sink giả:
  - đúng mẫu ±2 ms;
  - tua tới sau cue;
  - tua lùi;
  - dừng và tiếp tục;
  - tua đúng chỗ cũ;
  - cùng mẫu đúng thứ tự;
  - track kế;
  - seek lùi 0,3 s không gửi lại;
  - offset ±;
  - muted.
  Thêm test cũ của sender vẫn xanh. Expected: FAIL.
- [ ] **Step 2–4:** sáu kiểm tra. Đo ở bản release độ lệch `send_to` so với `nanos_at` và ghi vào báo cáo.
- [ ] **Step 5:** Commit `feat(engine): gửi OSC của cue đúng lúc nghe thấy`.

### Task 4: Vỏ Tauri: cài đặt, sự kiện, OSC vào (W1)

**Files:** `app/src-tauri/src/{osc_in,settings,audio,commands,lib}.rs`, `fixtures/settings-default.json`.

**Interfaces (DTO chốt, T5 và T6 làm song song):**
- Settings, khóa `osc`:

```json
{ "send": false, "muted": false,
  "destinations": [ { "name": "QLab", "host": "192.168.1.20", "port": 53000, "interface": null, "offsetMs": 0 } ],
  "listen": { "enabled": false, "interface": null, "port": 8000, "allowed": [] } }
```

  - `destinations` tối đa 5, tên khác nhau, `port` 1–65535. Mặc định là danh sách rỗng.
  - `listen.interface: null` là 127.0.0.1. `allowed` là các địa chỉ IPv4 dạng chuỗi.
  - Giá trị sai thì dùng mặc định cho riêng trường đó, như `known_columns`.
- Cột cue: `CueColumn` thêm `Osc` và `Command` (TS: `"osc"`, `"command"`). `known_columns` vẫn bỏ id lạ.
- Lệnh:
  - `osc_set_events(trackId, events: [{ sample, dest, text }]) -> { refused: number }`. Vỏ đọc `text` bằng `parse_cell` và mã hóa. Ô sai thì bỏ và đếm. `dest` là chỉ số đích; `[tên]` trong chữ thì thắng `dest`.
  - `network_interfaces` dùng lại lệnh có sẵn.
- Trạng thái gửi giao diện:

```
osc: { out: [{ name, state: "off" | "sending" | "failed", sent, missed }],
       in: { state: "off" | "listening" | "failed", problem: "portInUse" | "inputInterface" | null,
             received, dropped, lastCommand: string | null } }
```

- Sự kiện `osc://command` có dạng `{ command, seconds?, cue?, track? }`. Bảng lệnh vào, theo tên của CuePoints, đổi tiền tố thành `/cuebo/`:

| Địa chỉ | Tham số | `command` |
|---|---|---|
| `/cuebo/transport/play` | — | `play` |
| `/cuebo/transport/pause` | — | `pause` |
| `/cuebo/transport/stop` | — | `stop` (tạm dừng, về đầu track) |
| `/cuebo/transport/playpause` | — | `playPause` |
| `/cuebo/transport/goto` | float giây | `goto` + `seconds` |
| `/cuebo/cue/next`, `/cuebo/cue/prev` | — | `cueNext`, `cuePrev` |
| `/cuebo/cue/goto` | số cue (float hay chuỗi) hoặc nhãn | `cueGoto` + `cue` (chuỗi) |
| `/cuebo/track/select` | int (từ 1) hay tên | `trackSelect` + `track` |
| `/cuebo/track/next`, `/cuebo/track/prev` | — | `trackNext`, `trackPrev` |
| `/cuebo/chase/stop` | — | `stopChasing` |

  Địa chỉ khác bị bỏ và đếm vào `dropped`. Không có phản hồi gửi lại.
- **Nghe:**
  - bind (giao diện chọn, cổng); bận thì `portInUse`;
  - bộ đệm 1024 byte; `decode` của T1;
  - `allowed` khác rỗng thì lọc theo nó;
  - bỏ gói từ socket gửi của chính Cuebo;
  - 50 lệnh mỗi giây cho mỗi địa chỉ nguồn.
- Đích ra trùng giao diện và cổng nghe (hay cùng 127.0.0.1 và cùng cổng) thì lưu cài đặt bị từ chối, với mã lỗi cài đặt có sẵn.
- [ ] **Step 1:** test:
  - cài đặt khứ hồi và mặc định từng trường;
  - 6 đích bị cắt còn 5;
  - đích trùng cổng nghe bị từ chối;
  - `osc_set_events` đếm ô sai;
  - nghe qua socket localhost thật: lệnh đúng ra sự kiện; 1000 gói ngẫu nhiên không panic; vượt 50/s bị bỏ; `allowed` lọc đúng; cổng đã bị giữ thì `portInUse`.
- [ ] **Step 2–4:** sáu kiểm tra. Expected: exit 0.
- [ ] **Step 5:** Commit `feat(app): cài đặt OSC, gửi sự kiện cho lõi và nghe lệnh OSC`.

### Task 5: Cổng TS và mô hình (Kiro)

**Files:** `app/src/backend/*`, `app/src/document/*`, `app/src/osc/{syntax,placeholders}.ts` (mới), `app/src/exchange/*` (CSV), `app/src/transport/*`.

- `Cue.osc`, `Cue.command`, `CueType.osc`, cùng các hành động `setCueOsc`, `setCueCommand`, `setCueTypeOsc`. Cả ba vào `REFUSED` của Show Mode.
- `syntax.ts` đọc cùng file vector với T1b. `placeholders.ts` thay `{…}` theo quy tắc T1b.
- Mỗi khi cue, loại cue hay track đổi:
  - dựng `events` của track đang nạp và track kế: mẫu = `sampleAtFrame(cue.frame)`; chữ = OSC của cue, hoặc của loại nếu ô của cue rỗng, sau khi thay chỗ giữ chỗ;
  - bỏ cue thuộc loại bị ẩn hay tắt nếu cách hiện nay của loại ẩn là vậy (W0 hay điều phối chốt khi rà);
  - gọi `osc_set_events`.
- CSV nhập và xuất có cột `OSC` và `COMMAND`. Bảng Reaper và ChamSys không đổi.
- [ ] **Step 1:** Vitest viết trước:
  - vector cú pháp và chỗ giữ chỗ;
  - mô hình khứ hồi; Show Mode chặn ba hành động;
  - events dựng lại khi sửa ô, dời cue, hoàn tác;
  - CSV khứ hồi hai cột.
- [ ] **Step 2–4:** ba lệnh pnpm. Expected: exit 0.
- [ ] **Step 5:** Commit `feat(app): cổng TS và mô hình cho OSC và COMMAND`.

### Task 6: Giao diện (Kiro)

**Files:** `app/src/cues/*`, `app/src/panels/{CueList,CueTypesDialog,OscSettings,SettingsDialog}.tsx`, `app/src/settings/*`, `app/src/osc/commands.ts`, `app/src/i18n/*`.

- Hai cột OSC và COMMAND trong bảng cue, bật trong Settings › Cues. Ô OSC đỏ khi sai, có lời nhắc vị trí lỗi. COMMAND là chữ tự do.
- Hộp loại cue có ô OSC mặc định.
- Settings › OSC:
  - nửa Out: Send OSC, danh sách tối đa 5 đích, Offset (ms);
  - nửa In: Listen, giao diện, cổng, Allowed senders;
  - trạng thái từng đích và cổng nghe.
- Mute OSC trên thanh dưới, như Mute LTC.
- Show Mode khóa đích, giao diện và cổng; Mute OSC và mọi lệnh vào vẫn chạy.
- `osc://command` chạy qua `runAction` và `Transport` như phím tắt. `cueGoto` tìm theo số cue rồi theo nhãn; không thấy thì có một dòng thông báo.
- Mở dự án có cue OSC (cue hay loại) mà Send OSC đang bật: thông báo "Dự án này gửi OSC tới <các đích>".
- [ ] **Step 1:** Vitest viết trước:
  - ô đỏ và không gửi;
  - Show Mode khóa đúng;
  - từng lệnh vào chạy đúng hành động;
  - thông báo khi mở dự án;
  - đích trùng cổng nghe báo lỗi;
  - i18n đủ.
- [ ] **Step 2–4:** ba lệnh pnpm. Expected: exit 0.
- [ ] **Step 5:** Commit `feat(ui): cột OSC và COMMAND, Settings › OSC, lệnh OSC vào`.

### Task 7: Docs (Kiro)

user-guide (en, vi), known-differences, parity, hardware-checklist, architecture mục "Security choices", roadmap, CHANGELOG.
- known-differences ghi: chỉ UDP; không gửi trạng thái ngược lại; tiền tố `/cuebo/` thay cho `/cuepoints/`; Cuebo không chạy COMMAND.
- hardware-checklist: QLab nhận OSC, đo trễ so với LTC; Companion hay một máy khác gửi lệnh vào; gói từ máy không có trong Allowed senders bị bỏ.

### Lượt cuối (W0)

Rà toàn nhánh `feat/osc`, chú ý Review Focus 1–5. Ghi vào `cuebo-kiro/review-plan11.md`. Sáu kiểm tra trên nhánh tích hợp.
