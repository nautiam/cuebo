# Kế hoạch 8: xuất cue sang ChamSys MagicQ

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Hộp Export Cues có thêm định dạng "ChamSys MagicQ (CSV)". MagicQ nhập file này qua Cue Stack › View TC › Import TC Timings › Make Cues, và mỗi cue chạy đúng ở timecode Cuebo phát.

**Architecture:** Thêm một hàm thuần `chamsysRows` trong `app/src/exchange/chamsys.ts`, cùng kiểu với `reaperRows`. `exportFiles` chọn hàm theo định dạng. ExportDialog thêm một lựa chọn định dạng và một dòng hướng dẫn. Không đụng Rust: file vẫn ghi qua `writeTable` như CSV, với `bom: false`.

**Tech Stack:** TypeScript, React 19, Vitest, i18next.

**Spec:** `docs/superpowers/specs/2026-12-15-cue-timecode-app-design.md`, mục 9 (giai đoạn 2) và mục 12.1. Chủ dự án chọn ChamSys trước grandMA3 (17/12) vì MagicQ có bản Linux để thử trên máy phát triển. Định dạng file lấy từ phép đo trên MagicQ 1.9.8.3 Linux, Demo Mode (`~/private/cuebo-kiro/chamsys-measure-report.md`).

## Global Constraints

- Bố cục file, chốt theo phép đo:
  - Dòng đầu là tiêu đề `Timecode,Name,Comment,Options`. MagicQ luôn bỏ dòng đầu, nên dòng này phải có, và không được bắt đầu bằng `#`, vì `#` bật chế độ Reaper.
  - Mỗi cue một dòng: `hh:mm:ss.cc,<name>,<comment>,` với ô Options để trống.
- Giờ dạng `hh:mm:ss.cc`, giờ hai chữ số, đúng hai chữ số sau dấu chấm. MagicQ đọc hai chữ số đó như số nguyên phần trăm giây, nên `.500` sai thêm 5 s.
- Giờ là timecode MagicQ sẽ nhận: timecode của cue sau khi cộng offset của track, như cột Time của file CSV. HH:MM:SS lấy nguyên từ nhãn timecode. Khung đổi sang phần trăm giây: `cc = floor(frames × 100 / nominalFps)`.
- Name là số cue, một dấu cách, rồi nhãn, như tên marker của Reaper; tối đa 15 byte UTF-8, cắt ở ranh giới ký tự hiển thị, không bao giờ để lại nửa ký tự.
- Comment là tên đầy đủ, chưa cắt; nếu cue có ghi chú thì nối thêm ` / ` và ghi chú. Tối đa 159 byte UTF-8, cắt theo cùng quy tắc.
- Name và Comment: dấu `"` đổi thành `'`, xuống dòng đổi thành một dấu cách, và chuẩn hóa NFC trước khi đếm byte.
- Thứ tự dòng: giờ tăng dần, rồi thứ tự track, rồi thứ tự loại cue. MagicQ giữ nguyên thứ tự dòng trong file, và gắn `*` cho giờ đi lùi.
- File: UTF-8 không BOM, dấu phẩy phân cách. Tên file kết thúc bằng ` - MagicQ.csv`. Lựa chọn loại cue, track và "một file mỗi track" giữ như CSV.
- File Reaper giữ nguyên. Phép đo cho thấy MagicQ đọc sai giờ `m:ss.mmm`, nhưng chưa thử trên REAPER thật thì không đổi file Reaper.
- Chữ trên giao diện có đủ tiếng Anh và tiếng Việt. "ChamSys", "MagicQ", "Cue Stack", "View TC", "Import TC Timings", "Make Cues" giữ nguyên tiếng Anh, vì đó là chữ trên giao diện MagicQ.

## Review Focus

1. Cue có số và nhãn tiếng Việt dài hơn 15 byte: Name cắt ở ranh giới ký tự, không ra `�`, và Comment vẫn giữ tên đầy đủ.
2. Track 29,97 drop-frame và 23,976: HH:MM:SS theo nhãn timecode (không theo giây đồng hồ), phần trăm giây theo `nominalFps` (30 và 24).
3. Hai track trong một file có offset chồng nhau: dòng vẫn sắp theo giờ tăng dần, và không mất cue nào.
4. Cue ở 00:00:00:00 của track có offset 0, và track có offset làm giờ vượt 23:59:59 rồi quay vòng: giờ đúng theo `wrapFrame`.
5. Nhãn có dấu phẩy, dấu ngoặc kép và xuống dòng: file vẫn một dòng mỗi cue, dấu phẩy nằm trong ô có ngoặc, `"` thành `'`.

---

### Task 1: `chamsysRows`, bố cục file MagicQ

**Files:**
- Create: `app/src/exchange/chamsys.ts`
- Create: `app/src/exchange/chamsys.test.ts`
- Create: `fixtures/tables/chamsys-magicq.csv` (Step 6 tạo file này)
- Modify: `fixtures/tables/README.md` (thêm một dòng cho file mẫu)

**Interfaces:**
- Consumes: `Cue`, `ProjectDocument` (`backend/port`); `timecodeFromFrameNumber`, `wrapFrame`, `nominalFps` (`timecode/timecode`).
- Produces:
  - `export const CHAMSYS_HEADER = ["Timecode", "Name", "Comment", "Options"] as const;`
  - `export function magicqTime(frame: number, rate: FrameRate): string`: frame là vị trí đã cộng offset; hàm gọi `wrapFrame` bên trong.
  - `export function cutUtf8(text: string, maxBytes: number): string`
  - `export function chamsysRows(doc: ProjectDocument, cues: readonly Cue[]): string[][]`: tiêu đề, rồi một dòng 4 ô mỗi cue.

- [ ] **Step 1: Viết test hỏng** trong `chamsys.test.ts`. Dựng tài liệu bằng các hàm dựng sẵn mà `reaper.test.ts` đang dùng. Các test:
  - `magicq times are hundredths of a second`:
    - 25 fps: frame `20` → `"00:00:00.80"`;
    - 30 fps: frame `1` → `"00:00:00.03"`, frame `29` → `"00:00:00.96"`;
    - 24 fps: frame `23` → `"00:00:00.95"`;
    - 25 fps: frame `(3600 + 62) * 25 + 12` → `"01:01:02.48"`.
  - `drop frame and 23.976 use the timecode label`:
    - 29,97 DF: frame `17982` (nhãn `00:10:00;00`) → `"00:10:00.00"`;
    - 23,976: frame `24` → `"00:00:01.00"`.
  - `times wrap past a day`: 25 fps, frame `25 * 86400 + 5` → `"00:00:00.20"`.
  - `cutUtf8 never splits a character`:
    - `cutUtf8("12 Điệp khúc", 15)` → `"12 Điệp khú"`, đúng 15 byte, vì `ú` ở NFC dài 2 byte;
    - `cutUtf8("ABCDEFGHIJKLMNOP", 15)` → `"ABCDEFGHIJKLMNO"`;
    - `cutUtf8("ab👍🏽", 5)` → `"ab"`: không giữ một nửa cụm emoji;
    - chữ NFD `"é"` được chuẩn hóa NFC trước khi đếm.
  - `rows match the MagicQ layout`: một track 25 fps, offset `25 * 3600`, ba cue:
    - (0, "1", "Mở đầu", note "Đèn sáng dần") → `["01:00:00.00", "1 Mở đầu", "1 Mở đầu / Đèn sáng dần", ""]`;
    - (frame 126, "2", "Verse, khói") → giờ `"01:00:05.04"`;
    - (frame 1562, không số, "Say \"hi\"\nnow") → name `"Say 'hi' now"`.
    - Dòng 0 là `[...CHAMSYS_HEADER]`.
  - `rows sort by time across tracks`: hai track có offset chồng nhau, cue xen kẽ, ra đúng thứ tự giờ. Cùng giờ thì theo thứ tự track, rồi thứ tự loại.
  - `long names keep the full text in the comment`: cue "12" nhãn "Điệp khúc thứ hai" → name 15 byte, comment là tên đầy đủ.
  - `a comment is cut at 159 bytes`: ghi chú 300 chữ `"ạ"` (3 byte) → comment ≤ 159 byte, và kết thúc ở ranh giới ký tự.
  - `cues of a missing track are left out`, như `reaperRows`.
- [ ] **Step 2: Chạy** `pnpm --dir app test src/exchange/chamsys.test.ts`. Expected: FAIL, vì chưa có module.
- [ ] **Step 3: Viết `chamsys.ts`.**
  - Giờ: `timecodeFromFrameNumber(wrapFrame(frame, rate), rate)`, rồi `Math.floor(tc.frames * 100 / nominalFps(rate))`, đệm hai chữ số.
  - `cutUtf8`: `text.normalize("NFC")`, tách bằng `Intl.Segmenter` theo grapheme, cộng dồn `new TextEncoder().encode(seg).length`, và dừng trước cụm làm vượt `maxBytes`.
  - `chamsysRows`:
    - vị trí cue = `cue.frame + track.offsetFrames`;
    - tên = `[number, label]` bỏ phần trống, nối bằng dấu cách;
    - làm sạch `"` và xuống dòng trước khi cắt;
    - sắp như Global Constraints.
- [ ] **Step 4: Chạy lại test.** Expected: PASS.
- [ ] **Step 5: Chạy** `pnpm --dir app check`. Expected: exit 0.
- [ ] **Step 6: Tạo file mẫu** `fixtures/tables/chamsys-magicq.csv` từ tài liệu của test `rows match the MagicQ layout`.
  - Ghi đúng như `writeTable` sẽ ghi: dấu phẩy, ngoặc kép theo quy tắc CSV hiện có, LF, không BOM.
  - Thêm test `the fixture is what chamsysRows writes`: đọc file mẫu và so với kết quả của bộ ghi bảng mà `reaper.test.ts` hoặc `exportRows.test.ts` dùng để so file mẫu.
  - Thêm một dòng vào `fixtures/tables/README.md`: file này đã được nhập thử trên MagicQ 1.9.8.3 ở Task 3.
- [ ] **Step 7: Commit**

```bash
git add app/src/exchange/chamsys.ts app/src/exchange/chamsys.test.ts fixtures/tables/chamsys-magicq.csv fixtures/tables/README.md
git commit -s -m "feat(exchange): bố cục file cue cho ChamSys MagicQ"
```

### Task 2: Định dạng "ChamSys MagicQ (CSV)" trong hộp Export Cues, kèm tài liệu

**Files:**
- Modify: `app/src/exchange/exportRows.ts`:
  - `ExportOptions.format` thêm `"chamsys"`;
  - `exportFiles` dùng đuôi ` - MagicQ.csv` và `chamsysRows`.
- Modify: `app/src/exchange/exportRows.test.ts`
- Modify: `app/src/panels/ExportDialog.tsx`:
  - thêm lựa chọn `chamsys`;
  - `ENDINGS.chamsys = [".csv"]`, `ADDED.chamsys = ".csv"`;
  - gửi `{ bom: false }` như Reaper;
  - thêm dòng hướng dẫn.
- Modify: test của ExportDialog. Tìm file đang test lựa chọn Reaper và thêm vào cùng chỗ.
- Modify: `app/src/i18n/en.json`, `app/src/i18n/vi.json`
- Modify: `docs/user-guide.md`, `docs/vi/huong-dan-su-dung.md`, `docs/roadmap.md`, `docs/known-differences.md`, `docs/hardware-checklist.md`, `CHANGELOG.md`

**Interfaces:**
- Consumes: `chamsysRows`, `CHAMSYS_HEADER` (Task 1).
- Produces: `ExportOptions.format: "csv" | "tab" | "reaper" | "chamsys"`.

- [ ] **Step 1: Viết test hỏng.**
  - `exportRows.test.ts`, test `chamsys files end in MagicQ.csv and use chamsysRows`:
    - một file chung tên là `<dự án> - MagicQ.csv`;
    - mỗi track một file thì tên là `<dự án> - 01 <track> - MagicQ.csv`;
    - dòng đầu là `CHAMSYS_HEADER`.
  - Test của hộp:
    - chọn "ChamSys MagicQ (CSV)" thì hiện dòng hướng dẫn;
    - `writeTable` nhận `{ bom: false }`;
    - file được ghi có đuôi ` - MagicQ.csv`.
- [ ] **Step 2: Chạy** `pnpm --dir app test`. Expected: các test mới FAIL.
- [ ] **Step 3: Sửa code.**
  - i18n, khóa `export.chamsys.format` và `export.chamsys.hint`:
    - en: "ChamSys MagicQ (CSV)". Hint: "In MagicQ: Cue Stack › View TC › Import TC Timings › Make Cues. Set the Timecode Frame Type to the track's frame rate."
    - vi: "ChamSys MagicQ (CSV)". Hint: "Trong MagicQ: Cue Stack › View TC › Import TC Timings › Make Cues. Đặt Timecode Frame Type đúng frame rate của track."
- [ ] **Step 4: Chạy** `pnpm --dir app check` rồi `pnpm --dir app test`. Expected: exit 0, mọi test qua.
- [ ] **Step 5: Tài liệu.**
  - `user-guide.md`, mục "Exporting cues for ChamSys MagicQ" ngay sau mục Reaper, và mục tương ứng trong bản tiếng Việt. Nội dung:
    - cách nhập vào MagicQ;
    - mỗi lần nhập vào Cue Stack của playback đang chọn, nên mỗi loại cue nên xuất một file và nhập vào một playback riêng;
    - số cue nằm ở đầu tên, vì MagicQ tự đánh số 1, 2, 3;
    - tên cắt ở 15 byte, comment giữ tên đầy đủ và ghi chú;
    - giờ đã cộng offset, nên đặt Timecode Frame Type đúng frame rate;
    - file Reaper không dùng được cho MagicQ.
  - `roadmap.md`: ChamSys "Done in the code", chưa thử timecode sống.
  - `known-differences.md`, mục Assumed defaults:
    - bố cục lấy từ phép đo trên MagicQ 1.9.8.3 Demo Mode;
    - Frame Type khác EBU 25 chưa thử được;
    - chuyển khung sang phần trăm giây là suy luận, chưa thử với timecode thật.
  - `hardware-checklist.md`: thêm một mục MagicQ ở Unlocked Mode nhận Art-Net, MTC hoặc LTC từ Cuebo; cue chạy đúng khung ở 24, 25, 30 fps và 29,97 DF.
  - `CHANGELOG.md` (Unreleased): một khối "ChamSys MagicQ".
- [ ] **Step 6: Chạy** `pnpm --dir app check`, `pnpm --dir app test`, `pnpm --dir app build`. Expected: exit 0.
- [ ] **Step 7: Commit**: `git commit -s -m "feat(app): xuất cue sang ChamSys MagicQ"`.

### Task 3: Thử trên MagicQ và rà toàn nhánh

- [ ] **Step 1: Nhập thử file mẫu và một file do Cuebo xuất** vào MagicQ 1.9.8.3, bản portable ở `~/private/cuebo-kiro/magicq-1.9.8.3`, trên một Xvfb riêng.
  - File Cuebo xuất cần có một track 25 fps offset 01:00:00:00, nhãn tiếng Việt dài, nhãn có dấu phẩy, và cue ở 0.
  - Kiểm tra Cue Stack:
    - giờ, tên (không có `�`), comment;
    - Halt = Tc;
    - không có dấu `*`.
  - Chạy bằng Timecode Simulator qua hai cue liên tiếp.
  - Chụp ảnh và ghi lại.
- [ ] **Step 2: Rà toàn nhánh.** Đây là code thường, các task đã được rà riêng, nên chỉ cần một lượt cuối (CLAUDE.md, Review theo rủi ro). Xem Review Focus ở trên.
- [ ] **Step 3: Chạy sáu bước kiểm tra** trong CLAUDE.md trên kết quả gộp, rồi gộp vào `main` và đẩy lên.
