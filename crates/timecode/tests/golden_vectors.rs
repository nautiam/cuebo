//! Vectors shared with the TypeScript port in `app/src/timecode`. Regenerate with
//! `UPDATE_FIXTURES=1 cargo test -p timecode --test golden_vectors`.

use std::fmt::Write as _;
use std::path::PathBuf;

use timecode::{frame_at_sample, sample_at_frame, FrameRate, Timecode, TimecodeError};

const SAMPLE_RATES: [u32; 3] = [44_100, 48_000, 96_000];

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn signed(&mut self, span: i64) -> i64 {
        (self.next() % (2 * span as u64)) as i64 - span
    }
}

fn label(rate: FrameRate) -> &'static str {
    match rate {
        FrameRate::F24 => "24",
        FrameRate::F25 => "25",
        FrameRate::F2997Df => "29.97",
        FrameRate::F30 => "30",
    }
}

fn error_name(error: TimecodeError) -> &'static str {
    match error {
        TimecodeError::OutOfRange => "outOfRange",
        TimecodeError::DroppedFrame => "droppedFrame",
        TimecodeError::Parse => "parse",
    }
}

fn rows(items: &[String]) -> String {
    format!("[{}]", items.join(", "))
}

fn section(rate: FrameRate, rng: &mut Lcg) -> String {
    let fps = rate.nominal_fps() as u64;
    let day = rate.frames_per_day();

    let mut frame_numbers = vec![
        0,
        1,
        fps - 1,
        fps,
        1_799,
        1_800,
        1_801,
        17_981,
        17_982,
        17_983,
        day - 1,
        day,
        day + 5,
    ];
    frame_numbers.extend((0..200).map(|_| rng.next() % (2 * day)));
    let frames: Vec<String> = frame_numbers
        .iter()
        .map(|&n| format!("[{n}, \"{}\"]", Timecode::from_frame_number(n, rate)))
        .collect();

    let mut bad = vec![
        "00:00:60:00".to_string(),
        "00:60:00:00".to_string(),
        "24:00:00:00".to_string(),
        format!("00:00:00:{fps}"),
        "1:2:3".to_string(),
        "aa:00:00:00".to_string(),
        String::new(),
    ];
    if rate.is_drop_frame() {
        bad.push("00:01:00:00".to_string());
        bad.push("00:01:00:01".to_string());
    }
    let invalid: Vec<String> = bad
        .iter()
        .map(|text| {
            let error = Timecode::parse(text, rate).expect_err("vector must be invalid");
            format!("[\"{text}\", \"{}\"]", error_name(error))
        })
        .collect();

    let mut at_sample = Vec::new();
    let mut at_frame = Vec::new();
    for sample_rate in SAMPLE_RATES {
        let two_days = 2 * 86_400 * sample_rate as i64;
        let mut samples = vec![-48_000, -1, 0, 1, 1_599, 1_600, 1_601];
        samples.extend((0..50).map(|_| rng.signed(two_days)));
        for sample in samples {
            let frame = frame_at_sample(sample, sample_rate, rate);
            at_sample.push(format!("[{sample}, {sample_rate}, {frame}]"));
        }
        let mut frame_list = vec![-30, -1, 0, 1, 2];
        frame_list.extend((0..50).map(|_| rng.signed(2 * day as i64)));
        for frame in frame_list {
            let sample = sample_at_frame(frame, sample_rate, rate);
            at_frame.push(format!("[{frame}, {sample_rate}, {sample}]"));
        }
    }

    let mut out = String::new();
    writeln!(out, "  \"{}\": {{", label(rate)).unwrap();
    writeln!(out, "    \"framesPerDay\": {day},").unwrap();
    writeln!(out, "    \"frames\": {},", rows(&frames)).unwrap();
    writeln!(out, "    \"invalid\": {},", rows(&invalid)).unwrap();
    writeln!(out, "    \"frameAtSample\": {},", rows(&at_sample)).unwrap();
    writeln!(out, "    \"sampleAtFrame\": {}", rows(&at_frame)).unwrap();
    write!(out, "  }}").unwrap();
    out
}

fn build() -> String {
    let mut rng = Lcg(0x000C_0EB0_C0DE);
    let sections: Vec<String> = FrameRate::ALL
        .iter()
        .map(|&rate| section(rate, &mut rng))
        .collect();
    format!("{{\n{}\n}}\n", sections.join(",\n"))
}

#[test]
fn golden_vectors_match_fixture() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/timecode-vectors.json");
    let built = build();
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &built).unwrap();
    }
    let stored =
        std::fs::read_to_string(&path).expect("fixture missing: run with UPDATE_FIXTURES=1");
    assert_eq!(stored, built, "fixtures/timecode-vectors.json is stale");
}
