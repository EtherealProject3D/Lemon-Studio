// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::collections::BTreeMap;
use std::io;

use crate::fm_catalog::{self, Catalog};
use crate::fm_instruments::{DecodedInstruments, RegisterEvent};
use crate::midi::Note;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstrumentIds {
    pub exact: usize,
    pub preset: usize,
    pub family: usize,
}

#[derive(Debug, Clone)]
pub struct AssignedNote {
    pub id: usize,
    pub channel: usize,
    pub start: u64,
    pub end: u64,
    pub key: u8,
    pub pitch: f64,
    pub snapshot: usize,
    pub snapshot_offset: usize,
    pub instrument: InstrumentIds,
}

#[derive(Debug, Clone, Copy)]
pub struct InstrumentChange {
    pub sample: u64,
    pub offset: usize,
    pub channel: usize,
    pub snapshot: usize,
    pub previous: Option<InstrumentIds>,
    pub current: InstrumentIds,
}

#[derive(Debug, Clone, Copy)]
pub struct RegisterChange {
    pub note: usize,
    pub sample: u64,
    pub offset: usize,
    pub channel: usize,
    pub port: u8,
    pub register: u8,
    pub operator: Option<usize>,
    pub previous: Option<u8>,
    pub value: u8,
    pub parameter: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Group {
    pub channel: usize,
    pub family: usize,
    pub preset: usize,
    pub notes: usize,
    pub first_sample: u64,
    pub last_sample: u64,
}

#[derive(Debug, Default)]
pub struct Timeline {
    pub notes: Vec<AssignedNote>,
    pub instrument_changes: Vec<InstrumentChange>,
    pub register_changes: Vec<RegisterChange>,
    pub groups: Vec<Group>,
    pub ambiguous_starts: usize,
    pub unmatched_notes: usize,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub fn parameter(event: &RegisterEvent) -> &'static str {
    if event.operator.is_some() {
        return match event.register & 0xf0 {
            0x30 => "detune_multiplier",
            0x40 => "total_level",
            0x50 => "rate_scaling_attack",
            0x60 => "amplitude_modulation_decay",
            0x70 => "secondary_decay",
            0x80 => "sustain_release",
            0x90 => "ssg_envelope",
            _ => "unknown",
        };
    }

    match event.register {
        0x22 => "global_lfo",
        0x27 => "channel3_mode",
        0x28 => "key_mask",
        0x2b => "dac_enable",
        0xb0..=0xb2 => "algorithm_feedback",
        0xb4..=0xb6 => "pan_modulation",
        _ => "unknown",
    }
}

fn applies(event: &RegisterEvent, channel: usize) -> bool {
    if event.register == 0x28 {
        return false;
    }

    if event.register == 0x22 && event.port == 0 {
        return true;
    }

    if event.register == 0x27 && event.port == 0 {
        return channel == 3;
    }

    if event.register == 0x2b && event.port == 0 {
        return channel == 6;
    }

    event.channel == Some(channel)
}

pub fn build(decoded: &DecodedInstruments, catalog: &Catalog, notes: &[Note]) -> io::Result<Timeline> {
    if decoded.snapshots.len() != catalog.assignments.len() {
        return Err(invalid("Catalog snapshot count mismatch"));
    }

    let mut timeline = Timeline::default();

    let mut starts: BTreeMap<(usize, u64), Vec<usize>> = BTreeMap::new();

    let mut last = [None; 6];

    // Preserve every key-on instrument assignment.
    // Record transitions separately from the note list.

    for (index, snapshot) in decoded.snapshots.iter().enumerate() {
        if !(1..=6).contains(&snapshot.channel) {
            return Err(invalid("Invalid snapshot channel"));
        }

        let assignment = catalog.assignments[index];

        let ids = InstrumentIds { exact: assignment.exact, preset: assignment.preset, family: assignment.family };

        starts.entry((snapshot.channel, snapshot.sample)).or_default().push(index);

        let previous = last[snapshot.channel - 1];

        if previous != Some(ids) {
            timeline.instrument_changes.push(InstrumentChange {
                sample: snapshot.sample,
                offset: snapshot.offset,
                channel: snapshot.channel,
                snapshot: index + 1,
                previous,
                current: ids,
            });

            last[snapshot.channel - 1] = Some(ids);
        }
    }

    // The existing MIDI reconstruction is authoritative
    // for note timing. Do not create additional notes
    // from repeated key-on writes.

    let last_key_off: BTreeMap<_, _> = decoded.events.iter()
        .filter(|event| event.port == 0 && event.register == 0x28 && event.value >> 4 == 0)
        .filter_map(|event| Some(((event.channel?, event.sample), event.offset)))
        .collect();
    for (index, note) in notes.iter().enumerate() {
        let Some(candidates) = starts.get(&(note.channel, note.start)) else {
            timeline.unmatched_notes += 1;
            continue;
        };

        // Reconstruction drops zero-length notes. A key-on terminated at
        // this sample cannot be the note that survived it.
        let key_off = last_key_off.get(&(note.channel, note.start));
        let candidates = candidates.iter().copied().filter(|&i| {
            key_off.is_none_or(|&offset| decoded.snapshots[i].offset > offset)
        });
        let Some(snapshot_index) = candidates.clone().last() else {
            timeline.unmatched_notes += 1;
            continue;
        };
        if candidates.take(2).count() > 1 {
            timeline.ambiguous_starts += 1;
        }
        let snapshot = decoded.snapshots[snapshot_index];
        let assignment = catalog.assignments[snapshot_index];

        timeline.notes.push(AssignedNote {
            id: index + 1,
            channel: note.channel,
            start: note.start,
            end: note.end,
            key: note.key,
            pitch: note.pitch,
            snapshot: snapshot_index + 1,
            snapshot_offset: snapshot.offset,
            instrument: InstrumentIds { exact: assignment.exact, preset: assignment.preset, family: assignment.family },
        });
    }

    // Track previous raw register values globally.
    // Retain changes occurring after a note's key-on
    // and before its reconstructed end.

    let mut previous_values: BTreeMap<(u8, u8), u8> = BTreeMap::new();

    for event in &decoded.events {
        let address = (event.port, event.register);

        let previous = previous_values.insert(address, event.value);

        if previous == Some(event.value) {
            continue;
        }

        for note in &timeline.notes {
            if event.sample < note.start
                || event.sample >= note.end
                || event.offset <= note.snapshot_offset
                || !applies(event, note.channel)
            {
                continue;
            }

            timeline.register_changes.push(RegisterChange {
                note: note.id,
                sample: event.sample,
                offset: event.offset,
                channel: note.channel,
                port: event.port,
                register: event.register,
                operator: event.operator,
                previous,
                value: event.value,
                parameter: parameter(event),
            });
        }
    }

    // Organize notes by source channel and preset.
    // Preserve channel separation for future panning
    // and independent pitch automation.

    let mut groups: BTreeMap<(usize, usize, usize), Group> = BTreeMap::new();

    for note in &timeline.notes {
        let key = (note.channel, note.instrument.family, note.instrument.preset);

        let group = groups.entry(key).or_insert(Group {
            channel: note.channel,
            family: note.instrument.family,
            preset: note.instrument.preset,
            notes: 0,
            first_sample: note.start,
            last_sample: note.end,
        });

        group.notes += 1;

        group.first_sample = group.first_sample.min(note.start);

        group.last_sample = group.last_sample.max(note.end);
    }

    timeline.groups = groups.into_values().collect();

    Ok(timeline)
}

pub fn reconstruct(data: &[u8]) -> io::Result<Timeline> {
    let decoded = crate::fm_instruments::decode(data)?;
    let catalog = fm_catalog::build(&decoded.snapshots);

    let fm = crate::decode(data)?;

    if decoded.samples != fm.samples {
        return Err(invalid("FM decoder timing mismatch"));
    }

    let notes = crate::midi::reconstruct(&fm.events, fm.samples);

    build(&decoded, &catalog, &notes)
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

    fn basic() -> Vec<u8> {
        vgm(&[
            0x52, 0x30, 0x01, 0x52, 0x40, 0x10, 0x52, 0xa4, 0x22, 0x52, 0xa0, 0x80, 0x52, 0x28, 0xf0, 0x62, 0x52, 0x40,
            0x20, 0x62, 0x52, 0x28, 0x00, 0x66,
        ])
    }

    #[test]
    fn assigns_original_note() {
        let t = reconstruct(&basic()).unwrap();

        assert_eq!(t.notes.len(), 1);
        assert_eq!(t.unmatched_notes, 0);
        assert_eq!(t.notes[0].channel, 1);
        assert_eq!(t.notes[0].start, 0);
        assert_eq!(t.notes[0].end, 1470);
        assert_eq!(t.notes[0].instrument.preset, 1);
    }

    #[test]
    fn captures_sustained_level_change() {
        let t = reconstruct(&basic()).unwrap();

        assert_eq!(t.register_changes.len(), 1);

        let c = t.register_changes[0];

        assert_eq!(c.sample, 735);
        assert_eq!(c.note, 1);
        assert_eq!(c.parameter, "total_level");
        assert_eq!(c.previous, Some(0x10));
        assert_eq!(c.value, 0x20);
        assert_eq!(c.operator, Some(1));
    }

    #[test]
    fn captures_initial_instrument() {
        let t = reconstruct(&basic()).unwrap();

        assert_eq!(t.instrument_changes.len(), 1);
        assert_eq!(t.instrument_changes[0].previous, None);
    }

    #[test]
    fn groups_notes_by_preset() {
        let t = reconstruct(&basic()).unwrap();

        assert_eq!(t.groups.len(), 1);
        assert_eq!(t.groups[0].notes, 1);
        assert_eq!(t.groups[0].first_sample, 0);
        assert_eq!(t.groups[0].last_sample, 1470);
    }

    #[test]
    fn preserves_same_sample_order() {
        let data = vgm(&[
            0x52, 0x40, 0x10, 0x52, 0xa4, 0x22, 0x52, 0xa0, 0x80, 0x52, 0x28, 0xf0, 0x52, 0x40, 0x20, 0x62, 0x52, 0x28,
            0x00, 0x66,
        ]);

        let t = reconstruct(&data).unwrap();

        assert_eq!(t.register_changes.len(), 1);
        assert_eq!(t.register_changes[0].sample, 0);
        assert_eq!(t.register_changes[0].previous, Some(0x10));
    }

    #[test]
    fn ignores_a_same_sample_note_ended_before_the_surviving_key_on() {
        let data = vgm(&[
            0x52, 0xa4, 0x22, 0x52, 0xa0, 0x80, 0x52, 0x28, 0xf0,
            0x52, 0x28, 0x00, 0x52, 0xb0, 0x07, 0x52, 0x28, 0xf0,
            0x62, 0x52, 0x28, 0x00, 0x66,
        ]);
        let timeline = reconstruct(&data).unwrap();
        assert_eq!(timeline.notes.len(), 1);
        assert_eq!(timeline.notes[0].snapshot, 2);
        assert_eq!(timeline.ambiguous_starts, 0);
        assert_eq!(timeline.unmatched_notes, 0);
    }

    #[test]
    fn ignores_unchanged_register_values() {
        let data = vgm(&[
            0x52, 0x40, 0x10, 0x52, 0xa4, 0x22, 0x52, 0xa0, 0x80, 0x52, 0x28, 0xf0, 0x62, 0x52, 0x40, 0x10, 0x62, 0x52,
            0x28, 0x00, 0x66,
        ]);

        let t = reconstruct(&data).unwrap();

        assert!(t.register_changes.is_empty());
    }

    #[test]
    fn excludes_other_channel_changes() {
        let data = vgm(&[
            0x52, 0xa4, 0x22, 0x52, 0xa0, 0x80, 0x52, 0x28, 0xf0, 0x62, 0x52, 0x41, 0x20, 0x62, 0x52, 0x28, 0x00, 0x66,
        ]);

        let t = reconstruct(&data).unwrap();

        assert!(t.register_changes.is_empty());
    }

    #[test]
    fn captures_global_lfo_change() {
        let data = vgm(&[
            0x52, 0x22, 0x00, 0x52, 0xa4, 0x22, 0x52, 0xa0, 0x80, 0x52, 0x28, 0xf0, 0x62, 0x52, 0x22, 0x0b, 0x62, 0x52,
            0x28, 0x00, 0x66,
        ]);

        let t = reconstruct(&data).unwrap();

        assert_eq!(t.register_changes.len(), 1);
        assert_eq!(t.register_changes[0].parameter, "global_lfo");
    }

    #[test]
    fn detects_preset_transition() {
        let data = vgm(&[
            0x52, 0x30, 0x01, 0x52, 0xa4, 0x22, 0x52, 0xa0, 0x80, 0x52, 0x28, 0xf0, 0x62, 0x52, 0x28, 0x00, 0x52, 0x30,
            0x02, 0x52, 0x28, 0xf0, 0x62, 0x52, 0x28, 0x00, 0x66,
        ]);

        let t = reconstruct(&data).unwrap();

        assert_eq!(t.notes.len(), 2);
        assert_eq!(t.groups.len(), 2);
        assert_eq!(t.instrument_changes.len(), 2);

        assert_ne!(t.notes[0].instrument.family, t.notes[1].instrument.family);
    }

    #[test]
    fn reference_timeline() {
        let Ok(path) = std::env::var("GENESIS_TEST_VGM") else {
            return;
        };

        let bytes = crate::load(std::path::Path::new(&path)).unwrap();

        let t = reconstruct(&bytes).unwrap();

        assert_eq!(t.notes.len(), 1259);
        assert_eq!(t.unmatched_notes, 0);

        assert_eq!(t.groups.iter().map(|g| g.notes).sum::<usize>(), 1259);

        let mut counts = [0usize; 6];

        for note in &t.notes {
            counts[note.channel - 1] += 1;

            assert!(note.start < note.end);
            assert!(note.end <= 2890103);

            assert!((1..=40).contains(&note.instrument.exact));
            assert!((1..=28).contains(&note.instrument.preset));
            assert!((1..=12).contains(&note.instrument.family));
        }

        assert_eq!(counts, [258, 281, 265, 274, 181, 0]);

        for change in &t.register_changes {
            let note = t.notes.iter().find(|n| n.id == change.note).unwrap();

            assert_eq!(note.channel, change.channel);
            assert!(change.sample >= note.start);
            assert!(change.sample < note.end);
            assert!(change.offset > note.snapshot_offset);
        }

        println!("Assigned notes: {}", t.notes.len());
        println!("Ambiguous starts: {}", t.ambiguous_starts);
        println!("Unmatched notes: {}", t.unmatched_notes);
        println!("Instrument transitions: {}", t.instrument_changes.len());
        println!("Sustained register changes: {}", t.register_changes.len());
        println!("Channel/preset groups: {}", t.groups.len());
    }
}
