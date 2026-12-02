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

#[derive(Debug, Clone, PartialEq)]
pub struct GenesisForm {
    pub path: std::path::PathBuf,
    pub version: u32,
    pub duration: f64,
    pub loop_start: Option<f64>,
    pub counts: [usize; 6],
    pub mask: u8,
    pub tempo: crate::dialog::Field,
    pub pitch: bool,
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

        let mut counts = [0usize; 6];

        for note in &notes {
            if (1..=6).contains(&note.channel) {
                counts[note.channel - 1] += 1;
            }
        }

        let mask = counts.iter().enumerate()
            .fold(0u8, |mask, (i, &count)| {
                if count > 0 {
                    mask | (1u8 << i)
                } else {
                    mask
                }
            });

        if mask == 0 {
            return Err("No reconstructable FM notes found".into());
        }

        let mut tempo = crate::dialog::Field::default();
        tempo.set(&format!("{DEFAULT_BPM:.3}"));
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
            pitch: true,
        })
    }

    pub fn bpm(&self) -> Option<f64> {
        self.tempo.text.trim().parse::<f64>().ok()
            .filter(|b| b.is_finite() && (10.0..=400.0).contains(b))
    }

    pub fn selected_notes(&self) -> usize {
        self.counts.iter().enumerate()
            .filter(|(i, _)| self.mask & (1u8 << i) != 0)
            .map(|(_, count)| *count)
            .sum()
    }

    pub fn select_all(&mut self) {
        self.mask = self.counts.iter().enumerate()
            .fold(0u8, |mask, (i, &count)| {
                if count > 0 {
                    mask | (1u8 << i)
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

        assert_eq!(f.counts, [258, 281, 265, 274, 181, 0]);
        assert_eq!(f.mask, 31);
        assert_eq!(f.selected_notes(), 1259);
        assert_eq!(f.bpm(), Some(131.850));
        assert!(f.pitch);
        assert!(f.valid());
        assert_eq!(f.loop_start, Some(0.0));

        f.mask = 1;
        assert_eq!(f.selected_notes(), 258);

        f.mask = 0;
        assert!(!f.valid());

        f.select_all();
        assert_eq!(f.selected_notes(), 1259);

        f.tempo.set("invalid");
        assert!(!f.valid());

        f.tempo.set("120");
        assert_eq!(f.bpm(), Some(120.0));
        assert!(f.valid());
    }
}