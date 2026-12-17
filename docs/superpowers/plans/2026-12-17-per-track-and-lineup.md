# Kế hoạch 16: ẩn/hiện loại cue theo track, Edit All Tracks, Media Line-Up (offset)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mỗi track có tập loại cue ẩn của riêng nó, như CuePoints. Thêm lệnh Edit All Tracks. Thêm chế độ Line-Up: kéo trên thước để căn offset của khe video.

**Architecture:**
- Lược đồ v7 thêm chế độ ẩn/hiện ở cấp dự án và danh sách loại ẩn ở từng track. `CueType.hidden` vẫn là giá trị của chế độ cả dự án.
- Phía TS chỉ có một hàm hỏi "loại này có hiện trên track này không". Mọi chỗ đang đọc `type.hidden` chuyển sang hàm đó.
- Line-Up là một làn cho mỗi khe video, vẽ dưới waveform khi bật Cmd+L. Kéo thanh trên làn để đổi `offsetSeconds` bằng lệnh store sẵn có.
- Không đụng luồng âm thanh.

**Tech Stack:** Rust (`crates/project`), React 19 + Zustand, Vitest, i18next.

**Spec / đầu vào:**
- `cuebo-kiro/plan16-input.md` (W0). Chủ dự án duyệt ngày 17/12: "Approve as proposed", tức 8 câu ở mục 6 theo mặc định.
- `cuebo-kiro/plan16-cuepoints-notes.md` (W2): tóm tắt các trang CuePoints tracks-media, cues, keyboard-shortcuts.

## Global Constraints

- Lược đồ lên **v7**. File v1–v6 vẫn mở được. File v6 mở ra ở chế độ `project` với mọi danh sách rỗng, trông y như trước. Khi lưu luôn ghi v7.
- Dự án mới dùng chế độ `perTrack`.
- Chuyển từ `project` sang `perTrack`: chép tập ẩn hiện có vào mọi track, nên màn hình không đổi gì.
- Chuyển từ `perTrack` sang `project`: một loại bị ẩn khi nó ẩn ở mọi track.
- Track mới lấy tập ẩn của track đang chọn. Không có track nào được chọn thì mọi loại đều hiện. Loại cue mới hiện ở mọi track.
- Reset to Used Types:
  - `perTrack`: mỗi track ẩn mọi loại không có cue trên track đó;
  - `project`: ẩn các loại không có cue trên track nào;
  - cả lệnh là một bước undo.
- Bật/tắt một loại ở chế độ `perTrack` chỉ đổi track đang chọn. Mỗi lần bật/tắt là một bước undo.
- Cue của loại ẩn **trên track đó** thì không gửi OSC và không được chọn sẵn khi xuất, giữ luật cũ. Xuất nhiều track: một loại được chọn sẵn khi nó hiện ở ít nhất một track đã chọn. Nhập vào một track thì theo track đó.
- Phím 1–0 là mười loại đang hiện đầu tiên **trên track đang chọn**.
- Chưa làm việc chép ẩn/hiện từ track này sang track khác.
- Edit All Tracks: một lệnh ở menu Track và ở macOS menu, mở hộp track ở track đầu tiên. Không có phím mặc định.
- Line-Up:
  - Cmd/Ctrl+L bật hoặc tắt; gán lại được trong Settings › Shortcuts;
  - bắt dính theo khung của track; giữ Shift khi kéo thì nhích mịn theo 1 ms;
  - mỗi lần kéo xong là một bước undo; Esc huỷ lần kéo đang dở;
  - offset giữ trong −3600..3600 s (`MAX_VIDEO_OFFSET_SECONDS`, như hộp track và `setVideoOffset`), không đổi lược đồ cho việc này;
  - chưa làm phần cân âm lượng: để kế hoạch 18.
- Show Mode khoá mọi lệnh sửa: bật/tắt loại, Reset to Used Types, đổi chế độ, kéo trên Line-Up.
- Chữ giao diện có cả en và vi. Comment ít, tiếng Anh, chỉ nói lý do.

## Review Focus

1. **Một chỗ còn đọc `type.hidden` trực tiếp** làm danh sách, OSC và xuất lệch nhau. Test grep ở T2. Thêm test: cue của loại ẩn trên track A vẫn gửi OSC trên track B.
2. **File v6 mở ra rồi lưu lại** thì màn hình phải y như trước khi mở. Test round-trip ở T1 và ở T2 qua backend bộ nhớ.
3. **Đổi track đang chọn khi đang ở chế độ `perTrack`**: thanh loại, phím 1–0 và solo đi theo track mới. Solo đã tự thoát. Owner: T2.
4. **Kéo trên làn Line-Up giành sự kiện với kéo cue, kéo khung chọn, scrub và zoom.** Owner: T5.
5. **Video chưa có metadata** (file mất, codec không đọc được) thì vẽ thanh mờ dài tới hết track, vẫn kéo được, không treo. Owner: T5.

---

## Chia việc và nhánh

| Task | Người làm | Phụ thuộc | Nhánh |
|---|---|---|---|
| T0 Edit All Tracks | Kiro | — | `feat/edit-all-tracks` |
| T1 Lược đồ v7 (Rust) | W0 | — | `feat/per-track-schema` |
| T2 TS: `isShown`, store, chuyển các chỗ đọc | W1 | T1 (hợp đồng) | `feat/per-track-ts` |
| T3 Menu, i18n, docs ẩn/hiện theo track | Kiro | T2 | `feat/per-track-ui` |
| T5 Làn Line-Up trên thước | W2 | — | `feat/lineup` |
| T6 Phím Cmd+L, menu, docs Line-Up | Kiro | T5 (tên lệnh) | `feat/lineup-ui` |

- Nhánh tích hợp là `feat/per-track` (worktree `cuebo-kiro/p16-int`), cắt từ main 5bf0d69.
- T1, T5 và T0 chạy song song.
- T5 chỉ dùng `setVideoOffset` sẵn có (`store.ts:42`), không thêm gì vào `store.ts`, để không đụng T2.

## Hợp đồng chung

```rust
// crates/project/src/model.rs
#[serde(rename_all = "camelCase")]
pub enum CueTypeVisibility { PerTrack, Project }   // JSON "perTrack" | "project"
// Project thêm:
#[serde(default = "project_visibility")] pub cue_type_visibility: CueTypeVisibility, // file thiếu → Project
// Track thêm:
#[serde(default)] pub hidden_cue_types: Vec<String>, // id loại; khi đọc: bỏ id lạ và id trùng, theo thứ tự cue_types
// io.rs
pub const SCHEMA_VERSION: u32 = 7;
// Project mới (template / new): cue_type_visibility = PerTrack
```

```ts
// app/src/document/model.ts
type CueTypeVisibility = "perTrack" | "project";
interface ProjectDocument { cueTypeVisibility: CueTypeVisibility; /* … */ }
interface Track { hiddenCueTypes: string[]; /* … */ }
// app/src/document/cueQueries.ts
export function isShown(doc: ProjectDocument, trackId: string | null, typeId: string): boolean;
export function shownTypes(doc: ProjectDocument, trackId: string | null): CueType[];
export function dropSlots(doc: ProjectDocument, trackId: string | null): CueType[];
// store (T2): setCueTypeShown(trackId | null, typeId, shown), setCueTypeVisibility(mode), resetToUsedTypes()
```

Với `trackId` null ở chế độ `perTrack`, mọi loại đều hiện.

---

### Task 0: Edit All Tracks (Kiro)

- [ ] Lệnh `editAllTracks` trong `actions.ts`: mở `trackDialog: { kind: "edit", trackId: tracks[0].id }`. Không có track thì lệnh mờ.
- [ ] Mục "Edit All Tracks…" ở menu Track và macOS menu, i18n en/vi, không có phím mặc định.
- [ ] Test: lệnh mở hộp ở track đầu; Next đi tới track 2.
- [ ] Docs: sửa `known-differences.md:210` ("No Edit All Tracks" là sai), parity `vo-ung-dung.md:70`, `cue.md:148`, user-guide.

### Task 1: Lược đồ v7 (W0)

- [ ] Test viết trước:
  - mở file v6 thì chế độ là `project`, mọi `hiddenCueTypes` rỗng;
  - v6 mở rồi lưu thì ra v7, và mở lại thì vẫn như vậy;
  - v1–v5 vẫn mở được;
  - dự án mới là `perTrack`;
  - id lạ và id trùng bị bỏ khi đọc, thứ tự theo `cue_types`;
  - JSON là `"perTrack"` và `"project"`.
- [ ] Code `model.rs`, `io.rs`, `template.rs` (dự án mới), cùng các chỗ khác tạo `Track` hay `Project` trong Rust (`exchange`, vỏ).
- [ ] Phía vỏ (`app/src-tauri`) không đổi lệnh nào. Nếu có test JSON mẫu trong vỏ thì cập nhật.
- [ ] Sáu kiểm tra. Báo hash.

### Task 2: TS (W1)

- [ ] Kiểu trong `model.ts`, đọc và ghi trong `backend/memory.ts`. Kiểm thêm `tauri.ts` nếu nó có chỗ chuẩn hoá tài liệu.
- [ ] `isShown`, `shownTypes(doc, trackId)`, `dropSlots(doc, trackId)`.
- [ ] Chuyển mọi chỗ đọc `type.hidden` sang hàm trên. Danh sách ở plan16-input 1.2: `store.ts:97`, `cues.ts:306`, `cues/drop.ts:17`, `osc/events.ts:23`, `exchange/importMap.ts:166`, `ImportDialog.tsx:101`, `ExportDialog.tsx:70`, `:315`, `CueTypesDialog.tsx`, `CueTypeBar`, cùng 10 lần gọi `shownTypes` hay `dropSlots`.
- [ ] Test grep: ngoài `cueQueries.ts`, không file nào trong `app/src` còn đọc `.hidden` của một `CueType`.
- [ ] Store:
  - `setCueTypeShown`, `setCueTypeVisibility` (theo luật chuyển chế độ ở Global Constraints), `resetToUsedTypes`, mỗi lệnh một bước undo;
  - track mới lấy tập ẩn của track đang chọn;
  - Show Mode khoá các lệnh này.
- [ ] Test cho Review Focus 1, 2 và 3.
- [ ] Sáu kiểm tra. Báo hash.

### Task 3: Menu, i18n, docs ẩn/hiện theo track (Kiro)

- [ ] Menu Track: "CuePoint Type Visibility Per Track" (có dấu chọn), "Reset Type Visibility to Used Types". Thêm cả vào macOS menu. i18n en/vi.
- [ ] Docs:
  - `known-differences` (dòng 86, 90, 197, 212): đổi thành "ẩn trên track đó"; thêm "chưa có lệnh chép ẩn/hiện giữa các track";
  - user-guide en và vi;
  - parity `cue.md:40`;
  - CHANGELOG.

### Task 5: Làn Line-Up trên thước (W2)

- [ ] Một store phiên `lineUp: { on: boolean }` trong `app/src/timeline/`, không lưu vào file. Lệnh `toggleLineUp` để T6 gắn phím.
- [ ] Độ dài video: thẻ `<video preload="metadata">` ẩn, URL lấy từ đường `video_serve` sẵn có, cache theo đường dẫn. Lỗi hoặc chưa có thì `null`.
- [ ] Làn cho mỗi khe video có file:
  - thanh từ `offsetSeconds` tới `offsetSeconds + duration`, có tên file;
  - không có độ dài thì thanh mờ, dài tới hết track;
  - khe `hidden` vẫn có làn, vẽ mờ.
- [ ] Kéo thanh:
  - bắt dính theo khung, Shift thì theo 1 ms, kẹp −3600..3600;
  - lúc kéo chỉ vẽ, thả ra thì gọi `setVideoOffset` một lần (một bước undo);
  - Esc huỷ lần kéo;
  - Show Mode khoá.
- [ ] Test: kéo đúng theo khung, Shift, kẹp, Esc, undo, video không có metadata, không giành sự kiện với kéo cue, khung chọn, scrub (Review Focus 4 và 5).
- [ ] Sáu kiểm tra. Báo hash.

### Task 6: Phím Cmd+L, menu, docs Line-Up (Kiro)

- [ ] Slot phím `toggleLineUp`, mặc định `Mod+L`, có trong Settings › Shortcuts. Cập nhật các test đếm số slot.
- [ ] Mục "Media Line-Up" (có dấu chọn) ở menu View hoặc Track, theo chỗ CuePoints đặt nếu ghi chép có nói. i18n en/vi.
- [ ] Docs: user-guide en/vi, parity `cue.md:120`, `vo-ung-dung.md:87`, `known-differences` (chưa có cân âm lượng), CHANGELOG.

### Lượt cuối

- Đổi lược đồ: T1 rà riêng 3 lượt. Mọi task đều được rà riêng, nên lượt rà toàn nhánh cuối chỉ cần 1 (CLAUDE.md).
- Sáu kiểm tra trên `feat/per-track`.
