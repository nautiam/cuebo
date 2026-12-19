//! What an LTC slot is fed while a new core attaches.

use super::report_tests::control_on_hand;
use super::*;

fn with_ltc_slot(control: &mut Control) -> LtcRenderer {
    let (ltc, renderer) = ltc_out(control.link.shared.map.clone(), 44_100, 2);
    let slot = &mut control.ltc_slots[0];
    slot.wanted = Some(LtcSlot {
        device: "ltc a".into(),
        device_id: None,
        routes: vec![ChannelSource::Mute, ChannelSource::Ltc],
        delay_ms: 0,
        music: false,
    });
    slot.out = Some(LtcOut {
        opened: Opened {
            info: OpenDevice {
                id: None,
                name: "ltc a".into(),
                channels: 2,
                sample_rate: 44_100,
            },
            health: Arc::default(),
            stream: Box::new(()),
        },
        control: ltc,
        meter: Arc::new(Meter::new(2)),
        watch: Watchdog::new(Instant::now()),
        music: None,
        routes: [ChannelSource::Mute; MAX_CHANNELS],
    });
    renderer
}

/// Fed for a core at another rate while it follows the clock before, the slot reads that
/// clock's samples at the wrong rate and starts its LTC again.
#[test]
fn an_ltc_slot_is_fed_for_the_new_core_only_once_it_takes_over() {
    let (mut control, _, _) = control_on_hand();
    let mut renderer = with_ltc_slot(&mut control);
    let mut out = vec![0.0; 2 * 441];
    let before = control.engine_rate;
    control.configure_ltc(0);
    renderer.render(&mut out, 0);
    assert_eq!(renderer.fed_rate(), Some(before));
    control.clock_after = Some(control.link.shared.map.clone());
    control.engine_rate = 44_100;
    assert_ne!(before, control.engine_rate);
    // As the tick does for a slot left unsent when the clock changed.
    control.ltc_slots[0].unsent = true;
    control.configure_ltc(0);
    renderer.render(&mut out, 10_000_000);
    assert_eq!(renderer.fed_rate(), Some(before), "fed before it took over");
    // As follow_new_clock does once the new core takes over.
    control.clock_after = None;
    control.feed_senders();
    renderer.render(&mut out, 20_000_000);
    assert_eq!(renderer.fed_rate(), Some(44_100));
}
