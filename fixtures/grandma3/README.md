Timecode files that grandMA3 onPC 2.5.1.1 exported with `Export Timecode`, kept as it wrote them
(UTF-8 with a byte-order mark).

- `onpc-timecode.xml`: a timecode made on onPC itself, with a 1 h offset and a marker. Its
  tracks are an empty one, one on sequence "Default" (Go+ without a cue, Go+ to cue 3.5 with a
  fade, Goto to the named cue 2, and a second time range from 2:00) and one on sequence 2 (a Go+
  without a cue).
- `cuebo-25fps-roundtrip.xml`: a file Cuebo wrote for a 25 fps track with a 1 h offset (cues 1,
  3.5, 4 and 5 on "Bài 1"), imported into onPC and exported again.
- `cuebo-30fps-roundtrip.xml`: the same for a 30 fps track with no offset (cue 1 on "Bài 2").
