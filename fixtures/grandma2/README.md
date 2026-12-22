Files that grandMA2 onPC 3.9.63.11 exported with `Export Timecode` and `Export Sequence`, kept as it
wrote them (UTF-8 with a byte-order mark, tabs, no newline at the end).

- `onpc-timecode.xml`: a timecode recorded on onPC, on sequence "Cuebo track 1" at executor 1.1:
  `Goto` cue 1 at 5 s, a `Go` at 30 s, `Goto` cue 2.5 "Verse 2" at 1:05.5 and `Goto` cue 3 at 1 h.
- `onpc-timecode-25fps.xml`: the same timecode with its frame format set to 25 FPS. The times do
  not change: they are thirtieths of a second.
- `onpc-empty.xml`: a timecode with no track.
- `onpc-sequence.xml`: that sequence (cues 1, 2.5 and 3), as `Export Sequence` writes it.
- `cuebo-25fps-roundtrip.xml` and `cuebo-sequence-roundtrip.xml`: the timecode and the sequence
  Cuebo wrote for "Bài 3", the third track of a project, at 25 fps (cues 1 "Mở đầu", 2.5 with no
  name and 4 "Kết"), imported into onPC and exported again. onPC names the cue without a name
  `Cue 2.5`.
