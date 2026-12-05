// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use os_vgm::fm_catalog::{self, Entry, Identity};

fn export_entries(path: &Path, entries: &[Entry], identity: Identity) -> io::Result<()> {
    let mut file = File::create(path)?;

    writeln!(
        file,
        "id,occurrences,first_sample,last_sample,first_seconds,last_seconds,algorithm,feedback,carrier_mask,lfo_raw,mode_raw,shared_channels,fm1,fm2,fm3,fm4,fm5,fm6,fingerprint"
    )?;

    for entry in entries {
        let s = &entry.representative;
        let inst = &s.instrument;

        writeln!(
            file,
            "{},{},{},{},{:.9},{:.9},{},{},0x{:X},0x{:02X},0x{:02X},{},{},{},{},{},{},{},{}",
            entry.id,
            entry.occurrences,
            entry.first_sample,
            entry.last_sample,
            entry.first_sample as f64 / 44100.0,
            entry.last_sample as f64 / 44100.0,
            inst.algorithm(),
            inst.feedback(),
            fm_catalog::carrier_mask(inst),
            s.lfo,
            s.mode,
            fm_catalog::shared_channels(entry),
            entry.channel_counts[0],
            entry.channel_counts[1],
            entry.channel_counts[2],
            entry.channel_counts[3],
            entry.channel_counts[4],
            entry.channel_counts[5],
            fm_catalog::fingerprint(&fm_catalog::identity_key(s, identity)),
        )?;
    }

    Ok(())
}

fn run() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    if args.len() != 3 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Usage: vgm-fm-catalog <input.vgz> <output-folder>"));
    }

    let folder = Path::new(&args[2]);
    fs::create_dir_all(folder)?;

    let bytes = os_vgm::load(Path::new(&args[1]))?;

    let decoded = os_vgm::fm_instruments::decode(&bytes)?;

    let catalog = fm_catalog::build(&decoded.snapshots);

    export_entries(&folder.join("FM-Exact-Configurations.csv"), &catalog.exact, Identity::Exact)?;

    export_entries(&folder.join("FM-Unique-Presets.csv"), &catalog.presets, Identity::Preset)?;

    export_entries(&folder.join("FM-Instrument-Families.csv"), &catalog.families, Identity::Family)?;

    let mut assignments = File::create(folder.join("FM-Snapshot-Assignments.csv"))?;

    writeln!(assignments, "snapshot,sample,seconds,vgm_offset,channel,key_mask,exact_id,preset_id,family_id")?;

    for (snapshot, assignment) in decoded.snapshots.iter().zip(&catalog.assignments) {
        writeln!(
            assignments,
            "{},{},{:.9},0x{:X},{},0x{:X},{},{},{}",
            assignment.snapshot,
            snapshot.sample,
            snapshot.sample as f64 / 44100.0,
            snapshot.offset,
            snapshot.channel,
            snapshot.key_mask,
            assignment.exact,
            assignment.preset,
            assignment.family,
        )?;
    }

    let mut operators = File::create(folder.join("FM-Preset-Operators.csv"))?;

    writeln!(
        operators,
        "preset_id,operator,carrier,detune,multiplier,total_level,rate_scaling,attack,am_enabled,decay,secondary_decay,sustain_level,release,ssg_enabled,ssg_shape,dt_mul_raw,total_level_raw,rs_ar_raw,am_d1r_raw,d2r_raw,d1l_rr_raw,ssg_eg_raw"
    )?;

    for entry in &catalog.presets {
        let inst = &entry.representative.instrument;
        let carriers = fm_catalog::carrier_mask(inst);

        for (index, op) in inst.operators.iter().enumerate() {
            writeln!(
                operators,
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},0x{:02X},0x{:02X},0x{:02X},0x{:02X},0x{:02X},0x{:02X},0x{:02X}",
                entry.id,
                index + 1,
                carriers & (1 << index) != 0,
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

    let mut relations = File::create(folder.join("FM-Preset-Family-Relationships.csv"))?;

    writeln!(relations, "preset_id,family_id")?;

    let pairs: BTreeSet<_> = catalog.assignments.iter().map(|a| (a.preset, a.family)).collect();

    for (preset, family) in pairs {
        writeln!(relations, "{preset},{family}")?;
    }

    let mut channels = File::create(folder.join("FM-Channel-Instrument-Summary.csv"))?;

    writeln!(channels, "channel,snapshots,exact_configurations,unique_presets,instrument_families")?;

    println!("Total snapshots: {}", decoded.snapshots.len());
    println!("Exact configurations: {}", catalog.exact.len());
    println!("Unique presets: {}", catalog.presets.len());
    println!("Instrument families: {}", catalog.families.len());

    println!(
        "Presets shared between channels: {}",
        catalog.presets.iter().filter(|e| fm_catalog::shared_channels(e) > 1).count()
    );

    println!(
        "Families shared between channels: {}",
        catalog.families.iter().filter(|e| fm_catalog::shared_channels(e) > 1).count()
    );

    for channel in 1..=6 {
        let mut exact = BTreeSet::new();
        let mut presets = BTreeSet::new();
        let mut families = BTreeSet::new();
        let mut count = 0;

        for (snapshot, assignment) in decoded.snapshots.iter().zip(&catalog.assignments) {
            if snapshot.channel != channel {
                continue;
            }

            count += 1;
            exact.insert(assignment.exact);
            presets.insert(assignment.preset);
            families.insert(assignment.family);
        }

        writeln!(channels, "{},{},{},{},{}", channel, count, exact.len(), presets.len(), families.len())?;

        println!(
            "FM {channel}: {count} snapshots, {} exact, {} presets, {} families",
            exact.len(),
            presets.len(),
            families.len()
        );
    }

    let mut popular: Vec<_> = catalog.families.iter().collect();

    popular.sort_by_key(|e| (std::cmp::Reverse(e.occurrences), e.id));

    println!();
    println!("Most frequently used instrument families:");

    for entry in popular.iter().take(15) {
        println!(
            "Family {:03}: {} snapshots; algorithm {}; channels {:?}",
            entry.id,
            entry.occurrences,
            entry.representative.instrument.algorithm(),
            entry.channel_counts
        );
    }

    println!("Output: {}", folder.display());

    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Error: {error}");
        std::process::exit(1);
    }
}
