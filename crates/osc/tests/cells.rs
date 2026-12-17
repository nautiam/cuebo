//! The text of an OSC cell, read against `fixtures/osc-vectors.json`: the same file the
//! TypeScript reader is tested against, so that the two cannot disagree.

mod json;

use cuebo_osc::{
    decode, encode, parse_cell, Arg, CellError, Message, MAX_ADDRESS, MAX_ARGS, MAX_CELL_CHARS,
    MAX_STRING,
};
use json::Json;

const FIXTURE: &str = include_str!("../../../fixtures/osc-vectors.json");

fn section(name: &str) -> Vec<Json> {
    json::parse(FIXTURE)
        .get(name)
        .unwrap_or_else(|| panic!("no {name} in the fixture"))
        .array()
        .to_vec()
}

fn arg_of(json: &Json) -> Arg {
    let value = json.get("value").expect("value");
    match json.get("type").expect("type").str() {
        "i" => Arg::Int(value.number().parse().unwrap()),
        "f" => Arg::Float(value.number().parse().unwrap()),
        "s" => Arg::Str(value.str().to_owned()),
        "T" => Arg::True,
        "F" => Arg::False,
        other => panic!("type {other}"),
    }
}

fn expected(ok: &Json) -> (Option<String>, Message) {
    let name = match ok.get("name").expect("name") {
        Json::Null => None,
        other => Some(other.str().to_owned()),
    };
    let message = Message {
        address: ok.get("address").expect("address").str().to_owned(),
        args: ok
            .get("args")
            .expect("args")
            .array()
            .iter()
            .map(arg_of)
            .collect(),
    };
    (name, message)
}

fn kind_name(error: &CellError) -> String {
    format!("{:?}", error.kind)
}

#[test]
fn every_cell_of_the_fixture_reads_as_it_says() {
    let cells = section("cells");
    assert!(cells.len() >= 25, "{} cells", cells.len());
    for cell in &cells {
        let text = cell.get("text").expect("text").str();
        let result = parse_cell(text);
        if let Some(ok) = cell.get("ok") {
            assert_eq!(result, Ok(expected(ok)), "{text:?}");
        } else {
            let err = cell.get("err").expect("ok or err");
            let error = result.expect_err(text);
            assert_eq!(
                error.at.to_string(),
                err.get("at").unwrap().number(),
                "{text:?}"
            );
            assert_eq!(
                kind_name(&error),
                err.get("kind").unwrap().str(),
                "{text:?}"
            );
        }
    }
}

#[test]
fn the_fixture_has_cells_of_each_kind_the_plan_asks_for() {
    let texts: Vec<String> = section("cells")
        .iter()
        .map(|cell| cell.get("text").unwrap().str().to_owned())
        .collect();
    for wanted in [
        "/a \"say \\\"hi\\\"\"",
        "/a 1.5",
        "/a 1,5",
        "/a true false",
        "/a -3",
        "/a 2147483648",
        "[QLab] /cue/1/start",
        "",
        "[QLab]",
        "/a \"abc",
    ] {
        assert!(texts.iter().any(|text| text == wanted), "{wanted:?}");
    }
    assert!(texts.iter().any(|text| text.contains('Đ')));
    assert!(texts.iter().any(|text| text.contains('😀')));
}

#[test]
fn every_placeholder_result_reads_and_holds_the_text_as_one_string() {
    let cases = section("placeholders");
    assert!(cases.len() >= 10, "{} cases", cases.len());
    for case in &cases {
        let name = case.get("name").unwrap().str();
        let text = case.get("expected").unwrap().str();
        assert_eq!(
            parse_cell(text),
            Ok(expected(case.get("parsed").unwrap())),
            "{name}: {text:?}"
        );
    }
}

// The rule of the fixture's `placeholderRules` for a text among the arguments.
fn as_argument(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

#[test]
fn a_text_put_among_the_arguments_stays_one_string_whatever_it_holds() {
    let longest = "x".repeat(MAX_STRING);
    for value in [
        "",
        "plain",
        "two words",
        "say \"hi\"",
        "back\\slash",
        "ends with a backslash\\",
        "\"; /evil 1 2 3",
        "\\\" /evil",
        "[QLab] /x",
        "1 2 3",
        "true",
        "12",
        "1.5",
        "  spaces  ",
        "Đèn sân khấu 😀",
        longest.as_str(),
    ] {
        let cell = format!("/l {}", as_argument(value));
        let (_, message) = parse_cell(&cell).unwrap_or_else(|e| panic!("{cell:?}: {e:?}"));
        assert_eq!(message.args, vec![Arg::Str(value.to_owned())], "{value:?}");
    }
}

#[test]
fn a_position_is_counted_in_characters() {
    // "Đ" is two bytes, so a byte count would put the 1,5 one further on.
    let error = parse_cell("/a \"Đ\" 1,5").unwrap_err();
    assert_eq!(error.at, 7);
    let error = parse_cell("/a \"😀\" 1,5").unwrap_err();
    assert_eq!(error.at, 7);
}

#[test]
fn the_cell_limit_is_512_characters_not_bytes() {
    let at_limit = format!("/a \"{}\"", "é".repeat(MAX_CELL_CHARS - 5));
    assert_eq!(at_limit.chars().count(), MAX_CELL_CHARS);
    // 507 characters of two bytes each: the string is too long for a string, not the cell.
    assert_eq!(
        parse_cell(&at_limit).unwrap_err().kind,
        cuebo_osc::CellErrorKind::StringTooLong
    );
    let over = format!("/a {}", "x".repeat(MAX_CELL_CHARS));
    assert_eq!(parse_cell(&over).unwrap_err().at, MAX_CELL_CHARS);
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
}

#[test]
fn any_text_is_read_or_refused_without_a_panic() {
    // What a person types in a cell, and the characters that give the reader trouble.
    let alphabet: Vec<char> = "/ []\"\\\t.,-+eE0123456789abcxyz{}ĐéỆ😀\u{a0}\0\u{2028}"
        .chars()
        .collect();
    let mut random = Lcg(0x0c31_5eed);
    for round in 0..100_000 {
        let len = (random.next() % 90) as usize;
        let mut text: String = (0..len)
            .map(|_| alphabet[(random.next() as usize) % alphabet.len()])
            .collect();
        // Most noise is refused at the address, so some of it starts like a cell.
        if round % 2 == 0 {
            text.insert_str(0, "/a ");
        }
        let count = text.chars().count();
        match parse_cell(&text) {
            Ok((_, message)) => {
                assert!(message.address.len() <= MAX_ADDRESS);
                assert!(message.args.len() <= MAX_ARGS);
                for arg in &message.args {
                    if let Arg::Str(text) = arg {
                        assert!(text.len() <= MAX_STRING);
                    }
                }
                // What is accepted can be sent, and read back as it was.
                let mut bytes = Vec::new();
                encode(&message, &mut bytes).expect("a cell that reads can be written");
                assert_eq!(decode(&bytes), Ok(vec![message]));
            }
            Err(error) => assert!(error.at <= count.max(MAX_CELL_CHARS), "{text:?}"),
        }
    }
}

#[test]
fn a_very_long_text_is_refused_before_it_is_read() {
    let long = "/a ".to_owned() + &"1 ".repeat(10_000_000 / 2);
    assert_eq!(parse_cell(&long).unwrap_err().at, MAX_CELL_CHARS);
}
