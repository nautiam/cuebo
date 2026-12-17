# Kế hoạch 10: nhận timecode vào và chạy theo

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Cuebo nhận LTC (đầu vào âm thanh), MTC (cổng MIDI) hoặc Art-Net từ máy khác. Ở chế độ Follow, nó hiện vị trí của timecode vào bằng một kim thứ hai. Ở chế độ Chase, nó tự phát, tua và dừng nhạc theo timecode đó.

**Architecture:**
- Các bộ đọc thuần trong gói `timecode` (MTC, Art-Net) và bộ giải LTC có sẵn biến tín hiệu vào thành `TimecodeSample` có mốc `Instant`.
- `Chaser` thuần trong `crates/engine/src/chase.rs` khóa, ước lượng vị trí, freewheel và nhận nhảy.
- Luồng Control của lõi đọc `ChaseState`. Ở chế độ Chase, nó tự play, seek và pause, và báo `TransportState.driver`.
- Các đường ra vẫn suy từ vị trí của lõi, nên Cuebo chuyển tiếp đồng hồ được cho máy khác.

**Tech Stack:** Rust (`timecode`, `engine`, vỏ Tauri `cuebo`; `cpal`, `midir`, `std::net::UdpSocket` đã có), React 19 + TypeScript + Zustand + i18next, Vitest.

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md` mục 6 và mục 9 giai đoạn 3 ("nhận timecode và chạy theo"). Đề xuất chi tiết: `cuebo-kiro/plan10-chase-input.md` (W1, ngoài repo), mục 3 là thiết kế đã duyệt.

## Global Constraints

Chủ dự án duyệt cả bảy mặc định ngày 17/12:
1. Chế độ mặc định khi bật nguồn vào là **Follow**.
2. Không varispeed. Ở Chase, lệch quá `resync_frames` (mặc định 2) liên tục 0,5 giây thì seek lại.
3. Không tự đổi track theo timecode vào. Timecode vào thuộc track khác thì chỉ báo.
4. Không thêm crate `socket2`. Cổng 6454 bận thì báo `portInUse`.
5. Bấm Play/Pause hay Space khi đang Chase là **thôi chạy theo** (về Follow), có hiện rõ.
6. Freewheel mặc định 10 khung, chỉnh được 0–250.
7. Có cổng MIDI vào ảo "Cuebo In" trên macOS và Linux, như cổng ra ảo. Windows dùng loopMIDI.

Các ràng buộc khác:
- Một nguồn vào tại một lúc: `Disabled` (mặc định), `Ltc`, `Mtc`, `Artnet`.
- Không thêm dependency mới, Rust hay npm.
- Không cấp phát và không giải mã trong callback âm thanh vào. Callback chỉ chép kênh vào ring buffer.
- Quy mọi mốc về `Instant`, không cộng trừ mẫu giữa thiết bị vào và thiết bị ra.
- Dữ liệu từ mạng và từ MIDI là không tin được: đọc có giới hạn, không panic, không cấp phát theo độ dài do gói khai.
- Comment ít, ngắn, tiếng Anh, chỉ nói lý do. Commit tiếng Việt, `git commit -s`, không dòng ghi công AI.
- Kiro không chạy cargo. Điều phối chạy kiểm thử Rust cho các task của Kiro.

## Review Focus

1. **Gói Art-Net hỏng hay thù địch** (ngắn, dài 64 KiB, OpCode lạ, độ dài khai sai, từ máy lạ): bỏ gói, không panic, không cấp phát thêm. Bộ đệm đọc cố định 1024 byte. Kiểm thử ở T1 (gói hỏng) và T3 (byte ngẫu nhiên từ LCG cố định qua socket).
2. **Lệnh của giao diện đang chờ seq khi lõi chuyển sang `driver: chase`:** giao diện không treo chờ, nút không kẹt ở trạng thái đang gửi. Kiểm thử ở T4 (lõi) và T6b (TS).
3. **Mất thiết bị hay cổng vào khi đang Chase:** freewheel rồi dừng, báo `inputDevice`, không tự chuyển nguồn hay thiết bị. Kiểm thử ở T4 với nguồn giả báo lỗi.
4. **Timecode vào nằm trước track (pre-roll), sau cuối track, hay thuộc track khác:** đứng chờ im ở đầu hay cuối, báo "Timecode vào thuộc track X". Không phát lung tung, không đổi track. Kiểm thử ở T4.
5. **MTC vào và ra cùng một cổng, Art-Net nhận lại gói của chính mình:** cổng trùng bị từ chối ở cài đặt và ở lõi. Gói từ socket ra của Cuebo bị bỏ. Kiểm thử ở T3 và T5.

---

## Phân công và thứ tự

| Task | Ai | Phụ thuộc | Nhánh / worktree |
|---|---|---|---|
| T1 Đọc MTC và Art-Net (thuần) | W1 | — | `feat/chase-decode` / `cuebo-kiro/p10-decode` |
| T2 `Chaser` thuần + `TimecodeSample` | W0 | — | `feat/chase-core` / `cuebo-kiro/p10-chaser` |
| T6a Docs (bản nháp) | Kiro | — | `feat/chase-docs` / `cuebo-kiro/p10-docs` |
| T3 Nguồn vào thật + trait `TimecodeSource` | W1 | T1, T2 (kiểu) | `feat/chase-inputs` |
| T4 Ghép vào lõi | W0 | T2, T3 (trait) | `feat/chase-engine` |
| T5 Cài đặt, lệnh Tauri, DTO trạng thái | W1 | T4 | `feat/chase-shell` |
| T6b Giao diện và cổng TS | Kiro | T5 (DTO đã chốt ở đây nên làm song song được) | `feat/chase-ui` |

Nhánh tích hợp: `feat/chase` (worktree `cuebo-kiro/p10-int`), cắt từ `feat/ltc-in-file`. Mọi nhánh task cắt từ `feat/chase` hay từ `feat/ltc-in-file` cùng điểm. Điều phối gộp từng task sau khi rà.

Review: có nghe mạng (bảo mật) và đổi hợp đồng lõi ↔ giao diện. Điều phối rà từng task, rồi một lượt toàn nhánh cuối có chú ý bảo mật (W0). Theo CLAUDE.md, đã rà từng task thì lượt cuối là 1.

---

### Task 1: Đọc MTC và Art-Net vào (W1)

**Files:** Create `crates/timecode/src/mtc_in.rs`, `crates/timecode/src/artnet_in.rs`; Modify `crates/timecode/src/lib.rs`.

**Interfaces:**
- Consumes: bộ mã hóa có sẵn `mtc_quarter_frame`, `mtc_full_frame`, `mtc_message_for_quarter`, `artnet_timecode_packet`, `artnet_rate_type`, `mtc_rate_code`. Bộ mã hóa là nguồn fixture khứ hồi.
- Produces: W1 tự chốt tên kiểu và ghi ở đầu báo cáo. Hai yêu cầu cứng:
  - `MtcAssembler::push(&mut self, bytes: &[u8]) -> Option<MtcEvent>`, với `MtcEvent::{Running { timecode, rate }, Locate { timecode, rate }}`. `Running` chỉ ra khi đủ 8 mảnh đúng thứ tự (0..7 liền nhau). `timecode` là khung đang bắt đầu lúc nhận mảnh cuối, tức là đã cộng 2 khung. Thứ tự mảnh giảm (chạy lùi) không ra gì.
  - `parse_artnet_timecode(packet: &[u8]) -> Option<ArtnetTimecode { stream: u8, timecode, rate }>`. Kiểm ID `"Art-Net\0"`, OpCode 0x9700 little-endian, ProtVer ≥ 14, độ dài ≥ 19. Sai bất cứ gì thì `None`.
- [ ] **Step 1: Kiểm thử (đỏ).**
  - Khứ hồi mọi rate, gồm 29.97 DF qua mốc phút và mốc 10 phút.
  - Mảnh mất hay sai thứ tự: không ra.
  - Full-frame: ra `Locate`.
  - Chạy lùi: không ra.
  - Art-Net: gói ngắn, sai ID, sai OpCode, ProtVer 13, Type ngoài 0–3: `None`.
  - Lọc stream để ở T3, vì `ArtnetTimecode` đã mang `stream`.
- [ ] **Step 2–4:** `cargo test -p cuebo-timecode --release`. Expected: trước khi viết code thì FAIL; sau thì pass, clippy sạch.
- [ ] **Step 5:** Commit `feat(timecode): đọc MTC và Art-Net timecode vào`.

### Task 2: `Chaser` thuần (W0)

**Files:** Create `crates/engine/src/chase.rs`; Modify `crates/engine/src/lib.rs` (`pub mod chase;`).

**Interfaces (chốt, T3 và T4 dùng đúng các tên này):**

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SampleKind { Running, Locate, Stopped }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimecodeSample {
    pub at: Instant,        // when this frame started, input latency already removed
    pub frame: u64,         // frames since midnight at `rate`
    pub rate: FrameRate,
    pub kind: SampleKind,
}

pub struct ChaseConfig { pub freewheel_frames: u32, pub offset_frames: i32 } // freewheel 0..=250, default 10

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChaseState {
    NoSignal,
    Locking,
    Locked { rate: FrameRate },
    Freewheel { rate: FrameRate },
    Stopped { rate: FrameRate, frame: u64 },
}

pub struct Chaser { .. }
impl Chaser {
    pub fn new(config: ChaseConfig) -> Self;
    pub fn push(&mut self, sample: TimecodeSample);
    /// Also advances the state on time alone (freewheel, then NoSignal/Stopped).
    pub fn state_at(&mut self, now: Instant) -> ChaseState;
    /// Frames since midnight, fractional; None unless Locked or Freewheel.
    pub fn position_at(&self, now: Instant) -> Option<f64>;
    /// Set when the last accepted sample jumped; cleared when read.
    pub fn take_jump(&mut self) -> bool;
}
```

Đã làm (3d6eafd), có thêm:
- `Chaser::config()` và `set_config()`: đổi cấu hình mà không mất khóa. `set_config` kẹp freewheel ở 250.
- `impl Default for ChaseConfig` (freewheel 10, offset 0).
- Các hằng `LOCK_FRAMES = 4`, `FIT_SAMPLES = 16`, `DEFAULT_FREEWHEEL_FRAMES = 10`, `MAX_FREEWHEEL_FRAMES = 250`.
- `Stopped { frame }` và `position_at` đã cộng `offset_frames`, quấn ở 24 h.
- Hết freewheel thì về `NoSignal` (không phải `Stopped`) và `position_at` là `None`. T4 pause tại chỗ lõi đang đứng; mẫu kế phải khóa lại.
- `take_jump` bật khi nhảy và khi đổi rate giữa dòng, không bật khi khóa lần đầu hay khi dừng.
- `rateMismatch` do T4 so `Locked`/`Freewheel { rate }` với rate track.
- Ước lượng dùng bình phương tối thiểu với độ dốc cố định ở rate danh định.
- Freewheel bắt đầu sau nửa khoảng cách mẫu.

**Trait nguồn vào cũng nằm ở `chase.rs`**, để T4 không chờ T3. T3 `use crate::chase::{TimecodeSource, InputProblem}`:

```rust
pub trait TimecodeSource: Send {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>);
    fn problem(&self) -> Option<InputProblem>;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputProblem { InputDevice, PortInUse }
```

**Quy tắc:** đúng bảng ở mục 3.2 của đề xuất.
- **Khóa:** 4 khung liền nhau đều đặn, ±0,5 khung so với dự đoán.
- **Ước lượng:** hồi quy tuyến tính trên 16 mẫu gần nhất.
- **Freewheel:** `freewheel_frames` theo tốc độ cuối, rồi dừng ở vị trí đó.
- **Nhảy:** 2 mẫu liên tiếp lệch dự đoán > 1 khung thì locate lại; 1 mẫu lệch là nhiễu.
- **Dừng:** `Locate` hay `Stopped`, hoặc frame đứng yên ≥ 2 khung, thì là dừng, không freewheel.
- **Đổi rate giữa chừng:** coi như nhảy.

- [ ] **Step 1: Kiểm thử (đỏ), đồng hồ giả, không ngủ:**
  - khóa sau đúng 4 khung, không sớm hơn;
  - rung ±5 ms kiểu Art-Net: |ước lượng − thật| < 0,1 khung;
  - MTC theo cụm (4 mẫu một lần);
  - freewheel đúng `freewheel_frames`, rồi dừng;
  - `freewheel_frames = 0` thì dừng ngay;
  - một mẫu lạc không nhảy, hai mẫu thì nhảy;
  - nguồn đứng yên thì `Stopped`;
  - `offset_frames` cộng vào vị trí.
- [ ] **Step 2–4:** `cargo test -p cuebo-engine --release --no-default-features chase`. Expected: FAIL, rồi pass; clippy sạch.
- [ ] **Step 5:** Commit `feat(engine): bộ chạy theo timecode vào`.

### Task 6a: Tài liệu, bản nháp (Kiro, việc 56)

Hàng T6a của đề xuất: user-guide (en, vi), known-differences, parity, hardware-checklist, roadmap. Kiro viết theo bảy mặc định đã duyệt và liệt kê tên nút, tên cài đặt trong báo cáo. T6b dùng lại đúng các chữ đó.

### Task 3: Nguồn vào thật (W1)

**Files:** Create `crates/engine/src/inputs/{mod,ltc,mtc,artnet}.rs`; Modify `crates/engine/src/lib.rs`.

**Interfaces:**
- Consumes: T1 (bộ đọc), T2 (`TimecodeSample`, `SampleKind`), `LtcDecoder`.
- Produces:

```rust
// TimecodeSource and InputProblem come from crate::chase (Task 2).
pub fn open_ltc(device: Option<&str>, channel: u16) -> Result<Box<dyn TimecodeSource>, InputProblem>;
pub fn open_mtc(port: Option<&str>) -> Result<Box<dyn TimecodeSource>, InputProblem>; // None = virtual "Cuebo In" on macOS/Linux
pub fn open_artnet(interface: Option<Ipv4Addr>, stream: Option<u8>, own_sender: Option<SocketAddr>)
    -> Result<Box<dyn TimecodeSource>, InputProblem>;
```

**Quy tắc:**
- **LTC:** dựa trên `crates/probe/src/play.rs` (`build_input`, `choose_input_config`). Ring buffer `f32` có mốc `capture` của từng khối; luồng `cuebo-ltc-in` giải mã.
  - `at` = mốc thu của mẫu `end_sample` − độ dài một khung.
  - Rate đo theo quy tắc của `ltc::scan` sau ít nhất 1 giây. Chưa biết rate thì chưa ra mẫu.
- **MTC:** `midir::MidiInput`. `port: None` mở cổng ảo "Cuebo In" (macOS, Linux); Windows trả `InputDevice`.
- **Art-Net:**
  - Bind `0.0.0.0:6454`, vì Linux và macOS không nhận broadcast trên socket bind vào IP riêng. Có `interface` thì chỉ nhận gói có nguồn cùng subnet với giao diện đó.
  - Bộ đệm 1024 byte. Bỏ gói từ `own_sender`.
  - `stream: Some(n)` thì chỉ nhận stream n.
  - Bind lỗi `AddrInUse` thì `PortInUse`.
- [ ] **Step 1: Kiểm thử (đỏ):**
  - LTC qua ring buffer giả có mốc giờ (không cần thiết bị): vị trí ±1 ms, cả hai cực tính, −40 dBFS.
  - Art-Net qua socket localhost thật:
    - gói đúng ra mẫu;
    - 1000 gói byte ngẫu nhiên (LCG cố định) không ra gì và không panic;
    - gói từ `own_sender` bị bỏ;
    - lọc stream;
    - cổng đã bị giữ thì `PortInUse`.
  - MTC: bộ ghép nối với đường `poll` (giả lập callback), không cần cổng thật.
- [ ] **Step 2–4:** `cargo test -p cuebo-engine --release --no-default-features inputs`. Expected: FAIL, rồi pass; clippy sạch.
- [ ] **Step 5:** Commit `feat(engine): nguồn timecode vào LTC, MTC, Art-Net`.

### Task 4: Ghép vào lõi (W0)

**Files:** Modify `crates/engine/src/engine.rs`, `crates/engine/src/lib.rs`; Create `crates/engine/tests/chase.rs`.

**Interfaces:**
- Consumes: T2, T3 (`TimecodeSource`).
- Produces:
  - `TransportState.driver: Driver` với `enum Driver { App, Chase }`.
  - `EngineStatus.timecode_in: Option<TimecodeInStatus { state: ChaseState, timecode: Option<u64>, problem: Option<InProblem> }>`, với `InProblem::{InputDevice, PortInUse, RateMismatch, OtherTrack { track_id }}`.
  - Lệnh mới `set_timecode_in(Option<(Box<dyn TimecodeSource>, ChaseConfig, ChaseMode)>)` với `enum ChaseMode { Follow, Chase }`, và `stop_chasing()`. `stop_chasing` chuyển về Follow, đó là điều Play/Pause làm khi đang Chase.
  - `resync_frames` (mặc định 2) là hằng số trong lõi.

**Quy tắc:**
- Luồng Control mỗi nhịp 10 ms `poll` nguồn, đẩy vào `Chaser`, rồi đọc trạng thái.
- **Follow:** chỉ báo `timecode_in`; transport không đổi.
- **Chase:**
  - Locked và vị trí trong track: play hay seek tới `vị trí vào − offset track` (tính bằng mẫu), `driver = Chase`.
  - Lệch > `resync_frames` liên tục 0,5 giây: seek lại.
  - Nhảy: seek ngay.
  - Freewheel: tiếp tục phát.
  - Hết freewheel hay `Stopped`: pause tại vị trí.
  - Ngoài track hay pre-roll: pause ở đầu hay cuối, báo `OtherTrack` nếu vị trí thuộc track khác.
  - Rate khác track: vẫn chạy, báo `RateMismatch`.
- Lệnh transport của giao diện khi `driver = Chase` (play, pause, seek) là `stop_chasing`, và `seq` vẫn được trả lời như mọi lệnh.
- [ ] **Step 1: Kiểm thử (đỏ), đồng hồ im lặng, nguồn giả:**
  - play trong < 200 ms sau khóa; sau 2 s, |vị trí − vào| < 1 khung;
  - nhảy thì seek đúng chỗ;
  - máy gửi nhanh 100 ppm trong 60 s: số lần seek lại đúng dự kiến, và không seek khi lệch < `resync_frames`;
  - Follow: transport không đổi;
  - Art-Net ra (sink giả) theo vị trí vào ±1 khung;
  - nguồn báo lỗi: freewheel rồi pause, `InputDevice`;
  - ngoài track: pause, `OtherTrack`;
  - lệnh của giao diện đang chờ khi chuyển sang Chase vẫn được trả seq.
- [ ] **Step 2–4:** `cargo test -p cuebo-engine --release --no-default-features`. Expected: FAIL, rồi pass. Rồi sáu kiểm tra.
- [ ] **Step 5:** Commit `feat(engine): chạy theo timecode vào, Follow và Chase`.

Đã làm (W0, chưa commit lúc ghi). Thêm so với Interfaces:
- `Engine::set_tracks(Vec<TrackSpec>)`, để lõi đặt tên được `OtherTrack { track_id }`.
- `type ChaseSetup = (Box<dyn TimecodeSource>, ChaseConfig, ChaseMode)`.
- `pub const RESYNC_FRAMES: f64 = 2.0`; `ChaseState` có thêm `Eq`.

Quyết định:
- `driver = Chase` suốt thời gian ở chế độ Chase, không chỉ lúc đã khóa.
- Play, Pause, Seek khi Chase: gọi `stop_chasing`, trả seq bằng một lệnh không làm gì.
- Seek của chase mang seq cuối của giao diện.
- Seek nhắm trước một khoảng lead, khởi đầu 50 ms, học một lần, kẹp 0–0,5 s.
- Pre-roll tính là ngoài track.
- Rate vào khác rate track: quy qua giây.

### Task 5: Cài đặt, lệnh Tauri, DTO (W1)

**Files:** `app/src-tauri/src/{settings,audio,commands,lib}.rs`.

**Interfaces (DTO chốt ở đây để T6b làm song song):**
- Settings JSON, khóa `timecodeIn`:

```json
{ "source": "disabled", "mode": "follow",
  "ltc": { "device": null, "channel": 0 }, "mtc": { "port": null },
  "artnet": { "interface": null, "stream": null },
  "offsetFrames": 0, "freewheelFrames": 10 }
```

  - `source` thuộc `disabled | ltc | mtc | artnet`; `mode` thuộc `follow | chase`.
  - `offsetFrames` trong ±30, như `MAX_OFFSET_FRAMES`; `freewheelFrames` trong 0–250.
  - Giá trị sai thì dùng mặc định cho riêng trường đó.
- Gọi `Engine::set_tracks` mỗi khi danh sách track của show đổi.
- Lệnh mới:
  - `audio_input_devices() -> [{ name, channels }]`;
  - `midi_input_ports() -> [string]`;
  - `engine_stop_chasing()`.
- Trạng thái lõi gửi giao diện có thêm:
  - `transport.driver: "app" | "chase"`;
  - `timecodeIn: { state: "off" | "noSignal" | "locking" | "locked" | "freewheel" | "stopped", rate: FrameRate | null, timecode: string | null, problem: "inputDevice" | "portInUse" | "rateMismatch" | "otherTrack" | null, otherTrackId: string | null }`;
  - `timecode` dạng `HH:MM:SS:FF` (`;` trước FF khi DF).
- MTC vào và ra cùng cổng: lưu cài đặt bị từ chối với mã lỗi có sẵn của settings cho giá trị sai (W1 chọn mã đang dùng, ghi trong báo cáo); lõi cũng từ chối.
- [ ] **Step 1: Kiểm thử (đỏ):** cài đặt khứ hồi và mặc định từng trường; cổng MIDI trùng bị từ chối; DTO trạng thái camelCase.
- [ ] **Step 2–4:** sáu kiểm tra. Expected: exit 0.
- [ ] **Step 5:** Commit `feat(app): cài đặt và lệnh cho timecode vào`.

### Task 6b: Giao diện và cổng TS (Kiro)

**Files:** `app/src/backend/*`, `app/src/transport/*`, `app/src/settings/*` (Settings › Timecode, nửa "In"), `app/src/timeline/*` (kim thứ hai), `TimecodeClock.tsx` (dòng IN), i18n en/vi, `docs/` (chỉnh bản nháp T6a cho khớp chữ).

**Interfaces:** Consumes DTO của T5. Bản giả trong `memory.ts` cho phép test đặt `timecodeIn` và `driver`.

**Hành vi:**
- **Settings › Timecode có hai nửa, In và Out.** Nửa In:
  - nguồn;
  - các ô theo nguồn (thiết bị và kênh; cổng; giao diện và stream, để trống là mọi stream);
  - chế độ Follow/Chase;
  - offset;
  - freewheel.
  Show Mode khóa nguồn và chế độ.
- **Kim thứ hai** trên thước khi `timecodeIn.state` là `locked` hay `freewheel` và timecode thuộc track đang chọn; màu khác kim chính. Dòng `IN` trên đồng hồ.
- **Khi `driver = chase`:**
  - nút Play/Pause hiện "Stop chasing" / "Thôi chạy theo"; bấm nút hay Space gọi `engine_stop_chasing`;
  - lệnh đang chờ seq không làm nút kẹt;
  - đồng hồ có dấu hiệu rõ là đang chạy theo.
- Báo lỗi: `inputDevice`, `portInUse`, `rateMismatch`, `otherTrack` (kèm tên track) hiện trên thanh báo lỗi có sẵn.
- [ ] **Step 1: Vitest (đỏ):**
  - kim thứ hai đúng chỗ, ẩn khi không khóa hay khác track;
  - `driver: "chase"` thì nút thành "Stop chasing" và Space gọi `engine_stop_chasing`;
  - lệnh đang chờ không kẹt;
  - ô theo nguồn ẩn và hiện đúng;
  - Show Mode khóa nguồn và chế độ;
  - cổng MIDI trùng báo lỗi;
  - đủ khóa i18n.
- [ ] **Step 2–4:** ba lệnh pnpm. Expected: exit 0.
- [ ] **Step 5:** Commit `feat(ui): nhận timecode vào, kim thứ hai và chạy theo`.

### Lượt cuối (W0)

Rà toàn nhánh `feat/chase`, chú ý bảo mật (Review Focus 1, 5) và hợp đồng `driver` (mục 2). Ghi vào `cuebo-kiro/review-plan10.md`. Sáu kiểm tra trên nhánh tích hợp.
