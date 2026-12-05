// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use os_vgm::fm_catalog;
use os_vgm::fm_instruments::Snapshot;
use os_vgm::fm_presets;

fn export(folder: &Path, name: &str, snapshot: &Snapshot) -> io::Result<()> {
    fs::create_dir_all(folder)?;

    let instrument = fm_presets::audition_instrument(&snapshot.instrument);

    fs::write(folder.join(format!("{name}.tfi")), fm_presets::encode_tfi(&instrument))?;

    fs::write(folder.join(format!("{name}.vgi")), fm_presets::encode_vgi(&instrument))?;

    fs::write(folder.join(format!("{name}.tyi")), fm_presets::encode_tyi(&instrument))?;

    fs::write(folder.join(format!("{name}.ymraw")), fm_presets::encode_raw(snapshot))?;

    Ok(())
}

fn run() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    if args.len() != 3 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Usage: vgm-fm-presets <input.vgz> <output-folder>"));
    }

    let output = Path::new(&args[2]);

    fs::create_dir_all(output)?;

    let data = os_vgm::load(Path::new(&args[1]))?;

    let decoded = os_vgm::fm_instruments::decode(&data)?;

    let catalog = fm_catalog::build(&decoded.snapshots);

    let timeline = os_vgm::fm_timeline::reconstruct(&data)?;

    let mut preset_family = BTreeMap::new();
    let mut exact_preset = BTreeMap::new();

    for assignment in &catalog.assignments {
        preset_family.insert(assignment.preset, assignment.family);

        exact_preset.insert(assignment.exact, assignment.preset);
    }

    let mut manifest = File::create(output.join("FM-Preset-Manifest.csv"))?;

    writeln!(
        manifest,
        "kind,id,preset_id,family_id,name,folder,occurrences,algorithm,feedback,source_channel,source_sample,lfo_raw,mode_raw,pan_raw"
    )?;

    let mut unique_count = 0;

    for entry in &catalog.presets {
        let family = preset_family[&entry.id];

        let relative = format!("Unique-Presets/Family-{family:03}");

        let folder = output.join(&relative);

        let name = format!("AIZ1_F{:03}_P{:03}", family, entry.id);

        let snapshot = &entry.representative;

        export(&folder, &name, snapshot)?;

        writeln!(
            manifest,
            "preset,{},{},{},{},{},{},{},{},{},{},0x{:02X},0x{:02X},0x{:02X}",
            entry.id,
            entry.id,
            family,
            name,
            relative,
            entry.occurrences,
            snapshot.instrument.algorithm_feedback & 7,
            (snapshot.instrument.algorithm_feedback >> 3) & 7,
            snapshot.channel,
            snapshot.sample,
            snapshot.lfo,
            snapshot.mode,
            snapshot.instrument.pan_modulation,
        )?;

        unique_count += 1;
    }

    let mut exact_count = 0;

    for entry in &catalog.exact {
        let preset = exact_preset[&entry.id];
        let family = preset_family[&preset];

        let relative = format!("Exact-Configurations/Family-{family:03}");

        let folder = output.join(&relative);

        let name = format!("AIZ1_F{:03}_P{:03}_E{:03}", family, preset, entry.id);

        let snapshot = &entry.representative;

        export(&folder, &name, snapshot)?;

        writeln!(
            manifest,
            "exact,{},{},{},{},{},{},{},{},{},{},0x{:02X},0x{:02X},0x{:02X}",
            entry.id,
            preset,
            family,
            name,
            relative,
            entry.occurrences,
            snapshot.instrument.algorithm_feedback & 7,
            (snapshot.instrument.algorithm_feedback >> 3) & 7,
            snapshot.channel,
            snapshot.sample,
            snapshot.lfo,
            snapshot.mode,
            snapshot.instrument.pan_modulation,
        )?;

        exact_count += 1;
    }

    // Preserve every original snapshot,
    // including its timing and raw register context.

    let mut raw_archive = File::create(output.join("FM-All-Snapshots.ymraw"))?;

    for snapshot in &decoded.snapshots {
        raw_archive.write_all(&fm_presets::encode_raw(snapshot))?;
    }

    let mut note_map = File::create(output.join("FM-Note-Preset-Map.csv"))?;

    writeln!(note_map, "note,channel,start_sample,end_sample,key,exact_id,preset_id,family_id,preset_file")?;

    for note in &timeline.notes {
        let family = note.instrument.family;
        let preset = note.instrument.preset;

        writeln!(
            note_map,
            "{},{},{},{},{},{},{},{},Unique-Presets/Family-{:03}/AIZ1_F{:03}_P{:03}.vgi",
            note.id,
            note.channel,
            note.start,
            note.end,
            note.key,
            note.instrument.exact,
            preset,
            family,
            family,
            family,
            preset,
        )?;
    }

    println!("Unique presets: {unique_count}");
    println!("Exact configurations: {exact_count}");
    println!("Instrument families: {}", catalog.families.len());
    println!("Original snapshots archived: {}", decoded.snapshots.len());
    println!("Mapped notes: {}", timeline.notes.len());
    println!("Ambiguous note assignments: {}", timeline.ambiguous_starts);
    println!("Unmatched notes: {}", timeline.unmatched_notes);
    println!("Output: {}", output.display());

    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Error: {error}");
        std::process::exit(1);
    }
}
