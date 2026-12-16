Sample tables for the `cuebo-exchange` tests. Every file is generated for this project.

- `plain.csv`: comma-separated, with a header and an empty last cell.
- `excel-semicolon-bom.csv`: semicolons, a UTF-8 byte-order mark and Vietnamese text, as a spreadsheet writes it.
- `quoted.csv`: cells with a comma, doubled quotes and a line break inside quotes.
- `utf16le.txt`: tab-separated UTF-16 little-endian with a byte-order mark.
- `latin1.csv`: one byte (0xE9) that is not valid UTF-8, read as Latin-1.
- `ragged.csv`: rows that are short or long, a blank line and a row of empty cells.
- `binary.csv`: 512 bytes of noise with NUL bytes, which is not text.
- `reaper-markers.csv`: Reaper markers in the layout read off the screenshot of the Region/Marker Manager window in the Reaper v7.86 User Guide, written by hand; to be replaced by a file Reaper itself exports if the real one differs.
- `chamsys-magicq.csv`: the file layout ChamSys MagicQ imports (a header line, then time as `hh:mm:ss.cc`, name, comment and an empty options cell), as `chamsysRows` writes it; imported into MagicQ 1.9.8.3 in Task 3 of plan 8.

The text fixtures use LF line ends because the repository normalises line ends of text files; CRLF is covered by the write-then-read test.
