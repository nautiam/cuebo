//! Real timecode inputs: LTC from an audio input, MTC from a MIDI port, Art-Net from the network.
//! Each reads on its own thread and hands `TimecodeSample`s to the Control thread's poll.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::chase::{InputProblem, TimecodeSample, TimecodeSource};

pub mod artnet;
pub mod ltc;
pub mod mtc;

pub use artnet::open_artnet;
pub use ltc::{ltc_input_devices, open_ltc, InputDeviceInfo};
pub use mtc::{mtc_input_ports, open_mtc, VIRTUAL_INPUT_NAME};

/// Samples waiting for the Control thread; more than this and the newest are dropped.
const QUEUE: usize = 256;

#[derive(Clone, Default)]
pub(crate) struct ProblemFlag(Arc<AtomicU8>);

impl ProblemFlag {
    pub(crate) fn set(&self, problem: InputProblem) {
        let code = match problem {
            InputProblem::InputDevice => 1,
            InputProblem::PortInUse => 2,
        };
        self.0.store(code, Ordering::Relaxed);
    }

    pub(crate) fn get(&self) -> Option<InputProblem> {
        match self.0.load(Ordering::Relaxed) {
            1 => Some(InputProblem::InputDevice),
            2 => Some(InputProblem::PortInUse),
            _ => None,
        }
    }
}

pub(crate) fn queue() -> (SyncSender<TimecodeSample>, Receiver<TimecodeSample>) {
    sync_channel(QUEUE)
}

/// A source fed by a reader thread or a driver callback.
pub(crate) struct Fed {
    samples: Receiver<TimecodeSample>,
    problem: ProblemFlag,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// The open port or stream; dropping it closes the input.
    _keep: Option<Box<dyn Send>>,
}

impl Fed {
    pub(crate) fn new(
        samples: Receiver<TimecodeSample>,
        problem: ProblemFlag,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
        keep: Option<Box<dyn Send>>,
    ) -> Self {
        Fed {
            samples,
            problem,
            stop,
            thread,
            _keep: keep,
        }
    }
}

impl TimecodeSource for Fed {
    fn poll(&mut self, out: &mut Vec<TimecodeSample>) {
        loop {
            match self.samples.try_recv() {
                Ok(sample) => out.push(sample),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    if self.problem.get().is_none() {
                        self.problem.set(InputProblem::InputDevice);
                    }
                    return;
                }
            }
        }
    }

    fn problem(&self) -> Option<InputProblem> {
        self.problem.get()
    }
}

impl Drop for Fed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
