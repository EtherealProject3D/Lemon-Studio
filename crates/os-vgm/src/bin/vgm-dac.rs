// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

fn run(input: &Path, output: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let data = os_vgm::load(input)?;
    let dac = os_vgm::dac::decode(&data)?;
    if dac.writes.is_empty() {
        return Err("The VGM contains no YM2612 DAC writes".into());
    }
    let rate = os_vgm::SAMPLE_RATE;
    let length = u32::try_from(dac.samples.checked_mul(4).ok_or("WAV length overflow")?)?;
    let riff_length = length.checked_add(36).ok_or("WAV length overflow")?;

    fs::create_dir(output)?;
    let mut wav = BufWriter::new(File::create(output.join("DAC Register Playback.wav"))?);
    wav.write_all(b"RIFF")?;
    wav.write_all(&riff_length.to_le_bytes())?;
    wav.write_all(b"WAVEfmt ")?;
    wav.write_all(&16u32.to_le_bytes())?;
    wav.write_all(&1u16.to_le_bytes())?;
    wav.write_all(&2u16.to_le_bytes())?;
    wav.write_all(&rate.to_le_bytes())?;
    wav.write_all(&(rate * 4).to_le_bytes())?;
    wav.write_all(&4u16.to_le_bytes())?;
    wav.write_all(&16u16.to_le_bytes())?;
    wav.write_all(b"data")?;
    wav.write_all(&length.to_le_bytes())?;
    for [left, right] in dac.stereo() {
        wav.write_all(&left.to_le_bytes())?;
        wav.write_all(&right.to_le_bytes())?;
    }
    wav.flush()?;

    let mut seeks = BufWriter::new(File::create(output.join("DAC Bank Seeks.csv"))?);
    writeln!(seeks, "sample,bank_offset,previous_offset")?;
    for seek in &dac.seeks {
        writeln!(seeks, "{},{},{}", seek.sample, seek.bank_offset, seek.previous_offset)?;
    }
    seeks.flush()?;
    let mut regions = BufWriter::new(File::create(output.join("DAC Editable Regions.csv"))?);
    writeln!(regions, "start_sample,end_sample,bank_offset")?;
    for region in dac.regions() {
        let bank = region.bank_offset.map_or_else(String::new, |offset| offset.to_string());
        writeln!(regions, "{},{},{}", region.start, region.end, bank)?;
    }
    regions.flush()?;

    let direct = dac.writes.iter().filter(|write| write.bank_offset.is_none()).count();
    println!(
        "{} samples, {} bank bytes, {} bank writes, {} direct writes, {} seeks",
        dac.samples, dac.bank.len(), dac.writes.len() - direct, direct, dac.seeks.len()
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [input, output] = args.as_slice() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Usage: vgm-dac <VGM or VGZ> <new output folder>").into());
    };
    run(Path::new(input), Path::new(output))
}
