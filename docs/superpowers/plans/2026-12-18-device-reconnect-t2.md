# Kế hoạch 22, T2 sau KH20: phần đổi

> Bổ sung cho Task 2 của `2026-12-18-device-reconnect.md`. Chỗ nào ở đây khác Task 2 thì theo đây; chỗ không nhắc tới thì giữ nguyên.

**Cơ sở:**
- So với main 6d01b66, tức KH22 lần 1: T1a, T1a2, T1b, T1c, T3a, T3b.
- So với nhánh KH20 `feat/music-slots` 4744eb3, cùng phần sửa học lead của chase đang làm (chưa commit lúc viết).
- T2 cắt từ main **sau khi KH20 vào main**. Tên hàm dưới đây lấy từ nhánh KH20.
  - KH20 còn `open_ltc(index, &mut listed)` và `ltc_retry_at`, còn T1b trên main đã bỏ cả hai; lần gộp KH20 sẽ gỡ chỗ này.
  - T2 dùng tên sau lần gộp đó.

## 1. Phần của T2 phải đổi vì KH20

1. **Bỏ dòng "D tính lại khi khe 1 đổi thiết bị hay về đồng hồ im lặng".** Luật D của KH20 thắng: đang phát, D không đổi.
   - Đồng hồ im lặng và lõi thiết bị mới đều dựng với D hiện tại: `Link::new(rate, channels, output_delay_nanos)`. Cả `start_silent` lẫn `make` trong `reopen` đã làm vậy.
   - Nhu cầu đo chỉnh theo Δlat_1 ở lần im kế, như KH20 ghi.
2. **Vị trí chạy tiếp tính cả D và độ trễ thiết bị.** Lõi mới render sớm D, và tiếng ra dây trễ thêm lat của thiết bị mới. Vì vậy seek tới vị trí mà đường cũ sẽ có **lúc khối đầu của lõi mới được nghe**, không phải vị trí lúc mở xong:
   - `t1 = lúc gửi Seek+Play + D + lat_mới + một khối`;
   - vị trí = `Smoother` của link cũ, `position_at(t1)`, đổi ra mẫu file bằng `to_track` theo tần số cũ;
   - rồi `jump(vị_trí, false)` theo tần số mới.
   - Đồng hồ im lặng có lat 0. Thiết bị thật chỉ có `Health::latency()` sau callback đầu, nên lần gắn đi hai pha (mục 3).
3. **Gắn hai pha, đồng hồ cũ đóng sau cùng.** Không bước nào chờ trên luồng điều khiển.
   - **Pha 1:** mở stream mới. Lõi mới đứng yên. Link cũ vẫn là nguồn thời gian của MTC, Art-Net, OSC, khe 2/3 và của status gửi trang.
     - Mất thiết bị: link cũ là đường đã chết, đọc bằng ngoại suy của `Smoother`.
     - Gắn lại: link cũ là đồng hồ im lặng đang chạy.
   - **Pha 2,** ở tick đầu tiên mà `latency()` của output mới đã có (đồng hồ im lặng thì có ngay; thiết bị chưa có sau 200 ms thì coi lat = 0):
     - `install`;
     - seek theo mục 2;
     - `Play` nếu link cũ đang phát;
     - `settled_at` đặt sau lệnh Play, để `report()` không đưa trạng thái Paused tạm thời của lõi mới ra trang.
   - **Đổi nguồn thời gian:** chỉ khi lõi mới đã áp Seek+Play (`applied.commands ≥ settled_at`), Cuebo mới `feed_senders()` với map mới rồi đóng output cũ. Như vậy không đường ra nào thấy một anchor "đứng ở vị trí 0" của lõi mới.
4. **Khe 2/3 đổi đồng hồ mà không đóng stream.**
   - Hôm nay `install()` của KH20 gọi `close_ltc` rồi `open_ltc` cho mọi khe. T2 bỏ việc đó khi khe vẫn sống.
   - Renderer LTC giữ `Arc<TimeMap>` lấy lúc dựng (`ltc_out(map, ..)`), nên map mới phải đến được renderer:
     - thêm `LtcFeed.map: Arc<TimeMap>`, để map và `engine_rate` đổi cùng một lệnh (tần số im lặng 48 kHz khác tần số thiết bị);
     - Arc cũ không bao giờ được thả lần cuối trên callback. Luồng điều khiển giữ một bản clone trong `retired_maps` và chỉ thả khi `Arc::strong_count == 1`.
5. **Khe nhạc lúc mất khe 1 vẫn theo KH20 I8: im theo.** Đổi so với KH20 ở chỗ transport không còn dừng:
   - sang đồng hồ im lặng thì `sync_music` gỡ tap và follower như hôm nay;
   - khe 1 về thì khe nhạc ở `MusicPhase::Joining` (đang phát): fade vào sau khoảng 1 s nếu D đủ, không đủ thì `Behind` tới lần im kế;
   - mỗi lần gắn là một cặp `follow()` mới. Không ring nào bị ghi mà không ai đọc (`live_taps`).
6. **Track dài nạp lại theo tần số mới (KH17) mà transport không dừng.** Trên KH20, `install_track` gửi track chưa có nhạc rồi bắt đầu nạp. Khi nạp xong, `current_loaded` gửi `Load` (lõi về `Stopped`, `generation + 1`) rồi seek về `self.seek` của lúc gắn (đã cũ). T2 đổi như sau:
   - Gắn lúc đang chạy: Play gửi ngay, không qua `waiting_play`. Lõi chạy track câm, vị trí vẫn đi (core: "the transport kept going").
   - Nạp xong lúc đang chạy: gửi `Command::Attach { loads, track }` cho track hiện tại, không gửi `Load`, không seek. Nhạc vào đúng chỗ playhead đang đứng.
   - Bản cache đã có, kiểu `Stream`: không `wait_for`, không `seek_to` có chờ. Gắn lại dùng `jump(.., false)`, và khối thiếu là im lặng có đếm underrun.
7. **Bỏ `hold()` chỉ trên đường mất và gắn lại.** `hold()` của KH20 chờ `drained` tối đa `HALT_WAIT + D`, D tới 500 ms; đường chạy tiếp không được chờ như vậy.
   - Đổi thiết bị bằng tay (`set_device`) và `set_ltc_slots` vẫn qua `reopen` → `hold()`, tức dừng như hôm nay.
8. **`StreamInvalidated`** (System default đổi, tần số đổi) lúc đang phát đi cùng đường chạy tiếp: coi như mất, rồi mở lại ngay trong cùng tick theo hai pha. Trên main nó đi `reopen` → `hold` nên dừng (Kiro đã ghi ở việc 133, mục a).
9. **Chase gắn lại chỉ với một seek.**
   - Phần sửa đang làm của KH20 gọi `chase.learn_again()` ở mọi `install`, và chỉ học lead từ một seek của chính chase (`probe`).
   - Đang `Driver::Chase` thì seek của pha 2 đi qua `chase_seek(pos, now, lead)`, nên nó cũng là `probe`. Không có seek dò thêm sau khi nhạc vào.
   - Nếu W0 chốt chỉ học lại khi latency khe 1 đổi, test vẫn đúng.
10. **Bỏ `busy()` và đường giữ `held_found` lúc đang phát.** `Found` lúc đang phát hay đang chase thì gắn ngay. `reopen_chosen` vẫn dùng tên đã khớp, như cũ.

## 2. Giao diện T2 dùng

Có sẵn trên KH20, cùng main (T1b):

```text
Control: output_delay_nanos, applied_delay_nanos, delay_sent, delay_seen*, delay_applied(), follow_delay(),
         heard_in(), device_latency(), slot_1_latency(), quiet(), music_tick(), plan_delay(),
         install(output, link, rate, kept), start_silent(kept), reopen(target), hold(), output_lost(),
         close_ltc(i), open_ltc(i, ..), configure_ltc(i), feed_ltc(), ltc_feed(), feed_senders(),
         sync_music(i, now), jump(pos, wait), install_track(), current_loaded(), send_load(), waiting_play,
         settled_at, smoother, to_track(), report()
         device_found(), slot_1_found(), busy(), held_found, reopen_now(), device_invalidated(), update_watch()
Link::new(rate, channels, delay_nanos); Shared.live_taps; Engine::live_taps() (test)
Health::latency() -> Option<(u64, usize)>
MusicLink, MusicPhase::{Ready, Joining, In, Behind}; LtcCommand::{Feed, Follower, Music}; LtcControl::send
Command::{Attach { loads, track }, Seek, Play, Tap, Halt}
Chase::{learn_again()*, probe*, lead, learnt}; chase_seek(pos, now, lead)*
(* = phần sửa học lead đang làm, chưa commit)
```

Thêm mới (tên gợi ý, người làm có thể đổi):
- `LtcFeed.map: Arc<TimeMap>` và `Control.retired_maps: Vec<Arc<TimeMap>>`.
- `Control.attaching: Option<Attaching>`, với `Attaching { output, link, rate, old: Output?, old_line: Smoother, since: Instant }`, cùng một hàm `run_on(..)` lo pha 1 và pha 2.
- Không thêm lệnh Tauri, không đổi DTO. `music_slot.state` vẫn `NotConnected` hay `Failed` lúc chạy trên đồng hồ im lặng.

## 3. Test

**Thay danh sách Step 1 của Task 2.** Mọi test dùng thiết bị giả có độ trễ đặt được (`set_latency` của KH20) và D khác 0, để test đỏ nếu quên D hay lat.

- `slot_1_lost_while_playing_runs_on`: giữ như Task 2.
- `slot_1_back_while_playing_comes_in_where_the_playhead_is`:
  - D = 100 ms, thiết bị mới trễ 30 ms;
  - vị trí ra dây so với đường ngoại suy lệch dưới 20 ms;
  - khối đầu bắt đầu từ mức 0.
- `the_outputs_never_see_the_new_core_standing`: qua một lần mất và một lần về, khung MTC và Art-Net tăng đều, không lùi, không hở quá 1 khung. Frame LTC khe 2 cũng liền.
- `an_ltc_slot_is_not_reopened_when_slot_1_changes_clock`: giữ như Task 2. Thêm: LTC khe 2 đúng frame sau khi đổi sang map mới.
- `no_alloc`: `LtcRenderer` nhận `Feed` có map mới mà không thả Arc cuối; map cũ chỉ được thả trên luồng điều khiển.
- `music_slots_go_silent_on_loss_and_join_again_while_playing`:
  - mất khe 1 thì `live_taps() == 0` và khe nhạc im;
  - thiết bị về qua watch, không cần Play thì `live_taps() == 1`, và nhạc khe 2 vào trong khoảng 2 s;
  - lần về có lat khe 1 nhỏ hơn quá margin thì khe 2 `behind` tới lần dừng, sau đó vào lại.
- `the_output_delay_holds_through_a_loss_and_a_return`: `output_delay_ms` không đổi qua lần mất và lần về đang phát. Anchor không nhảy D.
- `a_long_track_at_another_rate_comes_in_without_stopping`: lần này thay cho test KH17 ở Task 2.
  - im lặng 48 kHz, thiết bị về ở 44,1 kHz;
  - trong lúc nạp, status vẫn `Playing` và vị trí đi;
  - một tick không quá 50 ms;
  - nạp xong thì nhạc vào đúng playhead, bằng `Attach` chứ không bằng `Load` (status không qua `Stopped`).
- `aux_sources_line_up_after_a_return` (KH18): giữ như Task 2.
- `a_chase_reattaches_with_one_seek`:
  - chase đã khoá thì mất rồi về;
  - suốt quá trình vẫn `Driver::Chase`;
  - sau khi về có nhiều nhất 1 seek, rồi khoá lại;
  - không vào nhánh "resynced 3 times".
- `stream_invalidated_while_playing_runs_on`: cả System default lẫn đổi tần số. Status vẫn `Playing`, `opens == 2`, vị trí liền.
- `ten_losses_and_returns_leak_nothing`: `live_taps() ≤ 1`, hàng trả tap và follower rút hết, `retired_maps` về rỗng.
- `lost_by_the_watchdog_does_not_stand_still_for_2_s`: giữ như Task 2.
- `a_device_chosen_by_hand_while_playing_still_pauses`: chặn T2 lan sang đường `set_device`.

**Test cũ đổi hành vi** (ngoài các test này, mọi test khác chạy nguyên văn):
- `devices::a_lost_device_halts_and_falls_back_to_silence` → `a_lost_device_runs_on_in_silence`.
- `ltc_slots::losing_the_music_device_stops_the_ltc_of_slot_2` → LTC khe 2 chạy tiếp.
- `reconnect::found_while_playing_on_silence_waits_until_stopped` → `found_while_playing_reattaches_at_once`, như Task 2 đã ghi.
- `ltc_slots::losing_the_music_device_silences_the_music_slots` (KH20): bỏ `engine.play(3)` và `set_device`. Thiết bị về qua watch.

## 4. Review Focus (thêm vào mục 2 và 6 của kế hoạch)

1. Vị trí seek là vị trí của đường cũ **lúc khối đầu được nghe**, có D và lat_mới. Không được là `Instant::now()` lúc mở xong.
2. Không đường ra nào (MTC, Art-Net, OSC, video, khe 2/3, trang) thấy lõi mới đứng yên. Output cũ chỉ đóng sau khi lõi mới đã áp Seek+Play.
3. Callback không thả lần cuối một `Arc<TimeMap>`, tap hay follower nào.
4. Đang chạy tiếp thì không bao giờ gửi `Load` cho track hiện tại, và luồng điều khiển không chờ khối (`jump(.., false)`).
5. Đang phát, D không đổi; khe nhạc vào lại theo luật KH20 (`Joining`/`Behind`); `live_taps` không rò.
6. Đổi thiết bị bằng tay và `set_ltc_slots` vẫn dừng như cũ.
7. Chase không seek dồn: lần học lại lead dùng seek gắn lại làm `probe`.

## 5. Câu để điều phối chốt

1. **Khe nhạc lúc mất khe 1:** tôi nghiêng giữ I8 (im theo, mục 1.5).
   - Cách khác là cho lõi của đồng hồ im lặng cũng ghi tap, để khe 2/3 phát nhạc suốt lúc khe 1 mất. Câu 1 đã duyệt chỉ nói "nhạc khe 1 và LTC trên thiết bị mất là im", nên cách này hợp ý câu 1 hơn.
   - Nhưng cách đó đổi KH20 (tap trên `Silent`, đổi `line` khi khe 1 về) và cần rà riêng. Nên tách thành việc sau T2.
2. **Gắn hai pha** (mục 1.3) thay cho "mở xong rồi `install` ngay" của Task 2: tôi nghiêng làm. Không có nó thì chưa biết lat của thiết bị mới, và các đường ra thấy lõi mới đứng ở vị trí 0 trong một callback.
3. **Câu thanh dưới lúc đang dừng,** "press Play once it is back": theo B, lúc mất mà đang dừng thì bấm Play vẫn chạy, nhạc câm. Câu này nên xem lại ở T4 bước 2 hoặc một việc i18n nhỏ của W2; nằm ngoài T2.
