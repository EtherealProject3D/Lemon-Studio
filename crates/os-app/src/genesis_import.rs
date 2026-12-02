use std::path::Path;
use std::collections::BTreeMap;

use os_model::{Note, ControlPoint, TimeMarker};
use crate::midi_file::{Imported, Part};

pub const DEFAULT_BPM: f64 = 131.850;
pub const PPQ: u16 = 960;

pub struct GenesisData {
    pub imported: Imported,
    pub duration_ticks: u32,
    pub note_count: usize,
    pub pitch_count: usize,
}

fn ticks(sample: u64, bpm: f64) -> u32 {
    (sample as f64 * bpm * f64::from(PPQ)
        / (60.0 * 44100.0)).round() as u32
}

pub fn load(
    path: &Path,
    bpm: f64,
    mask: u8,
    pitch: bool,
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

    for channel in 1..=6usize {
        if mask & (1u8 << (channel - 1)) == 0 {
            continue;
        }

        let mut part = Part {
            name: format!("FM {channel}"),
            notes: Vec::new(),
            controls: Vec::new(),
        };

        let mut points = BTreeMap::<u32, i32>::new();

        for n in notes.iter().filter(|n| n.channel == channel) {
            let start = ticks(n.start, bpm);
            let end = ticks(n.end, bpm);

            part.notes.push(Note {
                position: start,
                length: end.saturating_sub(start).max(1),
                key: u16::from(n.key),
                velocity: 100,
                ..Note::step(0, start)
            });

            if pitch {
                let cents = |p: f64| {
                    ((p - f64::from(n.key)) * 100.0)
                        .round() as i32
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

        imported.parts.push(part);
    }

    if imported.parts.is_empty() {
        return Err("No FM notes in selected channels".into());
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
        imported,
        duration_ticks,
        note_count,
        pitch_count,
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