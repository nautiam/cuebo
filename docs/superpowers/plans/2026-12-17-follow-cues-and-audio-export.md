# Cue nối tiếp, xuất file âm thanh có LTC và marker Reaper (giai đoạn 2, phần A) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. Kế hoạch này do ba người làm song song trên ba nhánh (xem "Phân công"); điều phối chỉ rà.

**Goal:** Làm các phần của giai đoạn 2 không cần bàn điều khiển: cue nối tiếp (cột TRIGGER/TRIGDELAY), xuất file âm thanh có LTC (chỉ LTC, LTC bên trái, LTC bên phải), xuất marker cho Reaper; sửa bốn lỗi nhỏ còn lại của kế hoạch 6 quanh chỗ chuyển track.

**Architecture:** Cue nối tiếp nằm trọn trong giao diện: mỗi cue có thêm trường `trigger`; một hàm thuần `resolveFollowers(before, after)` chạy sau mọi lần sửa tài liệu và đặt lại vị trí các cue nối tiếp. Vị trí đã tính luôn được lưu vào `frame`, nên lõi, file xuất CSV và mọi chỗ đọc `frame` không phải biết tới trigger. Xuất âm thanh là việc của lõi Rust: giải mã file nhạc theo từng khúc, ghép LTC bằng chính `render_ltc` của lõi phát, ghi WAV 24 bit ra file tạm rồi đổi tên; giao diện gọi một lệnh Tauri mới có báo tiến độ và nút hủy. Marker Reaper là một bố cục CSV mới trong hộp Export của giao diện.

**Tech Stack:** như kế hoạch 6. `hound` (đã có trong `Cargo.lock`, đang là phụ thuộc của `probe` và phụ thuộc kiểm thử của `engine`) thành phụ thuộc thường của `crates/engine`. Không thêm phụ thuộc nào khác.

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md` (mục 6 "Hành vi timecode", mục 7 "Bảng cue", mục 8, mục 9 giai đoạn 2, mục 10).

Kế hoạch này là kế hoạch 7. Ba mốc: **mốc A** (Task 1 đến 3) là mô hình và lõi, **mốc B** (Task 4 đến 8) là giao diện, xuất Reaper và sửa lỗi, **mốc C** (Task 9, 10) là tài liệu, ghép và kiểm trên bản dựng. Xuất sang bàn điều khiển và nhập XML để kế hoạch 8, chờ chủ dự án cho biết bàn nào có để thử.

## Global Constraints

- Quy tắc của chủ dự án trong `CLAUDE.md` thắng mọi câu trong file này: `git commit -s`, tác giả theo cấu hình repo, không dòng ghi công cho công cụ AI, thông điệp tiếng Việt dạng `feat(cues): …`, comment ít và ngắn, tiếng Anh, chỉ nói vì sao; không push, không gộp vào `main`, không gắn tag.
- **Đồng hồ gốc vẫn là bộ đếm mẫu của callback âm thanh. Callback âm thanh không cấp phát, không khóa, không đọc đĩa.** Xuất file âm thanh không chạy trên luồng âm thanh và không làm hụt nhạc đang phát.
- **Định dạng `.cuebo` lên `schemaVersion` 3.** Thay đổi duy nhất: mỗi cue có trường `trigger`, là `null` (cue TC, như hiện nay) hoặc `{ "kind": "withPrevious" | "afterPrevious", "delaySeconds": số }`. File phiên bản 1 và 2 vẫn mở được (thiếu trường thì là `null`); bản lưu luôn ghi phiên bản 3. Template không đổi.
- `delaySeconds` là số hữu hạn, từ 0 tới 3600. Giá trị khác, hoặc `kind` lạ, thì file bị báo hỏng.
- `frame` của cue nối tiếp vẫn được lưu, và luôn là vị trí đã tính. Không chỗ nào ngoài `app/src/document/` tính lại vị trí từ `trigger`.
- **Luật cue nối tiếp** (theo tài liệu công khai của CuePoints, mục "Follow-on cues"):
  - Cue neo (anchor) của một cue nối tiếp là cue liền trước nó cùng track, cùng loại cue, xếp theo `frame`.
  - `withPrevious`: vị trí = vị trí cue neo + `delaySeconds`.
  - `afterPrevious`: vị trí = vị trí cue neo + độ dài fade của cue neo + `delaySeconds`. Độ dài fade là số lớn hơn giữa `fadeUp` và `fadeDown` (`null` là 0). Cue neo có `fadeToNext` thì độ dài fade tính là 0.
  - Giây đổi ra khung bằng frame rate của track, làm tròn tới khung gần nhất. Vị trí luôn sau cue neo ít nhất 1 khung.
  - Cue nối tiếp không vượt qua cue kế cùng loại không phải cue nối tiếp: nó dừng ở khung liền trước cue đó. Nếu nhiều cue nối tiếp liền nhau bị dồn, mỗi cue vẫn sau cue trước nó đúng 1 khung, kể cả khi vì thế mà chạm cue kế.
  - Cue neo bị xóa thì cue nối tiếp thành cue TC, giữ nguyên chỗ.
  - Cue đầu tiên cùng loại trong track không có cue neo, nên không thể là cue nối tiếp.
- Hành vi tự chọn (tài liệu CuePoints không nói; Task 9 ghi vào `docs/known-differences.md` mục "Assumed defaults"):
  - Đổi một cue từ TC sang nối tiếp thì `delaySeconds` lấy theo khoảng cách hiện tại, nên cue không nhảy. Khoảng cách âm thì lấy 0.
  - Người dùng tự dời một cue nối tiếp (kéo, phím, dán đè) mà cue neo đứng yên thì `delaySeconds` đổi theo chỗ mới. Dời tới trước hoặc trùng cue neo thì nó thành cue TC.
  - Dời cả cue neo lẫn cue nối tiếp cùng lúc thì `delaySeconds` không đổi.
  - Chèn một cue mới vào giữa cue neo và cue nối tiếp thì cue mới thành cue neo; cue nối tiếp tính lại từ cue mới.
  - Dán cue nối tiếp thì cue neo là cue đứng trước nó ở chỗ dán. Không có cue nào đứng trước thì nó thành cue TC.
  - Nhập CSV/TAB luôn tạo cue TC. Xuất CSV/TAB không đổi bố cục: cột Time là vị trí đã tính.
- **Xuất file âm thanh:**
  - Ba lựa chọn: "LTC only" (WAV một kênh, chỉ LTC), "LTC left" (WAV hai kênh, trái là LTC, phải là nhạc gộp mono), "LTC right" (trái là nhạc gộp mono, phải là LTC). Nhạc gộp mono theo đúng luật `ChannelSource::Mono` của `crates/engine/src/route.rs`: `(trái + phải) / 2`, file một kênh thì giữ nguyên.
  - PCM 24 bit, tần số lấy mẫu của chính file nhạc, không lấy mẫu lại.
  - File bắt đầu ở đầu pre-roll của track (timecode = offset − pre-roll, quấn qua 24 giờ như lõi phát) và hết ở mẫu cuối của nhạc. Trong pre-roll nhạc im, LTC chạy.
  - Mức LTC là mức đang đặt trong cài đặt (mặc định −18 dBFS). Nhạc giữ nguyên mức, không qua âm lượng tổng.
  - LTC trong file trùng từng mẫu với LTC lõi phát tạo cho cùng track ở cùng tần số: cùng hàm `render_ltc`, cùng `offsetFrames`, cùng `preRollSamples`.
  - Ghi ra file tạm trong cùng thư mục rồi đổi tên. Hủy hoặc lỗi thì không để lại file nào, kể cả file tạm. Mỗi lúc chỉ chạy một lần xuất.
  - Bộ nhớ không phụ thuộc độ dài track: giải mã và ghi theo từng khúc, không giữ cả track trong bộ nhớ.
- Không dùng tên "CuePoints" hay từ "CuePoint" trong mã, tên file, chuỗi hiển thị.
- Giao diện chỉ ra ngoài qua `Backend` và `Transport`; ngoài `app/src/backend/` không import `@tauri-apps/api`. Không thêm quyền Tauri nào ngoài những quyền đã có; nếu `Channel` cần thêm quyền thì báo điều phối trước khi thêm.
- Không gói mạng mới.
- Mọi chuỗi giao diện nằm trong `en.json` và `vi.json`. Bản tiếng Việt giữ nguyên: LTC, MTC, Art-Net, Timecode, Offset, Track, Frame rate, Show Mode, Pre-roll, Reaper, TRIGGER, TRIGDELAY, F/O With, F/O After, TC.
- Show Mode từ chối mọi hành động mới sửa tài liệu (đổi trigger, đổi delay). Xuất file âm thanh và xuất marker không sửa tài liệu nên vẫn chạy trong Show Mode.
- **Chỉ Task 9 sửa `CHANGELOG.md` và `docs/`**, trừ file kế hoạch này (điều phối sửa).
- Kiểm trước mỗi commit: sáu lệnh trong `CLAUDE.md`. Dưới đây "kiểm giao diện" là `pnpm --dir app test && pnpm --dir app check`; "kiểm Rust" là `pnpm --dir app build && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --release`, thêm `cargo clippy --workspace --exclude cuebo --all-targets --no-default-features -- -D warnings` và `cargo test -p cuebo-engine --release --no-default-features`. Mọi lệnh cargo cần `export PATH="$HOME/.cargo/bin:$PATH"`, chạy với `CARGO_BUILD_JOBS=4`, và chỉ khi `free -g` còn từ 8 GB khả dụng. Mỗi worktree có thư mục `target` riêng.
- Kiểm thử thời gian trên luồng thật không dựa vào `sleep` chính xác (như kế hoạch 6).

## Review Focus

1. **Chuỗi cue nối tiếp bị dồn và đổi frame rate:** năm cue nối tiếp liền nhau giữa hai cue TC cách nhau 3 khung; đổi frame rate của track từ 30 sang 24 khi có chuỗi đó; dời cue neo qua khỏi cue kế. Người dùng mong: không cue nào nhảy về trước cue neo của nó, thứ tự cue không đảo, undo một lần trả về đúng như trước. Kiểm thử ở Task 2.
2. **Tốc độ khi tài liệu lớn:** 100 000 cue, không cue nối tiếp nào, rồi 10 000 cue nối tiếp; mỗi lần gõ một ô, kéo một cue, xóa. Người dùng mong: sửa không chậm đi thấy được so với kế hoạch 6. Kiểm thử ở Task 2, đo ở Task 10.
3. **Xuất âm thanh với file lạ:** file mono, file 44,1 kHz, file 96 kHz, file MP3 có khung đệm đầu, track 60 phút, track có pre-roll 10 giây và offset 00:00:05:00 (pre-roll quấn về 23:59:55:00), ổ đầy, thư mục không ghi được, bấm Cancel ở 50 %. Người dùng mong: LTC giải mã lại liền mạch từ khung đầu tới khung cuối; lỗi có dòng báo rõ; Cancel không để lại file. Kiểm thử ở Task 3, đo ở Task 10.
4. **Xuất âm thanh lúc đang phát:** bấm Export Audio File khi đang phát một track 60 phút. Người dùng mong: nhạc đang phát không hụt, kim phát không giật. Đo ở Task 10.
5. **File cũ, file mới, cài đặt cũ:** file `.cuebo` phiên bản 2 (`fixtures/project-v2.cuebo`) mở được và lưu ra phiên bản 3; file cài đặt của kế hoạch 5 (`fixtures/settings-plan5.json`, chỉ có ba cột) mở ra có thêm cột TRIGGER đang tắt và giữ nguyên thứ tự, độ rộng ba cột cũ. Kiểm thử ở Task 1, 4.

## Phân công

Nhánh tích hợp là `feat/phase2a`, cắt từ `main` ở commit thêm file kế hoạch này. Ba nhánh làm việc cắt từ đó:

| Nhánh | Người làm | Task | File được đụng |
|---|---|---|---|
| `feat/phase2a-core` | CB - Worker 0 | 3, 8 | `crates/engine/**`, `app/src-tauri/src/{audio.rs,commands.rs,lib.rs,export.rs}`, `app/src-tauri/capabilities/**` (chỉ khi điều phối đồng ý), `app/src/transport/**` (Task 8), `Cargo.lock` |
| `feat/phase2a-cues` | CB - Worker 1 | 1, 2, 7 | `crates/project/**`, `fixtures/project-v3.cuebo`, `app/src/document/**`, `app/src/cues/clipboard.ts`, `app/src/backend/port.ts` (chỉ kiểu `Cue`, `Trigger`), `app/src/exchange/**`, `app/src/panels/ExportDialog.tsx`, `app/src/i18n/*.json` (khóa `export.reaper.*`) |
| `feat/phase2a-ui` | Kiro | 4, 5, 6, 9 | `app/src/**` trừ những file nhánh kia giữ (ở `port.ts` chỉ phần `CueColumn`, `SizedColumn` và hợp đồng xuất âm thanh; ở `i18n` mọi khóa trừ `export.reaper.*`; ở `app/src/transport/hooks.ts` chỉ thêm `export` cho `useTrackTiming`), `app/src-tauri/src/settings.rs`, `fixtures/settings-plan5.json` (chỉ đọc), `docs/**`, `CHANGELOG.md` |

- Task 4 và 5 của Kiro cần Task 2 của Worker 1: Kiro làm Task 6 trước. Khi Task 2 được rà xong, điều phối gộp `feat/phase2a-cues` vào `feat/phase2a`, rồi gộp `feat/phase2a` vào `feat/phase2a-ui`.
- Task 6 của Kiro chỉ cần hợp đồng dưới đây, không cần mã của Task 3: Kiro làm phần `memory.ts` giả lập lệnh xuất.
- Hai bên chỉ gặp nhau ở mục "Hợp đồng". Không bên nào tự đổi hợp đồng: thấy cần đổi thì báo điều phối.
- Người làm không gộp nhánh, không push. Cần xác nhận gì thì báo điều phối.
- Rà soát: điều phối hoặc Worker 1 rà từng task khi người làm báo xong. Vì đã rà từng task, lượt rà cả nhánh ở Task 10 chỉ cần 1 lượt (`CLAUDE.md`, mục "Review theo rủi ro").

## Hợp đồng

JSON dùng camelCase.

```ts
// app/src/backend/port.ts
export type TriggerKind = "withPrevious" | "afterPrevious";
export interface Trigger { kind: TriggerKind; delaySeconds: number }
export interface Cue { /* các trường cũ */ trigger: Trigger | null }

export type CueColumn = "number" | "fade" | "note" | "trigger";
// SizedColumn thêm "trigDelay": cột "trigger" hiện hai ô, TRIGGER và TRIGDELAY.

export type AudioExportLayout = "ltcOnly" | "ltcLeft" | "ltcRight";
export interface AudioExportRequest {
  track: EngineTrack;   // đúng bản giao diện gửi cho lõi khi nạp track này
  layout: AudioExportLayout;
  ltcLevelDbfs: number;
  outPath: string;
}
export interface AudioExportDone { outPath: string; sampleRate: number; samples: number }

// Backend thêm:
exportAudio(request: AudioExportRequest, onProgress: (fraction: number) => void): Promise<AudioExportDone>;
cancelAudioExport(): Promise<void>;
// exportAudio từ chối với mã "cancelled" khi bị hủy, "busy" khi đang có lần xuất khác,
// và các mã lỗi file hiện có ("notFound", "io", …) như media_analyze.
```

Lệnh Tauri: `audio_export { request, onProgress: Channel<f64> }` và `audio_export_cancel {}`. `onProgress` nhận số từ 0 tới 1, không quá 20 lần mỗi giây, và nhận 1 đúng một lần ngay trước khi lệnh trả về thành công.

---

### Task 1: File dự án phiên bản 3 có trigger

**Người làm:** Worker 1. **Files:**
- Modify: `crates/project/src/model.rs` (thêm `Trigger`, `TriggerKind`, trường `Cue::trigger`, kiểm `delaySeconds`)
- Modify: `crates/project/src/io.rs` (`SCHEMA_VERSION = 3`)
- Create: `fixtures/project-v3.cuebo` (chép `project-v2.cuebo`, thêm một cue `withPrevious` 0,5 s và một cue `afterPrevious` 0 s)

**Interfaces:**
- Produces: `pub struct Trigger { pub kind: TriggerKind, pub delay_seconds: f64 }`, `pub enum TriggerKind { WithPrevious, AfterPrevious }` (serde camelCase), `Cue::trigger: Option<Trigger>` với `#[serde(default)]`.

- [ ] **Step 1: Viết test hỏng trong `crates/project/src/io.rs`**

`a_version_2_file_opens_with_no_triggers` (mở `fixtures/project-v2.cuebo`, mọi cue có `trigger == None`); `save_writes_version_3_and_null_triggers` (`json["schemaVersion"] == 3`, mỗi cue có khóa `"trigger"`, cue TC ghi `null`); `the_version_3_fixture_round_trips` (mở rồi lưu, JSON giống hệt trừ thứ tự khóa); `version_4_is_newer` (`NewerVersion { found: 4 }`); `a_bad_trigger_is_invalid` với từng giá trị `{"kind":"later","delaySeconds":0}`, `delaySeconds` = -0.1, 3600.5, `"1"`, và thiếu `delaySeconds`, đều ra `ProjectError::Invalid`.

- [ ] **Step 2: Chạy và thấy hỏng**

Run: `cargo test -p cuebo-project --release`
Expected: FAIL, chưa có trường `trigger`.

- [ ] **Step 3: Thêm kiểu và luật kiểm, nâng `SCHEMA_VERSION` lên 3, sửa test cũ `version_3_is_newer` thành phiên bản 4**

- [ ] **Step 4: Kiểm Rust**

Expected: qua hết.

- [ ] **Step 5: Commit** `feat(project): file dự án phiên bản 3, cue có trigger`

### Task 2: Luật cue nối tiếp trong kho tài liệu

**Người làm:** Worker 1. **Files:**
- Create: `app/src/document/followers.ts`, `app/src/document/followers.test.ts`
- Modify: `app/src/backend/port.ts` (kiểu `Trigger`, `Cue.trigger`)
- Modify: `app/src/document/cues.ts` (`cueFrom` đặt `trigger: null`; `ClipCue` có `trigger`), `app/src/document/store.ts`, `app/src/document/store.test.ts`, `app/src/cues/clipboard.ts`

**Interfaces:**
- Consumes: kiểu `Trigger` của hợp đồng.
- Produces:
  - `resolveFollowers(before: ProjectDocument, after: ProjectDocument): ProjectDocument`: trả đúng `after` (cùng tham chiếu) khi không cue nào có `trigger`, hoặc khi không cue nào đổi chỗ.
  - `followerGap(doc: ProjectDocument, cueId: string, kind: TriggerKind): number`: số giây giữ cue ở chỗ hiện tại, nhỏ nhất 0.
  - `setCueTrigger(doc, ids, kind: TriggerKind | null): ProjectDocument` và `setCueTriggerDelay(doc, ids, seconds: number): ProjectDocument` trong `cues.ts`. Cue không có cue neo thì bỏ qua; `setCueTriggerDelay` bỏ qua cue TC và giá trị ngoài 0–3600.
  - Store: `setCueTrigger(ids, kind)` và `setCueTriggerDelay(ids, seconds)`, cả hai nằm trong bảng `REFUSED` (trả `undefined`).
  - Hàm `edit` của store chạy `resolveFollowers(trước, sau)` sau mọi thay đổi, trong cùng một bước undo. `reset` chuẩn hóa tài liệu vừa mở bằng `resolveFollowers(doc, doc)`; bản đã chuẩn hóa vừa là bản hiện tại vừa là bản đã lưu, nên không bị đánh dấu chưa lưu.

- [ ] **Step 1: Viết test hỏng trong `followers.test.ts`**, track 30 khung/giây, một loại cue trừ khi ghi khác:
  - `with_previous_follows_the_anchor`: A ở 100, B `withPrevious` 0,5 s; dời A tới 130 thì B ở 145.
  - `after_previous_waits_for_the_longer_fade`: A ở 100, `fadeUp` 1, `fadeDown` 2; B `afterPrevious` 0,5 s ở 175. Đổi `fadeDown` thành 3 thì B ở 205. A có `fadeToNext` thì B ở 115.
  - `anchor_is_the_previous_cue_of_the_same_type`: cue loại khác nằm giữa A và B không đổi gì.
  - `a_follower_stops_one_frame_short_of_the_next_cue`: A 100, B `withPrevious` 10 s, C (TC) 200 thì B ở 199.
  - `packed_followers_stay_one_frame_apart`: TC ở 100 và 103, năm cue nối tiếp delay 0 thì chúng ở 101, 102, 103, 104, 105, thứ tự giữ nguyên.
  - `delay_zero_is_one_frame_after_the_anchor`.
  - `deleting_the_anchor_keeps_the_follower_in_place_as_tc`.
  - `inserting_a_cue_between_makes_it_the_anchor`.
  - `moving_only_the_follower_updates_its_delay` và `moving_a_follower_before_its_anchor_makes_it_tc`.
  - `moving_anchor_and_follower_together_keeps_the_delay`.
  - `frame_rate_change_keeps_seconds`: đổi 30 → 24, B vẫn sau A 0,5 s (12 khung).
  - `a_first_cue_cannot_follow`: `setCueTrigger` trên cue đầu tiên không đổi gì.
  - `switching_to_a_trigger_keeps_the_cue_in_place` (dùng `followerGap`).
  - `no_followers_returns_the_same_document`: `resolveFollowers(d, d2) === d2`.
  - `large_document_is_fast`: 100 000 cue, 10 000 cue nối tiếp, `resolveFollowers` sau một lần dời chạy dưới 200 ms.
- [ ] **Step 2: Thêm vào `store.test.ts`:** `trigger_edits_are_one_undo_step`, `show_mode_refuses_trigger_edits` (bảng `REFUSED` tự kiểm phần này), `opening_a_file_does_not_mark_it_dirty`. Thêm vào test clipboard: `pasted_follower_with_no_cue_before_is_tc`.
- [ ] **Step 3: Chạy và thấy hỏng.** Run: `pnpm --dir app test`. Expected: FAIL, chưa có `followers.ts`.
- [ ] **Step 4: Làm cho test qua.** Cách tính: với mỗi cặp (track, loại cue) có cue nối tiếp, xếp cue theo `frame` của `after` (cue nối tiếp dùng chỗ cũ của nó), đi một lượt từ đầu; cue neo của cue nối tiếp lấy từ thứ tự đó; nhận biết cue neo bị xóa và cue tự dời bằng cách so với `before`.
- [ ] **Step 5: Kiểm giao diện.** Expected: qua hết.
- [ ] **Step 6: Commit** `feat(cues): cue nối tiếp theo cue liền trước cùng loại`

### Task 3: Lõi xuất file âm thanh có LTC

**Người làm:** Worker 0. **Files:**
- Create: `crates/engine/src/export.rs`; Modify: `crates/engine/src/lib.rs`, `crates/engine/Cargo.toml` (`hound` thành phụ thuộc thường)
- Create: `app/src-tauri/src/export.rs`; Modify: `app/src-tauri/src/lib.rs` (đăng ký lệnh)

**Interfaces:**
- Consumes: `EngineTrack` và `track_spec` sẵn có trong `app/src-tauri/src/audio.rs`; `render_ltc`, `dbfs_to_amplitude` của `timecode::ltc`; `cuebo_media::decode`.
- Produces (Rust), trong `cuebo_engine::export`, chạy được khi không có tính năng `cpal`:
  - `pub enum ExportLayout { LtcOnly, LtcLeft, LtcRight }`
  - `pub struct ExportJob { pub media_path: PathBuf, pub pre_roll_samples: u64, pub frame_rate: FrameRate, pub offset_frames: u64, pub layout: ExportLayout, pub ltc_level_dbfs: f32, pub out_path: PathBuf }`
  - `pub struct ExportDone { pub sample_rate: u32, pub samples: u64 }`
  - `pub enum ExportError { Cancelled, Media(MediaError), Io(String) }`
  - `pub fn export_audio(job: &ExportJob, cancel: &AtomicBool, progress: &mut dyn FnMut(f64)) -> Result<ExportDone, ExportError>`
  - Lệnh Tauri theo hợp đồng; mã lỗi đổi từ `ExportError` theo cách `media_analyze` đang làm.

- [ ] **Step 1: Viết test hỏng trong `crates/engine/src/export.rs`**, dùng file trong `fixtures/audio/` và file tạo bằng `hound` trong thư mục tạm:
  - `ltc_only_decodes_frame_by_frame`: track 48 kHz, 30 khung, offset 01:00:00:00, pre-roll 2 s. Giải mã lại bằng `LtcDecoder`: khung đầu 00:59:58:00, các khung liên tiếp không sót, khung cuối là khung chứa mẫu cuối của nhạc.
  - `ltc_matches_the_engine_sample_for_sample`: so với `render_ltc` gọi trực tiếp cho cùng track, sai lệch mỗi mẫu không quá 1 LSB của 24 bit.
  - `left_and_right_put_ltc_on_the_named_side` và `music_is_the_mono_mix`: kênh nhạc khớp `(l + r) / 2` của bản giải mã tới 1 LSB; trong pre-roll kênh nhạc bằng 0.
  - `pre_roll_wraps_past_midnight`: offset 00:00:05:00, pre-roll 10 s, khung đầu 23:59:55:00.
  - `the_file_keeps_its_own_sample_rate` với 44 100 và 96 000 Hz; `a_mono_file_exports`.
  - `cancel_leaves_no_file`: hủy ở lần báo tiến độ đầu tiên, thư mục đích không còn file nào.
  - `an_unwritable_folder_is_an_io_error`, `a_missing_file_is_not_found`.
  - `progress_ends_at_one`: tiến độ tăng dần, lần cuối đúng 1.
  - `memory_does_not_grow_with_length`: track 60 phút tạo bằng nguồn sinh mẫu (không ghi đĩa trước); bộ đệm lớn nhất của hàm không quá vài khúc giải mã (đo bằng cấp phát đếm được hoặc bằng kích thước các bộ đệm của hàm).
- [ ] **Step 2: Chạy và thấy hỏng.** Run: `cargo test -p cuebo-engine --release --no-default-features export`. Expected: FAIL.
- [ ] **Step 3: Làm cho test qua.** Giải mã bằng `cuebo_media::decode`, ghi bằng `hound` (`SampleFormat::Int`, 24 bit) vào `tempfile::NamedTempFile` trong thư mục đích, `persist` khi xong. Tiến độ tính theo số mẫu của file khi biết trước, không thì theo vị trí đã giải mã trên độ dài trong `EngineTrack.frames`.
- [ ] **Step 4: Lệnh Tauri** `audio_export`/`audio_export_cancel` chạy trên luồng riêng (`spawn_blocking`), lần xuất thứ hai trong khi lần trước chưa xong trả `busy`. Test trong `app/src-tauri/src/export.rs`: `a_second_export_is_busy`, `cancel_reaches_the_running_export`.
- [ ] **Step 5: Kiểm Rust.** Expected: qua hết.
- [ ] **Step 6: Commit** `feat(engine): xuất file âm thanh có LTC`

### Task 4: Cột TRIGGER và TRIGDELAY trong bảng cue

**Người làm:** Kiro, sau khi Task 2 đã gộp vào nhánh của Kiro. **Files:**
- Modify: `app/src/backend/port.ts` (`CueColumn`, `SizedColumn`), `app/src-tauri/src/settings.rs`, `app/src/cues/session.ts` (`CueCell` thêm `"trigger"`, `"trigDelay"`), `app/src/cues/cells.ts`, `app/src/panels/CueList.tsx`, `app/src/panels/SettingsDialog.tsx`, `app/src/i18n/en.json`, `app/src/i18n/vi.json`, test đi kèm

**Interfaces:**
- Consumes: store `setCueTrigger`, `setCueTriggerDelay`, `followerGap` (Task 2).

- [ ] **Step 1: Test hỏng ở `settings.rs`:** `plan5_settings_gain_a_hidden_trigger_column` (mở `fixtures/settings-plan5.json`: bốn cột, ba cột cũ đúng thứ tự và trạng thái cũ, `trigger` ở cuối và tắt; `columnWidths` cũ còn nguyên); `columns_always_hold_each_column_once` thay cho test ba cột hiện có; `trigDelay` là khóa độ rộng hợp lệ.
- [ ] **Step 2: Test hỏng ở giao diện:** `trigger_cell_offers_tc_with_and_after` (ô TRIGGER là ô chọn ba giá trị TC, F/O With, F/O After); `trigdelay_accepts_seconds` (`1.5` ghi 1,5; `-1`, `3601`, `abc` báo lỗi và không ghi; rỗng là 0); `trigdelay_is_blank_and_skipped_for_tc_cues` (Tab nhảy qua); `first_cue_offers_only_tc`; `show_mode_blocks_both_cells`.
- [ ] **Step 3: Chạy và thấy hỏng.** Run: kiểm giao diện, rồi `cargo test -p cuebo --release settings` khi đủ bộ nhớ. Expected: FAIL.
- [ ] **Step 4: Làm cho test qua.** Một công tắc "Trigger / TrigDelay" trong cài đặt bật cả hai ô. Ô TRIGDELAY hiện số giây tới 0,1 s.
- [ ] **Step 5: Kiểm giao diện và kiểm Rust.** Expected: qua hết.
- [ ] **Step 6: Commit** `feat(cues): cột TRIGGER và TRIGDELAY`

### Task 5: Cue nối tiếp trên timeline

**Người làm:** Kiro. **Files:** `app/src/timeline/**` và test đi kèm.

- [ ] **Step 1: Test hỏng:** `a_follower_shows_a_link_to_its_anchor` (cue nối tiếp có dấu nối tới cue neo, cùng màu loại cue); `dragging_a_follower_keeps_it_following` (sau khi kéo, `trigger.delaySeconds` theo chỗ mới).
- [ ] **Step 2: Chạy và thấy hỏng.** Expected: FAIL.
- [ ] **Step 3: Làm cho test qua.** Không tính lại vị trí trong timeline: chỉ đọc `frame` và `trigger`.
- [ ] **Step 4: Kiểm giao diện.** Expected: qua hết.
- [ ] **Step 5: Commit** `feat(timeline): hiện cue nối tiếp`

### Task 6: Hộp Export Audio File

**Người làm:** Kiro, làm trước Task 4. **Files:**
- Modify: `app/src/backend/port.ts` (hợp đồng xuất âm thanh), `app/src/backend/tauri.ts`, `app/src/backend/memory.ts`, `app/src/panels/ProjectMenu.tsx`
- Create: `app/src/panels/AudioExportDialog.tsx` và test; Modify: `app/src/i18n/en.json`, `app/src/i18n/vi.json`

- [ ] **Step 1: Test hỏng:**
  - `menu_has_export_audio_file_with_three_choices` (LTC only…, LTC left…, LTC right…).
  - `the_save_dialog_suggests_a_name`: `<tên track> LTC.wav`, `<tên track> LTC left.wav`, `<tên track> LTC right.wav`, tên qua `safeFileName`.
  - `progress_and_cancel`: thanh tiến độ, Cancel gọi `cancelAudioExport`, khi bị hủy không báo lỗi.
  - `a_track_without_playable_music_cannot_export` (mục menu tắt, có dòng lý do).
  - `errors_show_a_line` cho `io`, `notFound`, `busy`.
  - `export_works_in_show_mode`.
  - `tauri_backend_passes_a_channel` trong `tauri.test.ts`.
- [ ] **Step 2: Chạy và thấy hỏng.** Expected: FAIL.
- [ ] **Step 3: Làm cho test qua.** `track` của yêu cầu lấy từ `useTrackTiming` trong `app/src/transport/hooks.ts` (thêm `export`, không sửa gì khác ở file đó), không chép lại cách tính.
- [ ] **Step 4: Kiểm giao diện.** Expected: qua hết.
- [ ] **Step 5: Commit** `feat(app): hộp Export Audio File`

### Task 7: Xuất marker cho Reaper

**Người làm:** Worker 1, sau Task 2. **Files:**
- Create: `app/src/exchange/reaper.ts`, `app/src/exchange/reaper.test.ts`, `fixtures/tables/reaper-markers.csv`
- Modify: `app/src/panels/ExportDialog.tsx` và test, `app/src/i18n/en.json`, `app/src/i18n/vi.json` (khóa `export.reaper.*`)

**Interfaces:**
- Produces: `reaperRows(doc: ProjectDocument, cues: readonly Cue[]): string[][]` (dòng đầu là tiêu đề nếu bố cục ở Step 1 có tiêu đề). Ghi file qua `table_write` như CSV hiện có.

- [ ] **Step 1: Tra bố cục CSV marker mà Reaper bản gốc (không cần SWS) nhập được** từ tài liệu chính thức của Reaper (User Guide, mục Region/Marker Manager). Ghi vào đầu `reaper.test.ts` một dòng nguồn (tên tài liệu, phiên bản, mục). Chỉ đọc tài liệu công khai của Reaper; không đăng ký, không tải phần mềm. Không tìm được nguồn chính thức thì dừng và báo điều phối.
- [ ] **Step 2: Test hỏng:** `rows_match_the_reaper_layout` (so với `fixtures/tables/reaper-markers.csv`, viết tay theo nguồn ở Step 1); `times_include_the_track_offset`; `names_join_number_and_label` (`"12 Intro"`, chỉ nhãn khi không có số, chỉ số khi không có nhãn); `commas_and_quotes_are_escaped`; `follower_times_are_resolved`.
- [ ] **Step 3: Chạy và thấy hỏng.** Expected: FAIL.
- [ ] **Step 4: Làm cho test qua và thêm lựa chọn "Reaper markers (CSV)" vào hộp Export.** Lựa chọn loại cue, track, một file mỗi track giữ như CSV.
- [ ] **Step 5: Kiểm giao diện.** Expected: qua hết.
- [ ] **Step 6: Commit** `feat(exchange): xuất marker cho Reaper`

### Task 8: Bốn lỗi nhỏ quanh chỗ chuyển track

**Người làm:** Worker 0, sau Task 3. **Files:** `app/src/transport/{engine.ts,hooks.ts}` và test, `crates/engine/**`, `app/src-tauri/src/audio.rs` nếu cần.

Các lỗi (sổ ghi của kế hoạch 6, lượt rà job 36):
- m4: sửa offset hoặc frame rate của track kế vài chục ms trước chỗ chuyển thì lõi phát track đó với thông số cũ, timecode sai tới lần nạp sau.
- m3: xóa track kế đúng lúc lõi chuyển sang nó thì giao diện chọn một id không còn, nhạc dừng.
- m2: chưa có test phía hook cho "không đi theo track người dùng đã rời".
- m1: hằng số 4 (số lời hẹn giữ lại) viết hai lần ở `engine.ts` và `hooks.ts`.

- [ ] **Step 1: Test hỏng:** `a_late_timing_edit_reaches_the_track_after_the_switch` (sau chỗ chuyển, timecode theo thông số mới nhất giao diện gửi cho track đó, chậm nhất từ khung kế tiếp sau khi lệnh tới lõi; nhạc không dừng, không phát lại từ đầu); `deleting_the_next_track_at_the_switch_keeps_playing_or_stops_cleanly` (chọn một hành vi, ghi lý do trong báo cáo; giao diện không bao giờ chọn id không có); `the_hook_does_not_follow_a_track_the_user_left`.
- [ ] **Step 2: Chạy và thấy hỏng.** Expected: FAIL.
- [ ] **Step 3: Sửa, gom hằng số 4 về một chỗ.** Nếu phải đổi hợp đồng `transport_set_next` thì báo điều phối trước.
- [ ] **Step 4: Kiểm giao diện và kiểm Rust.** Expected: qua hết.
- [ ] **Step 5: Commit** `fix(transport): thông số track kế sửa sát chỗ chuyển vẫn tới lõi`

### Task 9: Tài liệu

**Người làm:** Kiro, sau khi điều phối gộp cả ba nhánh vào `feat/phase2a` và gộp lại vào `feat/phase2a-ui`.

- [ ] **Step 1:** `docs/user-guide.md` và bản tiếng Việt: cue nối tiếp, Export Audio File, Reaper markers (cách nhập trong Reaper theo nguồn của Task 7, và đặt project start timecode bằng offset của track).
- [ ] **Step 2:** `docs/known-differences.md` mục "Assumed defaults": các hành vi tự chọn trong Global Constraints, và việc xuất âm thanh chỉ có ba lựa chọn, WAV 24 bit, tần số của file.
- [ ] **Step 3:** `CHANGELOG.md` mục "Unreleased".
- [ ] **Step 4: Kiểm giao diện.** Expected: qua hết.
- [ ] **Step 5: Commit** `docs: cue nối tiếp, xuất âm thanh có LTC, marker Reaper`

### Task 10: Ghép, kiểm trên bản dựng, rà cả nhánh

**Người làm:** điều phối ghép; Worker 0 đo; Worker 1 rà.

- [ ] **Step 1:** Điều phối gộp ba nhánh vào `feat/phase2a`, chạy đủ sáu lệnh. Expected: qua hết.
- [ ] **Step 2 (Worker 0, trên bản dựng Linux và bộ đo ở `~/private/cuebo-kiro/linux-check/`):**
  1. Xuất ba kiểu cho một track 60 phút có pre-roll 10 s, offset 01:00:00:00; giải mã bằng `tc-tools/ltc_wav.py`: không khung hỏng, khung đầu 00:59:50:00, khung cuối đúng. Ghi thời gian xuất và bộ nhớ lớn nhất.
  2. Xuất trong lúc đang phát track 60 phút ra sink null: số lần hụt đầu ra không hơn lúc chỉ phát.
  3. Cancel ở khoảng 50 %: không còn file.
  4. Đo như kế hoạch 6 mục 8 với tài liệu 10 000 cue, 1 000 cue nối tiếp: gõ ô, kéo cue, xóa, undo không chậm quá 1,2 lần so với `main` trước kế hoạch này.
  5. Mở `fixtures/project-v2.cuebo`, thêm cue nối tiếp, lưu, mở lại: còn nguyên.
- [ ] **Step 3 (Worker 1):** rà cả nhánh một lượt, theo Review Focus. Critical và Important sửa ngay (mỗi lỗi một test hỏng trước); Minor ghi sổ.
- [ ] **Step 4:** Điều phối kiểm tác giả, ký tên, không dòng ghi công AI, rồi gộp vào `main` và đẩy.
