// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::collections::BTreeMap;
use crate::fm_instruments::{Instrument, Snapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identity {
    Exact,
    Preset,
    Family,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: usize,
    pub representative: Snapshot,
    pub occurrences: usize,
    pub channel_counts: [usize; 6],
    pub first_sample: u64,
    pub last_sample: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct Assignment {
    pub snapshot: usize,
    pub exact: usize,
    pub preset: usize,
    pub family: usize,
}

#[derive(Debug, Default)]
pub struct Catalog {
    pub exact: Vec<Entry>,
    pub presets: Vec<Entry>,
    pub families: Vec<Entry>,
    pub assignments: Vec<Assignment>,
}

// All identity keys preserve logical operator order.
//
// Exact:
//   Raw instrument registers and global LFO/mode state.
//
// Preset:
//   Defined instrument bits, excluding stereo pan.
//   Includes operator levels and modulation sensitivity.
//
// Family:
//   Same as preset, but excludes operator total levels.
//   Family membership is a grouping heuristic, not proof
//   of identical timbre.

pub fn identity_key(snapshot: &Snapshot, identity: Identity) -> Vec<u8> {
    let inst = &snapshot.instrument;
    let mut key = Vec::with_capacity(32);

    for op in &inst.operators {
        match identity {
            Identity::Exact => {
                key.extend_from_slice(&[op.dt_mul, op.total_level, op.rs_ar, op.am_d1r, op.d2r, op.d1l_rr, op.ssg_eg]);
            }

            Identity::Preset | Identity::Family => {
                key.extend_from_slice(&[
                    op.dt_mul & 0x7f,
                    if identity == Identity::Family { 0 } else { op.total_level & 0x7f },
                    op.rs_ar & 0xdf,
                    op.am_d1r & 0x9f,
                    op.d2r & 0x1f,
                    op.d1l_rr,
                    // Shape bits are inactive when
                    // the SSG envelope is disabled.
                    if op.ssg_eg & 8 != 0 { op.ssg_eg & 0x0f } else { 0 },
                ]);
            }
        }
    }

    match identity {
        Identity::Exact => {
            key.push(inst.algorithm_feedback);
            key.push(inst.pan_modulation);
            key.push(snapshot.lfo);
            key.push(snapshot.mode);
        }

        Identity::Preset | Identity::Family => {
            key.push(inst.algorithm_feedback & 0x3f);

            // Retain AMS and FMS, but ignore pan.
            key.push(inst.pan_modulation & 0x37);

            // LFO frequency matters only when enabled.
            key.push(if snapshot.lfo & 8 != 0 { snapshot.lfo & 0x0f } else { 0 });

            // Channel 3 special mode is contextual.
            // Do not apply it to unrelated channels.
            key.push(if snapshot.channel == 3 { snapshot.mode & 0xc0 } else { 0 });
        }
    }

    key
}

pub fn fingerprint(key: &[u8]) -> String {
    use std::fmt::Write;

    let mut output = String::with_capacity(key.len() * 2);

    for byte in key {
        write!(&mut output, "{byte:02X}").unwrap();
    }

    output
}

fn insert(entries: &mut Vec<Entry>, lookup: &mut BTreeMap<Vec<u8>, usize>, key: Vec<u8>, snapshot: &Snapshot) -> usize {
    if let Some(&index) = lookup.get(&key) {
        let entry = &mut entries[index];

        entry.occurrences += 1;
        entry.channel_counts[snapshot.channel - 1] += 1;
        entry.first_sample = entry.first_sample.min(snapshot.sample);
        entry.last_sample = entry.last_sample.max(snapshot.sample);

        return entry.id;
    }

    let index = entries.len();
    let id = index + 1;

    let mut channel_counts = [0usize; 6];
    channel_counts[snapshot.channel - 1] = 1;

    entries.push(Entry {
        id,
        representative: *snapshot,
        occurrences: 1,
        channel_counts,
        first_sample: snapshot.sample,
        last_sample: snapshot.sample,
    });

    lookup.insert(key, index);

    id
}

pub fn build(snapshots: &[Snapshot]) -> Catalog {
    let mut catalog = Catalog::default();

    let mut exact_lookup = BTreeMap::new();
    let mut preset_lookup = BTreeMap::new();
    let mut family_lookup = BTreeMap::new();

    for (index, snapshot) in snapshots.iter().enumerate() {
        let exact = insert(&mut catalog.exact, &mut exact_lookup, identity_key(snapshot, Identity::Exact), snapshot);

        let preset =
            insert(&mut catalog.presets, &mut preset_lookup, identity_key(snapshot, Identity::Preset), snapshot);

        let family =
            insert(&mut catalog.families, &mut family_lookup, identity_key(snapshot, Identity::Family), snapshot);

        catalog.assignments.push(Assignment { snapshot: index + 1, exact, preset, family });
    }

    catalog
}

pub fn shared_channels(entry: &Entry) -> usize {
    entry.channel_counts.iter().filter(|&&count| count > 0).count()
}

pub fn carrier_mask(instrument: &Instrument) -> u8 {
    match instrument.algorithm() {
        0..=3 => 0b1000,
        4 => 0b1010,
        5 | 6 => 0b1110,
        7 => 0b1111,
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fm_instruments::Operator;

    fn snapshot() -> Snapshot {
        Snapshot { sample: 0, offset: 64, channel: 1, key_mask: 15, lfo: 0, mode: 0, instrument: Instrument::default() }
    }

    #[test]
    fn identical_snapshots_merge() {
        let a = snapshot();
        let mut b = a;

        b.sample = 735;
        b.offset = 100;

        let c = build(&[a, b]);

        assert_eq!(c.exact.len(), 1);
        assert_eq!(c.presets.len(), 1);
        assert_eq!(c.families.len(), 1);
        assert_eq!(c.exact[0].occurrences, 2);
        assert_eq!(c.exact[0].last_sample, 735);
    }

    #[test]
    fn panning_is_not_a_new_preset() {
        let mut a = snapshot();
        let mut b = a;

        a.instrument.pan_modulation = 0x80;
        b.instrument.pan_modulation = 0x40;

        let c = build(&[a, b]);

        assert_eq!(c.exact.len(), 2);
        assert_eq!(c.presets.len(), 1);
        assert_eq!(c.families.len(), 1);
    }

    #[test]
    fn levels_create_preset_variants() {
        let a = snapshot();
        let mut b = a;

        b.instrument.operators[0].total_level = 20;

        let c = build(&[a, b]);

        assert_eq!(c.exact.len(), 2);
        assert_eq!(c.presets.len(), 2);
        assert_eq!(c.families.len(), 1);
    }

    #[test]
    fn algorithm_creates_new_family() {
        let a = snapshot();
        let mut b = a;

        b.instrument.algorithm_feedback = 7;

        let c = build(&[a, b]);

        assert_eq!(c.families.len(), 2);
    }

    #[test]
    fn multiplier_creates_new_family() {
        let a = snapshot();
        let mut b = a;

        b.instrument.operators[1].dt_mul = 3;

        let c = build(&[a, b]);

        assert_eq!(c.families.len(), 2);
    }

    #[test]
    fn envelope_creates_new_family() {
        let a = snapshot();
        let mut b = a;

        b.instrument.operators[2].rs_ar = 0x1f;

        let c = build(&[a, b]);

        assert_eq!(c.families.len(), 2);
    }

    #[test]
    fn unused_bits_are_normalized() {
        let a = snapshot();
        let mut b = a;

        b.instrument.operators[0].dt_mul = 0x80;
        b.instrument.operators[0].rs_ar = 0x20;
        b.instrument.operators[0].ssg_eg = 7;
        b.instrument.algorithm_feedback = 0xc0;

        let c = build(&[a, b]);

        assert_eq!(c.exact.len(), 2);
        assert_eq!(c.presets.len(), 1);
    }

    #[test]
    fn preserves_modulation_sensitivity() {
        let a = snapshot();
        let mut b = a;

        b.instrument.pan_modulation = 0x23;

        let c = build(&[a, b]);

        assert_eq!(c.presets.len(), 2);
        assert_eq!(c.families.len(), 2);
    }

    #[test]
    fn disabled_lfo_rate_is_ignored() {
        let a = snapshot();
        let mut b = a;

        b.lfo = 7;

        assert_eq!(build(&[a, b]).presets.len(), 1);

        b.lfo = 15;

        assert_eq!(build(&[a, b]).presets.len(), 2);
    }

    #[test]
    fn identifies_shared_instruments() {
        let a = snapshot();
        let mut b = a;

        b.channel = 2;

        let c = build(&[a, b]);

        assert_eq!(c.presets.len(), 1);
        assert_eq!(shared_channels(&c.presets[0]), 2);
        assert_eq!(c.presets[0].channel_counts[0], 1);
        assert_eq!(c.presets[0].channel_counts[1], 1);
    }

    #[test]
    fn special_mode_is_channel_specific() {
        let a = snapshot();
        let mut b = a;

        b.mode = 0x40;

        assert_eq!(build(&[a, b]).presets.len(), 1);

        b.channel = 3;

        assert_eq!(build(&[a, b]).presets.len(), 2);
    }

    #[test]
    fn carrier_masks_match_algorithms() {
        let expected = [8, 8, 8, 8, 10, 14, 14, 15];

        for (algorithm, mask) in expected.iter().enumerate() {
            let inst = Instrument { algorithm_feedback: algorithm as u8, ..Instrument::default() };

            assert_eq!(carrier_mask(&inst), *mask);
        }
    }

    #[test]
    fn preserves_operator_order() {
        let mut a = snapshot();
        let mut b = a;

        a.instrument.operators[0] = Operator { dt_mul: 1, ..Operator::default() };

        b.instrument.operators[1] = a.instrument.operators[0];

        assert_eq!(build(&[a, b]).families.len(), 2);
    }

    #[test]
    fn exact_key_contains_all_registers() {
        let a = snapshot();
        let key = identity_key(&a, Identity::Exact);

        assert_eq!(key.len(), 32);
        assert_eq!(fingerprint(&key).len(), 64);
    }

    #[test]
    fn reference_catalog() {
        let Ok(path) = std::env::var("GENESIS_TEST_VGM") else {
            return;
        };

        let data = crate::load(std::path::Path::new(&path)).unwrap();

        let decoded = crate::fm_instruments::decode(&data).unwrap();

        let c = build(&decoded.snapshots);

        assert_eq!(c.assignments.len(), 1268);

        assert!(c.exact.len() <= 1268);
        assert!(c.presets.len() <= c.exact.len());
        assert!(c.families.len() <= c.presets.len());
        assert!(!c.families.is_empty());

        for entries in [&c.exact, &c.presets, &c.families] {
            assert_eq!(entries.iter().map(|e| e.occurrences).sum::<usize>(), 1268);

            for entry in entries {
                assert_eq!(entry.channel_counts.iter().sum::<usize>(), entry.occurrences);
            }
        }

        for (snapshot, assignment) in decoded.snapshots.iter().zip(&c.assignments) {
            for (identity, entry) in [
                (Identity::Exact, &c.exact[assignment.exact - 1]),
                (Identity::Preset, &c.presets[assignment.preset - 1]),
                (Identity::Family, &c.families[assignment.family - 1]),
            ] {
                assert_eq!(identity_key(snapshot, identity), identity_key(&entry.representative, identity));
            }
        }

        println!("Exact configurations: {}", c.exact.len());
        println!("Unique presets: {}", c.presets.len());
        println!("Instrument families: {}", c.families.len());
    }
}
