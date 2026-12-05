// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::Path;

use crate::psg::{PsgDecoded, PsgEvent, EventKind};

pub const PPQ: u16 = 960;
pub const BEND_RANGE: f64 = 24.0;

#[derive(Debug, Clone, PartialEq)]
pub struct PitchPoint {
    pub sample: u64,
    pub pitch: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VolumePoint {
    pub sample: u64,
    pub attenuation: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PsgNote {
    pub channel: usize,
    pub start: u64,
    pub end: u64,
    pub key: u8,
    pub pitch: f64,
    pub bends: Vec<PitchPoint>,
    pub volumes: Vec<VolumePoint>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NoiseEvent {
    pub sample: u64,
    pub end: u64,
    pub control: u8,
    pub period: u16,
    pub attenuation: u8,
    pub volumes: Vec<VolumePoint>,
}

#[derive(Debug, Clone, Default)]
pub struct Reconstructed {
    pub notes: Vec<PsgNote>,
    pub noise: Vec<NoiseEvent>,
}

pub fn frequency_to_pitch(hz: f64) -> Option<f64> {
    if hz.is_finite() && hz > 0.0 {
        Some(69.0 + 12.0 * (hz / 440.0).log2())
    } else {
        None
    }
}

fn midi_key(pitch: f64) -> u8 {
    pitch.round().clamp(0.0, 127.0) as u8
}

pub fn expression(attenuation: u8) -> u8 {
    (crate::psg::attenuation_gain(attenuation) * 127.0)
        .round()
        .clamp(0.0, 127.0) as u8
}

pub fn sample_to_tick(sample: u64, bpm: f64) -> u64 {
    (sample as f64 * bpm * f64::from(PPQ)
        / (60.0 * 44100.0))
        .round() as u64
}

fn close_note(
    active: &mut Option<PsgNote>,
    end: u64,
    output: &mut Vec<PsgNote>,
) {
    if let Some(mut note) = active.take() {
        note.end = end;

        if note.end > note.start {
            output.push(note);
        }
    }
}

fn close_noise(
    active: &mut Option<NoiseEvent>,
    end: u64,
    output: &mut Vec<NoiseEvent>,
) {
    if let Some(mut note) = active.take() {
        note.end = end;

        if note.end > note.sample {
            output.push(note);
        }
    }
}

fn grouped(
    decoded: &PsgDecoded,
    channel: usize,
) -> BTreeMap<u64, Vec<&PsgEvent>> {
    let mut groups = BTreeMap::new();

    for event in &decoded.events {
        if event.channel == channel {
            groups
                .entry(event.sample)
                .or_insert_with(Vec::new)
                .push(event);
        }
    }

    groups
}

pub fn reconstruct(decoded: &PsgDecoded) -> Reconstructed {
    let mut output = Reconstructed::default();

    for channel in 1..=3 {
        let mut active: Option<PsgNote> = None;

        for (sample, events) in grouped(decoded, channel) {
            if sample >= decoded.samples {
                continue;
            }

            // Use the final register state at each sample.
            // This avoids false intermediate pitches when
            // low and high period bits are written together.
            let event = events.last().unwrap();

            let pitch = frequency_to_pitch(event.frequency);

            if event.attenuation >= 15 || pitch.is_none() {
                close_note(
                    &mut active,
                    sample,
                    &mut output.notes,
                );

                continue;
            }

            let pitch = pitch.unwrap();

            // A mute followed by an unmute at the same
            // timestamp can indicate a new articulation.
            let retrigger = events.iter().any(|e| {
                e.kind == EventKind::Volume
                    && e.attenuation == 15
            });

            let split = active.as_ref().is_some_and(|n| {
                retrigger ||
                (pitch - f64::from(n.key)).abs()
                    > BEND_RANGE
            });

            if split {
                close_note(
                    &mut active,
                    sample,
                    &mut output.notes,
                );
            }

            if let Some(note) = active.as_mut() {
                let last_pitch = note.bends.last()
                    .map(|p| p.pitch)
                    .unwrap_or(note.pitch);

                if (last_pitch - pitch).abs() > 1e-8 {
                    note.bends.push(PitchPoint {
                        sample,
                        pitch,
                    });
                }

                if note.volumes.last().map(|v| v.attenuation)
                    != Some(event.attenuation)
                {
                    note.volumes.push(VolumePoint {
                        sample,
                        attenuation: event.attenuation,
                    });
                }
            } else {
                active = Some(PsgNote {
                    channel,
                    start: sample,
                    end: sample,
                    key: midi_key(pitch),
                    pitch,
                    bends: Vec::new(),
                    volumes: vec![VolumePoint {
                        sample,
                        attenuation: event.attenuation,
                    }],
                });
            }
        }

        close_note(
            &mut active,
            decoded.samples,
            &mut output.notes,
        );
    }

    let mut active: Option<NoiseEvent> = None;

    for (sample, events) in grouped(decoded, 4) {
        if sample >= decoded.samples {
            continue;
        }

        let event = events.last().unwrap();

        if event.attenuation >= 15 {
            close_noise(
                &mut active,
                sample,
                &mut output.noise,
            );

            continue;
        }

        let retrigger = events.iter().any(|e| {
            e.kind == EventKind::Volume
                && e.attenuation == 15
        });

        let split = active.as_ref().is_some_and(|n| {
            retrigger ||
            n.control != event.noise_control ||
            n.period != event.period
        });

        if split {
            close_noise(
                &mut active,
                sample,
                &mut output.noise,
            );
        }

        if let Some(note) = active.as_mut() {
            if note.volumes.last().map(|v| v.attenuation)
                != Some(event.attenuation)
            {
                note.volumes.push(VolumePoint {
                    sample,
                    attenuation: event.attenuation,
                });
            }
        } else {
            active = Some(NoiseEvent {
                sample,
                end: sample,
                control: event.noise_control,
                period: event.period,
                attenuation: event.attenuation,
                volumes: vec![VolumePoint {
                    sample,
                    attenuation: event.attenuation,
                }],
            });
        }
    }

    close_noise(
        &mut active,
        decoded.samples,
        &mut output.noise,
    );

    output.notes.sort_by_key(|n| (n.start, n.channel));
    output
}

#[derive(Debug, Clone)]
struct MidiEvent {
    tick: u64,
    order: u8,
    bytes: Vec<u8>,
}

fn push(
    events: &mut Vec<MidiEvent>,
    tick: u64,
    order: u8,
    bytes: &[u8],
) {
    events.push(MidiEvent {
        tick,
        order,
        bytes: bytes.to_vec(),
    });
}

fn vlq(mut value: u64, output: &mut Vec<u8>) {
    let mut buffer = [0u8; 10];
    let mut index = buffer.len() - 1;

    buffer[index] = (value & 127) as u8;
    value >>= 7;

    while value > 0 {
        index -= 1;
        buffer[index] = ((value & 127) as u8) | 128;
        value >>= 7;
    }

    output.extend_from_slice(&buffer[index..]);
}

fn meta(kind: u8, text: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0xff, kind];
    vlq(text.len() as u64, &mut bytes);
    bytes.extend_from_slice(text);
    bytes
}

fn track(
    mut events: Vec<MidiEvent>,
    end: u64,
) -> Vec<u8> {
    events.sort_by_key(|e| (e.tick, e.order));

    let mut output = Vec::new();
    let mut last = 0;

    for event in events {
        vlq(event.tick.saturating_sub(last), &mut output);
        output.extend_from_slice(&event.bytes);
        last = event.tick;
    }

    vlq(end.saturating_sub(last), &mut output);
    output.extend_from_slice(&[0xff, 0x2f, 0]);

    output
}

fn bend_bytes(channel: u8, cents: f64) -> [u8; 3] {
    let value = (
        8192.0 + cents / (BEND_RANGE * 100.0) * 8192.0
    )
        .round()
        .clamp(0.0, 16383.0) as u16;

    [
        0xe0 | channel,
        (value & 127) as u8,
        ((value >> 7) & 127) as u8,
    ]
}

fn tone_track(
    notes: &[PsgNote],
    channel: usize,
    bpm: f64,
    duration: u64,
    expressive: bool,
) -> Vec<u8> {
    let midi_channel = (channel - 1) as u8;
    let mut events = Vec::new();

    let name = format!("PSG Tone {channel}");

    push(&mut events, 0, 0, &meta(3, name.as_bytes()));

    // General MIDI square lead, zero-based program 80.
    push(
        &mut events, 0, 0,
        &[0xc0 | midi_channel, 80],
    );

    // RPN pitch bend range: +/-24 semitones.
    for (cc, value) in [
        (101, 0), (100, 0), (6, 24),
        (38, 0), (101, 127), (100, 127),
    ] {
        push(
            &mut events, 0, 0,
            &[0xb0 | midi_channel, cc, value],
        );
    }

    for note in notes.iter().filter(|n| n.channel == channel) {
        let start = sample_to_tick(note.start, bpm);
        let end = sample_to_tick(note.end, bpm).max(start + 1);

        let initial = note.volumes.first()
            .map(|v| expression(v.attenuation))
            .unwrap_or(127);

        if expressive {
            push(
                &mut events, start, 2,
                &bend_bytes(
                    midi_channel,
                    (note.pitch - f64::from(note.key)) * 100.0,
                ),
            );

            for point in &note.bends {
                let tick = sample_to_tick(point.sample, bpm);

                if tick >= start && tick < end {
                    push(
                        &mut events, tick, 2,
                        &bend_bytes(
                            midi_channel,
                            (point.pitch - f64::from(note.key))
                                * 100.0,
                        ),
                    );
                }
            }

            for point in &note.volumes {
                let tick = sample_to_tick(point.sample, bpm);

                if tick >= start && tick < end {
                    push(
                        &mut events, tick, 2,
                        &[
                            0xb0 | midi_channel,
                            11,
                            expression(point.attenuation),
                        ],
                    );
                }
            }
        }

        let velocity = if expressive {
            100
        } else {
            initial.max(1)
        };

        push(
            &mut events, start, 3,
            &[0x90 | midi_channel, note.key, velocity],
        );

        push(
            &mut events, end, 1,
            &[0x80 | midi_channel, note.key, 0],
        );
    }

    track(events, duration)
}

fn noise_track(
    notes: &[NoiseEvent],
    bpm: f64,
    duration: u64,
    expressive: bool,
) -> Vec<u8> {
    let mut events = Vec::new();

    push(
        &mut events, 0, 0,
        &meta(3, b"PSG Noise - Percussion Guide"),
    );

    for note in notes {
        let start = sample_to_tick(note.sample, bpm);
        let end = sample_to_tick(note.end, bpm).max(start + 1);

        // Placeholder GM percussion mapping.
        // Original noise settings remain in CSV.
        let key = if note.control & 4 != 0 {
            42 // Closed hi-hat
        } else {
            37 // Side stick
        };

        if expressive {
            for point in &note.volumes {
                let tick = sample_to_tick(point.sample, bpm);

                if tick >= start && tick < end {
                    push(
                        &mut events, tick, 2,
                        &[0xb9, 11, expression(point.attenuation)],
                    );
                }
            }
        }

        let velocity = if expressive {
            100
        } else {
            expression(note.attenuation).max(1)
        };

        push(&mut events, start, 3, &[0x99, key, velocity]);
        push(&mut events, end, 1, &[0x89, key, 0]);
    }

    track(events, duration)
}

pub fn write_midi(
    path: &Path,
    reconstructed: &Reconstructed,
    channels: &[usize],
    samples: u64,
    loop_samples: u32,
    bpm: f64,
    expressive: bool,
) -> io::Result<()> {
    if !bpm.is_finite() || !(10.0..=400.0).contains(&bpm) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid BPM",
        ));
    }

    let duration = sample_to_tick(samples, bpm);
    let mut conductor = Vec::new();

    let tempo = (60_000_000.0 / bpm).round() as u32;

    push(
        &mut conductor, 0, 0,
        &[
            0xff, 0x51, 3,
            (tempo >> 16) as u8,
            (tempo >> 8) as u8,
            tempo as u8,
        ],
    );

    push(
        &mut conductor, 0, 0,
        &[0xff, 0x58, 4, 4, 2, 24, 8],
    );

    if loop_samples > 0 {
        let loop_start = samples.saturating_sub(
            u64::from(loop_samples)
        );

        push(
            &mut conductor,
            sample_to_tick(loop_start, bpm),
            0,
            &meta(6, b"Genesis loop start"),
        );

        push(
            &mut conductor, duration, 0,
            &meta(6, b"Genesis loop end"),
        );
    }

    let mut tracks = vec![track(conductor, duration)];

    for &channel in channels {
        if (1..=3).contains(&channel)
            && reconstructed.notes.iter().any(
                |n| n.channel == channel
            )
        {
            tracks.push(tone_track(
                &reconstructed.notes,
                channel,
                bpm,
                duration,
                expressive,
            ));
        }

        if channel == 4 && !reconstructed.noise.is_empty() {
            tracks.push(noise_track(
                &reconstructed.noise,
                bpm,
                duration,
                expressive,
            ));
        }
    }

    let mut file = std::fs::File::create(path)?;

    file.write_all(b"MThd")?;
    file.write_all(&6u32.to_be_bytes())?;
    file.write_all(&1u16.to_be_bytes())?;
    file.write_all(&(tracks.len() as u16).to_be_bytes())?;
    file.write_all(&PPQ.to_be_bytes())?;

    for bytes in tracks {
        file.write_all(b"MTrk")?;
        file.write_all(&(bytes.len() as u32).to_be_bytes())?;
        file.write_all(&bytes)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::psg::PsgState;

    const CLOCK: u32 = 3_579_545;

    fn decode_writes(
        writes: &[(u64, u8)],
        samples: u64,
    ) -> PsgDecoded {
        let mut state = PsgState::default();
        let mut events = Vec::new();

        for &(sample, value) in writes {
            state.write(sample, value, CLOCK, &mut events);
        }

        PsgDecoded {
            clock: CLOCK,
            samples,
            writes: writes.len() as u64,
            events,
        }
    }

    #[test]
    fn converts_a440() {
        assert_eq!(frequency_to_pitch(440.0), Some(69.0));
        assert_eq!(frequency_to_pitch(0.0), None);
    }

    #[test]
    fn volume_conversion() {
        assert_eq!(expression(0), 127);
        assert_eq!(expression(15), 0);
        assert_eq!(expression(10), 13);
    }

    #[test]
    fn coalesces_register_writes() {
        let decoded = decode_writes(&[
            (0, 0x8e),
            (0, 0x0f),
            (0, 0x90),
            (100, 0x9f),
        ], 200);

        let result = reconstruct(&decoded);

        assert_eq!(result.notes.len(), 1);
        assert_eq!(result.notes[0].key, 69);
        assert_eq!(result.notes[0].start, 0);
        assert_eq!(result.notes[0].end, 100);
    }

    #[test]
    fn preserves_volume_envelope() {
        let decoded = decode_writes(&[
            (0, 0x8e),
            (0, 0x0f),
            (0, 0x90),
            (10, 0x93),
            (20, 0x97),
            (30, 0x9f),
        ], 100);

        let result = reconstruct(&decoded);

        assert_eq!(result.notes.len(), 1);
        assert_eq!(result.notes[0].volumes.len(), 3);
        assert_eq!(result.notes[0].end, 30);
    }

    #[test]
    fn preserves_pitch_changes() {
        let decoded = decode_writes(&[
            (0, 0x8e),
            (0, 0x0f),
            (0, 0x90),
            (10, 0x8c),
            (10, 0x0f),
            (20, 0x9f),
        ], 100);

        let result = reconstruct(&decoded);

        assert_eq!(result.notes.len(), 1);
        assert_eq!(result.notes[0].bends.len(), 1);
        assert_eq!(result.notes[0].bends[0].sample, 10);
    }

    #[test]
    fn ignores_muted_tones() {
        let decoded = decode_writes(&[
            (0, 0xce),
            (0, 0x0f),
        ], 100);

        assert!(reconstruct(&decoded).notes.is_empty());
    }

    #[test]
    fn closes_at_track_end() {
        let decoded = decode_writes(&[
            (0, 0x8e),
            (0, 0x0f),
            (0, 0x90),
        ], 100);

        assert_eq!(reconstruct(&decoded).notes[0].end, 100);
    }

    #[test]
    fn recognizes_mute_and_unmute() {
        let decoded = decode_writes(&[
            (0, 0x8e),
            (0, 0x0f),
            (0, 0x90),
            (10, 0x9f),
            (10, 0x90),
            (20, 0x9f),
        ], 100);

        let result = reconstruct(&decoded);

        assert_eq!(result.notes.len(), 2);
        assert_eq!(result.notes[0].end, 10);
        assert_eq!(result.notes[1].start, 10);
    }

    #[test]
    fn reconstructs_noise() {
        let decoded = decode_writes(&[
            (0, 0xe4),
            (0, 0xf0),
            (10, 0xf5),
            (20, 0xff),
        ], 100);

        let result = reconstruct(&decoded);

        assert_eq!(result.noise.len(), 1);
        assert_eq!(result.noise[0].control, 4);
        assert_eq!(result.noise[0].end, 20);
        assert_eq!(result.noise[0].volumes.len(), 2);
    }

    #[test]
    fn preserves_sample_timing() {
        assert_eq!(sample_to_tick(44100, 120.0), 1920);
    }

    #[test]
    fn reference_track() {
        let Ok(path) = std::env::var("GENESIS_TEST_VGM")
        else {
            return;
        };

        let bytes = crate::load(Path::new(&path)).unwrap();
        let decoded = crate::psg::decode(&bytes).unwrap();
        let result = reconstruct(&decoded);

        assert!(result.notes.iter().any(|n| n.channel == 1));
        assert!(result.notes.iter().any(|n| n.channel == 2));
        assert!(!result.notes.iter().any(|n| n.channel == 3));
        assert!(!result.noise.is_empty());

        assert!(result.notes.iter().all(|n| {
            n.end > n.start &&
            n.end <= decoded.samples
        }));

        assert!(result.noise.iter().all(|n| {
            n.end > n.sample &&
            n.end <= decoded.samples
        }));

        for channel in 1..=3 {
            let notes: Vec<_> = result.notes.iter()
                .filter(|n| n.channel == channel)
                .collect();

            assert!(notes.windows(2).all(
                |w| w[0].end <= w[1].start
            ));
        }
    }
}
