// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::io::{self, Write};
use std::path::Path;
use std::fs::{self, File};
use os_vgm::fm_instruments;

fn optional(value: Option<usize>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

fn run() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    if args.len() != 3 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Usage: vgm-fm-instruments <input.vgz> <output-folder>",
        ));
    }

    let source = Path::new(&args[1]);
    let folder = Path::new(&args[2]);

    fs::create_dir_all(folder)?;

    let data = os_vgm::load(source)?;
    let decoded = fm_instruments::decode(&data)?;
    let original = os_vgm::decode(&data)?;

    if decoded.samples != original.samples || decoded.fm_writes != original.fm_writes {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Decoder timing or register count mismatch"));
    }

    let mut registers = File::create(folder.join("FM-Register-Events.csv"))?;

    writeln!(registers, "sample,seconds,vgm_offset,port,register,value,channel,operator")?;

    for event in &decoded.events {
        writeln!(
            registers,
            "{},{:.9},0x{:X},{},0x{:02X},0x{:02X},{},{}",
            event.sample,
            event.sample as f64 / 44100.0,
            event.offset,
            event.port,
            event.register,
            event.value,
            optional(event.channel),
            optional(event.operator),
        )?;
    }

    let mut snapshots = File::create(folder.join("FM-Instrument-Snapshots.csv"))?;

    writeln!(
        snapshots,
        "snapshot,sample,seconds,vgm_offset,channel,key_mask,algorithm,feedback,pan_left,pan_right,ams,fms,lfo_raw,mode_raw,algorithm_feedback_raw,pan_modulation_raw"
    )?;

    let mut operators = File::create(folder.join("FM-Operator-Snapshots.csv"))?;

    writeln!(
        operators,
        "snapshot,sample,channel,operator,detune,multiplier,total_level,rate_scaling,attack,am_enabled,decay,secondary_decay,sustain_level,release,ssg_enabled,ssg_shape,dt_mul_raw,total_level_raw,rs_ar_raw,am_d1r_raw,d2r_raw,d1l_rr_raw,ssg_eg_raw"
    )?;

    let mut counts = [0usize; 6];
    let mut algorithms = [[0usize; 8]; 6];

    for (index, snapshot) in decoded.snapshots.iter().enumerate() {
        let id = index + 1;
        let inst = snapshot.instrument;

        counts[snapshot.channel - 1] += 1;

        algorithms[snapshot.channel - 1][usize::from(inst.algorithm())] += 1;

        writeln!(
            snapshots,
            "{},{},{:.9},0x{:X},{},0x{:X},{},{},{},{},{},{},0x{:02X},0x{:02X},0x{:02X},0x{:02X}",
            id,
            snapshot.sample,
            snapshot.sample as f64 / 44100.0,
            snapshot.offset,
            snapshot.channel,
            snapshot.key_mask,
            inst.algorithm(),
            inst.feedback(),
            inst.pan_left(),
            inst.pan_right(),
            inst.am_sensitivity(),
            inst.fm_sensitivity(),
            snapshot.lfo,
            snapshot.mode,
            inst.algorithm_feedback,
            inst.pan_modulation,
        )?;

        for (op_index, op) in inst.operators.iter().enumerate() {
            writeln!(
                operators,
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},0x{:02X},0x{:02X},0x{:02X},0x{:02X},0x{:02X},0x{:02X},0x{:02X}",
                id,
                snapshot.sample,
                snapshot.channel,
                op_index + 1,
                op.detune(),
                op.multiplier(),
                op.level(),
                op.rate_scaling(),
                op.attack(),
                op.amplitude_modulation(),
                op.decay(),
                op.secondary_decay(),
                op.sustain_level(),
                op.release(),
                op.ssg_enabled(),
                op.ssg_shape(),
                op.dt_mul,
                op.total_level,
                op.rs_ar,
                op.am_d1r,
                op.d2r,
                op.d1l_rr,
                op.ssg_eg,
            )?;
        }
    }

    let mut summary = File::create(folder.join("FM-Channel-Summary.csv"))?;

    writeln!(
        summary,
        "channel,snapshots,algorithm_0,algorithm_1,algorithm_2,algorithm_3,algorithm_4,algorithm_5,algorithm_6,algorithm_7"
    )?;

    println!("YM2612 clock: {}", original.header.ym2612_clock);
    println!("Total samples: {}", decoded.samples);
    println!("FM writes: {}", decoded.fm_writes);
    println!("Instrument register events: {}", decoded.events.len());
    println!("Instrument snapshots: {}", decoded.snapshots.len());
    println!("Operator snapshots: {}", decoded.snapshots.len() * 4);

    for ch in 0..6 {
        writeln!(
            summary,
            "{},{},{},{},{},{},{},{},{},{}",
            ch + 1,
            counts[ch],
            algorithms[ch][0],
            algorithms[ch][1],
            algorithms[ch][2],
            algorithms[ch][3],
            algorithms[ch][4],
            algorithms[ch][5],
            algorithms[ch][6],
            algorithms[ch][7],
        )?;

        println!("FM {}: {} snapshots; algorithm counts {:?}", ch + 1, counts[ch], algorithms[ch]);
    }

    println!("Timing comparison: PASS");
    println!("FM write count comparison: PASS");
    println!("Output: {}", folder.display());

    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Error: {error}");
        std::process::exit(1);
    }
}
