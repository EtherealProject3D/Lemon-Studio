// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::path::Path;
use std::collections::BTreeMap;

use os_model::{Note, ControlPoint, TimeMarker};
use crate::midi_file::{Imported, Part};

mod tempo;

pub const DEFAULT_BPM: f64 = 131.850;
pub const PPQ: u16 = 960;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FmOrder {
    #[default]
    Hardware,
    Family,
    Preset,
}

impl FmOrder {
    pub const OPTIONS: [(Self, &'static str); 3] = [
        (Self::Hardware, "Hardware channel"),
        (Self::Family, "Instrument family"),
        (Self::Preset, "Preset"),
    ];

    fn key(self, (channel, family, preset, exact): (usize, usize, usize, usize)) -> (usize, usize, usize, usize) {
        match self {
            Self::Hardware => (channel, family, preset, exact),
            Self::Family => (family, preset, channel, exact),
            Self::Preset => (preset, channel, family, exact),
        }
    }
}

pub struct GenesisData {
    pub imported: Imported,
    pub genny: Vec<Option<(os_model::PluginRef, f64, bool)>>,
    pub duration_ticks: u32,
    pub note_count: usize,
    pub pitch_count: usize,
    pub volume_count: usize,
    pub genny_register_writes: usize,
}

fn ticks(sample: u64, bpm: f64) -> u32 {
    (sample as f64 * bpm * f64::from(PPQ)
        / (60.0 * 44100.0)).round() as u32
}

type FmIdentity = (usize, usize, usize, usize);
type AssignedNote<'a> = (&'a os_vgm::midi::Note, Option<(usize, usize)>);

// Ignore only the operator levels that GENNY can restore at each key-on.
fn level_variant_key(snapshot: &os_vgm::fm_instruments::Snapshot) -> Vec<u8> {
    let mut normalized = *snapshot;
    for operator in &mut normalized.instrument.operators {
        operator.total_level = 0;
    }
    os_vgm::fm_catalog::identity_key(&normalized, os_vgm::fm_catalog::Identity::Exact)
}

fn pack_fm<'a, K: Ord>(
    groups: Vec<(FmIdentity, Vec<AssignedNote<'a>>)>,
    bpm: f64,
    key_for: impl Fn(FmIdentity, &[AssignedNote<'a>]) -> Option<K>,
    min_gap: u32,
) -> Vec<(FmIdentity, Vec<AssignedNote<'a>>)> {
    let mut combined: Vec<(FmIdentity, Vec<AssignedNote<'a>>)> = Vec::new();
    let mut candidates = BTreeMap::<K, Vec<usize>>::new();
    for (identity, mut notes) in groups {
        let Some(key) = key_for(identity, &notes) else {
            combined.push((identity, notes));
            continue;
        };
        notes.sort_by_key(|(note, _)| note.start);
        let matches = candidates.entry(key).or_default();
        let destination = matches.iter().copied().find(|&index| {
            independent(&combined[index].1, &notes, bpm, min_gap)
        });
        if let Some(index) = destination {
            combined[index].1.append(&mut notes);
            combined[index].1.sort_by_key(|(note, _)| note.start);
        } else {
            matches.push(combined.len());
            combined.push((identity, notes));
        }
    }
    combined
}

fn combine_matching<'a>(
    groups: Vec<(FmIdentity, Vec<AssignedNote<'a>>)>,
    bpm: f64,
    snapshots: &[os_vgm::fm_instruments::Snapshot],
) -> Vec<(FmIdentity, Vec<AssignedNote<'a>>)> {
    let eligible = |channel: usize, notes: &[AssignedNote<'a>]| {
        notes[0].1.is_some() && !(channel == 3 && notes.iter().any(|(_, assigned)| {
            assigned.is_some_and(|(index, _)| snapshots[index].mode & 0xc0 != 0)
        }))
    };
    let level_groups = pack_fm(groups, bpm, |(channel, ..), notes| {
        if !eligible(channel, notes) { return None; }
        let (index, _) = notes[0].1?;
        let snapshot = &snapshots[index];
        // A new level can still affect an earlier note's release tail on the shared plugin.
        if snapshot.instrument.operators.iter().any(|operator| operator.release() != 15) {
            return None;
        }
        Some((channel, level_variant_key(snapshot)))
    }, 0);
    pack_fm(level_groups, bpm, |(channel, family, preset, exact), notes| {
        if !eligible(channel, notes) { return None; }
        let (index, _) = notes[0].1?;
        let levels = snapshots[index].instrument.operators.map(|op| op.total_level);
        // Keep level-automated voices local to their hardware channel.
        notes.iter().all(|(_, assigned)| assigned.is_some_and(|(index, _)| {
            snapshots[index].instrument.operators.map(|op| op.total_level) == levels
        })).then_some((family, preset, exact))
    }, 1)
}

fn independent(a: &[AssignedNote<'_>], b: &[AssignedNote<'_>], bpm: f64, min_gap: u32) -> bool {
    let (mut left, mut right) = (0, 0);
    while let (Some((a, _)), Some((b, _))) = (a.get(left), b.get(right)) {
        let a_start = ticks(a.start, bpm);
        let b_start = ticks(b.start, bpm);
        let a_end = ticks(a.end, bpm).max(a_start.saturating_add(1));
        let b_end = ticks(b.end, bpm).max(b_start.saturating_add(1));
        if a_end.saturating_add(min_gap) <= b_start {
            left += 1;
        } else if b_end.saturating_add(min_gap) <= a_start {
            right += 1;
        } else {
            return false;
        }
    }
    true
}

#[cfg(test)]
#[test]
fn genesis_tempo_estimates_local_references() {
    let (Some(angel), Some(flying), Some(sky)) = (
        std::env::var_os("GENESIS_TEST_VGM"),
        std::env::var_os("GENESIS_TEMPO_FLYING"),
        std::env::var_os("GENESIS_TEMPO_SKY"),
    ) else { return };
    for (path, expected) in [(angel, 131.85), (flying, 150.0), (sky, 147.65)] {
        let form = GenesisForm::new(path.into()).unwrap();
        let bpm = form.bpm().unwrap();
        eprintln!("{}: {bpm:.3} BPM", form.path.file_name().unwrap().to_string_lossy());
        assert!((bpm - expected).abs() < 0.25);
        let data = load_extended(&form.path, bpm, form.mask, true, true).unwrap();
        let seconds = f64::from(data.duration_ticks) * 60.0 / (bpm * f64::from(PPQ));
        assert!((seconds - form.duration).abs() < 60.0 / (bpm * f64::from(PPQ)));
    }
}

#[cfg(test)]
#[test]
fn genny_reference_import_preserves_notes() {
    let (Some(vgm), Some(project)) = (
        std::env::var_os("GENESIS_TEST_VGM"),
        std::env::var_os("LEMON_GENNY_TEMPLATE"),
    ) else {
        return;
    };
    let path = Path::new(&vgm);
    let template = genny_template(Path::new(&project)).unwrap();
    let plain = load_extended(path, DEFAULT_BPM, 0x3ff, true, true).unwrap();
    let assigned = load_with_genny(path, DEFAULT_BPM, 0x3ff, true, true, Some(template.clone())).unwrap();
    let notes = |data: &GenesisData| {
        let mut keys: Vec<_> = data.imported.parts.iter().enumerate().flat_map(|(i, part)| {
            let offset = if data.genny.get(i).is_some_and(Option::is_some) { 12 } else { 0 };
            part.notes.iter().map(move |n| (n.position, n.length, n.key + offset, n.velocity))
        }).collect();
        keys.sort_unstable();
        keys
    };
    assert_eq!(notes(&plain), notes(&assigned));
    let combined = load_grouped(path, DEFAULT_BPM, 0x3ff, true, true, Some(template.clone()), FmOrder::Hardware, true).unwrap();
    assert_eq!(notes(&assigned), notes(&combined));
    assert_eq!(combined.genny_register_writes, assigned.genny_register_writes);
    assert_eq!(combined.volume_count, assigned.volume_count);
    let baseline_count = assigned.genny.iter().flatten().count();
    let combined_count = combined.genny.iter().flatten().count();
    eprintln!("FM rows: {baseline_count} separate, {combined_count} combined");
    for part in combined.imported.parts.iter().filter(|part| part.name.contains('+')) {
        eprintln!("Combined {}: {} notes", part.name, part.notes.len());
    }
    assert!(combined_count < baseline_count);
    let baseline_melody: Vec<_> = assigned.imported.parts.iter().filter(|part| part.name.starts_with("FM 2 - F5 ")).collect();
    let melody: Vec<_> = combined.imported.parts.iter().filter(|part| part.name.starts_with("FM 2 - F5 ")).collect();
    assert_eq!(baseline_melody.len(), 7);
    assert_eq!(melody.len(), 1);
    assert_eq!(melody[0].notes.len(), baseline_melody.iter().map(|p| p.notes.len()).sum::<usize>());
    assert!(melody[0].controls.iter().any(|point| point.param() == (os_model::target::PLUGIN_PARAM | 55)));
    assert_eq!(combined.imported.parts.iter().filter(|part| part.name.starts_with("FM 4 - F6 ")).count(), 2);

    assert_eq!(plain.volume_count, assigned.volume_count);
    assert!(assigned.genny.iter().flatten().count() > 6);
    assert_eq!(plain.genny_register_writes, 0);
    assert_eq!(assigned.genny_register_writes, 791);
    assert!(assigned.imported.parts.iter().flat_map(|part| &part.controls).any(|point| {
        point.param() == (os_model::target::PLUGIN_PARAM | 55)
    }));
    let lane = assigned.imported.parts.iter().find(|part| part.name == "FM 2 - F9 P14 E22").unwrap();
    let point = |tick, parameter, level| lane.controls.iter().any(|point| {
        point.position == tick
            && point.param() == (os_model::target::PLUGIN_PARAM | parameter)
            && point.value == os_model::target::plugin_point_value(0.0, 1.0, level)
    });
    assert!(point(14134, 55, 99.0 / 127.0)); // Restore the note's original level.
    assert!(point(15335, 118, 1.0)); // Write algorithm 7 before note-off.
    assert!(point(15338, 55, 95.0 / 127.0)); // Final level at this project tick.
    assert!(assigned.genny.iter().flatten().all(|(plugin, pan, _)| {
        plugin.id == "47454E58" && (-1.0..=1.0).contains(pan)
    }));
    for order in [FmOrder::Family, FmOrder::Preset] {
        let reordered = load_ordered(path, DEFAULT_BPM, 0x3ff, true, true, Some(template.clone()), order).unwrap();
        assert_eq!(notes(&assigned), notes(&reordered));
        assert_eq!(reordered.genny_register_writes, 791);
        let names = |data: &GenesisData| data.imported.parts.iter().map(|part| part.name.clone()).collect::<Vec<_>>();
        assert_ne!(names(&assigned), names(&reordered));
        for (part, plugin) in reordered.imported.parts.iter().zip(&reordered.genny) {
            let index = assigned.imported.parts.iter().position(|other| other.name == part.name).unwrap();
            assert_eq!(part.controls, assigned.imported.parts[index].controls);
            assert_eq!(plugin, &assigned.genny[index]);
        }
    }
}

pub fn load(
    path: &Path,
    bpm: f64,
    mask: u16,
    pitch: bool,
) -> Result<GenesisData, String> {
    load_extended(path, bpm, mask, pitch, true)
}

pub fn load_extended(
    path: &Path,
    bpm: f64,
    mask: u16,
    pitch: bool,
    volume: bool,
) -> Result<GenesisData, String> {
    load_with_genny(path, bpm, mask, pitch, volume, None)
}

pub fn genny_template(path: &Path) -> Result<os_model::PluginRef, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let file = os_flp::FlpFile::parse(&bytes).map_err(|e| e.to_string())?;
    let project = os_flp::project::load(&file).map_err(|e| e.to_string())?;
    let mut plugins = project.channels.iter().filter_map(crate::project_plugins::wrapped_channel)
        .filter(|plugin| plugin.format == "vst2" && plugin.id == "47454E58");
    let template = plugins.next().ok_or("No GENNY x64 VST2 state in the template project")?;
    if plugins.next().is_some() || os_vgm::genny::apply_instrument(&template.state, &Default::default()).is_none() {
        return Err("GENNY template must contain one compatible FM instrument".into());
    }
    Ok(template)
}

pub fn load_with_genny(
    path: &Path,
    bpm: f64,
    mask: u16,
    pitch: bool,
    volume: bool,
    template: Option<os_model::PluginRef>,
) -> Result<GenesisData, String> {
    load_grouped(path, bpm, mask, pitch, volume, template, FmOrder::Hardware, false)
}

#[cfg(test)]
pub fn load_ordered(
    path: &Path,
    bpm: f64,
    mask: u16,
    pitch: bool,
    volume: bool,
    template: Option<os_model::PluginRef>,
    order: FmOrder,
) -> Result<GenesisData, String> {
    load_grouped(path, bpm, mask, pitch, volume, template, order, false)
}

pub fn load_grouped(
    path: &Path,
    bpm: f64,
    mask: u16,
    pitch: bool,
    volume: bool,
    template: Option<os_model::PluginRef>,
    order: FmOrder,
    combine: bool,
) -> Result<GenesisData, String> {
    if !bpm.is_finite() || !(10.0..=400.0).contains(&bpm) {
        return Err("Invalid Genesis import tempo".into());
    }

    let bytes = os_vgm::load(path)
        .map_err(|e| e.to_string())?;

    let decoded = os_vgm::decode(&bytes)
        .map_err(|e| e.to_string())?;

    if decoded.samples != u64::from(decoded.header.total_samples) {
        return Err("Decoded duration does not match VGM header".into());
    }

    let notes = os_vgm::midi::reconstruct(
        &decoded.events,
        decoded.samples,
    );

    let duration_ticks = ticks(decoded.samples, bpm);

    let mut imported = Imported {
        tempo: Some(bpm),
        ..Imported::default()
    };

    let mut note_count = 0;
    let mut pitch_count = 0;
    let mut volume_count = 0;

    // First reconstruct each hardware channel and exact key-on configuration independently.
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    let mut snapshots = None;
    let mut register_writes = BTreeMap::<usize, Vec<_>>::new();
    if template.is_some() && mask & 0x3f != 0 {
        let decoded = os_vgm::fm_instruments::decode(&bytes).map_err(|e| e.to_string())?;
        let catalog = os_vgm::fm_catalog::build(&decoded.snapshots);
        let timeline = os_vgm::fm_timeline::build(&decoded, &catalog, &notes).map_err(|e| e.to_string())?;
        let mut assigned = vec![false; notes.len()];
        for assignment in timeline.notes {
            assigned[assignment.id - 1] = true;
            let note = &notes[assignment.id - 1];
            let key = (note.channel, assignment.instrument.family, assignment.instrument.preset, assignment.instrument.exact);
            let group = groups.entry(key).or_default();
            group.push((note, Some((assignment.snapshot - 1, assignment.id))));
        }
        for change in timeline.register_changes {
            let params = os_vgm::genny::register_parameters(change.register, change.operator, change.value);
            if !params.is_empty() {
                register_writes.entry(change.note).or_default().push((change, params));
            }
        }
        for (note, _) in notes.iter().zip(assigned).filter(|(_, assigned)| !assigned) {
            groups.entry((note.channel, 0, 0, 0)).or_default().push((note, None));
        }
        snapshots = Some(decoded.snapshots);
    } else {
        for note in &notes {
            groups.entry((note.channel, 0, 0, 0)).or_default().push((note, None));
        }
    }

    let mut genny = Vec::new();
    let mut genny_register_writes = 0;
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.retain(|((channel, ..), _)| (1..=6).contains(channel) && mask & (1 << (channel - 1)) != 0);
    if combine {
        groups = combine_matching(groups, bpm, snapshots.as_deref().unwrap_or_default());
    }
    groups.sort_by_key(|(ids, _)| order.key(*ids));
    for ((_, family, preset, exact), group) in groups {
        let mut sources: Vec<_> = group.iter().map(|(note, _)| note.channel).collect();
        sources.sort_unstable();
        sources.dedup();
        let hardware = sources.iter().map(usize::to_string).collect::<Vec<_>>().join("+");
        let plugin = match (&template, &snapshots, group[0].1) {
            (Some(template), Some(snapshots), Some((index, _))) => {
                let instrument = &snapshots[index].instrument;
                let state = os_vgm::genny::apply_instrument(&template.state, instrument)
                    .ok_or("Unsupported GENNY template")?;
                let mut plugin = template.clone();
                plugin.state = state;
                let (pan, enabled) = match (instrument.pan_left(), instrument.pan_right()) {
                    (true, false) => (-1.0, true),
                    (false, true) => (1.0, true),
                    (true, true) => (0.0, true),
                    (false, false) => (0.0, false),
                };
                Some((plugin, pan, enabled))
            }
            _ => None,
        };
        let level_changes = if let (Some(snapshots), Some((first, _))) = (&snapshots, group[0].1) {
            let initial = &snapshots[first].instrument.operators;
            (1..=4).filter(|&op| group.iter().any(|(_, assigned)| {
                assigned.is_some_and(|(index, _)| {
                    snapshots[index].instrument.operators[op - 1].total_level != initial[op - 1].total_level
                })
            })).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let mut part = Part {
            name: if !level_changes.is_empty() { format!("FM {hardware} - F{family} (level automation)") } else if exact == 0 { format!("FM {hardware}") } else { format!("FM {hardware} - F{family} P{preset} E{exact}") },
            notes: Vec::new(),
            controls: Vec::new(),
            bank: 0,
            program: 0,
        };

        let mut points = BTreeMap::<u32, i32>::new();

        let mut operator_points = BTreeMap::new();
        let mut reset_registers: std::collections::BTreeSet<_> = group.iter()
            .filter_map(|(_, assignment)| assignment.and_then(|(_, note_id)| register_writes.get(&note_id)))
            .flatten()
            .map(|(change, _)| (change.register, change.operator))
            .collect();
        reset_registers.extend(level_changes.into_iter().map(|operator| (0x40, Some(operator))));
        for (n, assignment) in group {
            let start = ticks(n.start, bpm);
            let end = ticks(n.end, bpm);

            // GENNY VST2 sounded one octave above the YM2612 reference at
            // the same MIDI key. PSG and unassigned FM retain the decoded key.
            let key = if plugin.is_some() { n.key.saturating_sub(12) } else { n.key };
            let low_key_cents = if plugin.is_some() { i32::from(12u8.saturating_sub(n.key)) * 100 } else { 0 };
            part.notes.push(Note {
                position: start,
                length: end.saturating_sub(start).max(1),
                key: u16::from(key),
                velocity: 100,
                ..Note::step(0, start)
            });

            if let (Some(snapshots), Some((index, note_id))) = (&snapshots, assignment) {
                let instrument = &snapshots[index].instrument;
                let mut insert = |tick, params: Vec<(u16, f64)>| {
                    for (param, level) in params {
                        let value = os_model::target::plugin_point_value(0.0, 1.0, level);
                        operator_points.insert((tick, os_model::target::PLUGIN_PARAM | param), value);
                    }
                };
                for &(register, operator) in &reset_registers {
                    let raw = if let Some(operator) = operator {
                        let op = &instrument.operators[operator - 1];
                        match register & 0xf0 {
                            0x30 => op.dt_mul,
                            0x40 => op.total_level,
                            0x50 => op.rs_ar,
                            0x60 => op.am_d1r,
                            0x70 => op.d2r,
                            0x80 => op.d1l_rr,
                            _ => unreachable!("unmapped operator register"),
                        }
                    } else {
                        instrument.algorithm_feedback
                    };
                    insert(start, os_vgm::genny::register_parameters(register, operator, raw));
                }
                if let Some(writes) = register_writes.get(&note_id) {
                    for (change, params) in writes {
                        insert(ticks(change.sample, bpm), params.clone());
                        genny_register_writes += 1;
                    }
                }
            }

            if pitch {
                let cents = |p: f64| {
                    ((p - f64::from(n.key)) * 100.0)
                        .round() as i32 - low_key_cents
                };

                points.insert(start, cents(n.pitch));

                for bend in &n.bends {
                    if bend.sample < n.end {
                        points.insert(
                            ticks(bend.sample, bpm),
                            cents(bend.pitch),
                        );
                    }
                }
            }
        }

        if part.notes.is_empty() {
            continue;
        }

        let mut last = None;

        for (position, value) in points {
            if position >= duration_ticks || last == Some(value) {
                continue;
            }

            part.controls.push(ControlPoint::new(
                position,
                0,
                ControlPoint::PITCH,
                value,
            ));

            last = Some(value);
        }

        part.notes.sort_by_key(|n| n.position);

        note_count += part.notes.len();
        pitch_count += part.controls.len();
        part.controls.extend(operator_points.into_iter().map(|((tick, param), value)| ControlPoint::new(tick, 0, param, value)));

        imported.parts.push(part);
        genny.push(plugin);
    }

    if mask & 0x03c0 != 0 && decoded.header.psg_clock != 0 {
        let psg = os_vgm::psg::decode(&bytes)
            .map_err(|e| e.to_string())?;

        if psg.samples != decoded.samples {
            return Err("FM and PSG timing mismatch".into());
        }

        let reconstructed =
            os_vgm::psg_notes::reconstruct(&psg);

        for channel in 1..=3usize {
            let bit = 1u16 << (channel + 5);

            if mask & bit == 0 {
                continue;
            }

            let mut part = Part {
                name: format!("PSG Tone {channel}"),
                notes: Vec::new(),
                controls: Vec::new(),
                bank: 0,
                program: 0,
            };

            let mut pitch_points =
                BTreeMap::<u32, i32>::new();

            let mut volume_points =
                BTreeMap::<u32, i32>::new();

            for n in reconstructed.notes.iter()
                .filter(|n| n.channel == channel)
            {
                let start = ticks(n.start, bpm);
                let end = ticks(n.end, bpm);

                let initial = n.volumes.first()
                    .map(|v| v.attenuation)
                    .unwrap_or(0);

                let velocity = if volume {
                    100
                } else {
                    os_vgm::psg_notes::expression(initial)
                        .max(1)
                };

                part.notes.push(Note {
                    position: start,
                    length: end.saturating_sub(start).max(1),
                    key: u16::from(n.key),
                    velocity,
                    ..Note::step(0, start)
                });

                if pitch {
                    let cents = |p: f64| {
                        ((p - f64::from(n.key)) * 100.0)
                            .round() as i32
                    };

                    pitch_points.insert(start, cents(n.pitch));

                    for bend in &n.bends {
                        if bend.sample < n.end {
                            pitch_points.insert(
                                ticks(bend.sample, bpm),
                                cents(bend.pitch),
                            );
                        }
                    }
                }

                if volume {
                    for point in &n.volumes {
                        volume_points.insert(
                            ticks(point.sample, bpm),
                            psg_volume(point.attenuation),
                        );
                    }

                    volume_points.insert(end, 0);
                }
            }

            if part.notes.is_empty() {
                continue;
            }

            pitch_count += append_points(
                &mut part,
                pitch_points,
                ControlPoint::PITCH,
                duration_ticks,
            );

            volume_count += append_points(
                &mut part,
                volume_points,
                ControlPoint::VOLUME,
                duration_ticks,
            );

            part.notes.sort_by_key(|n| n.position);

            part.controls.sort_by_key(
                |c| (c.position, c.param())
            );

            note_count += part.notes.len();
            imported.parts.push(part);
        }

        // PSG noise is represented as an editable guide.
        // Original chip noise synthesis is a later phase.

        if mask & (1u16 << 9) != 0 {
            let mut part = Part {
                name: "PSG Noise Guide".into(),
                notes: Vec::new(),
                controls: Vec::new(),
                bank: 0,
                program: 0,
            };

            let mut volume_points =
                BTreeMap::<u32, i32>::new();

            for n in &reconstructed.noise {
                let start = ticks(n.sample, bpm);
                let end = ticks(n.end, bpm);

                let key = if n.control & 4 != 0 {
                    42
                } else {
                    37
                };

                let velocity = if volume {
                    100
                } else {
                    os_vgm::psg_notes::expression(
                        n.attenuation
                    ).max(1)
                };

                part.notes.push(Note {
                    position: start,
                    length: end.saturating_sub(start).max(1),
                    key,
                    velocity,
                    ..Note::step(0, start)
                });

                if volume {
                    for point in &n.volumes {
                        volume_points.insert(
                            ticks(point.sample, bpm),
                            psg_volume(point.attenuation),
                        );
                    }

                    volume_points.insert(end, 0);
                }
            }

            if !part.notes.is_empty() {
                volume_count += append_points(
                    &mut part,
                    volume_points,
                    ControlPoint::VOLUME,
                    duration_ticks,
                );

                note_count += part.notes.len();
                imported.parts.push(part);
            }
        }
    }

    if imported.parts.is_empty() {
        return Err("No notes in selected Genesis channels".into());
    }

    if decoded.header.loop_samples > 0 {
        let loop_start = decoded.samples.saturating_sub(
            u64::from(decoded.header.loop_samples)
        );

        imported.markers.push(TimeMarker::new(
            ticks(loop_start, bpm),
            "Genesis loop start",
        ));

        imported.markers.push(TimeMarker::new(
            duration_ticks,
            "Genesis loop end",
        ));
    }

    Ok(GenesisData {
        genny,
        genny_register_writes,
        imported,
        duration_ticks,
        note_count,
        pitch_count,
        volume_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing() {
        assert_eq!(ticks(44100, 120.0), 1920);
        assert_eq!(ticks(0, DEFAULT_BPM), 0);
    }

    #[test]
    fn angel_island_reference() {
        let Some(path) = std::env::var_os("GENESIS_TEST_VGM") else {
            return;
        };

        let data = load(
            Path::new(&path),
            DEFAULT_BPM,
            0x3f,
            true,
        ).unwrap();

        assert_eq!(data.note_count, 1259);
        assert_eq!(data.imported.parts.len(), 5);
        assert_eq!(data.pitch_count, 7380);
        assert_eq!(data.imported.markers.len(), 2);

        println!(
            "Genesis reference: {} notes, {} pitch points, {} ticks",
            data.note_count,
            data.pitch_count,
            data.duration_ticks,
        );

        let clean = load(
            Path::new(&path),
            DEFAULT_BPM,
            0x3f,
            false,
        ).unwrap();

        assert_eq!(clean.note_count, 1259);
        assert_eq!(clean.pitch_count, 0);

        let selected = load(
            Path::new(&path),
            DEFAULT_BPM,
            1,
            true,
        ).unwrap();

        assert_eq!(selected.note_count, 258);
        assert_eq!(selected.imported.parts.len(), 1);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GenesisForm {
    pub path: std::path::PathBuf,
    pub version: u32,
    pub duration: f64,
    pub loop_start: Option<f64>,
    pub counts: [usize; 10],
    pub mask: u16,
    pub tempo: crate::dialog::Field,
    pub tempo_estimate: Option<f64>,
    pub pitch: bool,
    pub volume: bool,
    pub order: FmOrder,
    pub combine_fm: bool,
}

impl GenesisForm {
    pub fn new(path: std::path::PathBuf) -> Result<Self, String> {
        let bytes = os_vgm::load(&path)
            .map_err(|e| e.to_string())?;

        let decoded = os_vgm::decode(&bytes)
            .map_err(|e| e.to_string())?;

        let notes = os_vgm::midi::reconstruct(
            &decoded.events,
            decoded.samples,
        );

        let mut counts = [0usize; 10];
        let mut fm_onsets: [Vec<u64>; 6] = Default::default();
        let mut psg_onsets: [Vec<u64>; 3] = Default::default();

        for note in &notes {
            if (1..=6).contains(&note.channel) {
                counts[note.channel - 1] += 1;
                fm_onsets[note.channel - 1].push(note.start);
            }
        }

        if decoded.header.psg_clock != 0 {
            let psg = os_vgm::psg::decode(&bytes)
                .map_err(|e| e.to_string())?;

            if psg.samples != decoded.samples {
                return Err("FM and PSG timing mismatch".into());
            }

            let reconstructed =
                os_vgm::psg_notes::reconstruct(&psg);

            for note in &reconstructed.notes {
                if (1..=3).contains(&note.channel) {
                    counts[note.channel + 5] += 1;
                    psg_onsets[note.channel - 1].push(note.start);
                }
            }

            counts[9] = reconstructed.noise.len();
        }

        let mask = counts.iter().enumerate()
            .fold(0u16, |mask, (i, &count)| {
                if count > 0 {
                    mask | (1u16 << i)
                } else {
                    mask
                }
            });

        if mask == 0 {
            return Err("No reconstructable Genesis notes found".into());
        }

        let mut drums: BTreeMap<usize, Vec<u64>> = BTreeMap::new();
        if let Ok(dac) = os_vgm::dac::decode(&bytes) {
            for hit in dac.regions() {
                if let Some(bank) = hit.bank_offset {
                    drums.entry(bank).or_default().push(hit.start);
                }
            }
        }
        let drums: Vec<_> = drums.into_values().collect();
        let tempo_estimate = tempo::estimate([&drums, &fm_onsets, &psg_onsets], decoded.header.loop_samples);
        let mut tempo = crate::dialog::Field::default();
        if let Some(bpm) = tempo_estimate {
            tempo.set(&format!("{bpm:.3}"));
        }
        tempo.select_all();

        let loop_start = if decoded.header.loop_samples > 0 {
            Some(
                decoded.samples.saturating_sub(
                    u64::from(decoded.header.loop_samples)
                ) as f64 / 44100.0
            )
        } else {
            None
        };

        Ok(Self {
            path,
            version: decoded.header.version,
            duration: decoded.samples as f64 / 44100.0,
            loop_start,
            counts,
            mask,
            tempo,
            tempo_estimate,
            pitch: true,
            volume: true,
            order: FmOrder::default(),
            combine_fm: false,
        })
    }

    pub fn bpm(&self) -> Option<f64> {
        self.tempo.text.trim().parse::<f64>().ok()
            .filter(|b| b.is_finite() && (10.0..=400.0).contains(b))
    }

    pub fn selected_notes(&self) -> usize {
        self.counts.iter().enumerate()
            .filter(|(i, _)| self.mask & (1u16 << i) != 0)
            .map(|(_, count)| *count)
            .sum()
    }

    pub fn select_all(&mut self) {
        self.mask = self.counts.iter().enumerate()
            .fold(0u16, |mask, (i, &count)| {
                if count > 0 {
                    mask | (1u16 << i)
                } else {
                    mask
                }
            });
    }

    pub fn valid(&self) -> bool {
        self.bpm().is_some() && self.selected_notes() > 0
    }
}

#[cfg(test)]
mod form_tests {
    use super::*;

    #[test]
    fn reference_form() {
        let Some(path) = std::env::var_os("GENESIS_TEST_VGM") else {
            return;
        };

        let mut f = GenesisForm::new(path.into()).unwrap();

        assert_eq!(&f.counts[..6], &[258, 281, 265, 274, 181, 0]);
        assert!(f.counts[6] > 0);
        assert!(f.counts[7] > 0);
        assert_eq!(f.counts[8], 0);
        assert!(f.counts[9] > 0);

        assert_eq!(f.mask, 31 | 64 | 128 | 512);
        assert_eq!(f.mask.count_ones(), 8);

        let total: usize = f.counts.iter().sum();
        assert_eq!(f.selected_notes(), total);
        assert!(f.volume);
        assert!((f.bpm().unwrap() - 131.85).abs() < 0.15);
        assert!(f.pitch);
        assert!(f.valid());
        assert_eq!(f.loop_start, Some(0.0));

        f.mask = 1;
        assert_eq!(f.selected_notes(), 258);

        f.mask = 0;
        assert!(!f.valid());

        f.select_all();
        assert_eq!(f.selected_notes(), total);

        f.tempo.set("invalid");
        assert!(!f.valid());

        f.tempo.set("120");
        assert_eq!(f.bpm(), Some(120.0));
        assert!(f.valid());
    }
}
fn psg_volume(attenuation: u8) -> i32 {
    // Lemon Studio native volume control uses
    // MIDI-scale values multiplied by 100.
    (os_vgm::psg::attenuation_gain(attenuation)
        * 12700.0).round() as i32
}

fn append_points(
    part: &mut Part,
    points: BTreeMap<u32, i32>,
    parameter: u16,
    duration: u32,
) -> usize {
    let mut last = None;
    let mut count = 0;

    for (position, value) in points {
        if position >= duration || last == Some(value) {
            continue;
        }

        part.controls.push(ControlPoint::new(
            position,
            0,
            parameter,
            value,
        ));

        last = Some(value);
        count += 1;
    }

    count
}
#[cfg(test)]
mod psg_integration_tests {
    use super::*;

    #[test]
    fn native_volume_scale() {
        assert_eq!(psg_volume(0), 12700);
        assert_eq!(psg_volume(15), 0);
        assert_eq!(psg_volume(10), 1270);
    }

    #[test]
    fn native_psg_reference() {
        let Some(path) = std::env::var_os(
            "GENESIS_TEST_VGM"
        ) else {
            return;
        };

        let path = Path::new(&path);

        let form = GenesisForm::new(
            path.to_path_buf()
        ).unwrap();

        let all = load_extended(
            path, DEFAULT_BPM, form.mask, true, true
        ).unwrap();

        assert_eq!(all.imported.parts.len(), 8);
        assert_eq!(all.note_count, form.selected_notes());
        assert!(all.pitch_count > 7380);
        assert!(all.volume_count > 0);
        assert_eq!(all.imported.markers.len(), 2);

        let psg = load_extended(
            path, DEFAULT_BPM, 0x03c0, true, true
        ).unwrap();

        assert_eq!(psg.imported.parts.len(), 3);
        assert!(psg.pitch_count > 0);
        assert!(psg.volume_count > 0);

        assert_eq!(
            psg.imported.parts[0].name,
            "PSG Tone 1"
        );

        assert_eq!(
            psg.imported.parts[1].name,
            "PSG Tone 2"
        );

        assert_eq!(
            psg.imported.parts[2].name,
            "PSG Noise Guide"
        );

        for part in &psg.imported.parts {
            assert!(part.controls.iter().all(
                |c| c.position < psg.duration_ticks
            ));
        }

        let clean = load_extended(
            path, DEFAULT_BPM, 0x03c0, false, false
        ).unwrap();

        assert_eq!(clean.note_count, psg.note_count);
        assert_eq!(clean.pitch_count, 0);
        assert_eq!(clean.volume_count, 0);

        let no_volume = load_extended(
            path, DEFAULT_BPM, 0x03c0, true, false
        ).unwrap();

        assert_eq!(no_volume.volume_count, 0);
        assert!(no_volume.pitch_count > 0);

        let no_pitch = load_extended(
            path, DEFAULT_BPM, 0x03c0, false, true
        ).unwrap();

        assert_eq!(no_pitch.pitch_count, 0);
        assert!(no_pitch.volume_count > 0);

        let single = load_extended(
            path, DEFAULT_BPM, 1u16 << 6, true, true
        ).unwrap();

        assert_eq!(single.imported.parts.len(), 1);
        assert_eq!(
            single.imported.parts[0].name,
            "PSG Tone 1"
        );

        assert!(load_extended(
            path, DEFAULT_BPM, 1u16 << 8, true, true
        ).is_err());

        println!("Combined channels: {}", all.imported.parts.len());
        println!("Combined notes: {}", all.note_count);
        println!("Combined pitch points: {}", all.pitch_count);
        println!("Combined volume points: {}", all.volume_count);
        println!("PSG notes and regions: {}", psg.note_count);
        println!("PSG pitch points: {}", psg.pitch_count);
        println!("PSG volume points: {}", psg.volume_count);
        println!("Native PSG integration: PASS");
    }
}
