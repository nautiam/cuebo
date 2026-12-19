//! Looks for missing devices by name, or for any default output, once a second, on a thread
//! of its own. It lists names only and opens nothing: whoever is told a device is back opens it.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::engine::DeviceRef;

pub const WATCH_EVERY: Duration = Duration::from_secs(1);

/// Each device as its name and id, as `unique_names` takes them.
pub trait DeviceNames: Send + Sync {
    fn outputs(&self) -> Vec<(String, Option<String>)>;
    /// `outputs` with each one's stored id.
    fn outputs_with_ids(&self) -> Vec<Listed> {
        with_no_ids(self.outputs())
    }
    fn inputs(&self) -> Vec<(String, Option<String>)>;
    /// None also where the system cannot tell: ALSA always has a "default".
    fn default_output(&self) -> Option<String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Output,
    Input,
    /// The system has a default output again; `wanted` and `device` are empty.
    DefaultOutput,
}

/// A listed device: its name, the backend's id as labels carry it, and its stored id.
pub type Listed = (String, Option<String>, Option<String>);

pub fn with_no_ids(listed: Vec<(String, Option<String>)>) -> Vec<Listed> {
    listed
        .into_iter()
        .map(|(name, id)| (name, id, None))
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct Wanted {
    pub outputs: Vec<DeviceRef>,
    pub inputs: Vec<String>,
    /// Open on other slots: never given to a wanted name, so a twin is not taken for it.
    pub outputs_in_use: Vec<DeviceRef>,
    pub inputs_in_use: Vec<String>,
    /// Slot 1 is on System default and has no device.
    pub default_output: bool,
}

impl Wanted {
    fn is_empty(&self) -> bool {
        self.outputs.is_empty() && self.inputs.is_empty() && !self.default_output
    }
}

fn exact(a: &DeviceRef, b: &DeviceRef) -> bool {
    a.id == b.id && a.label == b.label && a.base == b.base
}

fn all_exact(a: &[DeviceRef], b: &[DeviceRef]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| exact(a, b))
}

impl PartialEq for Wanted {
    fn eq(&self, other: &Self) -> bool {
        all_exact(&self.outputs, &other.outputs)
            && all_exact(&self.outputs_in_use, &other.outputs_in_use)
            && self.inputs == other.inputs
            && self.inputs_in_use == other.inputs_in_use
            && self.default_output == other.default_output
    }
}

impl Eq for Wanted {}

#[derive(Clone, Debug)]
pub struct Found {
    pub kind: Kind,
    pub wanted: DeviceRef,
    pub device: DeviceRef,
}

impl PartialEq for Found {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && exact(&self.wanted, &other.wanted)
            && exact(&self.device, &other.device)
    }
}

impl Eq for Found {}

struct State {
    wanted: Wanted,
    /// The outputs at the last look for System default; None until the first look.
    default_seen: Option<Vec<Listed>>,
    /// Counts the times System default was wanted afresh, so a look begun before one of
    /// them does not put back its list.
    default_epoch: u64,
    stop: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub struct DeviceWatch {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl DeviceWatch {
    /// A name found is told once and no longer looked for: `want` it again if it would not open.
    pub fn start(
        host: Arc<dyn DeviceNames>,
        every: Duration,
        found: impl FnMut(Found) + Send + 'static,
    ) -> std::io::Result<DeviceWatch> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                wanted: Wanted::default(),
                default_seen: None,
                default_epoch: 0,
                stop: false,
            }),
            wake: Condvar::new(),
        });
        let thread = {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("cuebo-devices".into())
                .spawn(move || run(&shared, &*host, every, found))?
        };
        Ok(DeviceWatch {
            shared,
            thread: Some(thread),
        })
    }

    /// A look already due keeps its time.
    pub fn want(&self, wanted: Wanted) {
        let mut state = self.shared.lock();
        // Wanted afresh, a list seen before it was missing is no news.
        if wanted.default_output && !state.wanted.default_output {
            state.default_seen = None;
            state.default_epoch += 1;
        }
        state.wanted = wanted;
        drop(state);
        self.shared.wake.notify_all();
    }
}

impl Drop for DeviceWatch {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(shared: &Shared, host: &dyn DeviceNames, every: Duration, mut found: impl FnMut(Found)) {
    let mut state = shared.lock();
    loop {
        while !state.stop && state.wanted.is_empty() {
            state = shared.wake.wait(state).unwrap_or_else(|p| p.into_inner());
        }
        let due = Instant::now() + every;
        loop {
            let now = Instant::now();
            if state.stop || now >= due {
                break;
            }
            state = shared
                .wake
                .wait_timeout(state, due - now)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
        if state.stop {
            return;
        }
        let wanted = state.wanted.clone();
        if wanted.is_empty() {
            continue;
        }
        let (default_seen, epoch) = (state.default_seen.clone(), state.default_epoch);
        drop(state);
        let mut back = Vec::new();
        let mut seen = None;
        if !wanted.outputs.is_empty() || wanted.default_output {
            let listed = host.outputs_with_ids();
            back.extend(found_names(
                Kind::Output,
                &wanted.outputs,
                &wanted.outputs_in_use,
                &listed,
            ));
            if wanted.default_output {
                let mut sorted = listed;
                sorted.sort();
                let plugged = default_seen.is_some_and(|before| before != sorted);
                if host.default_output().is_some() || plugged {
                    back.push(Found {
                        kind: Kind::DefaultOutput,
                        wanted: DeviceRef::from(""),
                        device: DeviceRef::from(""),
                    });
                }
                seen = Some(sorted);
            }
        }
        if !wanted.inputs.is_empty() {
            let listed = with_no_ids(host.inputs());
            let refs = |labels: &[String]| -> Vec<DeviceRef> {
                labels.iter().map(|label| label.as_str().into()).collect()
            };
            back.extend(found_names(
                Kind::Input,
                &refs(&wanted.inputs),
                &refs(&wanted.inputs_in_use),
                &listed,
            ));
        }
        state = shared.lock();
        if seen.is_some() && state.default_epoch == epoch {
            state.default_seen = seen;
        }
        // Told devices count as in use until the next `want`, or a later look could give one
        // to its twin's name before it is opened.
        for item in &back {
            let wanted = &mut state.wanted;
            match item.kind {
                Kind::Output => {
                    wanted.outputs.retain(|name| !exact(name, &item.wanted));
                    wanted.outputs_in_use.push(item.wanted.clone());
                }
                Kind::Input => {
                    wanted.inputs.retain(|name| *name != item.wanted.label);
                    wanted.inputs_in_use.push(item.wanted.label.clone());
                }
                Kind::DefaultOutput => wanted.default_output = false,
            }
        }
        drop(state);
        back.into_iter().for_each(&mut found);
        state = shared.lock();
    }
}

fn found_names(
    kind: Kind,
    wanted: &[DeviceRef],
    in_use: &[DeviceRef],
    listed: &[Listed],
) -> Vec<Found> {
    matches(wanted, in_use, listed)
        .into_iter()
        .map(|(wanted, device)| Found {
            kind,
            wanted,
            device,
        })
        .collect()
}

/// ALSA ids that name a card by its index count as none: the index can point at another card
/// after a replug.
pub fn stored_id(display: &str) -> Option<String> {
    let (host, id) = display.split_once(':')?;
    if host.is_empty() || id.is_empty() {
        return None;
    }
    let by_index = host == "alsa"
        && id.split_once(':').is_some_and(|(_, args)| {
            args.split(',').enumerate().any(|(place, arg)| {
                arg.strip_prefix("CARD=")
                    .or((place == 0).then_some(arg))
                    .is_some_and(|card| {
                        !card.is_empty() && card.bytes().all(|b| b.is_ascii_digit())
                    })
            })
        });
    (!by_index).then(|| display.to_string())
}

/// The stored `id` of an open device, when `label` names that device by its raw id.
pub fn learnt_id(label: &str, id: Option<&str>) -> Option<String> {
    let id = id?;
    let raw = id.split_once(':')?.1;
    // "name (id) #2": another device shares that raw id.
    (label.ends_with(')') && parts(label).1 == Some(raw)).then(|| id.to_string())
}

/// The base name and id a listed name was made from: "name (id)", "name #n", or both.
pub(crate) fn parts(label: &str) -> (&str, Option<&str>) {
    let label = match label.rsplit_once(" #") {
        Some((rest, place)) if !place.is_empty() && place.bytes().all(|b| b.is_ascii_digit()) => {
            rest
        }
        _ => label,
    };
    match label
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
    {
        Some((base, id)) => (base, Some(id)),
        None => (label, None),
    }
}

/// Each name in `wanted` found among `listed`, with the name it is listed under now.
///
/// The same stored id first, then the same name, then the same id under the same base name;
/// a device under another stored id is never taken by name or raw id. Failing all, the one
/// device of that base name whose id no other name holds: a second one leaves it unfound, and
/// so does a device in use that cannot be told from it. A device goes to one name only.
pub(crate) fn matches(
    wanted: &[DeviceRef],
    in_use: &[DeviceRef],
    listed: &[Listed],
) -> Vec<(DeviceRef, DeviceRef)> {
    let named: Vec<(String, Option<String>)> = listed
        .iter()
        .map(|(name, id, _)| (name.clone(), id.clone()))
        .collect();
    let labels = unique_names(&named);
    let bases: Vec<&str> = listed.iter().map(|(name, _, _)| name.trim()).collect();
    let ids: Vec<Option<&str>> = listed.iter().map(|(_, id, _)| id.as_deref()).collect();
    let held: HashSet<&str> = wanted
        .iter()
        .chain(in_use)
        .filter_map(|device| parts(&device.label).1)
        .collect();
    let stored: Vec<Option<&str>> = listed.iter().map(|(_, _, id)| id.as_deref()).collect();
    let by_id =
        |device: &DeviceRef, i: usize| device.id.is_some() && stored[i] == device.id.as_deref();
    // Listed under another stored id, it is another device whatever its label says.
    let other_id = |device: &DeviceRef, i: usize| {
        device.id.is_some() && stored[i].is_some() && stored[i] != device.id.as_deref()
    };
    let same_label =
        |device: &DeviceRef, i: usize| labels[i] == device.label && !other_id(device, i);
    let same_raw_id = |device: &DeviceRef, i: usize| {
        let (_, id) = parts(&device.label);
        id.is_some() && bases[i] == device.base && ids[i] == id && !other_id(device, i)
    };
    let mut taken = vec![false; listed.len()];
    let mut unplaced = HashSet::new();
    for name in in_use {
        let find =
            |fits: &dyn Fn(&DeviceRef, usize) -> bool| (0..listed.len()).find(|&i| fits(name, i));
        match find(&by_id).or_else(|| find(&|d, i| same_label(d, i) || same_raw_id(d, i))) {
            Some(at) => taken[at] = true,
            None => {
                unplaced.insert(name.base.as_str());
            }
        }
    }
    let mut out: Vec<Option<usize>> = vec![None; wanted.len()];
    let mut pass = |fits: &dyn Fn(&DeviceRef, usize) -> bool, only: bool| {
        for (index, name) in wanted.iter().enumerate() {
            if out[index].is_some() {
                continue;
            }
            let mut fitting = (0..listed.len()).filter(|&i| !taken[i] && fits(name, i));
            let at = match (fitting.next(), fitting.next()) {
                (Some(first), None) => Some(first),
                (Some(first), Some(_)) if !only => Some(first),
                _ => None,
            };
            if let Some(at) = at {
                taken[at] = true;
                out[index] = Some(at);
            }
        }
    };
    pass(&by_id, false);
    pass(&same_label, false);
    pass(&same_raw_id, false);
    pass(
        &|device, i| {
            let (_, own) = parts(&device.label);
            bases[i] == device.base
                && !unplaced.contains(device.base.as_str())
                && ids[i].is_none_or(|id| Some(id) == own || !held.contains(id))
        },
        true,
    );
    wanted
        .iter()
        .zip(out)
        .filter_map(|(device, at)| {
            let at = at?;
            let found = DeviceRef {
                id: listed[at].2.clone(),
                label: labels[at].clone(),
                base: bases[at].to_string(),
            };
            Some((device.clone(), found))
        })
        .collect()
}

/// Names repeated in `devices` get the device's id, or failing that their place among the
/// devices of that name, so `set_device` can tell them apart.
pub(crate) fn unique_names(devices: &[(String, Option<String>)]) -> Vec<String> {
    let count = |names: &[String], name: &str| names.iter().filter(|n| *n == name).count();
    let trimmed: Vec<String> = devices
        .iter()
        .map(|(name, _)| name.trim().to_string())
        .collect();
    let mut seen = HashMap::<&str, usize>::new();
    let with_ids: Vec<String> = devices
        .iter()
        .zip(&trimmed)
        .map(|((_, id), name)| {
            let place = seen.entry(name).and_modify(|n| *n += 1).or_insert(1);
            match id {
                _ if count(&trimmed, name) == 1 => name.clone(),
                Some(id) => format!("{name} ({id})"),
                None => format!("{name} #{place}"),
            }
        })
        .collect();
    let mut seen = HashMap::<&str, usize>::new();
    with_ids
        .iter()
        .map(|name| {
            let place = seen.entry(name).and_modify(|n| *n += 1).or_insert(1);
            if count(&with_ids, name) == 1 {
                name.clone()
            } else {
                format!("{name} #{place}")
            }
        })
        .collect()
}

/// The default host's devices, read by name and id only.
#[cfg(feature = "audio")]
pub struct CpalNames;

#[cfg(feature = "audio")]
impl DeviceNames for CpalNames {
    fn outputs(&self) -> Vec<(String, Option<String>)> {
        use cpal::traits::HostTrait;
        let host = cpal::default_host();
        host.output_devices()
            .map(|devices| devices.map(|d| named(&d)).collect())
            .unwrap_or_default()
    }

    fn outputs_with_ids(&self) -> Vec<Listed> {
        use cpal::traits::HostTrait;
        let host = cpal::default_host();
        host.output_devices()
            .map(|devices| {
                devices
                    .map(|d| {
                        let (name, id) = named(&d);
                        (name, id, crate::device::device_ref_id(&d))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn inputs(&self) -> Vec<(String, Option<String>)> {
        use cpal::traits::HostTrait;
        let host = cpal::default_host();
        host.input_devices()
            .map(|devices| devices.map(|d| named(&d)).collect())
            .unwrap_or_default()
    }

    #[cfg(target_os = "linux")]
    fn default_output(&self) -> Option<String> {
        None
    }

    #[cfg(not(target_os = "linux"))]
    fn default_output(&self) -> Option<String> {
        use cpal::traits::HostTrait;
        // Asks which endpoint is the default; opens nothing.
        cpal::default_host()
            .default_output_device()
            .map(|device| named(&device).0)
    }
}

#[cfg(feature = "audio")]
fn named(device: &cpal::Device) -> (String, Option<String>) {
    (
        crate::device::device_name(device),
        crate::device::device_id(device),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_learnt_only_from_a_label_with_that_devices_raw_id() {
        let id = Some("alsa:hw:CARD=USB,DEV=0");
        assert_eq!(
            learnt_id("USB (hw:CARD=USB,DEV=0)", id).as_deref(),
            id,
            "the label names it"
        );
        assert_eq!(learnt_id("USB", id), None, "a plain label");
        assert_eq!(
            learnt_id("USB (hw:CARD=USB_1,DEV=0)", id),
            None,
            "the label names its twin"
        );
        assert_eq!(
            learnt_id("Speakers (Realtek Audio)", Some("wasapi:{0.0.0.1}")),
            None,
            "a name with its own brackets"
        );
        assert_eq!(learnt_id("USB (id1)", None), None, "no stored id");
        assert_eq!(
            learnt_id("USB (id1) #2", Some("fake:id1")),
            None,
            "two devices under that raw id"
        );
    }

    fn listed(devices: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
        devices
            .iter()
            .map(|(name, id)| (name.to_string(), id.map(str::to_string)))
            .collect()
    }

    fn labels(found: Vec<(DeviceRef, DeviceRef)>) -> Vec<(String, String)> {
        found
            .into_iter()
            .map(|(wanted, device)| (wanted.label, device.label))
            .collect()
    }

    fn found(wanted: &[&str], devices: &[(&str, Option<&str>)]) -> Vec<(String, String)> {
        found_beside(wanted, &[], devices)
    }

    fn found_beside(
        wanted: &[&str],
        in_use: &[&str],
        devices: &[(&str, Option<&str>)],
    ) -> Vec<(String, String)> {
        let refs = |names: &[&str]| names.iter().map(|&name| name.into()).collect::<Vec<_>>();
        labels(matches(
            &refs(wanted),
            &refs(in_use),
            &with_no_ids(listed(devices)),
        ))
    }

    fn pair(wanted: &str, device: &str) -> (String, String) {
        (wanted.into(), device.into())
    }

    #[test]
    fn parts_undo_the_suffixes_of_unique_names() {
        assert_eq!(parts("USB Audio"), ("USB Audio", None));
        assert_eq!(parts("USB Audio (hw:2)"), ("USB Audio", Some("hw:2")));
        assert_eq!(parts("USB Audio #2"), ("USB Audio", None));
        assert_eq!(parts("USB Audio (x) #2"), ("USB Audio", Some("x")));
        assert_eq!(parts("Take #two"), ("Take #two", None));
    }

    #[test]
    fn the_same_name_is_found_as_it_is() {
        assert_eq!(found(&["A"], &[("B", None), ("A", None)]), [pair("A", "A")]);
        assert!(found(&["A"], &[("B", None)]).is_empty());
    }

    #[test]
    fn a_changed_suffix_finds_the_one_device_of_that_name() {
        assert_eq!(
            found(&["USB Audio (id1)"], &[("USB Audio", Some("id3"))]),
            [pair("USB Audio (id1)", "USB Audio")]
        );
        assert_eq!(
            found(
                &["USB Audio (id1)"],
                &[("Other", Some("id1")), ("USB Audio", Some("id3"))]
            ),
            [pair("USB Audio (id1)", "USB Audio")]
        );
        assert_eq!(
            found(&["USB Audio #2"], &[("USB Audio", None)]),
            [pair("USB Audio #2", "USB Audio")]
        );
    }

    #[test]
    fn two_devices_of_that_name_leave_it_unfound() {
        let two = [("USB Audio", Some("id2")), ("USB Audio", Some("id3"))];
        assert!(found(&["USB Audio (id1)"], &two).is_empty());
        assert!(found(&["USB Audio"], &two).is_empty());
        assert_eq!(
            found(&["USB Audio (id2)"], &two),
            [pair("USB Audio (id2)", "USB Audio (id2)")]
        );
    }

    #[test]
    fn a_device_still_there_answers_to_its_id_when_its_twin_is_gone() {
        // Two alike were listed with ids; the one left now goes by the bare name.
        let left = [("USB Audio", Some("id2"))];
        assert_eq!(
            found(&["USB Audio (id1)", "USB Audio (id2)"], &left),
            [pair("USB Audio (id2)", "USB Audio")]
        );
        assert_eq!(
            found(&["USB Audio (id2)", "USB Audio (id1)"], &left),
            [pair("USB Audio (id2)", "USB Audio")]
        );
    }

    #[test]
    fn a_device_is_given_to_one_name_only() {
        assert_eq!(
            found(&["USB Audio", "USB Audio #2"], &[("USB Audio", None)]),
            [pair("USB Audio", "USB Audio")]
        );
        assert_eq!(
            found(
                &["USB Audio", "USB Audio (id2)"],
                &[("USB Audio", Some("id2"))]
            ),
            [pair("USB Audio", "USB Audio")]
        );
    }

    #[test]
    fn a_twin_used_by_another_slot_is_not_taken() {
        // Slot 1 had "X (id1)", slot 2 still plays on "X (id2)", listed bare now that it is alone.
        assert!(found_beside(&["X (id1)"], &["X (id2)"], &[("X", Some("id2"))]).is_empty());
        // Without ids the twins were told apart by their place only.
        assert!(found_beside(&["X #1"], &["X #2"], &[("X", None)]).is_empty());
        assert!(found_beside(&["X #2"], &["X #1"], &[("X", None)]).is_empty());
        // Slot 1's own device back beside it: each keeps its own.
        let both = [("X", Some("id1")), ("X", Some("id2"))];
        assert_eq!(
            found_beside(&["X (id1)"], &["X (id2)"], &both),
            [pair("X (id1)", "X (id1)")]
        );
        // Nothing else of that name in use: a changed id is still taken.
        assert_eq!(
            found_beside(
                &["X (id1)"],
                &["Other"],
                &[("X", Some("id3")), ("Other", None)]
            ),
            [pair("X (id1)", "X")]
        );
    }

    fn device(id: Option<&str>, label: &str) -> DeviceRef {
        DeviceRef {
            id: id.map(str::to_string),
            ..DeviceRef::from(label)
        }
    }

    fn found_by_id(
        wanted: &[DeviceRef],
        in_use: &[DeviceRef],
        devices: &[(&str, Option<&str>, Option<&str>)],
    ) -> Vec<(DeviceRef, DeviceRef)> {
        let listed: Vec<Listed> = devices
            .iter()
            .map(|(name, raw, id)| {
                let owned = |id: &Option<&str>| id.map(str::to_string);
                (name.to_string(), owned(raw), owned(id))
            })
            .collect();
        matches(wanted, in_use, &listed)
    }

    #[test]
    fn a_device_with_the_stored_id_is_found_under_another_label() {
        let found = found_by_id(
            &[device(Some("a:1"), "USB")],
            &[],
            &[("USB Pro", Some("1"), Some("a:1")), ("Other", None, None)],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1.label, "USB Pro");
        assert_eq!(found[0].1.id.as_deref(), Some("a:1"));
    }

    #[test]
    fn a_device_listed_under_the_label_with_another_stored_id_is_not_that_device() {
        // Slot 2's twin is not listed, so no stand-in of that name may be given either.
        let found = found_by_id(
            &[device(Some("a:1"), "USB")],
            &[device(Some("a:9"), "USB (9)")],
            &[("USB", Some("2"), Some("a:2"))],
        );
        assert!(found.is_empty());
    }

    #[test]
    fn a_device_in_use_is_placed_by_its_stored_id_under_another_label() {
        // Slot 2 runs a:2, known as "USB" while it was alone: placed, it bars nothing else.
        let found = found_by_id(
            &[DeviceRef::from("USB")],
            &[device(Some("a:2"), "USB")],
            &[
                ("USB", Some("1"), Some("a:1")),
                ("USB", Some("2"), Some("a:2")),
            ],
        );
        assert_eq!(labels(found), [pair("USB", "USB (1)")]);
    }

    #[test]
    fn a_stand_in_with_ids_needs_the_one_device_of_that_name() {
        let wanted = [device(Some("a:1"), "USB")];
        let twins = [
            ("USB", Some("2"), Some("a:2")),
            ("USB", Some("3"), Some("a:3")),
        ];
        assert!(found_by_id(&wanted, &[], &twins).is_empty());
        let one = found_by_id(&wanted, &[], &twins[..1]);
        assert_eq!(labels(one), [pair("USB", "USB")]);
    }

    #[test]
    fn a_device_in_use_is_placed_by_its_stored_id_before_its_label() {
        // "USB #1" is now the twin without an id: the one in use under that label is a:2.
        let found = found_by_id(
            &[DeviceRef::from("USB #1")],
            &[device(Some("a:2"), "USB #1")],
            &[("USB", None, None), ("USB", Some("2"), Some("a:2"))],
        );
        assert_eq!(labels(found), [pair("USB #1", "USB #1")]);
    }

    #[test]
    fn the_stored_id_is_looked_for_before_any_label() {
        let found = found_by_id(
            &[DeviceRef::from("USB Pro"), device(Some("a:1"), "USB")],
            &[],
            &[("USB Pro", Some("1"), Some("a:1"))],
        );
        assert_eq!(labels(found), [pair("USB", "USB Pro")]);
    }

    #[test]
    fn a_raw_id_under_another_stored_id_is_not_that_device() {
        let found = found_by_id(
            &[device(Some("a:1"), "USB (2)")],
            &[],
            &[
                ("USB", Some("2"), Some("a:2")),
                ("USB", Some("3"), Some("a:3")),
            ],
        );
        assert!(found.is_empty());
    }

    #[test]
    fn a_device_with_no_stored_id_is_found_by_label() {
        // ALSA by card index has none. Slot 2's twin is unplaced, so no stand-in either.
        let found = found_by_id(
            &[device(Some("a:1"), "USB")],
            &[device(Some("a:9"), "USB (9)")],
            &[("USB", Some("hw:1"), None)],
        );
        assert_eq!(labels(found), [pair("USB", "USB")]);
    }

    #[test]
    fn a_stored_id_holds_no_raw_id() {
        // Another slot's stored id that reads as the raw id of the one "USB": a stand-in still.
        let found = found_by_id(
            &[device(Some("a:1"), "USB")],
            &[device(Some("2"), "Mic")],
            &[
                ("Mic", Some("7"), Some("2")),
                ("USB", Some("2"), Some("a:5")),
            ],
        );
        assert_eq!(labels(found), [pair("USB", "USB")]);
    }
}
