# Kế hoạch 22, T2 sau KH20: phần đổi

> Bổ sung cho Task 2 của `2026-12-18-device-reconnect.md`. Chỗ nào ở đây khác Task 2 thì theo đây; chỗ không nhắc tới thì giữ nguyên.

**Cơ sở:**
- So với main 6d01b66, tức KH22 lần 1: T1a, T1a2, T1b, T1c, T3a, T3b.
- So với nhánh KH20 `feat/music-slots` 4744eb3, cùng phần sửa học lead của chase đang làm (chưa commit lúc viết).
- T2 cắt từ main **sau khi KH20 vào main**. Tên hàm dưới đây lấy từ nhánh KH20, trừ các tên chỉ có trên main (ghi ở mục 2).
  - KH20 còn `open_ltc(index, &mut listed)` và `ltc_retry_at`, còn T1b trên main đã bỏ cả hai; lần gộp KH20 sẽ gỡ chỗ này.
  - T2 dùng tên sau lần gộp đó.
- Bản này đã sửa theo một lượt rà (3 Critical, 5 Important, 3 Minor).

## 1. Phần của T2 phải đổi vì KH20

**Phạm vi.**
- Đường chạy tiếp chỉ áp dụng khi transport đang phát hay đang chase, lúc mất, lúc `Found` và lúc `StreamInvalidated`.
- Đang dừng thì vẫn đi `reopen` → `hold` như T1b, nên `stream_invalidated_opens_again_without_waiting` không đổi.
- Đổi thiết bị bằng tay (`set_device`) và `set_ltc_slots` vẫn dừng như hôm nay.

1. **Bỏ dòng "D tính lại khi khe 1 đổi thiết bị hay về đồng hồ im lặng".** Luật D của KH20 thắng: đang phát, D không đổi.
   - Đồng hồ im lặng và lõi mới đều dựng với **D đã áp**: `Link::new(rate, channels, applied_delay_nanos)`, không phải `output_delay_nanos`. Lý do: `output_delay_nanos` là D muốn có, và nó có thể đã đổi lúc đang phát (`set_output_delay`).
   - `delay_sent` giữ D đã áp, để `follow_delay` gửi D muốn có ở lần im kế.
   - Nhu cầu đo chỉnh theo Δlat_1 ở lần im kế.
2. **Vị trí chạy tiếp tính cả D và độ trễ của thiết bị mới.**
   - Seek tới vị trí đường cũ sẽ có lúc khối đầu của lõi mới được nghe: `t1 = lúc gửi Seek+Play + D + lat_mới + một khối`.
   - Khi app lái transport, vị trí đó lấy từ `Smoother` của link cũ tại `t1`, kẹp trong A–B nếu có vòng lặp, đổi ra mẫu file bằng `to_track` theo tần số cũ.
   - Rồi `jump(vị_trí, false)` theo tần số mới.
   - Đang `Driver::Chase` thì vị trí lấy từ timecode vào (mục 9). Lúc chase không có vòng lặp, vì chase tắt nó (`end_loop`), nên không cần kẹp.
   - "Một khối" chỉ là ước lượng, nên anchor đầu của lõi mới có thể lệch vài ms (xem test MTC ở mục 3).
3. **Gắn hai pha, đồng hồ cũ đóng sau cùng.**
   - `devices.open` vẫn chặn luồng điều khiển trong lúc mở, như hôm nay. Transport và timecode không phụ thuộc vào thời gian đó.
   - **Pha 1:** mở stream mới vào `attaching`, lõi mới đứng yên. Link cũ vẫn là nguồn thời gian của MTC, Art-Net, OSC, khe 2/3 và status.
     - Mất thiết bị: link cũ là đường đã chết, đọc bằng ngoại suy.
     - Gắn lại: link cũ là đồng hồ im lặng đang chạy.
   - **Pha 2,** ở tick đầu tiên mà `latency()` của output mới đã có (đồng hồ im lặng thì có ngay; quá 200 ms thì coi lat = 0):
     - `install`, rồi seek theo mục 2;
     - gửi lại vòng lặp A–B (`send_loop`) và `SlotMix`, vì `install` không gửi chúng;
     - `Play` nếu link cũ đang phát;
     - `settled_at` đặt sau Play.
   - **Cửa sổ gắn**, từ `install` tới khi lõi mới đã áp Seek+Play (`applied.commands ≥ settled_at`):
     - snapshot của lõi mới nói `Stopped`, nhưng `playing()` trả trạng thái định trước (đang phát nếu link cũ đang phát), và `quiet()` trả false;
     - `music_tick` không gọi `plan_delay`, `sync_music` chọn `Joining`;
     - `drive` của chase không vào nhánh `!playing()`, nên không có `chase_play` thứ hai và không `reopen_chosen`.
     - Mọi lệnh Pause, Halt hay Stop đều gửi qua một hàm chung, và hàm đó tắt cờ, để không đường nào bị sót.
     - Trạng thái định trước là trường `Attaching.playing`. Mọi lệnh Pause, Halt, Stop, hay lệnh giữ của chase (`hold_at`, Pause của `NoSignal`) gửi trong cửa sổ thì đặt nó thành false. Hết cửa sổ thì không đọc nó nữa.
     - `report()` đã được `settled_at` che, nên không cần thêm chốt chặn thứ hai.
   - Hết cửa sổ thì `feed_senders()` với map mới, rồi đóng output cũ.
   - **Lỗi và chen ngang trong pha 1:**
     - output mới mất, hoặc chưa có callback sau 200 ms: bỏ nó, giữ đồng hồ cũ, và `want` lại;
     - `set_device`, `set_ltc_slots`, `Load`, một `Found` hay `StreamInvalidated` khác: hủy lần gắn rồi làm việc mới;
     - `StreamInvalidated` vẫn qua `reopen_now()`, để test "about once a second" giữ nguyên.
4. **Khe 2/3 đổi đồng hồ mà không đóng stream.**
   - `install()` của KH20 hôm nay gọi `close_ltc` rồi `open_ltc` cho mọi khe; T2 bỏ việc đó khi khe vẫn sống.
   - Renderer LTC giữ `Arc<TimeMap>` lấy lúc dựng, và `LtcFeed` là `Copy`, chép mỗi callback, nên map **không** vào `LtcFeed`. Thay vào đó là một lệnh riêng `LtcCommand::Clock { map, engine_rate }`.
   - Nhận `Clock`, renderer:
     - đặt `current = None`, `previous = None`, `counter = None` và một `Smoother` mới. Generation của lõi mới bắt đầu lại từ số nhỏ nên có thể trùng của map cũ, và rate đã học thì sai khi đi từ 48 kHz sang 44,1 kHz;
     - LTC đi tiếp từ một biên frame, nên lúc đổi có thể mất nhiều nhất một frame LTC.
   - Trong cùng một tick, `feed_senders` gửi `Clock` trước rồi `Feed` ngay sau. `loads` của lõi mới bắt đầu lại từ số nhỏ, và `Feed` cũ không khớp với nó.
   - Arc cũ không bao giờ được thả lần cuối trên callback: luồng điều khiển giữ bản clone trong `retired_maps` và thả khi `Arc::strong_count == 1`.
   - **Khe cùng thiết bị với khe 1:** `reopen` nhả khe LTC nằm trên thiết bị đích rồi mở lại sau. Pha 1 vẫn làm đúng việc này, và khe `SameAsMusic` vẫn theo bảng kênh khe 1.
   - Khe thử lại và `Found` của khe 1 cùng một thiết bị vừa cắm: khe 1 được trước (`outputs_in_use`).
5. **Khe nhạc theo KH20 I8: im lúc mất khe 1.** Đổi so với KH20 ở chỗ transport không còn dừng.
   - Sang đồng hồ im lặng thì `sync_music` gỡ tap và follower như hôm nay.
   - **Mỗi `install` làm mới khe nhạc của mọi khe,** kể cả đi thẳng từ thiết bị sang thiết bị (`StreamInvalidated`): tap cũ đi theo lõi cũ, nên follower cũ đọc một ring chết. Khe nhận `Follower(None)` rồi một cặp `follow()` mới, trong giới hạn `FOLLOWER_RETURNS` và `followers_out`.
   - Đang phát thì khe nhạc ở `Joining`: fade vào sau khoảng 1 s nếu D đủ, không đủ thì `Behind` tới lần im kế.
   - Không ring nào bị ghi mà không ai đọc (`live_taps`).
6. **Track dài nạp lại theo tần số mới (KH17) mà transport không dừng.**
   - Hôm nay `current_loaded` gửi `Load`, lõi về `Stopped` với `generation + 1`, rồi seek về `self.seek` cũ.
   - Gắn lúc đang chạy: Play gửi ngay, không qua `waiting_play`. Lõi chạy track câm, vị trí vẫn đi.
   - Nạp xong lúc đang chạy:
     - `current_loaded` ghim stream ở vị trí lõi đã áp (`pin`, `set_playhead`), như `attach_aux` làm cho khe phụ;
     - rồi gửi `Command::Attach` với `main_media`; không `Load`, không seek.
     - `attach_aux` hôm nay thoát sớm khi `loading` còn đặt; lần Attach này không đi qua đó.
   - **`core.rs`:** hôm nay Attach chỉ fade khe phụ. T2 thêm: chỉ khi Attach làm nhạc chính đi từ None sang Some lúc `Playing` thì mới đặt `faded_in = 0`, để nhạc vào bằng ramp 5 ms (ràng buộc 3). Lần nạp mới đi qua `play()`, và `restart_sound` đã đặt `faded_in = 0` ở đó; Attach khi nhạc đã có thì không đặt lại.
   - Bản cache đã có, kiểu `Stream`: không `wait_for`, không `seek_to` có chờ. Khối thiếu là im lặng có đếm underrun.
7. **Bỏ `hold()` trên đường chạy tiếp.** `hold()` của KH20 chờ `drained` tối đa `HALT_WAIT + D`, với D tới 500 ms.
8. **`StreamInvalidated`** (System default đổi, tần số đổi) lúc đang phát: coi như mất, rồi mở lại ngay trong cùng tick theo hai pha. Trên main nó đi `reopen` → `hold` nên dừng (Kiro, việc 133, mục a).
9. **Chase gắn lại chỉ với một seek.**
   - Phần sửa đang làm gọi `chase.learn_again()` ở mọi `install` và chỉ học lead từ `probe`.
   - Seek của pha 2 đi qua `chase_seek(pos, now, lead)`, nên nó cũng là `probe`.
   - Đang `Driver::Chase` thì vị trí của pha 2 lấy từ timecode vào, `chase.chaser.position_ahead(t1, lead)`, như nhánh `!playing()` hôm nay, chứ không lấy từ `Smoother` cũ. Lý do: `probe` cho rằng seek đã lấy theo `lead`, nên sai số của đường cũ sẽ bị học vào `chase.lead`. `Smoother` cũ chỉ dùng khi app lái transport.
   - Cùng với `playing()` của cửa sổ gắn (mục 3), không có seek dò thêm.
10. **Bỏ `busy()` và đường giữ `held_found`.** `Found` lúc đang phát hay đang chase thì gắn ngay. Các chỗ phải đổi:
    - `slot_1_found` và nhánh `held_found` trong `tick`;
    - `update_watch` (bỏ ngoại lệ "kept for slot 1"; tên đang gắn trong `attaching` thay vào `outputs_in_use`);
    - `reopen_chosen` thử `chosen` như trước T1b, vì không còn tên nào được giữ: `Found` đã gắn ngay khi tới, lúc đang phát, đang chase hay đang dừng;
    - lần gắn ở pha 1 hỏng thì tên đổi hậu tố chỉ còn trong watch, nên `update_watch` phải vẫn chờ tên của khe 1. `reopen_chosen` trả false, không gọi `reopen`, khi tên `chosen` không có trong `DeviceNames::outputs()`. Như vậy khe 1 giữ `NotConnected` (nhánh `Some(_)` của `slot_1_state`);
    - các chỗ đặt lại `held_found = None`.

## 2. Giao diện T2 dùng

```text
KH20:  Control: output_delay_nanos, applied_delay_nanos, delay_sent, delay_seen*, delay_applied(), follow_delay(),
       heard_in(), device_latency(), slot_1_latency(), quiet(), playing(), music_tick(), plan_delay(),
       install(output, link, rate, kept), start_silent(kept), reopen(target), hold(), output_lost(),
       close_ltc(i), open_ltc(i, ..), configure_ltc(i), feed_ltc(), ltc_feed(), feed_senders(),
       sync_music(i, now), jump(pos, wait), install_track(), current_loaded(), send_load(), attach_aux(),
       send_loop(), waiting_play, settled_at, smoother, to_track(), report()
       Link::new(rate, channels, delay_nanos); Shared.live_taps; Engine::live_taps() (test)
       Health::latency() -> Option<(u64, usize)>
       MusicLink, MusicPhase::{Ready, Joining, In, Behind}; LtcCommand::{Feed, Follower, Music}; FOLLOWER_RETURNS
       Command::{Attach { loads, track }, Seek, Play, Tap, Halt}
       Chase::{learn_again()*, probe*, lead, learnt}; chase_seek(pos, now, lead)*
main:  device_found(), slot_1_found(), busy(), held_found, reopen_now(), device_invalidated(), update_watch()
(* = phần sửa học lead đang làm, chưa commit)
```

Thêm mới (tên gợi ý, người làm có thể đổi):
- `LtcCommand::Clock { map: Arc<TimeMap>, engine_rate: u32 }`, `Control.retired_maps: Vec<Arc<TimeMap>>`.
- `Control.attaching: Option<Attaching>`, với `Attaching { output, link, rate, playing, since }`, cùng hàm `run_on(..)` lo pha 1 và pha 2.
- `core.rs`: Attach cho nhạc chính đặt `faded_in = 0` khi đang phát.
- Không thêm lệnh Tauri, không đổi DTO. `music_slot.state` vẫn `NotConnected` hay `Failed` lúc chạy trên đồng hồ im lặng.

## 3. Test

**Thay danh sách Step 1 của Task 2.** Thiết bị giả có độ trễ đặt được (`set_latency` của KH20) và D khác 0, để test đỏ nếu quên D hay lat.

**Chạy tiếp và vị trí:**
- `slot_1_lost_while_playing_runs_on`: giữ như Task 2.
- `slot_1_back_while_playing_comes_in_where_the_playhead_is`:
  - D = 100 ms, thiết bị mới trễ 30 ms;
  - lệch dưới 20 ms so với đường ngoại suy;
  - khối đầu bắt đầu từ mức 0.
- `the_outputs_never_see_the_new_core_standing`: qua một lần mất và một lần về, khung MTC và Art-Net không lùi quá một quarter-frame, không hở quá 1 khung; LTC khe 2 hỏng nhiều nhất một frame lúc đổi đồng hồ, sau đó liền.
- `lost_by_the_watchdog_does_not_stand_still_for_2_s`: giữ như Task 2.
- `a_loop_runs_on_across_a_loss`: vòng lặp A–B trước khi mất vẫn quay sau khi về.

**Cửa sổ gắn:**
- `no_delay_is_planned_in_the_attach_window`: `OutputDelay` không được gửi giữa `install` và lúc Seek+Play đã áp.
- `a_chase_does_not_play_twice_on_attach`: chỉ một Play, không `reopen_chosen`.
- `a_loss_during_phase_1_keeps_the_old_clock`, `set_device_during_an_attach_cancels_it`.
- `the_timecode_stopping_in_the_attach_window_pauses_once`: đúng một Pause, trạng thái cuối `Paused`.
- `a_renamed_twin_found_again_after_a_failed_attach`: biến thể của `reconnect::a_chase_waiting_for_its_music_opens_a_renamed_twin_…`. Lần gắn đầu hỏng, watch tìm lại thiết bị; khe 1 vẫn `NotConnected` trong lúc chờ, và `Wanted.outputs` vẫn có tên của khe 1.
- `a_delay_set_while_playing_waits_through_a_loss`: đổi D lúc đang phát, mất rồi về: `output_delay_ms` không đổi tới lần dừng.

**Khe 2/3:**
- `an_ltc_slot_is_not_reopened_when_slot_1_changes_clock`: `opens` không đổi; LTC đúng frame sau `Clock`.
- `ltc_out::a_new_clock_starts_a_new_line` (unit): swap 48 kHz sang 44,1 kHz, generation trùng. Frame đúng, không theo đoạn cũ.
- `no_alloc`: `LtcRenderer` nhận `Clock` mà không thả Arc cuối.
- `music_slots_go_silent_on_loss_and_join_again_while_playing`:
  - mất thì `live_taps() == 0`;
  - về qua watch, không Play thì `live_taps() == 1`, và nhạc khe 2 vào trong khoảng 2 s;
  - lat khe 1 mới nhỏ hơn quá margin thì `Behind` tới lần dừng.
- `a_stream_invalidated_on_slot_1_gives_the_music_slots_a_new_follower`: thiết bị sang thiết bị, không qua im lặng; nhạc khe 2 vào lại.
- `a_slot_on_the_device_slot_1_comes_back_on`: khe LTC và khe 1 cùng thiết bị, như bố cục của `meters.rs:461`.
- `ten_losses_and_returns_leak_nothing`: `live_taps() ≤ 1`, hàng trả rút hết, `retired_maps` rỗng.

**D, KH17, KH18, chase:**
- `the_output_delay_holds_through_a_loss_and_a_return`: `output_delay_ms` không đổi; anchor không nhảy D.
- `a_long_track_at_another_rate_comes_in_without_stopping`:
  - im lặng 48 kHz, thiết bị về ở 44,1 kHz;
  - status vẫn `Playing`, vị trí đi;
  - một tick không quá 50 ms;
  - nhạc vào đúng playhead bằng `Attach`, không qua `Stopped`.
- `core::tests::attached_music_comes_in_with_the_ramp` (unit): sau một quãng im dài hơn ramp, mẫu đầu sau Attach ở mức 0 và đủ mức sau `ramp`. Attach khi nhạc đã có thì không đặt lại ramp.
- `aux_sources_line_up_after_a_return` (KH18): giữ như Task 2.
- `a_chase_reattaches_with_one_seek`:
  - vẫn `Driver::Chase` suốt quá trình;
  - sau khi về có nhiều nhất 1 seek, rồi khóa lại;
  - không vào nhánh "resynced 3 times".
- `stream_invalidated_while_playing_runs_on`: System default và đổi tần số. Vẫn `Playing`, `opens == 2`, vị trí liền.
- `a_device_chosen_by_hand_while_playing_still_pauses`.

**Test cũ đổi hành vi** (mọi test khác chạy nguyên văn):
- `devices::a_lost_device_halts_and_falls_back_to_silence` → `a_lost_device_runs_on_in_silence`.
- `ltc_slots::losing_the_music_device_stops_the_ltc_of_slot_2` → LTC khe 2 chạy tiếp.
- `reconnect::found_while_playing_on_silence_waits_until_stopped` → `found_while_playing_reattaches_at_once`.
- `ltc_slots::losing_the_music_device_silences_the_music_slots` (KH20): bỏ `engine.play(3)` và `set_device`; thiết bị về qua watch.
- `ltc_slots::a_stop_on_the_silent_clock_keeps_the_delay` (KH20) vẫn qua, nhưng nay chạy qua một lần mất lúc đang phát. Xem lại nó còn kiểm đúng ý không.

## 4. Review Focus (thêm vào mục 2 và 6 của kế hoạch)

1. Vị trí seek là vị trí của đường cũ lúc khối đầu được nghe, có D, lat_mới và vòng lặp.
2. Cửa sổ gắn:
   - `playing()` và `quiet()` theo trạng thái định trước;
   - không `plan_delay`, không Play thứ hai, không `reopen_chosen`;
   - không đường ra nào thấy lõi mới đứng yên.
3. `Clock` đặt lại trạng thái renderer LTC. Callback không thả lần cuối một `Arc<TimeMap>`, tap hay follower nào.
4. Đang chạy tiếp thì không gửi `Load` cho track hiện tại. Attach của nhạc chính có ramp, và luồng điều khiển không chờ khối.
5. Đang phát D không đổi. Khe nhạc làm mới ở mọi `install` và vào lại theo luật KH20. `live_taps` không rò.
6. Lỗi và chen ngang trong pha 1; đổi thiết bị bằng tay và `set_ltc_slots` vẫn dừng như cũ.
7. Chase không seek dồn.

## 5. Đã chốt

Điều phối chốt ngày 18/12, theo mặc định. Chủ dự án có thể đổi.

1. **Khe nhạc lúc mất khe 1 giữ I8:** im theo khe 1 (mục 1.5).
   - Cho khe 2/3 phát nhạc theo đồng hồ im lặng là việc sau T2, ghi vào backlog.
   - Cách đó cần tap trên `Silent` và đổi `line` khi khe 1 về; nó hợp ý câu 1 đã duyệt hơn.
2. **Gắn hai pha** (mục 1.3): làm.
3. **T2 giao W0 sau khi KH20 xong,** vì nó sửa cả `core.rs` (Attach cho nhạc chính, mục 1.6) lẫn `ltc_out.rs` (`Clock`, mục 1.4).
4. **Câu thanh dưới lúc đang dừng,** "press Play once it is back": xem lại ở T4 bước 2, ngoài T2.
