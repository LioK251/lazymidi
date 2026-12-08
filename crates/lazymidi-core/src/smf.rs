//! Standard MIDI Files. Event times are absolute ticks within their track.

use crate::Result;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Smf {
    pub format: u16,
    /// Positive values are ticks per quarter note. Negative values encode SMPTE timing.
    pub division: i16,
    pub tracks: Vec<Vec<Event>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub tick: u64,
    pub kind: EventKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// The status includes the channel in its low nibble.
    Channel {
        status: u8,
        data: Vec<u8>,
    },
    Meta {
        kind: u8,
        data: Vec<u8>,
    },
    /// An F0 packet or F7 escape/continuation, with its SMF payload unchanged.
    SysEx {
        status: u8,
        data: Vec<u8>,
    },
}

fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Result<&'a [u8]> {
    let (data, rest) = bytes
        .split_at_checked(count)
        .ok_or("Truncated MIDI file.")?;
    *bytes = rest;
    Ok(data)
}

fn byte(bytes: &mut &[u8]) -> Result<u8> {
    Ok(take(bytes, 1)?[0])
}

fn read_vlq(bytes: &mut &[u8]) -> Result<u32> {
    let mut value = 0;
    for _ in 0..4 {
        let n = byte(bytes)?;
        value = (value << 7) | u32::from(n & 0x7f);
        if n & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("MIDI variable-length quantity exceeds four bytes.".into())
}

fn write_vlq(out: &mut Vec<u8>, value: u64) -> Result<()> {
    if value > 0x0fff_ffff {
        return Err("MIDI variable-length quantity exceeds four bytes.".into());
    }
    for shift in [21, 14, 7] {
        if value >> shift != 0 {
            out.push(((value >> shift) as u8 & 0x7f) | 0x80);
        }
    }
    out.push(value as u8 & 0x7f);
    Ok(())
}

fn chunk<'a>(bytes: &mut &'a [u8]) -> Result<(&'a [u8], &'a [u8])> {
    let id = take(bytes, 4)?;
    let len = u32::from_be_bytes(take(bytes, 4)?.try_into().unwrap());
    Ok((id, take(bytes, len as usize)?))
}

fn channel_len(status: u8) -> Result<usize> {
    match status >> 4 {
        0xc | 0xd => Ok(1),
        0x8..=0xb | 0xe => Ok(2),
        _ => Err("Invalid MIDI channel status.".into()),
    }
}

fn valid_meta(kind: u8, data: &[u8]) -> Result<()> {
    let expected = match kind {
        0x00 | 0x59 => 2,
        0x20 | 0x21 => 1,
        0x2f => 0,
        0x51 => 3,
        0x54 => 5,
        0x58 => 4,
        _ => return Ok(()),
    };
    if data.len() < expected || kind == 0x2f && !data.is_empty() {
        return Err("Invalid MIDI metadata length.".into());
    }
    Ok(())
}

fn header_valid(format: u16, division: i16, tracks: usize) -> Result<()> {
    if format > 2 || tracks == 0 || tracks > u16::MAX as usize || format == 0 && tracks != 1 {
        return Err("Invalid MIDI format or track count.".into());
    }
    let [fps, ticks] = division.to_be_bytes();
    if division == 0 || division < 0 && (!matches!(fps as i8, -24 | -25 | -29 | -30) || ticks == 0)
    {
        return Err("Invalid MIDI time division.".into());
    }
    Ok(())
}

fn parse_track(mut bytes: &[u8]) -> Result<Vec<Event>> {
    let mut events = Vec::new();
    let mut tick = 0u64;
    let mut running = None;
    while !bytes.is_empty() {
        tick = tick
            .checked_add(u64::from(read_vlq(&mut bytes)?))
            .ok_or("MIDI tick overflow.")?;
        let first = *bytes.first().ok_or("Missing MIDI event.")?;
        let status = if first & 0x80 != 0 {
            byte(&mut bytes)?
        } else {
            running.ok_or("Missing MIDI running status.")?
        };
        let kind = match status {
            0x80..=0xef => {
                let data = take(&mut bytes, channel_len(status)?)?;
                if data.iter().any(|b| b & 0x80 != 0) {
                    return Err("Invalid MIDI channel data.".into());
                }
                running = Some(status);
                EventKind::Channel {
                    status,
                    data: data.to_vec(),
                }
            }
            0xff => {
                let kind = byte(&mut bytes)?;
                let len = read_vlq(&mut bytes)? as usize;
                let data = take(&mut bytes, len)?;
                valid_meta(kind, data)?;
                // Like mido, accept legacy files that resume channel running status after metadata.
                EventKind::Meta {
                    kind,
                    data: data.to_vec(),
                }
            }
            0xf0 | 0xf7 => {
                running = None;
                let len = read_vlq(&mut bytes)? as usize;
                EventKind::SysEx {
                    status,
                    data: take(&mut bytes, len)?.to_vec(),
                }
            }
            _ => return Err("Unsupported system status in MIDI track.".into()),
        };
        events.push(Event { tick, kind });
    }
    Ok(events)
}

impl Smf {
    pub fn parse(mut bytes: &[u8]) -> Result<Self> {
        let (id, header) = chunk(&mut bytes)?;
        if id != b"MThd" || header.len() < 6 {
            return Err("Invalid MIDI header.".into());
        }
        let format = u16::from_be_bytes([header[0], header[1]]);
        let count = u16::from_be_bytes([header[2], header[3]]) as usize;
        let division = i16::from_be_bytes([header[4], header[5]]);
        header_valid(format, division, count)?;
        let mut tracks = Vec::new();
        while tracks.len() < count {
            let (id, data) = chunk(&mut bytes)?;
            if id == b"MTrk" {
                tracks.push(parse_track(data)?);
            }
        }
        Ok(Self {
            format,
            division,
            tracks,
        })
    }

    pub fn filtered(&self, keep: impl Fn(usize, u8) -> bool) -> Self {
        let tracks = self
            .tracks
            .iter()
            .enumerate()
            .map(|(index, track)| {
                track
                    .iter()
                    .filter(|event| match &event.kind {
                        EventKind::Channel { status, .. } => keep(index, status & 0x0f),
                        _ => true,
                    })
                    .cloned()
                    .collect()
            })
            .collect();
        Self {
            format: self.format,
            division: self.division,
            tracks,
        }
    }

    pub fn write(&self) -> Result<Vec<u8>> {
        header_valid(self.format, self.division, self.tracks.len())?;
        let mut out = b"MThd\0\0\0\x06".to_vec();
        out.extend(self.format.to_be_bytes());
        out.extend((self.tracks.len() as u16).to_be_bytes());
        out.extend(self.division.to_be_bytes());
        for track in &self.tracks {
            out.extend(b"MTrk\0\0\0\0");
            let start = out.len();
            let mut tick = 0;
            for event in track {
                write_vlq(
                    &mut out,
                    event
                        .tick
                        .checked_sub(tick)
                        .ok_or("MIDI track events are out of order.")?,
                )?;
                tick = event.tick;
                match &event.kind {
                    EventKind::Channel { status, data } => {
                        if data.len() != channel_len(*status)? || data.iter().any(|b| b & 0x80 != 0)
                        {
                            return Err("Invalid MIDI channel data.".into());
                        }
                        out.push(*status);
                        out.extend(data);
                    }
                    EventKind::Meta { kind, data } => {
                        valid_meta(*kind, data)?;
                        out.extend([0xff, *kind]);
                        write_vlq(&mut out, data.len() as u64)?;
                        out.extend(data);
                    }
                    EventKind::SysEx { status, data } => {
                        if !matches!(status, 0xf0 | 0xf7) {
                            return Err("Invalid MIDI SysEx status.".into());
                        }
                        out.push(*status);
                        write_vlq(&mut out, data.len() as u64)?;
                        out.extend(data);
                    }
                }
            }
            if !track
                .last()
                .is_some_and(|e| matches!(e.kind, EventKind::Meta { kind: 0x2f, .. }))
            {
                out.extend([0, 0xff, 0x2f, 0]);
            }
            let size = u32::try_from(out.len() - start).map_err(|_| "MIDI track exceeds 4 GiB.")?;
            out[start - 4..start].copy_from_slice(&size.to_be_bytes());
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(bytes: &[u8]) -> Vec<u8> {
        let mut file = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
        file.extend((bytes.len() as u32).to_be_bytes());
        file.extend(bytes);
        file
    }

    #[test]
    fn running_status_filter_keeps_metadata_sysex_and_original_timing() {
        let bytes = track(&[
            0, 0xc0, 4, 0, 0x90, 60, 61, 0x81, 0, 62, 75, 0, 0xb1, 64, 127, 0, 0xff, 0x7f, 2, 0xff,
            0x82, 1, 0xf0, 3, 0x43, 0, 0xf7, 2, 0xf7, 1, 0xf8, 0, 0xe0, 0, 64, 0, 0xff, 0x2f, 0,
        ]);
        let smf = Smf::parse(&bytes).unwrap();
        assert_eq!(smf.tracks[0][2].tick, 128);
        assert_eq!(Smf::parse(&smf.write().unwrap()).unwrap(), smf);
        let selected = smf.filtered(|i, channel| i == 0 && channel == 1);
        assert_eq!(selected.tracks[0].len(), 5);
        assert_eq!(selected.tracks[0][0].tick, 128);
        assert_eq!(selected.tracks[0][4].tick, 131);
        assert_eq!(Smf::parse(&selected.write().unwrap()).unwrap(), selected);
    }

    #[test]
    fn malformed_and_truncated_events_fail_without_consuming_another_track() {
        for data in [
            &[0, 60, 2][..],
            &[0, 0x90, 60],
            &[0, 0x90, 60, 0xff],
            &[0, 0xff, 0x51, 2, 1, 2],
            &[0, 0xff, 1, 0x81, 0],
            &[0xff, 0xff, 0xff, 0xff, 0, 0xff, 0x2f, 0],
        ] {
            assert!(Smf::parse(&track(data)).is_err(), "{data:?}");
        }
        let valid = track(&[0, 0xff, 0x2f, 0]);
        for len in 0..valid.len() {
            assert!(Smf::parse(&valid[..len]).is_err());
        }
    }
}
