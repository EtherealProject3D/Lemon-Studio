// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::{Decoded, FmEvent};
use std::io;
use std::path::Path;

pub const PPQ: u16 = 960;
const BEND_RANGE: f64 = 12.0;

#[derive(Debug, Clone)]
pub struct PitchPoint {
    pub sample: u64,
    pub pitch: f64,
}

#[derive(Debug, Clone)]
pub struct Note {
    pub channel: usize,
    pub start: u64,
    pub end: u64,
    pub key: u8,
    pub pitch: f64,
    pub bends: Vec<PitchPoint>,
}

#[derive(Debug, Clone)]
struct ActiveNote {
    start: u64,
    pitch: f64,
    mask: u8,
    bends: Vec<PitchPoint>,
}

pub fn frequency_to_midi(hz: f64) -> Option<f64> {
    if !hz.is_finite() || hz <= 0.0 {
        return None;
    }

    Some(69.0 + 12.0 * (hz / 440.0).log2())
}

fn finish(active: &mut Option<ActiveNote>, channel: usize, end: u64, notes: &mut Vec<Note>) {
    if let Some(n) = active.take() {
        if end <= n.start {
            return;
        }

        notes.push(Note {
            channel,
            start: n.start,
            end,
            key: n.pitch.round().clamp(0.0, 127.0) as u8,
            pitch: n.pitch,
            bends: n.bends,
        });
    }
}

pub fn reconstruct(events: &[FmEvent], end: u64) -> Vec<Note> {
    let mut active: [Option<ActiveNote>; 6] = std::array::from_fn(|_| None);

    let mut notes = Vec::new();

    for e in events {
        if !(1..=6).contains(&e.channel) {
            continue;
        }

        let slot = &mut active[e.channel - 1];

        match e.kind {
            "key_on" => {
                let Some(pitch) = frequency_to_midi(e.frequency) else {
                    continue;
                };

                if let Some(n) = slot.as_mut() {
                    let newly_enabled = e.key_mask & !n.mask;

                    if newly_enabled == 0 {
                        n.mask = e.key_mask;

                        if let Some(last) = n.bends.last() {
                            if (last.pitch - pitch).abs() < 0.00001 {
                                continue;
                            }
                        }

                        n.bends.push(PitchPoint {
                            sample: e.sample,
                            pitch,
                        });

                        continue;
                    }
                }

                finish(slot, e.channel, e.sample, &mut notes);

                *slot = Some(ActiveNote {
                    start: e.sample,
                    pitch,
                    mask: e.key_mask,
                    bends: vec![PitchPoint {
                        sample: e.sample,
                        pitch,
                    }],
                });
            }

            "key_off" => {
                finish(slot, e.channel, e.sample, &mut notes);
            }

            "pitch" => {
                if let Some(n) = slot.as_mut() {
                    if let Some(pitch) = frequency_to_midi(e.frequency) {
                        if e.sample == n.start {
                            n.pitch = pitch;
                            n.bends.clear();
                        }

                        if n.bends
                            .last()
                            .is_some_and(|last| (last.pitch - pitch).abs() < 0.00001)
                        {
                            continue;
                        }

                        n.bends.push(PitchPoint {
                            sample: e.sample,
                            pitch,
                        });
                    }
                }
            }

            _ => {}
        }
    }

    for (i, slot) in active.iter_mut().enumerate() {
        finish(slot, i + 1, end, &mut notes);
    }

    notes.sort_by_key(|n| (n.start, n.channel));
    notes
}

fn tempo_us(bpm: f64) -> u32 {
    (60_000_000.0 / bpm).round() as u32
}

pub fn sample_to_tick(sample: u64, bpm: f64) -> u64 {
    let us = tempo_us(bpm) as f64;

    (sample as f64 * 1_000_000.0 * PPQ as f64 / (44100.0 * us)).round() as u64
}

fn vlq(mut value: u64, out: &mut Vec<u8>) {
    let mut bytes = [0u8; 10];
    let mut pos = bytes.len() - 1;

    bytes[pos] = (value & 0x7f) as u8;
    value >>= 7;

    while value > 0 {
        pos -= 1;
        bytes[pos] = ((value & 0x7f) as u8) | 0x80;
        value >>= 7;
    }

    out.extend_from_slice(&bytes[pos..]);
}

fn meta(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut result = vec![0xff, kind];
    vlq(data.len() as u64, &mut result);
    result.extend_from_slice(data);
    result
}

fn bend_value(pitch: f64, key: u8) -> u16 {
    (8192.0 + (pitch - key as f64) / BEND_RANGE * 8192.0)
        .round()
        .clamp(0.0, 16383.0) as u16
}

fn bend_message(channel: u8, value: u16) -> Vec<u8> {
    vec![
        0xe0 | channel,
        (value & 127) as u8,
        ((value >> 7) & 127) as u8,
    ]
}

#[derive(Debug)]
struct Event {
    tick: u64,
    order: u8,
    bytes: Vec<u8>,
}

fn event(events: &mut Vec<Event>, tick: u64, order: u8, bytes: Vec<u8>) {
    events.push(Event { tick, order, bytes });
}

fn encode_track(mut events: Vec<Event>, end: u64) -> Vec<u8> {
    events.sort_by_key(|e| (e.tick, e.order));

    let mut result = Vec::new();
    let mut last = 0;

    for e in events {
        vlq(e.tick - last, &mut result);
        result.extend_from_slice(&e.bytes);
        last = e.tick;
    }

    vlq(end.saturating_sub(last), &mut result);
    result.extend_from_slice(&[0xff, 0x2f, 0]);

    result
}

fn conductor(decoded: &Decoded, bpm: f64) -> Vec<u8> {
    let mut events = Vec::new();

    event(&mut events, 0, 0, meta(3, b"VGM Timing"));

    let us = tempo_us(bpm);

    event(
        &mut events,
        0,
        1,
        meta(
            0x51,
            &[
                ((us >> 16) & 255) as u8,
                ((us >> 8) & 255) as u8,
                (us & 255) as u8,
            ],
        ),
    );

    event(&mut events, 0, 2, meta(0x58, &[4, 2, 24, 8]));

    let end = sample_to_tick(decoded.samples, bpm);

    if decoded.header.loop_offset.is_some() && decoded.header.loop_samples > 0 {
        let start = decoded
            .samples
            .saturating_sub(decoded.header.loop_samples as u64);

        event(
            &mut events,
            sample_to_tick(start, bpm),
            3,
            meta(6, b"Loop Start"),
        );

        event(&mut events, end, 3, meta(6, b"Loop End"));
    }

    encode_track(events, end)
}

fn fm_track(notes: &[Note], channel: usize, end: u64, bpm: f64, with_bends: bool) -> Vec<u8> {
    let mut events = Vec::new();
    let ch = (channel - 1) as u8;

    event(
        &mut events,
        0,
        0,
        meta(3, format!("FM {}", channel).as_bytes()),
    );

    event(&mut events, 0, 0, vec![0xc0 | ch, 0]);

    // RPN 0: pitch-bend sensitivity, 12 semitones.
    for (cc, value) in [(101, 0), (100, 0), (6, 12), (38, 0), (101, 127), (100, 127)] {
        event(&mut events, 0, 0, vec![0xb0 | ch, cc, value]);
    }

    let selected: Vec<&Note> = notes.iter().filter(|n| n.channel == channel).collect();

    for (index, n) in selected.iter().enumerate() {
        let start = sample_to_tick(n.start, bpm);
        let mut stop = sample_to_tick(n.end, bpm).max(start + 1);

        if let Some(next) = selected.get(index + 1) {
            let next_start = sample_to_tick(next.start, bpm);

            if next_start <= start {
                continue;
            }

            stop = stop.min(next_start);
        }

        event(
            &mut events,
            start,
            2,
            bend_message(
                ch,
                if with_bends {
                    bend_value(n.pitch, n.key)
                } else {
                    8192
                },
            ),
        );

        event(&mut events, start, 3, vec![0x90 | ch, n.key, 100]);

        if with_bends {
            let mut previous = bend_value(n.pitch, n.key);

            for p in &n.bends {
                let tick = sample_to_tick(p.sample, bpm);
                let value = bend_value(p.pitch, n.key);

                if tick <= start || tick >= stop || value == previous {
                    continue;
                }

                event(&mut events, tick, 4, bend_message(ch, value));

                previous = value;
            }
        }

        event(&mut events, stop, 1, vec![0x80 | ch, n.key, 0]);
    }

    encode_track(events, end)
}

pub fn write_midi(
    path: &Path,
    decoded: &Decoded,
    notes: &[Note],
    channels: &[usize],
    bpm: f64,
    with_bends: bool,
) -> io::Result<()> {
    if !bpm.is_finite() || !(10.0..=400.0).contains(&bpm) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Tempo must be between 10 and 400 BPM",
        ));
    }

    if channels.iter().any(|ch| !(1..=6).contains(ch)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid FM channel",
        ));
    }

    let end = sample_to_tick(decoded.samples, bpm);
    let mut tracks = vec![conductor(decoded, bpm)];

    for &channel in channels {
        tracks.push(fm_track(notes, channel, end, bpm, with_bends));
    }

    let mut result = Vec::new();

    result.extend_from_slice(b"MThd");
    result.extend_from_slice(&6u32.to_be_bytes());
    result.extend_from_slice(&1u16.to_be_bytes());
    result.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
    result.extend_from_slice(&PPQ.to_be_bytes());

    for track in tracks {
        result.extend_from_slice(b"MTrk");
        result.extend_from_slice(&(track.len() as u32).to_be_bytes());
        result.extend_from_slice(&track);
    }

    std::fs::write(path, result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fm(sample: u64, kind: &'static str, hz: f64, mask: u8) -> FmEvent {
        FmEvent {
            sample,
            channel: 1,
            kind,
            fnum: 0,
            block: 0,
            key_mask: mask,
            frequency: hz,
        }
    }

    #[test]
    fn converts_a440() {
        assert_eq!(frequency_to_midi(440.0), Some(69.0));
        assert_eq!(frequency_to_midi(880.0), Some(81.0));
        assert_eq!(frequency_to_midi(0.0), None);
    }

    #[test]
    fn preserves_timing() {
        assert_eq!(sample_to_tick(0, 120.0), 0);
        assert_eq!(sample_to_tick(22050, 120.0), 960);
        assert_eq!(sample_to_tick(44100, 120.0), 1920);
    }

    #[test]
    fn reconstructs_notes() {
        let events = vec![
            fm(0, "key_on", 440.0, 15),
            fm(22050, "key_off", 440.0, 0),
            fm(44100, "key_on", 880.0, 15),
            fm(66150, "key_off", 880.0, 0),
        ];

        let notes = reconstruct(&events, 88200);

        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].key, 69);
        assert_eq!(notes[0].end, 22050);
        assert_eq!(notes[1].key, 81);
        assert_eq!(notes[1].start, 44100);
    }

    #[test]
    fn preserves_pitch_changes() {
        let events = vec![
            fm(0, "key_on", 440.0, 15),
            fm(100, "pitch", 445.0, 15),
            fm(200, "pitch", 450.0, 15),
            fm(300, "key_off", 450.0, 0),
        ];

        let notes = reconstruct(&events, 300);

        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].bends.len(), 3);
    }

    #[test]
    fn ignores_repeated_key_on() {
        let events = vec![
            fm(0, "key_on", 440.0, 15),
            fm(100, "key_on", 440.0, 15),
            fm(200, "key_off", 440.0, 0),
        ];

        assert_eq!(reconstruct(&events, 200).len(), 1);
    }

    #[test]
    fn closes_active_note_at_end() {
        let events = vec![fm(100, "key_on", 440.0, 15)];
        let notes = reconstruct(&events, 500);

        assert_eq!(notes[0].end, 500);
    }

    #[test]
    fn encodes_variable_length_values() {
        let mut bytes = Vec::new();
        vlq(128, &mut bytes);
        assert_eq!(bytes, vec![0x81, 0x00]);
    }

    #[test]
    fn centers_pitch_bend() {
        assert_eq!(bend_value(69.0, 69), 8192);
    }
}
