use std::fs;
use std::path::PathBuf;

use cuebo_exchange::{
    read_table, sniff_delimiter, write_table, Delimiter, ExchangeError, Table, MAX_TABLE_BYTES,
    MAX_TABLE_ROWS,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/tables")
        .join(name)
}

fn cells(row: &[&str]) -> Vec<String> {
    row.iter().map(|cell| cell.to_string()).collect()
}

#[test]
fn reads_a_plain_csv() {
    let table = read_table(&fixture("plain.csv")).unwrap();
    assert_eq!(table.delimiter, Delimiter::Comma);
    assert_eq!(table.rows.len(), 3);
    assert!(table.rows.iter().all(|row| row.len() == 4));
    assert_eq!(table.rows[1], cells(&["00:00:10:00", "1", "Intro", ""]));
}

#[test]
fn reads_semicolons_and_a_bom_from_a_spreadsheet() {
    let table = read_table(&fixture("excel-semicolon-bom.csv")).unwrap();
    assert_eq!(table.delimiter, Delimiter::Semicolon);
    assert_eq!(table.rows[0][0], "TIME");
    assert_eq!(table.rows[1][2], "Đèn mở màn");
    assert_eq!(table.rows.len(), 3);
}

#[test]
fn reads_quoted_cells_with_commas_quotes_and_newlines() {
    let table = read_table(&fixture("quoted.csv")).unwrap();
    assert_eq!(table.rows.len(), 3);
    assert_eq!(table.rows[1][2], "Hello, world");
    assert_eq!(table.rows[1][3], "She said \"go\"");
    assert_eq!(table.rows[2][3], "first\nsecond");
}

#[test]
fn reads_utf16_with_a_byte_order_mark() {
    let table = read_table(&fixture("utf16le.txt")).unwrap();
    assert_eq!(table.delimiter, Delimiter::Tab);
    assert_eq!(table.rows.len(), 3);
    assert_eq!(table.rows[1], cells(&["00:00:03:00", "1", "Mở"]));
    assert_eq!(table.rows[2][2], "Đóng");
}

#[test]
fn bytes_that_are_not_utf8_are_read_as_latin1() {
    let table = read_table(&fixture("latin1.csv")).unwrap();
    assert_eq!(table.rows[1][1], "café");
}

#[test]
fn ragged_rows_keep_their_own_length_and_blank_lines_are_dropped() {
    let table = read_table(&fixture("ragged.csv")).unwrap();
    let lengths: Vec<usize> = table.rows.iter().map(Vec::len).collect();
    assert_eq!(lengths, vec![3, 2, 4, 1]);
    assert_eq!(table.rows[2][3], "extra");
}

#[test]
fn a_binary_file_is_not_text() {
    assert_eq!(
        read_table(&fixture("binary.csv")),
        Err(ExchangeError::NotText)
    );
}

#[test]
fn a_file_over_the_size_limit_is_refused_before_reading() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.csv");
    // Zero bytes would be NotText if they were read, so TooLarge shows they were not.
    let file = fs::File::create(&path).unwrap();
    file.set_len(MAX_TABLE_BYTES + 1).unwrap();
    assert_eq!(read_table(&path), Err(ExchangeError::TooLarge));
}

#[test]
fn a_table_over_the_row_limit_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rows.csv");
    fs::write(&path, "a,b\n".repeat(MAX_TABLE_ROWS)).unwrap();
    assert_eq!(read_table(&path).unwrap().rows.len(), MAX_TABLE_ROWS);
    fs::write(&path, "a,b\n".repeat(MAX_TABLE_ROWS + 1)).unwrap();
    assert_eq!(read_table(&path), Err(ExchangeError::TooLarge));
}

#[test]
fn a_folder_or_a_device_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(read_table(dir.path()), Err(ExchangeError::Io(_))));
    #[cfg(unix)]
    {
        let fifo = dir.path().join("pipe.csv");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        // Opening a pipe with no writer would wait forever.
        assert!(matches!(read_table(&fifo), Err(ExchangeError::Io(_))));
    }
}

#[test]
fn the_delimiter_is_the_one_every_line_has() {
    assert_eq!(sniff_delimiter("a;b,c\n1;2,3\n4;5"), Delimiter::Semicolon);
    assert_eq!(sniff_delimiter("a,b\n1,2\n3,4"), Delimiter::Comma);
    // One line without the mark rules it out.
    assert_eq!(sniff_delimiter("a,b\n1,2\n3"), Delimiter::Comma);
    assert_eq!(sniff_delimiter("just words\nmore words"), Delimiter::Comma);
    assert_eq!(sniff_delimiter(""), Delimiter::Comma);
    // A tie goes to Tab, then Semicolon, then Comma.
    assert_eq!(sniff_delimiter("a\tb;c,d\n1\t2;3,4"), Delimiter::Tab);
    assert_eq!(sniff_delimiter("a;b,c\n1;2,3"), Delimiter::Semicolon);
    // Marks inside quotes do not count.
    assert_eq!(
        sniff_delimiter("\"a;b;c\",d\n\"1;2;3\",4"),
        Delimiter::Comma
    );
    // Blank lines are not looked at.
    assert_eq!(sniff_delimiter("\n\na\tb\n\n1\t2\n"), Delimiter::Tab);
}

#[test]
fn a_written_csv_reads_back_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.csv");
    let table = Table {
        delimiter: Delimiter::Comma,
        rows: vec![
            cells(&["TIME", "LABEL", "NOTE"]),
            cells(&["00:00:01:00", "Hello, world", "She said \"go\""]),
            cells(&["00:00:02:00", "Đèn mở màn", "first\nsecond"]),
        ],
    };
    write_table(&path, &table, true, false).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert_eq!(&bytes[..3], b"\xEF\xBB\xBF");
    let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
    assert!(text.starts_with("TIME,LABEL,NOTE\r\n"));
    assert!(text.contains("\"Hello, world\""));
    assert!(text.contains("\"She said \"\"go\"\"\""));
    assert!(text.ends_with("\r\n"));
    assert_eq!(read_table(&path).unwrap(), table);
}

#[test]
fn a_written_tab_file_has_no_tab_or_newline_inside_a_cell() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.txt");
    let table = Table {
        delimiter: Delimiter::Tab,
        rows: vec![
            cells(&["TIME", "LABEL"]),
            cells(&["00:00:01:00", "a\tb"]),
            cells(&["00:00:02:00", "c\nd"]),
            cells(&["00:00:03:00", "e\r\nf \"g\""]),
        ],
    };
    write_table(&path, &table, false, false).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert_ne!(&bytes[..3], b"\xEF\xBB\xBF");
    let text = String::from_utf8(bytes).unwrap();
    assert_eq!(
        text,
        "TIME\tLABEL\n00:00:01:00\ta b\n00:00:02:00\tc d\n00:00:03:00\t\"e f \"\"g\"\"\"\n"
    );
    let back = read_table(&path).unwrap();
    assert_eq!(back.delimiter, Delimiter::Tab);
    assert_eq!(back.rows[3], cells(&["00:00:03:00", "e f \"g\""]));
}

#[test]
fn writing_as_new_refuses_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.csv");
    let table = Table {
        delimiter: Delimiter::Comma,
        rows: vec![cells(&["new"])],
    };
    fs::write(&path, "old").unwrap();
    assert_eq!(
        write_table(&path, &table, false, true),
        Err(ExchangeError::Exists)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "old");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    write_table(&path, &table, false, false).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "new\r\n");
    let fresh = dir.path().join("fresh.csv");
    write_table(&fresh, &table, false, true).unwrap();
    assert!(fresh.exists());
}

#[test]
fn a_failed_write_leaves_the_old_file() {
    let dir = tempfile::tempdir().unwrap();
    let table = Table {
        delimiter: Delimiter::Comma,
        rows: vec![cells(&["new"])],
    };
    // A folder cannot be replaced by a file, so the final rename fails.
    let target = dir.path().join("out.csv");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep.txt"), "old").unwrap();
    assert!(matches!(
        write_table(&target, &table, false, false),
        Err(ExchangeError::Io(_))
    ));
    assert_eq!(fs::read_to_string(target.join("keep.txt")).unwrap(), "old");
    // Nothing is left beside it: no temporary file.
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

    // A folder that is not there fails without leaving anything either.
    let missing = dir.path().join("no-such-folder").join("out.csv");
    assert!(matches!(
        write_table(&missing, &table, false, false),
        Err(ExchangeError::Io(_))
    ));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn a_written_tab_file_reads_back_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.txt");
    let table = Table {
        delimiter: Delimiter::Tab,
        rows: vec![
            cells(&["\"Open", "He said \"go\"", "\"quoted\""]),
            cells(&["plain", "", "Đèn \"mở\" màn"]),
            cells(&["a", "b", "c"]),
        ],
    };
    write_table(&path, &table, false, false).unwrap();
    // Only a cell with a quote in it is wrapped; the others stay as they are.
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "\"\"\"Open\"\t\"He said \"\"go\"\"\"\t\"\"\"quoted\"\"\"\n\
         plain\t\t\"Đèn \"\"mở\"\" màn\"\n\
         a\tb\tc\n"
    );
    assert_eq!(read_table(&path).unwrap(), table);
}

#[test]
fn a_tab_file_from_a_spreadsheet_keeps_a_quoted_cell_whole() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheet.txt");
    fs::write(&path, "a\t\"b\tc\"\td\n").unwrap();
    let table = read_table(&path).unwrap();
    assert_eq!(table.delimiter, Delimiter::Tab);
    assert_eq!(table.rows, vec![cells(&["a", "b\tc", "d"])]);
}
