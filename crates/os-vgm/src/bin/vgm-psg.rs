// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::error::Error;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::Path;

use os_vgm::psg::{self, EventKind};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();

    if args.len() != 3 {
        return Err(
            "Usage: vgm-psg <input.vgm/vgz> <output-folder>"
                .into()
        );
    }

    let data = os_vgm::load(Path::new(&args[1]))?;
    let decoded = psg::decode(&data)?;
    let fm = os_vgm::decode(&data)?;

    let folder = Path::new(&args[2]);

    fs::create_dir_all(folder)?;

    println!("PSG clock: {}", decoded.clock);
    println!("Decoded samples: {}", decoded.samples);
    println!("FM decoder samples: {}", fm.samples);
    println!("PSG writes: {}", decoded.writes);
    println!("FM decoder PSG writes: {}", fm.psg_writes);
    println!("PSG events: {}", decoded.events.len());
    println!(
        "Duration: {:.9} seconds",
        decoded.samples as f64 / 44100.0
    );

    if decoded.samples != fm.samples {
        return Err("Decoder timing mismatch".into());
    }

    if decoded.writes != fm.psg_writes {
        return Err("PSG write count mismatch".into());
    }

    for channel in 0..=4 {
        let filename = match channel {
            0 => "00_All_PSG_Events.csv",
            1 => "01_PSG_Tone_1.csv",
            2 => "02_PSG_Tone_2.csv",
            3 => "03_PSG_Tone_3.csv",
            _ => "04_PSG_Noise.csv",
        };

        let mut file = BufWriter::new(
            fs::File::create(folder.join(filename))?
        );

        writeln!(
            file,
            "sample,seconds,channel,event,period,\
             frequency_hz,attenuation,gain,\
             noise_control,noise_type,noise_rate"
        )?;

        let mut total = 0usize;
        let mut tones = 0usize;
        let mut volumes = 0usize;
        let mut noise = 0usize;
        let mut audible = 0usize;

        for e in &decoded.events {
            if channel != 0 && e.channel != channel {
                continue;
            }

            total += 1;

            match e.kind {
                EventKind::Tone => tones += 1,
                EventKind::Volume => volumes += 1,
                EventKind::Noise => noise += 1,
            }

            if e.attenuation < 15 {
                audible += 1;
            }

            let noise_type = if e.channel != 4 {
                ""
            } else if e.noise_control & 4 != 0 {
                "white"
            } else {
                "periodic"
            };

            let noise_rate = if e.channel != 4 {
                ""
            } else {
                match e.noise_control & 3 {
                    0 => "fixed_0",
                    1 => "fixed_1",
                    2 => "fixed_2",
                    _ => "tone_3",
                }
            };

            writeln!(
                file,
                "{},{:.9},{},{:?},{},{:.9},{},{:.9},{},{},{}",
                e.sample,
                e.sample as f64 / 44100.0,
                e.channel,
                e.kind,
                e.period,
                e.frequency,
                e.attenuation,
                psg::attenuation_gain(e.attenuation),
                e.noise_control,
                noise_type,
                noise_rate
            )?;
        }

        file.flush()?;

        println!();
        println!("{filename}");
        println!("  Events: {total}");
        println!("  Tone changes: {tones}");
        println!("  Volume changes: {volumes}");
        println!("  Noise events: {noise}");
        println!("  Non-muted events: {audible}");
    }

    println!();
    println!("PSG timing verification: PASS");
    println!("PSG write count verification: PASS");

    Ok(())
}
