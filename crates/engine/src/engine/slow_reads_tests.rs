//! The control thread's waits for the blocks of slots 2 and 3, with reads held back by a gate.

use super::*;

/// Frames from `FROM` on read only once `open` is set: no read ahead from 0 reaches them.
struct Gate {
    media: Media,
    open: AtomicBool,
    asked: AtomicBool,
    served: AtomicU64,
}

const FROM: u64 = 96_000;
const FAR: i64 = 480_000;

impl BlockSource for Gate {
    fn frames(&self) -> u64 {
        self.media.frames()
    }

    fn read(&self, first: u64, out: &mut [f32], scratch: &mut Vec<u8>) -> std::io::Result<usize> {
        if first >= FROM {
            self.asked.store(true, Ordering::SeqCst);
            // Not forever: a test that failed with the gate shut still ends.
            let until = Instant::now() + Duration::from_secs(10);
            while !self.open.load(Ordering::SeqCst) && Instant::now() < until {
                thread::sleep(Duration::from_millis(1));
            }
            self.served.fetch_add(1, Ordering::SeqCst);
        }
        self.media.read(first, out, scratch)
    }
}

struct NoOutputs;

impl Devices for NoOutputs {
    fn list(&self) -> Vec<DeviceInfo> {
        Vec::new()
    }

    fn open(
        &self,
        _: Option<&DeviceRef>,
        _: Instant,
        _: &mut dyn FnMut(u32, usize) -> Renderer,
    ) -> Result<Opened, Problem> {
        Err(Problem::NoDevice)
    }
}

/// A control thread's state, not running, with track "t" whose slot 2 reads through `Gate`.
fn gated_control() -> (Control, Arc<Gate>) {
    let (messages, inbox) = mpsc::channel();
    let public = Arc::new(Public::new(u64::MAX));
    let status = lock(&public.status).clone();
    let mut control = Control::new(Parts {
        loader: Arc::new(load_media),
        stream: StreamConfig::in_memory_only(),
        events: Box::new(|_| {}),
        messages,
        inbox,
        public,
        devices: Arc::new(NoOutputs),
        status,
    });
    let rate = control.engine_rate;
    let frames = 20 * rate as usize;
    let gate = Arc::new(Gate {
        media: Media {
            sample_rate: rate,
            left: vec![0.5; frames].into_boxed_slice(),
            right: vec![0.5; frames].into_boxed_slice(),
        },
        open: AtomicBool::new(false),
        asked: AtomicBool::new(false),
        served: AtomicU64::new(0),
    });
    let window = Window {
        block_frames: 4_800,
        ahead: 9_600,
        ahead_while_building: 9_600,
        behind: 0,
    };
    let source: Arc<dyn BlockSource> = gate.clone();
    let streams = control.public.streams.clone();
    let stream = BlockStream::start(source, window, streams).unwrap();
    control.spec = Some(TrackSpec {
        id: "t".into(),
        media: None,
        sample_rate: rate,
        frames: frames as u64,
        pre_roll_samples: 0,
        rate: FrameRate::F25,
        offset_frames: 0,
        ltc_channels: vec![],
        main_gain_db: 0.0,
        aux: [
            Some(AuxSpec {
                path: "aux.wav".into(),
                mix: SlotMix::default(),
            }),
            None,
        ],
    });
    let mut aux = Aux::new("aux.wav".into(), rate);
    aux.music = Some(Music::Stream(Arc::new(stream)));
    aux.state = AuxState::Ready;
    control.aux[0] = Some(aux);
    (control, gate)
}

/// Slot 2 moved so that the transport at 0 plays it from `at`.
fn slot_at(at: i64) -> [SlotMix; 3] {
    let slot = SlotMix {
        offset_samples: -at,
        ..SlotMix::default()
    };
    [SlotMix::default(), slot, SlotMix::default()]
}

/// A 1 ms sleep that took far longer: the machine, not the engine, is slow.
fn lagging() -> bool {
    let probe = Instant::now();
    thread::sleep(Duration::from_millis(1));
    probe.elapsed() > Duration::from_millis(50)
}

#[test]
fn a_slot_moved_far_while_playing_has_its_blocks_there_before_the_mix_goes() {
    for _ in 0..3 {
        let (mut control, gate) = gated_control();
        let opener = {
            let gate = gate.clone();
            thread::spawn(move || {
                let until = Instant::now() + Duration::from_secs(5);
                while !gate.asked.load(Ordering::SeqCst) && Instant::now() < until {
                    thread::sleep(Duration::from_millis(1));
                }
                gate.open.store(true, Ordering::SeqCst);
            })
        };
        let sent = control.commands_sent;
        let started = Instant::now();
        control.set_slot_mix("t", slot_at(FAR), 1);
        let waited = started.elapsed();
        // Not `holds`: the loop set after the mix makes it false for a moment.
        let served = gate.served.load(Ordering::SeqCst);
        opener.join().unwrap();
        assert_eq!(control.commands_sent, sent + 1);
        if served >= 2 {
            return;
        }
        // Only a wait run out, the reads too late for it, excuses the mix going first.
        assert!(
            waited >= SEEK_WAIT,
            "the mix went before the slot's blocks there"
        );
    }
    eprintln!("not checked: the reads came after the wait three times");
}

#[test]
fn a_slot_moved_where_nothing_reads_holds_the_mix_back_for_a_seek_wait() {
    let (mut control, gate) = gated_control();
    let sent = control.commands_sent;
    let started = Instant::now();
    control.set_slot_mix("t", slot_at(FAR), 1);
    assert!(started.elapsed() >= SEEK_WAIT, "{:?}", started.elapsed());
    assert_eq!(
        control.commands_sent,
        sent + 1,
        "the mix goes after the wait"
    );
    gate.open.store(true, Ordering::SeqCst);
}

#[test]
fn slot_mixes_queued_behind_newer_ones_do_not_wait_for_their_blocks() {
    let (mut control, gate) = gated_control();
    let rate = i64::from(control.engine_rate);
    // As a drag sends them: all four queued before the control thread reads the first.
    control.public.slot_mixes.store(4, Ordering::Relaxed);
    let mut lagged = false;
    for tries in 1..=3 {
        let started = Instant::now();
        for (number, seconds) in (1..=3).zip([5, 7, 9]) {
            control.set_slot_mix("t", slot_at(seconds * rate), number);
        }
        let dragged = started.elapsed();
        if dragged < SEEK_WAIT {
            break;
        }
        lagged |= lagging();
        if tries == 3 {
            assert!(lagged, "three mixes already overtaken took {dragged:?}");
            eprintln!("not checked: this machine is too slow to time ({dragged:?})");
        }
    }
    let started = Instant::now();
    control.set_slot_mix("t", slot_at(11 * rate), 4);
    assert!(
        started.elapsed() >= SEEK_WAIT,
        "the last place is waited for"
    );
    gate.open.store(true, Ordering::SeqCst);
}

#[test]
fn a_seek_waits_for_the_slots_blocks_where_it_lands() {
    let (mut control, gate) = gated_control();
    let sent = control.commands_sent;
    let started = Instant::now();
    control.pin_and_seek(FAR, true, None);
    assert!(started.elapsed() >= SEEK_WAIT, "{:?}", started.elapsed());
    assert_eq!(
        control.commands_sent,
        sent + 1,
        "the seek goes after the wait"
    );
    gate.open.store(true, Ordering::SeqCst);
}

#[test]
fn a_seek_with_a_newer_one_queued_is_not_sent() {
    let (mut control, gate) = gated_control();
    let newer = control.seek_number + 1;
    control.public.seeks.store(newer, Ordering::Relaxed);
    let sent = control.commands_sent;
    control.pin_and_seek(FAR, true, None);
    assert_eq!(control.commands_sent, sent);
    gate.open.store(true, Ordering::SeqCst);
}
