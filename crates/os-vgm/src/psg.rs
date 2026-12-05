// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Tone,
    Volume,
    Noise,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PsgEvent {
    pub sample: u64,
    pub channel: usize,
    pub kind: EventKind,
    pub period: u16,
    pub attenuation: u8,
    pub frequency: f64,
    pub noise_control: u8,
}

#[derive(Debug, Clone)]
pub struct PsgDecoded {
    pub clock: u32,
    pub samples: u64,
    pub writes: u64,
    pub events: Vec<PsgEvent>,
}

#[derive(Debug, Clone)]
pub struct PsgState {
    pub tone: [u16; 3],
    pub attenuation: [u8; 4],
    pub noise: u8,
    latch_channel: usize,
    latch_volume: bool,
}

impl Default for PsgState {
    fn default() -> Self {
        Self {
            tone: [0; 3],
            attenuation: [15; 4],
            noise: 0,
            latch_channel: 0,
            latch_volume: false,
        }
    }
}

pub fn tone_frequency(clock: u32, period: u16) -> f64 {
    if period == 0 {
        return 0.0;
    }

    f64::from(clock) / (32.0 * f64::from(period))
}

pub fn attenuation_gain(level: u8) -> f64 {
    if level >= 15 {
        0.0
    } else {
        10.0_f64.powf(-f64::from(level) / 10.0)
    }
}

impl PsgState {
    fn event(
        &self,
        sample: u64,
        channel: usize,
        kind: EventKind,
        clock: u32,
    ) -> PsgEvent {
        let period = if channel < 3 {
            self.tone[channel]
        } else {
            match self.noise & 3 {
                0 => 16,
                1 => 32,
                2 => 64,
                _ => self.tone[2],
            }
        };

        PsgEvent {
            sample,
            channel: channel + 1,
            kind,
            period,
            attenuation: self.attenuation[channel],
            frequency: tone_frequency(clock, period),
            noise_control: self.noise,
        }
    }

    pub fn write(
        &mut self,
        sample: u64,
        value: u8,
        clock: u32,
        events: &mut Vec<PsgEvent>,
    ) {
        let latch = value & 0x80 != 0;

        if latch {
            self.latch_channel =
                usize::from((value >> 5) & 3);

            self.latch_volume = value & 0x10 != 0;
        }

        let ch = self.latch_channel;

        if self.latch_volume {
            let level = value & 0x0f;

            if self.attenuation[ch] != level {
                self.attenuation[ch] = level;

                events.push(self.event(
                    sample, ch, EventKind::Volume, clock
                ));
            }

            return;
        }

        if ch == 3 {
            self.noise = value & 7;

            // Preserve repeated noise writes:
            // they can reset the noise generator.
            events.push(self.event(
                sample, ch, EventKind::Noise, clock
            ));

            return;
        }

        let old = self.tone[ch];

        if latch {
            self.tone[ch] =
                (old & 0x03f0) | u16::from(value & 0x0f);
        } else {
            self.tone[ch] =
                (old & 0x000f) |
                (u16::from(value & 0x3f) << 4);
        }

        if self.tone[ch] != old {
            events.push(self.event(
                sample, ch, EventKind::Tone, clock
            ));

            if ch == 2 && self.noise & 3 == 3 {
                events.push(self.event(
                    sample, 3, EventKind::Noise, clock
                ));
            }
        }
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        message.into()
    )
}

fn take<'a>(
    data: &'a [u8],
    pos: &mut usize,
    count: usize,
) -> io::Result<&'a [u8]> {
    let end = pos.checked_add(count)
        .ok_or_else(|| invalid("VGM offset overflow"))?;

    let bytes = data.get(*pos..end)
        .ok_or_else(|| invalid("Truncated VGM command"))?;

    *pos = end;

    Ok(bytes)
}

pub fn decode(data: &[u8]) -> io::Result<PsgDecoded> {
    let header = crate::parse_header(data)?;
    let clock = header.psg_clock & 0x3fff_ffff;

    if header.psg_clock & 0x4000_0000 != 0 {
        return Err(invalid(
            "Dual PSG chips are not supported"
        ));
    }

    if clock == 0 {
        return Err(invalid("VGM has no PSG clock"));
    }

    let mut pos = header.data_offset;
    let mut sample = 0u64;
    let mut writes = 0u64;
    let mut events = Vec::new();
    let mut state = PsgState::default();
    let mut ended = false;

    while pos < data.len() {
        let offset = pos;
        let command = take(data, &mut pos, 1)?[0];

        match command {
            0x4f => {
                take(data, &mut pos, 1)?;
            }

            0x50 => {
                let value = take(data, &mut pos, 1)?[0];

                state.write(
                    sample, value, clock, &mut events
                );

                writes += 1;
            }

            0x52 | 0x53 => {
                take(data, &mut pos, 2)?;
            }

            0x61 => {
                let b = take(data, &mut pos, 2)?;

                sample += u64::from(
                    u16::from_le_bytes([b[0], b[1]])
                );
            }

            0x62 => sample += 735,
            0x63 => sample += 882,

            0x66 => {
                ended = true;
                break;
            }

            0x67 => {
                let b = take(data, &mut pos, 6)?;

                if b[0] != 0x66 {
                    return Err(invalid(
                        "Invalid VGM data block"
                    ));
                }

                let size = u32::from_le_bytes([
                    b[2], b[3], b[4], b[5]
                ]) & 0x7fff_ffff;

                take(data, &mut pos, size as usize)?;
            }

            0x70..=0x7f => {
                sample += u64::from(
                    (command & 0x0f) + 1
                );
            }

            0x80..=0x8f => {
                sample += u64::from(command & 0x0f);
            }

            0xe0 => {
                take(data, &mut pos, 4)?;
            }

            _ => {
                return Err(invalid(format!(
                    "Unsupported VGM command \
                     0x{command:02X} at 0x{offset:X}"
                )));
            }
        }
    }

    if !ended {
        return Err(invalid("Missing VGM end command"));
    }

    Ok(PsgDecoded {
        clock,
        samples: sample,
        writes,
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLOCK: u32 = 3_579_545;

    #[test]
    fn initial_channels_are_muted() {
        let state = PsgState::default();
        assert_eq!(state.attenuation, [15; 4]);
    }

    #[test]
    fn tone_register_latch_and_data() {
        let mut state = PsgState::default();
        let mut events = Vec::new();

        state.write(0, 0x85, CLOCK, &mut events);
        state.write(0, 0x12, CLOCK, &mut events);

        assert_eq!(state.tone[0], 0x125);
        assert_eq!(events.last().unwrap().channel, 1);
    }

    #[test]
    fn all_three_tone_channels_are_independent() {
        let mut state = PsgState::default();
        let mut events = Vec::new();

        for (latch, high) in [
            (0x81, 0x10),
            (0xa2, 0x20),
            (0xc3, 0x30),
        ] {
            state.write(0, latch, CLOCK, &mut events);
            state.write(0, high, CLOCK, &mut events);
        }

        assert_eq!(state.tone, [0x101, 0x202, 0x303]);
    }

    #[test]
    fn volume_latch_and_data() {
        let mut state = PsgState::default();
        let mut events = Vec::new();

        state.write(10, 0xb4, CLOCK, &mut events);
        state.write(20, 0x07, CLOCK, &mut events);

        assert_eq!(state.attenuation[1], 7);
        assert_eq!(events[0].sample, 10);
        assert_eq!(events[1].sample, 20);
        assert_eq!(events[1].kind, EventKind::Volume);
    }

    #[test]
    fn attenuation_levels() {
        assert_eq!(attenuation_gain(0), 1.0);
        assert_eq!(attenuation_gain(15), 0.0);

        assert!(
            (attenuation_gain(10) - 0.1).abs() < 1e-10
        );
    }

    #[test]
    fn noise_control_and_repeated_writes() {
        let mut state = PsgState::default();
        let mut events = Vec::new();

        state.write(0, 0xe4, CLOCK, &mut events);
        state.write(100, 0xe4, CLOCK, &mut events);

        assert_eq!(state.noise, 4);
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].channel, 4);
        assert_eq!(events[1].period, 16);
    }

    #[test]
    fn noise_tracks_tone_three() {
        let mut state = PsgState::default();
        let mut events = Vec::new();

        state.write(0, 0xe7, CLOCK, &mut events);
        state.write(10, 0xc5, CLOCK, &mut events);
        state.write(10, 0x10, CLOCK, &mut events);

        let last = events.last().unwrap();

        assert_eq!(last.channel, 4);
        assert_eq!(last.period, 0x105);
        assert_eq!(last.sample, 10);
    }

    #[test]
    fn frequency_conversion() {
        let f = tone_frequency(CLOCK, 254);

        assert!((f - 440.396776574803).abs() < 0.01);
    }

    #[test]
    fn truncated_commands_are_rejected() {
        let mut pos = 0;

        assert!(take(&[0x50], &mut pos, 2).is_err());
    }

    #[test]
    fn reference_track() {
        let Ok(path) = std::env::var("GENESIS_TEST_VGM")
        else {
            return;
        };

        let data = crate::load(
            std::path::Path::new(&path)
        ).unwrap();

        let psg = decode(&data).unwrap();
        let fm = crate::decode(&data).unwrap();

        assert_eq!(psg.samples, fm.samples);
        assert_eq!(psg.writes, fm.psg_writes);
        assert_eq!(psg.samples, 2_890_103);
        assert_eq!(psg.writes, 4_269);

        assert!(psg.events.windows(2).all(
            |w| w[0].sample <= w[1].sample
        ));

        assert!(psg.events.iter().all(
            |e| (1..=4).contains(&e.channel)
        ));
    }
}
