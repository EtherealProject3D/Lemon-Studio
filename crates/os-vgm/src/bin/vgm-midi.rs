// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use os_vgm::midi::{reconstruct, write_midi};
use os_vgm::{decode, load};
use std::io::Write;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();

    if args.len() < 3 || args.len() > 4 {
        eprintln!("Usage: vgm-midi <input.vgz> <output-folder> [bpm]");
        std::process::exit(1);
    }

    let bpm: f64 = if args.len() == 4 {
        args[3].parse()?
    } else {
        120.0
    };

    let output = Path::new(&args[2]);
    std::fs::create_dir_all(output)?;

    let data = load(Path::new(&args[1]))?;
    let decoded = decode(&data)?;

    if decoded.samples != decoded.header.total_samples as u64 {
        return Err("VGM timing mismatch".into());
    }

    let notes = reconstruct(&decoded.events, decoded.samples);

    println!("=== Native VGM MIDI Export ===");
    println!("Reference BPM: {}", bpm);
    println!("Duration: {:.9} seconds", decoded.samples as f64 / 44100.0);
    println!("Reconstructed notes: {}", notes.len());

    let mut channels = Vec::new();

    for ch in 1..=6 {
        let count = notes.iter().filter(|n| n.channel == ch).count();

        println!("FM {}: {} notes", ch, count);

        if count == 0 {
            continue;
        }

        channels.push(ch);

        write_midi(
            &output.join(format!("AIZ1-FM{}.mid", ch)),
            &decoded,
            &notes,
            &[ch],
            bpm,
            true,
        )?;

        write_midi(
            &output.join(format!("AIZ1-FM{}-Clean.mid", ch)),
            &decoded,
            &notes,
            &[ch],
            bpm,
            false,
        )?;
    }

    write_midi(
        &output.join("AIZ1-All-FM.mid"),
        &decoded,
        &notes,
        &channels,
        bpm,
        true,
    )?;

    write_midi(
        &output.join("AIZ1-All-FM-Clean.mid"),
        &decoded,
        &notes,
        &channels,
        bpm,
        false,
    )?;

    let mut csv = std::io::BufWriter::new(std::fs::File::create(
        output.join("Reconstructed-Notes.csv"),
    )?);

    writeln!(
        csv,
        "channel,start_sample,end_sample,start_seconds,duration_seconds,midi_key,initial_pitch,pitch_points"
    )?;

    for n in &notes {
        writeln!(
            csv,
            "{},{},{},{:.9},{:.9},{},{:.6},{}",
            n.channel,
            n.start,
            n.end,
            n.start as f64 / 44100.0,
            (n.end - n.start) as f64 / 44100.0,
            n.key,
            n.pitch,
            n.bends.len(),
        )?;
    }

    csv.flush()?;

    println!("Output: {}", output.display());
    println!("Export complete.");

    Ok(())
}
