// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::io::{self, Write};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();

    if args.len() != 3 {
        eprintln!("Usage: os-vgm <input.vgz> <output.csv>");
        std::process::exit(1);
    }

    let data = os_vgm::load(Path::new(&args[1]))?;
    let decoded = os_vgm::decode(&data)?;
    let h = &decoded.header;

    println!("=== VGM Decoder v0.1.0 ===");
    println!("VGM version: 0x{:X}", h.version);
    println!("YM2612 clock: {}", h.ym2612_clock);
    println!("PSG clock: {}", h.psg_clock);
    println!("Header samples: {}", h.total_samples);
    println!("Decoded samples: {}", decoded.samples);
    println!("Loop samples: {}", h.loop_samples);
    println!("Loop byte offset: {:?}", h.loop_offset);
    println!("Duration: {:.6} seconds", decoded.samples as f64 / 44100.0);
    println!("FM writes: {}", decoded.fm_writes);
    println!("PSG writes: {}", decoded.psg_writes);
    println!("DAC writes: {}", decoded.dac_writes);

    let mut file = io::BufWriter::new(std::fs::File::create(&args[2])?);

    writeln!(
        file,
        "sample,seconds,channel,event,fnum,block,key_mask,frequency_hz,midi_pitch"
    )?;

    let mut counts = [0usize; 6];

    for e in &decoded.events {
        let midi = if e.frequency > 0.0 {
            format!("{:.6}", 69.0 + 12.0 * (e.frequency / 440.0).log2())
        } else {
            String::new()
        };

        if e.kind == "key_on" {
            counts[e.channel - 1] += 1;
        }

        writeln!(
            file,
            "{},{:.9},{},{},{},{},{},{:.6},{}",
            e.sample,
            e.sample as f64 / 44100.0,
            e.channel,
            e.kind,
            e.fnum,
            e.block,
            e.key_mask,
            e.frequency,
            midi
        )?;
    }

    file.flush()?;

    for (i, count) in counts.iter().enumerate() {
        println!("FM {} key-on events: {}", i + 1, count);
    }

    println!("Total FM events: {}", decoded.events.len());
    println!("CSV: {}", args[2]);

    if decoded.samples != h.total_samples as u64 {
        eprintln!("WARNING: Decoded timing differs from header.");
    }

    Ok(())
}
