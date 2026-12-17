# The `.cuebo` project file

A Cuebo project is one UTF-8 JSON file with the `.cuebo` extension. It holds tracks,
cue types and cues. It does not hold audio: tracks point at audio files by path.

The code that reads and writes it is the `cuebo-project` crate (`crates/project`). A
complete example of the current version is `fixtures/project-v8.cuebo`; the version 1 to 7
files ([`fixtures/project-v7.cuebo`](../fixtures/project-v7.cuebo) among them) are kept to test
that old files still open.

## Shape

```json
{
  "format": "cuebo-project",
  "schemaVersion": 8,
  "tracks": [ … ],
  "cueTypes": [ … ],
  "cues": [ … ],
  "cueTypeVisibility": "perTrack"
}
```

| Field | Type | Notes |
|---|---|---|
| `format` | string | Always `"cuebo-project"`. A file without it is not a Cuebo project. |
| `schemaVersion` | whole number ≥ 1 | `8` today. See [Versions](#versions). |
| `tracks` | list of [track](#track) | In show order. |
| `cueTypes` | list of [cue type](#cue-type) | In display order. |
| `cues` | list of [cue](#cue) | |
| `cueTypeVisibility` | string | Where cue types are shown or hidden. `"perTrack"`: each track hides the types in its own `hiddenCueTypes`, and the `hidden` of a cue type is not read. `"project"`: a type is hidden on every track when its `hidden` is true, and `hiddenCueTypes` is not read. A new project is `"perTrack"`. Any other value makes the file invalid. Added in version 7. |

Every field is required, except the ones that may be `null` (`relativePath`, the three
`media` slots, `number`, `fadeUp`, `fadeDown`, `endOfTrack`): leaving one of those out means `null`.
`offsetSeconds`, `hidden` and `gainDb` of a media reference may be left out too, and read as `0`,
`false` and `0`. `muted` left out reads as `false` in `main` and `true` in `aux1` and `aux2`,
whatever the file's version, so that a video of an older file stays silent; a `muted` that is
`null` or not a boolean makes the file invalid.
`cueTypeVisibility` may be left out and reads as `"project"`, and `hiddenCueTypes` of a track
reads as empty.
A missing required field makes the file invalid. Cuebo always writes every field.
Fields Cuebo does not know are ignored when the file is read and are not written back.

### Track

```json
{
  "id": "track-1",
  "name": "Mở màn",
  "color": "#4C8DFF",
  "media": {
    "main": {
      "relativePath": "audio/Mở màn.wav",
      "absolutePath": "/shows/demo/audio/Mở màn.wav",
      "offsetSeconds": 0.0,
      "hidden": false,
      "gainDb": -6.0,
      "muted": false
    },
    "aux1": {
      "relativePath": "video/Mở màn.mp4",
      "absolutePath": "/shows/demo/video/Mở màn.mp4",
      "offsetSeconds": -2.5,
      "hidden": false,
      "gainDb": -12.5,
      "muted": false
    },
    "aux2": null
  },
  "frameRate": "30",
  "offsetFrames": 108000,
  "preRollSeconds": 0.0,
  "endOfTrack": "playNext",
  "ltcChannels": [],
  "hiddenCueTypes": ["type-sound", "type-standby"]
}
```

| Field | Type | Notes |
|---|---|---|
| `id` | string | Not empty, unique among tracks. The app writes UUIDs. |
| `name` | string | |
| `color` | string | `#RRGGBB`. |
| `media` | object | Three slots: `main`, `aux1`, `aux2`, shown in the app as the music, **Media 2** and **Media 3**. Each is `null` or a [media reference](#media-reference). `main` is the music; `aux1` and `aux2` hold video or audio, whose sound plays with the music. |
| `frameRate` | string | `"24"`, `"25"`, `"29.97"` (drop-frame) or `"30"`. |
| `offsetFrames` | whole number ≥ 0 | The timecode at the first sample of the audio, as a count of frames since `00:00:00:00` at the track's rate. Must be less than the frames in 24 hours. |
| `preRollSeconds` | number | 0 to 3600. |
| `endOfTrack` | string or `null` | What the track does when it ends: `"stop"`, `"playNext"` (play the next track, which is the one after it in `tracks`) or `"advance"` (go to the next track and wait at the start of its pre-roll). `null` follows the app's setting, which is `"stop"` at first. Any other value makes the file invalid. Added in version 2. |
| `ltcChannels` | list of whole numbers | The channels of the audio file that carry LTC, counted from 0, in any order. Cuebo leaves them out of the music, the waveform and an exported audio file. Empty (`[]`) when the file has no LTC, or the track uses every channel as music. A number for a channel the file does not have is ignored. Added in version 4. |
| `hiddenCueTypes` | list of strings | The ids of the cue types hidden on this track, read only when `cueTypeVisibility` is `"perTrack"`. An id that is not a cue type, or one given twice, is dropped when the file is read, and the list is written in the order of `cueTypes`. Added in version 7. |

`offsetFrames` counts real frames, not the digits of the timecode. At 30 fps,
`01:00:00:00` is 108000. At 29.97 drop-frame it is 107892, because drop-frame skips
108 frame *numbers* in an hour.

Frames in 24 hours: 2 073 600 at 24 fps, 2 160 000 at 25, 2 589 408 at 29.97
drop-frame, 2 592 000 at 30.

### Media reference

```json
{
  "relativePath": "video/Mở màn.mp4",
  "absolutePath": "/shows/demo/video/Mở màn.mp4",
  "offsetSeconds": -2.5,
  "hidden": false,
  "gainDb": -12.5,
  "muted": false
}
```

| Field | Type | Notes |
|---|---|---|
| `relativePath` | string or `null` | The file as seen from the project file's folder, with `/` separators on every system. May start with `../`. `null` when the two share no root, such as different drives on Windows. |
| `absolutePath` | string | The full path the file had when the project was last saved, in the spelling of the system that saved it. |
| `offsetSeconds` | number | Where the slot starts against the music, in seconds: positive starts it later, negative earlier. It moves both the picture and the sound. A finite number from −3600 to 3600; always `0` in `main`. Another value makes the file invalid. Added in version 6. |
| `hidden` | boolean | The slot's video is not shown in the video area or the video window: with Media 2 (`aux1`) hidden or holding an audio file, a video in Media 3 (`aux2`) is shown. It does not change the sound. Always `false` in `main`; another value there makes the file invalid. Added in version 6. |
| `gainDb` | number | The volume of the slot's sound, in dB: from −60 (silent) to 0. Left out, it reads as `0`. Another value makes the file invalid. Added in version 8. |
| `muted` | boolean | The slot's sound is not played. Always `false` in `main`; another value there makes the file invalid. Left out, it reads as `true` in `aux1` and `aux2`, which played no sound before version 8, and `false` in `main`, in a file of any version; `null` or a value that is not a boolean makes the file invalid. Added in version 8. |

How Cuebo finds the file on opening a project:

1. `relativePath`, joined to the folder of the project file.
2. `absolutePath`.

Each is tried as written and in both Unicode spellings (composed and decomposed),
because macOS and other systems disagree on how to store accented names. The first
that exists wins. If neither does, the track is kept and shown as missing its file.

On saving, `relativePath` is worked out again from where the file is now. A file that
cannot be found keeps the `relativePath` it had.

On Windows, a path on a network share is tried only when the project file is on the
same `\\server\share`, and device paths (`\\.\…`, `\\?\GLOBALROOT\…`) are never tried.
A project file written by someone else therefore cannot make the computer contact a
server of their choosing.

### Cue type

```json
{ "id": "type-lighting", "name": "Lighting", "color": "#F2B33D", "hidden": false, "locked": false, "osc": "/eos/cue/{number}/fire" }
```

| Field | Type | Notes |
|---|---|---|
| `id` | string | Not empty, unique among cue types. |
| `name` | string | |
| `color` | string | `#RRGGBB`. |
| `hidden` | boolean | Hidden on every track. Read only when `cueTypeVisibility` is `"project"`. |
| `locked` | boolean | |
| `osc` | string | The OSC message a new cue of this type starts with; empty for none. At most 512 characters. Added in version 5. |

A new project has seven: Lighting, Sound, Video, Pyro, Choreo, Notes, Standby.

### Cue

```json
{
  "id": "cue-2",
  "trackId": "track-1",
  "frame": 450,
  "typeId": "type-sound",
  "label": "Intro hit",
  "number": "10.5",
  "fadeUp": 1.0,
  "fadeDown": 2.0,
  "fadeToNext": false,
  "note": "check level",
  "trigger": null,
  "osc": "",
  "command": "GO 10.5"
}
```

| Field | Type | Notes |
|---|---|---|
| `id` | string | Not empty, unique among cues. |
| `trackId` | string | The `id` of a track in this file. |
| `frame` | whole number ≥ 0 | Frames from the first sample of the track's audio, at the track's frame rate. The cue's timecode is this plus the track's `offsetFrames`. |
| `typeId` | string | The `id` of a cue type in this file. |
| `label` | string | |
| `number` | string or `null` | A string, so that `10.5` and `1A` survive. |
| `fadeUp` | number or `null` | Seconds, zero or more. |
| `fadeDown` | number or `null` | Seconds, zero or more. |
| `fadeToNext` | boolean | |
| `note` | string | |
| `trigger` | `null` or object | `null` is a TC cue, with a time of its own. Otherwise `{ "kind": "withPrevious" \| "afterPrevious", "delaySeconds": n }`: a [follow-on cue](user-guide.md#follow-on-cues). `delaySeconds` is a finite number from 0 to 3600; another value, or another `kind`, makes the file invalid. Added in version 3. |
| `osc` | string | The OSC message the cue sends; empty for none. At most 512 characters; a longer one makes the file invalid. Added in version 5. |
| `command` | string | The COMMAND text of the cue; empty for none. At most 512 characters, as `osc`. Added in version 5. |

`frame` is always the cue's position, also for a follow-on cue: Cuebo works it out from the
cue it follows when the cue or that cue changes, and writes the result. Only the app places a
follower; a reader of the file does not need to work anything out.

## Reading a file

In this order; the first failure is what the app reports.

| Check | If it fails |
|---|---|
| The file can be read | *The file could not be read or written.* |
| It is JSON (a UTF-8 byte-order mark at the start is allowed) and `format` is `"cuebo-project"` | *This is not a Cuebo project file.* |
| `schemaVersion` is a whole number of 1 or more | *This project file is damaged.* |
| `schemaVersion` is not above the version this build knows | *This project was made by a newer version of Cuebo.* |
| Every field is present with the right type, and every rule in the tables above holds | *This project file is damaged.*, with the reason |

Reading never changes the file.

## Writing a file

1. The project is checked against the same rules. A project that breaks them is not
   written.
2. The text is written to a temporary file in the same folder and flushed to disk.
3. The temporary file is renamed over the target.

So a save that fails halfway (a full disk, a pulled drive) leaves the previous file as
it was. The file is pretty-printed with two spaces and ends with a newline, so it
compares well in version control.

## Versions

`schemaVersion` goes up when a file written by a new build would be misread by an old
one. An old build refuses a newer file outright, without trying to make sense of it.

- **Version 1** was the first. It had no `endOfTrack` on a track.
- **Version 2** adds `endOfTrack` to every track. Version 2 exists because a version 1
  build would drop the field when it saved, and with it the track's choice of what to do
  at its end; so a version 2 file is refused by a build that only knows version 1.
- **Version 3** adds `trigger` to every cue, for follow-on cues. Version 3 exists because a
  build that only knows version 2 would drop the field when it saved, and with it which
  cues follow which, so that moving a cue would no longer move its followers; a version 3
  file is refused by such a build.
- **Version 4** adds `ltcChannels` to every track, for audio files that carry LTC. Version 4
  exists because a build that only knows version 3 would drop the field when it saved, and
  the LTC channel would play as music again; a version 4 file is refused by such a build.
- **Version 5** adds `osc` to every cue type, and `osc` and `command` to every cue. A build
  that only knows version 4 would drop them when it saved, and with them every OSC message of
  the show; so a version 5 file is refused by such a build.
- **Version 6** adds `offsetSeconds` and `hidden` to every media reference, for the video in
  `aux1` and `aux2`. A build that only knows version 5 would drop them when it saved, and the
  video would no longer line up with the music; so a version 6 file is refused by such a build.
- **Version 7** adds `cueTypeVisibility` to the project and `hiddenCueTypes` to every track, to
  show or hide cue types for each track. A build that only knows version 6 would drop them when
  it saved, and every track would show what the cue types' own `hidden` says; so a version 7
  file is refused by such a build.
- **Version 8** adds `gainDb` and `muted` to every media reference, so the sound of `aux1` and
  `aux2`, which can now hold an audio file too, plays with the music at a volume of its own. A
  build that only knows version 7 would drop them when it saved, and every slot would play at
  full volume again; so a version 8 file is refused by such a build.

A version 1 to 7 file opens as it is: a track without `endOfTrack`, or a cue without
`trigger`, reads as `null`, a track without `ltcChannels` reads as empty, and a cue type or cue
without `osc` or `command` reads as empty text, and a media reference without `offsetSeconds` or
`hidden` reads as `0` and `false`. A file from before version 7 has no `cueTypeVisibility`, so it
opens with cue types shown or hidden for the whole project, as before, and its tracks have empty
`hiddenCueTypes`. A media reference without `gainDb` or `muted` is at full volume, and muted in
`aux1` and `aux2`, so a version 7 project sounds as it did. Cuebo always saves the file as
version 8, so an older project is upgraded the first time it is saved, with nothing else changed.
There is no downgrade: open a version 8 file in an older Cuebo and it says *This project was
made by a newer version of Cuebo.*

## Templates

A template keeps a list of cue types to start projects with. Each one is a
`<name>.cuebo-template` file in `Cuebo/Templates` under the user's Documents folder,
written the same way as a project file (temporary file, then rename):

```json
{
  "format": "cuebo-template",
  "schemaVersion": 2,
  "cueTypes": [{ "name": "Lighting", "color": "#F2B33D", "osc": "/eos/cue/{number}/fire" }]
}
```

Version 2 adds `osc` to each type ([`fixtures/template-v2.cuebo-template`](../fixtures/template-v2.cuebo-template)).
A version 1 template opens with every `osc` empty; Cuebo always writes version 2.

A template is refused as a whole when `format` differs, when `schemaVersion` is not 1 or 2,
when it has more than 200 types, when a name is empty or longer than 40 characters after
trimming, when a colour is not `#RRGGBB`, when an `osc` is longer than 512 characters, or
when the file is over 1 MiB. The file name is the
template's name; it may not contain `/ \ : * ? " < > |` or control characters, start or
end with a space or a dot, be a Windows device name (`CON`, `COM1`…), or be longer than
80 characters.

## Backups

An automatic backup is an ordinary `.cuebo` file, written whole, named
`<project> YYYY-MM-DD HH.MM.SS.cuebo` with the local date and time. Nothing in the file
marks it as a backup: Cuebo tells by the name and the folder it is in.

## Not CuePoints' format

`.cuebo` is Cuebo's own format. Cuebo does not read or write CuePoints project files.
Cues move between the two programs through CSV or TAB: **Export Cues…** and **Import
Cues…** in Cuebo (the layout is in the [user guide](user-guide.md#exporting-cues)).
