# Cues, Templates, Import/Export, Backup Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Trong Cuebo đặt và sửa được cue đầy đủ: loại cue, thả cue bằng chuột và phím, ghim trên waveform, bảng cue, đếm tới cue kế, Timeline Breakdown, template, nhập và xuất CSV/TAB, tự sao lưu, gán lại phím. Chưa có tiếng: kim phát vẫn chạy theo đồng hồ.

**Architecture:** Tài liệu dự án và định dạng file `.cuebo` không đổi (cue và loại cue đã có trong mô hình từ kế hoạch 3); kế hoạch này thêm các hàm thuần sửa cue, các truy vấn, và giao diện đọc chúng. Trạng thái không lưu vào dự án (cue đang chọn, solo, ô đang sửa) nằm ngoài lịch sử undo. Phía Rust thêm một crate thuần `cuebo-exchange` (đọc, ghi bảng CSV/TAB), hai module trong `cuebo-project` (template, sao lưu), và phần cài đặt mở rộng trong crate vỏ; việc ghép cột khi nhập và dựng dòng khi xuất là hàm thuần TypeScript. Mọi thứ ra ngoài vẫn đi qua cổng `Backend`.

**Tech Stack:** như kế hoạch 3 (Tauri 2, Rust stable, React 19, TypeScript 7, Zustand 5, Vitest 5, i18next, Biome 2, pnpm 10). Thêm một phụ thuộc Rust: `csv` 1 (đọc, ghi CSV đúng RFC 4180: ô có dấu phẩy, ngoặc kép, xuống dòng).

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md` (mục 7 và 8). Bảng đối chiếu: `docs/parity/cue.md`.

Kế hoạch này là kế hoạch 4 trong chuỗi. Nó có hai mốc, mỗi mốc gộp được vào `main`: **mốc A** (Task 1 đến 11) là đặt và sửa cue; **mốc B** (Task 12 đến 18) là template, nhập/xuất, sao lưu, gán lại phím.

## Global Constraints

- Quy tắc của chủ dự án trong `CLAUDE.md` thắng mọi câu trong file này: `git commit -s`, tác giả theo cấu hình repo, không dòng ghi công cho công cụ AI, thông điệp tiếng Việt dạng `feat(app): …`, comment ít và ngắn, làm trên nhánh `feat/cues` cắt từ `main`, gộp bằng `git merge --no-ff --signoff`, không push khi chưa được yêu cầu.
- Không dùng tên "CuePoints" hay từ "CuePoint" trong mã, tên file, chuỗi hiển thị. Ứng dụng nói "cue".
- **Định dạng `.cuebo` không đổi, `schemaVersion` vẫn là 1.** Kế hoạch này không thêm trường nào vào file dự án. Việc nào cần thêm trường thì để lại (xem "Để lại cho kế hoạch sau").
- Thời điểm cue tính bằng khung so với mẫu đầu của nhạc, ở frame rate của track, luôn `>= 0`. Timecode hiển thị = `frame + offsetFrames`, quay vòng ở 24 giờ.
- Cue của loại bị khóa không bị thay đổi bởi bất kỳ thao tác nào (dời, sửa ô, xóa, cắt, đánh số lại, bắt vào kim phát), kể cả khi nằm trong vùng chọn. Cue của loại bị ẩn hoặc không được solo thì không hiện và không được chọn.
- Mọi thay đổi tài liệu là một bước undo; một thao tác của người dùng (kéo một nhóm cue, dán, nhập file, nạp template) là đúng một bước.
- Mọi chuỗi giao diện nằm trong `en.json` và `vi.json`. Bản tiếng Việt giữ nguyên: Cue, Timecode, LTC, MTC, Art-Net, Fade, Offset, Pre-roll, Track, Frame rate. Tiêu đề cột bảng cue: en `TIME, CUE, CUE TYPE, LABEL, FADE, NOTE`; vi `TIME, CUE, LOẠI CUE, NHÃN, FADE, GHI CHÚ`. Dòng tiêu đề của file xuất luôn là tiếng Anh.
- Giao diện chỉ ra ngoài qua `Backend` và `Transport`; ngoài `app/src/backend/` không import `@tauri-apps/api`. Lệnh Rust trả mã lỗi, giao diện đổi mã thành câu.
- Không gọi mạng. Không thêm quyền Tauri nào ngoài sáu quyền đang có (`dialog:allow-open` đã gồm việc chọn thư mục).
- Giá trị mặc định mới (spec và `docs/parity/cue.md`): tự sao lưu bật, 5 phút, giữ 20 bản; bước lùi/tiến 1 khung, 10 khung, 5 giây; đặt nhãn khi tạo cue tắt; khi đặt nhãn thì phát tiếp; fade mặc định để trống; đếm tới cue kế bật; tự cuộn bảng cue bật; kim phát đi theo khi dời cue bật; chiều cao dòng Medium; cột CUE, FADE, NOTE đều hiện; Timeline Breakdown tắt; về đầu khi đổi track bật; hiện số và tên track.
- Task nào đổi điều người dùng thấy thì trong cùng commit: thêm dòng dưới *Unreleased* của `CHANGELOG.md`, sửa `docs/user-guide.md` và `docs/vi/huong-dan-su-dung.md`, và ghi giá trị tự chọn vào `docs/known-differences.md` (mục "Assumed defaults" hoặc "Different on purpose"; gỡ dòng tương ứng khỏi "Not there yet").
- Kiểm trước mỗi commit: sáu lệnh trong `CLAUDE.md`. Trong các task dưới đây, "kiểm giao diện" là `pnpm --dir app test && pnpm --dir app check`; "kiểm Rust" là `pnpm --dir app build && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --release`.

## Review Focus

1. **Cue ở biên của track:** thả cue khi kim phát ở trong pre-roll, ở khung cuối, trên track chưa có file hoặc thiếu file (không biết độ dài); kéo, nudge hoặc bắt một nhóm cue vượt đầu hay cuối track; dán vượt cuối track. Người dùng mong: không cue nào có khung âm hay nằm ngoài nhạc, một nhóm giữ nguyên khoảng cách, cái bị bỏ thì được báo. Kiểm thử ở Task 4, 5, 6.
2. **Loại khóa, ẩn, solo trong thao tác hàng loạt:** chọn tất cả rồi xóa, dời, cắt, đánh số lại khi có loại khóa và loại ẩn; xóa một loại có cue; undo sau đó. Người dùng mong cue khóa và cue không nhìn thấy còn nguyên, undo trả lại đúng từng cue. Kiểm thử ở Task 4, 7, 8.
3. **File nhập lạ:** Excel xuất dấu `;`, có BOM, UTF-16, ô có dấu phẩy và xuống dòng trong ngoặc kép, dòng trống, thiếu cột, timecode ngoài track, khung bị bỏ ở 29.97, nhãn tiếng Việt, 50 000 dòng, file nhị phân đổi đuôi. Người dùng mong: không treo, không nhập nửa chừng, biết bao nhiêu dòng bị bỏ và vì sao. Kiểm thử ở Task 13, 14.
4. **Sao lưu gây hại:** sao lưu làm đổi cờ chưa lưu, ghi khi không có gì thay đổi, ghi đè file dự án hoặc file lạ trong thư mục sao lưu, tên dự án có ký tự cấm trên Windows, thư mục không ghi được (báo lặp lại mỗi 5 phút), mở bản sao lưu rồi Save ghi đè chính nó. Kiểm thử ở Task 16.
5. **Phím và cài đặt:** gõ chữ, số trong ô nhãn làm thả cue hoặc xóa cue; Option trên macOS đổi ký tự (`Option+L` cho `¬`); gán trùng phím; file cài đặt của kế hoạch 3 hoặc file có một mục hỏng làm mất danh sách dự án gần đây và ngôn ngữ. Kiểm thử ở Task 2, 8, 17.

## Cấu trúc file

```
app/src/
  document/     cueText.ts (cú pháp số cue, fade), cueTypes.ts, cues.ts, cueQueries.ts; store.ts (thêm)
  cues/         session.ts (solo, ô đang sửa), bounds.ts, drop.ts, clipboard.ts, cells.ts
  timeline/     cueGeometry.ts, CueLayer.tsx, viewStore.ts; Timeline.tsx (thêm)
  panels/       CueTypeBar, CueTypesDialog, CueList, GoToCueDialog, NextCue, Breakdown, LowerPanel,
                TemplateDialogs, ImportDialog, ExportDialog; SettingsDialog (thêm mục Cues, Backup, Shortcuts)
  exchange/     importMap.ts, exportRows.ts
  project/      backup.ts; lifecycle.ts (thêm)
  shortcuts/    bindings.ts; keymap.ts, actions.ts (thêm)
  backend/      port.ts, memory.ts, tauri.ts (thêm)
app/src-tauri/src/   settings.rs, commands.rs, lib.rs (thêm)
crates/exchange/     crate `cuebo-exchange`
crates/project/src/  names.rs, template.rs, backup.rs
fixtures/            settings-default.json, settings-plan3.json, tables/
docs/parity/cue.md
```

---

## Mốc A: đặt và sửa cue

### Task 1: Soát bảng đối chiếu

`docs/parity/cue.md` đã được viết cùng kế hoạch này từ một lượt đọc tài liệu công khai của CuePoints. Thiết kế mục 4 coi bảng này là tiêu chí nghiệm thu về độ giống, nên nó phải được soát trước khi xây.

**Files:**
- Modify: `docs/parity/cue.md`, `docs/parity/vo-ung-dung.md`, `docs/known-differences.md`

**Interfaces:**
- Produces: bảng đối chiếu mà Task 5 đến 17 tra khi dựng từng màn hình.

- [ ] **Step 1: Đọc lại chín trang nguồn ghi ở đầu `docs/parity/cue.md`**

Chỉ đọc để mô tả hành vi bằng lời của mình; không chép câu chữ, không lưu ảnh của họ vào kho.

- [ ] **Step 2: Sửa từng dòng lệch**

Với mỗi dòng: cột "CuePoints" có đúng điều trang đó nói không; chỗ ghi "Không nêu" có thật là không nêu không. Nếu tài liệu của họ nêu một giá trị mà dòng đó đang ghi `giả định` với giá trị khác, giá trị của họ thắng: sửa dòng, sửa task tương ứng trong file này, và ghi `Ruling:` vào sổ.

- [ ] **Step 3: Cập nhật `docs/parity/vo-ung-dung.md`**

Các dòng đang ghi `kế hoạch 4` mà kế hoạch này không làm đổi thành `về sau`: ẩn/hiện loại cue theo từng track. Các dòng còn lại giữ `kế hoạch 4`; Task 18 đổi chúng theo cái đã xây.

- [ ] **Step 4: Commit**

```bash
git add docs/parity docs/known-differences.md && git commit -s -m "docs: soát bảng đối chiếu với CuePoints cho phần cue"
```

---

### Task 2: Cài đặt mở rộng

Các task sau đều cần thêm cài đặt. Làm một lần ở đây, kèm ba lỗi nhỏ kế hoạch 3 để lại mà phần này làm nặng thêm: một giá trị sai làm bỏ cả file (M2), các lần ghi cài đặt chồng nhau (M3).

**Files:**
- Modify: `app/src-tauri/src/settings.rs`, `app/src/backend/port.ts`, `app/src/backend/memory.ts`, `app/src/settings/store.ts`
- Create: `app/src/settings/store.test.ts`, `fixtures/settings-default.json`, `fixtures/settings-plan3.json`

**Interfaces:**
- Produces (`backend/port.ts`), mọi task sau dùng:

```ts
export type NudgeUnit = "frames" | "seconds";
export interface NudgeStep { amount: number; unit: NudgeUnit }
export type CueColumn = "number" | "fade" | "note";
export type SizedColumn = "time" | "type" | CueColumn;
export interface Settings {
  language: Language | null; recentProjects: string[];
  trackDefaults: { frameRate: FrameRate; preRollSeconds: number };
  returnToStartOnStop: boolean;                                   // bốn trường này không đổi
  tracks: { numbering: "numberAndName" | "numberOnly" | "nameOnly"; skipToStartOnChange: boolean };
  cues: { labelOnCreate: boolean; pauseWhileLabelling: boolean; defaultFadeSeconds: number | null;
          countdown: boolean; autoScroll: boolean; playheadFollowsDrag: boolean;
          rowHeight: "small" | "medium" | "large";
          columns: { id: CueColumn; shown: boolean }[];
          columnWidths: Partial<Record<SizedColumn, number>> };
  layout: { breakdown: boolean; timelineShare: number };
  backup: { enabled: boolean; intervalMinutes: number; keep: number; folder: string | null };
  shortcuts: { nudge: { small: NudgeStep; medium: NudgeStep; large: NudgeStep };
               bindings: Record<string, string | null> };          // vắng = phím mặc định, null = không gán
}
```

- `DEFAULT_SETTINGS` thêm: `tracks: { numbering: "numberAndName", skipToStartOnChange: true }`; `cues: { labelOnCreate: false, pauseWhileLabelling: false, defaultFadeSeconds: null, countdown: true, autoScroll: true, playheadFollowsDrag: true, rowHeight: "medium", columns: [{ id: "number", shown: true }, { id: "fade", shown: true }, { id: "note", shown: true }], columnWidths: {} }`; `layout: { breakdown: false, timelineShare: 0.6 }`; `backup: { enabled: true, intervalMinutes: 5, keep: 20, folder: null }`; `shortcuts: { nudge: { small: { amount: 1, unit: "frames" }, medium: { amount: 10, unit: "frames" }, large: { amount: 5, unit: "seconds" } }, bindings: {} }`.
- `settings/store.ts`: `updateSection<K extends "tracks" | "cues" | "layout" | "backup" | "shortcuts">(key: K, patch: Partial<Settings[K]>): Promise<void>`.
- Rust `Settings` có đúng các mục trên (camelCase). Khoảng hợp lệ, ngoài khoảng thì về mặc định của trường đó: `timelineShare` 0.3 đến 0.8; `intervalMinutes` 1 đến 120; `keep` 1 đến 200; `defaultFadeSeconds` rỗng hoặc 0 đến 3600; `amount` nguyên 1 đến 600; độ rộng cột 40 đến 600; `columns` có đúng ba mục `number`, `fade`, `note`, mỗi mục một lần; `bindings` tối đa 64 khóa, mỗi giá trị tối đa 32 ký tự; `folder` rỗng thành `null`.

- [ ] **Step 1: Viết kiểm thử thất bại**

```rust
// settings.rs
#[test] fn the_default_settings_match_the_shared_fixture()        // Settings::default() → JSON == fixtures/settings-default.json
#[test] fn a_plan_3_settings_file_keeps_its_values()              // fixtures/settings-plan3.json: language vi, một dự án gần đây, frameRate "25", preRoll 2, returnToStart true → giữ đủ; mục mới là mặc định; không sinh settings.bad.json
#[test] fn one_damaged_section_loses_only_itself()                // "backup": "yes", "cues": {"rowHeight": 7} → hai mục đó về mặc định; language và recentProjects giữ nguyên; không sinh settings.bad.json
#[test] fn values_out_of_range_go_back_to_their_defaults()        // timelineShare 2.0, intervalMinutes 0, keep 1000, defaultFadeSeconds -1, amount 0, độ rộng 5
#[test] fn columns_always_hold_number_fade_and_note_once_each()   // thiếu "note" hoặc lặp "fade" → thứ tự mặc định
#[test] fn a_file_that_is_not_a_json_object_is_still_set_aside()  // hành vi cũ giữ nguyên
```

```ts
// settings/store.test.ts
test("the TypeScript defaults match the shared fixture", …);       // DEFAULT_SETTINGS == fixtures/settings-default.json
test("updating a section keeps the other sections", …);
test("saves reach the backend in the order they were made", …);    // hai updateSettings liên tiếp khi lần ghi đầu còn treo: backend nhận đúng thứ tự, giá trị cuối là giá trị sau
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p cuebo --release settings` và `pnpm --dir app test settings`
Expected: FAIL (thiếu trường, thiếu fixture).

- [ ] **Step 3: Cài đặt**

Rust `load`: đọc file thành `serde_json::Value`; không phải đối tượng JSON thì cất sang `settings.bad.json` như cũ. Là đối tượng thì đọc từng khóa cấp một riêng rẽ bằng `serde_json::from_value`; khóa nào hỏng thì lấy mặc định của khóa đó. Sau cùng chạy `repaired()`.

`updateSettings`: xếp hàng các lần ghi. Mỗi lúc chỉ một lần `saveSettings` đang chạy; lần gọi tới trong lúc đó chỉ nhớ giá trị mới nhất và ghi khi lần trước xong.

- [ ] **Step 4: Chạy kiểm thử**

Run: kiểm giao diện, rồi kiểm Rust.
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): cài đặt cho cue, sao lưu, phím tắt; mục hỏng không làm mất cả file"
```

---

### Task 3: Cú pháp số cue và fade

**Files:**
- Create: `app/src/document/cueText.ts`, `cueText.test.ts`

**Interfaces:**
- Consumes: không có.
- Produces:

```ts
export type TextResult<T> = { ok: true; value: T } | { ok: false; error: "format" | "range" };
export interface Fade { fadeUp: number | null; fadeDown: number | null; fadeToNext: boolean }
export const NO_FADE: Fade;
export function parseCueNumber(text: string): TextResult<string | null>;  // lỗi: "format"
export function parseRenumber(text: string): { start: string; step: string } | null;
export function numberSeries(start: string, step: string, count: number): string[];
export function parseFade(text: string): TextResult<Fade>;
export function formatFade(fade: Fade): string;
export function formatSeconds(seconds: number): string;                    // 2 → "2", 1.5 → "1.5", 0.25 → "0.25"
```

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
test("a cue number is whole or decimal", …);
//   "" → null; " 12 " → "12"; "5.1" → "5.1"; "007" → "7"; "5.10" → "5.10"; "0" → "0"
//   lỗi format: "5.", ".5", "a", "1.2345" (quá ba chữ số thập phân), "100000" (quá 99999), "-1", "1e3"
test("N+S asks for renumbering", …);
//   "10+1" → {start:"10", step:"1"}; "1.5+0.5" → {start:"1.5", step:"0.5"}; " 10 + 1 " → như "10+1"
//   null: "10", "10+", "+1", "10+0", "10+a", "10+1+1"
test("a number series is exact in decimals", …);
//   ("10","1",3) → ["10","11","12"]; ("1","0.1",12) → ["1","1.1",…,"1.9","2","2.1"]; ("9.8","0.1",3) → ["9.8","9.9","10"]; ("1.5","0.25",3) → ["1.5","1.75","2"]
test("fade text reads as up, up/down, or to the next cue", …);
//   "" → NO_FADE; "2" → up 2; "1/2" → up 1, down 2; "/2" → down 2; "1.5/0" → up 1.5, down 0; "1,5" → up 1.5; " 1 / 2 " → up 1, down 2; "+" → fadeToNext
//   lỗi format: "abc", "1/2/3", "1e3", "+1", "-1"; lỗi range: "3601", "1/3601"
test("fade text round-trips", …);
//   formatFade: up 2 → "2"; 1 và 2 → "1/2"; chỉ down 2 → "/2"; fadeToNext → "+"; NO_FADE → ""; parseFade(formatFade(x)) cho lại x
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test cueText`
Expected: FAIL, thiếu module.

- [ ] **Step 3: Cài đặt**

`numberSeries` tính bằng số nguyên: nhân cả hai với 10 mũ (số chữ số thập phân lớn nhất), cộng, rồi chia lại và bỏ các số 0 thừa ở cuối. Số cue chuẩn hóa: bỏ số 0 đứng đầu phần nguyên, giữ phần thập phân như đã gõ.

- [ ] **Step 4: Chạy kiểm thử**

Run: `pnpm --dir app test cueText && pnpm --dir app check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): cú pháp số cue, đánh số lại và fade"
```

---

### Task 4: Thao tác cue và loại cue trong tài liệu

**Files:**
- Create: `app/src/document/{cueTypes.ts,cues.ts,cueQueries.ts}` và kiểm thử cùng tên
- Modify: `app/src/document/store.ts`, `store.test.ts`, `defaults.ts`

**Interfaces:**
- Consumes: `cueText.ts`; kiểu ở `backend/port.ts`; `timecode.ts`.
- Produces:

```ts
// defaults.ts
export const CUE_TYPE_COLORS: readonly string[];   // bảy màu mặc định rồi các màu của TRACK_COLORS chưa có trong đó

// cueTypes.ts (hàm thuần)
export const CUE_TYPE_NAME_MAX = 40;
export type NameProblem = "empty" | "tooLong" | "duplicate";
export function checkCueTypeName(doc, name: string, exceptId?: string): NameProblem | null;  // cắt khoảng trắng; trùng không phân biệt hoa thường
export function addCueType(doc, name: string, newId): ProjectDocument;      // tên phải đã qua checkCueTypeName; màu là màu đầu của CUE_TYPE_COLORS chưa loại nào dùng, hết thì quay vòng
export function renameCueType(doc, id, name): ProjectDocument;
export function setCueTypeColor(doc, id, color): ProjectDocument;
export function moveCueType(doc, id, toIndex): ProjectDocument;
export function setCueTypeHidden(doc, id, hidden: boolean): ProjectDocument;
export function setCueTypeLocked(doc, id, locked: boolean): ProjectDocument;
export function removeCueType(doc, id): ProjectDocument;                     // xóa cả cue của loại
export function addTemplateTypes(doc, types: { name: string; color: string }[], newId): { doc: ProjectDocument; added: number };

// cues.ts (hàm thuần)
export interface NewCue { trackId: string; typeId: string; frame: number; label?: string; number?: string | null;
  fadeUp?: number | null; fadeDown?: number | null; fadeToNext?: boolean; note?: string }
export function addCues(doc, cues: NewCue[], newId): { doc: ProjectDocument; ids: string[] };
export function findCueAt(doc, trackId, typeId, frame): Cue | undefined;
export function editableCueIds(doc, ids: readonly string[]): string[];       // bỏ cue thuộc loại khóa và id không tồn tại
export function moveCues(doc, ids, deltaFrames: number, maxFrame: number | null): ProjectDocument;
export function copyCues(doc, ids, deltaFrames: number, maxFrame: number | null, newId): { doc: ProjectDocument; ids: string[] };
export function removeCues(doc, ids): ProjectDocument;
export function updateCue(doc, id, patch: Partial<Pick<Cue, "label" | "number" | "note" | "fadeUp" | "fadeDown" | "fadeToNext">>): ProjectDocument;
export function renumberCues(doc, idsInOrder: readonly string[], start: string, step: string): ProjectDocument;
export interface CueClip { rate: FrameRate; cues: { type: { name: string; color: string }; offsetFrames: number;
  label: string; number: string | null; fadeUp: number | null; fadeDown: number | null; fadeToNext: boolean; note: string }[] }
export function clipFromCues(doc, ids): CueClip | null;                       // offsetFrames tính từ cue sớm nhất; null nếu không có cue nào
export function pasteClip(doc, clip: CueClip, trackId, atFrame: number, maxFrame: number | null, newId): { doc: ProjectDocument; ids: string[]; skipped: number };

// cueQueries.ts (hàm thuần)
export function shownTypes(doc): CueType[];                                    // loại không ẩn, theo thứ tự
export function dropSlots(doc): CueType[];                                     // mười loại không ẩn đầu tiên
export function trackCues(doc, trackId: string | null, solo: readonly string[] | null): Cue[];
//   cue của track thuộc loại không ẩn (và thuộc solo nếu solo khác null), xếp theo frame, rồi thứ tự loại, rồi thứ tự trong tài liệu
export function currentCueIndex(cues: readonly Cue[], frame: number): number;  // cue cuối có frame <= frame; -1 nếu chưa tới cue nào
export function nextCueIndex(cues: readonly Cue[], frame: number): number;     // cue đầu có frame > frame; -1 nếu không còn
export function cueByNumber(cues: readonly Cue[], number: string): Cue | undefined;
export function fadeFrames(cues: readonly Cue[], cue: Cue, rate: FrameRate): number;  // fadeToNext: tới cue kế cùng loại (0 nếu không có); không thì fadeUp đổi ra khung, làm tròn xuống; 0 nếu không có fade
export function formatCountdown(seconds: number): string;                     // 1.14 → "1.1s"; 59.96 → "59.9s"; 75.04 → "1:15"; 3723 → "1:02:03"; luôn làm tròn xuống

// store.ts (thêm)
selectedCueIds: string[]; cueAnchorId: string | null;     // ngoài lịch sử undo
selectCues(ids: string[], anchorId?: string | null): void;
// và các action bọc mọi hàm ở cueTypes.ts, cues.ts (mỗi action một bước undo)
```

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// cueTypes
test("a new type takes the first colour no type uses", …);
test("a type name is trimmed and must be new, whatever the case", …);   // "" → empty; 41 ký tự → tooLong; " lighting " khi đã có "Lighting" → duplicate; đổi tên chính nó thành "LIGHTING" → null
test("removing a type removes its cues and nothing else", …);
test("hiding or locking a type changes only that flag", …);
test("moving a type changes only the order", …);
test("template types are appended, and a name already there is skipped", …);  // có Lighting; nạp [lighting, Lasers] → thêm 1, Lasers đứng cuối với màu của template
// cues
test("added cues take the given values and empty defaults", …);          // label "", number null, không fade, note ""
test("a group moves as one and stops at the first frame", …);            // cue ở 10 và 40, delta -25, → 0 và 30
test("a group moves as one and stops at the last frame", …);             // maxFrame 100, cue ở 60 và 90, delta +25 → 70 và 100
test("without a known length a group moves freely forward", …);          // maxFrame null, delta +10 000
test("cues of a locked type do not move, change, renumber or go away", …);  // ids gồm cả cue khóa: moveCues, updateCue, renumberCues, removeCues để nguyên cue khóa và đổi các cue còn lại
test("a copy gets new ids and leaves the original", …);
test("renumbering writes the series in the order given", …);             // ba id, "10", "0.5" → "10", "10.5", "11"
test("a clip keeps spacing and lands with its first cue at the frame", …);   // cue ở 100, 130, 190; dán tại 500 → 500, 530, 590
test("a clip pasted past the end of the track drops what does not fit", …);  // maxFrame 550 → dán 2, skipped 1
test("a clip from another frame rate keeps real time", …);               // clip 30 fps, offset 30 khung (1 s), dán vào track 25 fps → cách 25 khung
test("a clip brings its cue type when the project has none of that name", …);  // loại "Lasers" chưa có → tạo với màu trong clip; "LIGHTING" khớp "Lighting" đã có
test("pasting into a locked type is skipped and counted", …);
// cueQueries
test("track cues come in time order, then type order", …);
test("hidden types and types outside the solo are left out", …);
test("the current cue is the last one at or before the frame", …);       // cue ở 10, 20: frame 9 → -1; 10 → 0; 19 → 0; 20 → 1
test("the next cue is the first one after the frame", …);                // frame 10 → 1; 20 → -1
test("the first ten shown types are the drop slots", …);                 // 12 loại, loại thứ 2 ẩn → slot 1 là loại 1, slot 2 là loại 3, tổng 10
test("a fade to the next cue stops at the next cue of the same type", …);
test("countdown text", …);                                               // các giá trị ghi ở Interfaces
// store
test("undo after a cue edit restores the cue and keeps a valid selection", …);  // xóa cue đang chọn → selection rỗng; undo → cue trở lại
test("changing track clears the cue selection", …);
test("a cue edit is one undo step", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test document`
Expected: FAIL, thiếu module.

- [ ] **Step 3: Cài đặt**

`moveCues` và `copyCues`: lọc qua `editableCueIds`, rồi kẹp `deltaFrames` sao cho cue sớm nhất `>= 0` và cue muộn nhất `<= maxFrame` (bỏ điều kiện sau khi `maxFrame` là `null`); nhóm dài hơn track thì không dời. `pasteClip`: đổi `offsetFrames` sang frame rate của track đích theo thời gian thật (cùng phép tính với `offsetAtRate` ở `tracks.ts`), khớp loại theo tên không phân biệt hoa thường, tạo loại thiếu, bỏ và đếm cue vượt `maxFrame` hoặc rơi vào loại khóa. `derive` trong store lọc `selectedCueIds` còn lại các cue đang tồn tại trên track đang chọn.

- [ ] **Step 4: Chạy kiểm thử**

Run: `pnpm --dir app test document && pnpm --dir app check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): thao tác cue và loại cue trong tài liệu dự án"
```

---

### Task 5: Thanh loại cue, thả cue, solo, hộp thoại Cue Types

**Files:**
- Create: `app/src/cues/{session.ts,bounds.ts,drop.ts}`, `app/src/panels/{CueTypeBar.tsx,CueTypesDialog.tsx,cues.css}` và kiểm thử
- Modify: `app/src/App.tsx`, `app/src/components/Modal.tsx`, `app/src/panels/ui.ts`, `app/src/project/mediaCache.ts`, `app/src/project/session.ts`, `app/src/panels/ErrorBanner.tsx`, `en.json`, `vi.json`

**Interfaces:**
- Consumes: Task 2 (`settings.cues.defaultFadeSeconds`, `labelOnCreate`), Task 4.
- Produces:

```ts
// project/mediaCache.ts
export function trackLength(trackId: string): { sampleRate: number; frames: number } | null;   // null khi chưa đọc xong, thiếu file, không có file
// project/session.ts: Notice thêm { kind: "info"; key: string; values?: Record<string, unknown> }
// cues/bounds.ts
export interface TrackBounds { track: Track; sampleRate: number; maxFrame: number | null }
export function selectedTrackBounds(): TrackBounds | null;      // maxFrame = khung của mẫu cuối; null khi không biết độ dài
export function playheadFrame(transport: Transport, bounds: TrackBounds): number;  // kẹp vào [0, maxFrame]
// cues/session.ts
export type CueCell = "label" | "number" | "fade" | "note";
export const useCueSession;     // { solo: string[] | null; editing: { cueId: string; cell: CueCell } | null }
export function toggleSolo(typeId: string): void;    // chưa solo → [typeId]; đang solo → thêm hoặc bớt; bớt loại cuối → thoát
export function clearSolo(): void;                   // solo = [] (vẫn ở solo)
export function exitSolo(): void;
// cues/drop.ts
export function dropCue(typeId: string, reach: Pick<Services, "transport">): string | null;   // id của cue mới hoặc cue đã có; null khi không thả
// panels/ui.ts: thêm cueTypesOpen: boolean
```

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// drop.test.ts
test("a cue lands on the playhead's frame on the selected track", …);       // kim ở 2 s, 30 fps → frame 60, loại đã bấm, được chọn
test("in the pre-roll a cue lands on the first frame", …);                  // vị trí âm → frame 0
test("on a track without audio a cue lands on frame 0", …);
test("the same type on the same frame selects the cue already there", …);   // thả hai lần → một cue
test("a new cue takes the default fade from the settings", …);              // defaultFadeSeconds 2 → fadeUp 2
test("nothing is dropped on a hidden, locked or dimmed type, or without a track", …);
// CueTypeBar.test.tsx
test("shows one chip per shown type, with its drop key on the first ten", …);  // 7 loại mặc định: phím 1 đến 7
test("clicking a chip drops a cue", …);
test("Alt-click solos a type, and again adds or removes one", …);
test("in solo the other chips are dimmed and do nothing", …);
test("S leaves solo; Alt-click on S clears the choice and stays in solo", …);
test("solo ends when the track changes or the cue types dialog opens", …);
test("a locked chip shows a lock and drops nothing", …);
// CueTypesDialog.test.tsx
test("adds a type; an empty, long or repeated name is refused with the reason", …);
test("renames, recolours, hides, locks and reorders, each as one undo step", …);
test("deleting a type with cues asks first and names the count", …);        // "Delete Lighting and its 3 cues?"
test("Escape closes only the confirmation, not the dialog under it", …);
test("Tab stays inside the open dialog", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test cues CueType`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

Trước khi dựng giao diện, nạp skill `frontend-design:frontend-design`; dùng bảng màu và phông đã có trong `tokens.css`.

`CueTypeBar` lấp vùng `cue-type-bar`: nút `…` (menu: New Type, Edit Cue Types…), nút S khi đang solo, rồi mỗi loại hiện một nhãn màu có tên, số phím (1 đến 9, 0) cho mười loại đầu, biểu tượng khóa nếu khóa. `CueTypesDialog`: danh sách mọi loại (kể cả ẩn), mỗi dòng có ô tên, ô màu, công tắc hiện và khóa, nút lên xuống, nút xóa; ô "New Type" ở cuối.

`Modal`: giữ tiêu điểm trong hộp thoại (Tab và Shift+Tab quay vòng), và chỉ hộp thoại mở sau cùng xử lý Escape. Đây là lỗi nhỏ M8 của kế hoạch 3; kế hoạch này mở hộp thoại chồng lên nhau nên phải sửa.

- [ ] **Step 4: Chạy kiểm thử và xem bằng mắt**

Run: kiểm giao diện.
Expected: PASS.
Run: `pnpm --dir app dev`, tạo dự án, thả vài file, bấm các nhãn loại khi đang phát.
Expected: cue hiện trong tài liệu (xem bằng undo), solo làm mờ đúng loại, tiếng Việt đúng dấu.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): thanh loại cue, thả cue, solo và hộp thoại Cue Types"
```

---

### Task 6: Ghim cue trên waveform

**Files:**
- Create: `app/src/timeline/{cueGeometry.ts,CueLayer.tsx}` và kiểm thử
- Modify: `app/src/timeline/Timeline.tsx`, `timeline.css`, `Timeline.test.tsx`

**Interfaces:**
- Consumes: Task 4, Task 5 (`useCueSession`, `selectedTrackBounds`); `geometry.ts`; `settings.cues.playheadFollowsDrag`.
- Produces:

```ts
// cueGeometry.ts (hàm thuần)
export interface Marker { cue: Cue; x: number; fadeWidthPx: number; color: string; selected: boolean; locked: boolean }
export const MARKER_MARGIN_PX = 24;
export function markers(cues: readonly Cue[], types: readonly CueType[], view: View, sampleRate: number,
  rate: FrameRate, selected: readonly string[]): Marker[];        // chỉ ghim có x hoặc tam giác fade cắt [-24, widthPx + 24]
export function frameDelta(view: View, sampleRate: number, rate: FrameRate, fromX: number, toX: number): number;
export function rangeBetween(cues: readonly Cue[], anchorId: string | null, targetId: string): string[];  // cả hai đầu; không có mốc → [targetId]
// CueLayer.tsx
export function CueLayer(props: { view: View; track: Track; sampleRate: number; maxFrame: number;
  onSeek(sample: number): void }): JSX.Element;
```

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// cueGeometry
test("a marker sits at its frame's first sample", …);                    // 48 kHz, 30 fps, frame 30, view startSample 0, 480 mẫu/px → x = 100
test("markers outside the view are left out, unless their fade reaches in", …);
test("a drag in pixels becomes whole frames", …);                        // 480 mẫu/px, 30 fps: 10 px = 3 khung; 4 px = 1 khung; 1 px = 0
test("a range runs between the anchor and the target in time order", …);
// CueLayer
test("clicking a marker selects it; Mod-click toggles; Shift-click takes the range", …);
test("dragging a marker moves every selected cue by the same frames, as one undo step", …);
test("a drag stops at the ends of the track", …);
test("Alt-drag leaves the originals and selects the copies", …);
test("a locked cue's marker cannot be dragged", …);
test("the playhead follows a drag only when the setting is on; Ctrl swaps it", …);
test("double-clicking a marker opens its label for editing", …);         // useCueSession.editing = { cueId, cell: "label" }
test("a click that does not move is not an undo step", …);
// Timeline
test("clicking the empty waveform moves the playhead and clears the selection", …);
test("markers follow zoom and scroll", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test timeline`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

`CueLayer` là một lớp phần tử DOM phủ lên canvas waveform (không vẽ lên canvas): mỗi ghim là một `button` đặt bằng `transform: translateX`, có `aria-label` gồm timecode, loại, nhãn; tam giác fade là phần tử con cắt bằng `clip-path`, màu của loại ở độ mờ 25%, cao nhất tại cue và về 0 ở cuối fade. Khi đang kéo, vị trí mới chỉ là trạng thái tạm của lớp; thả chuột mới gọi `moveCues` hoặc `copyCues` (Alt lúc bắt đầu kéo). Lớp chỉ nhận chuột ở các ghim; chỗ trống để sự kiện xuống canvas.

- [ ] **Step 4: Chạy kiểm thử và xem bằng mắt**

Run: kiểm giao diện.
Expected: PASS.
Run: `pnpm --dir app dev`; thả 20 cue, zoom sâu và zoom hết, kéo một nhóm, Alt-kéo.
Expected: ghim đứng đúng vạch thước, không giật khi cuộn.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): ghim cue trên waveform, kéo để dời và Alt-kéo để sao chép"
```

---

### Task 7: Bảng cue

**Files:**
- Create: `app/src/cues/cells.ts`, `app/src/panels/{CueList.tsx,cueList.css}` và kiểm thử
- Modify: `app/src/App.tsx` (vùng `side-panel`, dưới đồng hồ), `en.json`, `vi.json`

**Interfaces:**
- Consumes: Task 2 (`settings.cues.columns`, `columnWidths`, `rowHeight`, `autoScroll`), Task 3, Task 4, Task 5.
- Produces:

```ts
// cues/cells.ts (hàm thuần và một hàm ghi)
export function shownCells(columns: Settings["cues"]["columns"]): CueCell[];   // "number" (nếu hiện) luôn đứng đầu, rồi "label", rồi "fade" và "note" theo thứ tự cài đặt
export function nextCell(cueIds: readonly string[], cells: readonly CueCell[], from: { cueId: string; cell: CueCell },
  move: "next" | "previous" | "up" | "down"): { cueId: string; cell: CueCell } | null;   // "next" ở ô cuối của dòng → ô đầu dòng dưới; hết bảng → null
export type CellProblem = "number" | "fadeFormat" | "fadeRange" | "locked";
export function commitCell(cueId: string, cell: CueCell, text: string): CellProblem | null;
```

Quy tắc `commitCell` cho ô số cue: nếu `parseRenumber(text)` khớp thì đánh số lại. Khi dòng đó nằm trong vùng chọn có từ hai cue trở lên: đánh cho các cue đang chọn theo thứ tự thời gian. Không thì đánh cho dòng đó và mọi dòng **cùng loại** phía dưới trong bảng. Không khớp thì `parseCueNumber`.

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// cells
test("the number column comes first when it is shown", …);
test("Tab walks the cells and wraps to the next row", …);
test("typing 10+1 renumbers this row and the rows of its type below", …);   // Lighting, Sound, Lighting, Lighting; gõ ở dòng 1 → 10, (giữ), 11, 12
test("typing 10+1 with several rows selected renumbers the selection", …);
test("a bad number or fade is refused and changes nothing", …);
test("a cell of a locked type is refused", …);
// CueList
test("lists the selected track's cues in time order with offset timecode", …);   // offset 01:00:00:00, frame 60 ở 30 fps → "01:00:02:00"
test("the type cell carries the type's colour and name", …);
test("optional columns follow the settings, in the settings' order", …);
test("the row at or before the playhead is marked current", …);              // aria-current="true"
test("the current row is scrolled into view while playing, unless auto-scroll is off", …);
test("clicking a time moves the playhead to that cue", …);
test("click selects a row; Mod-click toggles; Shift-click takes the range", …);
test("double-click or Enter on a cell edits it; Enter applies; Escape restores", …);
test("Tab applies and moves to the next cell; Up and Down move by row", …);
test("a refused value keeps the cell open and says why", …);
test("dragging a column edge resizes it and the width is saved", …);
test("the list is empty with a hint when the track has no cues", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test cells CueList`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

Bảng dùng `role="grid"`; ô TIME, CUE TYPE không sửa được. Ô đang sửa là một `input` thật (nên phím tắt không Mod đã tự nghỉ, theo luật ở `keymap.ts`). Ô nào đang sửa lấy từ `useCueSession.editing`, để phím L, F và việc đặt nhãn khi tạo cue (Task 8) mở được ô từ ngoài bảng. Độ rộng cột ghi vào `settings.cues.columnWidths` khi thả chuột, không ghi trong lúc kéo.

- [ ] **Step 4: Chạy kiểm thử và xem bằng mắt**

Run: kiểm giao diện.
Expected: PASS.
Run: `pnpm --dir app dev`; 200 cue trên một track, phát, sửa nhãn tiếng Việt, gõ `1+1`, gõ `1/2`.
Expected: dòng đang phát luôn trong tầm nhìn, gõ không bị giật.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): bảng cue với sửa tại chỗ, đánh số lại và cú pháp fade"
```

---

### Task 8: Phím tắt cue, cắt dán, Go to Cue, đặt nhãn khi tạo

**Files:**
- Create: `app/src/cues/clipboard.ts`, `app/src/panels/GoToCueDialog.tsx` và kiểm thử
- Modify: `app/src/shortcuts/{keymap.ts,actions.ts,useShortcuts.ts}`, `keymap.test.ts`, `app/src/cues/{session.ts,drop.ts}`, `app/src/main.tsx`, `app/src/panels/ui.ts`, `en.json`, `vi.json`

**Interfaces:**
- Consumes: Task 2 (`settings.cues.labelOnCreate`, `pauseWhileLabelling`, `settings.shortcuts.nudge`), Task 4 đến 7.
- Produces:

```ts
// keymap.ts: Action thêm
"previousCue" | "nextCue" | "snapCuesToPlayhead" | "labelCue" | "fadeCue"
| "dropCue1" | … | "dropCue10" | "deleteCues" | "selectAllCues" | "goToCue" | "toggleBreakdown"
| "toggleLabelOnCreate" | "togglePauseWhileLabelling"
| "nudgeCuesBackSmall" | "nudgeCuesForwardSmall" | "nudgeCuesBackMedium" | "nudgeCuesForwardMedium"
| "nudgeCuesBackLarge" | "nudgeCuesForwardLarge"
// cues/session.ts
export function beginEdit(cueId: string, cell: CueCell, reach: Pick<Services, "transport">): void;  // tạm dừng nếu cài đặt bảo vậy và đang phát
export function endEdit(reach: Pick<Services, "transport">): void;                                   // phát tiếp nếu chính beginEdit đã tạm dừng
export function activeCue(cues: readonly Cue[], frame: number): Cue | undefined;   // cue đang chọn nếu chỉ chọn một; không thì cue tại hoặc trước frame
// cues/clipboard.ts
export const CUE_MIME = "application/x-cuebo-cues+json";
export function installCueClipboard(reach: Pick<Services, "transport">, target?: Document): () => void;
// panels/ui.ts: thêm goToCueOpen: boolean
```

Phím mặc định mới: `previousCue` `ArrowUp`; `nextCue` `ArrowDown`; `snapCuesToPlayhead` `S`; `labelCue` `L`; `fadeCue` `F`; `dropCue1` đến `dropCue9` là `1` đến `9`, `dropCue10` là `0`; `deleteCues` `Delete` và `Backspace`; `selectAllCues` `Mod+A`; `goToCue` `Mod+G`; `toggleBreakdown` `Mod+T`; `toggleLabelOnCreate` `Mod+Alt+L`; `togglePauseWhileLabelling` `Mod+Alt+P`; sáu hành động `nudgeCues…` là `Alt+` cộng phím của hành động `nudge…` tương ứng (`Alt+ArrowLeft`, `Alt+Shift+ArrowLeft`, `Mod+Alt+ArrowLeft`, và ba phím bên phải).

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// keymap
test("Alt is part of a combination", …);                              // Alt+ArrowLeft → nudgeCuesBackSmall; ArrowLeft → nudgeBackSmall
test("with Alt held the key is read from its position, not its character", …);
//   macOS: { key: "¬", code: "KeyL", altKey, metaKey } → toggleLabelOnCreate; { key: "π", code: "KeyP", altKey, metaKey } → togglePauseWhileLabelling
test("plain keys, Delete and Alt combinations type in a text field", …);   // "1", "S", "L", Delete, Backspace, Alt+ArrowLeft trong input → null
test("Mod+A and Mod+Alt+arrow belong to the text in a text field", …);
test("a held key does not drop a second cue", …);                     // event.repeat với "1" → không chạy; với ArrowLeft → chạy
// actions
test("Down and Up go to the next and previous cue and select it", …); // kim đúng tại một cue: Up về cue trước đó
test("S brings the earliest selected cue to the playhead and keeps the spacing", …);
test("Alt+arrow moves the playhead and the selected cues by the same step", …);
test("the step sizes come from the settings", …);                     // small { amount: 2, unit: "frames" } → 2 khung; large { amount: 3, unit: "seconds" } ở 25 fps → 75 khung
test("number keys drop on the first ten shown types", …);
test("Delete removes the selected cues, except locked ones", …);
test("Mod+A selects every listed cue of the track, not hidden ones", …);
test("L and F open the label and fade of the active cue", …);
test("labelling pauses and resumes only when the setting says so", …);  // pauseWhileLabelling bật, đang phát → tạm dừng khi mở, phát lại khi Enter hoặc Escape; đang dừng sẵn → không tự phát
test("with label-on-create a dropped cue opens its label", …);
test("Mod+Alt+L and Mod+Alt+P flip their settings", …);
// clipboard
test("copy puts the selected cues on the clipboard and leaves them", …);
test("cut removes them, except locked ones", …);
test("paste lands the earliest cue on the playhead, on the selected track, and selects the pasted cues", …);
test("paste past the end of the track says how many were left out", …);  // notice kind "info"
test("copy and paste in a text field are left to the text", …);
test("pasting text that is not cues does nothing", …);
// GoToCueDialog
test("Enter moves the playhead to the cue with that number and selects it", …);
test("an unknown number says so and keeps the dialog open", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test shortcuts clipboard GoToCue`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

`pressed()` trong `keymap.ts`: không còn trả `null` khi giữ Alt; thêm tiền tố theo thứ tự `Mod+`, `Alt+`, `Shift+`. Khi `altKey` thì tên phím lấy từ `event.code` (`KeyL` → `L`, `Digit1` → `1`, các phím có tên giữ nguyên). Thêm `selectAllCues` và sáu hành động `…Large` có Alt vào `TEXT_EDITING`.

Cắt, sao chép, dán không đi qua `keydown` mà qua sự kiện `copy`, `cut`, `paste` của trang: như vậy chạy được cả khi menu Edit của macOS nhận phím trước. `copy` ghi `CUE_MIME` (JSON của `CueClip`) và `text/plain` (mỗi cue một dòng, các ô cách nhau bằng tab, cùng cột với file xuất, không dòng tiêu đề); đồng thời nhớ clip trong bộ nhớ. `paste` dùng `CUE_MIME` nếu có; nếu không có mà `text/plain` trùng đúng văn bản lần sao chép gần nhất thì dùng clip trong bộ nhớ. Bỏ qua khi tiêu điểm ở ô chữ, khi có hộp thoại mở, hoặc khi không ở màn hình dự án.

`CueLayer` (Task 6) và `CueList` (Task 7) chuyển sang mở và đóng ô sửa qua `beginEdit`, `endEdit`.

- [ ] **Step 4: Chạy kiểm thử**

Run: kiểm giao diện.
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): phím tắt cue, cắt dán, Go to Cue và đặt nhãn khi tạo cue"
```

---

### Task 9: Đếm tới cue kế, Timeline Breakdown, chiều cao waveform

**Files:**
- Create: `app/src/timeline/viewStore.ts`, `app/src/panels/{NextCue.tsx,Breakdown.tsx,LowerPanel.tsx}` và kiểm thử
- Modify: `app/src/timeline/Timeline.tsx`, `app/src/panels/TimecodeClock.tsx`, `TimecodeClock.test.tsx`, `app/src/App.tsx`, `App.css`, `en.json`, `vi.json`

**Interfaces:**
- Consumes: Task 2 (`settings.cues.countdown`, `settings.layout`), Task 4 (`trackCues`, `currentCueIndex`, `nextCueIndex`, `formatCountdown`), Task 6 (`markers`).
- Produces:

```ts
// timeline/viewStore.ts
export const useTimelineView;    // { view: View | null; sampleRate: number }; Waveform ghi vào mỗi khi view đổi, xóa khi gỡ
// panels/LowerPanel.tsx: NextCue (khi countdown bật) ở trên; dưới là Breakdown khi settings.layout.breakdown, không thì TrackDetails
```

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// TimecodeClock
test("shows the time to the next cue and since the previous one", …);     // cue ở 1 s và 5 s, kim ở 3,9 s → "1.1s" và "-2.9s"
test("shows a dash where there is no next or previous cue", …);
test("shows no countdown when the setting is off", …);
// NextCue
test("names the next cue by type and label, with a large countdown", …);
test("a next cue without a label shows its type alone", …);
// Breakdown
test("has one row per shown type, in type order", …);
test("marks sit at the same x as the markers on the waveform", …);        // cùng view → cùng x với Task 6
test("clicking a mark selects the cue and moves the playhead to it", …);
test("in solo only the soloed types have rows", …);
// App
test("Mod+T swaps the track details for the breakdown, and the choice is saved", …);
test("dragging the divider under the waveform changes its share and saves it", …);   // kẹp trong 0.3 đến 0.8
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test TimecodeClock NextCue Breakdown App`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

Hàng `timeline` và `lower` của lưới trong `App.css` lấy tỉ lệ từ một biến CSS đặt theo `settings.layout.timelineShare`. Thanh kéo là một phần tử `role="separator"` giữa hai vùng, kéo được bằng chuột và bằng phím mũi tên lên xuống khi có tiêu điểm; ghi cài đặt khi thả.

- [ ] **Step 4: Chạy kiểm thử và xem bằng mắt**

Run: kiểm giao diện.
Expected: PASS.
Run: `pnpm --dir app dev` ở 1280×800 và 1920×1080.
Expected: đếm ngược đọc được từ xa, các hàng của Breakdown thẳng với ghim phía trên khi zoom và cuộn.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): đếm tới cue kế, Timeline Breakdown và kéo đổi chiều cao waveform"
```

---

### Task 10: Cài đặt: mục Cues và phần thêm của mục Tracks

**Files:**
- Modify: `app/src/panels/SettingsDialog.tsx`, `SettingsDialog.test.tsx`, `settings.css`, `en.json`, `vi.json`

**Interfaces:**
- Consumes: Task 2 (`updateSection`), Task 3 (`formatSeconds`).
- Produces: mục `cues` đứng đầu danh sách mục; thứ tự mục sau kế hoạch này: Cues, Tracks, Backup (Task 16), Shortcuts (Task 17), Language.

Mục Cues, theo thứ tự: Label cues when they are created; While labelling (Keep playing / Pause); Default fade (seconds, để trống là không có); Countdown to the next and from the previous cue; Return to start on stop; Auto-scroll the cue list; Move the playhead with a dragged cue; Row height (Small, Medium, Large); Columns (ba dòng CUE, FADE, NOTE có ô tích và nút lên xuống; nút Reset Order, Reset Widths). Mục Tracks thêm: Track numbering (Number and name / Number only / Name only); Go to the start when changing tracks.

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
test("the Cues section shows every option with its saved value", …);
test("each option applies at once and is saved", …);
test("the default fade accepts 0 to 3600 or empty, and refuses anything else", …);   // "1,5" → 1.5; "abc" và "3601" bị từ chối, giá trị cũ còn nguyên
test("columns can be ticked and reordered; Reset Order and Reset Widths each leave the other alone", …);
test("Restore Defaults in Cues leaves Tracks, Backup and Shortcuts alone", …);
test("Restore Defaults in Tracks also resets numbering and go-to-start", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test SettingsDialog`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

Theo khuôn của hai mục đã có. "Return to start on stop" đọc và ghi `returnToStartOnStop` ở cấp trên cùng, cùng giá trị với phím R.

- [ ] **Step 4: Chạy kiểm thử**

Run: kiểm giao diện.
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): cài đặt mục Cues và phần thêm của mục Tracks"
```

---

### Task 11: Việc kế hoạch 3 để lại cho track

**Files:**
- Modify: `app/src/document/tracks.ts`, `tracks.test.ts`, `store.ts`, `app/src/panels/{TrackDialog.tsx,TrackList.tsx,TransportBar.tsx}` và kiểm thử, `app/src/transport/hooks.ts`, `app/src/shortcuts/{keymap.ts,actions.ts}`, `en.json`, `vi.json`

**Interfaces:**
- Consumes: Task 2 (`settings.tracks`).
- Produces:

```ts
// keymap.ts: Action thêm "toTrackEnd" (không có phím mặc định; nút Go to End trên thanh phát gọi nó)
// tracks.ts
export function duplicateTrack(doc, id: string, name: string, newId): { doc: ProjectDocument; id: string };  // bản sao đứng ngay sau bản gốc, chép cả cue với id mới
```

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
test("a duplicate sits after the original with its cues under new ids", …);
test("Duplicate Track in the dialog adds a copy named after the original and selects it", …);   // en "Intro copy", vi "Intro (bản sao)"
test("Previous Track and Next Track in the dialog apply the fields and move on", …);            // trường sai thì ở lại và báo lỗi
test("Go to End puts the playhead on the last sample", …);
test("with go-to-start off, changing track keeps the time position", …);                        // đang ở 12 s → track mới ở 12 s (bắt vào khung); track mới ngắn hơn → ở cuối
test("with go-to-start on, changing track goes to the start of the pre-roll", …);
test("editing a track's pre-roll still puts the playhead at the start", …);                     // hành vi của kế hoạch 3 giữ nguyên
test("track numbering follows the setting", …);                                                 // "1. Intro", "1" hoặc "Intro"
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test tracks TrackDialog TransportBar transport`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

`useTransportSync`: khi id của track đổi và `skipToStartOnChange` tắt, nhớ vị trí cũ theo giây trước khi `load`, rồi `seek` tới giây đó ở tần số mẫu của track mới, bắt vào khung.

- [ ] **Step 4: Chạy kiểm thử**

Run: kiểm giao diện, rồi kiểm Rust (mốc A xong: chạy đủ sáu lệnh).
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): nhân đôi track, đi lần lượt các track, tới cuối track, giữ vị trí khi đổi track"
```

- [ ] **Step 6: Mốc A**

Mốc A xong: cue đặt và sửa được đủ. Nhánh ở trạng thái gộp được vào `main`. Ghi vào sổ, rồi làm tiếp mốc B; việc gộp và đẩy vẫn chờ chủ dự án.

---

## Mốc B: template, nhập và xuất, sao lưu, gán lại phím

### Task 12: Template

**Files:**
- Create: `crates/project/src/{names.rs,template.rs}`, `crates/project/tests/template.rs`, `app/src/panels/TemplateDialogs.tsx` và kiểm thử
- Modify: `crates/project/src/{lib.rs,model.rs}`, `app/src-tauri/src/{commands.rs,lib.rs}`, `app/src/backend/{port.ts,memory.ts,tauri.ts}` và kiểm thử, `app/src/project/lifecycle.ts`, `app/src/panels/{ProjectMenu.tsx,StartScreen.tsx}`, `en.json`, `vi.json`, `docs/project-file-format.md`

**Interfaces:**
- Consumes: Task 4 (`addTemplateTypes`).
- Produces:

```rust
// crates/project: ProjectError thêm InvalidName, Exists, NotATemplate
// names.rs
pub fn safe_file_stem(name: &str) -> Result<String, ProjectError>;
// template.rs
pub const TEMPLATE_EXTENSION: &str = "cuebo-template";
#[derive(Serialize, Deserialize)] pub struct TemplateType { pub name: String, pub color: String }
pub fn list_templates(dir: &Path) -> Vec<String>;
pub fn load_template(dir: &Path, name: &str) -> Result<Vec<TemplateType>, ProjectError>;
pub fn save_template(dir: &Path, name: &str, types: &[TemplateType], create_new: bool) -> Result<(), ProjectError>;
```

```ts
// port.ts: BackendErrorCode thêm "invalidName" | "notATemplate"
listTemplates(): Promise<string[]>;
loadTemplate(name: string): Promise<{ name: string; color: string }[]>;
saveTemplate(name: string, types: { name: string; color: string }[], mode: "replace" | "create"): Promise<void>;
// lifecycle.ts
newProject(template?: string): Promise<void>;      // không template: bảy loại mặc định
```

File template: `{ "format": "cuebo-template", "schemaVersion": 1, "cueTypes": [{ "name": "Lighting", "color": "#F2B33D" }] }`, nằm ở `<Documents>/Cuebo/Templates/<tên>.cuebo-template`. Lệnh Tauri: `templates_list`, `template_load`, `template_save`.

- [ ] **Step 1: Viết kiểm thử thất bại**

```rust
#[test] fn a_safe_name_is_kept_as_typed()                    // "Tour 2027", "Đèn chính"
#[test] fn names_that_could_leave_the_folder_are_refused()   // "", "  ", ".", "..", "a/b", "a\\b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "a\nb", "a.", " a", "CON", "com1", "LPT9", tên 81 ký tự
#[test] fn a_saved_template_loads_with_the_same_types_in_order()
#[test] fn saving_as_new_refuses_to_replace_a_template()     // Exists; file cũ nguyên
#[test] fn listing_gives_names_in_order_and_skips_other_files()   // thư mục chưa có → rỗng; file .txt và thư mục con bị bỏ qua
#[test] fn a_file_that_is_not_a_template_is_refused()        // JSON khác, format sai, schemaVersion 2, màu sai "#12", tên rỗng, 201 loại
#[test] fn a_failed_save_leaves_the_old_template()           // ghi qua file tạm rồi đổi tên, như file dự án
```

```ts
test("New Project with a template starts with that template's types", …);
test("a template that cannot be read leaves the start screen up and says why", …);
test("Save Template asks for a name and saves every type's name and colour in order", …);
test("saving over a template asks first", …);
test("a name the system cannot store is refused with the reason", …);
test("Load Template adds the missing types as one undo step and says how many", …);   // 0 thêm → câu "already there"
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p cuebo-project --release template` và `pnpm --dir app test Template lifecycle`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

`safe_file_stem`: cắt khoảng trắng hai đầu để so, nhưng tên có khoảng trắng hoặc dấu chấm ở đầu hay cuối thì từ chối chứ không tự sửa; cấm các ký tự `/ \ : * ? " < > |` và ký tự điều khiển; cấm tên thiết bị của Windows (không phân biệt hoa thường); tối đa 80 ký tự. Thư mục template lấy từ `app.path().document_dir()`; tạo khi lưu lần đầu. Màn hình khởi động có một ô chọn cạnh New Project: "Default cue types" và các template đang có.

- [ ] **Step 4: Chạy kiểm thử**

Run: kiểm giao diện, rồi kiểm Rust.
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat: template loại cue, lưu trong Documents/Cuebo/Templates"
```

---

### Task 13: Crate `cuebo-exchange`: đọc và ghi bảng

**Files:**
- Create: `crates/exchange/Cargo.toml`, `crates/exchange/src/lib.rs`, `crates/exchange/tests/tables.rs`, `fixtures/tables/*`
- Modify: `app/src-tauri/Cargo.toml`, `app/src-tauri/src/{commands.rs,lib.rs}`, `app/src/backend/{port.ts,memory.ts,tauri.ts}` và kiểm thử

**Interfaces:**
- Produces:

```rust
pub const MAX_TABLE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_TABLE_ROWS: usize = 50_000;
#[derive(Serialize, Deserialize)] #[serde(rename_all = "lowercase")] pub enum Delimiter { Comma, Semicolon, Tab }
#[derive(Serialize, Deserialize)] pub struct Table { pub delimiter: Delimiter, pub rows: Vec<Vec<String>> }
pub enum ExchangeError { Io(String), TooLarge, NotText, Exists }
pub fn decode_text(bytes: &[u8]) -> Result<String, ExchangeError>;
pub fn sniff_delimiter(text: &str) -> Delimiter;
pub fn read_table(path: &Path) -> Result<Table, ExchangeError>;
pub fn write_table(path: &Path, table: &Table, bom: bool, create_new: bool) -> Result<(), ExchangeError>;
```

```ts
// port.ts: BackendErrorCode thêm "tooLarge" | "notText"
export type Delimiter = "comma" | "semicolon" | "tab";
export interface Table { delimiter: Delimiter; rows: string[][] }
readTable(path: string): Promise<Table>;
writeTable(path: string, table: Table, mode: "replace" | "create"): Promise<void>;   // CSV có BOM, TAB không; "semicolon" bị từ chối
pickTableToImport(): Promise<string | null>;                                         // csv, tsv, tab, txt
pickTableSavePath(suggestedName: string, format: "csv" | "tab"): Promise<string | null>;
pickFolder(): Promise<string | null>;
export function joinPath(folder: string, fileName: string): string;                  // dùng "\" khi folder có "\", không thì "/"
```

Lệnh Tauri: `table_read`, `table_write`.

- [ ] **Step 1: Viết kiểm thử thất bại**

Fixture trong `fixtures/tables/`: `plain.csv`, `excel-semicolon-bom.csv` (BOM, dấu `;`, nhãn tiếng Việt), `quoted.csv` (ô có dấu phẩy, ngoặc kép lặp đôi, xuống dòng trong ngoặc kép), `utf16le.txt` (BOM FF FE, tab), `latin1.csv` (byte 0xE9), `ragged.csv` (dòng thiếu và thừa ô, dòng trống), `binary.csv` (512 byte có NUL).

```rust
#[test] fn reads_a_plain_csv()                                 // 3 dòng × 4 ô, Comma
#[test] fn reads_semicolons_and_a_bom_from_a_spreadsheet()     // Semicolon; ô đầu không dính BOM; "Đèn mở màn" còn nguyên
#[test] fn reads_quoted_cells_with_commas_quotes_and_newlines()
#[test] fn reads_utf16_with_a_byte_order_mark()                // Tab
#[test] fn bytes_that_are_not_utf8_are_read_as_latin1()        // 0xE9 → "é"
#[test] fn ragged_rows_keep_their_own_length_and_blank_lines_are_dropped()
#[test] fn a_binary_file_is_not_text()                         // NotText
#[test] fn a_file_over_the_size_limit_is_refused_before_reading()   // TooLarge
#[test] fn a_table_over_the_row_limit_is_refused()             // 50 001 dòng → TooLarge
#[test] fn a_folder_or_a_device_is_refused()                   // Io; không treo (không mở FIFO)
#[test] fn the_delimiter_is_the_one_every_line_has()           // "a;b,c\n1;2,3\n4;5" → Semicolon; không dấu nào → Comma; hòa → Tab rồi Semicolon rồi Comma
#[test] fn a_written_csv_reads_back_the_same()                 // ô có dấu phẩy, ngoặc kép, xuống dòng, tiếng Việt; có BOM; kết thúc dòng CRLF
#[test] fn a_written_tab_file_has_no_tab_or_newline_inside_a_cell()   // thay bằng dấu cách; kết thúc dòng LF; không BOM
#[test] fn writing_as_new_refuses_an_existing_file()           // Exists
#[test] fn a_failed_write_leaves_the_old_file()
```

```ts
test("readTable and writeTable pass the table through the shell command", …);   // tên tham số đúng: path, table, bom, createNew
test("MemoryBackend keeps written tables and can be seeded with one", …);
test("joinPath follows the folder's separator", …);                            // ("C:\\out", "a.csv") → "C:\\out\\a.csv"; ("/out", "a.csv") → "/out/a.csv"; ("/out/", "a.csv") → "/out/a.csv"
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p cuebo-exchange --release`
Expected: FAIL, crate chưa có.

- [ ] **Step 3: Cài đặt**

`read_table`: xem `metadata` trước; không phải file thường thì `Io`, quá `MAX_TABLE_BYTES` thì `TooLarge`; rồi mới đọc. `decode_text`: BOM UTF-8 thì bỏ BOM; BOM UTF-16 LE hoặc BE thì giải mã UTF-16; UTF-8 hợp lệ thì dùng; còn lại đọc từng byte thành một ký tự (Latin-1). Có byte NUL ở văn bản không phải UTF-16 thì `NotText`. `sniff_delimiter`: trong 20 dòng không trống đầu tiên, đếm mỗi dấu ở ngoài ngoặc kép; chọn dấu có số lần ít nhất trên một dòng là lớn nhất và khác 0. Đọc bằng `csv::ReaderBuilder` với `flexible(true)`, `has_headers(false)`. Ghi qua file tạm cùng thư mục rồi đổi tên, như file dự án.

- [ ] **Step 4: Chạy kiểm thử**

Run: kiểm giao diện, rồi kiểm Rust.
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(exchange): đọc và ghi bảng CSV, TAB cho việc nhập và xuất cue"
```

---

### Task 14: Nhập cue từ CSV và TAB

**Files:**
- Create: `app/src/exchange/importMap.ts`, `app/src/panels/ImportDialog.tsx` và kiểm thử
- Modify: `app/src/panels/{ProjectMenu.tsx,ui.ts}`, `app/src/shortcuts/{keymap.ts,actions.ts}`, `en.json`, `vi.json`

**Interfaces:**
- Consumes: Task 3 (`parseCueNumber`, `parseFade`), Task 4 (`addCues`, `addCueType`, `NewCue`), Task 5 (`selectedTrackBounds`), Task 13 (`readTable`, `pickTableToImport`).
- Produces:

```ts
export type ImportField = "time" | "label" | "number" | "fade" | "note" | "type";
export interface ImportMapping { header: boolean; columns: Partial<Record<ImportField, number>>;
  timeFormat: "timecode" | "seconds"; typeId: string }          // typeId: loại dùng khi không ghép cột loại hoặc ô loại trống
export function guessMapping(rows: string[][], rate: FrameRate, typeId: string): ImportMapping;
export interface ImportTarget { trackId: string; rate: FrameRate; offsetFrames: number; maxFrame: number | null }
export interface ImportResult { cues: (Omit<NewCue, "typeId"> & { typeName: string | null })[]; newTypes: string[];
  skipped: { unreadable: number; outside: number } }
export function mapRows(rows: string[][], mapping: ImportMapping, target: ImportTarget, types: readonly CueType[]): ImportResult;
export function applyImport(doc, result: ImportResult, mapping: ImportMapping, newId): { doc: ProjectDocument; ids: string[] };
```

Tên cột được nhận ra ở dòng tiêu đề (không phân biệt hoa thường): time: `time`, `timecode`, `tc`, `start`; label: `label`, `name`, `cue name`, `description`; number: `cue`, `cue id`, `cue number`, `number`, `no`; fade: `fade`, `fade time`; note: `note`, `notes`, `info`, `comment`; type: `type`, `cue type`.

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// importMap
test("a header row is recognised and its names are matched", …);          // "Time,Cue,Type,Label,Fade,Note" → header true, sáu cột đúng chỗ
test("without a header the time column is the one that reads as time", …); // cột 2 toàn timecode → time = 1, header false
test("seconds are told apart from timecode", …);                           // "12.5" → seconds; "00:00:12:15" → timecode
test("timecode in the file includes the track's offset", …);               // offset 01:00:00:00 ở 30 fps, "01:00:02:00" → frame 60
test("timecode wraps past midnight with the offset", …);                   // offset 23:59:50:00, "00:00:05:00" → frame 450
test("seconds count from the start of the track", …);                      // "2.5" ở 30 fps → frame 75; "2,5" → như "2.5"
test("rows outside the track are counted, not imported", …);               // trước offset, sau maxFrame → skipped.outside
test("without a known length nothing is outside at the end", …);
test("a cue at 00:00:00:00 comes in on frame 0", …);                       // offset 0
test("rows whose time cannot be read are counted", …);                     // "", "abc", "25:00:00:00", khung bị bỏ "00:01:00:00" ở 29.97 → skipped.unreadable
test("blank rows are neither imported nor counted", …);
test("a bad number or fade leaves that field empty and keeps the row", …);
test("a type column picks the type by name and lists the new names once", …);  // "lighting" khớp Lighting; "Lasers" hai lần → newTypes ["Lasers"]
test("an empty type cell falls back to the chosen type", …);
test("a row shorter than the mapping is read with empty cells", …);
test("applying an import creates the new types and the cues as one step", …);
test("50 000 rows map in under two seconds", …);
// ImportDialog
test("Mod+Shift+I and the menu item open the import", …);
test("without a selected track the command says to select one", …);
test("shows the first rows, the guessed columns and the number of cues that will come in", …);
test("changing a column or the header tick updates the count", …);
test("Import adds the cues to the selected track and reports what was skipped and why", …);
test("a file that cannot be read says why and changes nothing", …);       // tooLarge, notText, io
test("Cancel changes nothing", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test importMap ImportDialog`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

Thời gian dạng timecode: `parseTimecode` rồi `frameNumberFromTimecode` ở frame rate của track, trừ `offsetFrames`, lấy dư theo `framesPerDay`. Dòng tiêu đề được đoán là có khi không ô nào ở dòng một đọc được thành thời gian mà dòng hai có. Hộp thoại xem trước tám dòng đầu. Lệnh nằm trong menu dự án (Import Cues…); `keymap.ts` thêm hành động `importCues` với phím `Mod+Shift+I`.

- [ ] **Step 4: Chạy kiểm thử**

Run: kiểm giao diện.
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): nhập cue từ CSV và TAB với bước ghép cột"
```

---

### Task 15: Xuất cue ra CSV và TAB

**Files:**
- Create: `app/src/exchange/exportRows.ts`, `app/src/panels/ExportDialog.tsx` và kiểm thử
- Modify: `app/src/panels/{ProjectMenu.tsx,ui.ts}`, `app/src/shortcuts/{keymap.ts,actions.ts}`, `app/src/cues/clipboard.ts`, `en.json`, `vi.json`

**Interfaces:**
- Consumes: Task 3 (`formatFade`), Task 13 (`writeTable`, `pickTableSavePath`, `pickFolder`, `joinPath`), Task 14 (kiểm thử khứ hồi).
- Produces:

```ts
export const EXPORT_HEADER = ["Track", "Time", "Cue", "Type", "Label", "Fade", "Note"] as const;
export function cueRow(doc, cue: Cue): string[];                              // bảy ô, Time đã cộng offset; clipboard.ts dùng lại
export function exportRows(doc, trackIds: readonly string[], typeIds: readonly string[]): string[][];  // có dòng tiêu đề; theo thứ tự track, rồi thời gian
export function safeFileName(text: string, fallback: string): string;         // thay / \ : * ? " < > | và ký tự điều khiển bằng "_"; bỏ dấu chấm, khoảng trắng hai đầu; rỗng → fallback
export interface ExportOptions { format: "csv" | "tab"; trackIds: string[]; typeIds: string[]; perTrack: boolean }
export function exportFiles(doc, options: ExportOptions, projectName: string): { fileName: string; table: Table }[];
//   một file: "<dự án>.csv" hoặc ".tsv"; mỗi track một file: "<dự án> - 01 <tên track>.csv", số theo vị trí track trong dự án, hai chữ số
```

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// exportRows
test("the first row is the header", …);
test("rows carry track name, offset timecode, number, type, label, fade text and note", …);
//   offset 01:00:00:00, frame 60 ở 30 fps, Lighting, "Đèn mở màn", số "1", fade 1/2, ghi chú "check" → ["Mở màn","01:00:02:00","1","Lighting","Đèn mở màn","1/2","check"]
test("only the chosen tracks and types are written, hidden types included when chosen", …);
test("a track without cues of the chosen types writes no rows", …);
test("per-track files are numbered by track position and named safely", …);    // track 3 tên "A/B: C?" → "<dự án> - 03 A_B_ C_.csv"
test("two tracks whose safe names collide still get different files", …);
test("what is exported imports back as the same cues", …);                    // exportRows → guessMapping → mapRows: cùng frame, loại, nhãn, số, fade, ghi chú
// ExportDialog
test("Mod+Shift+E and the menu item open the dialog", …);
test("every shown type and every track is ticked at first; Select All ticks the rest", …);
test("one file goes through the save dialog", …);
test("one file per track goes into the chosen folder and reports how many were written", …);
test("files already in the folder are named and replaced only after a yes", …);
test("nothing ticked disables Export", …);
test("a write that fails says which file and why, and keeps the dialog open", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test exportRows ExportDialog`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

Mỗi track một file: ghi từng file với `mode: "create"`; file nào trả `exists` thì gom lại, hỏi một lần "Replace N files?", đồng ý thì ghi lại các file đó với `"replace"`. Lệnh nằm trong menu dự án (Export…); `keymap.ts` thêm hành động `exportCues` với phím `Mod+Shift+E`.

- [ ] **Step 4: Chạy kiểm thử**

Run: kiểm giao diện.
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): xuất cue ra CSV và TAB, một file chung hoặc mỗi track một file"
```

---

### Task 16: Tự sao lưu

**Files:**
- Create: `crates/project/src/backup.rs`, `crates/project/tests/backup.rs`, `app/src/project/backup.ts` và kiểm thử
- Modify: `crates/project/src/lib.rs`, `app/src-tauri/src/{commands.rs,lib.rs}`, `app/src/backend/{port.ts,memory.ts,tauri.ts}`, `app/src/project/{lifecycle.ts,session.ts}`, `app/src/services.tsx`, `app/src/panels/{SettingsDialog.tsx,ErrorBanner.tsx}` và kiểm thử, `en.json`, `vi.json`

**Interfaces:**
- Consumes: Task 2 (`settings.backup`), Task 12 (`safe_file_stem`), Task 13 (`pickFolder`).
- Produces:

```rust
// backup.rs
pub fn write_backup(dir: &Path, name: &str, stamp: &str, project: &Project, keep: usize) -> Result<PathBuf, ProjectError>;
pub fn backup_origin(file_stem: &str) -> Option<&str>;        // "Tour 2026-12-15 21.30.05" → Some("Tour"); không đúng mẫu → None
pub fn is_backup(dir: &Path, file: &Path) -> bool;             // file nằm ngay trong dir và tên đúng mẫu
```

```ts
// port.ts
export interface OpenedProject { …; backupOf: string | null }              // tên dự án gốc khi file mở là một bản sao lưu
backupProject(name: string, stamp: string, project: ProjectDocument): Promise<string>;   // trả đường dẫn đã ghi
backupFolder(): Promise<string>;                                            // thư mục đang dùng
// project/backup.ts
export function backupStamp(date: Date): string;                            // giờ địa phương: "2026-12-15 21.30.05"
export function createBackups(backend: Backend, now?: () => Date): { start(): () => void; runNow(): Promise<boolean> };
// session.ts: thêm backupProblem: BackendError | null
```

Lệnh Tauri: `project_backup`, `backup_folder`; `project_open` trả thêm `backupOf`. Thư mục sao lưu: `settings.backup.folder`, không có thì `<thư mục dữ liệu của ứng dụng>/Backups`. Tên file: `<tên> <stamp>.cuebo`.

- [ ] **Step 1: Viết kiểm thử thất bại**

```rust
#[test] fn a_backup_is_a_project_file_named_after_the_project_and_the_time()   // "Tour 2026-12-15 21.30.05.cuebo", mở lại bằng load ra cùng dự án
#[test] fn only_the_newest_are_kept_for_that_project()         // keep 3, ghi 5 → còn 3 bản mới nhất
#[test] fn other_projects_and_other_files_are_never_pruned()   // "Other 2026-….cuebo", "Tour.cuebo", "Tour notes.txt", "Tour 2026-12-15.cuebo" còn nguyên
#[test] fn a_stamp_that_is_not_a_date_and_time_is_refused()    // "../x", "2026-13-40 99.99.99", "2026-12-15 21:30:05"
#[test] fn a_name_the_system_cannot_store_is_refused()         // InvalidName
#[test] fn the_folder_is_made_when_missing()
#[test] fn a_folder_that_cannot_be_written_gives_an_io_error()
#[test] fn the_origin_of_a_backup_is_its_name_without_the_stamp()
#[test] fn only_files_directly_in_the_backup_folder_count_as_backups()
```

```ts
// backup
test("the stamp is local date and time with dots in the time", …);
test("a changed, unsaved project is backed up after the interval", …);          // đồng hồ giả: 5 phút → một lần backupProject với tên dự án
test("an untitled project is backed up under the word for untitled", …);
test("nothing is written while nothing has changed since the last backup", …);  // thêm 10 phút, không sửa → vẫn một bản
test("a saved project with no changes is not backed up", …);
test("backing up does not mark the project saved or changed", …);               // dirty và lịch sử undo y nguyên
test("with auto backup off nothing is written, and Back Up Now still works", …);
test("a new interval takes effect without restarting", …);
test("a failed backup is reported once, and again only after one succeeds", …);
// lifecycle
test("a backup opens as an unsaved copy named after its project", …);           // path null, dirty, tiêu đề "• Tour — Cuebo", không vào danh sách gần đây
test("saving an opened backup asks where to save", …);                          // pickProjectSavePath được gọi với "Tour.cuebo"
// SettingsDialog
test("the Backup section shows the folder in use and can change or reset it", …);
test("turning auto backup off greys out the interval and the count", …);
test("Back Up Now says where the backup went, or why it failed", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p cuebo-project --release backup` và `pnpm --dir app test backup lifecycle SettingsDialog`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

Trang tạo `stamp` (Rust không có giờ địa phương trong thư viện chuẩn); Rust kiểm `stamp` đúng mẫu `YYYY-MM-DD HH.MM.SS` với từng trường trong khoảng. Ghi bằng `cuebo_project::save` (file tạm rồi đổi tên). Dọn: liệt kê file ngay trong thư mục, lấy những file có tên đúng `<tên> <stamp hợp lệ>.cuebo` của chính tên đó, xếp theo `stamp`, xóa các bản cũ nhất vượt `keep`. Lệnh `project_backup` chạy `async` như các lệnh file khác.

`createBackups`: một `setInterval` theo `intervalMinutes`, đặt lại khi cài đặt đổi. Mỗi nhịp: đang ở màn hình dự án, tài liệu khác tài liệu đã lưu, và khác tài liệu của lần sao lưu trước, thì gọi `backupProject`. Tên: tên file dự án bỏ đuôi, hoặc chữ "Untitled" theo ngôn ngữ đang dùng.

- [ ] **Step 4: Chạy kiểm thử**

Run: kiểm giao diện, rồi kiểm Rust.
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat: tự sao lưu dự án, giữ 20 bản gần nhất cho mỗi dự án"
```

---

### Task 17: Gán lại phím

**Files:**
- Create: `app/src/shortcuts/bindings.ts`, `bindings.test.ts`
- Modify: `app/src/shortcuts/{keymap.ts,useShortcuts.ts,actions.ts}`, `app/src/panels/{SettingsDialog.tsx,CueTypeBar.tsx}` và kiểm thử, `en.json`, `vi.json`

**Interfaces:**
- Consumes: Task 2 (`settings.shortcuts`), Task 8 (`DEFAULT_KEYMAP`, `Action`).
- Produces:

```ts
export type Slot = "playPause" | "skipBack" | "skipForward" | "previousCue" | "nextCue" | "toTrackStart"
  | "previousTrack" | "nextTrack" | "toggleReturnToStart" | "snapCuesToPlayhead" | "labelCue" | "fadeCue"
  | "dropCue1" | … | "dropCue10";
export const SLOTS: readonly Slot[];
export const DEFAULT_SLOT_KEYS: Record<Slot, string>;      // Space, ArrowLeft, ArrowRight, ArrowUp, ArrowDown, ",", "<", ">", R, S, L, F, 1 … 9, 0
export function slotKey(bindings: Record<string, string | null>, slot: Slot): string | null;
export function effectiveKeymap(bindings: Record<string, string | null>): Record<Action, string[]>;
export function captureKey(event: KeyboardEvent): string | "remove" | null;   // một phím, có thể kèm Shift; có Ctrl, Meta hoặc Alt → null; Delete và Backspace → "remove"; Escape, Enter, Tab → null
export function assignKey(bindings: Record<string, string | null>, slot: Slot, key: string | null): Record<string, string | null>;
```

`skipBack` và `skipForward` mỗi cái sinh ra sáu hành động: phím gốc là bước nhỏ, `Shift+` bước vừa, `Mod+` bước lớn, và `Alt+` của ba phím đó cho việc dời cả cue đang chọn. `skipBack` và `skipForward` chỉ nhận chữ, số và phím có tên, không nhận dấu câu (Shift đổi dấu câu thành ký tự khác). Nhóm phím có Mod, và Delete, Backspace, không gán lại được.

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// bindings
test("with no bindings the keymap is the default one", …);              // effectiveKeymap({}) bằng DEFAULT_KEYMAP
test("a rebound skip key carries its Shift, Mod and Alt variants", …);  // skipBack = "J" → nudgeBackSmall "J", nudgeBackMedium "Shift+J", nudgeBackLarge "Mod+J", nudgeCuesBackSmall "Alt+J", …
test("assigning a key another slot holds takes it away from that slot", …);   // labelCue = "S" → snapCuesToPlayhead không còn phím
test("assigning a slot's own default key stores nothing", …);
test("removing a key leaves the slot unbound, and the action still works from the interface", …);
test("keys with Ctrl, Cmd or Alt, and Escape, Enter, Tab are not captured", …);
test("a skip slot refuses punctuation", …);                                // skipBack = ";" → không đổi
test("Delete and Backspace mean remove", …);
test("a binding the settings file made up is ignored", …);              // slot lạ, giá trị "Mod+S", giá trị dài → bỏ qua, dùng mặc định
// SettingsDialog
test("the Shortcuts section lists every slot with its key", …);
test("clicking a slot and pressing a key rebinds it at once", …);
test("pressing a key in use shows which slot lost it", …);
test("the three step sizes take an amount from 1 to 600 and a unit", …);
test("Restore Defaults puts back the keys and the step sizes", …);
// CueTypeBar
test("the key shown on a chip follows the binding", …);
// useShortcuts
test("a rebound key works without restarting, and the old key no longer does", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test bindings SettingsDialog CueTypeBar shortcuts`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

`useShortcuts` đọc `effectiveKeymap(settings.shortcuts.bindings)` thay cho `DEFAULT_KEYMAP`. Mục Shortcuts: ba dòng bước lùi/tiến (số và đơn vị Frames hoặc Seconds), rồi bảng các ô gán phím; ô đang chờ phím ghi "Press a key…", Escape thôi chờ.

- [ ] **Step 4: Chạy kiểm thử**

Run: kiểm giao diện.
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): gán lại phím nhóm phát và cue, chỉnh bước lùi tiến"
```

---

### Task 18: Kiểm trên bản dựng, tài liệu, bàn giao

**Files:**
- Modify: `docs/architecture.md`, `docs/development.md`, `docs/project-file-format.md`, `docs/roadmap.md`, `docs/README.md`, `README.md`, `README.vi.md`, `docs/parity/cue.md`, `docs/parity/vo-ung-dung.md`, `docs/known-differences.md`, `app/src/backend/tauri.test.ts`

- [ ] **Step 1: Kiểm thử còn thiếu ở ranh giới Rust và TypeScript**

```ts
// tauri.test.ts
test("every new command is called with the argument names the shell expects", …);
//   templates_list {}, template_load {name}, template_save {name, types, createNew}, table_read {path}, table_write {path, table, bom, createNew},
//   project_backup {name, stamp, project}, backup_folder {}
test("an opened project carries backupOf", …);
```

Run: `pnpm --dir app test tauri`
Expected: FAIL rồi PASS sau khi sửa chỗ lệch (nếu có).

- [ ] **Step 2: Chạy đủ sáu lệnh kiểm và dựng bản cài**

Run: sáu lệnh trong `CLAUDE.md`, rồi `pnpm --dir app tauri build`.
Expected: tất cả exit 0; có file `.deb`, `.rpm`, AppImage trong `target/release/bundle/`.

- [ ] **Step 3: Chạy bản dựng thật và kiểm tay**

Mở bản vừa dựng, làm lần lượt và ghi kết quả từng dòng vào sổ: thả mười file, thả cue bằng chuột và phím số khi đang phát; kéo, Alt-kéo, xóa, undo; sửa nhãn tiếng Việt, gõ `10+1`, `1/2`, `+`; solo, khóa, ẩn; cắt và dán sang track khác; Go to Cue; Timeline Breakdown; đổi cột và độ rộng rồi mở lại ứng dụng; Save Template, tạo dự án mới từ template; xuất CSV mỗi track một file, mở bằng một bảng tính, nhập lại; Back Up Now, mở bản sao lưu, Save; gán lại phím S, mở lại ứng dụng.
Expected: mọi dòng đạt. Dòng nào không đạt là một lỗi: sửa theo TDD trước khi sang bước sau.

- [ ] **Step 4: Tài liệu kỹ thuật**

`architecture.md`: crate `cuebo-exchange`, mười hai lệnh, trạng thái ngoài tài liệu (chọn cue, solo), cách cắt dán đi qua sự kiện clipboard. `project-file-format.md`: bỏ câu nói ứng dụng chưa ghi cue; thêm mục file template. `development.md`: cây thư mục. `roadmap.md` và hai README: bảng tình trạng. `docs/parity/*.md`: trạng thái theo cái đã xây.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "docs: cập nhật tài liệu sau khi có cue, template, nhập xuất và sao lưu"
```

- [ ] **Step 6: Gộp và đẩy (cần chủ dự án đồng ý)**

Sau rà soát cuối và khi chủ dự án đồng ý: gộp `feat/cues` vào `main` bằng `git merge --no-ff --signoff -m "Merge nhánh feat/cues: cue, template, nhập xuất CSV/TAB và sao lưu"`. Đẩy chỉ khi được yêu cầu.

- [ ] **Step 7: Bàn giao cho chủ dự án**

Nhờ chủ dự án thử trên Windows và Mac, chú ý: phím `Option+L`, `Option+P` và `Cmd+C`, `Cmd+V`, `Cmd+A`, `Cmd+Z` trên Mac (menu của macOS nhận các phím này trước trang); file CSV do Excel trên Windows lưu; thư mục `Documents/Cuebo/Templates` và thư mục sao lưu nằm ở đâu trên từng máy. Nếu có máy chạy được bản Viewer miễn phí của CuePoints: xuất mười cue ra CSV và TAB rồi nhập vào Cuebo (thiết kế mục 8); file nào không nhập đúng thì gửi lại để thêm vào `fixtures/tables/`. Chỗ nào khác thói quen dùng CuePoints thì vào `docs/known-differences.md` hoặc thành việc sửa.

---

## Để lại cho kế hoạch sau

Không làm trong kế hoạch này, kèm lý do:

- **Ẩn/hiện loại cue theo từng track:** cần thêm trường vào file dự án.
- **Gán phím riêng cho từng loại cue** (CuePoints cho tắt việc tự gán phím số): phím là cài đặt theo máy, loại cue thuộc dự án; nối hai thứ cần thêm trường vào file dự án. Cuebo gán lại được mười phím theo vị trí.
- **Cột TRIGGER/TRIGDELAY, OSC, COMMAND; xuất sang bàn điều khiển; nhập XML; xuất âm thanh kèm LTC:** giai đoạn 2 và 3 của thiết kế.
- **Menu gốc của macOS cho các lệnh mới** (File, Tools): chờ kết quả thử tay trên Mac của kế hoạch 3.
- **Sửa TIME bằng cách gõ timecode, kéo khung để chọn nhiều cue, bảng cue ảo hóa cho track có hàng nghìn cue:** chưa có yêu cầu; ghi ở `docs/known-differences.md`.
- Các lỗi nhỏ còn lại của kế hoạch 3 (M1, M4, M6, M7, M9, M10, N3 đến N8). Kế hoạch này sửa M2, M3 (Task 2) và M8 (Task 5).

## Lộ trình sau kế hoạch này

| # | Nội dung | Phụ thuộc | Kết quả chạy được |
|---|---|---|---|
| 1 | Lõi timecode và `tc-probe` | xong, chờ báo cáo phần cứng | `tc-probe` trên ba hệ điều hành |
| 3 | Vỏ ứng dụng và dự án | xong | Ứng dụng có dự án, track, waveform, kim phát |
| 4 | Kế hoạch này | kế hoạch 3 | Đặt và sửa cue đầy đủ, template, nhập xuất, sao lưu; chưa có tiếng |
| 2 | Lõi phát: transport, lấy mẫu lại, định tuyến kênh, LTC, luồng MTC và Art-Net, kết xuất ngoại tuyến | báo cáo `tc-probe` | Chương trình dòng lệnh phát nhạc kèm ba đường timecode |
| 6 | Nối lõi phát vào ứng dụng: `Transport` thật, âm lượng, mức LTC, cài đặt Audio Output và Timecode, vòng lặp A–B, chặn máy ngủ, bộ cài | kế hoạch 2, 3, 4 | Mốc 1A của thiết kế |
| 5 | Chạy show: hành vi hết track, nạp sẵn track kế, Show Mode | kế hoạch 6 | Mốc 1B, bản phát hành công khai đầu tiên |
