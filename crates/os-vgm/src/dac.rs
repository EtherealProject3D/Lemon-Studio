// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! YM2612 DAC writes in the VGM command stream used by the Genesis importer.

use std::{collections::BTreeMap, io};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Write {
    pub sample: u64,
    pub value: u8,
    pub bank_offset: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seek {
    pub sample: u64,
    pub bank_offset: usize,
    pub previous_offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub start: u64,
    pub end: u64,
    /// A recurring jump destination. The opening region can contain several
    /// writes at sample zero, so its bank origin is intentionally unspecified.
    pub bank_offset: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputChange {
    Enabled(bool),
    Pan { left: bool, right: bool },
    Value(u8),
}

#[derive(Debug, Default)]
pub struct Dac {
    pub samples: u64,
    pub bank: Vec<u8>,
    pub writes: Vec<Write>,
    pub seeks: Vec<Seek>,
    pub output: Vec<(u64, OutputChange)>,
}

impl Dac {
    fn write(&mut self, value: u8, bank_offset: Option<usize>) {
        self.writes.push(Write { sample: self.samples, value, bank_offset });
        self.output.push((self.samples, OutputChange::Value(value)));
    }

    /// Editable regions split at recurring bank jumps. A seek matching the
    /// current cursor continues the same read. Isolated jumps stay in their
    /// surrounding region because their musical role is unverified.
    pub fn regions(&self) -> Vec<Region> {
        let mut counts = BTreeMap::new();
        for seek in &self.seeks {
            if seek.sample > 0 && seek.sample < self.samples && seek.bank_offset != seek.previous_offset {
                *counts.entry(seek.bank_offset).or_insert(0usize) += 1;
            }
        }
        let mut boundaries = BTreeMap::from([(0, None)]);
        for seek in &self.seeks {
            if seek.sample > 0 && seek.sample < self.samples && seek.bank_offset != seek.previous_offset
                && counts.get(&seek.bank_offset).is_some_and(|count| *count > 1)
            {
                boundaries.insert(seek.sample, Some(seek.bank_offset));
            }
        }
        let mut boundaries = boundaries.into_iter().peekable();
        let mut regions = Vec::new();
        while let Some((start, bank_offset)) = boundaries.next() {
            let end = boundaries.peek().map_or(self.samples, |(sample, _)| *sample);
            if start < end {
                regions.push(Region { start, end, bank_offset });
            }
        }
        regions
    }

    /// Visit the held register output, in stereo, for each VGM sample.
    pub fn stereo(&self) -> impl Iterator<Item = [i16; 2]> + '_ {
        let mut changes = self.output.iter().peekable();
        let (mut enabled, mut left, mut right, mut byte) = (false, true, true, 128u8);
        (0..self.samples).map(move |sample| {
            while let Some((_, update)) = changes.next_if(|(at, _)| *at == sample) {
                match update {
                    OutputChange::Enabled(value) => enabled = *value,
                    OutputChange::Pan { left: l, right: r } => (left, right) = (*l, *r),
                    OutputChange::Value(value) => byte = *value,
                }
            }
            let value = (i16::from(byte) - 128) * 256;
            [if enabled && left { value } else { 0 }, if enabled && right { value } else { 0 }]
        })
    }
}

pub fn decode(data: &[u8]) -> io::Result<Dac> {
    let header = crate::parse_header(data)?;
    let mut pos = header.data_offset;
    let mut cursor = 0;
    let mut dac = Dac::default();
    loop {
        let offset = pos;
        let command = crate::take(data, &mut pos, 1)?[0];
        match command {
            0x4f | 0x50 => { crate::take(data, &mut pos, 1)?; }
            0x52 | 0x53 => {
                let args = crate::take(data, &mut pos, 2)?;
                match (command, args[0]) {
                    (0x52, 0x2a) => dac.write(args[1], None),
                    (0x52, 0x2b) => dac.output.push((dac.samples, OutputChange::Enabled(args[1] & 0x80 != 0))),
                    (0x53, 0xb6) => dac.output.push((dac.samples, OutputChange::Pan {
                        left: args[1] & 0x80 != 0, right: args[1] & 0x40 != 0,
                    })),
                    _ => {}
                }
            }
            0x61 => {
                let args = crate::take(data, &mut pos, 2)?;
                dac.samples += u64::from(u16::from_le_bytes(args.try_into().unwrap()));
            }
            0x62 => dac.samples += 735,
            0x63 => dac.samples += 882,
            0x66 => break,
            0x67 => {
                let args = crate::take(data, &mut pos, 6)?;
                if args[0] != 0x66 {
                    return Err(crate::invalid("Invalid data block"));
                }
                let size = u32::from_le_bytes(args[2..6].try_into().unwrap());
                let bytes = crate::take(data, &mut pos, (size & 0x7fff_ffff) as usize)?;
                if args[1] == 0 && size >> 31 == 0 {
                    dac.bank.extend_from_slice(bytes);
                }
            }
            0x70..=0x7f => dac.samples += u64::from((command & 15) + 1),
            0x80..=0x8f => {
                let byte = *dac.bank.get(cursor)
                    .ok_or_else(|| crate::invalid(format!("DAC bank offset {cursor} outside bank at 0x{offset:X}")))?;
                dac.write(byte, Some(cursor));
                cursor += 1;
                dac.samples += u64::from(command & 15);
            }
            0xe0 => {
                let args = crate::take(data, &mut pos, 4)?;
                let previous_offset = cursor;
                cursor = u32::from_le_bytes(args.try_into().unwrap()) as usize;
                dac.seeks.push(Seek { sample: dac.samples, bank_offset: cursor, previous_offset });
            }
            _ => return Err(crate::invalid(format!("Unsupported DAC stream command 0x{command:02X} at 0x{offset:X}"))),
        }
    }
    if dac.samples != u64::from(header.total_samples) {
        return Err(crate::invalid("DAC duration does not match VGM header"));
    }
    Ok(dac)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vgm(samples: u32, commands: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0; 0x40];
        bytes[..4].copy_from_slice(b"Vgm ");
        bytes[8..12].copy_from_slice(&0x150u32.to_le_bytes());
        bytes[0x18..0x1c].copy_from_slice(&samples.to_le_bytes());
        bytes[0x2c..0x30].copy_from_slice(&7670453u32.to_le_bytes());
        bytes.extend_from_slice(commands);
        bytes
    }

    #[test]
    fn holds_the_last_write_and_applies_enable_and_pan_in_order() {
        let data = vgm(4, &[
            0x67, 0x66, 0, 3, 0, 0, 0, 128, 129, 130,
            0xe0, 1, 0, 0, 0, 0x52, 0x2b, 0x80, 0x80, 0x82,
            0x53, 0xb6, 0x80, 0x52, 0x2a, 127, 0x70,
            0x52, 0x2b, 0x00, 0x70, 0x66,
        ]);
        let dac = decode(&data).unwrap();
        assert_eq!(dac.seeks, [Seek { sample: 0, bank_offset: 1, previous_offset: 0 }]);
        assert_eq!(dac.writes.len(), 3);
        assert_eq!(dac.stereo().collect::<Vec<_>>(), [[512, 512], [512, 512], [-256, 0], [0, 0]]);
    }

    #[test]
    fn rejects_missing_pcm_bank_data() {
        assert!(decode(&vgm(1, &[0x81, 0x66])).is_err());
    }

    #[test]
    fn splits_on_recurring_jumps_and_keeps_continuations_in_their_regions() {
        let dac = Dac {
            samples: 30,
            seeks: vec![
                Seek { sample: 3, bank_offset: 4, previous_offset: 4 },
                Seek { sample: 10, bank_offset: 4, previous_offset: 12 },
                Seek { sample: 14, bank_offset: 9, previous_offset: 8 },
                Seek { sample: 20, bank_offset: 4, previous_offset: 17 },
            ],
            ..Dac::default()
        };
        assert_eq!(dac.regions(), [
            Region { start: 0, end: 10, bank_offset: None },
            Region { start: 10, end: 20, bank_offset: Some(4) },
            Region { start: 20, end: 30, bank_offset: Some(4) },
        ]);
    }
}
