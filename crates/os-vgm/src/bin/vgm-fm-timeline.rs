// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use os_vgm::fm_timeline;

fn optional(value: Option<usize>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

fn ticks(sample: u64, bpm: f64) -> u64 {
    os_vgm::midi::sample_to_tick(sample, bpm)
}

fn run() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    if args.len() != 4 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Usage: vgm-fm-timeline <input.vgz> <output-folder> <bpm>",
        ));
    }

    let bpm: f64 = args[3].parse().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid BPM"))?;

    if !bpm.is_finite() || !(10.0..=400.0).contains(&bpm) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "BPM outside supported range"));
    }

    let folder = Path::new(&args[2]);

    fs::create_dir_all(folder)?;

    let data = os_vgm::load(Path::new(&args[1]))?;
    let t = fm_timeline::reconstruct(&data)?;

    let mut notes = File::create(folder.join("FM-Assigned-Notes.csv"))?;

    writeln!(
        notes,
        "note,channel,start_sample,end_sample,start_seconds,end_seconds,start_tick,end_tick,key,pitch,snapshot,exact_id,preset_id,family_id"
    )?;

    for n in &t.notes {
        writeln!(
            notes,
            "{},{},{},{},{:.9},{:.9},{},{},{},{:.9},{},{},{},{}",
            n.id,
            n.channel,
            n.start,
            n.end,
            n.start as f64 / 44100.0,
            n.end as f64 / 44100.0,
            ticks(n.start, bpm),
            ticks(n.end, bpm),
            n.key,
            n.pitch,
            n.snapshot,
            n.instrument.exact,
            n.instrument.preset,
            n.instrument.family,
        )?;
    }

    let mut transitions = File::create(folder.join("FM-Instrument-Transitions.csv"))?;

    writeln!(
        transitions,
        "sample,seconds,tick,vgm_offset,channel,snapshot,previous_exact,previous_preset,previous_family,exact_id,preset_id,family_id,change_type"
    )?;

    let mut transition_counts = BTreeMap::new();

    for c in &t.instrument_changes {
        let kind = match c.previous {
            None => "initial",
            Some(p) if p.family != c.current.family => "family",
            Some(p) if p.preset != c.current.preset => "preset",
            Some(_) => "exact",
        };

        *transition_counts.entry(kind).or_insert(0usize) += 1;

        writeln!(
            transitions,
            "{},{:.9},{},0x{:X},{},{},{},{},{},{},{},{},{}",
            c.sample,
            c.sample as f64 / 44100.0,
            ticks(c.sample, bpm),
            c.offset,
            c.channel,
            c.snapshot,
            optional(c.previous.map(|p| p.exact)),
            optional(c.previous.map(|p| p.preset)),
            optional(c.previous.map(|p| p.family)),
            c.current.exact,
            c.current.preset,
            c.current.family,
            kind,
        )?;
    }

    let mut automation = File::create(folder.join("FM-Sustained-Register-Changes.csv"))?;

    writeln!(
        automation,
        "note,sample,seconds,tick,vgm_offset,channel,port,register,operator,previous_value,value,parameter"
    )?;

    let mut parameter_counts = BTreeMap::new();

    for c in &t.register_changes {
        *parameter_counts.entry(c.parameter).or_insert(0usize) += 1;

        writeln!(
            automation,
            "{},{},{:.9},{},0x{:X},{},{},0x{:02X},{},{},0x{:02X},{}",
            c.note,
            c.sample,
            c.sample as f64 / 44100.0,
            ticks(c.sample, bpm),
            c.offset,
            c.channel,
            c.port,
            c.register,
            optional(c.operator),
            c.previous.map(|v| format!("0x{v:02X}")).unwrap_or_default(),
            c.value,
            c.parameter,
        )?;
    }

    let mut groups = File::create(folder.join("FM-Channel-Preset-Groups.csv"))?;

    writeln!(groups, "channel,family_id,preset_id,notes,first_sample,last_sample,first_tick,last_tick")?;

    for g in &t.groups {
        writeln!(
            groups,
            "{},{},{},{},{},{},{},{}",
            g.channel,
            g.family,
            g.preset,
            g.notes,
            g.first_sample,
            g.last_sample,
            ticks(g.first_sample, bpm),
            ticks(g.last_sample, bpm),
        )?;
    }

    let mut summary = File::create(folder.join("FM-Timeline-Summary.csv"))?;

    writeln!(summary, "metric,value")?;
    writeln!(summary, "assigned_notes,{}", t.notes.len())?;
    writeln!(summary, "ambiguous_starts,{}", t.ambiguous_starts)?;
    writeln!(summary, "unmatched_notes,{}", t.unmatched_notes)?;
    writeln!(summary, "instrument_transitions,{}", t.instrument_changes.len())?;
    writeln!(summary, "sustained_register_changes,{}", t.register_changes.len())?;
    writeln!(summary, "channel_preset_groups,{}", t.groups.len())?;

    println!("Tempo: {bpm:.3} BPM");
    println!("Assigned notes: {}", t.notes.len());
    println!("Ambiguous starts: {}", t.ambiguous_starts);
    println!("Unmatched notes: {}", t.unmatched_notes);
    println!("Instrument transitions: {}", t.instrument_changes.len());
    println!("Sustained register changes: {}", t.register_changes.len());
    println!("Channel/preset groups: {}", t.groups.len());

    println!();
    println!("Instrument transition breakdown:");

    for (kind, count) in transition_counts {
        println!("{kind}: {count}");
    }

    println!();
    println!("Sustained register change breakdown:");

    for (parameter, count) in parameter_counts {
        println!("{parameter}: {count}");
    }

    println!();
    println!("Output: {}", folder.display());

    if t.unmatched_notes != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "One or more notes could not be assigned"));
    }

    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Error: {error}");
        std::process::exit(1);
    }
}
