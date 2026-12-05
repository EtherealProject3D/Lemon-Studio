// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::io;

use crate::fm_instruments::{Instrument, Operator, Snapshot};

pub const SLOT_ORDER: [usize; 4] = [0, 2, 1, 3];

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

// YM2612 detune:
// 0,4 = zero
// 1..3 = positive
// 5..7 = negative
//
// TFI/VGI detune:
// 0..6 represents -3..+3.

pub fn encode_detune(raw: u8) -> u8 {
    let raw = raw & 7;
    let magnitude = (raw & 3) as i8;

    let signed = if raw & 4 != 0 { -magnitude } else { magnitude };

    (signed + 3) as u8
}

pub fn decode_detune(value: u8) -> io::Result<u8> {
    if value > 6 {
        return Err(invalid("Invalid portable detune"));
    }

    let signed = value as i8 - 3;

    Ok(if signed < 0 { 4 | (-signed) as u8 } else { signed as u8 })
}

fn operator_bytes(op: &Operator, preserve_am: bool) -> [u8; 10] {
    [
        op.dt_mul & 15,
        encode_detune(op.dt_mul >> 4),
        op.total_level & 127,
        (op.rs_ar >> 6) & 3,
        op.rs_ar & 31,
        op.am_d1r & if preserve_am { 0x9f } else { 0x1f },
        op.d2r & 31,
        op.d1l_rr & 15,
        op.d1l_rr >> 4,
        op.ssg_eg & 15,
    ]
}

fn parse_operator(bytes: &[u8], preserve_am: bool) -> io::Result<Operator> {
    if bytes.len() != 10 {
        return Err(invalid("Invalid operator length"));
    }

    let decay_mask = if preserve_am { 0x9f } else { 0x1f };

    if bytes[0] > 15
        || bytes[1] > 6
        || bytes[2] > 127
        || bytes[3] > 3
        || bytes[4] > 31
        || bytes[5] & !decay_mask != 0
        || bytes[6] > 31
        || bytes[7] > 15
        || bytes[8] > 15
        || bytes[9] > 15
    {
        return Err(invalid("Invalid operator parameter"));
    }

    Ok(Operator {
        dt_mul: (decode_detune(bytes[1])? << 4) | bytes[0],

        total_level: bytes[2],

        rs_ar: (bytes[3] << 6) | bytes[4],

        am_d1r: bytes[5],
        d2r: bytes[6],

        d1l_rr: (bytes[8] << 4) | bytes[7],

        ssg_eg: bytes[9],
    })
}

pub fn encode_tfi(instrument: &Instrument) -> [u8; 42] {
    let mut output = [0u8; 42];

    output[0] = instrument.algorithm_feedback & 7;
    output[1] = (instrument.algorithm_feedback >> 3) & 7;

    for (slot, operator) in SLOT_ORDER.iter().enumerate() {
        let start = 2 + slot * 10;

        output[start..start + 10].copy_from_slice(&operator_bytes(&instrument.operators[*operator], false));
    }

    output
}

pub fn encode_vgi(instrument: &Instrument) -> [u8; 43] {
    let mut output = [0u8; 43];

    output[0] = instrument.algorithm_feedback & 7;
    output[1] = (instrument.algorithm_feedback >> 3) & 7;
    output[2] = instrument.pan_modulation & 0x37;

    for (slot, operator) in SLOT_ORDER.iter().enumerate() {
        let start = 3 + slot * 10;

        output[start..start + 10].copy_from_slice(&operator_bytes(&instrument.operators[*operator], true));
    }

    output
}

fn decode_portable(bytes: &[u8], vgi: bool) -> io::Result<Instrument> {
    let header = if vgi { 3 } else { 2 };

    if bytes.len() != header + 40 {
        return Err(invalid("Invalid preset length"));
    }

    if bytes[0] > 7 || bytes[1] > 7 {
        return Err(invalid("Invalid algorithm or feedback"));
    }

    if vgi && bytes[2] & !0x37 != 0 {
        return Err(invalid("Invalid modulation sensitivity"));
    }

    let mut instrument = Instrument::default();

    instrument.algorithm_feedback = bytes[0] | (bytes[1] << 3);

    instrument.pan_modulation = 0xc0 | if vgi { bytes[2] } else { 0 };

    for (slot, operator) in SLOT_ORDER.iter().enumerate() {
        let start = header + slot * 10;

        instrument.operators[*operator] = parse_operator(&bytes[start..start + 10], vgi)?;
    }

    Ok(instrument)
}

pub fn decode_tfi(bytes: &[u8]) -> io::Result<Instrument> {
    decode_portable(bytes, false)
}

pub fn decode_vgi(bytes: &[u8]) -> io::Result<Instrument> {
    decode_portable(bytes, true)
}

fn raw_operator(op: &Operator) -> [u8; 7] {
    [op.dt_mul, op.total_level, op.rs_ar, op.am_d1r, op.d2r, op.d1l_rr, op.ssg_eg]
}

fn from_raw(bytes: [u8; 7]) -> Operator {
    Operator {
        dt_mul: bytes[0],
        total_level: bytes[1],
        rs_ar: bytes[2],
        am_d1r: bytes[3],
        d2r: bytes[4],
        d1l_rr: bytes[5],
        ssg_eg: bytes[6],
    }
}

// TYI uses register groups rather than
// contiguous ten-byte operator records.

pub fn encode_tyi(instrument: &Instrument) -> [u8; 32] {
    let mut output = [0u8; 32];

    for (slot, operator) in SLOT_ORDER.iter().enumerate() {
        let raw = raw_operator(&instrument.operators[*operator]);

        for group in 0..7 {
            output[group * 4 + slot] = raw[group];
        }
    }

    output[28] = instrument.algorithm_feedback;
    output[29] = instrument.pan_modulation;
    output[30] = b'Y';
    output[31] = b'I';

    output
}

pub fn decode_tyi(bytes: &[u8]) -> io::Result<Instrument> {
    if bytes.len() != 32 {
        return Err(invalid("Invalid TYI length"));
    }

    if &bytes[30..32] != b"YI" {
        return Err(invalid("Invalid TYI signature"));
    }

    let mut instrument = Instrument::default();

    for (slot, operator) in SLOT_ORDER.iter().enumerate() {
        let mut raw = [0u8; 7];

        for group in 0..7 {
            raw[group] = bytes[group * 4 + slot];
        }

        instrument.operators[*operator] = from_raw(raw);
    }

    instrument.algorithm_feedback = bytes[28];
    instrument.pan_modulation = bytes[29];

    Ok(instrument)
}

// Versioned internal format:
// 0..3   magic "YMP1"
// 4..31  four logical operators, seven bytes each
// 32     algorithm/feedback
// 33     pan/modulation
// 34     global LFO
// 35     global mode
// 36     source channel
// 37     key mask
// 38..45 sample position
// 46..53 VGM byte offset

pub fn encode_raw(snapshot: &Snapshot) -> [u8; 54] {
    let mut output = [0u8; 54];

    output[0..4].copy_from_slice(b"YMP1");

    for (i, op) in snapshot.instrument.operators.iter().enumerate() {
        let start = 4 + i * 7;

        output[start..start + 7].copy_from_slice(&raw_operator(op));
    }

    output[32] = snapshot.instrument.algorithm_feedback;
    output[33] = snapshot.instrument.pan_modulation;
    output[34] = snapshot.lfo;
    output[35] = snapshot.mode;
    output[36] = snapshot.channel as u8;
    output[37] = snapshot.key_mask;

    output[38..46].copy_from_slice(&snapshot.sample.to_le_bytes());

    output[46..54].copy_from_slice(&(snapshot.offset as u64).to_le_bytes());

    output
}

pub fn decode_raw(bytes: &[u8]) -> io::Result<Snapshot> {
    if bytes.len() != 54 || &bytes[0..4] != b"YMP1" {
        return Err(invalid("Invalid raw preset"));
    }

    if !(1..=6).contains(&bytes[36]) {
        return Err(invalid("Invalid raw preset channel"));
    }

    let mut instrument = Instrument::default();

    for i in 0..4 {
        let start = 4 + i * 7;

        instrument.operators[i] = from_raw(bytes[start..start + 7].try_into().unwrap());
    }

    instrument.algorithm_feedback = bytes[32];
    instrument.pan_modulation = bytes[33];

    let sample = u64::from_le_bytes(bytes[38..46].try_into().unwrap());

    let offset = u64::from_le_bytes(bytes[46..54].try_into().unwrap());

    Ok(Snapshot {
        sample,
        offset: usize::try_from(offset).map_err(|_| invalid("Offset overflow"))?,
        channel: bytes[36] as usize,
        key_mask: bytes[37],
        lfo: bytes[34],
        mode: bytes[35],
        instrument,
    })
}

// Standalone presets should be audible
// independently of original stereo placement.

pub fn audition_instrument(instrument: &Instrument) -> Instrument {
    let mut output = *instrument;
    output.pan_modulation = (output.pan_modulation & 0x37) | 0xc0;

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic fixtures in YM2612 slot order (operators 1, 3, 2, 4).
    const SYNTHETIC_TFI: [u8; 42] = [
        0x06, 0x02, 0x02, 0x04, 0x13, 0x00, 0x1c, 0x09, 0x03, 0x07, 0x04, 0x00, 0x03, 0x01,
        0x1f, 0x01, 0x11, 0x0c, 0x07, 0x08, 0x06, 0x00, 0x05, 0x05, 0x2f, 0x02, 0x15, 0x0f,
        0x0a, 0x09, 0x08, 0x00, 0x07, 0x03, 0x3f, 0x03, 0x19, 0x12, 0x0d, 0x0b, 0x0a, 0x00,
    ];

    const SYNTHETIC_VGI: [u8; 43] = [
        0x06, 0x02, 0x00, 0x02, 0x04, 0x13, 0x00, 0x1c, 0x09, 0x03, 0x07, 0x04, 0x00, 0x03,
        0x01, 0x1f, 0x01, 0x11, 0x0c, 0x07, 0x08, 0x06, 0x00, 0x05, 0x05, 0x2f, 0x02, 0x15,
        0x0f, 0x0a, 0x09, 0x08, 0x00, 0x07, 0x03, 0x3f, 0x03, 0x19, 0x12, 0x0d, 0x0b, 0x0a,
        0x00,
    ];

    const SYNTHETIC_TYI: [u8; 32] = [
        0x12, 0x63, 0x25, 0x07, 0x13, 0x1f, 0x2f, 0x3f, 0x1c, 0x51, 0x95, 0xd9, 0x09, 0x0c,
        0x0f, 0x12, 0x03, 0x07, 0x0a, 0x0d, 0x47, 0x68, 0x89, 0xab, 0x00, 0x00, 0x00, 0x00,
        0x16, 0x00, 0x59, 0x49,
    ];

    #[test]
    fn detune_mapping() {
        let expected = [3, 4, 5, 6, 3, 2, 1, 0];

        for raw in 0..8 {
            assert_eq!(encode_detune(raw), expected[raw as usize]);
        }

        for value in 0..7 {
            assert_eq!(encode_detune(decode_detune(value).unwrap()), value);
        }

        assert!(decode_detune(7).is_err());
    }

    #[test]
    fn synthetic_tfi_roundtrip() {
        let instrument = decode_tfi(&SYNTHETIC_TFI).unwrap();

        assert_eq!(encode_tfi(&instrument), SYNTHETIC_TFI);
    }

    #[test]
    fn synthetic_vgi_roundtrip() {
        let instrument = decode_vgi(&SYNTHETIC_VGI).unwrap();

        assert_eq!(encode_vgi(&instrument), SYNTHETIC_VGI);
    }

    #[test]
    fn synthetic_tyi_roundtrip() {
        let instrument = decode_tyi(&SYNTHETIC_TYI).unwrap();

        assert_eq!(encode_tyi(&instrument), SYNTHETIC_TYI);
    }

    #[test]
    fn synthetic_cross_format_conversion() {
        let instrument = decode_tyi(&SYNTHETIC_TYI).unwrap();

        assert_eq!(encode_tfi(&instrument), SYNTHETIC_TFI);
        assert_eq!(encode_vgi(&instrument), SYNTHETIC_VGI);
    }

    #[test]
    fn preserves_logical_operator_order() {
        let instrument = decode_tyi(&SYNTHETIC_TYI).unwrap();

        assert_eq!(instrument.operators[0].dt_mul, 0x12);
        assert_eq!(instrument.operators[1].dt_mul, 0x25);
        assert_eq!(instrument.operators[2].dt_mul, 0x63);
        assert_eq!(instrument.operators[3].dt_mul, 0x07);
    }

    #[test]
    fn preserves_vgi_am() {
        let mut instrument = Instrument::default();

        instrument.operators[0].am_d1r = 0x91;
        instrument.pan_modulation = 0xe5;

        let bytes = encode_vgi(&instrument);

        assert_eq!(bytes[2], 0x25);
        assert_eq!(bytes[8], 0x91);

        let restored = decode_vgi(&bytes).unwrap();

        assert_eq!(restored, instrument);
    }

    #[test]
    fn tfi_omits_am_and_sensitivity() {
        let mut instrument = Instrument::default();

        instrument.operators[0].am_d1r = 0x91;
        instrument.pan_modulation = 0xe5;

        let restored = decode_tfi(&encode_tfi(&instrument)).unwrap();

        assert_eq!(restored.operators[0].am_d1r, 0x11);
        assert_eq!(restored.pan_modulation, 0xc0);
    }

    #[test]
    fn rejects_invalid_formats() {
        assert!(decode_tfi(&[0; 41]).is_err());
        assert!(decode_vgi(&[0; 42]).is_err());
        assert!(decode_tyi(&[0; 32]).is_err());
        assert!(decode_raw(&[0; 54]).is_err());
    }

    #[test]
    fn audition_preserves_synthesis_parameters() {
        let instrument = decode_tyi(&SYNTHETIC_TYI).unwrap();
        let audition = audition_instrument(&instrument);

        assert_eq!(audition.pan_modulation, 0xc0);
        assert_eq!(audition.operators, instrument.operators);
        assert_eq!(audition.algorithm_feedback, instrument.algorithm_feedback);
    }

    #[test]
    fn raw_snapshot_roundtrip() {
        let snapshot = Snapshot {
            sample: 123456,
            offset: 98765,
            channel: 3,
            key_mask: 15,
            lfo: 0x0b,
            mode: 0x40,
            instrument: decode_tyi(&SYNTHETIC_TYI).unwrap(),
        };

        let restored = decode_raw(&encode_raw(&snapshot)).unwrap();

        assert_eq!(restored.sample, snapshot.sample);
        assert_eq!(restored.offset, snapshot.offset);
        assert_eq!(restored.channel, snapshot.channel);
        assert_eq!(restored.key_mask, snapshot.key_mask);
        assert_eq!(restored.lfo, snapshot.lfo);
        assert_eq!(restored.mode, snapshot.mode);
        assert_eq!(restored.instrument, snapshot.instrument);
    }

    #[test]
    fn reference_track_presets() {
        let Ok(path) = std::env::var("GENESIS_TEST_VGM") else {
            return;
        };

        let data = crate::load(std::path::Path::new(&path)).unwrap();

        let decoded = crate::fm_instruments::decode(&data).unwrap();

        let catalog = crate::fm_catalog::build(&decoded.snapshots);

        assert_eq!(catalog.presets.len(), 28);
        assert_eq!(catalog.exact.len(), 40);
        assert_eq!(catalog.families.len(), 12);

        for snapshot in &decoded.snapshots {
            let raw = encode_raw(snapshot);
            let restored = decode_raw(&raw).unwrap();

            assert_eq!(encode_raw(&restored), raw);

            let instrument = &snapshot.instrument;

            let tyi = encode_tyi(instrument);

            assert_eq!(decode_tyi(&tyi).unwrap(), *instrument);

            let tfi = encode_tfi(instrument);

            assert_eq!(encode_tfi(&decode_tfi(&tfi).unwrap()), tfi);

            let vgi = encode_vgi(instrument);

            assert_eq!(encode_vgi(&decode_vgi(&vgi).unwrap()), vgi);
        }

        println!("Verified {} original snapshots", decoded.snapshots.len());
    }
}
