# Show Run (1B) and Release 0.1.0 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. Kế hoạch này do hai người làm song song trên hai nhánh (xem "Phân công"); điều phối chỉ rà.

**Goal:** Cuebo chạy được cả buổi diễn: hết track thì dừng, tự phát track kế, hoặc chuyển sang track kế rồi chờ; track kế được giải mã sẵn nên chuyển không hụt; Show Mode khóa mọi thao tác sửa. Sửa năm lỗi nhỏ còn để lại từ kế hoạch 5 và chuẩn bị đủ để chủ dự án gắn tag `v0.1.0`. Xong kế hoạch này là xong mốc 1B.

**Architecture:** Giao diện báo cho lõi track kế và việc phải làm khi hết track (một lệnh mới, `transport_set_next`). Lõi giải mã track kế trên luồng nạp trong lúc track hiện tại đang phát và đưa nó sang phía âm thanh trước; khi track hiện tại hết, chính callback âm thanh đổi sang track kế ở đúng mẫu tiếp theo, không đọc đĩa, không cấp phát. Lõi báo sự kiện transport mang `trackId` mới; giao diện nhận ra đó là track kế đã hẹn, chọn track ấy và không nạp lại. Show Mode nằm trọn trong giao diện: một chốt duy nhất trong kho tài liệu từ chối mọi thay đổi. Phát hành: một workflow mới dựng bộ cài khi có tag và tạo bản phát hành nháp; chủ dự án tự gắn tag và tự công bố.

**Tech Stack:** như kế hoạch 5. Không thêm phụ thuộc mới.

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md` (mục 6 "Chạy show thật", mục 9 mốc 1B, mục 10, mục 11 về ký số bộ cài).

Kế hoạch này là kế hoạch 6 trong chuỗi. Ba mốc: **mốc A** (Task 1 đến 5) là lõi Rust và phát hành, **mốc B** (Task 6 đến 10) là giao diện và tài liệu, **mốc C** (Task 11) là ghép và kiểm trên bản dựng.

## Global Constraints

- Quy tắc của chủ dự án trong `CLAUDE.md` thắng mọi câu trong file này: `git commit -s`, tác giả theo cấu hình repo, không dòng ghi công cho công cụ AI, thông điệp tiếng Việt dạng `feat(engine): …`, comment ít và ngắn, tiếng Anh, chỉ nói vì sao; không push, không gộp vào `main`, không gắn tag khi chủ dự án chưa bảo.
- **Đồng hồ gốc vẫn là bộ đếm mẫu của callback âm thanh.** Chuyển track không đổi điều đó: vị trí sau khi chuyển tính từ mẫu đầu tiên của track kế.
- **Callback âm thanh không cấp phát, không khóa, không giải phóng bộ nhớ, không đọc đĩa, không gọi hệ thống**, kể cả lúc chuyển track. Track cũ được trả về luồng khác để giải phóng, như lệnh `Load` hiện nay.
- **Định dạng `.cuebo` lên `schemaVersion` 2.** Thay đổi duy nhất: mỗi track có trường `endOfTrack`. File phiên bản 1 vẫn mở được (thiếu trường thì là `null`); bản lưu luôn ghi phiên bản 2. Bản dựng cũ mở file phiên bản 2 thì báo "do bản Cuebo mới hơn tạo", đó là hành vi mong muốn. Template (`cuebo-template`) không đổi.
- Track kế là track đứng ngay sau track hiện tại trong danh sách track của dự án. Track cuối không có track kế. Track kế không có nhạc phát được (thiếu file, file hỏng, độ dài 0) thì coi như không có track kế.
- Hành vi hết track của một track = `track.endOfTrack` nếu khác `null`, ngược lại là `settings.tracks.endOfTrack`. Mặc định của cài đặt là `"stop"`.
- Trong bộ nhớ có tối đa hai track nhạc (hiện tại và kế) cộng một lần giải mã đang chạy. Đổi track kế thì bỏ track kế cũ trước khi giải mã track mới; lần giải mã bị hủy phải dừng thật, không chạy tiếp tới cuối.
- **Show Mode** mặc định tắt và không được lưu: mỗi lần mở ứng dụng nó tắt. Không có phím tắt mặc định.
- Không dùng tên "CuePoints" hay từ "CuePoint" trong mã, tên file, chuỗi hiển thị.
- Giao diện chỉ ra ngoài qua `Backend` và `Transport`; ngoài `app/src/backend/` không import `@tauri-apps/api`. Không thêm quyền Tauri nào.
- Không gói mạng mới. Gói duy nhất vẫn là ArtTimeCode, chỉ khi Art-Net bật.
- Dung sai của kế hoạch 5 giữ nguyên, và thêm: ở lần tự chuyển track, nhạc không có mẫu nào bị lặp hay bị thiếu giữa mẫu cuối của track hiện tại và mẫu đầu tiên của track kế (hoặc mẫu đầu tiên của pre-roll của nó); LTC giải mã lại không có khung hỏng, khung đầu tiên sau chỗ chuyển là khung của track kế.
- Giá trị tự chọn (spec không nêu; Task 10 ghi vào `docs/known-differences.md` mục "Assumed defaults"): pre-roll của track kế vẫn chạy khi tự chuyển (nhạc im trong pre-roll, timecode chạy); mẫu đầu của track kế không có dốc 5 ms (dốc chỉ dùng khi nhảy giữa chừng sóng nhạc); khi tự chuyển, "Return to start" không áp dụng; định tuyến, âm lượng và mức LTC giữ nguyên qua chỗ chuyển; Show Mode vẫn cho mở cài đặt (để sửa thiết bị, định tuyến giữa buổi).
- Mọi chuỗi giao diện nằm trong `en.json` và `vi.json`. Bản tiếng Việt giữ nguyên: LTC, MTC, Art-Net, Timecode, Offset, Track, Frame rate, Show Mode, Pre-roll.
- **Chỉ Task 10 sửa `CHANGELOG.md` và `docs/`**, trừ hai ngoại lệ: file kế hoạch này (điều phối sửa) và file mới `docs/releasing.md` (Task 5).
- Kiểm trước mỗi commit: sáu lệnh trong `CLAUDE.md`. Dưới đây "kiểm giao diện" là `pnpm --dir app test && pnpm --dir app check`; "kiểm Rust" là `pnpm --dir app build && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --release`, thêm một lượt `cargo clippy --workspace --exclude cuebo --all-targets --no-default-features -- -D warnings` và `cargo test -p cuebo-engine --release --no-default-features`. Mọi lệnh cargo cần `export PATH="$HOME/.cargo/bin:$PATH"`, chạy với `CARGO_BUILD_JOBS=4`, và chỉ khi `free -g` còn từ 8 GB khả dụng. Mỗi worktree có thư mục `target` riêng.
- Kiểm thử thời gian trên luồng thật không dựa vào `sleep` chính xác: đo thời gian thật đã trôi hoặc chờ sự kiện, như các test đã sửa ở `f7d0622` và `e61d459`. CI macOS có thể làm một lần chờ 10 ms thành gần 70 ms.

## Review Focus

1. **Người dùng thao tác sát chỗ chuyển:** bấm Pause, seek, chọn track khác hoặc sửa track kế (offset, file, xóa, kéo đổi chỗ) trong giây cuối của track; đổi hành vi hết track của track đang phát; chỉnh cài đặt chung lúc đang phát. Người dùng mong: lõi không bao giờ chuyển sang một track mà thao tác mới nhất của họ đã bỏ; sau thao tác, track đang phát và track đang chọn luôn là một. Kiểm thử ở Task 2, 3, 8.
2. **Track kế chưa sẵn sàng:** track hiện tại chỉ dài 1 giây mà track kế dài 10 phút (giải mã chưa xong lúc hết), file của track kế bị xóa hoặc hỏng, track kế không có file, track cuối. Người dùng mong: "tự phát track kế" vẫn chuyển, chỉ trễ tới lúc giải mã xong; file hỏng thì dừng ở cuối track hiện tại và có dòng báo; không bao giờ treo. Kiểm thử ở Task 3, 8.
3. **Bộ nhớ:** hai track 60 phút liền nhau; đổi track kế liên tục (bấm qua lại giữa các track trong danh sách) lúc đang phát. Người dùng mong: bộ nhớ không vượt hai track cộng một lần giải mã, và không tăng dần. Kiểm thử ở Task 3 và đo ở Task 11.
4. **Show Mode bịt kín:** phím 1–0, phím nhãn và fade, dời cue, xóa, cắt, dán, undo/redo, kéo cue trên timeline, sửa ô trong bảng cue, thả file lên cửa sổ, nhập CSV, New Track, Edit Track, hộp loại cue, kéo đổi chỗ track, đổi màu track. Người dùng mong: tài liệu không đổi một byte; phát, seek, đi tới cue, chuyển track vẫn chạy. Kiểm thử ở Task 9.
5. **File cũ và file mới:** file `.cuebo` phiên bản 1 (có sẵn trong `fixtures/project-v1.cuebo`) mở được và lưu ra phiên bản 2; `endOfTrack` có giá trị lạ thì báo file hỏng; file cài đặt của kế hoạch 5 chưa có `tracks.endOfTrack` vẫn mở được và giữ nguyên các mục khác. Kiểm thử ở Task 1, 7.

## Phân công

| Nhánh | Người làm | Task | File được đụng |
|---|---|---|---|
| `feat/show-engine` | CB - Worker 0 | 1 đến 5 | `crates/project/**`, `crates/engine/**`, `app/src-tauri/src/{audio.rs,lib.rs}`, `fixtures/project-v2.cuebo`, `.github/workflows/release.yml`, `docs/releasing.md`, `Cargo.lock` |
| `feat/show-ui` | Kiro | 6 đến 10 | `app/src/**`, `app/src-tauri/src/settings.rs`, `fixtures/settings-plan5.json`, `docs/**` (trừ hai file của nhánh kia và file này), `CHANGELOG.md` |

Cả hai nhánh cắt từ commit thêm file kế hoạch này. Hai bên chỉ gặp nhau ở mục "Hợp đồng giữa giao diện và lõi" dưới đây. Không bên nào tự đổi hợp đồng: thấy cần đổi thì báo điều phối, điều phối sửa file này rồi báo cả hai. Không task nào của nhánh này cần mã của nhánh kia trước Task 11. Người làm không gộp nhánh, không push.

Rà soát: điều phối rà từng task khi người làm báo xong. Vì đã rà từng task, lượt rà cả nhánh ở Task 11 chỉ cần 1 lượt (`CLAUDE.md`, mục "Review theo rủi ro"; thay đổi định dạng file xếp vào nhóm 3 lượt, nhưng điều kiện "đã review từng task" áp dụng).

## Hợp đồng giữa giao diện và lõi

JSON dùng camelCase. Vị trí tính bằng mẫu của track, như kế hoạch 5.

```ts
type EndOfTrack = "stop" | "playNext" | "advance";
// "stop": dừng ở cuối (như hiện nay). "playNext": phát tiếp track kế. "advance": chuyển sang track kế, dừng ở đầu pre-roll của nó.

// File dự án, mỗi track (schemaVersion 2):
interface Track { /* các trường cũ */ endOfTrack: EndOfTrack | null }   // null: theo cài đặt

// settings.json, mục tracks:
tracks: { numbering; skipToStartOnChange; endOfTrack: EndOfTrack }      // mặc định "stop"
```

| Lệnh Tauri | Tham số | Trả về |
|---|---|---|
| `transport_set_next` | `next: EngineTrack \| null`, `endAction: EndOfTrack` | không |

`AudioPort.setNext(next: EngineTrack | null, endAction: EndOfTrack): void`. Lệnh này không mang `seq` (như `setLevels`): nó không đổi transport, chỉ hẹn việc lúc hết track. Lệnh đi cùng hàng đợi với các lệnh transport nên giữ đúng thứ tự.

Luật của lõi:
- `endAction` là hành vi của **track đang nạp**. Giao diện gửi lại `setNext` mỗi khi track đang nạp, track kế, nội dung của track kế (`EngineTrack` khác đi) hoặc hành vi thay đổi. Mỗi lệnh `load` xóa lời hẹn cũ: sau `load`, lõi coi như đã nhận `setNext(null, "stop")` cho tới khi có lệnh mới.
- `next` có `mediaPath` khác `null` và `endAction` khác `"stop"`: lõi bắt đầu giải mã track kế ngay (nếu chưa có trong bộ nhớ).
- Khi track hiện tại hết:
  - `"stop"`, hoặc `next` là `null`: như hiện nay.
  - `"playNext"`, nhạc của track kế đã sẵn ở phía âm thanh: callback đổi sang track kế ở mẫu tiếp theo, vị trí bắt đầu ở đầu pre-roll của nó, vẫn `playing`.
  - `"advance"`: đổi sang track kế, `stopped` ở đầu pre-roll của nó.
  - `"playNext"` mà nhạc của track kế chưa giải mã xong: lõi vẫn đổi sang track kế, dừng ở đầu pre-roll và phát ngay khi giải mã xong (như Play bấm trong lúc đang giải mã). Giải mã hỏng thì dừng ở đầu track kế, báo `problem` mã `media`.
- Sau khi đổi, lõi gửi sự kiện transport có `trackId` của track kế, `seq` giữ nguyên (lõi tự chuyển, không có lệnh mới), vị trí theo mẫu của track kế. Không sự kiện nào mang `trackId` cũ với vị trí của track mới, hay ngược lại. Lời hẹn đã dùng thì hết: track kế mới là track hiện tại, lời hẹn trống cho tới `setNext` tiếp theo.
- MTC gửi full-frame tại timecode mới; Art-Net nhảy theo; LTC bắt đầu lại ở biên khung đầu tiên của track kế. Cả ba đi theo bộ đếm mẫu như mọi lần nhảy vị trí.

Luật của giao diện:
- Sự kiện transport có `trackId` khác track cục bộ nhưng bằng `id` của track kế đã hẹn, và `seq` bằng `seq` cục bộ: đó là lần tự chuyển. Transport nhận track kế làm track hiện tại (vị trí và trạng thái theo sự kiện), rồi ứng dụng chọn track ấy trong danh sách. Việc chọn này không được gửi lại `load`.
- Mọi sự kiện có `trackId` khác khác vẫn bị bỏ qua như kế hoạch 5.

## Cấu trúc file

```
crates/project/src/       model.rs (EndOfTrack, Track.end_of_track), io.rs (SCHEMA_VERSION 2)
crates/engine/src/        core.rs (track kế, đổi ở cuối), engine.rs (set_next, nạp sẵn, sự kiện), media.rs (hủy giải mã dừng thật), lib.rs
app/src-tauri/src/        audio.rs (lệnh transport_set_next), lib.rs (đăng ký lệnh), settings.rs (tracks.endOfTrack)
.github/workflows/        release.yml (mới)
docs/                     releasing.md (mới, Task 5); user-guide, known-differences, project-file-format, roadmap, bản tiếng Việt (Task 10)
app/src/
  backend/                port.ts (EndOfTrack, Track, Settings, AudioPort.setNext), memory.ts, tauri.ts
  document/               tracks.ts (setTrackEndOfTrack), store.ts (chốt Show Mode), nextTrack.ts (mới)
  transport/              port.ts, engine.ts, mock.ts, hooks.ts
  show/                   showMode.ts (mới): kho Show Mode, xác nhận
  panels/                 TrackDialog.tsx, SettingsDialog.tsx (mục Tracks), TransportBar.tsx (nút Show Mode), AudioSettings.tsx, TimecodeSettings.tsx
  project/                lifecycle.ts (xác nhận khi thoát)
fixtures/                 project-v2.cuebo, settings-plan5.json
```

---

## Mốc A: lõi Rust và phát hành (nhánh `feat/show-engine`)

### Task 1: File dự án phiên bản 2: `endOfTrack` của từng track

**Files:**
- Modify: `crates/project/src/{model.rs,io.rs}`, kiểm thử của crate `project` dựng `Track`
- Create: `fixtures/project-v2.cuebo`

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")] pub enum EndOfTrack { Stop, PlayNext, Advance }`, xuất ở `lib.rs`.
  - `Track` thêm `#[serde(default)] pub end_of_track: Option<EndOfTrack>` (JSON `endOfTrack`, `null` khi theo cài đặt; luôn được ghi ra).
  - `pub const SCHEMA_VERSION: u32 = 2;`

- [ ] **Step 1: Viết kiểm thử đang hỏng** trong `io.rs`:

```rust
#[test] fn a_version_1_file_opens_with_no_end_of_track()   // fixtures/project-v1.cuebo: mọi track end_of_track == None
#[test] fn save_writes_version_2_and_end_of_track()       // lưu rồi đọc JSON thô: "schemaVersion": 2, mỗi track có "endOfTrack"
#[test] fn end_of_track_round_trips()                     // Some(Stop), Some(PlayNext), Some(Advance), None: lưu rồi mở lại y nguyên
#[test] fn an_unknown_end_of_track_is_invalid()           // "endOfTrack": "loop" -> ProjectError::Invalid
#[test] fn version_3_is_newer()                           // "schemaVersion": 3 -> ProjectError::NewerVersion { found: 3 }
#[test] fn the_version_2_fixture_opens()                  // fixtures/project-v2.cuebo: ba track, mỗi track một giá trị khác nhau, một track null
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `cargo test -p cuebo-project --release`. Expected: lỗi biên dịch, chưa có `EndOfTrack`.
- [ ] **Step 3: Viết.** Sửa mọi chỗ dựng `Track` trong mã và kiểm thử (`end_of_track: None`). Tạo `fixtures/project-v2.cuebo` bằng chính hàm `save`, trỏ tới file nhạc trong `fixtures/audio/`.
- [ ] **Step 4: Kiểm Rust.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(project): file dự án phiên bản 2, mỗi track có hành vi hết track`

### Task 2: Lõi phát: track kế và việc làm khi hết track

**Files:**
- Modify: `crates/engine/src/core.rs`, `crates/engine/src/lib.rs`
- Create: `crates/engine/tests/no_alloc.rs`

**Interfaces:**
- Consumes: `LoadedTrack`, `Command`, `Core` hiện có.
- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum EndAction { Stop, PlayNext, Advance }`, xuất ở `lib.rs`.
  - `Command::Next { track: Option<Arc<LoadedTrack>>, end: EndAction }`: hẹn track kế (đã có nhạc, hoặc `media: None` khi chưa giải mã xong). `Command::Load` xóa lời hẹn.
  - `Core::apply` trả về mọi track bị thay (track kế cũ khi có `Next` mới, track hiện tại khi tự chuyển) để giải phóng ngoài luồng âm thanh. Nếu kiểu trả về cần đổi (một lệnh có thể thả hai track), đổi `Option<Arc<LoadedTrack>>` thành một kiểu không cấp phát, ví dụ `[Option<Arc<LoadedTrack>>; 2]`.
  - `Snapshot` thêm `pub advances: u64`: tăng một ở mỗi lần tự chuyển, để luồng điều khiển biết vị trí đang thuộc track nào.

Luật trong `render_playing`, khi `position` chạm `track.frames` trong một khối:
- Có lời hẹn, `end != Stop`, track kế có nhạc: phần còn lại của khối được kết xuất tiếp từ track kế, bắt đầu ở `-pre_roll` của nó. `generation` tăng. LTC đặt `ltc_from` tại biên khung đầu tiên từ `-pre_roll` trở đi (theo frame rate và offset của track kế). Nhạc của track kế không có dốc vào.
- `Advance`: đổi track, `Stopped` ở `-pre_roll` của track kế, không áp "return to start".
- `PlayNext` mà track kế `media: None`: như `Advance`. Luồng điều khiển sẽ gửi `Play` khi giải mã xong (Task 3).
- `Stop` hoặc không có lời hẹn: như hiện nay.
- Track cũ được đẩy vào hàng trả về; chỗ trống của hàng được giữ sẵn như với `Load`.

- [ ] **Step 1: Viết kiểm thử đang hỏng** trong `core.rs`, kết xuất ngoại tuyến, nhạc là dãy số tăng dần để thấy từng mẫu:

```rust
#[test] fn play_next_continues_on_the_next_sample()
// A: 1000 mẫu giá trị 1..=1000; B: 500 mẫu giá trị 2001..=2500, pre_roll 0; Next(B, PlayNext); phát; kết xuất từng khối 256.
// Dãy kênh trái nối lại: 1..=1000 rồi 2001..=2500, không thiếu không lặp mẫu nào, kể cả khi chỗ chuyển nằm giữa một khối.
#[test] fn the_next_pre_roll_is_silent_then_the_music_starts()
// B có pre_roll 480: sau mẫu 1000 của A là 480 mẫu 0.0, rồi 2001..
#[test] fn ltc_after_the_switch_is_the_next_tracks_timecode()
// A offset 01:00:00:00, B offset 02:00:00:00, 30 fps; giải mã LTC của cả đoạn (timecode::ltc::decode): mọi khung hợp lệ,
// khung cuối trước chỗ chuyển là của A, khung đầu sau chỗ chuyển là 02:00:00:00 trừ pre-roll.
#[test] fn advance_stops_at_the_start_of_the_next_track()   // Stopped, position == -pre_roll của B, snapshot.advances == 1
#[test] fn advance_ignores_return_to_start()                 // return_to_start bật: vẫn đứng ở đầu B, không về chỗ bắt đầu của A
#[test] fn stop_keeps_todays_end()                           // Next(B, Stop): dừng ở cuối A như trước
#[test] fn a_load_clears_the_next_track()                    // Next(B, PlayNext), rồi Load(C): hết C thì dừng
#[test] fn a_new_next_replaces_and_hands_back_the_old()      // Next(B) rồi Next(C): apply trả về B; hết A thì sang C
#[test] fn play_next_without_music_waits_stopped()           // B media None: Stopped ở -pre_roll của B, advances == 1
#[test] fn the_switch_hands_the_old_track_back()             // sau chỗ chuyển, hàng trả về có A
#[test] fn the_switch_does_not_allocate()
// chưa có test kiểu này trong crate: thêm một `#[global_allocator]` đếm theo từng luồng (thread-local) trong một file
// test riêng `crates/engine/tests/no_alloc.rs`, để nó không ảnh hưởng các test khác; số lần cấp phát và giải phóng
// trong các lần render quanh chỗ chuyển == 0
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `cargo test -p cuebo-engine --release core`. Expected: lỗi biên dịch, chưa có `Command::Next`.
- [ ] **Step 3: Viết.** Sửa chỗ gọi `Core::apply` trong `engine.rs` cho kiểu trả về mới (nếu đổi), chưa thêm hành vi gì ở luồng điều khiển.
- [ ] **Step 4: Kiểm Rust.** Expected: PASS, cả `--no-default-features`.
- [ ] **Step 5: Commit.** `feat(engine): lõi phát đổi sang track kế ở đúng mẫu khi hết track`

### Task 3: `Engine`: nạp sẵn track kế, chuyển muộn, sự kiện

**Files:**
- Modify: `crates/engine/src/{engine.rs,media.rs}`, `crates/engine/tests/*.rs` (thêm file `next.rs`)

**Interfaces:**
- Consumes: `EndAction`, `Command::Next`, `Snapshot.advances` (Task 2).
- Produces: `pub fn Engine::set_next(&self, next: Option<TrackSpec>, end: EndAction)`.

Luật của luồng điều khiển:
- `set_next` với `next` có file và `end != Stop`: giải mã track kế trên luồng `cuebo-load` (khi chưa có trong bộ nhớ ở đúng tần số của lõi), rồi gửi `Command::Next` mang nhạc. Trước khi giải mã xong vẫn gửi `Command::Next` với `media: None`, để lõi biết phải dừng ở đầu track kế (luật "PlayNext chưa sẵn").
- Bộ nhớ: bộ nhớ đệm giữ được hai track (hiện tại và kế). `set_next` đổi sang track khác thì bỏ track kế cũ và hủy lần giải mã của nó. Giải mã track hiện tại (lệnh `load`) luôn được ưu tiên: nó hủy lần giải mã track kế, lần giải mã ấy chạy lại sau khi track hiện tại xong.
- Hủy giải mã phải dừng thật: `load_media` xem cờ hủy cả trong lúc lấy mẫu lại, không chỉ lúc đọc file (lỗi nhỏ còn để lại từ kế hoạch 5: lần giải mã bị hủy chạy tiếp tới cuối, file 90 phút lên gần 4 GB).
- Thấy `advances` tăng: track kế thành track hiện tại (spec, view, bộ đệm), lời hẹn trống, gửi sự kiện transport như hợp đồng. Track kế chưa giải mã xong mà hành vi là `PlayNext`: khi giải mã xong thì gửi `Play` với `seq` hiện tại.
- `load` xóa lời hẹn ở cả luồng điều khiển.

- [ ] **Step 1: Viết kiểm thử đang hỏng** trong `crates/engine/tests/next.rs`, dùng `Engine::start_with` với `Loader` giả (trả nhạc dựng sẵn, chờ được theo lệnh của test, đếm số lần được gọi và số lần bị hủy) và đồng hồ im lặng:

```rust
#[test] fn play_next_reports_the_next_track_playing()
// A dài 0,3 s, B dài 1 s; set_next(B, PlayNext); play; chờ sự kiện: có sự kiện trackId B, playing, seq bằng seq của play,
// vị trí của B tăng dần; không sự kiện nào mang trackId A với vị trí > frames của A.
#[test] fn advance_reports_the_next_track_stopped()          // trackId B, stopped, vị trí -pre_roll của B (mẫu của B)
#[test] fn the_next_track_is_decoded_before_the_end()        // loader được gọi cho B trước khi A hết; lúc chuyển không gọi thêm
#[test] fn a_late_decode_still_moves_on_and_then_plays()     // loader của B giữ tới sau khi A hết: sự kiện B stopped, rồi B playing khi thả loader
#[test] fn a_broken_next_track_stops_at_its_start_and_says_why()   // loader của B trả lỗi: B stopped, problem media
#[test] fn changing_the_next_track_cancels_its_decode()      // set_next(B) rồi set_next(C) khi B đang giải mã: B bị hủy, C được giải mã
#[test] fn a_load_clears_the_next_track()                    // set_next(B, PlayNext); load(C); play C tới hết: dừng, không sang B
#[test] fn stop_does_not_decode_the_next_track()             // set_next(B, Stop): loader không được gọi cho B
#[test] fn mtc_sends_a_full_frame_at_the_switch()            // MidiSink giả: có một full-frame mang timecode của B sau chỗ chuyển
#[test] fn artnet_follows_the_switch()                       // PacketSink giả: gói đầu tiên sau chỗ chuyển mang timecode của B, không gói nào lùi về A
// hai test trên dựng MidiSink, PacketSink giả theo cách các test sẵn có trong `src/outputs/mtc.rs`, `src/outputs/artnet.rs` và `tests/engine.rs` đang làm
// media.rs
#[test] fn cancel_stops_resampling()
// file 44,1 kHz dài 60 s, lõi 48 kHz; đặt cờ hủy từ luồng khác sau khi bắt đầu lấy mẫu lại: trả Cancelled trong vòng 200 ms đo thật
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `cargo test -p cuebo-engine --release --test next`. Expected: lỗi biên dịch, chưa có `set_next`.
- [ ] **Step 3: Viết.**
- [ ] **Step 4: Kiểm Rust.** Expected: PASS, cả `--no-default-features` (khi đó bỏ hai kiểm thử MTC nếu chúng cần `midir`; Art-Net vẫn chạy).
- [ ] **Step 5: Commit.** `feat(engine): nạp sẵn track kế, tự chuyển khi hết track, hủy giải mã dừng ngay`

### Task 4: Vỏ Tauri: lệnh `transport_set_next`

**Files:**
- Modify: `app/src-tauri/src/{audio.rs,lib.rs}`

**Interfaces:**
- Consumes: `Engine::set_next`, `EndAction` (Task 3); `EngineTrack` hiện có trong `audio.rs`.
- Produces: `#[tauri::command] pub fn transport_set_next(host: State<'_, AudioHost>, next: Option<EngineTrack>, end_action: EndActionPayload)`, với `EndActionPayload` đọc từ JSON `"stop" | "playNext" | "advance"`.

- [ ] **Step 1: Viết kiểm thử đang hỏng** trong `audio.rs`:

```rust
#[test] fn end_action_reads_the_three_names()        // "stop", "playNext", "advance" -> EndAction tương ứng
#[test] fn an_unknown_end_action_is_refused()         // "loop" -> lỗi khi đọc JSON, lệnh không tới lõi
#[test] fn set_next_reaches_the_engine()              // gọi hàm thân lệnh với AudioHost thử: lõi nhận set_next(Some(B), PlayNext)
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `cargo test -p cuebo --release audio`. Expected: FAIL.
- [ ] **Step 3: Viết** và đăng ký lệnh trong `lib.rs`.
- [ ] **Step 4: Kiểm Rust.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): lệnh transport_set_next cho track kế`

### Task 5: Phát hành: workflow khi có tag và hướng dẫn

**Files:**
- Create: `.github/workflows/release.yml`, `docs/releasing.md`

Yêu cầu:
- Chạy khi đẩy tag khớp `v*.*.*`. Job đầu kiểm phiên bản: tag bỏ chữ `v` phải bằng `version` trong `app/package.json`, `app/src-tauri/tauri.conf.json` và `version` của mọi crate trong workspace; lệch thì dừng với câu báo nêu file lệch.
- Dựng bộ cài cho đúng bốn đích của job `app` trong `ci.yml` (Linux x64, Windows x64, macOS arm64, macOS x64) theo đúng cách `ci.yml` đang dựng; lấy cùng các file `.dmg`, `.exe`, `.msi`, `.deb`.
- Job cuối tạo một **bản phát hành nháp** (draft) tên `Cuebo <phiên bản>`, đính kèm các bộ cài và file `SHA256SUMS.txt`, phần mô tả lấy từ mục của phiên bản đó trong `CHANGELOG.md`. Không tự công bố: chủ dự án công bố bằng tay.
- Quyền: `contents: read` ở mức workflow; chỉ job tạo bản phát hành có `contents: write`. Không dùng secret nào khác `GITHUB_TOKEN`. Không ký số bộ cài (spec mục 11).
- Kiểm cục bộ được: phần kiểm phiên bản là một script nhỏ (`scripts/check-version.sh` hoặc bước shell trong workflow) chạy được trên máy với một tên tag giả. Chạy `actionlint` nếu máy có; không có thì ghi vậy vào báo cáo.

`docs/releasing.md`: các bước chủ dự án làm khi phát hành, theo thứ tự: chuyển mục `[Unreleased]` của `CHANGELOG.md` thành `[0.1.0] - <ngày>`; kiểm phiên bản ở các file trên; commit và gộp vào `main`; gắn tag `v0.1.0` trên `main` rồi đẩy tag; chờ workflow; tải thử từng bộ cài trên máy thật theo `docs/hardware-checklist.md`; công bố bản nháp. Thêm một mục "Before the first public release": kiểm tra trùng nhãn hiệu cho tên Cuebo (spec mục 12) và chạy `tc-probe` trên Windows và macOS thật (spec mục 9, giai đoạn 0).

- [ ] **Step 1:** Viết script kiểm phiên bản và chạy với tag `v0.1.0` (Expected: qua) và `v0.2.0` (Expected: dừng, nêu các file lệch).
- [ ] **Step 2:** Viết `release.yml`; `actionlint` nếu có. Expected: 0 lỗi.
- [ ] **Step 3:** Viết `docs/releasing.md`.
- [ ] **Step 4: Commit.** `chore(release): workflow dựng bộ cài khi gắn tag và tạo bản phát hành nháp`

---

## Mốc B: giao diện và tài liệu (nhánh `feat/show-ui`)

### Task 6: Bốn lỗi nhỏ của giao diện còn để lại từ kế hoạch 5

**Files:**
- Modify: `app/src/transport/engine.ts`, `app/src/transport/engineStatus.ts`, `app/src/panels/{TransportBar.tsx,AudioSettings.tsx,TimecodeSettings.tsx}` và kiểm thử của chúng

Bốn lỗi (theo sổ của kế hoạch 5, `.superpowers/sdd/2026-12-16-audio-engine-and-timecode-out/progress.md` dòng 95 đến 99; lỗi thứ năm, hủy giải mã, thuộc Task 3):
1. Kim phát lùi lại một đoạn bằng độ trễ của thiết bị sau Play và sau mỗi lần seek lúc đang phát: lõi báo mẫu đang được nghe, mẫu này đi sau vị trí bắt đầu cho tới khi âm thanh ra tới loa. Sửa: sau Play hoặc seek, kim phát đứng ở vị trí bắt đầu cho tới khi vị trí lõi báo vượt qua nó, không bao giờ lùi về trước vị trí bắt đầu.
2. Dòng "No audio device" nháy lên lúc mở ứng dụng trước khi thiết bị mở xong, và nháy một lần khi mất thiết bị. Sửa: chưa nhận trạng thái đầu tiên của lõi thì không hiện dòng báo thiết bị.
3. Định tuyến đã lưu ngắn hơn số kênh của thiết bị: giao diện hiện Left/Right mặc định cho các kênh thiếu, trong khi lõi phát Mute. Sửa: giao diện đệm bằng Mute như lõi. Thiết bị hơn 64 kênh: chỉ hiện 64 kênh đầu (`MAX_CHANNELS` của lõi) và một dòng nói các kênh sau không dùng được.
4. Địa chỉ Art-Net unicast được lưu ở mỗi tiền tố hợp lệ trong lúc gõ (gõ `192.168.1.20` thì `192.168.1.2` đã được lưu và gửi gói tới đó). Sửa: lưu khi rời ô hoặc bấm Enter, và chỉ khi địa chỉ hợp lệ.

- [ ] **Step 1: Viết kiểm thử đang hỏng:**

```ts
// transport/engine.test.ts
it("does not step back behind the start after play")       // seek 48000, play, sự kiện playing ở 46080 (trễ 40 ms): vị trí vẫn 48000
it("does not step back behind a seek while playing")
it("moves on once the heard position passes the start")    // sự kiện kế ở 48960: vị trí theo lõi
// TransportBar.test.tsx
it("says nothing about the device before the engine's first status")
// AudioSettings.test.tsx
it("shows mute for channels the saved routing does not cover")
it("offers only the first 64 channels of a larger device")
// TimecodeSettings.test.tsx
it("saves the unicast address on blur, not while typing")
it("does not save an invalid address")
```

- [ ] **Step 2: Chạy, thấy hỏng.** Run: `pnpm --dir app test`. Expected: FAIL ở các test mới.
- [ ] **Step 3: Viết.**
- [ ] **Step 4: Kiểm giao diện.** Expected: PASS; số kiểm thử cũ không giảm.
- [ ] **Step 5: Commit.** `fix(app): kim phát không lùi sau Play, không nháy báo thiết bị, định tuyến thiếu là Mute, địa chỉ Art-Net lưu khi gõ xong`

### Task 7: Hành vi hết track: mô hình, cài đặt, hộp Track

**Files:**
- Modify: `app/src/backend/{port.ts,memory.ts}`, `app/src/document/{tracks.ts,store.ts}`, `app/src-tauri/src/settings.rs`, `app/src/panels/{TrackDialog.tsx,TrackDetails.tsx,SettingsDialog.tsx}`, `app/src/i18n/{en,vi}.json`, các kiểm thử dựng `Track` hoặc `Settings`
- Create: `app/src/document/nextTrack.ts` và kiểm thử, `fixtures/settings-plan5.json`

**Interfaces:**
- Produces:
  - `export type EndOfTrack = "stop" | "playNext" | "advance"` trong `backend/port.ts`; `Track.endOfTrack: EndOfTrack | null`; `Settings.tracks.endOfTrack: EndOfTrack`, `DEFAULT_SETTINGS` là `"stop"`.
  - `document/tracks.ts`: `export function setTrackEndOfTrack(document: ProjectDocument, id: string, value: EndOfTrack | null): ProjectDocument`; kho tài liệu thêm hành động `setTrackEndOfTrack(id, value)`, đi qua `edit` (có undo).
  - `document/nextTrack.ts`: `export function nextTrackOf(document: ProjectDocument, trackId: string | null): Track | null` và `export function endOfTrackFor(track: Track, settings: Settings): EndOfTrack`.
  - Track mới (thả file, New Track, nhân đôi) có `endOfTrack: null`; nhân đôi giữ giá trị của track gốc.

Giao diện:
- Cài đặt, mục Tracks: một nhóm chọn "When a track ends" với ba lựa chọn: *Stop*, *Play the next track*, *Go to the next track and wait*.
- Hộp Track (New/Edit): một ô chọn cùng tên, lựa chọn đầu là *As in Settings (…)* với tên lựa chọn đang dùng trong ngoặc, rồi ba lựa chọn trên. Chi tiết track (`TrackDetails`) hiện giá trị đang có hiệu lực.

- [ ] **Step 1: Viết kiểm thử đang hỏng:**

```ts
// document/nextTrack.test.ts
it("the next track is the one after in the list")
it("the last track has no next track")
it("a track's own choice wins over the settings")
it("null follows the settings")
// document/tracks.test.ts
it("sets and undoes the end of track choice")
it("a duplicated track keeps its end of track choice")
it("new tracks follow the settings")                   // endOfTrack null
// settings/store.test.ts hoặc kiểm thử của backend
it("a settings file without endOfTrack reads as stop") // fixtures/settings-plan5.json
// panels
it("the track dialog offers the settings choice first and names it")
it("settings change the end of track choice")
```
  và trong `settings.rs`:
```rust
#[test] fn plan_5_settings_read_with_stop()            // fixtures/settings-plan5.json: tracks.endOfTrack == "stop", mục khác nguyên vẹn
#[test] fn an_unknown_end_of_track_falls_back_to_stop()   // theo cách settings.rs đang xử lý giá trị lạ của các mục khác
```

- [ ] **Step 2: Chạy, thấy hỏng.** Expected: FAIL.
- [ ] **Step 3: Viết.** `fixtures/settings-plan5.json` là một file cài đặt đầy đủ như kế hoạch 5 để lại (có `audioOutput`, `timecode`), chưa có `tracks.endOfTrack`.
- [ ] **Step 4: Kiểm giao diện và kiểm Rust.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): chọn hành vi hết track trong cài đặt và cho từng track`

### Task 8: Transport: hẹn track kế và đi theo lần tự chuyển

**Files:**
- Modify: `app/src/backend/{port.ts,memory.ts,tauri.ts}` và kiểm thử, `app/src/transport/{port.ts,engine.ts,mock.ts,hooks.ts}` và kiểm thử, `app/src/project/mediaCache.ts` (nếu cần phân tích trước track kế)

**Interfaces:**
- Consumes: `nextTrackOf`, `endOfTrackFor` (Task 7); hợp đồng ở đầu file.
- Produces:
  - `AudioPort.setNext(next: EngineTrack | null, endAction: EndOfTrack): void`; `tauri.ts` gọi `transport_set_next`; `memory.ts` không có lõi nên không cần.
  - `Transport.setNext(next: LoadedTrack | null, endAction: EndOfTrack): void`.
  - `TransportState` không đổi. Khi transport tự chuyển, `trackId` của trạng thái đổi sang track kế.
  - `useTransportSync` gửi `setNext` mỗi khi track đang nạp, track kế (`LoadedTrack` của nó), hoặc hành vi thay đổi; chọn track theo `trackId` của transport khi transport tự chuyển.

Luật:
- `createEngineTransport`: theo mục "Luật của giao diện" của hợp đồng. `load` xóa lời hẹn cục bộ.
- Transport giả (`mock.ts`, dùng khi không có lõi): làm cùng ba hành vi ở cuối track, để chạy trong trình duyệt và kiểm thử được mà không cần lõi.
- Track kế cần độ dài và tần số mẫu (`LoadedTrack`), nên nhạc của nó phải được phân tích trước. Dùng `mediaCache` cho track kế như cho track đang chọn. Chưa phân tích xong thì gửi `setNext(null, …)` và gửi lại khi xong.
- Tự chuyển: ứng dụng gọi `selectTrack(id)` của kho tài liệu. `useTransportSync` thấy track đang chọn bằng `trackId` mà transport đang giữ thì không `load` lại và không seek.
- Người dùng chọn track khác: đi như kế hoạch 5 (`load`), lời hẹn cũ bị xóa, lời hẹn mới được gửi cho track vừa chọn.

- [ ] **Step 1: Viết kiểm thử đang hỏng:**

```ts
// transport/engine.test.ts
it("sends the next track and its end action")
it("load clears the next track")
it("takes over the next track when the engine moves on")   // sự kiện trackId B, cùng seq: state.trackId B, playing, vị trí theo sự kiện
it("ignores a move to a track it was not told about")       // sự kiện trackId C không hẹn: bỏ qua
it("ignores a stale move after the user chose another track") // load(C) seq 7, sự kiện B seq 6: bỏ qua
// transport/mock.test.ts
it("plays the next track at the end when told to")
it("goes to the next track and waits when told to")
it("stops at the end by default")
// transport/hooks (kiểm thử của useTransportSync, với kho tài liệu thật và transport giả)
it("selects the track the transport moved on to without loading it again")
it("tells the transport the next track and the end action")
it("sends the next track again when its timing changes")    // đổi offset của track kế: setNext mới
it("sends no next track for the last track")
it("sends the end action again when the setting changes")
```

- [ ] **Step 2: Chạy, thấy hỏng.** Expected: FAIL.
- [ ] **Step 3: Viết.**
- [ ] **Step 4: Kiểm giao diện.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): hẹn track kế với lõi và đi theo khi lõi tự chuyển track`

### Task 9: Show Mode

**Files:**
- Create: `app/src/show/showMode.ts` và kiểm thử
- Modify: `app/src/document/store.ts`, `app/src/shortcuts/{keymap.ts,actions.ts}`, `app/src/panels/TransportBar.tsx`, các panel có nút sửa (`TrackList.tsx`, `CueList.tsx`, `CueTypeBar.tsx`, `TrackDetails.tsx`, `ProjectMenu.tsx`), `app/src/timeline/CueLayer.tsx`, `app/src/project/{lifecycle.ts,addFiles.ts}`, `app/src/i18n/{en,vi}.json`

**Interfaces:**
- Produces:
  - `showMode.ts`: kho Zustand `useShowMode` với `{ on: boolean }`, `export function setShowMode(on: boolean): Promise<boolean>` (trả về `false` khi người dùng hủy xác nhận), `export function editsLocked(): boolean`.
  - Hành động phím tắt `toggleShowMode`, không có phím mặc định, gán được trong cài đặt phím tắt.

Luật:
- **Một chốt:** mọi hành động sửa tài liệu của kho tài liệu (mọi hàm đi qua `edit` hay `editWith`, cùng `addTrack`, `addTracks`, `duplicateTrack`, `undo`, `redo`, `importCues`, `pasteClip`) không làm gì khi `editsLocked()`; hàm trả id thì trả mảng rỗng hoặc `null` như khi không có gì để làm. Không bị chặn: chọn track, chọn cue, `reset` (mở hoặc đóng dự án, vẫn qua hộp hỏi lưu), `markSaved`.
- Giao diện ẩn hoặc làm mờ các nút sửa và tắt các ô sửa khi Show Mode bật (để người dùng thấy vì sao bấm không ăn); chốt ở kho vẫn là lớp bảo vệ chính.
- Còn chạy: phát, tạm dừng, seek, kéo thanh tiến độ, các phím đi tới cue và chuyển track, Go To Cue, đổi "return to start", ẩn hiện Breakdown, Save, mở cài đặt.
- Thả file lên cửa sổ khi Show Mode bật: bỏ qua.
- Bật Show Mode: không cần xác nhận. Tắt khi đang phát (`playing` hoặc `starting`): hộp xác nhận *Turn off Show Mode while playing?* với *Turn Off* và *Cancel*.
- Thoát (đóng cửa sổ, Quit) khi Show Mode bật và đang phát: hộp xác nhận *Quit while playing?* trước hộp hỏi lưu (nếu có). Hủy thì không thoát.
- Nút Show Mode trên thanh dưới, cạnh nút return to start: khi bật, nút nổi rõ (màu nhấn) và thanh dưới có chữ "Show Mode". Không có viền nháy hay hiệu ứng chuyển động.

- [ ] **Step 1: Viết kiểm thử đang hỏng:**

```ts
// show/showMode.test.ts
it("starts off")
it("turning off while playing asks first and can be cancelled")
it("turning off while stopped does not ask")
// document/store.test.ts
it("refuses every edit while show mode is on")
// lặp qua danh sách mọi hành động sửa của kho với tham số hợp lệ: tài liệu (so sánh sâu) và lịch sử undo không đổi
it("still selects tracks and cues while show mode is on")
// shortcuts/actions.test.ts
it("drop cue keys do nothing in show mode")
it("label, fade, nudge cues, delete, paste and undo do nothing in show mode")
it("transport and go-to keys still work in show mode")
// project/lifecycle.test.tsx
it("asks before quitting while playing in show mode")
it("dropped files are ignored in show mode")
// panels
it("the transport bar shows show mode")
it("edit buttons are disabled in show mode")
```

- [ ] **Step 2: Chạy, thấy hỏng.** Expected: FAIL.
- [ ] **Step 3: Viết.** Danh sách hành động sửa trong kiểm thử của kho phải được dựng từ chính kho (ví dụ một mảng tên hành động trong `store.ts` mà chốt dùng), để hành động sửa thêm về sau không lọt qua chốt mà test không biết.
- [ ] **Step 4: Kiểm giao diện.** Expected: PASS.
- [ ] **Step 5: Commit.** `feat(app): Show Mode khóa mọi thao tác sửa, hỏi lại khi tắt hoặc thoát lúc đang phát`

### Task 10: Tài liệu

**Files:**
- Modify: `CHANGELOG.md`, `docs/user-guide.md`, bản tiếng Việt trong `docs/vi/`, `docs/project-file-format.md`, `docs/known-differences.md`, `docs/roadmap.md`, `README.md` nếu có mục tính năng

Yêu cầu:
- `CHANGELOG.md`, dưới `[Unreleased]`: hành vi hết track, chuyển không hụt, Show Mode, file dự án phiên bản 2, năm lỗi đã sửa, workflow phát hành.
- Hướng dẫn sử dụng (tiếng Anh và tiếng Việt): mục "Running a show": ba hành vi hết track và cách chọn cho từng track; offset riêng của từng track (ví dụ track 1 ở 01:00:00:00, track 2 ở 02:00:00:00) và timecode nhảy khi chuyển; Show Mode khóa gì và còn gì; thoát hay tắt Show Mode lúc đang phát thì phải xác nhận.
- `project-file-format.md`: `schemaVersion` 2, trường `endOfTrack`, file phiên bản 1 mở được, mục *Versions* ghi lý do lên phiên bản.
- `known-differences.md`, mục "Assumed defaults": các giá trị tự chọn trong Global Constraints. Thêm một mục nói Show Mode là phần Cuebo thêm vào, mặc định tắt (spec mục 6), viết theo cách các mục sẵn có của file gọi tên ứng dụng tham chiếu.
- `roadmap.md`: mốc 1B xong; liệt kê các việc còn phải làm trên máy thật trước bản phát hành công khai (trỏ tới `docs/releasing.md`).
- Cài đặt bản chưa ký số (spec mục 11) trong hướng dẫn cài sẵn có (hoặc `user-guide.md` nếu chưa có): Windows SmartScreen (*More info*, *Run anyway*), macOS Gatekeeper (mở bằng chuột phải, *Open*), Linux `.deb`.

- [ ] **Step 1:** Viết. Mỗi câu về hành vi phải khớp với mã ở hai nhánh và hợp đồng; câu nào chưa kiểm được trên bản dựng thì Task 11 kiểm.
- [ ] **Step 2:** Kiểm giao diện (tài liệu không có kiểm thử, nhưng `pnpm --dir app check` vẫn phải qua).
- [ ] **Step 3: Commit.** `docs: chạy show, Show Mode, file dự án phiên bản 2, cài bản chưa ký số`

---

## Mốc C: ghép và kiểm

### Task 11: Ghép hai nhánh, kiểm trên bản dựng, bàn giao

- [ ] **Step 1:** Điều phối gộp `feat/show-ui` vào `feat/show-engine` (`git merge --no-ff --signoff`). Chạy sáu lệnh kiểm, hai lượt `--no-default-features`, và `pnpm --dir app tauri build --no-bundle`. Expected: 0 lỗi.
- [ ] **Step 2:** Kiểm trên bản dựng Linux (khung kiểm ở `/home/tuanha57/private/cuebo-kiro/linux-check/`, công cụ timecode ở `tc-tools/`; nhớ để `.asoundrc` null sang bên khi đo rồi trả lại):
  - Hai track liền nhau (A offset 01:00:00:00, B offset 02:00:00:00 có pre-roll 2 s), "Play the next track": thu đầu ra, nhạc không hụt hay lặp mẫu ở chỗ chuyển; LTC giải mã lại không sai khung, nhảy đúng sang timecode của B trừ pre-roll; MTC có full-frame tại chỗ chuyển và 0 bước sai; Art-Net không lùi khung.
  - "Go to the next track and wait": dừng ở đầu B, Play thì phát B.
  - Track A dài 2 s, B dài 10 phút: chuyển muộn rồi phát.
  - Bấm qua lại giữa các track trong danh sách 20 lần lúc đang phát: bộ nhớ của tiến trình (RSS) không vượt hai track cộng một lần giải mã và không tăng dần.
  - Show Mode bật: thử từng cách sửa ở Review Focus mục 4 bằng phím và chuột; tài liệu không đổi (lưu ra so sánh với bản trước); phát và đi tới cue vẫn chạy; thoát lúc đang phát thì hỏi.
  - File của kế hoạch 5 (`Tour.cuebo` của khung kiểm) mở được, lưu ra phiên bản 2.
  - Lưu dự án 5.000 cue và tự sao lưu (khoảng 1 phút) trong lúc đang phát: thu đầu ra, nhạc không có đoạn im hay vấp, LTC giải mã lại không sai khung trong lúc lưu.
  - Hiệu năng: bảng 5.000 cue, các số đo của kế hoạch 5 không chậm hơn 20%.
  - Năm lỗi của Task 6 và Task 3 không còn.
- [ ] **Step 3:** Rà cả nhánh 1 lượt theo năm mục Review Focus; ghi quyết định và việc để lại vào sổ.
- [ ] **Step 4:** Báo chủ dự án: việc đã xong, việc chờ máy thật (Windows, macOS, `docs/hardware-checklist.md`, `docs/releasing.md` mục "Before the first public release"), và hỏi có gộp vào `main` không. Gắn tag và công bố là việc của chủ dự án.

## Để lại cho kế hoạch sau

- **Giai đoạn 2:** xuất sang bàn điều khiển (grandMA3 trước), marker Reaper, nhập XML, cột TRIGGER/TRIGDELAY, xuất file âm thanh có LTC. Thứ tự bàn điều khiển chờ chủ dự án cho biết thiết bị có để thử (spec mục 12).
- **Từ kế hoạch 5:** ASIO (chỉ khi giai đoạn 0 cho thấy WASAPI thiếu kênh), phát theo dòng cho file dài, chọn tần số mẫu, đồng hồ đo mức, âm thử từng kênh, vòng lặp A–B; LTC nhảy khoảng 2 khung sau khi tạm dừng rồi phát tiếp.
- Chế độ timecode chạy liên tục xuyên các track: spec ghi là không làm.
