// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! GENNY x64 state encoding verified against local VGI imports.
//!
//! The caller owns the template. It must come from a matching GENNY instance
//! with one imported FM instrument. The plugin's preset bank stays local.

use crate::fm_instruments::Instrument;
use crate::fm_presets::{encode_detune, SLOT_ORDER};

/// A supported YM2612 register write as normalized GENNY VST2 parameters.
/// Operator indices use the timeline's one-based logical ordering.
pub fn register_parameters(register: u8, operator: Option<usize>, value: u8) -> Vec<(u16, f64)> {
    let norm = |value: u8, max: u8| f64::from(value) / f64::from(max);
    if let Some(operator) = operator {
        let Some(&base) = operator.checked_sub(1).and_then(|i| [53, 81, 67, 95].get(i)) else {
            return Vec::new();
        };
        return match register & 0xf0 {
            0x30 => vec![(base, norm(detune_parameter(value >> 4), 7)), (base + 1, norm(value & 15, 15))],
            0x40 => vec![(base + 2, norm(127 - (value & 127), 127))],
            0x50 => vec![(base + 4, norm(value >> 6, 3)), (base + 5, norm(31 - (value & 31), 31))],
            0x60 => vec![(base + 6, norm(31 - (value & 31), 31)), (base + 8, norm(value >> 7, 1))],
            0x70 => vec![(base + 7, norm(value & 31, 31))],
            0x80 => vec![(base + 9, norm(15 - (value >> 4), 15)), (base + 10, norm(15 - (value & 15), 15))],
            _ => Vec::new(),
        };
    }
    if (0xb0..=0xb2).contains(&register) {
        return vec![(114, norm((value >> 3) & 7, 7)), (118, norm(value & 7, 7))];
    }
    Vec::new()
}

fn detune_parameter(value: u8) -> u8 {
    [7, 6, 5, 0, 1, 2, 3][usize::from(encode_detune(value))]
}

/// Apply an FM snapshot to a local, five-character-name GENNY x64 template.
/// The layout is deliberately restricted to the capture format we verified.
pub fn apply_instrument(template: &[u8], instrument: &Instrument) -> Option<Vec<u8>> {
    const NAME_LENGTH: usize = 858;
    const STATE_LENGTH: usize = 2_492_413;
    if template.len() != STATE_LENGTH
        || template.get(..9)? != b"\xf7\xff\xff\xff\x0c\xfe\xff\xff\xff"
        || template.get(NAME_LENGTH..NAME_LENGTH + 4)? != 5u32.to_le_bytes()
        || !template.get(NAME_LENGTH + 4..NAME_LENGTH + 9)?.iter().all(u8::is_ascii_graphic)
    {
        return None;
    }

    let mut state = template.to_vec();
    let mut put = |offset: usize, value: f32| {
        state[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    for (slot, operator) in SLOT_ORDER.into_iter().enumerate() {
        let op = &instrument.operators[operator];
        let offset = 1081 + slot * 56;
        let detune = detune_parameter(op.detune());
        for (field, value) in [
            (0, detune as f32 / 7.0),
            (1, f32::from(op.multiplier()) / 15.0),
            (2, f32::from(127 - op.level()) / 127.0),
            (4, f32::from(op.rate_scaling()) / 3.0),
            (5, f32::from(31 - op.attack()) / 31.0),
            (6, f32::from(31 - op.decay()) / 31.0),
            (7, f32::from(op.secondary_decay()) / 31.0),
            (8, u8::from(op.amplitude_modulation()) as f32),
            (9, f32::from(15 - op.sustain_level()) / 15.0),
            (10, f32::from(15 - op.release()) / 15.0),
            (13, if op.ssg_enabled() { f32::from(op.ssg_shape() + 1) / 8.0 } else { 0.0 }),
        ] {
            put(offset + field * 4, value);
        }
    }
    let am = instrument.am_sensitivity();
    let fm = instrument.fm_sensitivity();
    let modulation = u8::from(am != 0 || fm != 0) as f32;
    put(1301, modulation);
    put(1305, f32::from(am) / 3.0);
    put(1309, f32::from(fm) / 7.0);
    put(1325, f32::from(instrument.feedback()) / 7.0);
    put(1341, f32::from(instrument.algorithm()) / 7.0);
    put(1517, modulation);
    Some(state)
}
