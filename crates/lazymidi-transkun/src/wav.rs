use crate::{Result, RATE};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub(crate) struct Wav {
    file: File,
    data: u64,
    pub frames: u64,
    pub channels: usize,
}

impl Wav {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        let mut header = [0; 12];
        file.read_exact(&mut header)?;
        if !matches!(&header[..4], b"RIFF" | b"RF64") || &header[8..] != b"WAVE" {
            return Err("Expected a 44.1 kHz float PCM WAV from the media decoder.".into());
        }
        let mut channels = None;
        let mut rf64_size = None;
        loop {
            let mut chunk = [0; 8];
            file.read_exact(&mut chunk)?;
            let start = file.stream_position()?;
            let size = u32::from_le_bytes(chunk[4..].try_into().unwrap());
            let size = if size == u32::MAX && &chunk[..4] == b"data" {
                rf64_size.ok_or("Missing 64-bit WAV length.")?
            } else {
                u64::from(size)
            };
            if size > length.saturating_sub(start) {
                return Err("Truncated WAV chunk.".into());
            }
            match &chunk[..4] {
                b"ds64" if size >= 28 => {
                    let mut lengths = [0; 16];
                    file.read_exact(&mut lengths)?;
                    rf64_size = Some(u64::from_le_bytes(lengths[8..].try_into().unwrap()));
                }
                b"fmt " if size >= 16 => {
                    let mut fmt = [0; 40];
                    let take = size.min(fmt.len() as u64) as usize;
                    file.read_exact(&mut fmt[..take])?;
                    let tag = u16::from_le_bytes([fmt[0], fmt[1]]);
                    let float_guid = [3, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113];
                    let is_float =
                        tag == 3 || (tag == 0xfffe && take == 40 && fmt[24..] == float_guid);
                    let channels_in_file = usize::from(u16::from_le_bytes([fmt[2], fmt[3]]));
                    let rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
                    let align = usize::from(u16::from_le_bytes([fmt[12], fmt[13]]));
                    let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
                    if !is_float
                        || rate != RATE as u32
                        || bits != 32
                        || channels_in_file == 0
                        || align != 4 * channels_in_file
                    {
                        return Err("Expected 44.1 kHz, 32-bit floating-point audio.".into());
                    }
                    channels = Some(channels_in_file);
                }
                b"data" => {
                    let channels = channels.ok_or("WAV format must precede sample data.")?;
                    let alignment = channels as u64 * 4;
                    if size == 0 || size % alignment != 0 {
                        return Err("WAV has empty or incomplete audio frames.".into());
                    }
                    return Ok(Self {
                        file,
                        data: start,
                        frames: size / alignment,
                        channels,
                    });
                }
                _ => (),
            }
            file.seek(SeekFrom::Start(start + size + (size & 1)))?;
        }
    }

    pub fn segment(&mut self, begin: u64, dest: &mut [Vec<f32>], padding: usize) -> Result<()> {
        let start = begin.saturating_sub(crate::PADDING as u64).min(self.frames);
        let end = (begin + crate::SEGMENT as u64)
            .saturating_sub(crate::PADDING as u64)
            .min(self.frames);
        let leading = (crate::PADDING as u64).saturating_sub(begin) as usize;
        for channel in dest.iter_mut() {
            channel.fill(0.0);
        }
        let block = self.channels * 4;
        self.file
            .seek(SeekFrom::Start(self.data + start * block as u64))?;
        let frames_per_read = (65536 / block).max(1);
        let mut bytes = vec![0; frames_per_read * block];
        let mut pos = padding + leading;
        let mut remaining = (end - start) as usize;
        while remaining > 0 {
            let read = remaining.min(frames_per_read);
            self.file.read_exact(&mut bytes[..read * block])?;
            for (frame_index, frame) in bytes[..read * block].chunks_exact(block).enumerate() {
                for (channel, sample) in dest.iter_mut().zip(frame.chunks_exact(4)) {
                    let value = f32::from_le_bytes(sample.try_into().unwrap());
                    if !value.is_finite() {
                        return Err("WAV contains non-finite samples.".into());
                    }
                    channel[pos + frame_index] = value;
                }
            }
            remaining -= read;
            pos += read;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn bounds_chunks_and_keeps_each_channels_samples() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&44u32.to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&3u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&(RATE as u32).to_le_bytes());
        bytes.extend_from_slice(&(RATE as u32 * 8).to_le_bytes());
        bytes.extend_from_slice(&8u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&8u32.to_le_bytes());
        bytes.extend_from_slice(&0.25f32.to_le_bytes());
        bytes.extend_from_slice(&(-0.25f32).to_le_bytes());
        file.write_all(&bytes).unwrap();
        let mut wav = Wav::open(file.path()).unwrap();
        let mut channels = vec![vec![1.0; 2]; 2];
        wav.segment(crate::PADDING as u64, &mut channels, 0)
            .unwrap();
        assert_eq!(channels, [vec![0.25, 0.0], vec![-0.25, 0.0]]);
        drop(wav);
        file.as_file_mut().set_len(bytes.len() as u64 - 1).unwrap();
        assert!(Wav::open(file.path()).is_err());
    }
}
