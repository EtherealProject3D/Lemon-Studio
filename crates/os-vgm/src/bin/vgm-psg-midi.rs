// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::error::Error;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::Path;

use os_vgm::psg;
use os_vgm::psg_notes::{self, expression};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();

    if args.len() < 3 || args.len() > 4 {
        return Err(
            "Usage: vgm-psg-midi <input> <output> [bpm]"
                .into()
        );
    }

    let bpm: f64 = args.get(3)
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(131.850);

    if !bpm.is_finite() || !(10.0..=400.0).contains(&bpm) {
        return Err("Invalid BPM".into());
    }

    let bytes = os_vgm::load(Path::new(&args[1]))?;
    let header = os_vgm::parse_header(&bytes)?;
    let decoded = psg::decode(&bytes)?;
    let result = psg_notes::reconstruct(&decoded);

    let folder = Path::new(&args[2]);
    fs::create_dir_all(folder)?;

    let mut notes = BufWriter::new(fs::File::create(
        folder.join("PSG-Notes.csv")
    )?);

    let mut bends = BufWriter::new(fs::File::create(
        folder.join("PSG-Pitch-Points.csv")
    )?);

    let mut volumes = BufWriter::new(fs::File::create(
        folder.join("PSG-Volume-Points.csv")
    )?);

    let mut noise = BufWriter::new(fs::File::create(
        folder.join("PSG-Noise-Notes.csv")
    )?);

    writeln!(
        notes,
        "id,channel,start_sample,end_sample,\
         start_seconds,duration_seconds,key,pitch,\
         bend_count,volume_count"
    )?;

    writeln!(
        bends,
        "note_id,channel,sample,seconds,pitch,cents"
    )?;

    writeln!(
        volumes,
        "note_id,channel,sample,seconds,\
         attenuation,gain,midi_expression"
    )?;

    writeln!(
        noise,
        "id,start_sample,end_sample,start_seconds,\
         duration_seconds,control,period,\
         attenuation,noise_type,volume_count"
    )?;

    for (id, n) in result.notes.iter().enumerate() {
        writeln!(
            notes,
            "{},{},{},{},{:.9},{:.9},{},{:.9},{},{}",
            id, n.channel, n.start, n.end,
            n.start as f64 / 44100.0,
            (n.end - n.start) as f64 / 44100.0,
            n.key, n.pitch,
            n.bends.len(), n.volumes.len(),
        )?;

        writeln!(
            bends,
            "{},{},{},{:.9},{:.9},{:.6}",
            id, n.channel, n.start,
            n.start as f64 / 44100.0,
            n.pitch,
            (n.pitch - f64::from(n.key)) * 100.0,
        )?;

        for point in &n.bends {
            writeln!(
                bends,
                "{},{},{},{:.9},{:.9},{:.6}",
                id, n.channel, point.sample,
                point.sample as f64 / 44100.0,
                point.pitch,
                (point.pitch - f64::from(n.key)) * 100.0,
            )?;
        }

        for point in &n.volumes {
            writeln!(
                volumes,
                "{},{},{},{:.9},{},{:.9},{}",
                id, n.channel, point.sample,
                point.sample as f64 / 44100.0,
                point.attenuation,
                psg::attenuation_gain(point.attenuation),
                expression(point.attenuation),
            )?;
        }
    }

    for (id, n) in result.noise.iter().enumerate() {
        let kind = if n.control & 4 != 0 {
            "white"
        } else {
            "periodic"
        };

        writeln!(
            noise,
            "{},{},{},{:.9},{:.9},{},{},{},{},{}",
            id, n.sample, n.end,
            n.sample as f64 / 44100.0,
            (n.end - n.sample) as f64 / 44100.0,
            n.control, n.period, n.attenuation,
            kind, n.volumes.len(),
        )?;

        for point in &n.volumes {
            writeln!(
                volumes,
                "{},4,{},{:.9},{},{:.9},{}",
                id, point.sample,
                point.sample as f64 / 44100.0,
                point.attenuation,
                psg::attenuation_gain(point.attenuation),
                expression(point.attenuation),
            )?;
        }
    }

    notes.flush()?;
    bends.flush()?;
    volumes.flush()?;
    noise.flush()?;

    println!("Tempo: {:.3} BPM", bpm);
    println!("PPQ: {}", psg_notes::PPQ);
    println!("Samples: {}", decoded.samples);
    println!("Loop samples: {}", header.loop_samples);
    println!("Melodic PSG notes: {}", result.notes.len());
    println!("Noise activity regions: {}", result.noise.len());

    let mut active_channels = Vec::new();

    for channel in 1..=4 {
        let count = if channel == 4 {
            result.noise.len()
        } else {
            result.notes.iter()
                .filter(|n| n.channel == channel)
                .count()
        };

        let pitch_points: usize = result.notes.iter()
            .filter(|n| n.channel == channel)
            .map(|n| n.bends.len() + 1)
            .sum();

        let volume_points: usize = if channel == 4 {
            result.noise.iter()
                .map(|n| n.volumes.len())
                .sum()
        } else {
            result.notes.iter()
                .filter(|n| n.channel == channel)
                .map(|n| n.volumes.len())
                .sum()
        };

        println!();
        println!("PSG channel {channel}");
        println!("  Notes or regions: {count}");
        println!("  Pitch points: {pitch_points}");
        println!("  Volume points: {volume_points}");

        if count == 0 {
            println!("  Silent channel: skipped");
            continue;
        }

        active_channels.push(channel);

        let name = if channel == 4 {
            "PSG-Noise".to_string()
        } else {
            format!("PSG-Tone-{channel}")
        };

        for expressive in [false, true] {
            let suffix = if expressive {
                "Expressive"
            } else {
                "Clean"
            };

            psg_notes::write_midi(
                &folder.join(format!("{name}-{suffix}.mid")),
                &result,
                &[channel],
                decoded.samples,
                header.loop_samples,
                bpm,
                expressive,
            )?;
        }
    }

    for expressive in [false, true] {
        let suffix = if expressive {
            "Expressive"
        } else {
            "Clean"
        };

        psg_notes::write_midi(
            &folder.join(format!("PSG-Combined-{suffix}.mid")),
            &result,
            &active_channels,
            decoded.samples,
            header.loop_samples,
            bpm,
            expressive,
        )?;
    }

    println!();
    println!("Active PSG channels: {:?}", active_channels);
    println!("PSG MIDI export: PASS");

    Ok(())
}
