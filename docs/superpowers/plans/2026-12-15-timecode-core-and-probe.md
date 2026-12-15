# Timecode Core + Hardware Probe Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Có gói `timecode` (toán SMPTE, LTC, MTC, Art-Net) đã kiểm thử đầy đủ, và một chương trình dòng lệnh `tc-probe` để chủ dự án chạy trên máy Windows, macOS, Linux nhằm kiểm chứng việc phát nhạc kèm LTC ra kênh riêng (giai đoạn 0 của thiết kế).

**Architecture:** Một Cargo workspace với hai crate. `crates/timecode` là thư viện thuần, không I/O, là mã giữ lại lâu dài. `crates/probe` là chương trình thử dùng `cpal`, là mã bỏ đi sau giai đoạn 0. LTC được kết xuất bằng một hàm thuần theo vị trí mẫu, nên khóa với nhạc theo cấu trúc chứ không theo trạng thái.

**Tech Stack:** Rust stable (edition 2021), `cpal` (âm thanh), `hound` (WAV), `clap` (dòng lệnh), `serde` + `serde_json` (báo cáo), GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md`

Kế hoạch này là kế hoạch 1 trong chuỗi (xem "Các kế hoạch tiếp theo" ở cuối). Nó chỉ phủ giai đoạn 0 và gói `timecode` của giai đoạn 1A.

## Global Constraints

- Giấy phép: GPL-3.0-or-later. Mọi `Cargo.toml` ghi `license = "GPL-3.0-or-later"`.
- Frame rate hỗ trợ: 24, 25, 29.97 drop-frame, 30. Không thêm rate nào khác.
- Mức LTC mặc định: −18 dBFS.
- Art-Net timecode: UDP cổng 6454.
- Gói `timecode` không được phụ thuộc vào crate nào làm I/O (không `cpal`, không `std::net`, không `std::fs`). Chỉ dùng `std`.
- Không dùng tên "CuePoints" hay từ "CuePoint" trong mã, tên file, chuỗi hiển thị.
- Tên sản phẩm chưa chốt: tên crate và tên chương trình ở đây (`timecode`, `tc-probe`) trung tính, không chứa tên sản phẩm.
- Mã, chú thích, thông điệp commit viết bằng tiếng Anh.
- Dung sai: LTC so với vị trí mẫu trong ±1 mẫu.
- Nền tảng: Windows 10 64-bit, macOS 11+, Linux. Không dùng API riêng của một hệ điều hành trong `timecode`.

## Điều kiện tiên quyết (chủ dự án làm, cần quyền quản trị)

Máy phát triển hiện chưa có Rust và `pkg-config`. Trước Task 1:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal -c rustfmt,clippy
```

```bash
sudo apt-get install -y build-essential pkg-config libasound2-dev
```

Và tạo một kho GitHub trống cho dự án (cần cho Task 9). Tên kho tùy chủ dự án vì tên sản phẩm chưa chốt.

## Review Focus

1. **Số mẫu mỗi khung không nguyên** (44.1 kHz, 29.97 fps: 1471.47 mẫu/khung): LTC không được trôi tích lũy. Kiểm thử ở Task 4 (`no_drift_44100_dropframe_ten_minutes`).
2. **Timecode vượt 24 giờ** (offset 23:59:59 cộng thời gian phát): phải quay về 00:00:00:00, không tràn số, không panic. Kiểm thử ở Task 1 (`wraps_at_24h`) và Task 4 (`decodes_across_midnight`).
3. **Vị trí âm (pre-roll)**, kể cả khi gốc là 00:00:00:00 nên pre-roll rơi về 23:59:xx. Kiểm thử ở Task 3 (`negative_position_matches_earlier_origin`) và Task 4 (`decodes_preroll_before_zero`).
4. **Timecode không hợp lệ từ người dùng**: khung bị bỏ trong drop-frame (00:01:00:00), trường vượt giới hạn, chuỗi sai dạng. Phải trả lỗi, không panic. Kiểm thử ở Task 1.
5. **Bản đồ kênh không khớp thiết bị**: nhiều mục hơn số kênh thì báo lỗi rõ; ít hơn thì các kênh còn lại là Mute. Kiểm thử ở Task 7.

## Đối chiếu đặc tả

Bố cục bit LTC (Task 2), byte MTC (Task 5) và gói Art-Net (Task 6) trong kế hoạch này được viết từ hiểu biết về chuẩn, chưa đối chiếu với văn bản chuẩn trong lúc lập kế hoạch. Trước khi coi mỗi task đó là xong, người làm đối chiếu giá trị mong đợi trong kiểm thử với một nguồn độc lập: mã nguồn MIT của Timecode Toolbox (`github.com/ArcaneWizards/open-source`, các gói `ltc`, `midi-timecode`, `artnet`) hoặc `libltc`. Nếu lệch, dừng lại và báo, không tự sửa kiểm thử cho khớp mã.

## Cấu trúc file

```
Cargo.toml                         workspace
LICENSE                            GPL-3.0
README.md                          mô tả ngắn + hướng dẫn chạy tc-probe
.gitignore
.github/workflows/ci.yml           kiểm thử + build tc-probe cho 3 hệ điều hành
crates/timecode/
  Cargo.toml
  src/lib.rs                       khai báo module, re-export
  src/rate.rs                      FrameRate
  src/smpte.rs                     Timecode, đổi khung <-> timecode, mẫu <-> khung
  src/ltc/mod.rs                   re-export
  src/ltc/word.rs                  từ 80 bit của một khung LTC
  src/ltc/render.rs                kết xuất LTC theo vị trí mẫu
  src/ltc/decode.rs                giải mã LTC (dùng cho kiểm thử và tc-probe)
  src/mtc.rs                       thông điệp MIDI Timecode
  src/artnet.rs                    gói ArtTimeCode
crates/probe/
  Cargo.toml
  src/main.rs                      phân tích dòng lệnh, gọi các lệnh con
  src/channel_map.rs               ChannelSource, phân tích bản đồ kênh, trộn kênh
  src/signal.rs                    nguồn nhạc thử: tiếng tick mỗi giây hoặc file WAV
  src/selftest.rs                  kiểm tra ngoại tuyến, không cần thiết bị
  src/devices.rs                   liệt kê thiết bị
  src/play.rs                      phát ra thiết bị thật, thu vòng về, đo
  src/report.rs                    cấu trúc báo cáo JSON
```

---

### Task 1: Workspace, `FrameRate`, toán SMPTE

**Files:**
- Create: `Cargo.toml`, `LICENSE`, `README.md`, `.gitignore`
- Create: `crates/timecode/Cargo.toml`, `crates/timecode/src/lib.rs`, `crates/timecode/src/rate.rs`, `crates/timecode/src/smpte.rs`
- Test: khối `#[cfg(test)]` trong `rate.rs` và `smpte.rs`

**Interfaces:**
- Consumes: không có.
- Produces:

```rust
// rate.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameRate { F24, F25, F2997Df, F30 }
impl FrameRate {
    pub const ALL: [FrameRate; 4];
    pub fn nominal_fps(self) -> u32;          // 24, 25, 30, 30
    pub fn is_drop_frame(self) -> bool;       // chỉ F2997Df
    pub fn exact(self) -> (u64, u64);         // (tử, mẫu): (24,1) (25,1) (30000,1001) (30,1)
    pub fn frames_per_day(self) -> u64;       // 2_073_600, 2_160_000, 2_589_408, 2_592_000
}

// smpte.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timecode { pub hours: u8, pub minutes: u8, pub seconds: u8, pub frames: u8 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimecodeError { OutOfRange, DroppedFrame, Parse }

impl Timecode {
    pub fn from_frame_number(n: u64, rate: FrameRate) -> Timecode;            // n lấy modulo frames_per_day
    pub fn to_frame_number(self, rate: FrameRate) -> Result<u64, TimecodeError>;
    pub fn parse(s: &str, rate: FrameRate) -> Result<Timecode, TimecodeError>; // "HH:MM:SS:FF" hoặc "HH:MM:SS;FF"
}
impl std::fmt::Display for Timecode;                                           // luôn "HH:MM:SS:FF"

pub fn frame_at_sample(sample: i64, sample_rate: u32, rate: FrameRate) -> i64; // chia lấy sàn, nhận số âm
pub fn sample_at_frame(frame: i64, sample_rate: u32, rate: FrameRate) -> i64;  // mẫu đầu tiên thuộc khung đó (làm tròn lên)
pub fn wrap_frame(frame: i64, rate: FrameRate) -> u64;                         // rem_euclid theo frames_per_day
```

- [ ] **Step 1: Khởi tạo kho và workspace**

`git init -b main`. `Cargo.toml` gốc: `[workspace] members = ["crates/*"]`, `resolver = "2"`, `[workspace.package] edition = "2021"`, `license = "GPL-3.0-or-later"`. `.gitignore`: `target/`, `*.report.json`. `LICENSE`: toàn văn GPL-3.0 lấy từ `https://www.gnu.org/licenses/gpl-3.0.txt`. `README.md`: ba dòng mô tả dự án, ghi trạng thái "giai đoạn 0". `crates/timecode/Cargo.toml`: `name = "timecode"`, không có dependency.

- [ ] **Step 2: Viết kiểm thử thất bại cho `FrameRate` và `Timecode`**

```rust
// rate.rs
#[test] fn frames_per_day_values() {
    assert_eq!(FrameRate::F24.frames_per_day(), 2_073_600);
    assert_eq!(FrameRate::F25.frames_per_day(), 2_160_000);
    assert_eq!(FrameRate::F2997Df.frames_per_day(), 2_589_408);
    assert_eq!(FrameRate::F30.frames_per_day(), 2_592_000);
}

// smpte.rs
fn tc(h: u8, m: u8, s: u8, f: u8) -> Timecode { Timecode { hours: h, minutes: m, seconds: s, frames: f } }

#[test] fn non_drop_frame_numbers() {
    assert_eq!(Timecode::from_frame_number(0, FrameRate::F30), tc(0,0,0,0));
    assert_eq!(Timecode::from_frame_number(108_000, FrameRate::F30), tc(1,0,0,0));
    assert_eq!(Timecode::from_frame_number(90_000, FrameRate::F25), tc(1,0,0,0));
    assert_eq!(Timecode::from_frame_number(86_400, FrameRate::F24), tc(1,0,0,0));
}
#[test] fn drop_frame_numbers() {
    let r = FrameRate::F2997Df;
    assert_eq!(Timecode::from_frame_number(1_799, r), tc(0,0,59,29));
    assert_eq!(Timecode::from_frame_number(1_800, r), tc(0,1,0,2));
    assert_eq!(Timecode::from_frame_number(17_981, r), tc(0,9,59,29));
    assert_eq!(Timecode::from_frame_number(17_982, r), tc(0,10,0,0));
    assert_eq!(Timecode::from_frame_number(107_892, r), tc(1,0,0,0));
}
#[test] fn round_trips_every_rate() {
    for r in FrameRate::ALL {
        let mut n = 0;
        while n < r.frames_per_day() {
            assert_eq!(Timecode::from_frame_number(n, r).to_frame_number(r), Ok(n));
            n += 997;
        }
    }
}
#[test] fn wraps_at_24h() {
    for r in FrameRate::ALL {
        assert_eq!(Timecode::from_frame_number(r.frames_per_day(), r), tc(0,0,0,0));
        assert_eq!(wrap_frame(-1, r), r.frames_per_day() - 1);
    }
}
#[test] fn rejects_invalid_timecodes() {
    assert_eq!(tc(0,1,0,0).to_frame_number(FrameRate::F2997Df), Err(TimecodeError::DroppedFrame));
    assert_eq!(tc(0,1,0,1).to_frame_number(FrameRate::F2997Df), Err(TimecodeError::DroppedFrame));
    assert!(tc(0,10,0,0).to_frame_number(FrameRate::F2997Df).is_ok());
    assert_eq!(tc(0,0,0,30).to_frame_number(FrameRate::F30), Err(TimecodeError::OutOfRange));
    assert_eq!(tc(0,0,0,24).to_frame_number(FrameRate::F24), Err(TimecodeError::OutOfRange));
    assert_eq!(tc(24,0,0,0).to_frame_number(FrameRate::F25), Err(TimecodeError::OutOfRange));
    assert_eq!(tc(0,60,0,0).to_frame_number(FrameRate::F25), Err(TimecodeError::OutOfRange));
}
#[test] fn parses_and_displays() {
    assert_eq!(Timecode::parse("01:02:03:04", FrameRate::F30), Ok(tc(1,2,3,4)));
    assert_eq!(Timecode::parse("01:02:03;04", FrameRate::F2997Df), Ok(tc(1,2,3,4)));
    assert_eq!(Timecode::parse("1:2:3", FrameRate::F30), Err(TimecodeError::Parse));
    assert_eq!(Timecode::parse("aa:bb:cc:dd", FrameRate::F30), Err(TimecodeError::Parse));
    assert_eq!(Timecode::parse("00:01:00:00", FrameRate::F2997Df), Err(TimecodeError::DroppedFrame));
    assert_eq!(tc(1,2,3,4).to_string(), "01:02:03:04");
}
#[test] fn samples_and_frames() {
    assert_eq!(frame_at_sample(48_000, 48_000, FrameRate::F30), 30);
    assert_eq!(frame_at_sample(47_999, 48_000, FrameRate::F30), 29);
    assert_eq!(frame_at_sample(1_601, 48_000, FrameRate::F2997Df), 0);
    assert_eq!(frame_at_sample(1_602, 48_000, FrameRate::F2997Df), 1);
    assert_eq!(frame_at_sample(-1, 48_000, FrameRate::F30), -1);
    assert_eq!(frame_at_sample(-1_600, 48_000, FrameRate::F30), -1);
    assert_eq!(frame_at_sample(-1_601, 48_000, FrameRate::F30), -2);
    assert_eq!(sample_at_frame(30, 48_000, FrameRate::F30), 48_000);
    assert_eq!(sample_at_frame(1, 48_000, FrameRate::F2997Df), 1_602);
    assert_eq!(sample_at_frame(-1, 48_000, FrameRate::F30), -1_600);
}
```

- [ ] **Step 3: Chạy để thấy thất bại**

Run: `cargo test -p timecode`
Expected: lỗi biên dịch, các tên chưa được định nghĩa.

- [ ] **Step 4: Cài đặt `rate.rs` và `smpte.rs` theo chữ ký ở Interfaces**

Drop-frame: bỏ số khung 00 và 01 ở đầu mỗi phút, trừ các phút chia hết cho 10. Toán mẫu ↔ khung dùng số nguyên `i128`, không dùng số thực: `frame = floor(sample × tử / (mẫu × sample_rate))`.

- [ ] **Step 5: Chạy lại**

Run: `cargo test -p timecode && cargo clippy -p timecode -- -D warnings && cargo fmt --check`
Expected: mọi kiểm thử PASS, không cảnh báo.

- [ ] **Step 6: Commit**

```bash
git add -A && git commit -m "feat(timecode): workspace, frame rates and SMPTE frame math"
```

---

### Task 2: Từ 80 bit của khung LTC

**Files:**
- Create: `crates/timecode/src/ltc/mod.rs`, `crates/timecode/src/ltc/word.rs`
- Modify: `crates/timecode/src/lib.rs` (thêm `pub mod ltc;`)
- Test: khối kiểm thử trong `word.rs`

**Interfaces:**
- Consumes: `Timecode`, `FrameRate` từ Task 1.
- Produces:

```rust
pub const LTC_BITS: usize = 80;
pub const LTC_SYNC: [bool; 16];   // bit 64..79 = 0,0,1,1,1,1,1,1,1,1,1,1,1,1,0,1
pub fn ltc_word(tc: Timecode, rate: FrameRate) -> [bool; LTC_BITS];
pub fn timecode_from_word(word: &[bool; LTC_BITS]) -> (Timecode, bool /* cờ drop-frame */);
```

Bố cục bit (BCD, bit thấp trước): khung đơn vị 0–3, khung chục 8–9, cờ drop-frame 10, giây đơn vị 16–19, giây chục 24–26, phút đơn vị 32–35, phút chục 40–42, giờ đơn vị 48–51, giờ chục 56–57, từ đồng bộ 64–79. Mọi bit còn lại (user bits, bit 11, 43, 58) bằng 0, trừ bit hiệu chỉnh cực tính: bit 27 với 24/29.97/30 fps, bit 59 với 25 fps. Bit này được đặt sao cho tổng số bit 0 trong cả 80 bit là số chẵn.

- [ ] **Step 1: Viết kiểm thử thất bại**

```rust
fn ones(word: &[bool; 80]) -> Vec<usize> { (0..80).filter(|&i| word[i]).collect() }
const SYNC_ONES: [usize; 13] = [66,67,68,69,70,71,72,73,74,75,76,77,79];

#[test] fn zero_timecode_at_30() {
    let w = ltc_word(tc(0,0,0,0), FrameRate::F30);
    let mut expect = vec![27]; expect.extend(SYNC_ONES);
    assert_eq!(ones(&w), expect);
}
#[test] fn fields_at_30() {
    let w = ltc_word(tc(1,2,3,4), FrameRate::F30);
    // 4 -> bit 2; 3 giây -> bit 16,17; 2 phút -> bit 33; 1 giờ -> bit 48; 5 bit 1 + 13 = 18 bit 1 -> 62 bit 0, chẵn -> bit 27 = 0
    let mut expect = vec![2, 16, 17, 33, 48]; expect.extend(SYNC_ONES);
    assert_eq!(ones(&w), expect);
}
#[test] fn drop_frame_flag_and_tens() {
    let w = ltc_word(tc(23,59,59,29), FrameRate::F2997Df);
    for bit in [0, 3, 9, 10, 16, 19, 24, 26, 32, 35, 40, 42, 48, 49, 57] { assert!(w[bit], "bit {bit}"); }
    assert!(!w[8] && !w[25] && !w[41] && !w[56]);
}
#[test] fn polarity_bit_position_depends_on_rate() {
    assert!(ltc_word(tc(0,0,0,0), FrameRate::F25)[59]);
    assert!(!ltc_word(tc(0,0,0,0), FrameRate::F25)[27]);
    assert!(ltc_word(tc(0,0,0,0), FrameRate::F24)[27]);
    assert!(!ltc_word(tc(0,0,0,0), FrameRate::F24)[59]);
}
#[test] fn every_word_has_even_zero_count_and_round_trips() {
    for r in FrameRate::ALL {
        let mut n = 0;
        while n < r.frames_per_day() {
            let t = Timecode::from_frame_number(n, r);
            let w = ltc_word(t, r);
            assert_eq!(w.iter().filter(|b| !**b).count() % 2, 0);
            assert_eq!(&w[64..], &LTC_SYNC);
            assert_eq!(timecode_from_word(&w), (t, r.is_drop_frame()));
            n += 1_013;
        }
    }
}
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p timecode ltc::word`
Expected: lỗi biên dịch.

- [ ] **Step 3: Cài đặt `ltc_word` và `timecode_from_word`**

- [ ] **Step 4: Chạy lại**

Run: `cargo test -p timecode ltc::word`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(timecode): LTC 80-bit frame word"
```

---

### Task 3: Kết xuất LTC theo vị trí mẫu

**Files:**
- Create: `crates/timecode/src/ltc/render.rs`
- Modify: `crates/timecode/src/ltc/mod.rs`
- Test: khối kiểm thử trong `render.rs`

**Interfaces:**
- Consumes: `ltc_word`, `frame_at_sample`, `wrap_frame`, `Timecode::from_frame_number`.
- Produces:

```rust
pub const DEFAULT_LTC_LEVEL_DBFS: f32 = -18.0;
pub fn dbfs_to_amplitude(dbfs: f32) -> f32;      // 10^(dbfs/20)

/// Ghi LTC vào `out`. `out[i]` ứng với vị trí mẫu `first_sample + i`, trong đó vị trí 0 là
/// thời điểm khung `origin_frame` (số khung tính từ 00:00:00:00) bắt đầu.
/// Hàm thuần: cùng đầu vào cho cùng đầu ra, không giữ trạng thái giữa các lần gọi.
pub fn render_ltc(
    out: &mut [f32],
    first_sample: i64,
    origin_frame: u64,
    sample_rate: u32,
    rate: FrameRate,
    amplitude: f32,
);
```

Quy tắc tín hiệu (biphase-mark): mỗi khung chia thành 160 nửa-bit bằng nhau. Mức ở nửa-bit đầu của mỗi khung là `+amplitude`. Mức đổi dấu tại mọi biên bit, và đổi thêm một lần ở giữa bit nếu bit đó là 1. Vì mỗi từ có số bit 0 chẵn (Task 2), số lần đổi dấu trong một khung là chẵn, nên khung nào cũng bắt đầu ở `+amplitude`; đó là lý do hàm không cần trạng thái. Chỉ số nửa-bit của một mẫu tính bằng số nguyên: `h = floor((sample × tử − frame × mẫu × sample_rate) × 160 / (mẫu × sample_rate))`.

Thiết kế yêu cầu LTC "bắt đầu lại ở biên khung" khi nhảy vị trí. Hàm này không lo việc đó: lõi phát ở kế hoạch 2 chịu trách nhiệm đưa vị trí nhảy về biên khung trước khi gọi.

- [ ] **Step 1: Viết kiểm thử thất bại**

```rust
const A: f32 = 0.5;
fn render(first: i64, origin: u64, n: usize, sr: u32, r: FrameRate) -> Vec<f32> {
    let mut v = vec![0.0; n]; render_ltc(&mut v, first, origin, sr, r, A); v
}

#[test] fn amplitude_helper() { assert!((dbfs_to_amplitude(-18.0) - 0.125_892_54).abs() < 1e-6); }

#[test] fn only_two_levels() {
    assert!(render(0, 0, 48_000, 48_000, FrameRate::F30).iter().all(|s| *s == A || *s == -A));
}
#[test] fn bit_shapes_at_48k_30fps() {
    // 20 mẫu mỗi bit. Khung 00:00:00:00: bit 0..26 là 0, bit 27 là 1.
    let v = render(0, 0, 1_600, 48_000, FrameRate::F30);
    assert!(v[0..20].iter().all(|s| *s == A));        // bit 0 = 0: không đổi giữa bit
    assert!(v[20..40].iter().all(|s| *s == -A));      // bit 1
    assert!(v[540..550].iter().all(|s| *s == -A));    // bit 27 = 1: nửa đầu
    assert!(v[550..560].iter().all(|s| *s == A));     // nửa sau
}
#[test] fn every_frame_starts_positive() {
    for r in FrameRate::ALL {
        let v = render(0, 12_345, 48_000 * 10, 48_000, r);
        for f in 1..(r.nominal_fps() as i64 * 9) {
            let s = sample_at_frame(f, 48_000, r) as usize;
            assert_eq!(v[s], A, "{r:?} frame {f}");
            assert_eq!(v[s - 1], -A, "{r:?} frame {f}");
        }
    }
}
#[test] fn chunking_does_not_change_output() {
    let whole = render(0, 108_000, 20_000, 44_100, FrameRate::F2997Df);
    for chunk in [1usize, 7, 256, 1_023] {
        let mut pieces = Vec::new(); let mut pos = 0;
        while pos < whole.len() {
            let n = chunk.min(whole.len() - pos);
            pieces.extend(render(pos as i64, 108_000, n, 44_100, FrameRate::F2997Df));
            pos += n;
        }
        assert_eq!(pieces, whole, "chunk {chunk}");
    }
}
#[test] fn negative_position_matches_earlier_origin() {
    assert_eq!(render(-1_600, 108_000, 1_600, 48_000, FrameRate::F30),
               render(0, 107_999, 1_600, 48_000, FrameRate::F30));
    // gốc 00:00:00:00, pre-roll rơi về khung cuối của ngày
    assert_eq!(render(-1_600, 0, 1_600, 48_000, FrameRate::F30),
               render(0, 2_591_999, 1_600, 48_000, FrameRate::F30));
}
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p timecode ltc::render`
Expected: lỗi biên dịch.

- [ ] **Step 3: Cài đặt `render_ltc` và `dbfs_to_amplitude`**

Không cấp phát bộ nhớ trong `render_ltc` (hàm này sẽ được gọi từ callback âm thanh thời gian thực).

- [ ] **Step 4: Chạy lại**

Run: `cargo test -p timecode ltc::render`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(timecode): stateless sample-accurate LTC renderer"
```

---

### Task 4: Giải mã LTC và kiểm thử khứ hồi

**Files:**
- Create: `crates/timecode/src/ltc/decode.rs`
- Modify: `crates/timecode/src/ltc/mod.rs`
- Test: `crates/timecode/tests/ltc_round_trip.rs`

**Interfaces:**
- Consumes: `render_ltc`, `timecode_from_word`, `LTC_SYNC`, `sample_at_frame`.
- Produces:

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecodedFrame {
    pub timecode: Timecode,
    pub drop_frame: bool,
    /// Chỉ số (tính từ mẫu đầu tiên từng đưa vào bộ giải mã) của mẫu đầu tiên sau lần đổi dấu
    /// kết thúc khung, tức là mẫu đầu tiên của khung kế tiếp.
    pub end_sample: u64,
}
pub struct LtcDecoder { /* riêng */ }
impl LtcDecoder {
    pub fn new(sample_rate: u32) -> Self;
    pub fn push(&mut self, samples: &[f32]) -> Vec<DecodedFrame>;
}
```

Cách làm: phát hiện điểm đổi dấu, đo khoảng cách giữa các điểm; khoảng dài là bit 0, hai khoảng ngắn liên tiếp là bit 1; ngưỡng dài/ngắn tự thích nghi theo khoảng đo được gần nhất; dịch bit vào thanh ghi 80 bit và phát ra một khung mỗi khi 16 bit cuối trùng `LTC_SYNC`. Bộ giải mã không cần biết frame rate.

- [ ] **Step 1: Viết kiểm thử thất bại**

Bộ giải mã cần vài bit đầu để học chu kỳ bit, nên được phép bỏ lỡ tối đa 2 khung đầu của một luồng. Các kiểm thử tính số khung bỏ lỡ `j` rồi so phần còn lại.

Hàm trợ giúp trong file kiểm thử:
- `fn decode_stream(first: i64, origin: u64, seconds: u32, sr: u32, r: FrameRate, amp: f32) -> Vec<DecodedFrame>` kết xuất từng đoạn 1 giây rồi `push` lần lượt.
- `fn skipped(frames: &[DecodedFrame], origin: u64, r: FrameRate) -> u64` trả về `(số khung của frames[0] − origin) mod frames_per_day`.
- `fn names(frames: &[DecodedFrame]) -> Vec<String>` trả về chuỗi timecode của từng khung.

```rust
#[test] fn round_trip_all_rates_and_sample_rates() {
    for r in FrameRate::ALL { for sr in [44_100u32, 48_000, 96_000] {
        let origin = Timecode { hours: 1, minutes: 0, seconds: 0, frames: 0 }.to_frame_number(r).unwrap();
        let frames = decode_stream(0, origin, 5, sr, r, 0.125);
        let j = skipped(&frames, origin, r);
        assert!(j <= 2, "{r:?} {sr}: skipped {j}");
        assert!(frames.len() as u32 >= r.nominal_fps() * 5 - 4, "{r:?} {sr}");
        for (k, f) in frames.iter().enumerate() {
            let idx = j + k as u64;
            assert_eq!(f.timecode, Timecode::from_frame_number(origin + idx, r), "{r:?} {sr} #{k}");
            assert_eq!(f.drop_frame, r.is_drop_frame());
            let expected = sample_at_frame(idx as i64 + 1, sr, r);
            assert!((f.end_sample as i64 - expected).abs() <= 1, "{r:?} {sr} #{k}: {} vs {expected}", f.end_sample);
        }
    }}
}
#[test] fn no_drift_44100_dropframe_ten_minutes() {
    let r = FrameRate::F2997Df;
    let frames = decode_stream(0, 0, 600, 44_100, r, 0.125);
    let j = skipped(&frames, 0, r);
    assert!(j <= 2 && frames.len() >= 17_978);
    let last = frames.last().unwrap(); let idx = j + frames.len() as u64 - 1;
    assert_eq!(last.timecode, Timecode::from_frame_number(idx, r));
    assert!((last.end_sample as i64 - sample_at_frame(idx as i64 + 1, 44_100, r)).abs() <= 1);
    // khung ngay sau 00:00:59:29 là 00:01:00:02
    let n = names(&frames); let p = n.iter().position(|s| s == "00:00:59:29").unwrap();
    assert_eq!(n[p + 1], "00:01:00:02");
}
#[test] fn decodes_across_midnight() {
    let r = FrameRate::F30;
    let n = names(&decode_stream(0, r.frames_per_day() - 10, 1, 48_000, r, 0.125));
    let p = n.iter().position(|s| s == "23:59:59:29").unwrap();
    assert_eq!(&n[p + 1..p + 3], ["00:00:00:00", "00:00:00:01"]);
}
#[test] fn decodes_preroll_before_zero() {
    // mẫu đầu tiên đưa vào ứng với vị trí -48_000, nên khung 00:00:00:00 kết thúc ở chỉ số luồng 48_000 + 1_600
    let frames = decode_stream(-48_000, 0, 2, 48_000, FrameRate::F30, 0.125);
    let n = names(&frames); let p = n.iter().position(|s| s == "00:00:00:00").unwrap();
    assert_eq!(n[p - 1], "23:59:59:29");
    assert!((frames[p].end_sample as i64 - 49_600).abs() <= 1);
}
#[test] fn tolerates_inversion_low_level_and_chunking() {
    // đảo cực tính; mức -40 dBFS; đưa vào từng đoạn 64 mẫu: kết quả phải giống hệt nhau về timecode và end_sample
}
#[test] fn ignores_non_ltc_input() {
    // 1 giây im lặng, 1 giây DC 0.5, 1 giây nhiễu trắng từ LCG cố định hạt giống:
    // push không panic và trả về Vec rỗng trong cả ba trường hợp
}
```

Hai kiểm thử cuối viết đầy đủ theo đúng mô tả trong chú thích; mỗi trường hợp là một `assert` riêng.

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p timecode --test ltc_round_trip`
Expected: lỗi biên dịch.

- [ ] **Step 3: Cài đặt `LtcDecoder`**

- [ ] **Step 4: Chạy lại**

Run: `cargo test -p timecode --release`
Expected: PASS. Kiểm thử 10 phút chạy dưới 10 giây ở chế độ release.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(timecode): LTC decoder and round-trip tests"
```

---

### Task 5: Thông điệp MIDI Timecode

**Files:**
- Create: `crates/timecode/src/mtc.rs`
- Modify: `crates/timecode/src/lib.rs`
- Test: khối kiểm thử trong `mtc.rs`

**Interfaces:**
- Consumes: `Timecode`, `FrameRate`, `wrap_frame`.
- Produces:

```rust
pub fn mtc_rate_code(rate: FrameRate) -> u8;                                  // F24=0, F25=1, F2997Df=2, F30=3
pub fn mtc_quarter_frame(tc: Timecode, rate: FrameRate, piece: u8) -> [u8; 2]; // [0xF1, (piece << 4) | nibble]
pub fn mtc_full_frame(tc: Timecode, rate: FrameRate) -> [u8; 10];             // F0 7F 7F 01 01 hr mn sc fr F7
/// Chỉ số quarter-frame tại một vị trí mẫu (4 quarter-frame mỗi khung), chia lấy sàn.
pub fn quarter_frame_at_sample(sample: i64, sample_rate: u32, rate: FrameRate) -> i64;
/// Thông điệp cần gửi cho quarter-frame thứ `q` (q >= 0), với khung gốc `origin_frame` tại q = 0.
/// piece = q mod 8; cả 8 mảnh của một chu kỳ mang timecode của khung origin_frame + 2 × (q div 8).
pub fn mtc_message_for_quarter(q: u64, origin_frame: u64, rate: FrameRate) -> [u8; 2];
```

Mảnh 0–7 lần lượt: khung thấp, khung cao, giây thấp, giây cao, phút thấp, phút cao, giờ thấp, giờ cao kèm mã rate. Mảnh 7 có nibble `(rate_code << 1) | (hours >> 4)`. Byte giờ của full-frame là `(rate_code << 5) | hours`.

- [ ] **Step 1: Viết kiểm thử thất bại**

```rust
#[test] fn full_frame_bytes() {
    assert_eq!(mtc_full_frame(tc(1,2,3,4), FrameRate::F25),
               [0xF0, 0x7F, 0x7F, 0x01, 0x01, 0x21, 0x02, 0x03, 0x04, 0xF7]);
    assert_eq!(mtc_full_frame(tc(23,59,59,29), FrameRate::F2997Df)[5], 0x57);
    assert_eq!(mtc_full_frame(tc(23,0,0,0), FrameRate::F30)[5], 0x77);
    assert_eq!(mtc_full_frame(tc(23,0,0,0), FrameRate::F24)[5], 0x17);
}
#[test] fn quarter_frame_pieces() {
    let t = tc(21, 43, 58, 27); // 0x15, 0x2B, 0x3A, 0x1B
    let got: Vec<u8> = (0..8).map(|p| mtc_quarter_frame(t, FrameRate::F30, p)[1]).collect();
    assert_eq!(got, [0x0B, 0x11, 0x2A, 0x33, 0x4B, 0x52, 0x65, 0x77]);
    assert_eq!(mtc_quarter_frame(t, FrameRate::F30, 0)[0], 0xF1);
}
#[test] fn sequence_advances_two_frames_per_cycle() {
    let r = FrameRate::F30; let origin = 108_000; // 01:00:00:00
    assert_eq!(mtc_message_for_quarter(0, origin, r), [0xF1, 0x00]);
    assert_eq!(mtc_message_for_quarter(6, origin, r), [0xF1, 0x61]);
    assert_eq!(mtc_message_for_quarter(7, origin, r), [0xF1, 0x76]);
    assert_eq!(mtc_message_for_quarter(8, origin, r), [0xF1, 0x02]);
    assert_eq!(mtc_message_for_quarter(16, origin, r), [0xF1, 0x04]);
}
#[test] fn sequence_wraps_at_24h() {
    let r = FrameRate::F25;
    assert_eq!(mtc_message_for_quarter(8, r.frames_per_day() - 2, r), [0xF1, 0x00]);
    assert_eq!(mtc_message_for_quarter(14, r.frames_per_day() - 2, r), [0xF1, 0x60]);
}
#[test] fn quarter_frame_clock() {
    assert_eq!(quarter_frame_at_sample(0, 48_000, FrameRate::F30), 0);
    assert_eq!(quarter_frame_at_sample(399, 48_000, FrameRate::F30), 0);
    assert_eq!(quarter_frame_at_sample(400, 48_000, FrameRate::F30), 1);
    assert_eq!(quarter_frame_at_sample(48_000, 48_000, FrameRate::F25), 100);
    assert_eq!(quarter_frame_at_sample(-1, 48_000, FrameRate::F30), -1);
}
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p timecode mtc`
Expected: lỗi biên dịch.

- [ ] **Step 3: Cài đặt `mtc.rs`**

- [ ] **Step 4: Chạy lại**

Run: `cargo test -p timecode mtc`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(timecode): MIDI timecode quarter-frame and full-frame messages"
```

---

### Task 6: Gói Art-Net timecode

**Files:**
- Create: `crates/timecode/src/artnet.rs`
- Modify: `crates/timecode/src/lib.rs`
- Test: khối kiểm thử trong `artnet.rs`

**Interfaces:**
- Consumes: `Timecode`, `FrameRate`.
- Produces:

```rust
pub const ARTNET_PORT: u16 = 6454;
pub const ARTNET_TIMECODE_LEN: usize = 19;
pub fn artnet_rate_type(rate: FrameRate) -> u8;   // F24=0, F25=1, F2997Df=2, F30=3
pub fn artnet_timecode_packet(tc: Timecode, rate: FrameRate, stream_id: u8) -> [u8; ARTNET_TIMECODE_LEN];
```

Bố cục: `"Art-Net\0"` (8 byte), OpCode 0x9700 viết byte thấp trước (`00 97`), phiên bản giao thức `00 0E`, một byte đệm `00`, StreamId, rồi Frames, Seconds, Minutes, Hours, Type.

- [ ] **Step 1: Viết kiểm thử thất bại**

```rust
#[test] fn packet_bytes() {
    assert_eq!(artnet_timecode_packet(tc(1,2,3,4), FrameRate::F30, 0), [
        0x41,0x72,0x74,0x2D,0x4E,0x65,0x74,0x00, 0x00,0x97, 0x00,0x0E, 0x00,0x00, 0x04,0x03,0x02,0x01, 0x03]);
}
#[test] fn stream_id_and_types() {
    assert_eq!(artnet_timecode_packet(tc(0,0,0,0), FrameRate::F24, 7)[13], 7);
    let types: Vec<u8> = FrameRate::ALL.iter().map(|r| artnet_timecode_packet(tc(0,0,0,0), *r, 0)[18]).collect();
    assert_eq!(types, [0, 1, 2, 3]);
}
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p timecode artnet`
Expected: lỗi biên dịch.

- [ ] **Step 3: Cài đặt `artnet.rs`**

- [ ] **Step 4: Chạy lại toàn bộ gói**

Run: `cargo test -p timecode --release && cargo clippy -p timecode -- -D warnings`
Expected: PASS, không cảnh báo.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(timecode): Art-Net timecode packet"
```

---

### Task 7: `tc-probe`: bản đồ kênh, nguồn tín hiệu, tự kiểm tra ngoại tuyến

**Files:**
- Create: `crates/probe/Cargo.toml`, `crates/probe/src/main.rs`, `crates/probe/src/channel_map.rs`, `crates/probe/src/signal.rs`, `crates/probe/src/selftest.rs`
- Test: khối kiểm thử trong `channel_map.rs`, `signal.rs`, `selftest.rs`

**Interfaces:**
- Consumes: toàn bộ API công khai của `timecode`.
- Produces:

```rust
// channel_map.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelSource { Mute, Left, Right, Mono, Ltc }
/// "L,R,LTC" hoặc "MONO,LTC"; không phân biệt hoa thường; giá trị: MUTE, L, R, MONO, LTC.
pub fn parse_channel_map(s: &str) -> Result<Vec<ChannelSource>, String>;
/// Lỗi nếu map dài hơn `device_channels`; ngắn hơn thì bù Mute cho đủ.
pub fn fit_channel_map(map: &[ChannelSource], device_channels: usize) -> Result<Vec<ChannelSource>, String>;
/// Ghi `left.len()` khung vào `out` dạng xen kẽ. Mono = (left + right) / 2.
pub fn mix_interleaved(out: &mut [f32], map: &[ChannelSource], left: &[f32], right: &[f32], ltc: &[f32]);

// signal.rs
pub trait Music: Send { fn fill(&mut self, first_sample: i64, left: &mut [f32], right: &mut [f32]); }
/// Im lặng, trừ một tiếng tick dài 1 ms, biên độ 0.5, bắt đầu đúng tại mỗi bội số của sample_rate
/// (vị trí mẫu >= 0). Dùng để đo độ lệch nhạc so với LTC.
pub struct ClickTrack { pub sample_rate: u32 }
/// File WAV đọc toàn bộ vào bộ nhớ; ngoài phạm vi file là im lặng; mono được nhân đôi ra hai kênh.
pub struct WavMusic { /* riêng */ }
impl WavMusic { pub fn open(path: &std::path::Path, device_sample_rate: u32) -> Result<Self, String>; }

// selftest.rs
pub struct SelftestResult { pub frames_decoded: u64, pub frame_errors: u64, pub max_offset_samples: i64 }
pub fn run_selftest(sample_rate: u32, rate: FrameRate, seconds: u32) -> SelftestResult;
```

`WavMusic::open` trả lỗi nếu tần số mẫu của file khác `device_sample_rate` (bản thử không lấy mẫu lại; thông báo lỗi nêu rõ hai con số).

Dòng lệnh: `tc-probe selftest` chạy `run_selftest` cho cả 4 frame rate ở 44100 và 48000 Hz, mỗi tổ hợp 60 giây, in một dòng cho mỗi tổ hợp, mã thoát 0 nếu mọi tổ hợp có `frame_errors == 0` và `max_offset_samples <= 1`, ngược lại mã thoát 1.

- [ ] **Step 1: Tạo crate**

`name = "tc-probe"`, dependencies: `timecode = { path = "../timecode" }`, `clap` (bật `derive`), `hound`, `serde` (bật `derive`), `serde_json`, `cpal`.

- [ ] **Step 2: Viết kiểm thử thất bại**

```rust
// channel_map.rs
#[test] fn parses_maps() {
    use ChannelSource::*;
    assert_eq!(parse_channel_map("L,R,LTC"), Ok(vec![Left, Right, Ltc]));
    assert_eq!(parse_channel_map("mono, ltc"), Ok(vec![Mono, Ltc]));
    assert_eq!(parse_channel_map("MUTE,MUTE,L,R"), Ok(vec![Mute, Mute, Left, Right]));
    assert!(parse_channel_map("L,X").is_err());
    assert!(parse_channel_map("").is_err());
}
#[test] fn fits_map_to_device() {
    use ChannelSource::*;
    assert_eq!(fit_channel_map(&[Mono, Ltc], 4), Ok(vec![Mono, Ltc, Mute, Mute]));
    assert_eq!(fit_channel_map(&[Left, Right], 2), Ok(vec![Left, Right]));
    let err = fit_channel_map(&[Left, Right, Ltc], 2).unwrap_err();
    assert!(err.contains('3') && err.contains('2'));
}
#[test] fn mixes_two_channel_laptop_case() {
    use ChannelSource::*;
    let mut out = [9.0f32; 4];
    mix_interleaved(&mut out, &[Mono, Ltc], &[0.25, 0.5], &[0.75, 0.0], &[0.125, -0.125]);
    assert_eq!(out, [0.5, 0.125, 0.25, -0.125]);
}
#[test] fn mixes_multichannel_with_mute() {
    use ChannelSource::*;
    let mut out = [9.0f32; 4];
    mix_interleaved(&mut out, &[Left, Right, Ltc, Mute], &[0.25], &[0.75], &[0.125]);
    assert_eq!(out, [0.25, 0.75, 0.125, 0.0]);
}

// signal.rs
#[test] fn click_starts_exactly_on_each_second() {
    let mut c = ClickTrack { sample_rate: 48_000 };
    let (mut l, mut r) = (vec![0.0; 96_100], vec![0.0; 96_100]);
    c.fill(0, &mut l, &mut r);
    assert_eq!(l[0], 0.5); assert_eq!(l[47], 0.5); assert_eq!(l[48], 0.0);
    assert_eq!(l[47_999], 0.0); assert_eq!(l[48_000], 0.5); assert_eq!(l[96_000], 0.5);
    assert_eq!(l, r);
}
#[test] fn click_is_silent_before_zero_and_chunk_invariant() {
    let mut c = ClickTrack { sample_rate: 48_000 };
    let (mut l, mut r) = (vec![1.0; 100], vec![1.0; 100]);
    c.fill(-100, &mut l, &mut r);
    assert!(l.iter().all(|s| *s == 0.0));
    let (mut l2, mut r2) = (vec![0.0; 10], vec![0.0; 10]);
    c.fill(47_995, &mut l2, &mut r2);
    assert_eq!(l2, [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5, 0.5]);
}

// selftest.rs
#[test] fn selftest_is_clean() {
    let res = run_selftest(48_000, FrameRate::F2997Df, 10);
    assert_eq!(res.frame_errors, 0);
    assert!(res.frames_decoded >= 297);
    assert!(res.max_offset_samples <= 1);
}
```

Thêm một kiểm thử cho `WavMusic`: ghi một file WAV mono 48 kHz gồm 4 mẫu vào thư mục tạm bằng `hound`, mở với `device_sample_rate = 48_000`, `fill(-1, …)` với bộ đệm dài 6 phải cho `[0, a, b, c, d, 0]` trên cả hai kênh; mở với `44_100` phải trả lỗi chứa cả "48000" và "44100".

- [ ] **Step 3: Chạy để thấy thất bại**

Run: `cargo test -p tc-probe`
Expected: lỗi biên dịch.

- [ ] **Step 4: Cài đặt ba module và lệnh con `selftest`**

`run_selftest` kết xuất LTC bằng `render_ltc` từ gốc 01:00:00:00, giải mã bằng `LtcDecoder`, đếm khung không liên tiếp vào `frame_errors`, và lấy `max_offset_samples` là độ lệch tuyệt đối lớn nhất giữa `end_sample` của mỗi khung và `sample_at_frame` của khung kế tiếp nó (tính theo số khung đọc được từ timecode, nên không phụ thuộc việc bỏ lỡ khung đầu).

- [ ] **Step 5: Chạy lại**

Run: `cargo test -p tc-probe && cargo run -p tc-probe --release -- selftest; echo "exit=$?"`
Expected: PASS; 8 dòng kết quả; `exit=0`.

- [ ] **Step 6: Commit**

```bash
git add -A && git commit -m "feat(probe): channel map, test signals and offline selftest"
```

---

### Task 8: `tc-probe`: phát ra thiết bị thật, thu vòng về, ghi báo cáo

**Files:**
- Create: `crates/probe/src/devices.rs`, `crates/probe/src/play.rs`, `crates/probe/src/report.rs`
- Modify: `crates/probe/src/main.rs`
- Test: khối kiểm thử trong `report.rs` và `play.rs` (phần thuần)

**Interfaces:**
- Consumes: `ChannelSource`, `fit_channel_map`, `mix_interleaved`, `Music`, `ClickTrack`, `WavMusic`, `render_ltc`, `LtcDecoder`.
- Produces: dòng lệnh và định dạng báo cáo dưới đây. Kế hoạch 2 đọc báo cáo này, không dùng lại mã.

Dòng lệnh:

```
tc-probe devices
tc-probe play --device <số thứ tự hoặc một phần tên> --map <bản đồ kênh>
              [--seconds 600] [--fps 24|25|29.97|30] [--start HH:MM:SS:FF]
              [--sample-rate <Hz>] [--level-dbfs -18] [--wav <file>]
              [--loopback-device <số thứ tự hoặc tên> --loopback-ltc <kênh> [--loopback-click <kênh>]]
              [--report <file>]
```

Mặc định: `--seconds 600`, `--fps 30`, `--start 01:00:00:00`, `--level-dbfs -18`, `--report tc-probe.report.json`, tần số mẫu mặc định của thiết bị. Kênh thu vòng đánh số từ 1.

`devices` in cho mỗi thiết bị ra và vào: số thứ tự, tên, tên host (WASAPI, CoreAudio, ALSA…), số kênh tối đa, các tần số mẫu hỗ trợ, cấu hình mặc định.

Báo cáo:

```rust
#[derive(Serialize)]
pub struct Report {
    pub tool_version: String, pub os: String, pub arch: String, pub host: String,
    pub device: String, pub device_channels: u16, pub sample_rate: u32,
    pub buffer_frames_min: u32, pub buffer_frames_max: u32,
    pub channel_map: Vec<String>, pub fps: String, pub start: String,
    pub seconds_requested: u32, pub frames_rendered: u64,
    pub callbacks: u64,
    pub callback_interval_ms: Stats,          // khoảng cách giữa các callback theo đồng hồ đơn điệu
    pub stream_errors: Vec<String>,           // mọi lỗi cpal báo qua error callback
    pub underruns: u64,                       // số lỗi trong stream_errors thuộc loại hụt đệm
    pub loopback: Option<Loopback>,
    pub verdict: Verdict,
}
#[derive(Serialize)] pub struct Stats { pub min: f64, pub mean: f64, pub p99: f64, pub max: f64 }
#[derive(Serialize)]
pub struct Loopback {
    pub device: String, pub ltc_channel: u16, pub click_channel: Option<u16>,
    pub frames_decoded: u64, pub frame_errors: u64,
    pub frame_length_samples: Stats,           // khoảng cách giữa các end_sample liên tiếp
    pub click_to_frame_offset_samples: Option<Stats>, // chỉ khi có --loopback-click
}
#[derive(Serialize)]
pub struct Verdict { pub pass: bool, pub reasons: Vec<String> }

pub fn stats(values: &[f64]) -> Stats;
pub fn judge(report: &Report) -> Verdict;
```

Quy tắc `judge` (theo tiêu chí đạt của giai đoạn 0 trong thiết kế): không đạt nếu `underruns > 0`; không đạt nếu `stream_errors` không rỗng; không đạt nếu `frames_rendered < seconds_requested × sample_rate`; nếu có thu vòng thì không đạt khi `frame_errors > 0`, khi `frames_decoded == 0`, hoặc khi `click_to_frame_offset_samples` có `max − min > 2` (lệch không đổi trong ±1 mẫu). Mỗi lý do không đạt là một câu trong `reasons`. Không có thu vòng mà mọi thứ khác đạt: `pass = true`, kèm một dòng trong `reasons` nói rõ "LTC not verified: no loopback".

Hành vi phát: callback ra giữ một bộ đếm mẫu `i64` bắt đầu từ 0; mỗi callback gọi `Music::fill`, `render_ltc` với `first_sample` là bộ đếm và `origin_frame` là khung của `--start`, rồi `mix_interleaved`. Callback không cấp phát bộ nhớ và không khóa: các bộ đệm tạm được cấp trước với kích thước lớn nhất, số đo được đẩy ra ngoài qua kênh không khóa hoặc biến nguyên tử. Luồng thu vòng đưa mẫu của kênh LTC vào `LtcDecoder`; với kênh tick thì tìm mẫu đầu tiên vượt ngưỡng 0.1 sau ít nhất 0.5 giây im lặng và ghi lại hiệu giữa vị trí đó với `end_sample` gần nhất. Nhấn Ctrl+C thì dừng sớm và vẫn ghi báo cáo.

- [ ] **Step 1: Viết kiểm thử thất bại cho phần thuần**

```rust
#[test] fn stats_of_values() {
    let s = stats(&[1.0, 2.0, 3.0, 4.0]);
    assert_eq!((s.min, s.mean, s.max), (1.0, 2.5, 4.0));
    let e = stats(&[]);
    assert_eq!((e.min, e.mean, e.p99, e.max), (0.0, 0.0, 0.0, 0.0));
}
#[test] fn verdict_rules() {
    // sample_report(): 48 kHz, 10 s yêu cầu, 480_000 khung đã kết xuất, không lỗi, không thu vòng
    assert!(judge(&sample_report()).pass);
    assert!(judge(&sample_report()).reasons.iter().any(|r| r.contains("no loopback")));

    let mut r = sample_report(); r.underruns = 1; assert!(!judge(&r).pass);
    let mut r = sample_report(); r.stream_errors.push("x".into()); assert!(!judge(&r).pass);
    let mut r = sample_report(); r.frames_rendered = 479_999; assert!(!judge(&r).pass);

    let mut r = sample_report(); r.loopback = Some(clean_loopback()); assert!(judge(&r).pass);
    let mut r = sample_report(); let mut l = clean_loopback(); l.frame_errors = 1; r.loopback = Some(l); assert!(!judge(&r).pass);
    let mut r = sample_report(); let mut l = clean_loopback(); l.frames_decoded = 0; r.loopback = Some(l); assert!(!judge(&r).pass);
    let mut r = sample_report(); let mut l = clean_loopback();
    l.click_to_frame_offset_samples = Some(Stats { min: 10.0, mean: 11.0, p99: 13.0, max: 13.0 });
    r.loopback = Some(l); assert!(!judge(&r).pass);
}
#[test] fn report_serializes_to_json() {
    let json = serde_json::to_string_pretty(&sample_report()).unwrap();
    for key in ["\"device_channels\"", "\"callback_interval_ms\"", "\"underruns\"", "\"verdict\"", "\"loopback\": null"] {
        assert!(json.contains(key), "{key}");
    }
}
```

`sample_report()` và `clean_loopback()` là hàm trợ giúp trong khối kiểm thử.

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p tc-probe report`
Expected: lỗi biên dịch.

- [ ] **Step 3: Cài đặt `report.rs`, `devices.rs`, `play.rs` và nối vào `main.rs`**

- [ ] **Step 4: Chạy kiểm thử**

Run: `cargo test -p tc-probe && cargo clippy --workspace -- -D warnings`
Expected: PASS, không cảnh báo.

- [ ] **Step 5: Chạy thử trên máy phát triển**

Run: `cargo run -p tc-probe --release -- devices`
Expected: danh sách thiết bị, hoặc thông báo rõ ràng "no output devices found" với mã thoát 1 nếu máy không có thiết bị âm thanh (không panic).

Nếu có thiết bị ra: `cargo run -p tc-probe --release -- play --device 0 --map MONO,LTC --seconds 5`
Expected: ghi `tc-probe.report.json`, in `verdict: PASS (LTC not verified: no loopback)`. Nếu máy không có thiết bị, ghi nhận điều đó trong mô tả commit và để việc chạy thật cho Task 9.

- [ ] **Step 6: Commit**

```bash
git add -A && git commit -m "feat(probe): real-device playback, loopback measurement and JSON report"
```

---

### Task 9: CI, bản build cho ba hệ điều hành, hướng dẫn chạy thử

**Files:**
- Create: `.github/workflows/ci.yml`
- Modify: `README.md`

**Interfaces:**
- Consumes: workspace từ các task trước.
- Produces: artifact `tc-probe-windows-x64`, `tc-probe-macos-arm64`, `tc-probe-macos-x64`, `tc-probe-linux-x64` trên mỗi lần chạy CI.

- [ ] **Step 1: Viết workflow**

Kích hoạt: `push` và `pull_request`. Job `test` chạy ma trận `ubuntu-latest`, `windows-latest`, `macos-latest`: cài `libasound2-dev pkg-config` trên Ubuntu; `cargo fmt --check`; `cargo clippy --workspace -- -D warnings`; `cargo test --workspace --release`; `cargo run -p tc-probe --release -- selftest`. Job `build` (cần `test`): build `tc-probe` bản release cho `x86_64-pc-windows-msvc`, `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, tải lên bằng `actions/upload-artifact` với bốn tên ở Interfaces.

- [ ] **Step 2: Viết phần "Running the hardware probe" trong `README.md`**

Nội dung, bằng tiếng Anh, theo đúng thứ tự: tải artifact về từ trang Actions; trên macOS gỡ cờ cách ly bằng `xattr -d com.apple.quarantine tc-probe` vì bản build chưa ký; chạy `tc-probe devices`; chạy ba bài thử dưới đây; gửi lại ba file báo cáo.

```
# 1. Laptop, 2 kênh: nhạc mono bên trái, LTC bên phải
tc-probe play --device <n> --map MONO,LTC --report laptop.report.json

# 2. Card nhiều kênh: nhạc kênh 1-2, LTC kênh 3
tc-probe play --device <n> --map L,R,LTC --report multichannel.report.json

# 3. Như bài 2, có dây nối đầu ra 3 về đầu vào 1 và đầu ra 1 về đầu vào 2
tc-probe play --device <n> --map L,R,LTC --loopback-device <m> --loopback-ltc 1 --loopback-click 2 --report loopback.report.json
```

Ghi rõ mỗi bài chạy 10 phút, và nếu có thiết bị nhận LTC thật (bàn điều khiển hoặc onPC) thì cắm kênh LTC vào đó trong bài 2 và ghi lại bằng lời: có khóa được không, có nhảy khung không.

- [ ] **Step 3: Kiểm tra workflow tại chỗ**

Run: `cargo fmt --check && cargo clippy --workspace -- -D warnings && cargo test --workspace --release && cargo run -p tc-probe --release -- selftest`
Expected: tất cả thành công, giống các bước job `test` chạy trên Linux.

- [ ] **Step 4: Commit**

```bash
git add -A && git commit -m "ci: test matrix and tc-probe builds for Windows, macOS and Linux"
```

- [ ] **Step 5: Đẩy lên GitHub và xác nhận CI xanh (cần chủ dự án đồng ý trước khi đẩy)**

Sau khi chủ dự án cho địa chỉ kho và đồng ý: `git remote add origin <url>`, `git push -u origin main`, rồi xem kết quả bằng `gh run watch`.
Expected: job `test` xanh trên cả ba hệ điều hành, bốn artifact xuất hiện.

- [ ] **Step 6: Bàn giao cho chủ dự án chạy thử**

Gửi chủ dự án đường dẫn tới artifact và phần hướng dẫn trong README. Kế hoạch này xong khi có đủ báo cáo từ máy Windows và máy Mac. Kết quả quyết định theo thiết kế: đạt thì viết kế hoạch 2; thiếu kênh trên WASAPI thì kế hoạch 2 thêm ASIO; `cpal` hỏng ở mức cơ bản thì quay lại bàn phương án B với chủ dự án.

---

## Các kế hoạch tiếp theo

Mỗi kế hoạch được viết khi tới lượt, vì kế hoạch 2 phụ thuộc kết quả chạy thử ở trên.

| # | Nội dung | Kết quả chạy được |
|---|---|---|
| 2 | Lõi phát: giải mã file, lấy mẫu lại, transport, định tuyến kênh, luồng MTC và Art-Net, kết xuất ngoại tuyến để kiểm thử | Chương trình dòng lệnh phát một file nhạc với cả ba đường timecode |
| 3 | Vỏ ứng dụng Tauri + React: dự án, track, waveform, điều khiển phát, đồng hồ timecode, cài đặt Audio Output và Timecode | Ứng dụng mở được, nạp nhạc, phát kèm timecode |
| 4 | Cue: loại cue, bảng cue, phím tắt, template, nhập/xuất CSV/TAB, sao lưu, hai ngôn ngữ, bộ cài | Mốc 1A của thiết kế |
| 5 | Chạy show: hành vi hết track, nạp sẵn track kế, Show Mode | Mốc 1B, bản phát hành công khai đầu tiên |

Trong lúc chờ chủ dự án chạy thử, kế hoạch 3 và 4 có phần không phụ thuộc âm thanh (mô hình dữ liệu, giao diện) nên có thể viết và làm song song, đúng như thiết kế cho phép.
