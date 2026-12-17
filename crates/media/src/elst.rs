//! The edit list of an MP4 file's sound track: symphonia reads it and then ignores it, so an
//! AAC track would play its encoder's priming and come out late against the picture.

use std::io::{self, Read, Seek, SeekFrom};

/// In ticks of the sound track's timescale, which for AAC is usually its sample rate; `decode`
/// scales them to the rate it decodes at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    /// Decoded frames to drop from the start: the encoder's priming.
    pub skip_frames: u64,
    /// Silent frames to play before the sound, from empty edits.
    pub delay_frames: u64,
}

// A file that claims a longer edit than this is damaged.
const MAX_EDIT_SECONDS: u64 = 3600;
// More boxes than this in one container is not a file worth reading the edit of.
const MAX_CHILDREN: usize = 1024;

struct Header {
    kind: [u8; 4],
    body: u64,
    end: u64,
}

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "damaged MP4 box")
}

fn read_u32(file: &mut impl Read) -> io::Result<u32> {
    let mut bytes = [0; 4];
    file.read_exact(&mut bytes)?;
    Ok(u32::from_be_bytes(bytes))
}

fn read_u64(file: &mut impl Read) -> io::Result<u64> {
    let mut bytes = [0; 8];
    file.read_exact(&mut bytes)?;
    Ok(u64::from_be_bytes(bytes))
}

fn children(file: &mut (impl Read + Seek), start: u64, end: u64) -> io::Result<Vec<Header>> {
    let mut found = Vec::new();
    let mut at = start;
    while end.saturating_sub(at) >= 8 && found.len() < MAX_CHILDREN {
        file.seek(SeekFrom::Start(at))?;
        let size = read_u32(file)?;
        let mut kind = [0; 4];
        file.read_exact(&mut kind)?;
        let (body, size) = match size {
            0 => (at + 8, end - at),
            1 => (at + 16, read_u64(file)?),
            size => (at + 8, u64::from(size)),
        };
        let box_end = at.checked_add(size).ok_or_else(damaged)?;
        if box_end < body {
            return Err(damaged());
        }
        // A cut file keeps the boxes before the cut: `moov` is often first.
        if box_end > end {
            break;
        }
        found.push(Header {
            kind,
            body,
            end: box_end,
        });
        at = box_end;
    }
    Ok(found)
}

fn child<'a>(boxes: &'a [Header], kind: &[u8; 4]) -> Option<&'a Header> {
    boxes.iter().find(|header| &header.kind == kind)
}

fn full_box(file: &mut (impl Read + Seek), header: &Header, needed: u64) -> io::Result<u8> {
    if header.end - header.body < 4 + needed {
        return Err(damaged());
    }
    file.seek(SeekFrom::Start(header.body))?;
    Ok((read_u32(file)? >> 24) as u8)
}

fn timing(file: &mut (impl Read + Seek), header: &Header) -> io::Result<(u64, u64)> {
    let version = full_box(file, header, 16)?;
    if version == 1 {
        if header.end - header.body < 4 + 28 {
            return Err(damaged());
        }
        file.seek(SeekFrom::Current(16))?;
        let scale = read_u32(file)?;
        Ok((u64::from(scale), read_u64(file)?))
    } else {
        file.seek(SeekFrom::Current(8))?;
        let scale = read_u32(file)?;
        Ok((u64::from(scale), u64::from(read_u32(file)?)))
    }
}

/// The empty time before the first edit, in movie units, and the media time it starts at.
/// `None` for an edit list Cuebo does not follow.
fn first_edit(file: &mut (impl Read + Seek), header: &Header) -> io::Result<Option<(u64, u64)>> {
    let version = full_box(file, header, 4)?;
    let count = u64::from(read_u32(file)?);
    let entry = if version == 1 { 20 } else { 12 };
    if count.saturating_mul(entry) > header.end - header.body - 8 {
        return Err(damaged());
    }
    let mut empty = 0u64;
    for _ in 0..count {
        let (duration, media_time) = if version == 1 {
            (read_u64(file)?, read_u64(file)? as i64)
        } else {
            (
                u64::from(read_u32(file)?),
                i64::from(read_u32(file)? as i32),
            )
        };
        read_u32(file)?;
        match media_time {
            -1 => empty = empty.saturating_add(duration),
            time if time < 0 => return Ok(None),
            time => return Ok(Some((empty, time as u64))),
        }
    }
    Ok(None)
}

struct SoundTrack {
    scale: u64,
    duration: u64,
    edit: Option<(u64, u64)>,
}

fn sound_track(file: &mut (impl Read + Seek), trak: &Header) -> io::Result<Option<SoundTrack>> {
    let boxes = children(file, trak.body, trak.end)?;
    let Some(mdia) = child(&boxes, b"mdia") else {
        return Ok(None);
    };
    let media = children(file, mdia.body, mdia.end)?;
    let (Some(hdlr), Some(mdhd)) = (child(&media, b"hdlr"), child(&media, b"mdhd")) else {
        return Ok(None);
    };
    full_box(file, hdlr, 8)?;
    read_u32(file)?;
    if read_u32(file)?.to_be_bytes() != *b"soun" {
        return Ok(None);
    }
    let (scale, duration) = timing(file, mdhd)?;
    let edit = match child(&boxes, b"edts") {
        Some(edts) => match child(&children(file, edts.body, edts.end)?, b"elst") {
            Some(elst) => first_edit(file, elst)?,
            None => None,
        },
        None => None,
    };
    Ok(Some(SoundTrack {
        scale,
        duration,
        edit,
    }))
}

/// The edit of the first sound track. `None` when the file has no sound track, no edit list, or
/// one that does not make sense.
pub fn audio_edit(file: &mut (impl Read + Seek)) -> io::Result<Option<Edit>> {
    Ok(track_edit(file)?.map(|(edit, _)| edit))
}

/// As `audio_edit`, in frames at `rate`.
pub(crate) fn audio_edit_at(file: &mut (impl Read + Seek), rate: u32) -> io::Result<Option<Edit>> {
    let rescale = |ticks: u64, scale: u64| {
        let rate = u128::from(rate);
        let scale = u128::from(scale);
        // At most an hour of ticks, so an hour of frames fits.
        ((u128::from(ticks) * rate + scale / 2) / scale) as u64
    };
    Ok(track_edit(file)?.map(|(edit, scale)| Edit {
        skip_frames: rescale(edit.skip_frames, scale),
        delay_frames: rescale(edit.delay_frames, scale),
    }))
}

fn track_edit(file: &mut (impl Read + Seek)) -> io::Result<Option<(Edit, u64)>> {
    let end = file.seek(SeekFrom::End(0))?;
    let top = children(file, 0, end)?;
    let Some(moov) = child(&top, b"moov") else {
        return Ok(None);
    };
    let boxes = children(file, moov.body, moov.end)?;
    let mut sound = None;
    for trak in boxes.iter().filter(|header| &header.kind == b"trak") {
        sound = sound_track(file, trak)?;
        if sound.is_some() {
            break;
        }
    }
    let Some(SoundTrack {
        scale,
        duration,
        edit: Some((empty, skip)),
    }) = sound
    else {
        return Ok(None);
    };
    let (movie_scale, movie_duration) = match child(&boxes, b"mvhd") {
        Some(mvhd) => timing(file, mvhd)?,
        None => (0, 0),
    };
    let limit = scale.saturating_mul(MAX_EDIT_SECONDS);
    // A duration of 0 is unknown, as in a fragmented file.
    let past_end = |time: u64, duration: u64| duration != 0 && time > duration;
    if scale == 0 || skip > limit || past_end(skip, duration) || past_end(empty, movie_duration) {
        return Ok(None);
    }
    let delay = if empty == 0 {
        0
    } else if movie_scale == 0 {
        return Ok(None);
    } else {
        let frames = (u128::from(empty) * u128::from(scale) + u128::from(movie_scale) / 2)
            / u128::from(movie_scale);
        match u64::try_from(frames) {
            Ok(frames) if frames <= limit => frames,
            _ => return Ok(None),
        }
    };
    let edit = Edit {
        skip_frames: skip,
        delay_frames: delay,
    };
    Ok(Some((edit, scale)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn timing_box(kind: &[u8; 4], scale: u32, duration: u32) -> Vec<u8> {
        let mut body = vec![0; 12];
        body.extend_from_slice(&scale.to_be_bytes());
        body.extend_from_slice(&duration.to_be_bytes());
        body.extend_from_slice(&[0; 8]);
        boxed(kind, &body)
    }

    fn elst(entries: &[(u32, i32)]) -> Vec<u8> {
        let mut body = vec![0; 4];
        body.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for (duration, media_time) in entries {
            body.extend_from_slice(&duration.to_be_bytes());
            body.extend_from_slice(&media_time.to_be_bytes());
            body.extend_from_slice(&[0, 1, 0, 0]);
        }
        boxed(b"elst", &body)
    }

    fn trak(handler: &[u8; 4], elst: Option<Vec<u8>>) -> Vec<u8> {
        let mut hdlr = vec![0; 8];
        hdlr.extend_from_slice(handler);
        hdlr.extend_from_slice(&[0; 13]);
        let mdia = [timing_box(b"mdhd", 48_000, 144_000), boxed(b"hdlr", &hdlr)].concat();
        let mut body = Vec::new();
        if let Some(elst) = elst {
            body.extend(boxed(b"edts", &elst));
        }
        body.extend(boxed(b"mdia", &mdia));
        boxed(b"trak", &body)
    }

    fn movie(traks: &[Vec<u8>]) -> Vec<u8> {
        let mut moov = timing_box(b"mvhd", 1000, 3000);
        for trak in traks {
            moov.extend_from_slice(trak);
        }
        [boxed(b"ftyp", b"isom"), boxed(b"moov", &moov)].concat()
    }

    fn edit(bytes: Vec<u8>) -> io::Result<Option<Edit>> {
        audio_edit(&mut Cursor::new(bytes))
    }

    #[test]
    fn empty_edit_delays_audio() {
        let file = movie(&[trak(b"soun", Some(elst(&[(500, -1), (3000, 1024)])))]);
        let delayed = Edit {
            skip_frames: 1024,
            delay_frames: 24_000,
        };
        assert_eq!(edit(file).unwrap(), Some(delayed));
    }

    #[test]
    fn the_sound_track_is_read_past_a_video_track() {
        let file = movie(&[
            trak(b"vide", Some(elst(&[(3000, 2048)]))),
            trak(b"soun", Some(elst(&[(3000, 1024)]))),
        ]);
        assert_eq!(edit(file).unwrap().unwrap().skip_frames, 1024);
    }

    #[test]
    fn no_edit_list_or_no_sound_is_none() {
        assert_eq!(edit(movie(&[trak(b"soun", None)])).unwrap(), None);
        let video = movie(&[trak(b"vide", Some(elst(&[(3000, 1024)])))]);
        assert_eq!(edit(video).unwrap(), None);
        assert!(!matches!(edit(b"RIFF\0\0\0\0WAVE".to_vec()), Ok(Some(_))));
        assert_eq!(edit(Vec::new()).unwrap(), None);
    }

    #[test]
    fn a_strange_edit_list_is_none() {
        for entries in [
            vec![],
            vec![(500, -1)],
            vec![(3000, -2)],
            vec![(3000, 144_001)],
            vec![(3001, -1), (3000, 0)],
        ] {
            let file = movie(&[trak(b"soun", Some(elst(&entries)))]);
            assert_eq!(edit(file).unwrap(), None, "{entries:?}");
        }
    }

    #[test]
    fn a_cut_or_lying_file_is_an_error_or_none_never_a_panic() {
        let file = movie(&[trak(b"soun", Some(elst(&[(500, -1), (3000, 1024)])))]);
        for length in 0..file.len() {
            let _ = edit(file[..length].to_vec());
        }
        let count = file.windows(4).position(|w| w == b"elst").unwrap() + 8;
        let mut lying = file.clone();
        lying[count..count + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(edit(lying).is_err());
        let mut huge = file;
        huge[0..4].copy_from_slice(&1u32.to_be_bytes());
        assert!(!matches!(edit(huge), Ok(Some(_))));
    }

    #[test]
    fn a_file_cut_after_its_moov_keeps_the_edit() {
        let mut file = movie(&[trak(b"soun", Some(elst(&[(3000, 1024)])))]);
        file.extend(boxed(b"mdat", &[0; 100]));
        file.truncate(file.len() - 50);
        assert_eq!(edit(file).unwrap().unwrap().skip_frames, 1024);
    }
}
