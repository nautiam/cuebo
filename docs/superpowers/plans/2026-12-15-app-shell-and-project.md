# App Shell + Project Document Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Có ứng dụng desktop Cuebo mở được trên Windows, macOS, Linux: tạo, mở, lưu dự án `.cuebo`; thêm và sửa track từ file nhạc; xem waveform với thước timecode; di chuyển kim phát bằng chuột và phím tắt; hai ngôn ngữ. Chưa có tiếng: lõi phát là kế hoạch 2, chờ kết quả `tc-probe`.

**Architecture:** Giao diện React giữ tài liệu dự án và undo/redo, nói chuyện với bên ngoài qua hai cổng: `Backend` (file, media, cài đặt, hộp thoại) và `Transport` (vị trí phát). Mỗi cổng có một bản thật và một bản giả: `MemoryBackend` và `MockTransport` cho kiểm thử và cho chế độ chạy trong trình duyệt; `TauriBackend` gọi lệnh Rust. Phía Rust thêm hai crate thuần: `cuebo-project` (đọc, ghi, kiểm tra file dự án) và `cuebo-media` (giải mã file nhạc, tính đỉnh waveform), và crate vỏ `cuebo` (Tauri) chỉ nối lệnh. Toán timecode phía giao diện là bản TypeScript của crate `timecode`, khóa với bản Rust bằng một file vector chung.

**Tech Stack:** Tauri 2 (2.13, không dùng 3.0 alpha), Rust stable, `symphonia` 0.6, `serde`, `uuid`, `tempfile`; React 19, TypeScript 7, Vite 8, Vitest 5 + Testing Library + jsdom, Zustand 5, i18next + react-i18next, Lucide (icon), Inter (phông), Biome 2 (lint và format), pnpm 10.

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md`

Kế hoạch này là kế hoạch 3 trong chuỗi, viết trước kế hoạch 2 vì nó không phụ thuộc kết quả thử phần cứng (thiết kế mục 9 cho phép). Nó phủ các phần không có âm thanh của mốc 1A: dự án, track, waveform, kim phát, khung giao diện, ngôn ngữ. Bảng lộ trình cập nhật ở cuối file.

## Global Constraints

- Quy tắc của chủ dự án trong `CLAUDE.md` thắng mọi câu trong file này: commit bằng `git commit -s`, tác giả theo cấu hình repo, không dòng ghi công cho công cụ AI, thông điệp tiếng Việt dạng `feat(app): …`, comment ít và ngắn, làm trên nhánh `feat/app-shell` cắt từ `main`, gộp bằng `git merge --no-ff -s`, không push khi chưa được yêu cầu.
- Tên sản phẩm: Cuebo. Phần mở rộng file dự án: `.cuebo`. Không dùng tên "CuePoints" hay từ "CuePoint" trong mã, tên file, chuỗi hiển thị.
- Giấy phép GPL-3.0-or-later ở mọi `Cargo.toml` và `package.json`.
- Frame rate: 24, 25, 29.97 drop-frame, 30. Chuỗi trong file và trong mã: `"24"`, `"25"`, `"29.97"`, `"30"`. Mặc định track mới: `"30"`. Pre-roll mặc định: 0 giây.
- Bước nhảy kim phát: 1 khung, 10 khung, 5 giây.
- Mọi chuỗi giao diện nằm trong `app/src/i18n/en.json` và `vi.json`, không viết cứng trong mã. Bản tiếng Việt giữ nguyên các từ: Cue, Timecode, LTC, MTC, Art-Net, Fade, Offset, Pre-roll, Track, Frame rate. Tên loại cue mặc định giữ tiếng Anh ở cả hai ngôn ngữ.
- Không gọi mạng khi chạy: phông, icon, mọi tài nguyên đóng gói trong ứng dụng. Không tài khoản, không thu thập dữ liệu.
- Tài sản mở: phông Inter (OFL), icon Lucide (ISC). Bảng màu riêng của dự án (Task 2), không lấy từ ảnh chụp CuePoints.
- Mã và comment viết bằng tiếng Anh. Tài liệu kế hoạch và đối chiếu viết bằng tiếng Việt; README và danh sách khác biệt viết bằng tiếng Anh.
- Nền tảng: Windows 10 64-bit, macOS 11+, Linux.
- Crate `timecode`, `cuebo-project`, `cuebo-media` không phụ thuộc Tauri. Crate vỏ `cuebo` không chứa logic nghiệp vụ, chỉ nối lệnh.
- Vị trí phát tính bằng mẫu ở tần số mẫu của file nhạc, so với đầu track (âm trong pre-roll). Thời điểm cue tính bằng khung so với đầu track.

## Review Focus

1. **Dự án bị chuyển chỗ:** thư mục dự án chép sang máy khác, ổ khác, hệ điều hành khác (file lưu trên Windows có `\` và ký tự ổ đĩa, mở trên macOS). Người dùng mong media vẫn tìm thấy qua đường dẫn tương đối, không thì được hỏi chỉ lại. Kiểm thử ở Task 4.
2. **Tên file có dấu tiếng Việt, dấu cách, dạng NFC/NFD trên macOS,** ở cả file dự án và file nhạc. Phải mở, lưu, mở lại được. Kiểm thử ở Task 4 và Task 5.
3. **File hỏng hoặc lạ:** file `.cuebo` không phải JSON, JSON của chương trình khác, phiên bản lược đồ mới hơn; file nhạc hỏng, sai đuôi, rỗng, dài một giờ. Phải báo lỗi rõ, không sập, không treo giao diện. Kiểm thử ở Task 4, Task 5, Task 7.
4. **Mất công sức:** lưu hỏng giữa chừng (đĩa đầy, không có quyền ghi) không được phá file cũ; đóng cửa sổ khi chưa lưu phải hỏi; undo sau khi lưu vẫn đánh dấu đúng trạng thái chưa lưu. Kiểm thử ở Task 4, Task 6, Task 7.
5. **Đổi frame rate hoặc offset khi track đã có cue; offset gõ sai** (khung bị bỏ `00:01:00:00` ở 29.97, trường vượt giới hạn); offset cộng thời lượng vượt 24 giờ. Cue phải giữ nguyên vị trí theo thời gian thật, offset sai bị từ chối kèm lý do, thước timecode quay vòng đúng. Kiểm thử ở Task 3, Task 6, Task 9.

## Điều kiện tiên quyết (chủ dự án làm, cần quyền quản trị)

Máy phát triển thiếu thư viện hệ thống mà Tauri cần trên Linux. Task 1 đến Task 11 không cần chúng (giao diện chạy trong trình duyệt với `MemoryBackend`). Trước Task 12:

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev libssl-dev
```

## Cấu trúc file

```
app/                         giao diện + vỏ Tauri (một gói pnpm)
  src/backend/               port.ts, memory.ts, tauri.ts, index.ts
  src/timecode/              timecode.ts
  src/document/              model.ts, defaults.ts, history.ts, tracks.ts, store.ts
  src/project/               lifecycle.ts (new, open, save, đóng), mediaCache.ts
  src/transport/             port.ts, mock.ts
  src/timeline/              geometry.ts, peaks.ts, ruler.ts, paint.ts, Timeline.tsx, Overview.tsx
  src/panels/                TrackList, TrackDialog, RelinkDialog, TrackDetails, TimecodeClock,
                             TransportBar, StartScreen, ProjectMenu, SettingsDialog, UnsavedDialog
  src/shortcuts/             keymap.ts, useShortcuts.ts
  src/i18n/                  index.ts, en.json, vi.json
  src/theme/                 tokens.css
  src-tauri/                 crate `cuebo`: lib.rs, commands.rs, settings.rs, tauri.conf.json
crates/project/              crate `cuebo-project`
crates/media/                crate `cuebo-media`
fixtures/                    timecode-vectors.json, project-v1.cuebo, audio/
docs/parity/vo-ung-dung.md   bảng đối chiếu với CuePoints cho các màn hình của kế hoạch này
docs/known-differences.md    khác biệt đã biết, cho người dùng
```

Lệnh chạy lặp lại trong các task:

- Giao diện: `pnpm --dir app test` (Vitest), `pnpm --dir app check` (Biome + `tsc --noEmit`).
- Rust không Tauri: `cargo test -p timecode -p cuebo-project -p cuebo-media`.

---

### Task 1: Bảng đối chiếu với CuePoints

Thiết kế mục 4 yêu cầu bảng này trước mỗi giai đoạn; nó là tiêu chí nghiệm thu về độ giống.

**Files:**
- Create: `docs/parity/vo-ung-dung.md`, `docs/known-differences.md`

**Interfaces:**
- Produces: bảng đối chiếu mà Task 7 đến Task 11 tra khi dựng từng màn hình.

- [ ] **Step 1: Đọc tài liệu công khai của CuePoints V2**

Các trang `cuepoints.com/docs`: getting-started, tracks-media, playback, keyboard-shortcuts, settings, và ảnh chụp trên trang chủ. Chỉ đọc để mô tả hành vi bằng lời của mình; không chép câu chữ, không lưu ảnh của họ vào kho.

- [ ] **Step 2: Viết `docs/parity/vo-ung-dung.md`**

Một bảng cho mỗi màn hình trong phạm vi (màn hình khởi động, danh sách track, hộp thoại track, waveform và thước, thanh điều khiển phát, đồng hồ timecode, cài đặt mục Tracks và Language, phím tắt của kế hoạch này). Cột: Hành vi | CuePoints (kèm URL nguồn) | Cuebo | Trạng thái (`giống`, `khác có chủ ý`, `kế hoạch 4`, `chờ lõi phát`).

- [ ] **Step 3: Đối chiếu bốn giá trị giả định của kế hoạch này**

Offset mặc định của track mới (`00:00:00:00`), "quay về điểm bắt đầu khi dừng" mặc định tắt, phím `,` đưa kim về đầu pre-roll, bánh xe chuột cuộn ngang và Ctrl/Cmd + bánh xe để zoom. (Kết quả đối chiếu: zoom của họ là Option + cuộn và chụm ngón, Task 9 đã sửa theo; ba giá trị còn lại họ không nêu.) Nếu tài liệu của họ nói khác thì giá trị của họ thắng: sửa task tương ứng và ghi `Ruling:` vào sổ. Nếu họ không nói thì giữ và ghi vào `docs/known-differences.md` mục "Assumed defaults".

- [ ] **Step 4: Commit**

```bash
git add docs/parity docs/known-differences.md && git commit -s -m "docs: bảng đối chiếu với CuePoints cho vỏ ứng dụng"
```

---

### Task 2: Khung giao diện, bảng màu, ngôn ngữ, cổng Backend

**Files:**
- Create: `app/package.json`, `app/index.html`, `app/vite.config.ts`, `app/tsconfig.json`, `app/biome.json`, `app/src/main.tsx`, `app/src/App.tsx`, `app/src/theme/tokens.css`, `app/src/i18n/{index.ts,en.json,vi.json}`, `app/src/backend/{port.ts,memory.ts,index.ts}`, các file `*.test.ts(x)` cùng thư mục
- Modify: `.gitignore` (thêm `node_modules/`, `app/dist/`)

**Interfaces:**
- Produces (`app/src/backend/port.ts`), mọi task sau dùng:

```ts
export type FrameRate = "24" | "25" | "29.97" | "30";
export interface MediaRef { relativePath: string | null; absolutePath: string }
export interface Track { id: string; name: string; color: string;
  media: { main: MediaRef | null; aux1: MediaRef | null; aux2: MediaRef | null };
  frameRate: FrameRate; offsetFrames: number; preRollSeconds: number }
export interface CueType { id: string; name: string; color: string; hidden: boolean; locked: boolean }
export interface Cue { id: string; trackId: string; frame: number; typeId: string; label: string;
  number: string | null; fadeUp: number | null; fadeDown: number | null; fadeToNext: boolean; note: string }
export interface ProjectDocument { tracks: Track[]; cueTypes: CueType[]; cues: Cue[] }
export interface MediaStatus { trackId: string; slot: "main" | "aux1" | "aux2"; resolvedPath: string | null }
export interface OpenedProject { path: string; project: ProjectDocument; media: MediaStatus[] }
export interface MediaAnalysis { sampleRate: number; channels: number; frames: number;
  framesPerBucket: number; min: Float32Array; max: Float32Array }
export interface Settings { language: "en" | "vi" | null; recentProjects: string[];
  trackDefaults: { frameRate: FrameRate; preRollSeconds: number }; returnToStartOnStop: boolean }
export interface BackendError { code: "io" | "notAProject" | "newerVersion" | "invalid" | "unsupportedMedia" | "decode" | "cancelled"; message: string }
export interface Backend {
  openProject(path: string): Promise<OpenedProject>;            // rejects with BackendError
  saveProject(path: string, project: ProjectDocument): Promise<void>;
  analyzeMedia(path: string): Promise<MediaAnalysis>;
  loadSettings(): Promise<Settings>;
  saveSettings(settings: Settings): Promise<void>;
  pickProjectToOpen(): Promise<string | null>;
  pickProjectSavePath(suggestedName: string): Promise<string | null>;
  pickMediaFiles(): Promise<string[]>;
  onFilesDropped(handler: (paths: string[]) => void): () => void;
  onCloseRequested(handler: () => Promise<boolean>): () => void; // true cho phép đóng
  setWindowTitle(title: string): void;
  fileName(path: string): string;                                // phần tên sau dấu / hoặc \ cuối
}
```

- `MemoryBackend` (`memory.ts`): giữ file dự án trong `Map`, có `seedProject(path, doc)`, `seedMedia(path, analysis | BackendError)`, `queuePick(value)`, `dropFiles(paths)`, `requestClose(): Promise<boolean>`; `analyzeMedia` của đường dẫn chưa seed trả waveform tổng hợp xác định theo tên file (48 kHz, 2 kênh, 60 giây).
- `getBackend()` (`index.ts`): trả `TauriBackend` khi có `window.__TAURI_INTERNALS__`, ngược lại `MemoryBackend` (chế độ trình duyệt, dùng để xem giao diện khi phát triển).
- Hằng số cài đặt mặc định `DEFAULT_SETTINGS`: `language: null`, `recentProjects: []`, `trackDefaults: { frameRate: "30", preRollSeconds: 0 }`, `returnToStartOnStop: false`.

- [ ] **Step 1: Tạo gói `app` và công cụ**

`package.json` có script: `dev` (vite), `build` (vite build), `test` (vitest run), `check` (`biome ci . && tsc --noEmit`). Cài đúng các gói ở Tech Stack. Trước khi dựng giao diện, nạp skill `frontend-design:frontend-design`.

- [ ] **Step 2: Viết kiểm thử thất bại**

```ts
// i18n.test.ts
test("en and vi have exactly the same keys", …);            // so tập khóa đã làm phẳng của hai file
test("vi keeps trade terms in English", …);                  // mọi giá trị vi có chứa khái niệm đó dùng đúng từ: Track, Offset, Pre-roll, Frame rate, Timecode
test("language follows the setting, then the OS, then en", …); // settings "vi" → vi; null + navigator "vi-VN" → vi; null + "fr-FR" → en
// memory.test.ts
test("a saved project opens with the same document", …);
test("opening an unknown path rejects with code io", …);
test("unseeded media yields a deterministic synthetic waveform", …); // hai lần gọi cùng đường dẫn cho cùng dữ liệu
test("fileName handles / and \\ separators", …);             // "C:\\a\\b.wav" → "b.wav", "/a/b c.wav" → "b c.wav"
// App.test.tsx
test("renders the six layout regions", …);                   // data-testid: track-panel, cue-type-bar, timeline, lower-panel, side-panel, transport-bar
```

- [ ] **Step 3: Chạy để thấy thất bại**

Run: `pnpm --dir app test`
Expected: FAIL, thiếu module.

- [ ] **Step 4: Cài đặt**

Bảng màu trong `tokens.css` (biến CSS), nền tối:

| Biến | Giá trị | Biến | Giá trị |
|---|---|---|---|
| `--bg` | `#14171C` | `--text` | `#E6E9EF` |
| `--panel` | `#1B1F26` | `--text-dim` | `#98A1B0` |
| `--raised` | `#232832` | `--accent` | `#4C8DFF` |
| `--border` | `#2E3440` | `--danger` | `#F2736B` |

Phông Inter đóng gói qua `@fontsource-variable/inter`; số timecode dùng `font-variant-numeric: tabular-nums`. Bố cục lưới theo hình ở thiết kế mục 7: cột trái 220 px (track), cột phải 360 px, thanh dưới 56 px, thanh loại cue 40 px; cửa sổ tối thiểu 1024×640. Hai vùng `cue-type-bar` và phần dưới của `side-panel` để trống trong kế hoạch này (kế hoạch 4 lấp).

- [ ] **Step 5: Chạy kiểm thử và xem bằng mắt**

Run: `pnpm --dir app test && pnpm --dir app check`
Expected: PASS, không cảnh báo.
Run: `pnpm --dir app dev`, mở trong trình duyệt ở 1280×800 và 1920×1080.
Expected: sáu vùng đúng vị trí, chữ tiếng Việt có dấu hiển thị đúng phông, không có yêu cầu mạng ra ngoài `localhost`.

- [ ] **Step 6: Commit**

```bash
git add -A && git commit -s -m "feat(app): khung giao diện, bảng màu, hai ngôn ngữ và cổng Backend"
```

---

### Task 3: Toán timecode phía giao diện, khóa với crate Rust

**Files:**
- Create: `crates/timecode/tests/golden_vectors.rs`, `fixtures/timecode-vectors.json`, `app/src/timecode/timecode.ts`, `app/src/timecode/timecode.test.ts`

**Interfaces:**
- Consumes: crate `timecode` (`Timecode::from_frame_number`, `to_frame_number`, `parse`, `frame_at_sample`, `sample_at_frame`, `wrap_frame`, `FrameRate::exact`, `frames_per_day`).
- Produces (`timecode.ts`):

```ts
export interface Timecode { hours: number; minutes: number; seconds: number; frames: number }
export type TimecodeError = "outOfRange" | "droppedFrame" | "parse";
export type Result<T> = { ok: true; value: T } | { ok: false; error: TimecodeError };
export const FRAME_RATES: readonly FrameRate[];
export function nominalFps(rate: FrameRate): number;              // 24, 25, 30, 30
export function exactFps(rate: FrameRate): [frames: number, seconds: number]; // 29.97 → [30000, 1001]
export function framesPerDay(rate: FrameRate): number;
export function timecodeFromFrameNumber(n: number, rate: FrameRate): Timecode; // quay vòng 24 giờ
export function frameNumberFromTimecode(tc: Timecode, rate: FrameRate): Result<number>;
export function parseTimecode(text: string, rate: FrameRate): Result<Timecode>;
export function formatTimecode(tc: Timecode): string;             // "HH:MM:SS:FF"
export function frameAtSample(sample: number, sampleRate: number, rate: FrameRate): number; // làm tròn xuống, nhận số âm
export function sampleAtFrame(frame: number, sampleRate: number, rate: FrameRate): number;  // làm tròn lên
export function wrapFrame(frame: number, rate: FrameRate): number;
```

- [ ] **Step 1: Viết kiểm thử Rust sinh và so file vector**

`golden_vectors_match_fixture`: dựng chuỗi JSON (tự ghép chuỗi, crate không thêm phụ thuộc) rồi so với `fixtures/timecode-vectors.json`; khi biến môi trường `UPDATE_FIXTURES=1` thì ghi file. Dạng:

```json
{ "24": { "framesPerDay": 2073600,
          "frames": [[0, "00:00:00:00"], …],
          "invalid": [["00:00:00:24", "outOfRange"], …],
          "frameAtSample": [[sample, sampleRate, frame], …],
          "sampleAtFrame": [[frame, sampleRate, sample], …] }, "25": …, "29.97": …, "30": … }
```

Nội dung cho mỗi rate: `frames` gồm 0, 1, fps−1, fps, 1799, 1800, 1801, 17981, 17982, 17983, framesPerDay−1, framesPerDay, framesPerDay+5 và 200 số từ một LCG hạt giống cố định; `invalid` gồm giây 60, phút 60, giờ 24, khung = fps, chuỗi `"1:2:3"`, `"aa:00:00:00"`, chuỗi rỗng, và riêng 29.97: `"00:01:00:00"`, `"00:01:00:01"` (`droppedFrame`), `"00:10:00:00"` hợp lệ nằm trong `frames`; `frameAtSample` gồm mẫu −48000, −1, 0, 1, 1599, 1600, 1601 và 50 số LCG ở 44100, 48000, 96000; `sampleAtFrame` gồm khung −30, −1, 0, 1, 2 và 50 số LCG ở ba tần số đó.

- [ ] **Step 2: Sinh file và chạy**

Run: `UPDATE_FIXTURES=1 cargo test -p timecode --test golden_vectors && cargo test -p timecode --test golden_vectors`
Expected: PASS; file xuất hiện và lần chạy thứ hai không đổi nó.

- [ ] **Step 3: Viết kiểm thử TypeScript thất bại**

```ts
test.each(FRAME_RATES)("%s: every vector in the fixture holds", (rate) => { … }); // đủ năm nhóm; frames kiểm cả hai chiều
test("formatTimecode pads every field to two digits", () => expect(formatTimecode({hours:1,minutes:2,seconds:3,frames:4})).toBe("01:02:03:04"));
test("parseTimecode accepts ; before the frames", …);          // "01:00:00;02" ở 29.97
```

- [ ] **Step 4: Chạy để thấy thất bại**

Run: `pnpm --dir app test timecode`
Expected: FAIL, thiếu `timecode.ts`.

- [ ] **Step 5: Cài đặt `timecode.ts`**

Chỉ dùng số nguyên: chia làm tròn xuống bằng `(a - (((a % b) + b) % b)) / b`, không dùng `Math.floor(a / b)` (tránh sai số dấu phẩy động ở giá trị lớn và số âm).

- [ ] **Step 6: Chạy kiểm thử**

Run: `pnpm --dir app test timecode && pnpm --dir app check`
Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add -A && git commit -s -m "feat(app): toán timecode TypeScript, khóa với crate Rust bằng file vector chung"
```

---

### Task 4: Crate `cuebo-project`: file dự án

**Files:**
- Create: `crates/project/Cargo.toml`, `crates/project/src/{lib.rs,model.rs,paths.rs,io.rs}`, `crates/project/tests/files.rs`, `fixtures/project-v1.cuebo`

**Interfaces:**
- Consumes: crate `timecode` (`FrameRate`, `frames_per_day`).
- Produces:

```rust
pub struct Project { pub tracks: Vec<Track>, pub cue_types: Vec<CueType>, pub cues: Vec<Cue> }
// Track, MediaSlots, MediaRef, CueType, Cue: cùng trường với port.ts, serde camelCase
pub struct MediaStatus { pub track_id: String, pub slot: MediaSlot, pub resolved_path: Option<PathBuf> }
pub struct Loaded { pub project: Project, pub media: Vec<MediaStatus> }
pub enum ProjectError { Io(String), NotAProject, NewerVersion { found: u32 }, Invalid(String) }
pub const SCHEMA_VERSION: u32 = 1;
pub fn load(path: &Path) -> Result<Loaded, ProjectError>;
pub fn save(path: &Path, project: &Project) -> Result<(), ProjectError>;
pub fn validate(project: &Project) -> Result<(), ProjectError>;
pub fn relative_to(base_dir: &Path, target: &Path) -> Option<String>; // dấu `/`; None khi khác ổ đĩa
pub fn resolve_media(project_dir: &Path, media: &MediaRef) -> Option<PathBuf>;
```

File trên đĩa là JSON thụt lề 2, khóa camelCase, hai khóa đầu là `"format": "cuebo-project"` và `"schemaVersion": 1`, sau đó `tracks`, `cueTypes`, `cues`.

- [ ] **Step 1: Viết file mẫu và kiểm thử thất bại**

`fixtures/project-v1.cuebo`: 2 track (track 1 tên `"Mở màn"`, media `audio/Mở màn.wav`, offset 108000 ở `"30"`; track 2 không media, `"29.97"`, pre-roll 5), 7 loại cue mặc định (Task 6), 3 cue (một cue có nhãn tiếng Việt, một cue có `number: "10.5"`, `fadeUp: 1`, `fadeDown: 2`, một cue `fadeToNext: true`).

```rust
#[test] fn fixture_loads_and_saves_back_identically()        // load → save vào thư mục tạm → nội dung byte trùng fixture
#[test] fn media_resolves_relative_first_then_absolute()      // có cả hai: lấy tương đối; chỉ còn tuyệt đối: lấy tuyệt đối; mất cả hai: None
#[test] fn moved_project_folder_still_finds_media()           // chép thư mục dự án + audio/ sang chỗ khác, absolutePath cũ không còn
#[test] fn relative_path_written_on_windows_resolves_elsewhere() // relativePath "audio\\Mở màn.wav" vẫn tìm thấy
#[test] fn save_rewrites_relative_paths_from_the_new_location() // Save As sang thư mục khác: relativePath đổi, absolutePath giữ
#[test] fn media_outside_the_project_tree_keeps_a_relative_path_with_dotdot()
#[test] fn relative_to_is_none_across_windows_drives()        // chỉ chạy trên Windows: C:\a và D:\b
#[test] fn unicode_names_round_trip_in_nfc_and_nfd()          // tên file "Mở màn" dạng NFC và NFD
#[test] fn not_json_is_not_a_project()                        // NotAProject
#[test] fn other_json_is_not_a_project()                      // {"format":"x"} và JSON hợp lệ không có format
#[test] fn newer_schema_is_refused_with_its_number()          // schemaVersion 2 → NewerVersion { found: 2 }
#[test] fn unknown_fields_are_ignored()
#[test] fn invalid_documents_name_the_problem()               // id trùng; cue trỏ track hoặc loại không tồn tại; màu không phải #RRGGBB; frameRate lạ; offsetFrames >= frames_per_day; preRollSeconds âm hoặc > 3600; frame của cue âm
#[test] fn failed_save_leaves_the_old_file_untouched()        // thư mục đích chỉ đọc (Unix) → Io, file cũ nguyên byte
#[test] fn save_leaves_no_temp_file_behind()
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p cuebo-project`
Expected: lỗi biên dịch.

- [ ] **Step 3: Cài đặt**

`save`: `validate`, tính lại `relativePath` của mọi media từ `absolutePath` so với thư mục chứa file dự án, ghi vào file tạm cùng thư mục (`tempfile::NamedTempFile::new_in`), `sync_all`, rồi `persist` đè lên đích. `load`: đọc, kiểm `format` và `schemaVersion` trước khi giải mã phần còn lại, `validate`, rồi `resolve_media` cho từng khe có media. `resolve_media` đổi `\` thành `/` trong `relativePath` trước khi ghép; so tên file không phân biệt NFC/NFD bằng cách thử cả hai dạng chuẩn hóa (crate `unicode-normalization`).

- [ ] **Step 4: Chạy kiểm thử**

Run: `cargo test -p cuebo-project && cargo clippy -p cuebo-project --all-targets -- -D warnings`
Expected: PASS, không cảnh báo.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(project): đọc, ghi và kiểm tra file dự án .cuebo"
```

---

### Task 5: Crate `cuebo-media`: giải mã và đỉnh waveform

**Files:**
- Create: `crates/media/Cargo.toml`, `crates/media/src/{lib.rs,decode.rs,peaks.rs}`, `crates/media/tests/formats.rs`, `fixtures/audio/*`

**Interfaces:**
- Produces (kế hoạch 2 dùng lại `decode` cho lõi phát):

```rust
pub struct MediaInfo { pub sample_rate: u32, pub channels: u16, pub frames: u64 }
pub struct Peaks { pub frames_per_bucket: u32, pub min: Vec<f32>, pub max: Vec<f32> }
pub enum MediaError { Io(String), Unsupported(String), Decode(String), Cancelled }
pub const PEAK_BUCKET_FRAMES: u32 = 256;
/// `sink` nhận từng khối mẫu f32 xen kẽ kênh. `frames` trong kết quả là số khung thực giải mã được.
pub fn decode(path: &Path, cancel: &AtomicBool, sink: &mut dyn FnMut(&[f32], u16)) -> Result<MediaInfo, MediaError>;
pub fn analyze(path: &Path, cancel: &AtomicBool) -> Result<(MediaInfo, Peaks), MediaError>;
```

Đỉnh tính trên tín hiệu gộp mono (trung bình các kênh): mỗi ô 256 khung, ô cuối có thể thiếu.

- [ ] **Step 1: Sinh file mẫu (1 giây, 48 kHz, kênh trái sin 440 Hz biên độ 0,5, kênh phải im lặng)**

```bash
cd fixtures/audio && SRC='aevalsrc=0.5*sin(2*PI*440*t)|0:s=48000:d=1'
ffmpeg -f lavfi -i "$SRC" -c:a pcm_s16le tone.wav
ffmpeg -f lavfi -i "$SRC" -c:a pcm_s24le tone-24bit.wav
ffmpeg -f lavfi -i "$SRC" -c:a flac tone.flac
ffmpeg -f lavfi -i "$SRC" -c:a libmp3lame -b:a 128k tone.mp3
ffmpeg -f lavfi -i "$SRC" -c:a libvorbis tone.ogg
ffmpeg -f lavfi -i "$SRC" -c:a aac tone.m4a
ffmpeg -f lavfi -i 'aevalsrc=0.5*sin(2*PI*440*t):s=44100:d=1' -c:a pcm_s16le mono-44100.wav
cp tone.wav 'Mở màn.wav' && printf 'not audio' > fake.wav && : > empty.wav
```

Các file này do dự án tự sinh, commit vào kho (mỗi file vài chục KB).

- [ ] **Step 2: Viết kiểm thử thất bại**

```rust
#[test] fn lossless_formats_decode_every_frame()   // tone.wav, tone-24bit.wav, tone.flac: sample_rate 48000, channels 2, frames == 48000
#[test] fn lossy_formats_decode_close_to_the_length() // mp3, ogg, m4a: |frames − 48000| <= 2400
#[test] fn peaks_have_one_bucket_per_256_frames()  // tone.wav: 188 ô (187 đầy + 1 thiếu), frames_per_bucket 256
#[test] fn peaks_are_of_the_mono_mix()             // tone.wav: max lớn nhất trong [0.24, 0.26], min nhỏ nhất trong [−0.26, −0.24]; lossy: ±0.05
#[test] fn mono_file_keeps_full_level()            // mono-44100.wav: sample_rate 44100, channels 1, đỉnh trong [0.49, 0.51]
#[test] fn decode_delivers_interleaved_blocks()    // tổng số mẫu nhận == frames × channels; mẫu kênh phải toàn 0 với tone.wav
#[test] fn unicode_path_opens()                    // "Mở màn.wav"
#[test] fn wrong_content_is_unsupported_not_a_panic() // fake.wav → Unsupported
#[test] fn empty_file_is_an_error()                // empty.wav → Unsupported hoặc Decode
#[test] fn missing_file_is_io()
#[test] fn cancel_stops_the_decode()               // cờ đặt sẵn → Cancelled
```

- [ ] **Step 3: Chạy để thấy thất bại**

Run: `cargo test -p cuebo-media`
Expected: lỗi biên dịch.

- [ ] **Step 4: Cài đặt**

`symphonia = { version = "0.6", default-features = false, features = ["wav", "pcm", "flac", "mp3", "aac", "isomp4", "ogg", "vorbis"] }`. Đọc API thật của bản 0.6 từ mã nguồn trong `~/.cargo/registry` trước khi viết (bản này khác 0.5). Bật cắt gapless để số khung MP3 khớp phần mềm khác. Gói lỗi giải mã một gói đơn lẻ: bỏ qua gói đó và tiếp tục; lỗi mở hoặc lỗi không tìm thấy track âm thanh là `Unsupported`. Kiểm cờ `cancel` mỗi gói.

- [ ] **Step 5: Chạy kiểm thử**

Run: `cargo test -p cuebo-media --release && cargo clippy -p cuebo-media --all-targets -- -D warnings`
Expected: PASS, không cảnh báo.

- [ ] **Step 6: Commit**

```bash
git add -A && git commit -s -m "feat(media): giải mã file nhạc và tính đỉnh waveform"
```

---

### Task 6: Tài liệu dự án phía giao diện: mặc định, undo/redo, thao tác track

**Files:**
- Create: `app/src/document/{model.ts,defaults.ts,history.ts,tracks.ts,store.ts}` và kiểm thử cùng tên

**Interfaces:**
- Consumes: kiểu ở `backend/port.ts`; `timecode.ts`.
- Produces:

```ts
// defaults.ts
export const TRACK_COLORS = ["#4C8DFF","#2CC6A0","#F2B33D","#F2736B","#A47CF0","#5CC8E8","#9BCB5A","#E88BC4"] as const;
export const DEFAULT_CUE_TYPES: readonly { name: string; color: string }[]; // Lighting #F2B33D, Sound #4C8DFF, Video #A47CF0, Pyro #F2736B, Choreo #2CC6A0, Notes #B8C0CC, Standby #E88BC4
export function newProject(newId: () => string): ProjectDocument;            // không track, 7 loại cue, không cue
// history.ts
export interface History<T> { past: T[]; present: T; future: T[]; savedPresent: T | null }
export const HISTORY_LIMIT = 200;
export function createHistory<T>(initial: T, saved: boolean): History<T>;
export function apply<T>(h: History<T>, next: T): History<T>;   // next === present thì trả nguyên h
export function undo<T>(h: History<T>): History<T>;
export function redo<T>(h: History<T>): History<T>;
export function markSaved<T>(h: History<T>): History<T>;
export function isDirty<T>(h: History<T>): boolean;             // present !== savedPresent
// tracks.ts (hàm thuần, trả tài liệu mới)
export function addTrack(doc, input: { name: string; mediaPath: string | null; frameRate: FrameRate; preRollSeconds: number }, newId): ProjectDocument;
export function renameTrack(doc, id, name): ProjectDocument;
export function setTrackColor(doc, id, color): ProjectDocument;
export function setTrackMedia(doc, id, mediaPath: string | null): ProjectDocument;
export function moveTrack(doc, id, toIndex): ProjectDocument;
export function removeTrack(doc, id): ProjectDocument;          // xóa cả cue của track
export function setTrackTiming(doc, id, timing: { frameRate: FrameRate; offsetFrames: number; preRollSeconds: number }): ProjectDocument;
export function trackNameFromPath(fileName: string): string;    // bỏ phần mở rộng cuối
// store.ts (Zustand): history + selectedTrackId + các action bọc hàm trên, undo, redo
```

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// defaults
test("a new project has the seven default cue types in order and nothing else", …);
// history
test("undo and redo walk the states", …);
test("apply after undo drops the redo branch", …);
test("history keeps at most 200 past states", …);
test("dirty follows the saved state, not the stack depth", …);  // sửa → lưu → undo: dirty; redo: sạch
test("applying the same document changes nothing", …);
// tracks
test("a new track takes the next colour, offset 0 and the given defaults", …); // track thứ 9 quay lại màu đầu
test("a track made from a file is named after it", () => expect(trackNameFromPath("Mở màn.final.wav")).toBe("Mở màn.final"));
test("a track without a file is named Track N", …);
test("moving a track changes only the order", …);
test("removing a track removes its cues and leaves the others", …);
test("changing the frame rate keeps every cue at the same real time", …);
//   30 → 25: cue ở khung 300 (10 s) thành 250; 30 → 29.97: khung 1800 (60 s) thành 1798; 25 → 24: khung 251 thành 240 (làm tròn xuống)
test("changing the frame rate keeps the offset's displayed timecode", …);
//   offset 01:00:00:00 ở 30 (108000) → ở 25 là 90000; offset 00:00:00:29 ở 30 → ở 25 là 00:00:00:24; → ở 29.97, 00:01:00:00 thành 00:01:00:02
test("timing outside the valid range is refused", …);            // offsetFrames < 0 hoặc >= framesPerDay, preRoll < 0 hoặc > 3600: ném lỗi, tài liệu không đổi
test("the TypeScript model has the same keys as the Rust fixture", …); // đọc fixtures/project-v1.cuebo: tập khóa của Track, CueType, Cue, MediaRef trùng model
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test document`
Expected: FAIL, thiếu module.

- [ ] **Step 3: Cài đặt**

Đổi frame rate: khung mới của cue = làm tròn xuống của `khung × fpsMới / fpsCũ` tính bằng phân số chính xác của `exactFps`. Offset: lấy timecode hiển thị ở rate cũ, kẹp trường khung về `nominalFps(mới) − 1`, nếu rơi vào khung bị bỏ thì lấy khung hợp lệ kế tiếp, đổi lại thành số khung ở rate mới. `setTrackMedia` và `addTrack` đặt `absolutePath` là đường dẫn nhận được, `relativePath` là `null` (Rust tính khi lưu).

- [ ] **Step 4: Chạy kiểm thử**

Run: `pnpm --dir app test document && pnpm --dir app check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): tài liệu dự án với undo/redo và các thao tác track"
```

---

### Task 7: Vòng đời dự án và màn hình khởi động

**Files:**
- Create: `app/src/project/{lifecycle.ts,mediaCache.ts}`, `app/src/panels/{StartScreen.tsx,ProjectMenu.tsx,UnsavedDialog.tsx,ErrorBanner.tsx}` và kiểm thử
- Modify: `app/src/App.tsx`, `app/src/i18n/*.json`

**Interfaces:**
- Consumes: `Backend`, store ở Task 6.
- Produces:

```ts
// lifecycle.ts: trạng thái ứng dụng ngoài tài liệu
export interface ProjectSession { path: string | null; missingMedia: MediaStatus[] }
export function createLifecycle(backend: Backend): {
  newProject(): Promise<boolean>;           // false khi người dùng hủy ở hộp thoại chưa lưu
  openProject(path?: string): Promise<boolean>;
  save(): Promise<boolean>;                 // chưa có đường dẫn thì như saveAs
  saveAs(): Promise<boolean>;
  closeToStart(): Promise<boolean>;
};
// mediaCache.ts
export type MediaState = { status: "loading" } | { status: "ready"; analysis: MediaAnalysis } | { status: "error"; error: BackendError } | { status: "missing" };
export function useTrackMedia(trackId: string | null): MediaState; // phân tích lười, nhớ theo đường dẫn đã giải
```

Hành vi:
- Tiêu đề cửa sổ: `Cuebo` ở màn hình khởi động; `<tên file> — Cuebo` khi có dự án, `Untitled — Cuebo` khi chưa lưu, thêm `• ` ở đầu khi có thay đổi chưa lưu.
- Mọi hành động làm mất tài liệu hiện tại (New, Open, đóng cửa sổ, về màn hình khởi động) khi đang có thay đổi chưa lưu mở `UnsavedDialog` ba nút: Save, Don't Save, Cancel.
- Mở hoặc lưu thành công đưa đường dẫn lên đầu `recentProjects` (không trùng, tối đa 10) và lưu cài đặt.
- Lỗi của Backend hiện ở `ErrorBanner` bằng câu theo `code` (i18n) kèm `message`; tài liệu đang mở không đổi.
- Màn hình khởi động: danh sách dự án gần đây (tên file và thư mục), New Project, Open. Mục gần đây mở lỗi `io` thì hỏi có bỏ khỏi danh sách.
- `ProjectMenu` (nút ba chấm đầu cột track): New Project, Open, Save, Save As, Close Project.

- [ ] **Step 1: Viết kiểm thử thất bại (dùng `MemoryBackend`)**

```ts
test("the start screen lists recent projects and opens one on click", …);
test("New Project shows an untitled document with seven cue types", …);
test("Save on an untitled project asks for a path once, then saves in place", …);
test("Save As moves the session to the new path and updates the title", …);
test("the title shows a dot only while there are unsaved changes", …);
test("opening with unsaved changes asks first: Save, Don't Save, Cancel", …); // ba nhánh, Cancel giữ nguyên tài liệu
test("closing the window with unsaved changes is held until answered", …);   // requestClose() trả false khi Cancel
test("a save that fails keeps the document dirty and shows the error", …);
test.each(["notAProject", "newerVersion", "invalid", "io"])("opening a %s file shows its message and keeps the current project", …);
test("a recent project that no longer exists can be removed from the list", …);
test("recent projects keep the latest ten, most recent first, without duplicates", …);
test("tracks whose media did not resolve are reported as missing", …);
test("media analysis runs once per file and is reused", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test project panels/StartScreen`
Expected: FAIL.

- [ ] **Step 3: Cài đặt theo mục Hành vi**

`lifecycle.ts` là nơi duy nhất gọi `openProject`, `saveProject` và các hộp thoại chọn file của Backend; component chỉ gọi lifecycle.

- [ ] **Step 4: Chạy kiểm thử**

Run: `pnpm --dir app test && pnpm --dir app check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): tạo, mở, lưu dự án và màn hình khởi động"
```

---

### Task 8: Danh sách track và các hộp thoại track

**Files:**
- Create: `app/src/panels/{TrackList.tsx,TrackDialog.tsx,RelinkDialog.tsx,TrackDetails.tsx}` và kiểm thử
- Modify: `app/src/App.tsx`, `app/src/i18n/*.json`

**Interfaces:**
- Consumes: store (Task 6), lifecycle và `useTrackMedia` (Task 7), `timecode.ts`.
- Produces: `selectedTrackId` trong store được Task 9, 10 dùng.

Hành vi:
- Mỗi dòng: số thứ tự, ô màu, tên; dòng đang chọn tô nền; track thiếu media có icon cảnh báo, bấm mở `RelinkDialog`.
- Thả file nhạc vào cửa sổ (`onFilesDropped`) hoặc nút New Track tạo track; nhiều file tạo nhiều track theo thứ tự tên file. File không phải đuôi `wav, mp3, flac, m4a, aac, ogg` bị bỏ qua kèm thông báo đếm số file bỏ.
- Kéo dòng để đổi thứ tự; bấm đúp tên để đổi tên tại chỗ (Enter áp dụng, Esc hủy).
- `TrackDialog` (New Track và Edit): tên, màu (8 màu của `TRACK_COLORS`), file nhạc (đổi được), Frame rate, Offset (ô nhập `HH:MM:SS:FF`), Pre-roll (giây). Offset sai hiện lý do ngay dưới ô theo `TimecodeError` và khóa nút OK. Delete Track có xác nhận, nêu số cue sẽ mất.
- `TrackDetails` (vùng `lower-panel`): tên, file, thời lượng `m:ss`, tần số mẫu, số kênh, Frame rate, Offset, Pre-roll của track đang chọn; đang phân tích thì hiện trạng thái tải; lỗi thì hiện câu theo `code`.

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
test("dropping two audio files adds two tracks named after them, in file-name order", …);
test("dropped files with other extensions are skipped and counted in a notice", …);
test("New Track opens the dialog with the settings defaults", …);          // rate "30", pre-roll 0, offset 00:00:00:00
test("an offset that names a dropped frame is refused with the reason", …); // "00:01:00:00" ở 29.97 → thông báo droppedFrame, OK bị khóa
test("an offset beyond 23:59:59 is refused", …);
test("editing the frame rate of a track with cues keeps them in place and is one undo step", …);
test("dragging a track to another row reorders it", …);
test("renaming in place applies on Enter and cancels on Escape", …);
test("deleting a track asks first and names how many cues go with it", …);
test("a track with missing media offers to relink and clears the warning once relinked", …);
test("long names are truncated with the full name in the title attribute", …);
test("two hundred tracks render and scroll", …);                           // danh sách có thanh cuộn, dòng cuối tới được bằng bàn phím
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test panels/Track`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

Mỗi lần bấm OK trong hộp thoại là một bước undo. Kéo thả dùng sự kiện con trỏ, không thêm thư viện.

- [ ] **Step 4: Chạy kiểm thử và xem bằng mắt**

Run: `pnpm --dir app test && pnpm --dir app check`
Expected: PASS.
Run: `pnpm --dir app dev`, tạo dự án, thêm ba track, sửa một track, đổi ngôn ngữ.
Expected: không chuỗi nào còn tiếng Anh ở bản tiếng Việt ngoài các thuật ngữ được giữ.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): danh sách track, hộp thoại track và chỉ lại file nhạc"
```

---

### Task 9: Waveform và thước timecode

**Files:**
- Create: `app/src/timeline/{geometry.ts,peaks.ts,ruler.ts,paint.ts,Timeline.tsx,Overview.tsx}` và kiểm thử
- Modify: `app/src/App.tsx`

**Interfaces:**
- Consumes: `MediaAnalysis`, `timecode.ts`, `useTrackMedia`, `Transport` (Task 10 nối; ở task này `Timeline` nhận `positionSamples` và `onSeek` qua props).
- Produces:

```ts
// geometry.ts
export interface View { startSample: number; samplesPerPixel: number; widthPx: number }
export interface Extent { firstSample: number; lastSample: number }      // firstSample = −preRoll tính bằng mẫu
export const MIN_SAMPLES_PER_PIXEL = 1;
export function sampleAtX(view: View, x: number): number;
export function xAtSample(view: View, sample: number): number;
export function fitAll(extent: Extent, widthPx: number): View;
export function zoomAt(view: View, factor: number, anchorX: number, extent: Extent): View;
export function scrollBy(view: View, deltaPx: number, extent: Extent): View;
export function follow(view: View, positionSamples: number, extent: Extent): View; // kim ra khỏi mép phải thì lật trang
// peaks.ts
export interface PeakLevels { levels: { framesPerBucket: number; min: Float32Array; max: Float32Array }[] }
export function buildLevels(analysis: MediaAnalysis): PeakLevels;        // mỗi mức gộp 4 ô của mức trước
export function columnPeak(levels: PeakLevels, fromSample: number, toSample: number): [min: number, max: number];
// ruler.ts
export interface Tick { x: number; major: boolean; label: string | null }
export function rulerTicks(view: View, sampleRate: number, rate: FrameRate, offsetFrames: number): Tick[];
```

Hành vi:
- Trục thời gian chạy từ đầu pre-roll tới hết file. Vùng pre-roll tô nền khác, không có waveform.
- Nhãn thước là timecode của track (đã cộng offset, quay vòng 24 giờ), dạng `HH:MM:SS:FF`. Bước vạch chính chọn trong 1, 5, 10 khung; 1, 5, 10, 30 giây; 1, 5, 10 phút, sao cho hai nhãn cách nhau ít nhất 90 px; vạch phụ chia vạch chính làm 5 hoặc 2 phần.
- Bấm hoặc kéo trên thước và waveform đưa kim tới vị trí đó, bắt vào biên khung gần nhất.
- Bánh xe chuột cuộn ngang; Alt/Option + bánh xe và chụm ngón (trình duyệt báo là Ctrl + bánh xe) zoom quanh con trỏ; bấm đúp thước thì vừa khít cả track.
- Cuộn hoặc zoom tay khi đang phát thì tạm ngừng bám kim; bám lại khi kim về trong khung nhìn hoặc khi bấm Play.
- `Overview` (dải dưới waveform): cả track thu nhỏ, khung nhìn hiện tại là một hộp kéo được; kéo hai mép hộp để zoom.
- Canvas vẽ theo `devicePixelRatio`; vẽ lại khi đổi kích thước.

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// geometry
test("zooming keeps the sample under the cursor still", …);
test("zoom stops at one sample per pixel and at the whole extent", …);
test("scrolling cannot leave the extent", …);
test("fitAll shows the pre-roll and the last sample", …);
test("follow pages forward when the playhead passes the right edge and not before", …);
// peaks
test("a column spanning many buckets takes their overall min and max", …);
test("a column inside one bucket takes that bucket", …);
test("levels shrink by four until one bucket remains", …);
test("a column outside the audio is silent", …);                         // pre-roll và sau hết file: [0, 0]
// ruler
test("major ticks are at least 90 px apart at every zoom", …);            // quét samplesPerPixel 1 … 100000
test("labels carry the track offset", …);                                 // offset 01:00:00:00: mẫu 0 có nhãn "01:00:00:00"
test("labels in the pre-roll count down to the offset", …);               // pre-roll 5 s, offset 01:00:00:00: vạch ở −5 s là "00:59:55:00"
test("labels wrap past midnight", …);                                     // offset 23:59:50:00 ở 30: vạch ở +10 s là "00:00:00:00"
test("drop-frame labels skip the dropped numbers", …);                    // 29.97: không nhãn nào là "00:01:00:00"
test("ticks at 44.1 kHz and 29.97 fall on frame boundaries", …);          // x mỗi vạch = xAtSample(sampleAtFrame(...))
// Timeline.tsx
test("a click seeks to the nearest frame boundary", …);
test("loading, error and missing media each show their own state", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test timeline`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

`paint.ts` chỉ vẽ từ dữ liệu đã tính bởi ba module thuần; không có logic hình học trong component.

- [ ] **Step 4: Chạy kiểm thử và xem bằng mắt**

Run: `pnpm --dir app test && pnpm --dir app check`
Expected: PASS.
Run: `pnpm --dir app dev`; zoom vào tới từng mẫu rồi zoom ra hết cỡ trên track tổng hợp 60 giây.
Expected: waveform không nhấp nháy, nhãn thước không đè nhau, cuộn mượt.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): waveform, thước timecode, zoom và dải tổng quan"
```

---

### Task 10: Kim phát, đồng hồ timecode, thanh điều khiển, phím tắt

**Files:**
- Create: `app/src/transport/{port.ts,mock.ts}`, `app/src/panels/{TimecodeClock.tsx,TransportBar.tsx}`, `app/src/shortcuts/{keymap.ts,useShortcuts.ts}` và kiểm thử
- Modify: `app/src/App.tsx`, `app/src/timeline/Timeline.tsx`, `app/src/i18n/*.json`

**Interfaces:**
- Produces (kế hoạch nối lõi phát sẽ thêm một bản `Transport` thật):

```ts
// port.ts
export interface TransportState { status: "stopped" | "playing" | "paused"; trackId: string | null;
  positionSamples: number; sampleRate: number; engine: "none" | "mock" | "audio" }
export interface LoadedTrack { id: string; sampleRate: number; frames: number; preRollSamples: number }
export interface Transport {
  getState(): TransportState;
  subscribe(listener: (state: TransportState) => void): () => void;
  load(track: LoadedTrack | null): void;    // kim về −preRollSamples, trạng thái stopped
  play(): void; pause(): void;
  seek(positionSamples: number): void;      // kẹp vào [−preRollSamples, frames]
}
// mock.ts
export function createMockTransport(now: () => number): Transport & { tick(): void }; // tiến theo đồng hồ được tiêm vào; hết track thì dừng
// keymap.ts
export type Action = "playPause" | "nudgeBackSmall" | "nudgeForwardSmall" | "nudgeBackMedium" | "nudgeForwardMedium"
  | "nudgeBackLarge" | "nudgeForwardLarge" | "toTrackStart" | "previousTrack" | "nextTrack" | "toggleReturnToStart"
  | "newTrack" | "openProject" | "save" | "saveAs" | "editTrack" | "openSettings" | "undo" | "redo";
export const DEFAULT_KEYMAP: Record<Action, string[]>;   // "Mod" là Cmd trên macOS, Ctrl ở nơi khác
export function matchAction(event: KeyboardEvent, keymap: Record<Action, string[]>, isMac: boolean): Action | null;
```

Phím mặc định: Space; ← →; Shift+← →; Mod+← →; `,`; `<` `>`; `R`; Mod+N; Mod+O; Mod+S; Mod+Shift+S; Mod+E; Mod+,; Mod+Z; Mod+Shift+Z và thêm Ctrl+Y khi không phải macOS.

Hành vi:
- Chọn track nạp nó vào transport khi media sẵn sàng; track không có media vẫn nạp được với `frames` 0.
- Đồng hồ lớn: timecode của track tại kim phát, bên dưới là Frame rate dạng `30 FPS` (29.97 hiện `29.97 DF`). Chưa có track: `--:--:--:--`.
- Thanh dưới: nút Settings; thanh tiến độ bấm và kéo được, hai đầu là thời gian đã qua và còn lại `m:ss` (pre-roll hiện số âm), giữa là tên track; nút về đầu, Play/Pause, công tắc "quay về điểm bắt đầu khi dừng" (lưu vào `Settings.returnToStartOnStop`). Khi `engine !== "audio"` hiện nhãn "No audio engine in this build". Không có nút âm lượng, mức LTC và vòng lặp A–B: chúng đến cùng lõi phát.
- "Quay về điểm bắt đầu khi dừng" bật: Pause đưa kim về vị trí lúc bấm Play.
- Phím thường (không có Mod) bị bỏ qua khi tiêu điểm ở ô nhập; tổ hợp có Mod vẫn chạy.
- Đang phát, `Timeline` dùng `follow` để lật trang.

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
// mock transport (đồng hồ tiêm vào)
test("playing advances by elapsed time at the track's sample rate", …);   // 48 kHz, 0.5 s → +24000 mẫu
test("playback starts in the pre-roll and stops at the end of the track", …);
test("seek clamps to the pre-roll start and the end", …);
test("loading another track resets to its pre-roll start, stopped", …);
test("with return-to-start on, pause goes back to where play began", …);
// keymap
test.each([[" ", {}, "playPause"], ["ArrowRight", {}, "nudgeForwardSmall"], ["ArrowRight", {shift: true}, "nudgeForwardMedium"],
  ["ArrowRight", {mod: true}, "nudgeForwardLarge"], [",", {}, "toTrackStart"], ["<", {shift: true}, "previousTrack"],
  ["s", {mod: true}, "save"], ["s", {mod: true, shift: true}, "saveAs"], ["z", {mod: true, shift: true}, "redo"]])("%s %o → %s", …);
test("Mod is Cmd on macOS and Ctrl elsewhere", …);                         // Ctrl+S trên macOS không khớp save
test("Ctrl+Y redoes only off macOS", …);
test("plain keys are ignored while typing in a field, Mod combos are not", …);
test("no two actions share a key combination", …);
// màn hình
test("nudges move by 1 frame, 10 frames and 5 seconds of the track's rate", …); // 29.97 ở 44.1 kHz: kim luôn nằm trên biên khung
test("the comma key returns to the pre-roll start", …);
test("< and > select the neighbouring track and stop at the ends", …);
test("the clock shows the offset timecode at the playhead and wraps at midnight", …);
test("the clock shows dashes without a track", …);
test("elapsed is negative in the pre-roll and remaining counts to zero", …);
test("the engine notice is shown while the engine is not audio", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test transport shortcuts panels/Transport panels/TimecodeClock`
Expected: FAIL.

- [ ] **Step 3: Cài đặt**

Bước nhảy tính bằng khung rồi đổi sang mẫu bằng `sampleAtFrame`, để kim luôn ở biên khung. Ứng dụng dùng `createMockTransport(performance.now)` với `requestAnimationFrame` gọi `tick`.

- [ ] **Step 4: Chạy kiểm thử**

Run: `pnpm --dir app test && pnpm --dir app check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): kim phát, đồng hồ timecode, thanh điều khiển và phím tắt"
```

---

### Task 11: Cài đặt: Tracks và Language

**Files:**
- Create: `app/src/panels/SettingsDialog.tsx`, `app/src/settings/store.ts` và kiểm thử
- Modify: `app/src/App.tsx`, `app/src/i18n/*.json`

**Interfaces:**
- Consumes: `Backend.loadSettings/saveSettings`, `DEFAULT_SETTINGS`.
- Produces: `useSettings()` và `updateSettings(patch)` (ghi ngay, không có nút Save).

Hành vi: hộp thoại trong cửa sổ, danh sách mục bên trái, nội dung bên phải. Hai mục: **Tracks** (Frame rate mặc định, Pre-roll mặc định) và **Language** (English, Tiếng Việt, theo hệ điều hành). Mỗi mục có Restore Defaults chỉ đặt lại mục đó. Các mục còn lại của thiết kế (Cues, Backup, Shortcuts, Audio Output, Timecode) thêm vào khi tính năng của chúng có.

- [ ] **Step 1: Viết kiểm thử thất bại**

```ts
test("changing the language re-renders every visible string at once", …);
test("a change is saved immediately, with no Save button", …);
test("Restore Defaults resets only its own section", …);
test("new tracks use the defaults chosen here", …);
test("settings that fail to load fall back to the defaults and say so", …);
test("a pre-roll default outside 0 to 3600 is refused", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `pnpm --dir app test settings panels/Settings`
Expected: FAIL.

- [ ] **Step 3: Cài đặt theo mục Hành vi**

Cài đặt nạp một lần lúc khởi động, trước khi vẽ màn hình đầu tiên, để ngôn ngữ đúng ngay từ đầu.

- [ ] **Step 4: Chạy kiểm thử**

Run: `pnpm --dir app test && pnpm --dir app check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -s -m "feat(app): cài đặt mục Tracks và Language"
```

---

### Task 12: Vỏ Tauri và `TauriBackend`

Cần các gói ở "Điều kiện tiên quyết".

**Files:**
- Create: `app/src-tauri/{Cargo.toml,build.rs,tauri.conf.json,capabilities/default.json}`, `app/src-tauri/src/{main.rs,lib.rs,commands.rs,settings.rs}`, `app/src-tauri/icons/*`, `app/src/backend/tauri.ts`
- Modify: `Cargo.toml` (thêm `app/src-tauri` vào `members`), `app/package.json` (script `tauri`), `CLAUDE.md` (mục kiểm tra trước khi commit)

**Interfaces:**
- Consumes: `cuebo_project::{load, save, Project, MediaStatus, ProjectError}`, `cuebo_media::{analyze, MediaError}`, `Backend` (Task 2).
- Produces: các lệnh Tauri, tên và dữ liệu khớp `Backend`:

```rust
#[tauri::command] fn project_open(path: String) -> Result<OpenedProject, CommandError>;
#[tauri::command] fn project_save(path: String, project: Project) -> Result<(), CommandError>;
#[tauri::command] async fn media_analyze(path: String) -> Result<tauri::ipc::Response, CommandError>;
#[tauri::command] fn settings_load(app: AppHandle) -> Settings;
#[tauri::command] fn settings_save(app: AppHandle, settings: Settings) -> Result<(), CommandError>;
pub struct CommandError { pub code: String, pub message: String } // code: như BackendError.code
```

`media_analyze` trả nhị phân, little-endian: `u32 sampleRate`, `u32 channels`, `u64 frames`, `u32 framesPerBucket`, `u32 bucketCount`, rồi `bucketCount` số `f32` min, rồi `bucketCount` số `f32` max. Nó chạy trên luồng nền (`spawn_blocking`), không chặn giao diện.

Cài đặt lưu ở `settings.json` trong thư mục cấu hình của ứng dụng; file hỏng thì đổi tên thành `settings.bad.json` và dùng mặc định.

- [ ] **Step 1: Viết kiểm thử thất bại**

```rust
// settings.rs
#[test] fn missing_file_gives_defaults()
#[test] fn settings_round_trip()
#[test] fn corrupt_file_is_set_aside_and_defaults_are_used()   // settings.bad.json tồn tại sau đó
#[test] fn recent_projects_are_capped_at_ten()
// commands.rs
#[test] fn analysis_bytes_have_the_documented_layout()          // tone.wav: header 48000, 2, 48000, 256, 188; độ dài 24 + 188 × 8
#[test] fn project_errors_map_to_their_codes()                  // NotAProject → "notAProject", NewerVersion → "newerVersion", …
#[test] fn media_errors_map_to_their_codes()
```

```ts
// tauri.test.ts (giả lập invoke)
test("analysis bytes decode into MediaAnalysis", …);            // dựng buffer theo bố cục trên, so từng trường
test("a rejected command becomes a BackendError", …);
```

- [ ] **Step 2: Chạy để thấy thất bại**

Run: `cargo test -p cuebo && pnpm --dir app test backend/tauri`
Expected: lỗi biên dịch và FAIL.

- [ ] **Step 3: Cài đặt**

`tauri.conf.json`: `productName` `Cuebo`, `identifier` `io.github.nautiam.cuebo`, cửa sổ 1440×900, tối thiểu 1024×640, tiêu đề `Cuebo`, `frontendDist` `../dist`, `devUrl` `http://localhost:5173`. Hộp thoại chọn file dùng `tauri-plugin-dialog` (bộ lọc `.cuebo` và sáu đuôi nhạc). Thả file dùng `getCurrentWebview().onDragDropEvent`; đóng cửa sổ dùng `getCurrentWindow().onCloseRequested`. Quyền trong `capabilities/default.json` chỉ gồm những gì các lệnh trên cần. Icon: chữ C trắng trên nền `#4C8DFF`, sinh bằng `pnpm tauri icon` từ một SVG tự vẽ. Không đặt menu riêng: mọi phím tắt xử lý ở giao diện.

Sửa `CLAUDE.md`: lệnh kiểm tra thêm `pnpm --dir app check`, `pnpm --dir app test`, và ghi rằng máy thiếu thư viện Tauri thì thêm `--exclude cuebo` vào các lệnh cargo.

- [ ] **Step 4: Chạy kiểm thử**

Run: `pnpm --dir app build && cargo test --workspace --release && cargo clippy --workspace --all-targets -- -D warnings && pnpm --dir app test && pnpm --dir app check`
Expected: PASS, không cảnh báo.

- [ ] **Step 5: Chạy ứng dụng thật trên máy phát triển**

Run: `pnpm --dir app tauri dev`
Kiểm bằng tay: New Project; thả `fixtures/audio/tone.wav` và `Mở màn.wav` vào cửa sổ; waveform hiện; Save As ra thư mục tạm; đóng và mở lại từ danh sách gần đây; đổi tên thư mục chứa file nhạc rồi mở lại, chỉ lại file; đóng cửa sổ khi chưa lưu.
Expected: mọi bước chạy, không có lỗi trong console và trong log Rust.

- [ ] **Step 6: Commit**

```bash
git add -A && git commit -s -m "feat(app): vỏ Tauri, các lệnh dự án, media, cài đặt và TauriBackend"
```

---

### Task 13: CI, bản dựng thử, tài liệu, bàn giao

**Files:**
- Modify: `.github/workflows/ci.yml`, `README.md`, `docs/known-differences.md`

**Interfaces:**
- Produces: artifact `cuebo-app-windows-x64`, `cuebo-app-macos-arm64`, `cuebo-app-macos-x64`, `cuebo-app-linux-x64` trên mỗi lần chạy CI của `main`.

- [ ] **Step 1: Sửa workflow**

Job `test` (ba hệ điều hành) thêm: cài pnpm và Node 22; trên Ubuntu cài thêm các gói ở "Điều kiện tiên quyết"; `pnpm --dir app install --frozen-lockfile`; `pnpm --dir app check`; `pnpm --dir app test`; `pnpm --dir app build` trước các bước cargo (crate `cuebo` cần `app/dist` lúc biên dịch). Bước clippy `--no-default-features` hiện có thêm `--exclude cuebo`. Job mới `app` (cần `test`, chỉ chạy khi nhánh là `main`): `pnpm --dir app tauri build` cho bốn target như job `build`, tải thư mục bundle lên bằng `actions/upload-artifact` với bốn tên ở Interfaces. Bản dựng chưa ký.

- [ ] **Step 2: Viết README**

Thêm mục "Trying the app" (tiếng Anh): tải artifact, cách mở bản chưa ký trên macOS (`xattr -d com.apple.quarantine`) và Windows (SmartScreen: More info, Run anyway), những gì bản này làm được và chưa làm được (chưa có tiếng, chưa có cue). Thêm mục "Developing": `pnpm --dir app dev` (trình duyệt, không cần Tauri) và `pnpm --dir app tauri dev`. Cập nhật dòng Status.

- [ ] **Step 3: Kiểm tra tại chỗ**

Run: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --release && pnpm --dir app check && pnpm --dir app test && pnpm --dir app tauri build`
Expected: tất cả thành công; bundle Linux nằm trong `target/release/bundle/`.

- [ ] **Step 4: Commit**

```bash
git add -A && git commit -s -m "chore(ci): kiểm thử giao diện và bản dựng thử của ứng dụng cho ba hệ điều hành"
```

- [ ] **Step 5: Gộp và đẩy (cần chủ dự án đồng ý trước khi đẩy)**

Sau rà soát cuối và khi chủ dự án đồng ý: gộp `feat/app-shell` vào `main` bằng `git merge --no-ff -s`, đẩy `main`, xem CI.
Expected: job `test` xanh trên ba hệ điều hành, bốn artifact ứng dụng xuất hiện.

- [ ] **Step 6: Bàn giao cho chủ dự án**

Gửi đường dẫn artifact và mục "Trying the app". Nhờ chủ dự án mở ứng dụng trên Windows và Mac, thả vài file nhạc thật (kể cả file dài và file tên có dấu), lưu, mở lại, và báo lại: chỗ nào khác thói quen dùng CuePoints. Các khác biệt đó vào `docs/known-differences.md` hoặc thành việc sửa.

---

## Lộ trình sau kế hoạch này

Bảng này thay bảng ở cuối kế hoạch 1 (thứ tự đổi vì kế hoạch 2 chờ kết quả `tc-probe`).

| # | Nội dung | Phụ thuộc | Kết quả chạy được |
|---|---|---|---|
| 1 | Lõi timecode và `tc-probe` | xong, chờ báo cáo phần cứng | `tc-probe` trên ba hệ điều hành |
| 3 | Kế hoạch này | không | Ứng dụng mở được, có dự án, track, waveform, kim phát |
| 4 | Cue: loại cue, bảng cue, ghim trên waveform, phím thả cue, template, nhập/xuất CSV/TAB, sao lưu, gán lại phím | kế hoạch 3 | Đặt và sửa cue đầy đủ, chưa có tiếng |
| 2 | Lõi phát: transport, lấy mẫu lại, định tuyến kênh, LTC, luồng MTC và Art-Net, kết xuất ngoại tuyến | báo cáo `tc-probe` | Chương trình dòng lệnh phát nhạc kèm ba đường timecode |
| 6 | Nối lõi phát vào ứng dụng: `Transport` thật, âm lượng, mức LTC, cài đặt Audio Output và Timecode, vòng lặp A–B, chặn máy ngủ, bộ cài | kế hoạch 2, 3, 4 | Mốc 1A của thiết kế |
| 5 | Chạy show: hành vi hết track, nạp sẵn track kế, Show Mode | kế hoạch 6 | Mốc 1B, bản phát hành công khai đầu tiên |
