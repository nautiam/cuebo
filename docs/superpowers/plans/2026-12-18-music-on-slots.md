# Kế hoạch 20: nhạc trên thiết bị khe 2 và 3

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Khe 2 và 3 phát được nhạc của track, không chỉ LTC. Mỗi khe bật bằng công tắc "Phát nhạc" riêng. Khe 2/3 nghe đúng thứ khe 1 nghe, cùng lúc với khe 1, dù đồng hồ của thiết bị trôi so với khe 1. Khe 1 và mọi timecode không bao giờ bị khe 2/3 làm gián đoạn.

**Architecture (R1):**
- Lõi khe 1 rẽ tiếng đã trộn sang một `FollowTap` cho mỗi khe phát nhạc. Tiếng đó gồm nhạc chính và Media 2/3 của KH18, đã qua âm lượng, fade, đuôi dừng, vòng lặp.
  - Chỗ rẽ là ngay sau `render_playing`/`render_tail` (tức sau `mix_aux`), trước `mix`.
- Trên callback khe 2/3, `Follower` (KH20 T2) dựng lại đồng hồ khe 1 và resample bằng `rubato::Async`, để mẫu khe 1 được nghe đúng lúc.
- Khe phát nhạc trễ hơn khe 1 thì lõi khe 1 render sớm hơn một khoảng D, và ba làn `left`/`right`/`ltc` của khe 1 đi qua đường trễ D trước `mix`.
  - Mọi anchor trong `TimeMap` công bố ở `heard_at + D`, nên LTC, MTC, Art-Net, OSC, video, LTC khe 2/3 và chase cùng dời.
- **D chỉ đổi lúc không có gì kêu.**
  - D đầu tiên tính từ độ trễ các thiết bị báo, ở tick đầu tiên sau khi cả khe 1 lẫn khe đó đã chạy callback. D được chỉnh lại lúc dừng, theo độ dư (lead) đo được.
  - Đang phát, D không bao giờ đổi. Khe nào hụt dư thì vào `behind`: nhạc của khe đó fade ra, LTC vẫn chạy, và D nâng ở lần dừng kế.
- LTC trên khe 2/3 giữ nguyên đường trượt mẫu cũ. Chỉ nhạc được resample.

**Tech Stack:** Rust (`cuebo-engine`, vỏ Tauri 2), rubato 5 (đã là phụ thuộc của `cuebo-engine` từ T2), ringbuf 0.6, React 19, Vitest, i18next.

**Spec / đầu vào:**
- `cuebo-kiro/plan20-input.md`: đề xuất R1 và 8 câu. Chủ dự án duyệt theo mặc định ngày 17/12.
- `cuebo-kiro/plan20-research.md` (W1): khảo sát có dẫn file:dòng. Mục 3.1 là thiết kế R1.
- `cuebo-kiro/p20-follow-report.md` (W1): thiết kế và số đo của `Follower`.
- `cuebo-kiro/review-plan20-plan.md`: lượt rà bản nháp đầu (C1–C2, I1–I9, M1–M10). Kế hoạch này đã sửa theo đó, và theo lượt rà bản sửa (8 Important, 8 Minor).
- `.superpowers/sdd/plan20/orchestrator-notes.md`: các ruling đã có.
  - Async mặc định; PI trên sai số pha; ngưỡng nhảy 5 ms; 4 lệch của T4+T5.
  - Ruling D ngày 18/12 (mục "Luật của D" dưới đây).

## Global Constraints

- Không thêm crate mới. Không tải gì.
- **Khe 1 không đổi từng bit khi không khe nào phát nhạc:** D = 0, không tap thì đầu ra khe 1 y như trước. Khe 2/3 hụt hay `behind` không làm đổi một bit nào của đầu ra khe 1, cũng như của các anchor nó công bố.
- **Luồng âm thanh** (callback khe 1, khe 2/3): không cấp phát, không khoá, không đọc đĩa.
  - Tap và follower cũ không bao giờ bị drop ở đó.
  - Mỗi hàng trả `Box` về luồng điều khiển có luật chỗ trống: luồng điều khiển không bao giờ gửi đi quá số chỗ còn trống của hàng trả, và rút hàng mỗi tick.
- **Luật của D** (ruling cuối):
  - 0 ≤ D ≤ 500 ms (`MAX_OUTPUT_DELAY_MS`).
  - D chỉ đổi lúc **im**: transport dừng, hoặc pause mà đuôi fade đã hết và đường trễ đã cạn (D0 khung im kể từ khung có tiếng cuối). Lúc chase giữ transport chờ TC cũng tính là im.
    - Lõi công bố trong snapshot cờ `drained` (đường trễ đã cạn) và D đang áp. Luồng điều khiển chỉ gửi `OutputDelay` khi thấy `drained`.
    - Lõi giữ D mới làm "chờ áp", và chỉ áp ở callback đầu tiên mà đường trễ đã cạn.
    - Lệnh Play đến khi đang chờ áp: nếu đường đã cạn thì D áp trước rồi mới Play; nếu chưa cạn (Play ngay sau Pause) thì Play như thường với D cũ, và D vẫn chờ tới lần im sau. Không bao giờ xoá một đường chưa cạn.
    - Đổi D thì `generation + 1` và xoá đường trễ, không fade (lúc đó đã im).
    - Mọi thứ theo D (`chase.lead += ΔD`, `EngineStatus.output_delay_ms`, kẹp lead, settle) đọc **D lõi đã áp** từ snapshot, không đọc D vừa gửi.
  - Luồng điều khiển giữ D bằng nano giây. `OutputDelay { frames }` tính lại theo tốc độ khe 1 mỗi lần gửi, nên core mới khác tốc độ vẫn đúng thời lượng.
  - **Nhu cầu** (`need_k`) luôn là D tuyệt đối mà khe k cần, tính bằng khung khe 1, chưa cộng margin. `margin = 20 ms + một callback khe 1`.
  - **Nhu cầu đầu** của khe lấy từ độ trễ thiết bị báo (cpal: `playback − callback`). Độ trễ chỉ có trong callback, nên `device.rs` ghi nó vào `Health` (`note_latency`), và nhu cầu đầu được tính ở tick đầu tiên sau khi cả khe 1 lẫn khe k đã ghi:
    - `need_k = lat_k + block_k + 63 mẫu − lat_1 − delay_k`.
    - Nhu cầu đầu chỉ dùng cho khe chưa có nhu cầu đo: khe vừa bật nhạc, hoặc khe vừa đổi sang thiết bị khác. `install` mở lại khe trên cùng thiết bị (cả khe 1 lẫn khe k không đổi thiết bị) **giữ** nhu cầu đo, không quay về số báo.
    - Khe 1 đổi sang thiết bị khác: nhu cầu đo phụ thuộc `lat_1`, nên khi `Health::latency()` của khe 1 mới có, mỗi nhu cầu đo thành `need + (lat_1 cũ báo − lat_1 mới báo)`, lấy lớn hơn với `first_need` theo khe 1 mới.
    - Nhu cầu giữ bằng nano giây, như D.
  - **Nhu cầu đo** chỉ chỉnh lúc **dừng** (hoặc chase giữ), theo **độ dư nhỏ nhất đo trong ít nhất 1 s** của khe: `need_k = D − least_lead` (D đang áp; margin cộng một lần ở dưới, nên D lắng ở độ dư đúng bằng margin). Cửa sổ 1 s bắt đầu lại sau mỗi lần đổi D, trên đường mới.
  - `D = max(0, max_k need_k) + margin` trên các khe tính được.
    - Lúc dừng (hay chase giữ): gửi khi `|D' − D| > 5 ms`, nâng hay hạ.
    - Lúc pause đã cạn: chỉ **nâng**, khi `max_k need_k + margin > D` (cùng công thức D' lúc dừng) (khe `behind`, khe mở lúc pause, khe sau khi khe 1 đổi thiết bị). Không hạ.
  - Khe nhạc đang mở mà chưa đo được (chưa callback, hay khe 1 là đồng hồ im lặng) là "chưa biết": D không hạ vì nó. D chỉ về 0 khi không còn khe nào bật nhạc.
  - **Đang phát, D không đổi.**
    - Khe vào `behind` khi: độ dư nhỏ nhất dưới 3 ms ở **mọi** lần đọc `FollowStats` trong ít nhất 500 ms (tick là 10 ms, engine.rs:272); hoặc có lỗ thật (độ dư âm, follower bắt đầu lại vì ring chưa có mẫu); hoặc 3 lần bắt đầu lại trong 1 s do chính đồng hồ hay ring của khe đó. Một lần rung đơn lẻ không đủ. Lỗ do khe 1 xrun hay do `line` mới không tính, như `restarts`.
    - Nhạc của khe fade ra, LTC vẫn chạy. Follower vẫn chạy, bị tắt tiếng, nên độ dư vẫn được đo.
    - `behind` không tự tắt giữa lúc phát. Lần im kế, D nâng cho vừa (nếu ≤ 500 ms) và `behind` tắt; nhạc vào lại ở lần Play kế.
  - Khe cần D quá 500 ms thì `behind` và không được tính vào D. Các khe khác vẫn được tính.
  - **Bật nhạc giữa lúc phát** (hay khe mở giữa lúc phát): khe bắt đầu tắt tiếng ở trạng thái "chờ vào". Nếu độ dư ≥ 5 ms liền 1 s thì khe fade vào, một lần. Chưa vào sau 3 s thì khe `behind` tới lần im kế. Đã vào rồi thì chỉ còn luật `behind` ở trên. Vào với 5 ms dư (ngưỡng `behind` là 3 ms) là cố ý: lần dừng kế chỉnh lại cho đủ margin.
  - Khe nhạc cuối cùng đóng hay tắt giữa lúc phát: D giữ nguyên tới lúc im, rồi về 0.
  - Core khe 1 mới (đổi thiết bị, mở lại) nhận D hiện tại **lúc dựng**, trong closure `make` (engine.rs:2554), vì luồng đã chạy trước khi `install` gửi lệnh nào.
- **Chase** (D ở đây là D lõi đã áp):
  - lead bị kẹp ở `MAX_CHASE_LEAD + D`;
  - **chính thời gian settle** là `CHASE_SETTLE + D + lat_1`: `settled()` (engine.rs:1689) gác cả lần đo lead, việc kiểm resync (:3962) lẫn lần thử Play lại (:3934). Không chỉ lần đo lead đầu: sau mỗi seek resync, `report()` kẹp vị trí nghe ở `generation_start` (:4076-4088), nên settle ngắn hơn D + lat_1 thì chase seek mãi;
  - mỗi lần D lõi đổi thì `chase.lead += ΔD`.
- `hold()` (đổi thiết bị khe 1) gửi `Halt` nếu đang phát, rồi chờ cờ `drained` của snapshot **mỗi khi chưa cạn** (cả khi đã pause mà đường chưa cạn), tối đa `HALT_WAIT + D`. Chờ `playing()` thôi thì không đủ: status rời `Playing` ngay ở callback nhận `Halt` (engine.rs:2604-2609, :2521), trước khi fade ra tới dây.
- **Snapshot của link mới:** `Link::new` dựng `Shared` mới (engine.rs:665), mặc định D = 0 tới callback đầu. `Shared` được dựng sẵn với D mà core được dựng; luồng điều khiển so D bằng nano giây (đổi tốc độ không phải ΔD), và bỏ qua snapshot của link chưa có callback nào. Không thì `lead += ΔD` thấy −D rồi +D, kẹp lead làm mất lead đã học (chase gọi `reopen_chosen`, engine.rs:3941).
- **Mất khe 1** (theo KH22 tạm A: dừng khi mất, tự nối lại): trên đồng hồ im lặng, khe nhạc không có tap và không phát nhạc. LTC khe 2/3 như hôm nay. D giữ nguyên: khe chưa đo được là "chưa biết", không kéo D về 0. Core đồng hồ im lặng (`start_silent`) cũng dựng với D, để anchor và LTC khe 2/3 không nhảy lúc mất và lúc khe 1 về. Khe 1 về thì core mới nhận D lúc dựng, rồi tap.
- Một ô độ trễ mỗi khe (`delay_ms`, −250 đến 250 ms), dời cả nhạc lẫn LTC của khe đó (câu 3). Đổi ô này thì follower cũng dời.
- Công tắc nhạc mặc định tắt (câu 4). Tắt thì khe như hôm nay: chỉ kênh `Ltc` có tiếng, không tap, không tính vào D.
- `FollowMode::Async` cho mọi khe (câu 6). `Slip` chỉ còn trong mã và test.
- Khe trùng thiết bị khe 1 (`SameAsMusic`) vẫn như hôm nay: bảng kênh khe 1 lo, không follower, không tính vào D.
- Lược đồ cài đặt và trang đã xong ở T4+T5. Chỉ thêm:
  - trạng thái `EngineStatus.outputDelayMs`, `LtcSlotStatus.behind`;
  - một câu gợi ý ở Audio Settings: "Nhạc khe N chờ lần dừng kế (độ trễ chung +X ms)". Khoá i18n mới đi cùng T3.
- Xuất file (`export.rs`) không dùng `Core`, nên không đụng tới rẽ tiếng hay D.

## Review Focus

1. **Khe 1 nguyên vẹn.**
   - Không khe nào phát nhạc: khe 1 y từng bit.
   - Có tap mà D = 0: vẫn y từng bit.
   - Khe 2 hụt hay `behind` giữa lúc phát: đầu ra khe 1 và mọi anchor y từng bit so với lần chạy không có khe 2.
   Owner: T1, T3.
2. **Thời điểm nghe nhất quán qua mỗi lần đổi D lúc im:** `TimeMap` tại t bằng đúng thứ đang ra dây khe 1 lúc t, với mọi t, và LTC khe 2 bằng LTC khe 1. Owner: T1.
3. **Chase với D:**
   - settle (đo lead, kiểm resync, thử Play lại) là `CHASE_SETTLE + D + lat_1`;
   - `lead += ΔD` mỗi lần đổi D;
   - kẹp ở `MAX_CHASE_LEAD + D`;
   - chase đã khoá mà D đổi giữa hai lần chạy thì vẫn khoá, không seek mãi.
   Owner: T1.
4. **"Im" nghĩa là đường trễ đã cạn.**
   - Pause rồi đổi D ngay thì D0 cuối của nhạc và LTC vẫn ra đủ, có fade.
   - Pause rồi Play trước khi cạn, có D chờ áp: không cắt gì, D vẫn chờ.
   - `hold()` chờ cờ `drained`, tối đa `HALT_WAIT + D`.
   Owner: T1.
5. **Ring của tap đủ cho khe không quyết D:** khe nhanh có `delay_ms` dương nằm cạnh một khe chậm. Ring mark cũng đủ, kể cả callback khe 1 ở 64 khung (hay nhỏ hơn) và 192 kHz. Đếm mẫu bị bỏ, để "đi trước quá xa" không bị báo nhầm là `behind`. Owner: T1, T3.
6. **Follower chạy mọi callback,** trước mọi lối ra sớm của `write_ltc` (không feed, LTC gain 0, không kênh `Ltc`, ltc_out.rs:241-256), kể cả khi `behind`; và nhạc vẫn được ghi ra `Left`/`Right`/`Mono` trên các lối ra sớm đó. Owner: T3.
7. **`delay_ms` dời cả nhạc lẫn LTC của khe.** Owner: T3.
8. **Hàng trả `Box`:**
   - hai lệnh `Tap` trong một callback đều được trả về;
   - luật chỗ trống của hàng trả tap và hàng trả follower;
   - không drop trên luồng âm thanh.
   Owner: T1, T3.
9. **Đổi thiết bị và mất thiết bị:**
   - core khe 1 mới nhận D ngay;
   - mất khe 1 thì khe nhạc im, không phát theo đồng hồ im lặng;
   - khe 2 mất rồi về, thành `SameAsMusic`, hoặc đổi thiết bị qua `set_ltc_slots`: tap được gỡ khỏi khe 1, không còn ring nào bị ghi mà không ai đọc.
   Owner: T3.
10. **Mọi thứ lõi làm đều ra khe 2/3 đúng mẫu:** vòng lặp A–B, seek, PlayNext, đuôi fade khi Pause, Media 2/3 và `SlotMix`, hụt khối KH17. Owner: T1.
11. **CPU:** hai follower Async ở khối 64. Đo thêm ca khe 1 ở 192 kHz vào thiết bị 44,1 kHz. Owner: T3.

---

## Chia việc và nhánh

| Task | Người làm | Trạng thái | Nhánh / commit |
|---|---|---|---|
| T1 Rẽ tiếng khe 1, đường trễ D, luật D, chase với D | W0 | còn làm | trên `feat/music-slots` |
| T2 `FollowTap`, `Follower`, PI, rubato Async/Slip, số đo | W1 | **xong** | `feat/slot-follow` 14f86e6, đã gộp ở 9d6c9a5 |
| T3 Mở khe 2/3 đầy đủ trong engine, `behind`, trạng thái, vỏ | W0 | còn làm, sau T1 | trên `feat/music-slots` |
| T4 Cài đặt: `LtcSlotSetting.music`, `LtcSlot.music`, vỏ chuyển nguyên routes | W2 | **xong** | `feat/music-slots-ui` 0739211, đã gộp ở 54fc137 |
| T5 Audio Settings: công tắc, nhãn, Show Mode, hai dòng chừa sẵn | W2 | **xong** | như T4 |
| T6 Docs | Kiro | **xong**, kiểm lại khi gộp | `feat/music-slots-docs` ab50942 |

- Nhánh tích hợp `feat/music-slots` cắt từ `feat/aux-core` 6ad9fcd. Worktree `../cuebo-kiro/p20-int`, `CARGO_TARGET_DIR` riêng.
- Sửa KH18 T2 trên `feat/aux-core` gộp vào đây trước khi bắt đầu T1.
- `feat/music-slots-docs` gộp sau T3. Kiro sửa docs theo hành vi đã chốt, gồm các mục ở "Docs phải nói".
- Mỗi task: điều phối rà. Đã rà từng task nên rà toàn nhánh cuối **1 lượt** (CLAUDE.md, "Review theo rủi ro").

## Hợp đồng chung

```rust
// crates/engine/src/core.rs
pub const MAX_OUTPUT_DELAY_MS: u32 = 500;
pub const MAX_TAPS: usize = 2; // = MAX_LTC_SLOTS

pub enum Command {
    // … có sẵn …
    /// Slot `slot` (0 = khe 2, 1 = khe 3) gets a tap, or none; the one it had goes back.
    Tap { slot: usize, tap: Option<Box<FollowTap>> },
    /// Slot 1's own delay in frames; applied once the line is drained, never cutting one.
    OutputDelay { frames: usize },
}

// Snapshot (lõi công bố mỗi callback): `output_delay: usize` (D đang áp), `drained: bool`.
// `Core::new(.., output_delay: usize)`: D lúc dựng.

impl Core {
    /// As `render`, and writes the taps with when each block is heard.
    pub fn render_heard(&mut self, out: &mut [f32], heard_at: u64);
    /// The delay in effect for the content rendered next, and whether a new one waits.
    pub fn output_delay(&self) -> (usize, Option<usize>);
}

// Renderer::render: after each `apply`, a tap the command replaced goes straight onto the tap
// return queue, as tracks do; Core keeps one released tap per slot, never a single shared one.

// crates/engine/src/slot_follow.rs (thêm vào T2)
impl FollowTap {
    /// `line` changes when slot 1's heard time steps on purpose (a new D): the follower starts
    /// again on it without counting a restart.
    pub fn write(&mut self, left: &[f32], right: &[f32], first: i64, heard_at: u64, line: u64);
}
// Số khung bỏ vì ring đầy (follower đi trước quá xa, không phải behind) đếm ở một atomic riêng
// của tap (`Arc<AtomicU64>`), vì nó xảy ra trên luồng khe 1, không phải luồng khe 2/3.
// Ring mark cấp lúc `follow()` (luồng điều khiển): `ring_frames / 32 + 64` mark. Mark đã đẩy
// vào `HeapRb` không sửa được, nên `FollowTap` giữ một mark chờ: lần ghi nối tiếp (khung liền,
// `heard_at` lệch đường của mark chờ không quá `CLOCK_JUMP_NANOS`, cùng `line`) gộp vào nó; mark chờ được đẩy khi dài đủ 32 khung, hoặc khi
// có chỗ đứt hay `line` mới. Mỗi mark mang `heard_at` riêng, nên `Clock` vẫn thấy khe 1 trôi.
impl Follower {
    /// Slot 1's frames in the ring past the last one this callback needed. Negative when the
    /// ring does not have them yet; None before slot 1's clock is known.
    pub fn lead_frames(&self) -> Option<f64>;
    /// Starts after a hole, a jump or a break of its own clock or ring; not slot 1's, not a line.
    pub fn restarts(&self) -> u64;
    pub fn set_delay(&mut self, delay_nanos: i64); // a jump
    pub fn set_gain(&mut self, on: bool);          // a fade; the follower keeps tracking
}

pub(crate) enum Need {
    Off,        // khe không phát nhạc
    Unknown,    // khe nhạc chưa đo được: D không hạ vì nó
    Frames(f64), // D tuyệt đối khe cần, khung khe 1, chưa cộng margin
}
pub(crate) struct DelayPlan {
    pub frames: usize,
    pub behind: [bool; MAX_TAPS],
}
/// D for the slots that fit under MAX_OUTPUT_DELAY_MS; the others are behind.
pub(crate) fn plan_output_delay(
    current: usize,
    needs: &[Need; MAX_TAPS],
    margin: usize,
    max: usize,
) -> DelayPlan;
/// Same unit as `Need::Frames`.
pub(crate) fn first_need(lat_1: u64, lat_k: u64, block_k: usize, own_rate: u32, delay_ns: i64, rate: u32) -> f64;

// crates/engine/src/engine.rs
impl Health {
    pub fn note_latency(&self, nanos: u64, frames: usize);
    pub fn latency(&self) -> Option<(u64, usize)>; // None trước callback đầu
}
pub struct LtcSlotStatus { /* … */ pub behind: bool }
pub struct EngineStatus { /* … */ pub output_delay_ms: u32 }
```

- `heard_at` của khối khe 1 rẽ sang tap = `heard_at` callback + D đang có hiệu lực + `base` khung. Đây cũng là `at_nanos` của mọi anchor khe 1 công bố.
- `first` của tap là bộ đếm khung ra của khe 1. Nó chạy cả khi dừng, nên tap được ghi ở mọi callback, kể cả lúc im lặng.
- Ring của tap giữ `max(2 s, MAX_OUTPUT_DELAY + MAX_LTC_DELAY + lat_1 + 2 × khối lớn nhất)` ở tốc độ khe 1: 768 KB ở 48 kHz, khoảng 3 MB ở 192 kHz. Ghi bằng `push_slice`.
- `FollowStats` (một `Arc` toàn atomic cho mỗi khe), ghi từ callback khe 2/3:
  - độ dư nhỏ nhất kể từ lần đọc trước (luồng điều khiển đọc rồi đặt lại);
  - số lần bắt đầu lại;
  - có lỗ thật không;
  - có đang kêu không.
- Số mẫu tap bỏ: atomic riêng của tap, ghi từ callback khe 1 (xem trên).

---

### Task 1: Rẽ tiếng khe 1, đường trễ D và luật D

**Files:**
- Modify: `crates/engine/src/core.rs`.
  - `taps: [Option<Box<FollowTap>>; MAX_TAPS]` và tap đã thay, mỗi slot một chỗ.
  - Bộ đếm khung ra, `line` của D.
  - Ba làn trễ cấp lúc `Core::new` theo tốc độ.
  - D đang hiệu lực và D chờ áp, bộ đếm khung im kể từ khung có tiếng cuối; `drained` và D đang áp vào snapshot.
  - `Core::new` nhận D lúc dựng.
  - `Command::Tap`, `Command::OutputDelay`, `render_heard`.
  - `render(out)` giữ D đã đặt, chỉ không ghi tap.
- Modify: `crates/engine/src/engine.rs`.
  - `Renderer::render` gọi `render_heard`, công bố anchor ở `heard_at + D đang hiệu lực`, kể cả anchor của các lần quấn vòng.
  - Đẩy tap bị thay vào hàng trả ngay sau mỗi `apply`. Hàng trả mới dung lượng 8, có luật chỗ trống.
  - `Health::note_latency`, gọi từ `device.rs`.
  - Chase, theo D lõi đã áp đọc từ snapshot:
    - kẹp ở `MAX_CHASE_LEAD + D`;
    - `settled()` dùng `CHASE_SETTLE + D + lat_1` (đo lead, resync, thử Play lại);
    - `lead += ΔD` mỗi lần D lõi đổi.
  - `hold()` chờ `drained`, tối đa `HALT_WAIT + D`.
  - D giữ bằng nano giây; closure `make` dựng core với D theo tốc độ mới.
- Modify: `crates/engine/src/device.rs`: ghi độ trễ và cỡ khối vào `Health`.
- Modify: các thiết bị giả trong `crates/engine/tests/multidevice.rs`, `chase.rs` (và `ltc_slots.rs` ở T3): có độ trễ đặt được, đổi được giữa lúc chạy, và gọi `note_latency`.
- Modify: `crates/engine/src/slot_follow.rs`:
  - `line` trong `Mark`; ring mark cấp theo cỡ ring, mark chờ gộp các lần ghi ngắn;
  - atomic bỏ mẫu của tap;
  - `lead_frames`, `restarts` (chỉ của chính khe), `set_delay`, `set_gain`;
  - `plan_output_delay`, `first_need`;
  - `push_slice`.
- Test: unit test trong `core.rs`, `slot_follow.rs`, `timemap.rs`; `crates/engine/tests/multidevice.rs`; `crates/engine/tests/chase.rs`; `crates/engine/tests/no_alloc.rs`.

**Test đỏ trước** (mỗi test chạy thấy đỏ rồi mới viết mã):
- [ ] `core::tests::a_delay_plays_the_same_samples_that_many_frames_later`: cùng một lần phát với D = 0 và D = 480. Đầu ra khe 1, cả kênh LTC, dời đúng 480 khung.
- [ ] `core::tests::a_tap_with_no_delay_leaves_the_output_bit_for_bit`: có hai tap và D = 0, so với không tap. `out` bằng nhau từng bit, qua phát, seek, vòng lặp, Pause có đuôi.
- [ ] `core::tests::a_new_delay_waits_until_the_line_is_silent`:
  - đổi D lúc đang phát: không áp;
  - Pause rồi đổi ngay: D0 cuối của nhạc và LTC vẫn ra đủ, có fade, rồi mới áp;
  - Play đến khi đang chờ áp mà đường đã cạn: D áp trước Play;
  - Pause rồi Play trước khi cạn, có D chờ áp: không cắt mẫu nào, D vẫn chờ, áp ở lần im sau.
- [ ] `core::tests::drained_is_published_once_the_line_is_empty`: cờ `drained` và D đang áp trong snapshot.
- [ ] `engine::tests::slot_1_is_bit_identical_with_or_without_a_slot_falling_behind`: `Renderer` chạy tay, `heard_at` và thời điểm lệnh viết sẵn, như test `no_alloc` và core. Hai lần chạy: một có tap không ai đọc (ring đầy, đếm mẫu bỏ), lắp vào rồi gỡ ra giữa lúc chạy, kèm `Tap` thay tap; một không có tap. `out` và mọi anchor bằng nhau từng bit. (`behind` là quyết định của luồng điều khiển, `Renderer` không thấy nó; test này chứng minh khe 1 không phụ thuộc gì vào việc tap được đọc.)
- [ ] `core::tests::the_taps_get_the_mix_before_the_delay`: tap nhận nhạc chính cộng Media 2/3 và đuôi fade khi Pause, trước đường trễ, với `first` liên tục cả khi dừng. Đọc tap bằng một `Follower` Slip cùng tốc độ trên đồng hồ giả.
- [ ] `core::tests::two_tap_commands_in_one_callback_both_come_back`: cả hai tap về hàng trả, không cái nào bị drop trong `render`.
- [ ] `multidevice::every_anchor_moves_with_the_output_delay`: D = 100 ms. Tra `TimeMap` tại thời điểm nghe t ra đúng vị trí đang ra dây khe 1 lúc t (±1 mẫu).
- [ ] `multidevice::heard_times_hold_across_a_delay_changed_while_stopped`: D đổi 0 → 60 → 20 ms lúc dừng, giữa các lần Play. Với mọi t, `TimeMap` tại t bằng thứ ra dây khe 1, và LTC khe 2 bằng LTC khe 1.
- [ ] `timemap::tests::a_delay_lowered_while_stopped_finds_the_new_line`: anchor mới sớm hơn anchor đã giữ; `find` và `next_break` cho đường mới.
- [ ] `multidevice::a_follower_fed_by_slot_1_plays_on_time_with_a_delay`: khe 1 trễ 12 ms, follower trễ 30 ms, D theo luật. Tone ra follower và tone ra khe 1 cùng thời điểm nghe, ±1 mẫu sau khi khoá.
- [ ] `slot_follow::tests::the_lead_grows_by_what_slot_1_renders_early`: D tăng 10 ms thì `lead_frames` tăng 10 ms (±1 khối).
- [ ] `slot_follow::tests::a_new_line_starts_the_follower_without_a_restart`: `line` đổi thì follower bắt đầu lại, mà `restarts` không tăng.
- [ ] `slot_follow::tests::a_slot_1_break_is_not_a_restart_of_the_follower`: 3 lần xrun của khe 1 trong 1 s thì `restarts` vẫn 0.
- [ ] `slot_follow::tests::a_full_ring_counts_what_it_drops`: đếm ở atomic của tap.
- [ ] `slot_follow::tests::small_slot_1_blocks_do_not_run_out_of_marks`: callback khe 1 64 khung ở 48 kHz và 16 khung ở 192 kHz, ring 2 s đầy, `heard_at` rung ±1 ms: không mark nào thiếu, không bỏ mẫu, và không mark nào dài quá 32 + một lần ghi.
- [ ] `slot_follow::tests::the_clock_sees_slot_1_drift_through_merged_marks`: callback 16 khung, khe 1 trôi 50 ppm: follower vẫn bám được.
- [ ] `slot_follow::tests::plan_output_delay_*`:
  - thiếu dư thì nâng tới `margin`;
  - dư thừa quá 5 ms thì hạ;
  - không khe nào phát nhạc (`Off` hết) thì về 0;
  - một khe `Unknown`: D không hạ;
  - nhu cầu đo `D − least_lead`: D lắng ở độ dư bằng margin, không gấp đôi;
  - hai khe, một khe cần 600 ms: khe đó `behind`, D vừa đủ cho khe kia;
  - `first_need` theo công thức, với `delay_k` âm và dương.
- [ ] `chase::a_chase_locks_with_an_output_delay`: thiết bị giả trễ 40 ms, D = 300 ms. Chase khoá, sau 10 s không seek thêm lần nào.
- [ ] `chase::a_chase_stays_locked_when_the_delay_changes_between_runs`: khoá ở D = 0, dừng, D lên 60 ms rồi 300 ms. Chase vẫn khoá, sau 10 s không seek thêm lần nào.
- [ ] `chase::a_long_delay_on_a_slow_device_does_not_resync_forever`: D = 500 ms, khe 1 giả trễ 200 ms. Chase khoá, sau 10 s không seek thêm.
- [ ] `chase::a_delay_changed_while_the_chase_holds_keeps_the_lead`: D đổi lúc chase giữ transport chờ TC; lead đổi đúng ΔD theo D lõi đã áp.
- [ ] `engine::tests::a_device_change_while_playing_waits_for_the_delay`: D = 300 ms, `hold()` chờ `drained`. Fade ra tới được dây trước khi thiết bị đóng.
- [ ] `engine::tests::a_new_core_is_built_with_the_delay`: D giữ bằng nano giây; core mới khác tốc độ dựng với số khung đúng thời lượng.
- [ ] `no_alloc`: `Renderer::render` không chạm heap trong các ca:
  - hai tap;
  - hai lệnh `Tap` trong một callback;
  - D chờ áp rồi áp;
  - thay tap.

**Commit:** `feat(engine): rẽ tiếng khe 1 sang khe 2/3 và đường trễ chung D (kế hoạch 20 T1)`

---

### Task 3: Mở khe 2/3 đầy đủ trong engine

**Files:**
- Modify: `crates/engine/src/ltc_out.rs`.
  - `LtcCommand::Follower(Option<Box<Follower>>)` và `LtcCommand::Music(bool)`, đi qua `set_gain`. Có thêm `DelayMs`, giờ cũng gọi `set_delay` của follower.
  - **Follower render đầu tiên ở mọi callback**, trước mọi lối ra sớm của `write_ltc` (ltc_out.rs:241-256). Nó render vào hai làn nhớ sẵn, theo khúc ≤ 512 khung (`max_block`; `SCRATCH` là 1024).
  - Nhạc bật thì ghi các kênh `Left`/`Right`/`Mono`, cạnh kênh `Ltc` như cũ, kể cả trên các lối ra sớm.
  - Follower cũ trả qua hàng có luật chỗ trống.
  - Ghi `FollowStats`.
- Modify: `crates/engine/src/engine.rs`.
  - `ltc_routes` giữ `Left`/`Right`/`Mono` khi `LtcSlot.music`.
  - `open_ltc` dựng cặp `follow()`:
    - `source_rate` là tốc độ khe 1, `own_rate` là tốc độ của khe;
    - `max_block` là 512;
    - ring theo cỡ ở "Hợp đồng chung";
    - `delay_nanos` lấy từ `delay_ms`.
    Follower gửi cho khe. Tap gửi `Command::Tap` cho khe 1, chỉ khi khe 1 là thiết bị thật, không phải đồng hồ im lặng.
  - Nhu cầu đầu từ `first_need` ở tick đầu tiên mà `Health::latency()` của khe 1 và khe đó đều có, chỉ cho khe chưa có nhu cầu đo (luật D ở trên). Lúc đó đang phát thì khe ở "chờ vào".
  - Mỗi tick đọc `FollowStats`:
    - lúc dừng (hay chase giữ): chỉnh nhu cầu đo, gọi `plan_output_delay`, gửi `OutputDelay` nếu D đổi;
    - lúc pause đã cạn: chỉ nâng D, cho khe đã biết nhu cầu lớn hơn D (luật D ở trên);
    - lúc phát: đặt `behind`, hay cho khe "chờ vào" fade vào, theo luật, kèm `Music(false/true)`;
    - `chase.lead += ΔD` và `output_delay_ms` theo D lõi đã áp, đọc từ snapshot.
  - Gỡ tap (`Tap { tap: None }`) ở mọi đường khe đóng:
    - `ltc_tick` mất;
    - `set_ltc_slots` đổi thiết bị;
    - thành `SameAsMusic`;
    - tắt nhạc;
    - khe 1 chuyển sang đồng hồ im lặng.
  - Core khe 1 mới: dựng với D hiện tại (T1), rồi gửi tap cho mỗi khe nhạc đang mở. `install` mở lại khe giữ nhu cầu đo của khe.
  - `EngineStatus.output_delay_ms`, `LtcSlotStatus.behind`.
- Modify: `app/src-tauri/src/audio.rs`.
  - DTO trạng thái có `outputDelayMs`, `behind`.
  - Bỏ câu comment "the engine mutes the rest either way for now".
- Modify: `app/src/panels/AudioSettings.tsx`, `app/src/i18n/en.json`, `app/src/i18n/vi.json`: câu gợi ý khi `behind` lúc đang phát.
- Modify: thiết bị giả trong `crates/engine/tests/ltc_slots.rs` (ltc_slots.rs:175-200): độ trễ đặt được, đổi được giữa lúc chạy, gọi `note_latency`, cỡ callback đặt được.
- Test: `crates/engine/tests/ltc_slots.rs`, `crates/engine/tests/no_alloc.rs`, unit test trong `audio.rs`, `app/src/panels/ltcSlots.test.tsx`.

**Test đỏ trước:**
- [ ] `ltc_slots::slot_2_with_music_plays_the_music_heard_on_slot_1_at_the_same_time`: thiết bị giả khác độ trễ và khác tốc độ (48 kHz và 44,1 kHz). Sau khi khoá, nhạc khe 2 khớp khe 1 cùng thời điểm, trong vài mẫu. Frame LTC hai khe vẫn bằng nhau (`assert_same_frames`).
- [ ] `ltc_slots::slot_2_without_music_plays_only_its_ltc`: `Left` trên khe tắt nhạc vẫn im, như hôm nay.
- [ ] `ltc_slots::a_music_slot_with_no_ltc_route_and_no_ltc_gain_plays_its_music`: không có kênh `Ltc`, LTC gain 0, chưa nạp track lúc mở. Follower vẫn học đồng hồ khe 1 lúc dừng, và nhạc vào ngay ở lần Play đầu.
- [ ] `ltc_slots::the_first_delay_comes_from_the_reported_latencies`: khe 1 báo 10 ms, khe 2 báo 40 ms. D có trước lần Play đầu, quanh 30 ms + margin. Nhạc khe 2 vào ngay.
- [ ] `ltc_slots::a_slot_short_of_room_while_playing_is_behind_until_the_stop`:
  - độ trễ giả của khe 2 tăng giữa lúc phát: khe 2 `behind`, nhạc im, LTC đúng frame;
  - giữa lúc phát `behind` không tự tắt, kể cả khi độ trễ giả hạ lại;
  - dừng thì D nâng, `behind` tắt, Play kế thì nhạc khe 2 vào.
  - (Bằng chứng "khe 1 y từng bit" nằm ở test `Renderer` chạy tay của T1: luồng giả ở đây chạy theo `Instant`, không lặp lại từng bit.)
- [ ] `ltc_slots::one_short_dip_does_not_put_a_slot_behind`: độ dư dưới 3 ms ở một lần đọc rồi hồi: khe vẫn phát nhạc.
- [ ] `ltc_slots::music_turned_on_while_playing_joins_when_the_delay_is_enough`: D hiện tại đủ thì khe fade vào trong khoảng 1 s; không đủ thì `behind` tới lần dừng.
- [ ] `ltc_slots::a_reinstall_keeps_the_measured_delay`: khe 2 báo độ trễ thấp hơn thật (kiểu Bluetooth); sau khi D đã đo, mở lại khe 1 trên cùng thiết bị (gọi `install`): D không về số báo.
- [ ] `ltc_slots::a_faster_slot_1_device_raises_the_kept_need`: D đã đo; khe 1 đổi sang thiết bị báo trễ ít hơn 30 ms, giữa lúc phát. Lúc pause đã cạn D nâng khoảng 30 ms; Play kế thì nhạc khe 2 vào, không `behind`.
- [ ] `ltc_slots::a_slot_opened_while_paused_has_room_at_play`: mở khe nhạc lúc pause đã cạn; D nâng trước Play, nhạc vào ở Play.
- [ ] `ltc_slots::a_new_link_does_not_move_the_chase_lead`: đang chase, `reopen_chosen` dựng link mới: `chase.lead` không đổi, `output_delay_ms` không nháy về 0.
- [ ] `ltc_slots::a_stop_on_the_silent_clock_keeps_the_delay`: mất khe 1, dừng trên đồng hồ im lặng: D không về 0.
- [ ] `ltc_slots::a_slot_that_needs_more_than_500_ms_is_behind_and_the_other_still_plays`: khe 2 cần 600 ms, khe 3 cần 20 ms. Khe 2 `behind`, D vừa đủ cho khe 3, khe 3 phát nhạc.
- [ ] `ltc_slots::a_fast_slot_beside_a_slow_one_drops_nothing`: khe 2 cần D gần 500 ms, khe 3 nhanh có `delay_ms` +250, callback khe 1 64 khung. Chạy 60 s: tap không bỏ mẫu nào, khe 3 không `behind`.
- [ ] `ltc_slots::the_delay_box_moves_the_music_and_the_ltc_of_its_slot`: đổi `delay_ms` giữa lúc phát. Nhạc và LTC của khe đó cùng dời, đúng bằng nhau.
- [ ] `ltc_slots::the_delay_stays_when_the_last_music_slot_goes_while_playing`: tắt nhạc khe 2 giữa lúc phát. D giữ tới khi dừng, rồi về 0.
- [ ] `ltc_slots::a_new_music_device_keeps_the_output_delay`: đổi thiết bị khe 1 (khác tốc độ) giữa lúc phát. Core mới dựng với D cũ (đúng thời lượng ở tốc độ mới), và nhạc khe 2 vào lại.
- [ ] `ltc_slots::losing_the_music_device_silences_the_music_slots`: trên đồng hồ im lặng thì khe 2 không phát nhạc. Khe 1 về thì nhạc khe 2 vào lại.
- [ ] `ltc_slots::turning_music_off_while_playing_fades_and_frees_the_tap`: không có bước nhảy biên độ. Tap về luồng điều khiển.
- [ ] `ltc_slots::a_music_slot_on_the_music_device_needs_no_delay`: `SameAsMusic` thì D = 0.
- [ ] `ltc_slots::moving_a_music_slot_to_another_device_frees_its_tap`: đường `set_ltc_slots` đổi thiết bị.
- [ ] `no_alloc`: `LtcRenderer::render` với follower, lúc bật/tắt nhạc, lúc thay follower, và khi hàng trả đầy.
- [ ] `audio.rs`:
  - trạng thái gửi ra trang có `outputDelayMs` và `behind`, tách khỏi Lost/Failed;
  - `apply()` gửi lại các khe khi chỉ `music` đổi (điểm T4+T5 chưa có test).
- [ ] `ltcSlots.test.tsx`: câu gợi ý hiện khi một khe `behind` lúc đang phát, kèm số ms.
- [ ] Số đo CPU, `#[ignore]`: khe 1 ở 192 kHz vào thiết bị 44,1 kHz, khối 64, hai follower.

**Commit:** `feat(engine): khe 2 và 3 phát nhạc, theo đồng hồ khe 1, trễ chung khi cần (kế hoạch 20 T3)`

---

### Sau T3

- Gộp `feat/music-slots-docs`. Kiro so docs với hành vi đã chốt.
- **Docs phải nói** (`known-differences`, user guide cả hai ngôn ngữ, `architecture.md`):
  - D chỉ đổi lúc im. Có hai ca khe nằm `behind` cả bài:
    - show nối liền bằng PlayNext hoặc vòng lặp, không bao giờ dừng;
    - bấm Play rất sớm sau khi khe mở, trước khi D kịp tính, mà D hiện tại không đủ.
  - Bật nhạc một khe giữa lúc phát: khe "chờ vào", vào sau khoảng 1 s nếu D hiện tại đủ; không thì khe im tới lần dừng kế.
  - Play ngay sau Pause (trước khi đường trễ cạn) thì D mới chờ thêm một lần im.
  - Mọi lệnh transport nghe trễ đi D. Pause hiện đã dừng mà nhạc còn kêu thêm tới D.
  - Rung timestamp ±1 ms (WASAPI, một số USB) chỉ đạt khoảng 3 mẫu và 14 ppm.
  - Tap bỏ qua bảng kênh khe 1, nên khe 1 có thể chỉ mang LTC trong khi khe 2 phát nhạc.
  - Âm lượng OUT áp cho cả khe 2/3; không có âm lượng riêng từng khe.
  - Mất khe 1 thì khe nhạc im theo.
  - Slip không có ở cài đặt.
- Sáu lệnh kiểm, rồi rà toàn nhánh 1 lượt (mỗi task đã rà).
- Thử máy thật để cuối, theo `hardware-checklist`: hai card khác đồng hồ, nghe tông dài trên khe 2.

## Ghi chú (Minor để sau)

- M7 chỉ đo, không tối ưu, trừ khi ca 192 → 44,1 kHz vượt 2 % một callback.
- M3: khi đổi D, follower nhận biết bằng `line`, không nhờ ngưỡng 5 ms.
