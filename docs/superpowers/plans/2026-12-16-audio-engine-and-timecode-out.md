# Audio Engine, Timecode Out, Channel Routing Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. Kế hoạch này do hai người làm song song trên hai nhánh (xem "Phân công"); điều phối chỉ rà.

**Goal:** Cuebo phát được nhạc của track ra một thiết bị âm thanh, gửi timecode ra LTC (cùng callback với nhạc), MTC và Art-Net, gán được từng kênh của thiết bị, có mục cài đặt Audio Output và Timecode, thanh dưới có âm lượng nhạc, mức LTC và nút tắt LTC. Xong kế hoạch này là xong mốc 1A.

**Architecture:** Một crate mới `cuebo-engine` giữ lõi phát: nhạc được giải mã hết vào bộ nhớ và lấy mẫu lại về tần số của thiết bị trước khi phát, callback âm thanh chỉ trộn bộ đệm có sẵn với LTC do crate `timecode` sinh ra theo đúng vị trí mẫu, nên LTC khóa với nhạc theo từng mẫu. Lõi chạy được không cần card âm thanh (kết xuất ngoại tuyến để kiểm thử, và một "đồng hồ im lặng" khi máy không có thiết bị). MTC và Art-Net chạy trên luồng riêng, đọc vị trí từ bộ đếm mẫu của callback qua một bản đồ thời gian đã bù độ trễ đầu ra. Vỏ Tauri bọc lõi thành lệnh và sự kiện; giao diện thay transport giả bằng một transport nói chuyện với lõi, phần còn lại của giao diện không đổi.

**Tech Stack:** như kế hoạch 4. Thêm phụ thuộc Rust: `cpal` 0.18.2 (feature `realtime`, như `tc-probe`), `rubato` 5, `midir` 0.11, `ringbuf` 0.6, `if-addrs` 0.16, `thread-priority` 3, `spin_sleep` 1, `keepawake` 0.6; `hound` 3 chỉ cho kiểm thử. Phiên bản lấy từ crates.io ngày 2026-12-16. API của `cpal` 0.18, `rubato` 5 và `midir` 0.11 khác các bản cũ: đọc `crates/probe/src/play.rs` và docs.rs của đúng phiên bản, đừng viết theo trí nhớ.

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md` (mục 6, mục 7 phần thanh dưới và cửa sổ cài đặt, mục 10).

Kế hoạch này là kế hoạch 5 trong chuỗi. Ba mốc: **mốc A** (Task 1 đến 7) là lõi Rust, **mốc B** (Task 8 đến 13) là giao diện và tài liệu, **mốc C** (Task 14) là ghép và kiểm trên bản dựng.

## Global Constraints

- Quy tắc của chủ dự án trong `CLAUDE.md` thắng mọi câu trong file này: `git commit -s`, tác giả theo cấu hình repo, không dòng ghi công cho công cụ AI, thông điệp tiếng Việt dạng `feat(engine): …`, comment ít và ngắn, không push, không gộp vào `main` khi chủ dự án chưa bảo.
- **Đồng hồ gốc là bộ đếm mẫu của callback âm thanh.** Timecode của LTC, MTC, Art-Net và kim phát đều suy từ nó. Đồng hồ hệ thống chỉ được dùng để đặt thời điểm gửi một gói giữa hai lần callback, không dùng để tính timecode.
- **Callback âm thanh không cấp phát, không khóa, không giải phóng bộ nhớ, không đọc đĩa, không gọi hệ thống.** Giá trị bị thay (track cũ, bộ đệm) được trả về luồng khác để giải phóng.
- Crate `timecode` giữ thuần, không I/O. Không sửa nó, trừ khi tìm ra lỗi; khi đó sửa kèm kiểm thử, ở commit riêng.
- Định dạng `.cuebo` không đổi, `schemaVersion` vẫn là 1. Mọi cài đặt mới là cài đặt theo máy, nằm trong `settings.json`.
- Không dùng tên "CuePoints" hay từ "CuePoint" trong mã, tên file, chuỗi hiển thị.
- Giao diện chỉ ra ngoài qua `Backend` (nay có thêm `Backend.audio`) và `Transport`; ngoài `app/src/backend/` không import `@tauri-apps/api`. Lệnh Rust trả mã lỗi, giao diện đổi mã thành câu.
- Không thêm quyền Tauri nào: sự kiện từ lõi dùng hai quyền `core:event:allow-listen` và `core:event:allow-unlisten` đang có.
- Mạng: gói duy nhất ứng dụng gửi là ArtTimeCode, và chỉ khi người dùng bật Art-Net. MTC và Art-Net mặc định tắt.
- `cuebo-engine` và `cuebo` có feature `audio` (mặc định bật) kéo `cpal` và `midir`. Dựng với `--no-default-features` (máy Linux thiếu `libasound2-dev`) vẫn phải qua clippy và kiểm thử: khi đó lõi chỉ có đồng hồ im lặng, không có MTC.
- Dung sai (spec mục 6): LTC so với nhạc lệch không đổi trong ±1 mẫu; MTC không bao giờ sai thứ tự quarter-frame, rung dưới 2 ms ở 99% số gói; Art-Net mỗi khung một gói, rung dưới 5 ms ở 99%; sau 30 phút phát, MTC và Art-Net lệch so với LTC dưới 1 khung.
- Giá trị tự chọn (spec không nêu; ghi vào `docs/known-differences.md` mục "Assumed defaults"): thiết bị mặc định là thiết bị ra mặc định của hệ điều hành, mở ở tần số mẫu mặc định của thiết bị với nhiều kênh nhất; định tuyến mặc định: thiết bị 1 kênh thì kênh 1 là Track Audio Mono, từ 2 kênh trở lên thì kênh 1 Track Audio Left, kênh 2 Track Audio Right, còn lại Mute; âm lượng nhạc 0 dB, miền −60 đến 0 dB, ở −60 là tắt hẳn; mức LTC −18 dBFS, miền −40 đến 0; độ lệch MTC và Art-Net 0 khung, miền −30 đến 30; Art-Net mặc định broadcast; tên cổng MIDI ảo là `Cuebo`; nhạc vào và ra bằng dốc 5 ms khi phát, tạm dừng, nhảy vị trí; track dài quá 90 phút không nạp được (nhạc nằm cả trong bộ nhớ).
- Mọi chuỗi giao diện nằm trong `en.json` và `vi.json`. Bản tiếng Việt giữ nguyên: LTC, MTC, Art-Net, Timecode, Offset, Track, Frame rate, IP, MIDI.
- **Chỉ Task 13 sửa `CHANGELOG.md` và `docs/`** (trừ file kế hoạch này), để hai nhánh không đụng nhau.
- Kiểm trước mỗi commit: sáu lệnh trong `CLAUDE.md`. Dưới đây "kiểm giao diện" là `pnpm --dir app test && pnpm --dir app check`; "kiểm Rust" là `pnpm --dir app build && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --release`, thêm một lượt `cargo clippy --workspace --exclude cuebo --all-targets --no-default-features -- -D warnings` và `cargo test -p cuebo-engine --release --no-default-features`. Mọi lệnh cargo cần `export PATH="$HOME/.cargo/bin:$PATH"`, chạy với `CARGO_BUILD_JOBS=4`, và chỉ khi `free -g` còn từ 8 GB khả dụng. Mỗi worktree có thư mục `target` riêng.

## Review Focus

1. **Thiết bị:** máy không có thiết bị ra, thiết bị 1 kênh, 2 kênh, nhiều kênh, tên thiết bị đã lưu không còn, rút thiết bị lúc đang phát, cắm lại rồi bấm Play. Người dùng mong: không treo, không văng; không có thiết bị thì kim phát và timecode vẫn chạy im lặng và có dòng báo; rút thiết bị thì tạm dừng và báo, không tự nhảy sang thiết bị khác; cắm lại rồi Play thì có tiếng. Kiểm thử ở Task 3, 4, 7.
2. **Nhảy vị trí và biên:** kéo thanh tiến độ liên tục lúc đang phát, nhảy vào pre-roll, Play khi đang ở cuối, đổi track lúc đang phát, 29.97 drop-frame qua mốc phút, timecode quay vòng ở 24 giờ. Người dùng mong: LTC giải mã lại không sai khung nào, MTC không sai thứ tự, Art-Net không lặp hay nhảy lùi khung. Kiểm thử ở Task 2, 5, 6.
3. **File nhạc:** file 44,1 kHz trên thiết bị 48 kHz, file mono, file 6 kênh, file hỏng giữa chừng, file bị xóa sau khi mở dự án, file dài hơn 90 phút, nạp track mới khi track cũ còn đang giải mã. Người dùng mong: cue vẫn rơi đúng chỗ nghe thấy, không chờ track cũ, lỗi thì có câu báo và giao diện vẫn dùng được. Kiểm thử ở Task 1, 3.
4. **MIDI và mạng:** không có giao diện mạng, giao diện đã chọn biến mất, địa chỉ IP gõ sai, cổng MIDI đã lưu không còn hoặc đang bị chiếm, Windows không có cổng ảo. Người dùng mong: đường ra đó báo hỏng, nhạc và các đường ra khác vẫn chạy; khi Art-Net tắt không có gói nào rời máy. Kiểm thử ở Task 5, 6, 7.
5. **Giao diện với lõi:** sự kiện cũ tới sau lệnh mới, bấm Play và Pause liên tiếp thật nhanh, kim phát giật lùi, kéo thanh âm lượng (không ghi file cài đặt ở mỗi bước kéo), file cài đặt của kế hoạch 4 chưa có hai mục mới, giá trị ngoài miền. Người dùng mong: kim phát không nhảy về chỗ cũ, cài đặt cũ còn nguyên. Kiểm thử ở Task 8, 10, 11.

## Phân công

| Nhánh | Người làm | Task | File được đụng |
|---|---|---|---|
| `feat/audio-engine` | CB - Worker 0 | 1 đến 7 | `crates/engine/**`, `app/src-tauri/src/{audio.rs,awake.rs,lib.rs,commands.rs}`, `app/src-tauri/Cargo.toml`, `Cargo.lock`, `.github/workflows/ci.yml` |
| `feat/audio-ui` (cắt từ commit của kế hoạch này) | Kiro | 8 đến 13 | `app/src/**`, `app/src-tauri/src/settings.rs`, `fixtures/**`, `docs/**` (trừ file này), `CHANGELOG.md` |

Hai bên chỉ gặp nhau ở mục "Hợp đồng giữa giao diện và lõi" dưới đây. Không bên nào tự đổi hợp đồng: thấy cần đổi thì báo điều phối, điều phối sửa file này rồi báo cả hai. Task 7 cần kiểu `Settings` của Task 8: điều phối gộp `feat/audio-ui` vào `feat/audio-engine` sau khi rà xong Task 8, trước khi Task 7 bắt đầu. Người làm không gộp nhánh, không push.

## Hợp đồng giữa giao diện và lõi

JSON dùng camelCase. Vị trí luôn tính bằng **mẫu của track** (tần số mẫu của file, như `LoadedTrack` hiện nay), so với mẫu đầu của nhạc, âm trong pre-roll.

```ts
type ChannelSource = "mute" | "left" | "right" | "mono" | "ltc";
type OutputStatus = { state: "off" | "running" | "failed"; message: string | null };

interface AudioDevice { name: string; channels: number; isDefault: boolean }
interface NetworkInterface { name: string; address: string; broadcast: string }   // IPv4
interface EngineStatus {
  device: { name: string; channels: number; sampleRate: number } | null;          // null: đồng hồ im lặng
  problem: { code: "noDevice" | "deviceOpen" | "deviceLost" | "media"; message: string } | null;
  mtc: OutputStatus;
  artnet: OutputStatus;
  virtualMidi: boolean;                                                            // false trên Windows
}
interface EngineTrack {
  id: string; mediaPath: string | null; sampleRate: number; frames: number;
  preRollSamples: number; frameRate: "24" | "25" | "29.97" | "30"; offsetFrames: number;
}
interface EngineTransportState {
  seq: number;                       // seq của lệnh transport cuối cùng lõi đã áp
  status: "stopped" | "playing" | "paused";
  trackId: string | null; positionSamples: number; sampleRate: number;
}
interface EngineLevels { volumeDb: number; ltcLevelDb: number; ltcMuted: boolean }
```

| Lệnh Tauri | Tham số | Trả về |
|---|---|---|
| `audio_devices` | | `AudioDevice[]` |
| `midi_ports` | | `string[]` (tên cổng ra thật) |
| `network_interfaces` | | `NetworkInterface[]` |
| `engine_status` | | `EngineStatus` |
| `engine_levels` | `{ levels: EngineLevels }` | |
| `transport_load` | `{ seq, track: EngineTrack \| null }` | |
| `transport_play`, `transport_pause` | `{ seq }` | |
| `transport_seek` | `{ seq, positionSamples }` | |
| `transport_return_to_start` | `{ seq, enabled }` | |

Sự kiện: `transport://state` mang `EngineTransportState`, gửi mỗi khi `status`, `trackId` hoặc `seq` đổi và mỗi 50 ms khi đang phát; `engine://status` mang `EngineStatus`, gửi mỗi khi nó đổi. Khi đang phát, `positionSamples` là vị trí đang **nghe thấy** (đã trừ độ trễ đầu ra); khi dừng hay tạm dừng là vị trí chính xác của transport. `seq` là số nguyên tăng dần do giao diện cấp cho từng lệnh transport.

Hành vi transport giữ đúng như `createMockTransport` (`app/src/transport/mock.ts`, `mock.test.ts` là đặc tả): `load` đặt kim ở đầu pre-roll và dừng; `play` bị bỏ qua khi không có track, track không có nhạc (`frames` bằng 0 hoặc `mediaPath` rỗng) hoặc đang phát, và bắt đầu lại từ đầu pre-roll nếu kim đang ở cuối; `pause` cho trạng thái `paused`; hết nhạc cho trạng thái `stopped` ở cuối; `seek` kẹp trong `[-preRollSamples, frames]` và dùng được ở mọi trạng thái; khi bật quay về điểm bắt đầu, tạm dừng hay hết nhạc đưa kim về chỗ lần phát này bắt đầu (một lần `seek` lúc đang phát dời chỗ đó). Thêm so với transport giả: `play` gọi lúc nhạc còn đang giải mã thì phát ngay khi giải mã xong, trừ khi có `pause`, `load` chen vào; `play` khi lõi đang không có thiết bị thì thử mở lại thiết bị đã chọn một lần trước khi phát.

Cài đặt mới (hai mục của `Settings`, Task 8 định nghĩa, Task 7 đọc):

```ts
audioOutput: {
  device: string | null;                      // null: thiết bị mặc định của hệ điều hành
  routes: Record<string, ChannelSource[]>;    // theo tên thiết bị; thiếu thì dùng định tuyến mặc định
  volumeDb: number;                           // -60..0, mặc định 0
};
timecode: {
  ltc: { levelDb: number; muted: boolean };   // -40..0, mặc định -18; false
  mtc: { enabled: boolean; port: string | null; offsetFrames: number };           // port null: cổng ảo "Cuebo"
  artnet: { enabled: boolean; interface: string | null; mode: "broadcast" | "unicast";
            address: string; offsetFrames: number };                              // interface: tên; null: tự chọn
};
```

Lõi áp cài đặt ở hai chỗ: lúc ứng dụng khởi động, và trong lệnh `settings_save` (chỉ phần đã đổi). `engine_levels` là đường nhanh khi đang kéo thanh trượt, không ghi file.

## Cấu trúc file

```
crates/engine/            crate `cuebo-engine`
  src/lib.rs              kiểu công khai, xuất lại
  src/media.rs            giải mã vào bộ nhớ, gộp kênh, lấy mẫu lại
  src/units.rs            đổi mẫu của track sang mẫu của lõi và ngược lại
  src/route.rs            ChannelSource, trộn ra các kênh
  src/core.rs             transport + kết xuất (nhạc, LTC); chạy trên luồng âm thanh, kiểm thử ngoại tuyến
  src/timemap.rs          vị trí mẫu <-> thời điểm nghe thấy, cho các luồng gửi
  src/engine.rs           tay cầm `Engine`: hàng lệnh, luồng điều khiển, nạp nhạc, sự kiện
  src/silent.rs           đồng hồ im lặng (không có thiết bị)
  src/device.rs           cpal (feature audio)
  src/outputs/mtc.rs      lịch gửi MTC + luồng gửi + midir
  src/outputs/artnet.rs   lịch gửi Art-Net + luồng gửi + UDP
  src/outputs/net.rs      liệt kê giao diện mạng
  examples/play.rs        phát một file từ dòng lệnh, để thử trên máy thật
app/src-tauri/src/        audio.rs (lệnh, sự kiện, áp cài đặt), awake.rs (chặn ngủ); settings.rs, commands.rs, lib.rs (thêm)
app/src/
  backend/                port.ts (AudioPort, kiểu, Settings), memory.ts, tauri.ts
  transport/              engine.ts (transport chạy bằng lõi), engineStatus.ts, index.ts; port.ts, hooks.ts (thêm)
  panels/                 TransportBar.tsx (thêm), AudioSettings.tsx, TimecodeSettings.tsx; SettingsDialog.tsx (thêm)
fixtures/                 settings-plan4.json
docs/                     hardware-checklist.md; user-guide, huong-dan-su-dung, known-differences, roadmap (sửa)
```

---

## Mốc A: lõi Rust (nhánh `feat/audio-engine`)

### Task 1: Crate `cuebo-engine`: nhạc trong bộ nhớ và đơn vị vị trí

**Files:**
- Create: `crates/engine/Cargo.toml`, `crates/engine/src/{lib.rs,media.rs,units.rs}`

**Interfaces:**
- Consumes: `cuebo_media::{decode, MediaError, MediaInfo}`; `timecode::FrameRate`.
- Produces:
  - `pub struct Media { pub sample_rate: u32, pub left: Box<[f32]>, pub right: Box<[f32]> }` (`sample_rate` là tần số của lõi; hai kênh cùng độ dài)
  - `pub const MAX_TRACK_SECONDS: u64 = 5400;`
  - `pub fn load_media(path: &Path, engine_rate: u32, cancel: &AtomicBool) -> Result<(Media, MediaInfo), MediaError>` (`MediaInfo` là của file gốc)
  - `pub fn to_engine(track_samples: i64, track_rate: u32, engine_rate: u32) -> i64` (làm tròn lên) và `pub fn to_track(engine_samples: i64, track_rate: u32, engine_rate: u32) -> i64` (làm tròn xuống); tính bằng `i128`.

`Cargo.toml`: `name = "cuebo-engine"`, `edition.workspace`, `license.workspace`; features `default = ["audio"]`, `audio = ["dep:cpal", "dep:midir"]`; các phụ thuộc ở mục Tech Stack, `hound` trong `dev-dependencies`.

- [ ] **Step 1: Viết kiểm thử đang hỏng** trong `units.rs` và `media.rs` (file WAV sinh bằng `hound` vào thư mục tạm):

```rust
// units.rs
#[test] fn same_rate_is_identity()            // to_engine(n, 48000, 48000) == n, kể cả n âm
#[test] fn a_frame_edge_never_lands_before_the_edge()
// với mọi rate trong FrameRate::ALL, (tr, er) trong [(44100,48000),(48000,44100),(96000,48000)], frame 0..=2000:
//   let s = sample_at_frame(frame, tr, rate); let e = to_engine(s, tr, er);
//   assert_eq!(frame_at_sample(e, er, rate), frame); assert!(to_track(e, tr, er) >= s);
//   assert!(to_track(e, tr, er) - s <= 1);
#[test] fn negative_positions_round_the_same_way()   // to_engine(-44100, 44100, 48000) == -48000

// media.rs
#[test] fn mono_plays_on_both_sides()          // WAV 1 kênh: left == right == dữ liệu gốc
#[test] fn extra_channels_are_dropped()        // WAV 6 kênh: left, right là kênh 1 và 2
#[test] fn same_rate_is_not_resampled()        // từng mẫu bằng đúng mẫu gốc (i16 đổi sang f32)
#[test] fn resampled_length_is_exact()         // 44100 Hz, 44100 khung -> 48000 khung; 48000 -> 44100
#[test] fn resampling_keeps_time()             // xung ở khung 22050 của file 44100 Hz: đỉnh |x| lớn nhất nằm ở 24000 ± 1
#[test] fn resampling_keeps_pitch()            // sin 1 kHz: số lần đổi dấu trong 1 giây vẫn là 2000 ± 2
#[test] fn too_long_is_refused()               // file dài hơn MAX_TRACK_SECONDS -> MediaError::Unsupported, không cấp phát cả file
#[test] fn cancel_stops_the_load()             // cancel đặt sẵn -> MediaError::Cancelled
#[test] fn missing_file_is_an_io_error()
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `cargo test -p cuebo-engine --release`. Expected: lỗi biên dịch, chưa có `load_media`, `to_engine`.
- [ ] **Step 3: Viết `units.rs` và `media.rs`.** Lấy mẫu lại cả file một lần bằng `rubato` (bộ lọc sinc, chất lượng cao hơn tốc độ), bù độ trễ của bộ lọc để mẫu 0 vẫn là mẫu 0, rồi cắt hoặc đệm im lặng cho đủ đúng `round(frames × engine_rate / file_rate)` khung. Giới hạn 90 phút được kiểm trong lúc giải mã, trước khi bộ đệm phình ra.
- [ ] **Step 4: Chạy lại.** Expected: PASS, cả với `--no-default-features`.
- [ ] **Step 5: Commit.** `feat(engine): nạp nhạc vào bộ nhớ, lấy mẫu lại về tần số thiết bị`

### Task 2: Lõi phát ngoại tuyến: định tuyến, transport, LTC

**Files:**
- Create: `crates/engine/src/{route.rs,core.rs}`
- Test: `crates/engine/tests/offline.rs`

**Interfaces:**
- Consumes: `Media`; `timecode::ltc::{render_ltc, dbfs_to_amplitude, LtcDecoder}`, `timecode::{frame_at_sample, sample_at_frame, FrameRate, Timecode}`.
- Produces:
  - `pub const MAX_CHANNELS: usize = 64;`
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum ChannelSource { Mute, Left, Right, Mono, Ltc }`
  - `pub fn default_routing(channels: usize) -> Vec<ChannelSource>` (theo Global Constraints)
  - `pub struct LoadedTrack { pub id: String, pub media: Option<Media>, pub frames: i64, pub pre_roll: i64, pub rate: FrameRate, pub offset_frames: u64 }` (mọi vị trí tính bằng mẫu của lõi)
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Status { Stopped, Playing, Paused }`
  - `pub enum Command { Load { seq: u64, track: Option<Arc<LoadedTrack>> }, Play { seq: u64 }, Pause { seq: u64 }, Seek { seq: u64, position: i64 }, ReturnToStart { seq: u64, enabled: bool }, Routing([ChannelSource; MAX_CHANNELS]), Gains { music: f32, ltc: f32 }, Halt }` (`Halt`: tạm dừng do lõi tự ra lệnh, không đổi `seq`)
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub struct Snapshot { pub seq: u64, pub status: Status, pub position: i64, pub generation: u64 }`
  - `pub struct Core`; `Core::new(engine_rate: u32, channels: usize) -> Core`; `fn apply(&mut self, command: Command) -> Option<Arc<LoadedTrack>>` (trả lại track bị thay để nơi gọi giải phóng ngoài luồng âm thanh); `fn render(&mut self, out: &mut [f32])` (xen kẽ, `out.len()` là bội của số kênh); `fn snapshot(&self) -> Snapshot`.

Quy tắc kết xuất, mỗi quy tắc có kiểm thử ở Step 1:
- `generation` tăng ở mọi điểm đứt: load, bắt đầu phát, seek, tạm dừng, hết nhạc.
- Đang phát: nhạc lấy từ `media` tại `position` (im lặng khi `position < 0` hoặc qua cuối), nhân âm lượng; LTC là `render_ltc(out, position, offset_frames, engine_rate, rate, amplitude)`. Không phát: mọi kênh là 0.
- Sau một điểm đứt, LTC im cho tới biên khung đầu tiên từ vị trí bắt đầu trở đi, rồi chạy liên tục pha (spec: "khi nhảy vị trí thì bắt đầu lại ở biên khung"). Bắt đầu đúng biên khung thì LTC ra ngay.
- Nhạc vào bằng dốc tuyến tính `engine_rate / 200` mẫu sau mỗi điểm đứt lúc đang phát, và ra bằng dốc cùng độ dài khi tạm dừng (phần đuôi được đọc tiếp từ `media`, kim phát không đi thêm). LTC không có dốc. Đổi âm lượng được nội suy trong một khối.
- Hết nhạc (`position >= frames`): `Stopped`. Vị trí sau tạm dừng và hết nhạc theo đúng transport giả, kể cả quay về điểm bắt đầu.
- `render` chia khối tối đa 8192 khung, bộ đệm tạm cấp một lần trong `Core::new`.

- [ ] **Step 1: Viết kiểm thử đang hỏng** trong `tests/offline.rs`. Dùng hàm phụ `track(rate, offset: &str, pre_roll_seconds, media)` và `render(core, frames) -> Vec<Vec<f32>>` (tách kênh). Nhạc thử là "xung ở biên khung": mẫu `sample_at_frame(k, sr, rate)` bằng 1.0, còn lại 0.

```rust
#[test] fn ltc_frames_start_on_the_music_samples_of_their_frames()
// 48000 Hz, 30 fps, offset 01:00:00:00, định tuyến [Left, Ltc], phát từ 0, kết xuất 2 giây.
// Giải mã kênh 2 bằng LtcDecoder: khung thứ i mang timecode 01:00:00:00 + i và end_sample == sample_at_frame(i + 1).
// Kênh 1 có xung đúng tại sample_at_frame(k) (sau đoạn dốc 5 ms đầu).
#[test] fn every_rate_and_both_common_sample_rates_stay_locked()   // FrameRate::ALL × [44100, 48000], 3 giây
#[test] fn drop_frame_skips_the_right_numbers()   // 29.97, offset 00:00:59:20: sau 00:00:59:29 là 00:01:00:02
#[test] fn pre_roll_counts_up_to_the_offset_in_silence()
// pre-roll 2 giây, offset 01:00:00:00: LTC chạy từ 00:59:58:00, khung tại mẫu 0 là 01:00:00:00, kênh nhạc toàn 0 trước mẫu 0.
#[test] fn pre_roll_before_midnight_wraps()       // offset 00:00:00:00, pre-roll 1 giây: khung đầu là 23:59:59:00
#[test] fn a_seek_restarts_ltc_on_a_frame_edge()
// đang phát, Seek tới giữa khung 100 (sample_at_frame(100) + 700): LTC bằng 0 cho tới sample_at_frame(101),
// khung giải mã đầu tiên sau đó là offset + 101, các khung sau liên tiếp.
#[test] fn a_seek_onto_a_frame_edge_starts_ltc_at_once()
#[test] fn paused_and_stopped_are_silent()        // mọi kênh 0, vị trí không đổi
#[test] fn pause_fades_the_music_and_cuts_ltc()   // nhạc toàn 1.0: sau Pause kênh nhạc giảm dần về 0 trong engine_rate/200 mẫu, kênh LTC là 0 ngay
#[test] fn play_fades_the_music_in()
#[test] fn the_end_stops_and_play_starts_over()   // tới frames: Stopped ở frames; Play: từ -pre_roll
#[test] fn return_to_start_goes_back_to_where_play_began()   // cả khi tạm dừng lẫn khi hết nhạc; Seek lúc đang phát dời chỗ đó
#[test] fn seek_is_clamped()                      // dưới -pre_roll và trên frames
#[test] fn play_without_music_is_ignored()        // không track, media None, frames 0
#[test] fn two_channel_device_gets_mono_and_ltc() // [Mono, Ltc]: kênh 1 == (L+R)/2
#[test] fn unrouted_channels_are_silent()         // 8 kênh, mặc định: kênh 3..8 toàn 0
#[test] fn ltc_level_and_mute()                   // Gains ltc = dbfs_to_amplitude(-18): |mẫu| == biên độ đó; ltc = 0: toàn 0
#[test] fn volume_changes_do_not_step()           // Gains music 1.0 -> 0.25 giữa chừng: hai mẫu liền nhau không chênh quá 0.01
#[test] fn one_render_call_may_be_larger_than_a_block()   // 20000 khung một lần == từng khối 256 khung
#[test] fn generation_and_seq_follow_the_commands()
#[test] fn load_hands_back_the_old_track()        // apply(Load) trả Some(track cũ); Core không giữ bản nào khác
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `cargo test -p cuebo-engine --release --test offline`. Expected: lỗi biên dịch.
- [ ] **Step 3: Viết `route.rs` và `core.rs`.** `crates/probe/src/render.rs` và `channel_map.rs` là bản tham khảo (mã bỏ đi: chép ý, không phụ thuộc vào `tc-probe`).
- [ ] **Step 4: Chạy lại.** Expected: PASS. Đọc lại `render` và `apply`: không có lời gọi nào cấp phát, khóa hay giải phóng; ghi một dòng xác nhận trong báo cáo.
- [ ] **Step 5: Commit.** `feat(engine): lõi phát ngoại tuyến, LTC khóa với nhạc theo từng mẫu`

### Task 3: `Engine`: hàng lệnh, đồng hồ im lặng, bản đồ thời gian, sự kiện

**Files:**
- Create: `crates/engine/src/{engine.rs,silent.rs,timemap.rs}`; sửa `lib.rs`
- Test: `crates/engine/tests/engine.rs`

**Interfaces:**
- Consumes: Task 1, Task 2.
- Produces (xuất ở `lib.rs`, Task 7 dùng):

```rust
pub struct TrackSpec { pub id: String, pub media: Option<PathBuf>, pub sample_rate: u32, pub frames: u64,
                       pub pre_roll_samples: u64, pub rate: FrameRate, pub offset_frames: u64 }   // đơn vị: mẫu của track
pub struct TransportState { pub seq: u64, pub status: Status, pub track_id: Option<String>,
                            pub position_samples: i64, pub sample_rate: u32 }                       // mẫu của track
pub struct Levels { pub volume_db: f32, pub ltc_level_db: f32, pub ltc_muted: bool }
pub struct DeviceInfo { pub name: String, pub channels: u16, pub is_default: bool }
pub struct OpenDevice { pub name: String, pub channels: u16, pub sample_rate: u32 }
pub enum Problem { NoDevice, DeviceOpen(String), DeviceLost(String), Media(String) }
pub enum OutputState { Off, Running, Failed(String) }
pub struct EngineStatus { pub device: Option<OpenDevice>, pub problem: Option<Problem>,
                          pub mtc: OutputState, pub artnet: OutputState, pub virtual_midi: bool }
pub enum EngineEvent { Transport(TransportState), Status(EngineStatus) }
pub type Loader = Arc<dyn Fn(&Path, u32, &AtomicBool) -> Result<(Media, MediaInfo), MediaError> + Send + Sync>;

impl Engine {
    pub fn start(events: impl Fn(EngineEvent) + Send + 'static) -> Engine;          // bắt đầu bằng đồng hồ im lặng
    pub fn start_with(loader: Loader, events: impl Fn(EngineEvent) + Send + 'static) -> Engine;   // cho kiểm thử
    pub fn load(&self, seq: u64, track: Option<TrackSpec>);
    pub fn play(&self, seq: u64);
    pub fn pause(&self, seq: u64);
    pub fn seek(&self, seq: u64, position_samples: i64);
    pub fn set_return_to_start(&self, seq: u64, enabled: bool);
    pub fn set_routing(&self, map: &[ChannelSource]);       // thiếu thì đệm Mute, thừa thì bỏ
    pub fn set_levels(&self, levels: Levels);
    pub fn state(&self) -> TransportState;
    pub fn status(&self) -> EngineStatus;
}
// Drop: tạm dừng, dừng mọi luồng, trả về trong 1 giây.
```

- `timemap.rs`: `pub struct Anchor { pub position: i64, pub at_nanos: u64, pub playing: bool, pub generation: u64 }` (mẫu `position` được nghe thấy lúc `at_nanos`, tính từ một mốc `Instant` của lõi); `pub struct TimeMap` với `publish(&self, anchor: Anchor)` (gọi từ luồng âm thanh, không khóa: seqlock trên các atomic) và `read(&self) -> Anchor`; `pub struct Smoother` với `update(&mut self, anchor: Anchor)`, `nanos_at(&self, position: i64) -> u64`, `position_at(&self, nanos: u64) -> i64`. `Smoother` lọc rung của thời điểm callback (mỗi điểm đứt thì bắt đầu lại).
- `silent.rs`: một luồng, mỗi 5 ms kết xuất số khung ứng với thời gian đã trôi ở 48000 Hz, 2 kênh, bỏ kết quả, và `publish` mốc với độ trễ 0.
- Luồng điều khiển (10 ms một vòng): nhận lại track cũ để giải phóng, đọc `Snapshot`, phát sự kiện `Transport` theo hợp đồng (đổi `status`/`track`/`seq`, và mỗi 50 ms khi đang phát, vị trí khi đang phát lấy từ `Smoother::position_at(bây giờ)`), giữ lệnh `play` đang chờ nhạc. Nạp nhạc chạy trên luồng riêng, `load` mới hủy lần nạp cũ; cùng đường dẫn và cùng tần số lõi thì dùng lại bộ đệm đã giải mã. Tần số mẫu của file khác `TrackSpec::sample_rate`, hoặc nạp hỏng: `Problem::Media`, track coi như không có nhạc.

- [ ] **Step 1: Viết kiểm thử đang hỏng.** `timemap.rs` (đơn vị) và `tests/engine.rs` (chạy thật với đồng hồ im lặng, mỗi kiểm thử dưới 1 giây, biên rộng để không chập chờn):

```rust
// timemap.rs
#[test] fn readers_never_see_a_torn_anchor()        // một luồng publish (p, p*7) liên tục, luồng kia đọc 1e6 lần: at_nanos == position*7
#[test] fn smoother_follows_a_steady_clock()        // mốc mỗi 10 ms đúng 480 mẫu: nanos_at(480*k) lệch dưới 1 µs
#[test] fn smoother_hides_callback_jitter()         // thời điểm mốc rung ±5 ms (ngẫu nhiên có hạt giống): bước của nanos_at giữa các
                                                    // quarter-frame liên tiếp lệch khỏi giá trị đúng dưới 0,5 ms sau 1 giây đầu
#[test] fn smoother_tracks_a_drifting_clock()       // thiết bị chạy nhanh 200 ppm trong 60 giây: sai số không vượt 1 ms
#[test] fn smoother_restarts_on_a_new_generation()

// tests/engine.rs
#[test] fn plays_in_silence_without_a_device()      // load WAV 1 giây, play, chờ 300 ms: status Playing, vị trí trong 200..400 ms
#[test] fn events_report_every_transport_change()   // load, play, pause: thứ tự sự kiện Stopped(seq 1), Playing(seq 2), Paused(seq 3)
#[test] fn playing_reports_position_about_every_50_ms()
#[test] fn positions_are_in_track_samples()         // WAV 44100 Hz: seek(seq, 22050) rồi state().position_samples == 22050, sample_rate == 44100
#[test] fn play_waits_for_the_music()               // Loader chậm 200 ms: play ngay sau load, chưa có sự kiện Playing trước 200 ms, có sau đó
#[test] fn pause_cancels_a_waiting_play()
#[test] fn a_new_load_cancels_the_old_one()         // Loader đầu chờ cancel: load thứ hai xong trước, track_id là của track thứ hai
#[test] fn the_same_file_is_decoded_once()          // load cùng đường dẫn hai lần: Loader được gọi một lần
#[test] fn a_broken_file_is_reported_and_cannot_play()   // Loader trả lỗi: Status có Problem::Media, play bị bỏ qua
#[test] fn the_end_stops_and_reports_it()           // WAV 200 ms: sau 400 ms status Stopped tại frames
#[test] fn dropping_the_engine_stops_its_threads()  // drop trả về dưới 1 giây, sau đó không còn sự kiện
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `cargo test -p cuebo-engine --release`. Expected: lỗi biên dịch.
- [ ] **Step 3: Viết `timemap.rs`, `silent.rs`, `engine.rs`.** Lệnh đi vào luồng âm thanh qua hàng `ringbuf` một ghi một đọc; track cũ đi ra qua một hàng ngược lại. Phía ghi được bọc `Mutex` (các luồng của Tauri cùng gọi), phía đọc không khóa.
- [ ] **Step 4: Chạy lại, ba lần liền.** Expected: PASS cả ba lần, cả với `--no-default-features`.
- [ ] **Step 5: Commit.** `feat(engine): tay cầm Engine, đồng hồ im lặng, bản đồ thời gian, sự kiện transport`

### Task 4: Thiết bị thật (cpal) và ví dụ `play`

**Files:**
- Create: `crates/engine/src/device.rs`, `crates/engine/examples/play.rs`; sửa `engine.rs`, `lib.rs`

**Interfaces:**
- Produces (thêm vào `Engine`): `pub fn devices(&self) -> Vec<DeviceInfo>`; `pub fn set_device(&self, name: Option<&str>)` (`None`: thiết bị mặc định; trả về sau khi đã mở xong hoặc đã lùi về đồng hồ im lặng). Không có feature `audio`: `devices()` rỗng, `set_device` luôn cho `Problem::NoDevice`.
- `device.rs`: `pub(crate) struct Candidate { pub channels: u16, pub format: cpal::SampleFormat, pub min_rate: u32, pub max_rate: u32 }`; `pub(crate) fn pick_config(candidates: &[Candidate], default_rate: u32) -> Option<(usize, u32)>` (thuần, kiểm thử được).

Hành vi:
- Mở ở tần số mặc định của thiết bị; trong các cấu hình có tần số đó, chọn nhiều kênh nhất (tối đa `MAX_CHANNELS`), rồi định dạng tốt nhất theo thứ tự của `format_rank` trong `crates/probe/src/play.rs`.
- Đổi thiết bị: tạm dừng nếu đang phát, đóng luồng cũ, mở luồng mới với `Core` mới ở tần số mới, nạp lại track đang chọn (lấy mẫu lại nếu tần số đổi), giữ vị trí, không tự phát lại.
- Mốc thời gian cho `TimeMap`: lấy từ dấu thời gian của callback (`playback − callback` là độ trễ đầu ra); backend không cho thì dùng độ dài bộ đệm.
- Lỗi luồng báo thiết bị không còn, hoặc đã 2 giây không có callback nào trong khi luồng đang mở: `Halt`, chuyển sang đồng hồ im lặng, `Problem::DeviceLost`, **không** mở thiết bị khác. Hụt đệm chỉ được đếm. Bị từ chối ưu tiên thời gian thực không phải lỗi.
- Mở không được: `Problem::DeviceOpen(lý do)`; không có thiết bị nào: `Problem::NoDevice`; cả hai đều chạy đồng hồ im lặng.
- `play` khi đang ở đồng hồ im lặng và người dùng đã chọn thiết bị (hoặc mặc định): thử `set_device` lại một lần, rồi phát dù mở được hay không.

- [ ] **Step 1: Viết kiểm thử đang hỏng** cho `pick_config` và cho hành vi không cần card:

```rust
#[test] fn picks_the_most_channels_at_the_default_rate()   // [(2,F32,44100..48000),(8,I16,48000..48000)], 48000 -> chỉ số 1
#[test] fn prefers_float_among_equal_channel_counts()
#[test] fn skips_configs_without_the_default_rate()        // (8, 96000..96000) bị bỏ khi mặc định là 48000
#[test] fn caps_the_channel_count()                        // 128 kênh: không chọn cấu hình vượt MAX_CHANNELS nếu có cấu hình vừa
#[test] fn nothing_usable_gives_none()
// tests/engine.rs
#[test] fn an_unknown_device_falls_back_to_silence()       // set_device(Some("no such device")): status.device None, problem DeviceOpen hoặc NoDevice, play vẫn chạy
```

- [ ] **Step 2: Chạy, thấy hỏng.** Expected: lỗi biên dịch.
- [ ] **Step 3: Viết `device.rs`**, nối vào `engine.rs`, viết `examples/play.rs`: `cargo run -p cuebo-engine --release --example play -- <file> [--device <tên>] [--route L,R,LTC] [--seconds N] [--offset 01:00:00:00] [--rate 30]`; không có `<file>` thì in danh sách thiết bị. In `EngineStatus` lúc mở và mỗi giây in vị trí.
- [ ] **Step 4: Chạy kiểm thử; chạy ví dụ trên máy đang làm** (máy này có ALSA): in được danh sách thiết bị, phát 5 giây một file trong `fixtures/` hoặc file WAV tự sinh mà không báo lỗi. Ghi kết quả vào báo cáo; không có thiết bị thì ghi đúng như vậy.
- [ ] **Step 5: Commit.** `feat(engine): phát ra thiết bị âm thanh qua cpal, mất thiết bị thì tạm dừng và báo`

### Task 5: MTC

**Files:**
- Create: `crates/engine/src/outputs/{mod.rs,mtc.rs}`; sửa `engine.rs`, `lib.rs`

**Interfaces:**
- Consumes: `TimeMap`, `Smoother`; `timecode::mtc::{mtc_full_frame, mtc_message_for_quarter, quarter_frame_at_sample}`.
- Produces: `pub struct MtcConfig { pub enabled: bool, pub port: Option<String>, pub offset_frames: i32 }`; `Engine::set_mtc(&self, config: MtcConfig)`; `Engine::midi_ports(&self) -> Vec<String>`; `pub const VIRTUAL_PORT_NAME: &str = "Cuebo";`
- Trong `mtc.rs`: `pub trait MidiSink: Send { fn send(&mut self, bytes: &[u8]) -> Result<(), String>; }`; `pub struct MtcSchedule` với `new(rate: FrameRate, engine_rate: u32, origin_frame: u64, offset_frames: i32)`, `locate(&mut self, position: i64) -> [u8; 10]` (full-frame tại vị trí đó), `next(&mut self) -> (i64, [u8; 2])` (vị trí mẫu và quarter-frame kế tiếp).

Hành vi (spec mục 6):
- Đang phát: quarter-frame, bốn cái mỗi khung, tại đúng vị trí mẫu `quarter_frame_at_sample` đổi ngược; thời điểm gửi là `Smoother::nanos_at(vị trí)`.
- Mỗi điểm đứt (bắt đầu phát, seek, tạm dừng, hết nhạc, đổi track): một full-frame mang timecode tại vị trí. Sau full-frame lúc đang phát, quarter-frame chạy lại từ đầu một chu kỳ 8 mảnh (mảnh 0), ở biên chu kỳ đầu tiên từ vị trí đó trở đi. Không phát: không gửi gì thêm.
- `offset_frames` cộng vào timecode gửi đi (kể cả full-frame), quay vòng ở 24 giờ. Pre-roll (vị trí âm) cho timecode đúng như LTC.
- Cổng: `port` là tên cổng ra thật; `None` trên macOS và Linux là tạo cổng ảo `Cuebo`; `None` trên Windows, tên không còn, hoặc mở hỏng: `OutputState::Failed(lý do)`, nhạc không bị ảnh hưởng. `EngineStatus::virtual_midi` là `cfg!(unix)`.
- Luồng gửi tên `cuebo-mtc`, xin mức ưu tiên cao nhất được phép (`thread-priority`), bị từ chối thì vẫn chạy; ngủ bằng `spin_sleep`. Gửi hỏng ba lần liền: `Failed`, luồng dừng.

- [ ] **Step 1: Viết kiểm thử đang hỏng** (đơn vị, không cần cổng MIDI: `MidiSink` giả ghi lại `(thời điểm, byte)`):

```rust
#[test] fn quarter_frames_match_the_timecode_crate()     // 30 fps, origin 01:00:00:00: 16 message đầu == mtc_message_for_quarter(q, origin, rate)
#[test] fn pieces_run_0_to_7_without_gaps()              // 10 giây, mọi rate: mảnh (byte[1] >> 4) đi 0,1,…,7,0,…; vị trí tăng dần
#[test] fn four_quarter_frames_per_frame_at_the_right_samples()
#[test] fn locate_sends_a_full_frame_then_restarts_at_piece_0()   // locate giữa chu kỳ: message kế là mảnh 0, vị trí >= vị trí locate
#[test] fn offset_frames_shift_the_timecode()            // +2 khung: full-frame và quarter-frame đều mang timecode + 2; -2 qua 00:00:00:00 quay vòng
#[test] fn pre_roll_counts_up_like_ltc()                 // vị trí âm: timecode ghép từ 8 mảnh + 2 khung == offset + frame_at_sample(vị trí)
#[test] fn drop_frame_sets_the_rate_bits()               // 29.97: mảnh 7 mang mã rate 2
#[test] fn random_seeks_never_reorder_pieces()           // 500 lần locate ngẫu nhiên (có hạt giống) xen kẽ next: sau mỗi locate là mảnh 0, giữa hai locate mảnh liên tiếp
#[test] fn sender_keeps_jitter_low_on_a_jittery_clock()  // chạy luồng gửi thật 2 giây với mốc rung ±5 ms đẩy vào TimeMap và sink giả:
                                                         // khoảng cách gửi lệch dưới 2 ms ở 99% message; bỏ qua (in cảnh báo) nếu máy không cho ngủ chính xác tới 1 ms
#[test] fn pause_sends_one_full_frame_and_goes_quiet()
#[test] fn a_missing_port_is_reported_not_fatal()        // set_mtc với cổng "no such port": status.mtc là Failed, play vẫn chạy
```

- [ ] **Step 2: Chạy, thấy hỏng.** Expected: lỗi biên dịch.
- [ ] **Step 3: Viết `mtc.rs`** và nối vào `Engine`. Phần `midir` nằm sau `#[cfg(feature = "audio")]`; không có feature thì `set_mtc` bật cho `Failed("không có MIDI trong bản dựng này")`.
- [ ] **Step 4: Chạy lại, ba lần liền.** Expected: PASS. Trên Linux thử tay: bật MTC với cổng ảo trong ví dụ `play` (thêm cờ `--mtc`), `aconnect -l` thấy cổng `Cuebo`; ghi vào báo cáo.
- [ ] **Step 5: Commit.** `feat(engine): gửi MTC, quarter-frame khi phát và full-frame khi nhảy vị trí`

### Task 6: Art-Net

**Files:**
- Create: `crates/engine/src/outputs/{artnet.rs,net.rs}`; sửa `engine.rs`, `lib.rs`

**Interfaces:**
- Consumes: `TimeMap`, `Smoother`; `timecode::artnet::{artnet_timecode_packet, ARTNET_PORT}`.
- Produces: `pub enum ArtnetTarget { Broadcast, Unicast(Ipv4Addr) }`; `pub struct ArtnetConfig { pub enabled: bool, pub interface: Option<String>, pub target: ArtnetTarget, pub offset_frames: i32 }`; `Engine::set_artnet(&self, config: ArtnetConfig)`; `pub struct InterfaceInfo { pub name: String, pub address: Ipv4Addr, pub broadcast: Ipv4Addr }`; `pub fn interfaces() -> Vec<InterfaceInfo>` (IPv4, bỏ loopback).
- Trong `artnet.rs`: `pub trait PacketSink: Send { fn send(&mut self, packet: &[u8; 19]) -> Result<(), String>; }`; `pub struct ArtnetSchedule` với `new(rate, engine_rate, origin_frame, offset_frames)`, `locate(&mut self, position: i64) -> [u8; 19]`, `next(&mut self) -> (i64, [u8; 19])`; `pub(crate) fn destination(config: &ArtnetConfig, interfaces: &[InterfaceInfo], port: u16) -> Result<(Ipv4Addr /*bind*/, SocketAddrV4), String>`.

Hành vi:
- Đang phát: mỗi khung một gói tại biên khung (`sample_at_frame`), `stream_id` 0, timecode = offset + khung + `offset_frames`, quay vòng 24 giờ.
- Mỗi điểm đứt: một gói mang vị trí tại đó (đây là "gói vị trí cuối" khi tạm dừng); không phát thì không gửi gì thêm.
- Đích: broadcast với giao diện đã chọn là địa chỉ broadcast của giao diện đó, socket buộc vào địa chỉ của giao diện; broadcast không chọn giao diện là `255.255.255.255`, buộc `0.0.0.0`; unicast là `địa chỉ:6454`. Giao diện đã chọn không còn, hoặc không mở được socket: `Failed`. `enabled: false`: không có socket nào được mở.
- Luồng gửi tên `cuebo-artnet`, cùng cách ngủ và ưu tiên như MTC.

- [ ] **Step 1: Viết kiểm thử đang hỏng:**

```rust
#[test] fn one_packet_per_frame_with_the_frame_timecode()   // mọi rate, 3 giây: gói thứ i == artnet_timecode_packet(offset + i, rate, 0), vị trí == sample_at_frame(i)
#[test] fn locate_reports_the_position_once()
#[test] fn offset_frames_shift_and_wrap()
#[test] fn pre_roll_counts_up_like_ltc()
#[test] fn broadcast_uses_the_interface_broadcast_address()  // destination: giao diện 192.168.1.10/24 -> bind 192.168.1.10, đích 192.168.1.255:6454
#[test] fn broadcast_without_an_interface_is_limited_broadcast()
#[test] fn unicast_goes_to_the_address()
#[test] fn a_vanished_interface_is_an_error()
#[test] fn packets_arrive_over_loopback()                    // nghe ở 127.0.0.1:cổng ngẫu nhiên, gửi unicast tới đó 1 giây ở 30 fps:
                                                             // nhận 28..=32 gói, timecode liên tiếp, byte đầu "Art-Net\0"
#[test] fn disabled_sends_nothing()                          // enabled false, play 300 ms: không gói nào tới
#[test] fn pause_sends_one_last_packet()
```

- [ ] **Step 2: Chạy, thấy hỏng.** Expected: lỗi biên dịch.
- [ ] **Step 3: Viết `net.rs` (bằng `if-addrs`) và `artnet.rs`.** Cổng đích là tham số nội bộ để kiểm thử dùng cổng ngẫu nhiên; mã ngoài kiểm thử luôn dùng `ARTNET_PORT`.
- [ ] **Step 4: Chạy lại, ba lần liền.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(engine): gửi Art-Net timecode, broadcast hoặc tới một địa chỉ`

### Task 7: Vỏ Tauri: lệnh, sự kiện, áp cài đặt, chặn ngủ

Bắt đầu sau khi điều phối đã gộp Task 8 vào nhánh này.

**Files:**
- Create: `app/src-tauri/src/{audio.rs,awake.rs}`
- Modify: `app/src-tauri/src/{lib.rs,commands.rs}`, `app/src-tauri/Cargo.toml`

**Interfaces:**
- Consumes: `cuebo_engine::*` (Task 1 đến 6); `settings::{Settings, AudioOutput, TimecodeSettings, ChannelSource}` (Task 8).
- Produces: các lệnh và sự kiện đúng mục "Hợp đồng giữa giao diện và lõi". Mã lỗi mới của `CommandError`: không có; các lệnh này không hỏng (vấn đề đi qua `EngineStatus`).

`Cargo.toml` của vỏ: `cuebo-engine = { path = "../../crates/engine", default-features = false }`, `timecode = { path = "../../crates/timecode" }`, `keepawake = "0.6"`; features `default = ["audio"]`, `audio = ["cuebo-engine/audio"]`.

- `audio.rs`: `pub struct AudioHost` (giữ `Engine` và cài đặt đang áp), đăng ký bằng `app.manage` trong `setup`; lõi được tạo với hàm sự kiện gọi `app.emit("transport://state", …)` và `app.emit("engine://status", …)`. `pub fn apply(host: &AudioHost, before: Option<&Settings>, after: &Settings)`: lúc khởi động (`before` là `None`) áp tất cả; trong `settings_save` chỉ áp phần khác đi: thiết bị, định tuyến của thiết bị đang mở (`routes[tên]`, thiếu thì `default_routing`), mức, MTC, Art-Net. Art-Net unicast mà `address` không phải IPv4: không bật, trạng thái `failed` với câu báo.
- `awake.rs`: giữ một `keepawake` khi trạng thái là `playing`, nhả khi khác; xin không được thì bỏ qua, không báo lỗi. Nếu `keepawake` cần thư viện hệ thống mà CI Linux chưa cài thì chọn cách khác cùng tác dụng và báo điều phối.
- Thoát ứng dụng: `Engine` bị hủy trước khi tiến trình kết thúc (không để luồng âm thanh chạy khi cửa sổ đã đóng).

- [ ] **Step 1: Viết kiểm thử đang hỏng** trong `audio.rs` (không cần Tauri chạy):

```rust
#[test] fn transport_event_has_the_contract_shape()
// serde_json::to_value(payload) == json!({"seq": 3, "status": "playing", "trackId": "t1", "positionSamples": 4800, "sampleRate": 48000})
#[test] fn status_event_has_the_contract_shape()          // device null, problem {code:"noDevice",message:…}, mtc {state:"off",message:null}, virtualMidi
#[test] fn problems_map_to_their_codes()                  // NoDevice, DeviceOpen, DeviceLost, Media
#[test] fn engine_track_converts_to_a_track_spec()        // frameRate "29.97" -> FrameRate::F2997Df; mediaPath null -> media None; frameRate lạ -> track bị từ chối (coi như null)
#[test] fn routing_comes_from_the_device_entry_or_the_default()
#[test] fn levels_come_from_both_sections()               // volumeDb từ audioOutput, mức và mute từ timecode.ltc; -60 dB -> âm lượng 0
#[test] fn only_changed_parts_are_applied()               // apply với before == after: không lệnh nào tới lõi (đếm bằng một lõi giả sau trait)
#[test] fn a_bad_unicast_address_turns_artnet_off_with_a_message()
#[test] fn the_machine_is_kept_awake_only_while_playing()   // awake.rs với một hàm xin giả: Playing -> giữ 1, Paused/Stopped -> 0; hàm xin báo lỗi -> không panic
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `pnpm --dir app build && cargo test -p cuebo --release`. Expected: lỗi biên dịch.
- [ ] **Step 3: Viết `audio.rs`, `awake.rs`**, đăng ký lệnh trong `lib.rs`, gọi `audio::apply` trong `settings_save` và trong `setup`.
- [ ] **Step 4: Kiểm Rust đầy đủ** (cả hai lượt `--no-default-features`), rồi `pnpm --dir app tauri build --no-bundle`. Expected: tất cả 0 lỗi.
- [ ] **Step 5: Commit.** `feat(app): lệnh và sự kiện của lõi phát, áp cài đặt Audio Output và Timecode`

---

## Mốc B: giao diện và tài liệu (nhánh `feat/audio-ui`)

### Task 8: Mô hình cài đặt: Audio Output và Timecode

**Files:**
- Modify: `app/src-tauri/src/settings.rs`, `app/src/backend/port.ts`, `app/src/backend/memory.ts`, `app/src/settings/store.ts` (nếu cần)
- Create: `fixtures/settings-plan4.json` (bản `settings.json` do bản dựng hiện tại ghi ra, có vài giá trị khác mặc định)
- Test: trong `settings.rs`, `app/src/backend/port.test.ts`, `app/src/settings/store.test.ts`

**Interfaces:**
- Produces (Rust, `pub`): `enum ChannelSource { Mute, Left, Right, Mono, Ltc }` (serde `lowercase`); `struct AudioOutput { device: Option<String>, routes: BTreeMap<String, Vec<ChannelSource>>, volume_db: f64 }`; `struct Ltc { level_db: f64, muted: bool }`; `struct Mtc { enabled: bool, port: Option<String>, offset_frames: i32 }`; `enum ArtnetMode { Broadcast, Unicast }`; `struct Artnet { enabled: bool, interface: Option<String>, mode: ArtnetMode, address: String, offset_frames: i32 }`; `struct TimecodeSettings { ltc: Ltc, mtc: Mtc, artnet: Artnet }`; hai trường mới của `Settings`: `audio_output: AudioOutput`, `timecode: TimecodeSettings` (JSON: `audioOutput`, `timecode`, đúng hình ở mục Hợp đồng).
- Produces (TS): `ChannelSource`, hai mục mới trong `Settings` và `DEFAULT_SETTINGS`.

Sửa giá trị hỏng trong `repaired()`: `volumeDb` ngoài −60..0 về 0; `levelDb` ngoài −40..0 về −18; `offsetFrames` ngoài −30..30 về 0; `routes` quá 32 thiết bị thì xóa hết, mỗi danh sách cắt còn 64 mục; `device`, `port`, `interface` rỗng hoặc dài quá 256 ký tự về `null`; `address` dài quá 64 ký tự về rỗng. Hai mục mới được đọc bằng `section(...)` như các mục cũ, nên một mục hỏng không kéo theo mục khác.

- [ ] **Step 1: Viết kiểm thử đang hỏng:**

```rust
#[test] fn a_plan4_file_keeps_its_values_and_gains_the_new_sections()   // fixtures/settings-plan4.json: recentProjects, language, cues… còn nguyên; audioOutput, timecode là mặc định
#[test] fn new_sections_round_trip()                                     // lưu rồi đọc lại bằng nhau, tên khóa camelCase đúng hợp đồng
#[test] fn out_of_range_audio_values_fall_back()                         // volumeDb 6, levelDb -90, offsetFrames 100
#[test] fn a_broken_timecode_section_leaves_audio_output_alone()         // "timecode": 5
#[test] fn too_many_routes_are_dropped_and_long_ones_cut()
#[test] fn defaults_are_the_documented_ones()                            // device None, volume 0, level -18, không mute, MTC tắt, Art-Net tắt broadcast
```
```ts
it("has defaults for the audio output and timecode sections")           // DEFAULT_SETTINGS khớp bảng mặc định
it("updateSection merges a patch into audioOutput and timecode")
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `cargo test -p cuebo --release settings` và `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 3: Thêm các kiểu, mặc định, `repaired()`, hai dòng `section(...)`.** Bản TS: `MemoryBackend` trả mặc định mới.
- [ ] **Step 4: Kiểm giao diện và kiểm Rust.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): cài đặt Audio Output và Timecode trong settings.json`

### Task 9: `AudioPort` trong backend

**Files:**
- Modify: `app/src/backend/{port.ts,memory.ts,tauri.ts}`
- Test: `app/src/backend/{tauri.test.ts,memory.test.ts}`

**Interfaces:**
- Produces (`port.ts`): các kiểu ở mục Hợp đồng (`AudioDevice`, `NetworkInterface`, `EngineStatus`, `EngineTrack`, `EngineTransportState`, `EngineLevels`, `OutputStatus`), và

```ts
export interface AudioPort {
  devices(): Promise<AudioDevice[]>;
  midiPorts(): Promise<string[]>;
  networkInterfaces(): Promise<NetworkInterface[]>;
  status(): Promise<EngineStatus>;
  onStatus(handler: (status: EngineStatus) => void): () => void;
  onTransport(handler: (state: EngineTransportState) => void): () => void;
  load(seq: number, track: EngineTrack | null): void;
  play(seq: number): void;
  pause(seq: number): void;
  seek(seq: number, positionSamples: number): void;
  setReturnToStart(seq: number, enabled: boolean): void;
  setLevels(levels: EngineLevels): void;
}
```
  và trường mới của `Backend`: `readonly audio: AudioPort | null` (`null` trong `MemoryBackend`: không có lõi).

- `TauriBackend.audio` gọi đúng tên lệnh và tên sự kiện của hợp đồng, qua `invoke` và `listen` của `@tauri-apps/api` (`listen` từ `@tauri-apps/api/event`). Lệnh transport không chờ kết quả; lệnh hỏng thì ghi `console.error`, không ném ra giao diện. Hàm hủy đăng ký gọi được trước khi `listen` kịp xong.

- [ ] **Step 1: Viết kiểm thử đang hỏng** theo cách `tauri.test.ts` đang giả `invoke`:

```ts
it("sends each transport command with its seq")      // load -> invoke("transport_load", { seq: 1, track }), seek -> ("transport_seek", { seq: 2, positionSamples: 480 })
it("asks for devices, MIDI ports, interfaces and status by their command names")
it("passes transport and status events to the handlers")   // listen("transport://state"), listen("engine://status")
it("stops listening when unsubscribed, even before listen resolves")
it("sends levels without a seq")
it("memory backend has no audio port")
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 3: Viết.**
- [ ] **Step 4: Kiểm giao diện.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): cổng AudioPort nối giao diện với lõi phát`

### Task 10: Transport chạy bằng lõi

**Files:**
- Create: `app/src/transport/{engine.ts,engineStatus.ts,index.ts}`, `app/src/transport/engine.test.ts`
- Modify: `app/src/transport/{port.ts,hooks.ts,mock.ts}`, `app/src/main.tsx`, `app/src/services.tsx`, các kiểm thử dựng `LoadedTrack`

**Interfaces:**
- Consumes: `AudioPort` (Task 9).
- Produces:
  - `LoadedTrack` thêm ba trường bắt buộc: `mediaPath: string | null`, `frameRate: FrameRate`, `offsetFrames: number`. `useSelectedTrack` điền chúng: `mediaPath` là đường dẫn tuyệt đối của file chính khi nhạc đã đọc được, ngược lại `null`.
  - `export function createEngineTransport(audio: AudioPort, now: () => number): Transport & { tick(): void; dispose(): void }`
  - `export function createTransport(backend: Backend, now: () => number): Transport & { tick(): void }` trong `index.ts`: có `backend.audio` thì transport lõi, không thì transport giả. `main.tsx` dùng hàm này.
  - `engineStatus.ts`: `useEngineStatus` (kho Zustand `{ status: EngineStatus | null }`) và `initEngineStatus(audio: AudioPort | null): () => void`, gọi trong `boot`.
  - `TransportState.engine`: `"audio"` khi lõi đang mở thiết bị, `"none"` khi lõi chạy không có thiết bị, `"mock"` khi không có lõi.

Quy tắc của `createEngineTransport` (mỗi quy tắc một kiểm thử):
- Giữ trạng thái cục bộ để `getState()` trả lời ngay. `load`, `seek`, `pause` đổi trạng thái cục bộ ngay theo đúng luật của transport giả rồi gửi lệnh; `play` chỉ gửi lệnh, trạng thái thành `playing` khi lõi báo về.
- Mỗi lệnh transport mang `seq` tăng dần. Sự kiện có `seq` nhỏ hơn `seq` vừa gửi, hoặc `trackId` khác track cục bộ, bị bỏ qua.
- Sự kiện hợp lệ: `status` theo lõi. Vị trí theo lõi khi sự kiện là `playing`, khi `status` vừa đổi, và ở sự kiện đầu tiên mang đúng `seq` của một lệnh `pause` cục bộ. Các trường hợp khác (đang dừng, người dùng vừa seek) giữ vị trí cục bộ.
- Đang phát: `tick()` đoán vị trí = vị trí ở sự kiện gần nhất + thời gian đã trôi × `sampleRate`, kẹp ở cuối track (không tự dừng: chờ lõi báo `stopped`). Sự kiện `playing` mới chỉ đặt lại mốc khi lệch quá 10 ms so với vị trí đang đoán, để kim phát không rung; không bao giờ đi lùi vì một sự kiện lệch dưới 10 ms.
- `seek` lúc đang phát: đặt mốc cục bộ tại vị trí mới ngay.
- `setReturnToStart` gửi lệnh và nhớ cục bộ (cho `pause` cục bộ).
- `engine` trong trạng thái lấy từ `useEngineStatus`: có `device` là `"audio"`, không là `"none"`.

- [ ] **Step 1: Viết kiểm thử đang hỏng** trong `engine.test.ts`, với một `AudioPort` giả ghi lại lệnh và cho phép bắn sự kiện, đồng hồ `now` giả:

```ts
it("load puts the playhead at the pre-roll start and sends the track")
it("seek answers at once and is clamped")
it("play waits for the engine to say playing")
it("moves the playhead between engine events")               // sự kiện playing ở 0, now += 100 ms, tick: 4800 mẫu ở 48 kHz
it("stays at the end until the engine reports stopped")
it("ignores events older than the last command")              // seek seq 5 rồi nhận sự kiện seq 4 ở vị trí cũ: vị trí không đổi
it("ignores events for another track")
it("takes the pause position from the engine")               // pause cục bộ ở 4800, sự kiện paused seq khớp ở 4810: vị trí 4810
it("keeps the sought position when the engine echoes a rounded one")   // dừng, seek 1601, sự kiện stopped cùng seq ở 1602: vẫn 1601
it("does not jitter backwards on small corrections")         // sự kiện playing lệch -3 ms: vị trí không lùi; lệch -50 ms: đặt lại
it("follows an engine pause it did not ask for")             // mất thiết bị: sự kiện paused cùng seq, status thành paused
it("return to start moves a local pause back")
it("reports engine none without a device and audio with one")
it("dispose stops listening")
```
  và trong `hooks` (kiểm thử sẵn có của transport): `LoadedTrack` mang `mediaPath`, `frameRate`, `offsetFrames`; track thiếu file có `mediaPath` null.

- [ ] **Step 2: Chạy, thấy hỏng.** Expected: FAIL.
- [ ] **Step 3: Viết.** Sửa mọi chỗ dựng `LoadedTrack` trong kiểm thử cho đủ trường.
- [ ] **Step 4: Kiểm giao diện.** Expected: PASS; số kiểm thử cũ không giảm.
- [ ] **Step 5: Commit.** `feat(app): transport chạy bằng lõi phát, kim phát đi theo đồng hồ âm thanh`

### Task 11: Thanh dưới: âm lượng, mức LTC, tắt LTC, dòng báo

**Files:**
- Modify: `app/src/panels/{TransportBar.tsx,transport.css,TransportBar.test.tsx}`, `app/src/i18n/{en.json,vi.json}`

**Interfaces:**
- Consumes: `useEngineStatus`, `Backend.audio`, cài đặt `audioOutput.volumeDb`, `timecode.ltc`.

Thêm vào cuối thanh, theo hình ở spec mục 7 (`OUT ━━●━  LTC ━●━ 0dB`):
- Thanh trượt `OUT` (âm lượng nhạc): −60 đến 0, bước 1, nhãn trợ năng "Music volume" / "Âm lượng nhạc", bên cạnh là số dB (`-12 dB`; ở −60 hiện `Off` / `Tắt`).
- Thanh trượt `LTC` (mức LTC): −40 đến 0, bước 1, nhãn "LTC level" / "Mức LTC", bên cạnh là số dB.
- Nút bật tắt LTC (`aria-pressed`), nhãn "Mute LTC" / "Tắt LTC".
- Khi đang kéo: mỗi lần đổi gọi `audio.setLevels(...)` với cả ba giá trị hiện tại, **không** ghi cài đặt. Ghi cài đặt (`updateSection`) một lần khi nhả chuột, nhả phím hoặc rời ô. Nút tắt LTC ghi ngay.
- Không có `backend.audio`: ba điều khiển bị vô hiệu.
- Dòng báo (`transport-notice`): `engine === "mock"` giữ câu `transport.noEngine`; `engine === "none"` hiện theo `problem.code`: `noDevice` "No audio device: playing silently" / "Không có thiết bị âm thanh: đang phát im lặng"; `deviceOpen` "Cannot open the audio device: playing silently" / "Không mở được thiết bị âm thanh: đang phát im lặng"; `deviceLost` "Audio device disconnected: paused" / "Thiết bị âm thanh đã ngắt: đã tạm dừng". `problem.code === "media"` (ở bất kỳ `engine` nào): "Cannot play this track's audio file" / "Không phát được file nhạc của track này". Câu chi tiết từ lõi (`message`) nằm trong `title` của dòng báo.

- [ ] **Step 1: Viết kiểm thử đang hỏng:**

```ts
it("sends levels while dragging and saves once on release")   // 5 lần change: 5 lần setLevels, 0 lần saveSettings; pointerup: 1 lần saveSettings với volumeDb cuối
it("shows Off at -60 dB")
it("toggles LTC mute, saves it and tells the engine")
it("disables the level controls without an engine")
it("explains a missing device, a lost device and an unplayable file")
it("keeps the no-engine notice for the mock transport")
```

- [ ] **Step 2: Chạy, thấy hỏng.** Expected: FAIL.
- [ ] **Step 3: Viết.** Kiểm thử i18n sẵn có (`i18n.test.ts`) phải qua: hai file cùng bộ khóa.
- [ ] **Step 4: Kiểm giao diện.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): âm lượng nhạc, mức LTC và nút tắt LTC trên thanh dưới`

### Task 12: Cài đặt: mục Audio Output và Timecode

**Files:**
- Create: `app/src/panels/{AudioSettings.tsx,TimecodeSettings.tsx,AudioSettings.test.tsx,TimecodeSettings.test.tsx}`
- Modify: `app/src/panels/{SettingsDialog.tsx,settings.css,ui.ts}`, `app/src/shortcuts/{keymap.ts,actions.ts}`, `app/src/i18n/{en.json,vi.json}`

**Interfaces:**
- Consumes: `AudioPort`, `useEngineStatus`, `updateSection`.
- Produces: thứ tự mục trong cửa sổ cài đặt: Cues, Tracks, Shortcuts, Backup, Audio Output, Timecode, Language. Hành động phím mới `openAudioSettings`, mặc định `Mod+Shift+,`, mở cửa sổ cài đặt ở mục Audio Output; gán lại được như các phím khác.

**Audio Output** ("Audio Output" / "Đầu ra âm thanh"):
- Chọn thiết bị: "System default" / "Mặc định của hệ điều hành" (`device: null`) rồi từng thiết bị dạng `tên (N ch)`. Thiết bị đã lưu không có trong danh sách vẫn hiện, kèm "(not connected)" / "(chưa kết nối)". Danh sách được hỏi lại mỗi lần mở mục và khi bấm nút "Refresh" / "Làm mới".
- Dòng trạng thái: đang dùng thiết bị nào, bao nhiêu kênh, tần số mẫu; hoặc câu báo như ở Task 11.
- Bảng định tuyến: mỗi kênh của thiết bị đang mở một dòng "Channel N" / "Kênh N" với ô chọn năm giá trị: `Mute`, `Track Audio Left`, `Track Audio Right`, `Track Audio Mono`, `LTC` (vi: `Tắt`, `Nhạc kênh trái`, `Nhạc kênh phải`, `Nhạc mono`, `LTC`). Đổi một ô ghi cả danh sách vào `routes[tên thiết bị]`. Chưa có mục cho thiết bị thì hiện định tuyến mặc định. Không có thiết bị đang mở thì không có bảng.
- "Restore Defaults": `device` về `null`, xóa `routes` của thiết bị đang mở, `volumeDb` về 0.

**Timecode:**
- LTC: mức (cùng giá trị với thanh dưới) và ô tắt.
- MTC: ô bật; ô chọn cổng: khi `virtualMidi` là true thì lựa chọn đầu là "Cuebo (virtual port)" / "Cuebo (cổng ảo)" (`port: null`), sau đó các cổng thật; khi false thì chỉ có cổng thật và một dòng gợi ý "Windows has no virtual MIDI ports. Install loopMIDI and choose its port here." / "Windows không có cổng MIDI ảo. Cài loopMIDI rồi chọn cổng của nó ở đây."; ô "Offset (frames)" / "Offset (khung)" −30 đến 30; dòng trạng thái theo `status.mtc` ("Off", "Sending", lỗi kèm `message`).
- Art-Net: ô bật; ô chọn giao diện mạng: "Automatic" / "Tự chọn" (`null`) rồi `tên (địa chỉ)`; hai lựa chọn "Broadcast" và "One address" / "Một địa chỉ"; ô địa chỉ IP chỉ hiện với "One address", giá trị không phải IPv4 thì ô báo lỗi và **không** được ghi; ô Offset như MTC; dòng trạng thái theo `status.artnet`.
- "Restore Defaults": cả mục `timecode` về mặc định.

- [ ] **Step 1: Viết kiểm thử đang hỏng:**

```ts
// AudioSettings.test.tsx
it("lists the devices and marks a saved one that is gone")
it("saves the chosen device")
it("shows one routing row per channel of the open device, with the default routing")
it("saves a routing change under the device name")
it("has no routing table without a device")
it("restores the defaults")
// TimecodeSettings.test.tsx
it("offers the virtual port first where the system has one")
it("shows the loopMIDI hint and no virtual port on Windows")   // virtualMidi false
it("saves the MTC port, offset and switch")
it("does not save an address that is not IPv4")               // "300.1.1.1", "abc": không gọi saveSettings, ô có aria-invalid
it("hides the address field for broadcast")
it("shows why an output failed")
it("clamps offsets to -30..30")
// SettingsDialog.test.tsx, keymap
it("Mod+Shift+, opens the settings on Audio Output")
```

- [ ] **Step 2: Chạy, thấy hỏng.** Expected: FAIL.
- [ ] **Step 3: Viết**, theo cách các mục sẵn có trong `SettingsDialog.tsx` dùng `updateSection`.
- [ ] **Step 4: Kiểm giao diện.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): mục cài đặt Audio Output và Timecode`

### Task 13: Tài liệu

**Files:**
- Modify: `CHANGELOG.md`, `README.md`, `docs/user-guide.md`, `docs/vi/huong-dan-su-dung.md`, `docs/known-differences.md`, `docs/roadmap.md`
- Create: `docs/hardware-checklist.md`

- [ ] **Step 1: Hướng dẫn sử dụng, cả hai ngôn ngữ, cùng nội dung:** phát nhạc; chọn thiết bị và gán kênh, có ví dụ máy 2 kênh (kênh 1 Track Audio Mono, kênh 2 LTC) và ví dụ card nhiều kênh; âm lượng, mức LTC, tắt LTC trên thanh dưới; MTC (cổng ảo `Cuebo` trên macOS và Linux; trên Windows cần cài loopMIDI rồi chọn cổng của nó); Art-Net (broadcast hay một địa chỉ, chọn giao diện mạng, cổng UDP 6454); offset từng đường ra tính bằng khung; điều gì xảy ra khi tạm dừng, khi nhảy vị trí, khi thiết bị bị rút; máy không ngủ khi đang phát; track dài quá 90 phút chưa phát được.
- [ ] **Step 2: `docs/known-differences.md`:** thêm các giá trị tự chọn ở Global Constraints vào "Assumed defaults"; gỡ dòng "Settings has no Audio Output or Timecode section yet." và các dòng nói chưa có tiếng, chưa gửi timecode; thêm vào "Not there yet": ASIO, đồng hồ đo mức, vòng lặp A–B, hết track tự chuyển, Show Mode, track dài quá 90 phút.
- [ ] **Step 3: `docs/roadmap.md`:** ba dòng Audio playback, Timecode out, Channel routing của 1A thành đã xong, kèm ghi chú rằng việc đo trên máy Windows và macOS thật (giai đoạn 0 và `docs/hardware-checklist.md`) còn chờ.
- [ ] **Step 4: `docs/hardware-checklist.md`** (tiếng Anh, danh sách đánh dấu, theo spec mục 10): LTC vào một thiết bị nhận; MTC vào một phần mềm nhận; Art-Net vào một bàn điều khiển hoặc phần mềm onPC; phát liên tục 30 phút không trôi; máy 2 kênh với nhạc mono và LTC; card nhiều kênh; rút thiết bị lúc đang phát rồi cắm lại; mỗi mục ghi cách làm và kết quả mong đợi; có chỗ ghi hệ điều hành, thiết bị, ngày.
- [ ] **Step 5: `CHANGELOG.md`** (mục *Unreleased*, "Added"): phát nhạc; LTC, MTC, Art-Net; gán kênh; hai mục cài đặt; điều khiển mức trên thanh dưới. `README.md`: sửa câu nói ứng dụng chưa có tiếng.
- [ ] **Step 6: Kiểm:** không file nào chứa từ "CuePoints" ngoài những chỗ đã có trước; không có tên hay email cá nhân. Commit: `docs: phát nhạc, timecode ra, gán kênh; danh sách kiểm trên máy thật`

---

## Mốc C: ghép và kiểm

### Task 14: Ghép hai nhánh, kiểm trên bản dựng, bàn giao

Điều phối làm; lỗi tìm ra được giao lại cho người viết phần đó.

- [ ] **Step 1:** Gộp `feat/audio-ui` vào `feat/audio-engine` (`git merge --no-ff --signoff`). Chạy sáu lệnh kiểm, hai lượt `--no-default-features`, và `pnpm --dir app tauri build --no-bundle`. Expected: 0 lỗi.
- [ ] **Step 2: Kiểm trên bản dựng Linux** (Xvfb + WebDriver, `cuebo-kiro/linux-check`), với track có nhạc:
  - Bấm Play: kim phát chạy, đồng hồ timecode chạy, dòng báo đúng với việc máy có hay không có thiết bị; Pause, kéo thanh tiến độ, Play ở cuối track, đổi track lúc đang phát.
  - Art-Net: bật, một địa chỉ `127.0.0.1`, một chương trình Python nghe UDP 6454 đếm gói trong 10 giây: số gói bằng frame rate × 10 (±2), timecode liên tiếp, khoảng cách gói lệch dưới 5 ms ở 99%; Pause: đúng một gói rồi im; tắt Art-Net: không gói nào.
  - MTC: bật với cổng ảo, `aseqdump` nhận quarter-frame đúng thứ tự mảnh, full-frame khi nhảy vị trí.
  - LTC: nếu máy có thiết bị thì định tuyến `[Mono, LTC]` và nghe thử; việc giải mã lại từng khung đã có ở kiểm thử ngoại tuyến của Task 2.
  - Bật cả LTC, MTC và Art-Net cùng lúc trong 60 giây: cả ba cùng chạy, không đường nào báo hỏng.
  - Cài đặt: hai mục mới đọc và ghi đúng `settings.json`; file cài đặt cũ không mất gì; `Ctrl+Shift+,` mở đúng mục.
  - Hiệu năng không lùi: bảng 5.000 cue, các số đo ở kế hoạch 4 (`perf.py`) không chậm hơn 20%.
- [ ] **Step 3:** Rà cả nhánh theo năm mục Review Focus; ghi quyết định và việc để lại vào sổ.
- [ ] **Step 4:** Báo chủ dự án: việc đã xong, việc chờ máy thật (Windows, macOS, `docs/hardware-checklist.md`), và hỏi có gộp vào `main` không.

## Để lại cho kế hoạch sau

- **1B:** hành vi hết track (dừng, tự phát track kế, chuyển rồi chờ), nạp sẵn track kế để chuyển không hụt, Show Mode.
- **ASIO** trên Windows: chỉ kéo vào khi giai đoạn 0 cho thấy WASAPI không mở đủ kênh.
- **Phát theo dòng** cho file dài (bỏ giới hạn 90 phút), chọn tần số mẫu của thiết bị, đồng hồ đo mức, âm thử từng kênh, vòng lặp A–B.
- **Giai đoạn 0 trên máy thật:** `tc-probe` chưa được chạy trên Windows và macOS. Lõi này dùng cùng cách mở thiết bị với `tc-probe`; nếu giai đoạn 0 cho kết quả xấu thì phần `device.rs` là chỗ phải sửa, phần còn lại không phụ thuộc thiết bị.
