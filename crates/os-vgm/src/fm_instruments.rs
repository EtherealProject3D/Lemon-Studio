// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::io;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Operator {
    pub dt_mul: u8,
    pub total_level: u8,
    pub rs_ar: u8,
    pub am_d1r: u8,
    pub d2r: u8,
    pub d1l_rr: u8,
    pub ssg_eg: u8,
}

impl Operator {
    pub fn detune(&self) -> u8 {
        (self.dt_mul >> 4) & 7
    }

    pub fn multiplier(&self) -> u8 {
        self.dt_mul & 15
    }

    pub fn level(&self) -> u8 {
        self.total_level & 127
    }

    pub fn rate_scaling(&self) -> u8 {
        (self.rs_ar >> 6) & 3
    }

    pub fn attack(&self) -> u8 {
        self.rs_ar & 31
    }

    pub fn amplitude_modulation(&self) -> bool {
        self.am_d1r & 0x80 != 0
    }

    pub fn decay(&self) -> u8 {
        self.am_d1r & 31
    }

    pub fn secondary_decay(&self) -> u8 {
        self.d2r & 31
    }

    pub fn sustain_level(&self) -> u8 {
        (self.d1l_rr >> 4) & 15
    }

    pub fn release(&self) -> u8 {
        self.d1l_rr & 15
    }

    pub fn ssg_enabled(&self) -> bool {
        self.ssg_eg & 8 != 0
    }

    pub fn ssg_shape(&self) -> u8 {
        self.ssg_eg & 7
    }

    fn write(&mut self, group: u8, value: u8) {
        match group {
            0x30 => self.dt_mul = value,
            0x40 => self.total_level = value,
            0x50 => self.rs_ar = value,
            0x60 => self.am_d1r = value,
            0x70 => self.d2r = value,
            0x80 => self.d1l_rr = value,
            0x90 => self.ssg_eg = value,
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Instrument {
    pub operators: [Operator; 4],
    pub algorithm_feedback: u8,
    pub pan_modulation: u8,
}

impl Instrument {
    pub fn algorithm(&self) -> u8 {
        self.algorithm_feedback & 7
    }

    pub fn feedback(&self) -> u8 {
        (self.algorithm_feedback >> 3) & 7
    }

    pub fn pan_left(&self) -> bool {
        self.pan_modulation & 0x80 != 0
    }

    pub fn pan_right(&self) -> bool {
        self.pan_modulation & 0x40 != 0
    }

    pub fn am_sensitivity(&self) -> u8 {
        (self.pan_modulation >> 4) & 3
    }

    pub fn fm_sensitivity(&self) -> u8 {
        self.pan_modulation & 7
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegisterEvent {
    pub sample: u64,
    pub offset: usize,
    pub port: u8,
    pub register: u8,
    pub value: u8,
    pub channel: Option<usize>,
    pub operator: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub sample: u64,
    pub offset: usize,
    pub channel: usize,
    pub key_mask: u8,
    pub lfo: u8,
    pub mode: u8,
    pub instrument: Instrument,
}

#[derive(Debug)]
pub struct DecodedInstruments {
    pub samples: u64,
    pub fm_writes: u64,
    pub events: Vec<RegisterEvent>,
    pub snapshots: Vec<Snapshot>,
    pub final_state: [Instrument; 6],
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

// YM2612 operator register order is 1, 3, 2, 4.
// Convert it to logical operator order 1, 2, 3, 4.

pub fn operator_address(port: u8, register: u8) -> Option<(usize, usize)> {
    if port > 1 || !(0x30..=0x9f).contains(&register) {
        return None;
    }

    let channel = register & 3;

    if channel == 3 {
        return None;
    }

    let slot = match (register >> 2) & 3 {
        0 => 0,
        1 => 2,
        2 => 1,
        3 => 3,
        _ => unreachable!(),
    };

    Some((usize::from(port) * 3 + usize::from(channel), slot))
}

pub fn key_channel(value: u8) -> Option<usize> {
    match value & 7 {
        0..=2 => Some(usize::from(value & 7)),
        4..=6 => Some(usize::from((value & 7) - 1)),
        _ => None,
    }
}

pub fn decode(data: &[u8]) -> io::Result<DecodedInstruments> {
    let header = crate::parse_header(data)?;

    let clock = u32::from_le_bytes(data[0x2c..0x30].try_into().unwrap());

    if header.ym2612_clock == 0 {
        return Err(invalid("No YM2612 clock"));
    }

    if clock & 0x4000_0000 != 0 {
        return Err(invalid("Dual YM2612 not supported"));
    }

    let mut pos = header.data_offset;
    let mut sample = 0u64;
    let mut fm_writes = 0u64;

    let mut state = [Instrument::default(); 6];
    let mut events = Vec::new();
    let mut snapshots = Vec::new();

    let mut lfo = 0u8;
    let mut mode = 0u8;
    let mut dac_enabled = false;

    loop {
        let offset = pos;
        let command = crate::take(data, &mut pos, 1)?[0];

        match command {
            0x4f | 0x50 => {
                crate::take(data, &mut pos, 1)?;
            }

            0x52 | 0x53 => {
                let args = crate::take(data, &mut pos, 2)?;
                let register = args[0];
                let value = args[1];
                let port = command - 0x52;

                fm_writes += 1;

                let mut event = RegisterEvent { sample, offset, port, register, value, channel: None, operator: None };

                if let Some((ch, op)) = operator_address(port, register) {
                    state[ch].operators[op].write(register & 0xf0, value);

                    event.channel = Some(ch + 1);
                    event.operator = Some(op + 1);
                    events.push(event);
                    continue;
                }

                match register {
                    0x22 if port == 0 => {
                        lfo = value;
                        events.push(event);
                    }

                    0x27 if port == 0 => {
                        mode = value;
                        events.push(event);
                    }

                    0x28 if port == 0 => {
                        if let Some(ch) = key_channel(value) {
                            event.channel = Some(ch + 1);
                            events.push(event);

                            if value >> 4 != 0 && !(ch == 5 && dac_enabled) {
                                snapshots.push(Snapshot {
                                    sample,
                                    offset,
                                    channel: ch + 1,
                                    key_mask: value >> 4,
                                    lfo,
                                    mode,
                                    instrument: state[ch],
                                });
                            }
                        }
                    }

                    0x2b if port == 0 => {
                        dac_enabled = value & 0x80 != 0;
                        events.push(event);
                    }

                    0xb0..=0xb2 => {
                        let ch = usize::from(port) * 3 + usize::from(register - 0xb0);

                        state[ch].algorithm_feedback = value;
                        event.channel = Some(ch + 1);
                        events.push(event);
                    }

                    0xb4..=0xb6 => {
                        let ch = usize::from(port) * 3 + usize::from(register - 0xb4);

                        state[ch].pan_modulation = value;
                        event.channel = Some(ch + 1);
                        events.push(event);
                    }

                    _ => {}
                }
            }

            0x61 => {
                let args = crate::take(data, &mut pos, 2)?;

                sample += u64::from(u16::from_le_bytes([args[0], args[1]]));
            }

            0x62 => sample += 735,
            0x63 => sample += 882,
            0x66 => break,

            0x67 => {
                let args = crate::take(data, &mut pos, 6)?;

                if args[0] != 0x66 {
                    return Err(invalid("Invalid data block"));
                }

                let size = u32::from_le_bytes(args[2..6].try_into().unwrap()) & 0x7fff_ffff;

                crate::take(data, &mut pos, size as usize)?;
            }

            0x70..=0x7f => {
                sample += u64::from((command & 15) + 1);
            }

            0x80..=0x8f => {
                sample += u64::from(command & 15);
            }

            0xe0 => {
                crate::take(data, &mut pos, 4)?;
            }

            _ => {
                return Err(invalid(format!("Unsupported command 0x{command:02X} at 0x{offset:X}")));
            }
        }
    }

    Ok(DecodedInstruments { samples: sample, fm_writes, events, snapshots, final_state: state })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vgm(commands: &[u8]) -> Vec<u8> {
        let mut data = vec![0u8; 0x40];

        data[0..4].copy_from_slice(b"Vgm ");
        data[8..12].copy_from_slice(&0x150u32.to_le_bytes());
        data[0x2c..0x30].copy_from_slice(&7670453u32.to_le_bytes());

        data.extend_from_slice(commands);
        data
    }

    #[test]
    fn logical_operator_order() {
        assert_eq!(operator_address(0, 0x30), Some((0, 0)));
        assert_eq!(operator_address(0, 0x34), Some((0, 2)));
        assert_eq!(operator_address(0, 0x38), Some((0, 1)));
        assert_eq!(operator_address(0, 0x3c), Some((0, 3)));
    }

    #[test]
    fn second_port_channels() {
        assert_eq!(operator_address(1, 0x30), Some((3, 0)));
        assert_eq!(operator_address(1, 0x31), Some((4, 0)));
        assert_eq!(operator_address(1, 0x32), Some((5, 0)));
    }

    #[test]
    fn invalid_operator_addresses() {
        assert_eq!(operator_address(0, 0x33), None);
        assert_eq!(operator_address(0, 0x37), None);
        assert_eq!(operator_address(0, 0xa0), None);
        assert_eq!(operator_address(2, 0x30), None);
    }

    #[test]
    fn operator_parameters() {
        let op = Operator {
            dt_mul: 0x73,
            total_level: 0x45,
            rs_ar: 0xdf,
            am_d1r: 0x9a,
            d2r: 0x13,
            d1l_rr: 0xb7,
            ssg_eg: 0x0d,
        };

        assert_eq!(op.detune(), 7);
        assert_eq!(op.multiplier(), 3);
        assert_eq!(op.level(), 69);
        assert_eq!(op.rate_scaling(), 3);
        assert_eq!(op.attack(), 31);
        assert!(op.amplitude_modulation());
        assert_eq!(op.decay(), 26);
        assert_eq!(op.secondary_decay(), 19);
        assert_eq!(op.sustain_level(), 11);
        assert_eq!(op.release(), 7);
        assert!(op.ssg_enabled());
        assert_eq!(op.ssg_shape(), 5);
    }

    #[test]
    fn channel_parameters() {
        let instrument = Instrument { algorithm_feedback: 0x2d, pan_modulation: 0xa3, ..Instrument::default() };

        assert_eq!(instrument.algorithm(), 5);
        assert_eq!(instrument.feedback(), 5);
        assert!(instrument.pan_left());
        assert!(!instrument.pan_right());
        assert_eq!(instrument.am_sensitivity(), 2);
        assert_eq!(instrument.fm_sensitivity(), 3);
    }

    #[test]
    fn key_channel_mapping() {
        assert_eq!(key_channel(0xf0), Some(0));
        assert_eq!(key_channel(0xf2), Some(2));
        assert_eq!(key_channel(0xf4), Some(3));
        assert_eq!(key_channel(0xf6), Some(5));
        assert_eq!(key_channel(0xf3), None);
        assert_eq!(key_channel(0xf7), None);
    }

    #[test]
    fn snapshots_preserve_changes() {
        let data = vgm(&[
            0x52, 0x30, 0x71, 0x52, 0x34, 0x32, 0x52, 0xb0, 0x05, 0x52, 0x28, 0xf0, 0x62, 0x52, 0x40, 0x23, 0x52, 0x28,
            0x00, 0x52, 0x28, 0xf0, 0x66,
        ]);

        let result = decode(&data).unwrap();

        assert_eq!(result.samples, 735);
        assert_eq!(result.snapshots.len(), 2);

        let a = result.snapshots[0];
        let b = result.snapshots[1];

        assert_eq!(a.sample, 0);
        assert_eq!(b.sample, 735);
        assert_eq!(a.instrument.operators[0].dt_mul, 0x71);
        assert_eq!(a.instrument.operators[2].dt_mul, 0x32);
        assert_eq!(a.instrument.operators[0].level(), 0);
        assert_eq!(b.instrument.operators[0].level(), 0x23);
    }

    #[test]
    fn global_lfo_and_mode() {
        let data = vgm(&[0x52, 0x22, 0x0b, 0x52, 0x27, 0x40, 0x52, 0x28, 0xf2, 0x66]);

        let result = decode(&data).unwrap();

        assert_eq!(result.snapshots[0].lfo, 0x0b);
        assert_eq!(result.snapshots[0].mode, 0x40);
    }

    #[test]
    fn dac_channel_exclusion() {
        let data = vgm(&[0x52, 0x2b, 0x80, 0x52, 0x28, 0xf6, 0x52, 0x2b, 0x00, 0x52, 0x28, 0xf6, 0x66]);

        let result = decode(&data).unwrap();

        assert_eq!(result.snapshots.len(), 1);
        assert_eq!(result.snapshots[0].channel, 6);
    }

    #[test]
    fn preserves_same_sample_order() {
        let data = vgm(&[0x52, 0x40, 0x10, 0x52, 0x28, 0xf0, 0x52, 0x40, 0x20, 0x52, 0x28, 0xf0, 0x66]);

        let result = decode(&data).unwrap();

        assert_eq!(result.snapshots[0].sample, 0);
        assert_eq!(result.snapshots[1].sample, 0);

        assert!(result.snapshots[0].offset < result.snapshots[1].offset);

        assert_eq!(result.snapshots[0].instrument.operators[0].level(), 0x10);

        assert_eq!(result.snapshots[1].instrument.operators[0].level(), 0x20);
    }

    #[test]
    fn rejects_truncated_register() {
        let data = vgm(&[0x52, 0x30]);
        assert!(decode(&data).is_err());
    }

    #[test]
    fn rejects_dual_chip() {
        let mut data = vgm(&[0x66]);

        data[0x2c..0x30].copy_from_slice(&(7670453u32 | 0x4000_0000).to_le_bytes());

        assert!(decode(&data).is_err());
    }

    #[test]
    fn reference_track() {
        let Ok(path) = std::env::var("GENESIS_TEST_VGM") else {
            return;
        };

        let bytes = crate::load(std::path::Path::new(&path)).unwrap();

        let result = decode(&bytes).unwrap();
        let original = crate::decode(&bytes).unwrap();

        assert_eq!(result.samples, 2890103);
        assert_eq!(result.samples, original.samples);
        assert_eq!(result.fm_writes, original.fm_writes);
        assert_eq!(result.fm_writes, 36813);

        let mut counts = [0usize; 6];

        for snapshot in &result.snapshots {
            counts[snapshot.channel - 1] += 1;
        }

        assert_eq!(counts, [259, 283, 267, 276, 183, 0]);

        assert!(result.events.windows(2).all(|w| { w[0].offset < w[1].offset && w[0].sample <= w[1].sample }));

        println!("FM snapshot counts: {counts:?}");
        println!("Register events: {}", result.events.len());
    }
}
