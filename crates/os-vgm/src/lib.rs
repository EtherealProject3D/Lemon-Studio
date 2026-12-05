// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

pub mod midi;
pub mod dac;

use flate2::read::GzDecoder;
use std::io::{self, Read};
use std::path::Path;

pub const SAMPLE_RATE: u32 = 44100;

#[derive(Debug, Clone)]
pub struct Header {
    pub version: u32,
    pub ym2612_clock: u32,
    pub psg_clock: u32,
    pub total_samples: u32,
    pub loop_samples: u32,
    pub loop_offset: Option<usize>,
    pub data_offset: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FmChannel {
    pub fnum: u16,
    pub block: u8,
    pub key_mask: u8,
    pub high_latch: u8,
}

#[derive(Debug, Clone)]
pub struct FmEvent {
    pub sample: u64,
    pub channel: usize,
    pub kind: &'static str,
    pub fnum: u16,
    pub block: u8,
    pub key_mask: u8,
    pub frequency: f64,
}

#[derive(Debug)]
pub struct Decoded {
    pub header: Header,
    pub samples: u64,
    pub fm_writes: u64,
    pub psg_writes: u64,
    pub dac_writes: u64,
    pub events: Vec<FmEvent>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn u32_at(data: &[u8], pos: usize) -> io::Result<u32> {
    let bytes = data
        .get(pos..pos + 4)
        .ok_or_else(|| invalid("Truncated VGM header"))?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

pub fn load(path: &Path) -> io::Result<Vec<u8>> {
    let raw = std::fs::read(path)?;

    if raw.starts_with(&[0x1f, 0x8b]) {
        let mut decoder = GzDecoder::new(raw.as_slice());
        let mut result = Vec::new();
        decoder.read_to_end(&mut result)?;
        Ok(result)
    } else {
        Ok(raw)
    }
}

pub fn parse_header(data: &[u8]) -> io::Result<Header> {
    if data.len() < 0x40 || !data.starts_with(b"Vgm ") {
        return Err(invalid("Not a valid VGM file"));
    }

    let version = u32_at(data, 0x08)?;
    let relative = u32_at(data, 0x34)? as usize;
    let loop_relative = u32_at(data, 0x1c)? as usize;

    let data_offset = if version >= 0x150 && relative != 0 {
        0x34 + relative
    } else {
        0x40
    };

    if data_offset >= data.len() {
        return Err(invalid("Invalid VGM data offset"));
    }

    Ok(Header {
        version,
        ym2612_clock: u32_at(data, 0x2c)? & 0x3fff_ffff,
        psg_clock: u32_at(data, 0x0c)? & 0x3fff_ffff,
        total_samples: u32_at(data, 0x18)?,
        loop_samples: u32_at(data, 0x20)?,
        loop_offset: if loop_relative == 0 {
            None
        } else {
            Some(0x1c + loop_relative)
        },
        data_offset,
    })
}

pub fn fm_frequency(clock: u32, fnum: u16, block: u8) -> f64 {
    clock as f64 * fnum as f64 * 2f64.powi(block as i32) / (144.0 * 2f64.powi(21))
}

fn emit(
    events: &mut Vec<FmEvent>,
    sample: u64,
    channel: usize,
    kind: &'static str,
    state: FmChannel,
    clock: u32,
) {
    events.push(FmEvent {
        sample,
        channel: channel + 1,
        kind,
        fnum: state.fnum,
        block: state.block,
        key_mask: state.key_mask,
        frequency: fm_frequency(clock, state.fnum, state.block),
    });
}

fn take<'a>(data: &'a [u8], pos: &mut usize, count: usize) -> io::Result<&'a [u8]> {
    let end = pos
        .checked_add(count)
        .ok_or_else(|| invalid("Offset overflow"))?;

    let result = data
        .get(*pos..end)
        .ok_or_else(|| invalid("Truncated VGM command"))?;

    *pos = end;
    Ok(result)
}

pub fn decode(data: &[u8]) -> io::Result<Decoded> {
    let header = parse_header(data)?;
    let mut pos = header.data_offset;
    let mut sample = 0u64;
    let mut fm_writes = 0u64;
    let mut psg_writes = 0u64;
    let mut dac_writes = 0u64;
    let mut channels = [FmChannel::default(); 6];
    let mut events = Vec::new();
    let mut dac_enabled = false;

    loop {
        let offset = pos;
        let cmd = take(data, &mut pos, 1)?[0];

        match cmd {
            0x4f => {
                take(data, &mut pos, 1)?;
            }

            0x50 => {
                take(data, &mut pos, 1)?;
                psg_writes += 1;
            }

            0x52 | 0x53 => {
                let args = take(data, &mut pos, 2)?;
                let reg = args[0];
                let value = args[1];
                let port = if cmd == 0x52 { 0 } else { 3 };

                fm_writes += 1;

                match reg {
                    0x28 if port == 0 => {
                        let code = value & 7;
                        let ch = match code {
                            0..=2 => Some(code as usize),
                            4..=6 => Some((code - 1) as usize),
                            _ => None,
                        };

                        if let Some(ch) = ch {
                            channels[ch].key_mask = value >> 4;

                            if ch != 5 || !dac_enabled {
                                emit(
                                    &mut events,
                                    sample,
                                    ch,
                                    if value >> 4 == 0 { "key_off" } else { "key_on" },
                                    channels[ch],
                                    header.ym2612_clock,
                                );
                            }
                        }
                    }

                    0xa4..=0xa6 => {
                        let ch = port + (reg - 0xa4) as usize;
                        channels[ch].high_latch = value & 0x3f;
                    }

                    0xa0..=0xa2 => {
                        let ch = port + (reg - 0xa0) as usize;
                        let high = channels[ch].high_latch;

                        channels[ch].fnum = ((high as u16 & 7) << 8) | value as u16;

                        channels[ch].block = (high >> 3) & 7;

                        if channels[ch].key_mask != 0 && (ch != 5 || !dac_enabled) {
                            emit(
                                &mut events,
                                sample,
                                ch,
                                "pitch",
                                channels[ch],
                                header.ym2612_clock,
                            );
                        }
                    }

                    0x2a if port == 0 => {
                        dac_writes += 1;
                    }

                    0x2b if port == 0 => {
                        dac_enabled = value & 0x80 != 0;
                    }

                    _ => {}
                }
            }

            0x61 => {
                let args = take(data, &mut pos, 2)?;
                sample += u16::from_le_bytes([args[0], args[1]]) as u64;
            }

            0x62 => sample += 735,
            0x63 => sample += 882,
            0x66 => break,

            0x67 => {
                let args = take(data, &mut pos, 6)?;

                if args[0] != 0x66 {
                    return Err(invalid("Invalid data block"));
                }

                let size = u32::from_le_bytes(args[2..6].try_into().unwrap()) & 0x7fff_ffff;

                take(data, &mut pos, size as usize)?;
            }

            0x70..=0x7f => {
                sample += ((cmd & 15) + 1) as u64;
            }

            0x80..=0x8f => {
                dac_writes += 1;
                sample += (cmd & 15) as u64;
            }

            0xe0 => {
                take(data, &mut pos, 4)?;
            }

            _ => {
                return Err(invalid(format!(
                    "Unsupported command 0x{cmd:02X} at 0x{offset:X}"
                )));
            }
        }
    }

    Ok(Decoded {
        header,
        samples: sample,
        fm_writes,
        psg_writes,
        dac_writes,
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_header() {
        assert!(parse_header(b"invalid").is_err());
    }

    #[test]
    fn decodes_timing_and_fm_events() {
        let mut data = vec![0u8; 0x40];
        data[0..4].copy_from_slice(b"Vgm ");
        data[8..12].copy_from_slice(&0x150u32.to_le_bytes());
        data[0x2c..0x30].copy_from_slice(&7670453u32.to_le_bytes());

        data.extend_from_slice(&[
            0x52, 0xa4, 0x22, 0x52, 0xa0, 0x80, 0x52, 0x28, 0xf0, 0x62, 0x52, 0x28, 0x00, 0x63,
            0x66,
        ]);

        let result = decode(&data).unwrap();

        assert_eq!(result.samples, 1617);
        assert_eq!(result.events.len(), 2);
        assert_eq!(result.events[0].kind, "key_on");
        assert_eq!(result.events[0].fnum, 640);
        assert_eq!(result.events[0].block, 4);
        assert_eq!(result.events[1].sample, 735);
        assert_eq!(result.events[1].kind, "key_off");
    }

    #[test]
    fn rejects_truncated_command() {
        let mut data = vec![0u8; 0x40];
        data[0..4].copy_from_slice(b"Vgm ");
        data.push(0x52);
        assert!(decode(&data).is_err());
    }
}

pub mod psg;

pub mod psg_notes;

pub mod fm_instruments;

pub mod fm_catalog;

pub mod fm_timeline;

pub mod fm_presets;

pub mod genny;
