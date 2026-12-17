# Kế hoạch 14: vòng lặp A–B và chỉnh cue nhanh

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Tập một đoạn nhạc bằng vòng lặp A–B (nhảy đúng mẫu, timecode nhảy theo), và chỉnh cue nhanh hơn: gõ TIME, chọn bằng kéo khung, phím Go to End, lệnh OSC cho vòng lặp.

**Architecture:** Lõi giữ vùng lặp (mẫu A, mẫu B) và tự nhảy về A trong callback âm thanh khi vị trí tới B, như một lần tua (generation mới), nên LTC, MTC, Art-Net và OSC ra đi theo mà không cần biết về vòng lặp. Vỏ đổi giây sang mẫu và nhận OSC `/cuebo/abloop`. Trang giữ A và B theo từng track trong phiên làm việc (không lưu vào file), vẽ vùng lặp trên thước, khoá vòng lặp trong Show Mode và khi Chase.

**Tech Stack:** Rust (`cuebo-engine`, vỏ Tauri 2), React 19 + Zustand, Vitest, i18next.

**Spec / đầu vào:** `cuebo-kiro/plan14-input.md` (14 câu, chủ dự án 17/12: "Approve as proposed"); CuePoints playback, keyboard-shortcuts, osc, cues (đọc lại 17/12).

## Global Constraints

- Vòng lặp chỉ sống trong phiên làm việc, mỗi track một vùng; **không** lưu vào file dự án, lược đồ vẫn v6 (sau kế hoạch 13) / v5 trên main.
- Nhảy từ B về A đúng mẫu, không fade, không hụt hay lặp mẫu ngoài chính vùng lặp. Có thể có tiếng click như khi tua.
- LTC, MTC, Art-Net nhảy về A cùng nhạc (một lần lặp = một lần nhảy timecode). OSC của cue trong vùng gửi lại mỗi vòng (theo luật tua lùi có sẵn).
- Show Mode: tắt vòng lặp khi bật Show Mode, khoá các phím và nút lặp, OSC `/cuebo/abloop` bị bỏ qua.
- Chase đang chạy: vòng lặp không chạy, nút lặp mờ; thoát Chase thì vòng lặp vẫn tắt (người dùng bật lại).
- Vùng ngắn nhất 1 khung hình của track. B trước A thì đổi chỗ. B kẹp về trước cuối track, nên không bao giờ tới hành vi hết track khi lặp bật.
- Phím (gán lại được trong Settings › Shortcuts): `[` đặt A, `]` đặt B tại vị trí phát, `\` bật/tắt lặp; `.` Go to End (đối xứng với `,` Go to Start). `Cmd/Ctrl+L` để dành cho Media Line-up của CuePoints, không dùng.
- OSC vào (theo CuePoints `/cuepoints/abloop`): `/cuebo/abloop` không tham số = bật/tắt; `/cuebo/abloop i` 0/1 = đặt; `/cuebo/abloop/set f f` = đặt A và B (giây, theo track đang nạp) và bật. Không có OSC phản hồi trạng thái ở kế hoạch này.
- Gõ TIME: ô TIME nhận timecode đã cộng offset; cue nối tiếp (trigger khác TC) không gõ được; mỗi lần sửa một bước undo.
- Kéo khung: kéo trên vùng trống của waveform để chọn các cue trong khung; Shift cộng thêm. Kéo trên ghim vẫn là dời cue.
- Chữ giao diện en và vi. Comment ít, tiếng Anh, chỉ lý do.

## Review Focus

1. **Lặp khi đang đổi track (PlayNext / Advance):** vùng lặp là của track; track kế không lặp. Owner: T1.
2. **B nằm sau cuối track, hoặc track đổi độ dài sau relink:** kẹp, không treo, không hết track. Owner: T1 + T3.
3. **Tua ra ngoài vùng khi lặp bật:** tua trước A thì phát tới B rồi về A; tua sau B thì không lặp (phát tiếp tới hết, như CuePoints không nói khác) — Owner: T1, test.
4. **Nhảy timecode mỗi vòng:** máy nhận LTC thấy một lần nhảy sạch ở mép khung, không khung rác. Owner: T1.
5. **Show Mode bật giữa lúc đang lặp:** vòng tắt ngay, nhạc phát tiếp tuyến tính. Owner: T3.

---

## Chia việc và nhánh

| Task | Người làm | Phụ thuộc | Nhánh |
|---|---|---|---|
| T0 Gõ TIME | Kiro (việc 90, đang làm) | — | `feat/cue-time` |
| T1 Lõi vòng lặp | W0 | — | `feat/loop-engine` |
| T2 Vỏ và OSC `abloop` | W1 | T1 (hợp đồng) | `feat/loop-shell` |
| T3 Giao diện vòng lặp, phím, Go to End | Kiro | T1, T2 (hợp đồng) | `feat/loop-ui` |
| T4 Kéo khung chọn cue | Kiro | — | `feat/marquee` |
| T5 Docs | Kiro | T0–T4 | `feat/loop-docs` |

Nhánh tích hợp `feat/loop` (worktree `cuebo-kiro/p14-int`), cắt từ main ad424a1. Kế hoạch 13 chưa vào main; khi nó vào thì gộp main vào `feat/loop`.

## Hợp đồng chung

```rust
// crates/engine
pub struct LoopRange { pub track_id: String, pub start_sample: u64, pub end_sample: u64 } // engine rate
impl Engine { pub fn set_loop(&self, range: Option<LoopRange>); }
// TransportState thêm:
pub loop_range: Option<(u64, u64)>, // đang có hiệu lực cho track đang phát
```

```ts
// app/src/backend/port.ts
interface LoopRange { trackId: string; startSeconds: number; endSeconds: number }
// Backend
setLoop(range: LoopRange | null): Promise<void>;
// EngineTransportState thêm
loop: { startSeconds: number; endSeconds: number } | null;
```

Lệnh Tauri mới: `engine_set_loop(range | null)` (khai trong `build.rs` `COMMANDS` và `capabilities/default.json` nếu kế hoạch 13 đã vào nhánh; nếu chưa thì chỉ `generate_handler!`). Sự kiện OSC vào `/cuebo/abloop…` đi qua đường lệnh OSC có sẵn sang trang (trang quyết Show Mode, Chase), như các lệnh transport.

---

### Task 0: Gõ TIME (Kiro, việc 90)

Xem `cuebo-kiro/job90-brief.md`.

### Task 1: Lõi vòng lặp (W0)

**Files:** `crates/engine/src/{engine,core}.rs` (hoặc nơi vòng phát đang tính vị trí), `crates/engine/tests/loop.rs` (mới).

**Interfaces:** Produces `LoopRange`, `Engine::set_loop`, `TransportState.loop_range`.

- [ ] Test trước:
  - `a_loop_wraps_from_b_to_a_on_the_sample`: phát qua B ba lần; dòng mẫu ra = A..B lặp lại đúng, không mẫu thừa hay thiếu;
  - `each_wrap_is_a_new_generation`: mỗi lần về A là một generation mới; LTC (giải mã) nhảy sạch ở mép khung, không khung lạ;
  - `a_loop_on_another_track_does_nothing`; `the_next_track_does_not_loop` (PlayNext/Advance);
  - `b_after_the_end_is_held_before_the_end`; `a_range_shorter_than_a_frame_is_refused` (hoặc kéo dài tới 1 khung — chọn một, ghi ruling);
  - `seeking_before_a_plays_to_b_then_wraps`; `seeking_after_b_plays_on`;
  - `no_loop_while_chasing`: đang chase thì `set_loop` không có hiệu lực và `loop_range` là None;
  - `no_alloc`: đường lặp trong callback không cấp phát.
- [ ] Không đổi hành vi khi không có vòng lặp (các test hiện có giữ nguyên).
- [ ] Sáu kiểm tra; commit `feat(engine): vòng lặp A–B nhảy đúng mẫu`.

### Task 2: Vỏ và OSC `abloop` (W1)

**Files:** `app/src-tauri/src/{audio,commands,lib}.rs`, phần OSC vào (`osc_in.rs` hay tương đương), `app/src/backend/{port,tauri,memory}.ts`.

- [ ] `engine_set_loop`: giây → mẫu theo rate của lõi; kiểm hữu hạn, ≥ 0; `trackId` phải là track đang có trong lõi, không thì `invalid`.
- [ ] Payload transport có `loop` (giây) hoặc null.
- [ ] OSC vào: `/cuebo/abloop` (toggle), `/cuebo/abloop i` (0/1), `/cuebo/abloop/set f f`. Đi sang trang như các lệnh khác; tham số sai thì bỏ qua như luật OSC hiện có.
- [ ] Backend bộ nhớ: `setLoop` giả lập đủ để test giao diện (vị trí tới B thì về A).
- [ ] Test: khứ hồi lệnh; giây âm/NaN bị từ chối; OSC ba dạng ra đúng lệnh trang; tham số sai bị bỏ qua.
- [ ] Sáu kiểm tra; commit `feat(shell): lệnh vòng lặp và OSC abloop`.

### Task 3: Giao diện vòng lặp, phím, Go to End (Kiro)

**Files:** `app/src/transport/*`, `app/src/timeline/*` (thước), `app/src/shortcuts/*`, `app/src/panels/TransportBar.tsx` (hoặc nơi có nút transport), `app/src/osc/*` (nhận lệnh `abloop`), i18n.

- [ ] Store phiên: `loopFor(trackId) → { a, b, on }`, không vào document, không vào undo.
- [ ] Phím `[` `]` `\` `.` là slot gán lại được, có trong Settings › Shortcuts; `.` = Go to End.
- [ ] Thước vẽ vùng A–B (màu nhạt, hai mép kéo được để chỉnh), nút lặp ở thanh transport (có `aria-pressed`).
- [ ] Bật lặp → `backend.setLoop`; đổi track → gửi vùng của track mới (hoặc null).
- [ ] Show Mode: bật Show Mode thì tắt lặp; phím, nút, kéo mép, OSC đều bị bỏ qua.
- [ ] Chase: nút mờ, phím bỏ qua.
- [ ] OSC `abloop` từ vỏ: toggle / đặt / set A B, theo các luật trên.
- [ ] Test: đặt A, B bằng phím; B trước A đổi chỗ; vùng < 1 khung bị kéo tới 1 khung; Show Mode tắt và khoá; Chase khoá; đổi track gửi đúng vùng; `.` nhảy tới cuối; OSC ba dạng.
- [ ] check, test, build; commit `feat(transport): vòng lặp A–B và phím Go to End`.

### Task 4: Kéo khung chọn cue (Kiro)

**Files:** `app/src/timeline/*` (waveform, chọn), `app/src/document/selection*` (nếu có).

- [ ] Kéo trên vùng trống của waveform vẽ khung; thả thì chọn các cue có ghim trong khung (theo trục thời gian; ở Timeline Breakdown thì theo cả hàng loại).
- [ ] Shift khi kéo: cộng vào vùng chọn hiện có. Kéo trên ghim: dời cue như cũ. Kéo dưới ngưỡng vài pixel là một cú nhấp (đặt playhead như cũ).
- [ ] Show Mode: chọn vẫn được (chỉ là chọn), sửa vẫn bị khoá như cũ.
- [ ] Test: khung chọn đúng cue; Shift cộng thêm; nhấp không vẽ khung; kéo ghim vẫn dời.
- [ ] check, test, build; commit `feat(timeline): chọn cue bằng kéo khung`.

### Task 5: Docs (Kiro)

- [ ] user-guide en/vi: vòng lặp A–B (phím, nút, thước, Show Mode, Chase, timecode nhảy theo), Go to End, gõ TIME, kéo khung; bảng phím tắt.
- [ ] OSC: `/cuebo/abloop…` trong bảng lệnh vào.
- [ ] `known-differences`: bỏ "No A–B loop", "cannot type TIME", "no marquee" nếu có; thêm "không có OSC phản hồi trạng thái lặp", "Loopback to Start Point on Pause (phím R của CuePoints) chưa có".
- [ ] roadmap, CHANGELOG, parity.

### Lượt cuối

Mỗi task được rà riêng, nên lượt rà toàn nhánh cuối chỉ một lượt. Sáu kiểm tra trên `feat/loop`.
