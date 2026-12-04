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
    pub volume_count: usize,
}

fn ticks(sample: u64, bpm: f64) -> u32 {
    (sample as f64 * bpm * f64::from(PPQ)
        / (60.0 * 44100.0)).round() as u32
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

    for channel in 1..=6usize {
        if mask & (1u16 << (channel - 1)) == 0 {
            continue;
        }

        let mut part = Part {
            name: format!("FM {channel}"),
            notes: Vec::new(),
            controls: Vec::new(),
            bank: 0,
            program: 0,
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
    pub pitch: bool,
    pub volume: bool,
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

        for note in &notes {
            if (1..=6).contains(&note.channel) {
                counts[note.channel - 1] += 1;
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
            volume: true,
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
        assert_eq!(f.bpm(), Some(131.850));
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