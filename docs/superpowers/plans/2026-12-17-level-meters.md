# Đồng hồ mức — kế hoạch 15

> **Cho người thực hiện:** dùng superpowers:subagent-driven-development hoặc superpowers:executing-plans. Các bước dùng hộp `- [ ]`.

**Goal:** mỗi khe thiết bị âm thanh (1, 2, 3) có đồng hồ mức đỉnh cho từng kênh ra, kể cả kênh LTC. Người dùng nhờ đó thấy được nhạc và timecode có ra dây hay không, có bị cắt hay không, kể cả khi chưa có thiết bị.

**Architecture:**
- Lõi đo đỉnh tuyệt đối của mỗi kênh **sau `mix`**, tức đúng thứ ra dây, trên luồng âm thanh, rồi ghi vào một mảng nguyên tử của khe (`fetch_max` trên bit `f32`, mỗi kênh một lần cho mỗi khối).
- Phía đọc lấy giá trị bằng `swap(0)`.
- Vỏ đọc 30 lần mỗi giây khi trang yêu cầu, rồi gửi `meter://levels`.
- Trang đổi ra dB, giữ đỉnh 1,5 s, tụt 20 dB/s, và vẽ hai dải: một dải ở thanh transport, một dải trong Audio Settings.

**Tech Stack:** Rust (`cuebo-engine`, vỏ Tauri 2), React 19, Zustand, i18next, Vitest.

**Spec / đầu vào:** `cuebo-kiro/plan15-input.md` mục 1. Chủ dự án duyệt ngày 17/12: "Duyệt như đề xuất", với bốn mặc định ở 1.6.

## Global Constraints

- **Đo:** mức đỉnh, không đo RMS. Giữ đỉnh 1,5 s, tụt 20 dB/s.
- **Thang:** từ −60 dBFS tới 0 dBFS, vạch ở −18, −6 và 0. Đạt 0 dBFS (đỉnh ≥ 1,0) thì báo cắt, đèn đỏ cho tới khi người dùng nhấp vào.
- **Vị trí:** thanh transport hiện khe 1, mỗi kênh một vạch mảnh. Audio Settings hiện mọi khe đang bật, đủ kênh, có tên kênh theo định tuyến.
- **Khi không có thiết bị** (đồng hồ im lặng): đồng hồ vẫn chạy, vẽ mờ, ghi "No device" (vi: "Không có thiết bị").
- **Luồng âm thanh:** không cấp phát, không khoá. Test `no_alloc` phải phủ đường có đồng hồ. Mảng mức được cấp phát lúc mở thiết bị và giải phóng ở luồng điều khiển.
- **Không đổi lược đồ dự án.** Không thêm cài đặt.
- **Ngoài phạm vi:** LUFS, đồng hồ cho file đang xuất, đồng hồ đầu vào.
- **Lệnh Tauri mới** phải khai trong `build.rs` COMMANDS và `capabilities/default.json`. Cửa sổ video không có lệnh này.
- **Comment:** tiếng Anh, ít, chỉ nói vì sao. Commit tiếng Việt, `git commit -s`, không ghi công AI.

## Hợp đồng

Rust (`cuebo-engine`):

```rust
pub struct SlotLevels { pub slot: u8 /* 1..=3 */, pub live: bool, pub peaks: Vec<f32> /* linear, one per output channel */ }
impl Engine { pub fn take_levels(&self) -> Vec<SlotLevels> }  // control side; allocates there, never on the audio thread
```

- `live` là false khi khe chạy trên đồng hồ im lặng, hoặc khe được bật mà thiết bị chưa mở.
- Khe tắt thì không có trong danh sách.
- `peaks` là đỉnh kể từ lần gọi trước. Không có mẫu nào thì là 0.

Vỏ:
- Lệnh `meter_watch(on: bool)`.
- Khi bật, một luồng đọc `take_levels` mỗi 33 ms và phát `meter://levels` lên cửa sổ chính. Luồng dừng khi `on` là false hoặc khi cửa sổ đóng.
- Payload: `{ slots: [{ slot: 1|2|3, live: boolean, peaks: number[] }] }`. `peaks` là tuyến tính, là f32 làm tròn tới 4 chữ số.

TS (`app/src/backend/port.ts`):

```ts
export interface SlotLevels { slot: 1 | 2 | 3; live: boolean; peaks: number[] }
interface AudioPort { watchMeters(on: boolean): Promise<void>; onMeters(listener: (slots: SlotLevels[]) => void): () => void }
```

- Backend bộ nhớ: khi được watch, phát mức giả 30 lần mỗi giây. Đang phát thì có mức, dừng thì 0, `live` là false. Test đặt được mức bằng tay.

## Review Focus

1. **Đổi thiết bị giữa lúc đang watch** (khe 2 đổi từ card 2 kênh sang card 8 kênh): số cột đổi theo. Không panic, không có cột ma.
2. **Mute, Mono, độ lợi LTC:** đồng hồ hiện đúng thứ ra dây. Kênh Mute là 0, kênh Mono là trung bình của hai kênh.
3. **Cửa sổ ẩn hay thu nhỏ:** trang tự gửi `meter_watch(false)` khi không còn đồng hồ nào hiện, để không tốn IPC.
4. **Quay về đồng hồ im lặng** (rút card USB giữa chừng): `live` sang false, đồng hồ mờ, không treo.
5. **Kênh LTC khi tắt LTC:** cột LTC là 0, không giữ đỉnh cũ quá 1,5 s.

---

## Chia việc

| Task | Ai | Phụ thuộc | Nhánh |
|---|---|---|---|
| T1 Lõi đo mức | W0 | — | `feat/meters-engine` |
| T2 Vỏ và cổng TS | W1 | Hợp đồng (không cần T1 để viết; cần T1 để biên dịch) | `feat/meters-shell` |
| T3 Giao diện | Kiro | Hợp đồng TS và backend bộ nhớ (làm song song, test bằng backend bộ nhớ của chính T3 nếu T2 chưa vào) | `feat/meters-ui` |
| T4 Docs | Kiro | T1–T3 | `docs/meters` |

Mọi nhánh cắt từ `feat/meters`, và gộp lại về `feat/meters`.

### Task 1: Lõi đo mức (W0)

**Files:** `crates/engine/src/{core.rs,ltc_out.rs,engine.rs,lib.rs}`, mới `crates/engine/src/meter.rs`, test `crates/engine/tests/meters.rs`, `crates/engine/tests/no_alloc.rs`.

**Interfaces:** Produces `SlotLevels`, `Engine::take_levels`.

- [ ] `meter.rs`: `Meter { peaks: Box<[AtomicU32]> }` với `note(channel, peak)` (`fetch_max` trên bit) và `take() -> Vec<f32>` (`swap(0)`). Viết test đơn vị trước.
- [ ] Đo sau `mix` ở `Core::render` (khe 1) và ở `LtcRenderer::render` (khe 2 và 3). Giữ đỉnh trong biến cục bộ, mỗi khối chỉ `fetch_max` một lần cho mỗi kênh.
- [ ] Mảng của khe được tạo lúc mở thiết bị. Mảng cũ đi ra luồng điều khiển để giải phóng, theo lối `Renderer` đang làm.
- [ ] Test:
  - sin −6 dBFS đọc ra −6 dB ±0,1;
  - kênh Mute đọc ra 0;
  - LTC ở độ lợi mặc định đọc đúng biên độ;
  - đồng hồ im lặng thì `live` false nhưng vẫn có số;
  - đổi số kênh thì `peaks` đổi độ dài;
  - `no_alloc` phủ đường có đo.
- [ ] Sáu kiểm tra. Commit `feat(engine): đo mức đỉnh từng kênh ra của mỗi khe`.

### Task 2: Vỏ và cổng TS (W1)

**Files:** `app/src-tauri/src/{audio.rs,lib.rs,build.rs}`, `capabilities/default.json`, `app/src/backend/{port,tauri,memory}.ts` và test.

**Interfaces:** Consumes `Engine::take_levels`. Produces `meter_watch`, `meter://levels`, `AudioPort.watchMeters/onMeters`.

- [ ] `meter_watch(on)`: bật thì một luồng đọc 33 ms một lần và phát lên cửa sổ chính. Tắt thì luồng dừng. Gọi `true` nhiều lần vẫn chỉ có một luồng. Khi lõi chưa có, luồng gửi danh sách rỗng.
- [ ] Khai lệnh trong `build.rs` và `default.json`. Docs đổi số lệnh: 42 thành 43 nếu kế hoạch 14 đã vào, không thì 41 thành 42.
- [ ] Backend bộ nhớ như hợp đồng.
- [ ] Test: bật hai lần thì một luồng; tắt thì không còn sự kiện; payload làm tròn 4 chữ số; ACL có lệnh; bộ nhớ phát và dừng.
- [ ] Sáu kiểm tra. Commit `feat(shell): lệnh meter_watch và sự kiện mức`.

### Task 3: Giao diện (Kiro)

**Files:** mới `app/src/meters/{levels.ts,useMeters.ts,MeterStrip.tsx,meters.css}` và test; `app/src/panels/TransportBar.tsx` (hoặc nơi có thanh transport); `app/src/settings/AudioSettings*.tsx`; i18n.

- [ ] `levels.ts` (thuần, test trước):
  - `toDb(peak)` cho −∞ khi peak ≤ 0;
  - `step(state, peaks, nowMs)` giữ đỉnh 1,5 s, tụt 20 dB/s, đặt `clipped` khi peak ≥ 1;
  - `resetClip`;
  - thang −60..0 với vạch −18, −6, 0.
- [ ] `useMeters()`: gọi `watchMeters(true)` khi có ít nhất một dải đang hiện, và `watchMeters(false)` khi không còn dải nào hoặc `document.hidden`.
- [ ] `MeterStrip`:
  - một cột cho mỗi kênh, có vạch giữ đỉnh và đèn cắt (nhấp thì xoá);
  - `live: false` thì vẽ mờ và có chữ "No device";
  - `role="meter"` với `aria-valuenow` là dB làm tròn, `aria-valuemin` −60, `aria-valuemax` 0;
  - `prefers-reduced-motion` thì vẫn vẽ, không thêm hiệu ứng.
- [ ] Thanh transport: dải gọn cho khe 1. Audio Settings: một dải cho mỗi khe đang bật, tên kênh lấy từ định tuyến (Left, Right, LTC…).
- [ ] Test:
  - giữ đỉnh 1,5 s rồi tụt 20 dB/s;
  - cắt thì đèn đỏ, nhấp thì xoá;
  - `live` false thì mờ và có chữ;
  - đổi số kênh thì đổi số cột;
  - không còn dải nào hiện thì `watchMeters(false)`.
- [ ] check, test, build. Commit `feat(meters): đồng hồ mức ở thanh transport và Audio Settings`.

### Task 4: Docs (Kiro)

- [ ] user-guide en/vi: mục đồng hồ mức (đọc thế nào, cắt, không có thiết bị). Thêm một dòng vào hardware-checklist: dùng đồng hồ để kiểm định tuyến LTC.
- [ ] architecture: đo sau `mix`, nguyên tử, nhịp 30 Hz, lệnh mới, số lệnh.
- [ ] known-differences: bỏ "No level meters" nếu có. CHANGELOG, roadmap, parity.

### Lượt cuối

Code thường nên rà 2 lượt. Nhưng mỗi task đã được rà riêng, nên lượt rà toàn nhánh cuối chỉ cần 1. Sáu kiểm tra trên `feat/meters`. Kế hoạch 14 vào main trước, rồi `feat/meters` gộp main về trước khi vào main.
