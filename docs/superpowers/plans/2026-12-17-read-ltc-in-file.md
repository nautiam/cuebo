# Kế hoạch 9: đọc LTC có sẵn trong file nhạc

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Cuebo nhận ra kênh LTC ghi sẵn trong file nhạc, gợi ý frame rate và offset của track từ LTC đó, và bỏ kênh đó khỏi nhạc, waveform và file xuất.

**Architecture:**
- Bộ quét thuần `LtcScanner` trong gói `timecode` chạy một `LtcDecoder` cho mỗi kênh, gom khung thành đoạn, đo rate và tính offset.
- Gói `media` đọc file, chạy bộ quét; bước phân tích waveform dò sẵn 30 giây đầu.
- Track có thêm `ltc_channels` (lược đồ file v4). Lõi phát, waveform và xuất âm thanh bỏ các kênh đó.
- Cuebo vẫn tự tạo LTC từ offset: không phát lại LTC của file.

**Tech Stack:** Rust (`timecode`, `media`, `project`, `engine`, vỏ Tauri `cuebo`), React 19 + TypeScript + Zustand + i18next, Vitest.

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md` mục 6 (LTC khóa với nhạc ±1 mẫu) và mục 9 giai đoạn 3 ("đọc LTC có sẵn trong file"). Đề xuất chi tiết: `cuebo-kiro/plan9-ltc-input.md` (W1, ngoài repo).

## Global Constraints

- Không phát lại LTC của file. LTC, MTC và Art-Net vẫn sinh từ offset của track như hiện nay.
- Hỏi khi thêm file, như CuePoints: một câu cho cả lượt, mặc định "Không có LTC" (chủ dự án quyết 17/12). Dòng báo trong `TrackDetails` là lưới an toàn khi đã chọn "Không có LTC" mà bộ dò vẫn thấy LTC.
- Rate hỗ trợ giữ nguyên: 24, 25, 29.97 DF, 30. Rate khác chỉ được báo, không tự đổi.
- `SCHEMA_VERSION` lên 4. File v3 mở ra với `ltcChannels` rỗng. File có `schemaVersion` lớn hơn 4 vẫn bị từ chối như hiện nay.
- Không thêm mã lỗi mới. "Không có LTC" là kết quả rỗng, không phải lỗi.
- Không thêm dependency mới, cả Rust lẫn npm.
- Comment ít, ngắn, tiếng Anh, chỉ nói lý do. Commit tiếng Việt, `git commit -s`, không dòng ghi công AI.
- Kiro không chạy cargo. Điều phối chạy kiểm thử Rust cho các task của Kiro.

## Review Focus

1. Đổi `ltcChannels` mà waveform hay nhạc vẫn dùng bản cũ trong cache: khóa cache ở cả TS (`mediaCache`) lẫn lõi phải gồm danh sách kênh bỏ. Kiểm thử ở T2 và T3.
2. File media được nối lại (relink) sang file có ít kênh hơn, nên `ltcChannels` chỉ tới kênh không tồn tại: không panic, kênh lạ bị bỏ qua, nhạc phát như thường. Kiểm thử ở T2.
3. Undo sau khi bấm Áp dụng phải trả lại cùng lúc rate, offset, kênh và vị trí cue. Kiểm thử ở T4b.
4. Đóng hộp hay xóa track khi đang quét: kết quả đến muộn bị bỏ, không ghi vào track khác. Kiểm thử ở T4b.
5. Nhạc thường (trống, bass) bị nhận nhầm là LTC: phải đủ 25 khung liền nhau mới khóa. Kiểm thử ở T1 (ca 6).

---

## Phân công và thứ tự

| Task | Ai | Phụ thuộc | Nhánh / worktree |
|---|---|---|---|
| T1 Bộ quét thuần | W1 (chuyển từ W0 17/12) | — | `feat/ltc-scan` / `cuebo-kiro/p9-scan` |
| T2 `ltc_channels`: model v4, lõi, xuất | W1 | — | `feat/ltc-channels` / `cuebo-kiro/p9-core` |
| T4a Docs | Kiro | — | `feat/ltc-docs` / `cuebo-kiro/p9-docs` |
| T3a Quét trong `media`, lệnh Tauri (phần Rust của Task 3) | W1 | T1, T2 | `feat/ltc-media` / `cuebo-kiro/p9-media` |
| T3b Cổng TS, bản giả, `mediaCache`, `Track.ltcChannels` (phần TS của Task 3) | Kiro | — (theo Interfaces của Task 3) | `feat/ltc-port` / `cuebo-kiro/p9-port` |
| T4b Giao diện | Kiro | T3b | `feat/ltc-ui` / `cuebo-kiro/p9-ui` |
| T5 Khứ hồi xuất → quét | W0 | T2, T3 | `feat/ltc-roundtrip` / `cuebo-kiro/p9-rt` |

Mọi nhánh cắt từ `feat/ltc-in-file`. Điều phối gộp từng task vào `feat/ltc-in-file` sau khi rà.

Review: có đổi lược đồ file, nên điều phối rà từng task rồi một lượt toàn nhánh cuối.

---

### Task 1: Bộ quét LTC thuần (W0)

**Files:**
- Create: `crates/timecode/src/ltc/scan.rs`
- Modify: `crates/timecode/src/ltc/mod.rs` (thêm `pub mod scan;` và `pub use`)

**Interfaces:**
- Consumes: `LtcDecoder::new(sample_rate)`, `LtcDecoder::push(&[f32]) -> Vec<DecodedFrame>` (`timecode`, `drop_frame`, `end_sample`); `Timecode::to_frame_number`, `sample_at_frame`, `wrap_frame`, `FrameRate::exact`.
- Produces:

```rust
pub const MAX_SCAN_CHANNELS: u16 = 8;
pub const LOCK_FRAMES: u64 = 25;
pub const MAX_RUNS: usize = 256;
pub const MAX_JUMPS: usize = 8;

pub struct LtcScanner { .. }
impl LtcScanner {
    pub fn new(sample_rate: u32, channels: u16) -> Self; // channels > 8: only the first 8 are scanned
    pub fn push_interleaved(&mut self, block: &[f32]);
    pub fn locked(&self) -> bool;             // some channel has a run of >= LOCK_FRAMES
    pub fn finish(self) -> Vec<ChannelLtc>;   // locked channels only, ascending channel order
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelLtc {
    pub channel: u16,
    pub runs: Vec<LtcRun>,   // runs shorter than LOCK_FRAMES are dropped
    pub truncated: bool,     // more than MAX_RUNS runs were seen
    pub rate: MeasuredRate,
    pub frames: u64,         // sum of runs[i].frames
    pub fps_milli: u32,      // measured on the longest run, even when rate is Known
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LtcRun {
    pub start_sample: u64,   // first sample of the run's first frame
    pub end_sample: u64,     // end_sample of the run's last frame
    pub first: Timecode,
    pub drop_frame: bool,
    pub frames: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MeasuredRate {
    Known(FrameRate),
    Other { fps_milli: u32, drop_frame: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct OffsetSuggestion {
    pub offset_frames: u64,  // timecode at sample 0 of the file, wrapped at 24 h
    pub phase_samples: i32,  // file frame boundary minus Cuebo frame boundary
    pub consistent: bool,
    pub jumps: Vec<u64>,     // start_sample of runs whose offset differs, at most MAX_JUMPS
}

pub fn suggest_offset(ltc: &ChannelLtc, sample_rate: u32, rate: FrameRate) -> OffsetSuggestion;
```

**Quy tắc (đã quyết, implementer không tự chọn lại):**

- **Gom đoạn.** Khung kế nối vào đoạn đang mở khi cả hai đúng:
  - (a) `end_sample` cách khung trước không quá 1,5 lần trung vị khoảng cách khung của đoạn. Đoạn còn dưới 3 khung thì dùng khoảng cách đầu tiên.
  - (b) nhãn bằng `next_label(trước, nominal, drop_frame)`.
  Sai một trong hai thì mở đoạn mới.
  - `next_label`: tăng `frames`; tới `nominal` thì về 0 và tăng giây, phút, giờ; giờ quấn ở 24. Với `drop_frame`, khi sang phút mới mà phút không chia hết cho 10, khung bắt đầu từ 2.
  - `nominal` lấy bằng số khung lớn nhất thấy được trên kênh đó + 1, làm tròn lên 24, 25 hay 30. Thấy 24 trở lên mà chưa tới 25 thì là 25; thấy 25 trở lên là 30.
  - Gom một lần khi `finish`, trên danh sách khung đã giải. Mỗi kênh giữ tối đa 600 000 khung (khoảng 5,5 giờ ở 30 fps); quá thì bỏ phần còn lại và đặt `truncated`.
- **`start_sample` của đoạn** = `end_sample` của khung đầu − độ dài một khung, làm tròn về mẫu gần nhất. Độ dài khung lấy từ rate đo được: `sample_rate × 1000 / fps_milli`.
- **Đo rate** trên đoạn dài nhất: `fps = (frames − 1) × sample_rate / (end_last − end_first)`.
  - Khớp `Known` khi lệch nominal trong ±0,02 %: 24 → F24, 25 → F25, 29,97 cùng `drop_frame` → F2997Df, 30 không `drop_frame` → F30.
  - Còn lại là `Other { fps_milli: round(fps × 1000), drop_frame }`.
- **Gợi ý offset.** Lấy đoạn đầu, gọi `n` = `first.to_frame_number(rate)` và `s` = `start_sample`.
  - `idx` = biên khung Cuebo gần `s` nhất. Dùng phép làm tròn trên `s × num / (den × sample_rate)` theo số nguyên, không dùng f64.
  - `offset = wrap_frame(n − idx)` và `phase = s − sample_at_frame(idx)`.
  - Với mỗi đoạn sau, so theo vị trí, không so offset tính lại. Gọi `n_k` là số khung của khung đầu đoạn và `start_k` là `start_sample` của nó. Vị trí dự kiến là `expected_k = sample_at_frame(n_k − offset_đầu) + phase_đầu`. Nếu `|start_k − expected_k| > nửa khung` thì đoạn đó là nhảy: đưa `start_k` vào `jumps` (tối đa 8) và đặt `consistent = false`. Lý do: phase gần ±nửa khung cộng nhiễu 1 mẫu không được tạo nhảy giả.

- [ ] **Step 1: Viết kiểm thử (đỏ).** Trong `scan.rs` `#[cfg(test)]`, dựng fixture bằng `render_ltc`. Một hàm phụ `ltc(seconds, from_frame, sr, rate, first_sample, level_dbfs) -> Vec<f32>` và một hàm interleave. Tên và khẳng định:
  1. `every_supported_rate_and_sample_rate_is_measured_exactly`: {F24, F25, F2997Df, F30} × {44100, 48000, 96000}, 10 s từ 01:00:00:00, `first_sample = 0`. Ra `rate == Known(r)`, `offset == 01:00:00:00`, `|phase| <= 1`, `runs.len() == 1`, `consistent`.
  2. `a_file_starting_mid_frame_reports_its_phase`: `first_sample` = 37 và = nửa khung. Offset là biên gần nhất, phase đúng ±1 mẫu.
  3. `leading_silence_is_extrapolated_back_to_sample_zero`: 3,5 s im rồi LTC từ 01:00:00:00 tại 25 fps. `offset == 01:00:00:00 − round(3,5 × 25)` khung, `runs[0].start_sample` trễ 0 hoặc 1 khung so với 3,5 × sr (±1 mẫu), vì bộ giải mã cần một khung để bắt nhịp sau im lặng.
  4. `inverted_polarity_gives_the_same_result`.
  5. `quiet_ltc_still_locks`: −6, −18, −40, −60 dBFS. Thêm −60 dBFS cộng nhiễu LCG hạt giống cố định ở −80 dBFS: khóa, `frames` bằng số khung dựng ±1.
  6. `noise_and_music_never_lock`: 60 s nhiễu trắng −20 dBFS với ba hạt giống, và 60 s tổng ba sin 110/220/330 Hz cộng nhiễu: `finish()` rỗng.
  7. `a_jump_is_reported`: 5 s từ 01:00:00:00 rồi 5 s từ 02:00:00:00 ở 25 fps. Ra 2 đoạn, `!consistent`, `jumps == [5 × sr ± một khung]`.
  8. `a_dropout_that_resumes_in_place_is_consistent`: 5 s LTC, 1 s im, rồi LTC tiếp đúng vị trí. Ra 2 đoạn, `consistent`, `jumps` rỗng.
  9. `drop_frame_offsets_cross_minute_marks`: 29.97 DF bắt đầu 00:00:59;20, và một lần qua 00:09:59;20. Offset đúng.
  10. `offsets_wrap_at_midnight`: 23:59:58:00 bắt đầu tại mẫu 3 s, 25 fps. `offset == wrap(23:59:58:00 − 75)`.
  11. `unsupported_rates_are_reported_not_guessed`: F24 dựng ở 48048 đọc như 48000 cho `Other { fps_milli: 23976 ± 1, drop_frame: false }`. F30 ở 48048 cho `Other { fps_milli: 29970 ± 1, drop_frame: false }`.
  12. `only_the_ltc_channel_locks`: 4 kênh (sin, nhiễu, LTC, im). `finish()` chỉ có `channel == 2`.
- [ ] **Step 2:** `cargo test -p cuebo-timecode --release scan`. Expected: không biên dịch được hay FAIL.
- [ ] **Step 3:** Viết `scan.rs` theo các quy tắc trên.
- [ ] **Step 4:** `cargo test -p cuebo-timecode --release`. Expected: mọi test pass, gồm 12 test mới. Rồi `cargo clippy -p cuebo-timecode --all-targets -- -D warnings` sạch.
- [ ] **Step 5:** Commit `feat(timecode): bộ quét LTC trong file, đo rate và gợi ý offset`.

### Task 2: `ltc_channels` trong model, lõi phát và xuất âm thanh (W1)

**Files:**
- Modify: `crates/project/src/model.rs` (`Track.ltc_channels: Vec<u16>`, `#[serde(default)]`, camelCase `ltcChannels`), `crates/project/src/io.rs` (`SCHEMA_VERSION = 4`, nhận v1–v4)
- Create: `fixtures/project-v4.cuebo` (có một track `ltcChannels: [1]`)
- Modify: `crates/engine/src/engine.rs` (`TrackSpec.ltc_channels: Vec<u16>`, `#[serde(default)]` nếu `TrackSpec` được giải từ JSON), `crates/engine/src/media.rs` (`load_media` nhận danh sách kênh bỏ), `crates/engine/src/export.rs`, `app/src-tauri/src/audio.rs` (chuyển trường mới)

**Interfaces:**
- Produces:
  - `Track.ltc_channels`, `TrackSpec.ltc_channels`.
  - `pub fn music_channels(channels: u16, ltc: &[u16]) -> MusicLayout` trong `crates/media/src/channels.rs` (vì `engine` phụ thuộc `media`; `cuebo_engine` xuất lại bằng `pub use`), với `enum MusicLayout { Stereo(u16, u16), Mono(u16), Silent }`. Hàm dùng chung cho phát và xuất.
- Quy tắc:
  - Ứng viên nhạc là kênh 0 và 1 (file mono thì chỉ kênh 0), trừ các kênh trong `ltc`.
  - Còn hai kênh thì `Stereo`. Còn một thì `Mono`, ra cả hai bên. Không còn kênh nào thì `Silent`: độ dài giữ nguyên, toàn 0.
  - Kênh trong `ltc` mà file không có thì bỏ qua.
  - Cache `Media` của lõi, nếu có, lấy khóa gồm cả `ltc_channels`.
- Xuất âm thanh: kênh nhạc mono `(L + R) / 2` lấy theo `MusicLayout`. `Mono(c)` là kênh c; `Silent` là 0.

- [ ] **Step 1: Kiểm thử (đỏ):**
  - `project`: `a_v3_file_opens_with_no_ltc_channels`, `ltc_channels_survive_a_save_and_load` (đọc `fixtures/project-v4.cuebo`, lưu, đọc lại, bằng nhau, `schemaVersion == 4`), `a_newer_schema_is_still_refused` (v5).
  - `engine`:
    - `music_channels_drops_the_ltc_channel`: bảng (2, [1]) → Mono(0); (2, [0, 1]) → Silent; (1, [0]) → Silent; (4, [2]) → Stereo(0, 1); (2, [5]) → Stereo(0, 1).
    - `load_media_with_ltc_on_the_right_plays_the_left_on_both_sides`: WAV dựng trong test, trái sin, phải LTC. Mọi mẫu ra: L == R == kênh 0.
    - `a_mono_file_that_is_all_ltc_plays_silence_of_the_same_length`.
    - `export_leaves_the_ltc_channel_out_of_the_music`: xuất `LtcLeft` track có `ltc_channels = [1]`, kênh nhạc bằng kênh 0 nguồn, sai tối đa 1 LSB 24 bit.
  - Kiểm thử cache nếu lõi có cache: hai `TrackSpec` cùng đường dẫn, khác `ltc_channels`, cho nhạc khác nhau.
- [ ] **Step 2:** `cargo test -p cuebo-project -p cuebo-engine --release --no-default-features`. Expected: FAIL.
- [ ] **Step 3:** Cài đặt. Sửa mọi chỗ dựng `Track` hay `TrackSpec` trong Rust (test, fixture, `audio.rs`) với `ltc_channels: vec![]`.
- [ ] **Step 4:** Sáu kiểm tra của CLAUDE.md. Expected: tất cả exit 0. Phía TS chưa gửi trường mới; Rust nhận mặc định rỗng.
- [ ] **Step 5:** Commit `feat(project): lược đồ v4, track ghi các kênh LTC của file` và `feat(engine): bỏ kênh LTC của file khỏi nhạc khi phát và khi xuất`.

### Task 4a: Tài liệu (Kiro)

**Files:** `docs/user-guide.md`, `docs/vi/huong-dan-su-dung.md`, `docs/known-differences.md`, `docs/project-file-format.md`, `docs/roadmap.md`, `docs/parity/vo-ung-dung.md` (dòng "striped media").

- Hướng dẫn: một mục "File có LTC ghi sẵn". Nội dung: dòng báo trong chi tiết track, hộp "Dùng timecode này…" với các cảnh báo nhảy, rớt, lệch biên khung, rate không hỗ trợ và file toàn LTC, nút "Đọc LTC…" và "Dùng lại kênh này làm nhạc" trong hộp track.
- known-differences: không hỏi khi thả file; không phát lại LTC của file; LTC chạy lùi không được nhận; 23.976 và 29.97 không drop chỉ được báo.
- project-file-format: v4 thêm `ltcChannels: number[]` vào track, mặc định rỗng, chỉ số kênh tính từ 0. Thêm dòng lịch sử phiên bản.
- roadmap: đánh dấu "đọc LTC có sẵn trong file" ở giai đoạn 3.
- Không đụng code. Commit `docs: đọc LTC có sẵn trong file (kế hoạch 9)`.

### Task 3: Quét trong `media`, lệnh Tauri, cổng TS (T3a Rust: W1; T3b TS: Kiro)

Task 3 chia đôi để Kiro làm phần TS song song:
- T3a: `crates/media/*` và `commands.rs`.
- T3b: mọi file dưới `app/src/`, kể cả `tauri.ts` đọc phần đuôi byte.

Hai bên theo đúng định dạng byte và DTO dưới đây. Điều phối chạy test Rust cho T3a, và chạy Vitest cho cả hai khi gộp.

**Files:**
- Create: `crates/media/src/ltc.rs`
- Modify: `crates/media/src/peaks.rs`, `crates/media/src/lib.rs`, `app/src-tauri/src/commands.rs` (+ đăng ký lệnh), `app/src/backend/{port,tauri,memory}.ts` và test, `app/src/project/mediaCache.ts`, `app/src/document/model.ts` (`Track.ltcChannels`), chỗ TS dựng `TrackSpec` (gửi `ltcChannels`)

**Interfaces:**
- Consumes: T1 `LtcScanner`, `suggest_offset`; T2 `music_channels`.
- Produces:
  - Rust:
    ```rust
    pub const GIVE_UP_SECONDS: u64 = 60;
    pub const HINT_SECONDS: u64 = 30;
    pub struct LtcReport { pub info: MediaInfo, pub channels: Vec<ChannelLtc>, pub complete: bool }
    pub fn scan_ltc(path: &Path, cancel: &AtomicBool) -> Result<LtcReport, MediaError>;
    pub struct LtcHint { pub channel: u16, pub first: Timecode, pub drop_frame: bool, pub rate: MeasuredRate, pub fps_milli: u32 }
    pub fn analyze(path: &Path, exclude: &[u16], cancel: &AtomicBool)
        -> Result<(MediaInfo, Peaks, Option<LtcHint>), MediaError>;
    ```
    - `scan_ltc` quét cả file, ở sample rate gốc.
    - Sau `GIVE_UP_SECONDS` mà chưa kênh nào khóa thì dừng và trả `channels: []`, `complete: false`.
    - `analyze` với `exclude` rỗng dò `HINT_SECONDS` đầu. Với `exclude` khác rỗng thì không dò và bỏ các kênh đó khỏi trộn mono của waveform theo `music_channels`.
  - Lệnh Tauri:
    - `media_analyze(path, excludeChannels: number[])`: byte cũ giữ nguyên, thêm phần đuôi 15 byte little-endian:
      - `hint_channel u16` (0xFFFF = không có);
      - `hint_frame u64` (số khung trong ngày theo rate gợi ý, 0 khi `Other`);
      - `hint_rate u8` (0 = Other, 1 = 24, 2 = 25, 3 = 29.97 DF, 4 = 30);
      - `hint_fps_milli u32`.
    - `media_scan_ltc(path) -> LtcReportDto`, JSON camelCase:
      `{ sampleRate, channels, complete, found: [{ channel, rate: "24"|"25"|"29.97"|"30"|null, measuredFps, dropFrame, frames, truncated, runs: [{ startSample, timecode, frames }], suggestion: { offsetFrames, phaseSamples, consistent, jumps } | null }] }`.
      - `rate` dùng đúng nhãn rate mà file dự án dùng.
      - `timecode` là chuỗi `HH:MM:SS:FF`, hoặc `;` trước FF khi DF.
      - `runs` trong DTO tối đa 64 phần tử đầu.
  - TS:
    - `analyzeMedia(path, excludeChannels?: number[])` trả `MediaAnalysis` có `ltcHint: { channel, frame, rate: FrameRate | null, measuredFps } | null`.
    - `scanLtc(path): Promise<LtcReport>`.
    - Bản giả trong `memory.ts` cho phép test cài sẵn kết quả.
    - Khóa `mediaCache` = đường dẫn + `ltcChannels` đã sắp xếp.
- [ ] **Step 1: Kiểm thử (đỏ):**
  - `media`: WAV dựng trong test (sin trái + LTC phải; 4 kênh có LTC ở kênh 3; mono toàn LTC).
    - `scan_ltc` tìm đúng kênh.
    - `analyze_hints_the_ltc_channel` có hint đúng kênh và timecode.
    - `analyze_without_the_ltc_channel_draws_only_music`: đỉnh ≤ biên độ sin + 1e-3.
    - `a_file_without_ltc_gives_up_after_the_limit` dùng `tone.wav`: `found` rỗng.
    - `a_cancelled_scan_returns_cancelled`.
  - `cuebo`: `analysis_bytes_carry_the_ltc_hint_tail` (cả hai ca có và không có hint), và DTO quét dùng camelCase.
  - Vitest:
    - đọc phần đuôi hint;
    - DTO giải mã;
    - `mediaCache` xin lại waveform khi `ltcChannels` đổi;
    - `TrackSpec` gửi `ltcChannels`.
- [ ] **Step 2:** chạy, Expected: FAIL.
- [ ] **Step 3:** cài đặt; `media_scan_ltc` chạy trong `spawn_blocking` như `media_analyze`.
- [ ] **Step 4:** Sáu kiểm tra. Expected: exit 0. Đo một WAV 5 phút stereo 48 kHz bản release: thời gian `scan_ltc` / `analyze` ghi vào báo cáo, không chặn.
- [ ] **Step 5:** Commit `feat(media): quét LTC trong file và dò sẵn khi phân tích waveform`, `feat(app): lệnh quét LTC và cổng TS`.

### Task 4b: Giao diện (Kiro)

**Files:** `app/src/project/addFiles.ts` (+ test), Create `app/src/panels/LtcAskDialog.tsx` (+ test), `app/src/panels/TrackDetails.tsx`, `app/src/panels/TrackDialog.tsx`, Create `app/src/panels/LtcDialog.tsx` (+ test), `docs/` (Step 4b), `app/src/document/{tracks,store}.ts` (+ test), `app/src/i18n/{en,vi}.json`

**Interfaces:**
- Consumes: T3 `MediaAnalysis.ltcHint`, `scanLtc`, `Track.ltcChannels`.
- Produces: `applyLtcFromFile(trackId, { rate?: FrameRate, offsetFrames?: number, ltcChannels: number[] })`. Hàm này là một bước undo; đổi rate thì cue xử lý như khi đổi rate trong TrackDialog. Kèm `setTrackLtcChannels(trackId, channels)`.

- **Hỏi khi thêm file**, như CuePoints (chủ dự án quyết 17/12):
  - Chỗ hỏi: `addTracksFromFiles`, dùng cho cả thả file lẫn nút thêm track. Khi có ít nhất một file âm thanh, hỏi một câu cho cả lượt: "Media này có LTC ghi sẵn không?".
  - Hai nút "Không có LTC" (mặc định, nhận focus, Enter và Esc đều chọn nút này) và "Có LTC".
  - "Không có LTC" thì thêm track như hôm nay.
  - "Có LTC" thì thêm track như hôm nay (vẫn một bước undo), rồi mở `LtcDialog` cho các track vừa thêm.
- **Dòng báo** trong `TrackDetails` là lưới an toàn khi người dùng đã chọn "Không có LTC" mà bộ dò vẫn thấy:
  - Điều kiện hiện: có `ltcHint`, `ltcChannels` rỗng, và Show Mode tắt.
  - Chữ: "Kênh {n} có LTC: {timecode}, {fps} fps". Kênh đánh số từ 1 cho người dùng.
  - Nút "Dùng timecode này…".
- **LtcDialog** nhận một danh sách `trackIds`. Một track là trường hợp danh sách có một dòng.
  - Mở ra là gọi `scanLtc` cho từng track, hiện trạng thái đang quét theo dòng.
  - Mỗi dòng hiện: tên track, kênh, timecode đầu, fps đo được, offset gợi ý dạng HH:MM:SS:FF, kèm một ô chọn.
    - Ô bật sẵn khi có đúng một kênh khóa, rate `Known` và `consistent`.
    - Không thấy LTC thì ô tắt, dòng ghi "Không thấy LTC".
  - Ô "Tắt kênh LTC khỏi nhạc và waveform", mặc định bật, dùng chung cho mọi dòng.
  - Cảnh báo:
    - nhảy (vị trí m:ss của jump đầu);
    - rớt mà vẫn liền mạch (thông tin);
    - `|phase| > 0,5 ms`;
    - rate không hỗ trợ: không đổi rate hay offset, chỉ cho tắt kênh;
    - file toàn LTC: nhạc sẽ im.
  - Áp dụng gọi `applyLtcFromFiles([{ trackId, rate?, offsetFrames?, ltcChannels }])` cho các dòng được chọn: cả lượt là MỘT bước undo. `applyLtcFromFile` một track là trường hợp riêng của hàm này.
  - Đóng hộp thì đặt cờ hủy. Kết quả đến sau khi đóng, hoặc của track đã bị xóa, thì bỏ.
- **TrackDialog:** thêm hàng "LTC trong file: Không có / Kênh n", nút "Đọc LTC…" mở LtcDialog, và nút "Dùng lại kênh này làm nhạc" (xóa `ltcChannels`).
- [ ] **Step 1: Kiểm thử Vitest (đỏ):**
  - thêm file hỏi một câu cho cả lượt. "Không có LTC" là mặc định, Enter và Esc đều chọn nó, và track thêm như cũ. "Có LTC" mở LtcDialog với đúng các track vừa thêm. Không có file âm thanh nào thì không hỏi;
  - LtcDialog nhiều dòng: ô bật sẵn đúng quy tắc; Áp dụng nhiều track là một bước undo;
  - dòng báo hiện khi có hint, ẩn khi Show Mode bật hay đã có `ltcChannels`;
  - Áp dụng rồi Undo trả lại cả rate, offset, kênh và frame cue;
  - rate `Other` không đổi rate hay offset;
  - cảnh báo nhảy, phase và toàn LTC hiện đúng;
  - kết quả quét đến sau khi đóng hộp không đổi track;
  - đủ khóa i18n en/vi.
- [ ] **Step 2–4:** `pnpm --dir app check`, `pnpm --dir app test`, `pnpm --dir app build`. Expected: exit 0.
- [ ] **Step 4b: Sửa docs đã gộp từ T4a.** Câu "không hỏi khi thả file" không còn đúng:
  - `docs/known-differences.md`: bỏ gạch đầu dòng đó.
  - `docs/user-guide.md`, `docs/vi/huong-dan-su-dung.md`: thêm câu hỏi khi thêm file và hộp nhiều dòng.
  - `docs/parity/vo-ung-dung.md`: dòng "Media có LTC ghi sẵn" thành "Có".
- [ ] **Step 5:** Commit `feat(ui): hỏi LTC khi thêm file và dùng nó làm timecode của track`.

### Task 5: Khứ hồi xuất → quét (W0)

**Files:** test trong `crates/media/src/ltc.rs` (hoặc `crates/media/tests/`), dùng `cuebo-engine` làm dev-dependency nếu chưa có vòng phụ thuộc. Không được thì đặt test trong `crates/engine` với `cuebo-media` đã có sẵn.

- [ ] **Step 1:** `an_exported_file_scans_back_to_its_own_timecode`:
  - xuất `LtcRight` một track offset 01:00:00:00, 25 fps, pre-roll 2 s;
  - `scan_ltc` file ra;
  - kỳ vọng: kênh 1, `Known(F25)`, offset = 01:00:00:00 − 50 khung, `|phase| <= 1`, `consistent`.
  
  Lặp lại cho F30 (offset − 60 khung, `|phase| <= 1`) và F2997Df ở 48000. Với 29.97 DF, 2 giây là 59,94 khung, nên biên gần nhất nằm 96 mẫu trước file: kỳ vọng offset = 01:00:00;00 − 60 khung, phase = −96 ± 1, và cặp (offset, phase) đặt 01:00:00;00 đúng mẫu 96000 ± 1 (ruling của điều phối, 17/12).
  - `runs[0].first` được trễ 0–1 khung so với khung nguyên đầu tiên của file.
- [ ] **Step 2:** Một lượt rà toàn nhánh `feat/ltc-in-file`, ghi vào `cuebo-kiro/review-plan9.md`. Đặc biệt xem năm mục Review Focus.
- [ ] **Step 3:** Sáu kiểm tra trên nhánh tích hợp. Expected: exit 0. Commit `test(media): khứ hồi xuất âm thanh rồi quét lại LTC`.
