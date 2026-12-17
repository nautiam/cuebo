//! A small JSON reader for the tests, so that the crate needs no dependency to read
//! `fixtures/osc-vectors.json`. It panics on a file that is not JSON: the fixture is ours.
// Some of what it reads, a test does not look at.
#![allow(dead_code)]

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// The number as written, so that a test can read it as the type it needs.
    Number(String),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields.iter().find(|(name, _)| name == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn str(&self) -> &str {
        match self {
            Json::Str(text) => text,
            other => panic!("not a string: {other:?}"),
        }
    }

    pub fn array(&self) -> &[Json] {
        match self {
            Json::Array(items) => items,
            other => panic!("not an array: {other:?}"),
        }
    }

    pub fn number(&self) -> &str {
        match self {
            Json::Number(text) => text,
            other => panic!("not a number: {other:?}"),
        }
    }
}

pub fn parse(text: &str) -> Json {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    let value = value(&chars, &mut at);
    skip(&chars, &mut at);
    assert_eq!(at, chars.len(), "text after the JSON value");
    value
}

fn skip(chars: &[char], at: &mut usize) {
    while chars.get(*at).is_some_and(|c| c.is_whitespace()) {
        *at += 1;
    }
}

fn expect(chars: &[char], at: &mut usize, word: &str) {
    for expected in word.chars() {
        assert_eq!(chars.get(*at), Some(&expected), "expected {word}");
        *at += 1;
    }
}

fn value(chars: &[char], at: &mut usize) -> Json {
    skip(chars, at);
    match chars.get(*at).copied() {
        Some('{') => {
            *at += 1;
            let mut fields = Vec::new();
            loop {
                skip(chars, at);
                if chars[*at] == '}' {
                    *at += 1;
                    return Json::Object(fields);
                }
                if !fields.is_empty() {
                    expect(chars, at, ",");
                    skip(chars, at);
                }
                let name = string(chars, at);
                skip(chars, at);
                expect(chars, at, ":");
                fields.push((name, value(chars, at)));
            }
        }
        Some('[') => {
            *at += 1;
            let mut items = Vec::new();
            loop {
                skip(chars, at);
                if chars[*at] == ']' {
                    *at += 1;
                    return Json::Array(items);
                }
                if !items.is_empty() {
                    expect(chars, at, ",");
                }
                items.push(value(chars, at));
            }
        }
        Some('"') => Json::Str(string(chars, at)),
        Some('t') => {
            expect(chars, at, "true");
            Json::Bool(true)
        }
        Some('f') => {
            expect(chars, at, "false");
            Json::Bool(false)
        }
        Some('n') => {
            expect(chars, at, "null");
            Json::Null
        }
        Some(_) => {
            let start = *at;
            while chars
                .get(*at)
                .is_some_and(|c| c.is_ascii_digit() || "+-.eE".contains(*c))
            {
                *at += 1;
            }
            assert!(*at > start, "unexpected character at {start}");
            Json::Number(chars[start..*at].iter().collect())
        }
        None => panic!("the JSON ends too soon"),
    }
}

fn string(chars: &[char], at: &mut usize) -> String {
    assert_eq!(chars.get(*at), Some(&'"'), "expected a string");
    *at += 1;
    let mut out = String::new();
    loop {
        let c = chars[*at];
        *at += 1;
        match c {
            '"' => return out,
            '\\' => {
                let escape = chars[*at];
                *at += 1;
                match escape {
                    '"' | '\\' | '/' => out.push(escape),
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    'u' => {
                        let hex: String = chars[*at..*at + 4].iter().collect();
                        *at += 4;
                        let code = u32::from_str_radix(&hex, 16).unwrap();
                        out.push(char::from_u32(code).expect("a lone surrogate"));
                    }
                    other => panic!("bad escape \\{other}"),
                }
            }
            other => out.push(other),
        }
    }
}
