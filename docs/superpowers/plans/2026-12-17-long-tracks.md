# Kế hoạch 17: track dài tới 4 giờ (cache PCM trên đĩa, đọc qua bộ khối)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Phát được track dài tới 4 giờ mà bộ nhớ không phình. Track dài hơn 90 phút được giải mã một lần ra cache PCM trên đĩa, rồi phát qua một bộ khối không khoá. Track ngắn hơn giữ nguyên trong bộ nhớ như hôm nay.

**Architecture:**
- Lõi có hai nguồn nhạc: bộ nhớ (như cũ) và stream (cache PCM cộng bộ khối).
- Một luồng nạp đọc trước khối theo đường phát: đầu phát → B → A → đầu track kế.
- Luồng âm thanh chỉ đọc bảng nguyên tử và chép lát mẫu. Khối chưa có thì ra im lặng, vị trí vẫn chạy, nên timecode không lệch.
- Seek và vòng lặp đợi khối đích trên luồng điều khiển, tối đa 250 ms, rồi mới gửi xuống lõi. Chase thì không đợi.

**Tech Stack:** Rust (`cuebo-engine`, vỏ Tauri 2), symphonia 0.6.1, rubato, hound (test), React 19, Vitest, i18next.

**Spec / đầu vào:**
- `cuebo-kiro/plan17-input.md` (W0, 17/12). Thiết kế chi tiết ở mục 3, kế hoạch tính toán ở mục 4, cách thử ở mục 5.
- Chủ dự án duyệt ngày 17/12: "Approve as proposed", tức 8 câu ở mục 7 theo mặc định.

## Global Constraints

- `MAX_TRACK_SECONDS = 14400` (4 giờ). Track dài hơn bị từ chối, kèm thông báo nêu giới hạn.
- Ngưỡng vào cache là 90 phút. Track ngắn hơn ở trong bộ nhớ, hành vi không đổi.
- Cache:
  - nằm ở thư mục cache của ứng dụng, do vỏ truyền vào;
  - trần mặc định 20 GB; xoá file dùng lâu nhất trước, không bao giờ xoá file của track hiện tại hay track kế;
  - có nút "Clear cache" trong Audio Settings.
- Khoá cache: đường dẫn tuyệt đối, kích thước, ngày sửa, các kênh LTC bị bỏ, tần số thiết bị, phiên bản định dạng cache. Đầu file hay độ dài sai thì coi như không có cache.
- Ghi cache vào file tạm rồi đổi tên. Lỗi hay huỷ thì xoá file tạm. Không thêm crate để hỏi dung lượng trống; ghi lỗi thì báo "not enough disk space for the cache".
- Chưa có cache thì chưa phát được track đó: track báo "đang chuẩn bị" kèm phần trăm.
- Luồng âm thanh: không cấp phát, không khoá, không gọi `dyn` theo từng mẫu.
- Hụt bộ đệm:
  - ra im lặng, vị trí vẫn chạy;
  - khi khối tới thì nhạc vào lại bằng fade-in sẵn có;
  - bộ đếm hụt đi lên vỏ qua `EngineStatus`;
  - LTC, MTC, Art-Net và OSC vẫn đúng.
- Seek, Go to cue, OSC vào: đợi khối đích, tối đa 250 ms. Chase không đợi; vài chục ms im lặng sau cú nhảy lớn là chấp nhận được và được ghi vào known-differences.
- Vòng lặp A–B: ghim khối quanh A trước khi gửi vòng xuống lõi, tối đa 250 ms.
- Tạo cache trong lúc đang phát: giới hạn ghi 50 MB/s, luồng ưu tiên thấp, đọc trước 10 s.
- WAV lớn hơn 4 GB (RF64) chưa làm. Ghi vào docs, gợi ý dùng FLAC.
- Test 95 phút để `#[ignore]` và chạy trong danh sách kiểm tra trước bản phát hành.
- Đồng hồ mức, dạng sóng, quét LTC, xuất file, video: không đổi.
- Comment ít, tiếng Anh, chỉ nói lý do. Chữ giao diện có cả en và vi.

## Review Focus

1. **Hụt bộ đệm giữa lúc vòng lặp quấn về A, hay lúc chuyển sang track kế:** không ra rác, không cấp phát, vị trí và LTC đúng. Owner: T2, T3.
2. **Ghi đè ô trong khi luồng âm thanh còn đọc**, kể cả khi thiết bị đứng hay đã đóng (cờ "đang render"). Owner: T2.
3. **Cache hỏng hay cũ:** file gốc đổi ngày sửa, đổi kênh LTC, đổi thiết bị khác tần số, đĩa đầy giữa chừng, app bị tắt giữa lúc ghi. Owner: T1.
4. **Seek dồn dập** (kéo scrub trên thước hay OSC liên tục) với track trong cache: không treo luồng điều khiển quá 250 ms mỗi lần, không ra tiếng sai chỗ. Owner: T3.
5. **Đổi track trong lúc cache của nó đang tạo:** huỷ sạch, không để file tạm, không khoá cứng. Owner: T1, T4.

---

## Chia việc và nhánh

| Task | Người làm | Phụ thuộc | Nhánh |
|---|---|---|---|
| T1 Cache PCM, `StreamConfig` | W0 | — | `feat/pcm-cache` |
| T2 Bộ khối không khoá, luồng nạp, hai nguồn trong `Core` | W0 | T1 | `feat/block-stream` |
| T3 Seek đợi, chase, vòng lặp, track kế, giới hạn 4 giờ | W0 | T2 | `feat/stream-seek` |
| T4 Vỏ: thư mục cache, trần, xoá, tiến độ, đếm hụt | W1 | T1 (hợp đồng), T2 | `feat/cache-shell` |
| T5 Giao diện: đang chuẩn bị, cảnh báo hụt, Audio Settings | W2 | T4 | `feat/cache-ui` |
| T6 Docs | Kiro | T3 | `feat/long-tracks-docs` |

- Nhánh tích hợp `feat/long-tracks`, cắt từ main sau khi kế hoạch 15 (đồng hồ mức) đã vào main.
- T1, T2, T3 đổi lõi thời gian thực: mỗi task rà riêng 3 lượt. T4, T5 mỗi task rà 2 lượt. Lượt rà toàn nhánh cuối 1 lượt.

## Hợp đồng chung

```rust
// crates/engine
pub struct StreamConfig {
    pub in_memory_max_seconds: f64,        // 5400.0
    pub max_track_seconds: f64,            // 14400.0
    pub block_frames: usize,               // 32_768
    pub ahead_seconds: f64,                // 6.0; the core turns seconds into blocks when the device opens
    pub ahead_seconds_while_caching: f64,  // 10.0
    pub behind_seconds: f64,               // 2.0
    pub cache_dir: PathBuf,
    pub cache_cap_bytes: u64,              // 20 GiB (1024³)
    pub write_bytes_per_second: u64,       // 50 MB/s while playing
}
impl StreamConfig { pub fn in_memory_only() -> Self; } // start and start_with use it; the shell passes its own to start_with_devices
pub struct Preparing { pub track_id: String, pub progress: f32 } // 0.0..=1.0
// Engine::clear_cache(&self) -> io::Result<u64>  // bytes removed; never the current or next track
// EngineStatus thêm:
pub underruns: u64,                 // counts up from when the device opened
pub preparing: Option<Preparing>,
// MediaError::CacheDiskFull → "not enough disk space for the cache"
```

```ts
// app/src/backend/port.ts
interface EngineStatus { underruns?: number; preparing?: { trackId: string; progress: number } | null; /* … */ } // optional, like ltcSlots?
interface AudioPort { clearCache(): Promise<number>; /* … */ }
// Settings thêm: cacheCapGb: number (mặc định 20, GiB; docs viết "GB" theo nghĩa 1024³)
```

Lệnh Tauri mới: `engine_clear_cache` (trả số byte), khai trong `build.rs` COMMANDS và `capabilities/default.json`. Trần cache đi qua lệnh cài đặt âm thanh sẵn có.

---

### Task 1: Cache PCM (W0)

- [ ] Test viết trước, dùng `StreamConfig` với ngưỡng 1 s, khối 4 096, file WAV 10 s tạo bằng `hound`:
  - tạo cache rồi đọc lại đúng từng mẫu (không resample);
  - khoá đổi (ngày sửa, kênh LTC, tần số) thì tạo lại;
  - đầu file sai hay độ dài sai thì coi như không có cache;
  - lỗi ghi giữa chừng (nguồn ghi giả) thì không còn file tạm, lỗi là `not enough disk space for the cache`;
  - huỷ giữa chừng thì không còn file tạm;
  - dọn theo trần: xoá file dùng lâu nhất trước, giữ file của track hiện tại và track kế;
  - track dài hơn `max_track_seconds` bị từ chối (ví dụ đặt 20 s, file 21 s).
- [ ] Giải mã và resample từng đoạn (`Fft` của rubato trên đầu vào đến dần), bộ nhớ lúc tạo chỉ vài MB. Đo thời gian tạo và VmHWM, ghi vào báo cáo.
- [ ] Sáu kiểm tra. Báo hash. Rà riêng 3 lượt.

### Task 2: Bộ khối không khoá (W0)

- [ ] Test viết trước:
  - tín hiệu đếm: đọc qua stream ra đúng từng mẫu, như nguồn bộ nhớ;
  - các test sẵn có của `core.rs` chạy trên cả hai nguồn;
  - luồng nạp chậm giả: hụt ra im lặng, rồi fade vào; vị trí và LTC không lệch; bộ đếm hụt tăng;
  - `no_alloc` cho đường đọc stream, kể cả khi hụt;
  - ghi đè ô chỉ sau một lần render trọn; thiết bị đứng thì luồng nạp không đợi mãi.
- [ ] Bảng khối → ô là `AtomicU32`; ô cấp sẵn lúc nạp; kiểu RCU với hai bộ đếm "đang render" và "số lần render", như plan17-input mục 3.2.
- [ ] Sáu kiểm tra, chạy `--release` nhiều vòng dưới tải. Báo hash. Rà riêng 3 lượt.

### Task 3: Seek, chase, vòng lặp, track kế (W0)

- [ ] Test viết trước:
  - seek tới khối chưa nạp: lõi và mọi đầu ra thấy cú nhảy cùng lúc, sau khi khối đã có; quá 250 ms thì vẫn gửi;
  - chase không đợi;
  - vòng lặp: A được ghim, quấn về A không hụt khi đọc đủ nhanh;
  - track kế chỉ ghim phần đầu, chuyển sang không hụt;
  - đọc trước theo đường phát (đầu phát → B → A → track kế);
  - tạo cache khi đang phát thì bị giới hạn tốc độ ghi;
  - seek dồn dập không treo (Review Focus 4);
  - test 95 phút, 8 kHz mono, để `#[ignore]`.
- [ ] `MAX_TRACK_SECONDS = 14400`, ngưỡng bộ nhớ 90 phút.
- [ ] Sáu kiểm tra. Báo hash. Rà riêng 3 lượt.

### Task 4: Vỏ (W1)

- [ ] Truyền thư mục cache (cạnh `app_data_dir`) và trần (từ cài đặt) vào `StreamConfig`.
- [ ] Lệnh `engine_clear_cache`, khai báo ACL. Cập nhật số lệnh trong docs.
- [ ] `EngineStatus.underruns` và `preparing` đi lên trang qua sự kiện trạng thái sẵn có.
- [ ] Test: lệnh, ACL (không có ở cửa sổ video), chuyển đổi kiểu, cài đặt trần.
- [ ] Sáu kiểm tra. Báo hash. Rà 2 lượt.

### Task 5: Giao diện (W2)

- [ ] Track đang tạo cache hiện "Preparing music… 42%". Track đó chưa phát được: nút phát mờ, kèm lý do.
- [ ] Cảnh báo hụt bộ đệm: một dòng ở thanh trạng thái khi `underruns` tăng, tự ẩn sau vài giây, không làm phiền Show Mode.
- [ ] Audio Settings: ô trần cache (GB), nút "Clear cache", hiện số byte đã xoá.
- [ ] Đo vẽ dạng sóng của track 4 giờ ở mức zoom nhỏ nhất (backend bộ nhớ, dữ liệu giả); ghi số đo vào báo cáo.
- [ ] i18n en/vi. Test.
- [ ] Sáu kiểm tra. Báo hash. Rà 2 lượt.

### Task 6: Docs (Kiro)

- [ ] user-guide en/vi: track dài, cache, đang chuẩn bị, xoá cache, hụt bộ đệm.
- [ ] known-differences: im lặng ngắn sau cú nhảy lớn khi chase; WAV > 4 GB (RF64) chưa đọc được, gợi ý FLAC; file xuất cũng dừng ở 4 GB.
- [ ] hardware-checklist: thử trên SSD, ổ quay, máy đang tải nặng; chạy test 95 phút trước bản phát hành.
- [ ] architecture: hai nguồn nhạc, bộ khối, giao thức RCU, số lệnh. roadmap, CHANGELOG, parity.

### Lượt cuối

Mọi task đều được rà riêng, nên lượt rà toàn nhánh cuối chỉ cần 1. Chạy sáu kiểm tra trên `feat/long-tracks`, và chạy test 95 phút một lần.
