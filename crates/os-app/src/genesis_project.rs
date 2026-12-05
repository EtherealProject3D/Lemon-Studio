// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::collections::BTreeSet;
#[cfg(feature = "stock-drum-sampler")]
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::dialog::Field;
use crate::genesis_import::{self, GenesisForm, PPQ};
use os_model::{ChannelKind, Clip, ClipSource, ControlPoint, Note, Pattern};

pub const FOLDERS_PER_PAGE: usize = 6;
const IMPORT_VOLUME: f64 = 0.5;

#[derive(Debug, Clone, PartialEq)]
pub struct Destination {
    pub import: GenesisForm,
    pub name: Field,
    pub new_folder: Option<Field>,
    pub root: PathBuf,
    pub relative: PathBuf,
    pub folders: Vec<String>,
    pub page: usize,
    drafts: BTreeSet<PathBuf>,
}

impl Destination {
    pub fn new(import: GenesisForm, root: PathBuf) -> Self {
        let mut name = Field::default();
        let stem = import.path.file_stem().and_then(|stem| stem.to_str()).unwrap_or("Genesis Project");
        name.set(stem);
        name.select_all();
        let mut result = Self {
            import,
            name,
            new_folder: None,
            root,
            relative: PathBuf::new(),
            folders: Vec::new(),
            page: 0,
            drafts: BTreeSet::new(),
        };
        result.refresh();
        result
    }

    pub fn folder(&self) -> PathBuf {
        self.root.join(&self.relative)
    }

    pub fn file(&self) -> PathBuf {
        self.folder().join(format!("{}.lemon", self.name.text.trim()))
    }

    pub fn refresh(&mut self) {
        self.folders = fs::read_dir(self.folder())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir() && !kind.is_symlink()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        self.folders.extend(self.drafts.iter().filter_map(|path| {
            if path.parent()? != self.relative {
                return None;
            }
            Some(path.file_name()?.to_str()?.to_owned())
        }));
        self.folders.sort_by_key(|name| name.to_lowercase());
        self.folders.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        self.page = 0;
    }

    pub fn enter(&mut self, folder: &str) {
        self.relative.push(folder);
        self.refresh();
    }

    pub fn draft_folder(&mut self) -> bool {
        let Some(name) = self.new_folder.as_ref().map(|field| field.text.trim().to_owned()) else { return false };
        if !valid_component(&name) {
            return false;
        }
        self.drafts.insert(self.relative.join(&name));
        self.enter(&name);
        self.new_folder = None;
        true
    }

    pub fn valid(&self) -> bool {
        self.new_folder.is_none() && valid_component(&self.name.text) && !self.file().exists()
    }
}

fn valid_component(name: &str) -> bool {
    let name = name.trim();
    crate::data_folder::valid_name(name)
        && !name.ends_with('.')
        && !matches!(
            name.split('.').next().unwrap_or_default().to_ascii_uppercase().as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
}

#[derive(Default)]
struct Created {
    dirs: Vec<PathBuf>,
    files: Vec<PathBuf>,
    keep: bool,
}

impl Created {
    fn directory(&mut self, path: &Path) -> io::Result<()> {
        if path.is_dir() {
            return Ok(());
        }
        if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            self.directory(parent)?;
        }
        fs::create_dir(path)?;
        self.dirs.push(path.to_owned());
        Ok(())
    }

    fn file(&mut self, path: &Path) -> io::Result<fs::File> {
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        self.files.push(path.to_owned());
        Ok(file)
    }
}

impl Drop for Created {
    fn drop(&mut self) {
        if !self.keep {
            for path in self.files.iter().rev() {
                let _ = fs::remove_file(path);
            }
            for path in self.dirs.iter().rev() {
                let _ = fs::remove_dir(path);
            }
        }
    }
}

pub fn create(form: &Destination) -> Result<PathBuf, Box<dyn std::error::Error>> {
    if !form.valid() {
        return Err("Enter an unused project name".into());
    }
    if form
        .relative
        .components()
        .any(|part| !matches!(part, std::path::Component::Normal(name) if valid_component(&name.to_string_lossy())))
    {
        return Err("Choose a folder under My Projects".into());
    }
    let f = &form.import;
    let bpm = f.bpm().ok_or("Invalid Genesis tempo")?;
    let template = std::env::var_os("LEMON_GENNY_TEMPLATE")
        .map(|path| genesis_import::genny_template(Path::new(&path)))
        .transpose()?;
    let data = genesis_import::load_grouped(&f.path, bpm, f.mask, f.pitch, f.volume, template, f.order, f.combine_fm)?;
    let dac = os_vgm::dac::decode(&os_vgm::load(&f.path)?)?;
    let mut p = crate::projects::empty_project(&crate::settings_file::store());
    p.ppq = PPQ;
    p.tempo = Some(bpm);
    let name = form.name.text.trim();
    let mut arrangement = os_flp::project::default_arrangement();
    arrangement.markers = data.imported.markers;
    let mut pattern =
        Pattern { number: 1, name: Some(name.into()), length: Some(data.duration_ticks), ..Default::default() };
    for (i, mut part) in data.imported.parts.into_iter().enumerate() {
        let index = u16::try_from(i)?;
        let mut channel = crate::projects::sampler_channel(index, &part.name, (index + 1).min(16));
        channel.volume = IMPORT_VOLUME;
        if let Some(Some((instrument, pan, enabled))) = data.genny.get(i) {
            channel.kind = ChannelKind::Plugin;
            channel.plugin = Some(os_flp::wrapper::WRAPPER.into());
            channel.plugin_state = Some(os_flp::wrapper::encode(None, instrument).into());
            channel.pan = *pan;
            channel.enabled = *enabled;
        }
        p.channels.push(channel);
        for note in &mut part.notes {
            note.channel = index;
        }
        pattern.notes.extend(part.notes);
        pattern.controls.extend(part.controls.into_iter().map(|point| {
            let value = if point.param() == ControlPoint::VOLUME {
                // PSG points replace the channel's knob. Lower their gain by a constant
                // factor, then convert back to the channel's logarithmic knob scale.
                let gain = os_engine::laws::channel_gain(f64::from(point.value) / 12800.0)
                    * os_engine::laws::channel_gain(IMPORT_VOLUME);
                (12800.0 * (1.0 + 10.0 * gain).ln() / 11.0_f64.ln()).round() as i32
            } else {
                point.value
            };
            ControlPoint::new(point.position, index, point.param(), value)
        }));
    }
    let mut created = Created::default();
    created.directory(&form.root)?;
    let mut folder = form.root.clone();
    for part in &form.relative {
        folder.push(part);
        if fs::symlink_metadata(&folder).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err("Choose a folder inside My Projects, rather than a folder link".into());
        }
        created.directory(&folder)?;
    }
    let samples = folder.join("Project Samples");
    if fs::symlink_metadata(&samples).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err("Project Samples points outside the project folder".into());
    }
    created.directory(&samples)?;
    if !dac.writes.is_empty() {
        add_dac(&mut p, &mut pattern, &mut created, &samples, name, &dac, bpm)?;
    }
    pattern.notes.sort_by_key(|note| note.position);
    pattern.controls.sort_by_key(|point| point.position);
    p.patterns = vec![pattern];
    let rows = 0..p.channels.len();
    crate::edit::rack::import_group_in(&mut p, name, rows);
    arrangement.clips.push(Clip::new(0, data.duration_ticks, 0, ClipSource::Pattern(1)));
    p.arrangements = vec![arrangement];
    let mut file = os_flp::project::create(&p)?;
    os_flp::lemon::to_lemon(&mut file, &[])?;
    let target = form.file();
    created.file(&target)?.write_all(&file.to_bytes()?)?;
    created.keep = true;
    Ok(target)
}

#[cfg(feature = "stock-drum-sampler")]
fn add_dac(
    project: &mut os_model::Project,
    pattern: &mut Pattern,
    created: &mut Created,
    folder: &Path,
    name: &str,
    dac: &os_vgm::dac::Dac,
    bpm: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    use lemon_drum_sampler::state::{State, NEW_KEYS, PAD_CUT, PAD_CUT_BY};
    let pcm: Vec<_> = dac.stereo().collect();
    let regions = dac.regions();
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for region in &regions {
        groups.entry(region.bank_offset).or_default().push(region);
    }
    if groups.len() > NEW_KEYS.len() {
        return Err("DAC performance needs more than 32 drum pads".into());
    }
    let mut state = State::default();
    let mut keys = BTreeMap::new();
    for (pad, (bank, mut hits)) in groups.into_iter().enumerate() {
        hits.sort_by_key(|hit| hit.end - hit.start);
        let hit = hits[hits.len() / 2];
        let label = bank.map_or_else(|| "DAC Opening - Review".to_owned(), |bank| format!("DAC Bank {bank:05}"));
        let sample = format!("{name} - {label}.wav");
        let slice = &pcm[hit.start as usize..hit.end as usize];
        let fade = (slice.len() / 2).min(32).max(1);
        let audio: Vec<_> = slice
            .iter()
            .enumerate()
            .flat_map(|(i, frame)| {
                let edge = i.min(slice.len() - 1 - i).min(fade) as f32 / fade as f32;
                frame.iter().map(move |&sample| f32::from(sample) * edge / 65536.0)
            })
            .collect();
        let mut wav = io::BufWriter::new(created.file(&folder.join(&sample))?);
        os_engine::wav::write_f32_stereo(&mut wav, os_vgm::SAMPLE_RATE, &audio)?;
        wav.flush()?;
        state.set_name(pad, &label);
        state.set_sample(pad, &format!("Project Samples/{sample}"));
        state.set_pad(pad, PAD_CUT, 0);
        state.set_pad(pad, PAD_CUT_BY, 0);
        keys.insert(bank, NEW_KEYS[pad] as u16);
    }
    let channel = u16::try_from(project.channels.len())?;
    let mut drums = crate::projects::sampler_channel(channel, "DAC Drums", 0);
    drums.kind = ChannelKind::Plugin;
    drums.plugin = Some("FPC".into());
    drums.plugin_state = Some(state.to_bytes().into());
    drums.volume = IMPORT_VOLUME;
    project.channels.push(drums);
    let ticks =
        |sample| (sample as f64 * bpm * f64::from(PPQ) / (60.0 * f64::from(os_vgm::SAMPLE_RATE))).round() as u32;
    for hit in regions {
        let start = ticks(hit.start);
        pattern.notes.push(Note {
            key: keys[&hit.bank_offset],
            velocity: 96,
            length: ticks(hit.end).saturating_sub(start).max(1),
            ..Note::step(channel, start)
        });
    }
    Ok(())
}

#[cfg(not(feature = "stock-drum-sampler"))]
fn add_dac(
    _: &mut os_model::Project,
    _: &mut Pattern,
    _: &mut Created,
    _: &Path,
    _: &str,
    _: &os_vgm::dac::Dac,
    _: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    Err("This build does not include Lemon Drum Sampler".into())
}

#[cfg(all(test, feature = "stock-drum-sampler"))]
mod tests {
    use super::*;

    #[test]
    fn write_comparison_projects_when_requested() {
        let (Some(source), Some(output)) =
            (std::env::var_os("GENESIS_TEST_VGM"), std::env::var_os("GENESIS_COMPARE_DIR"))
        else {
            return;
        };
        let form = GenesisForm::new(source.into()).unwrap();
        let root = PathBuf::from(output);
        for (name, combine) in [("Hardware", false), ("Combined", true)] {
            let mut form = form.clone();
            form.combine_fm = combine;
            let mut destination = Destination::new(form, root.join(name));
            destination.name.set(name);
            create(&destination).unwrap();
        }
    }

    #[test]
    fn genesis_project_saves_nested_samples_and_reopens() {
        let Some(source) = std::env::var_os("GENESIS_TEST_VGM") else {
            return;
        };
        let scratch = std::env::temp_dir().join(format!("lemon-genesis-test-{}", std::process::id()));
        let mut cleanup = Created::default();
        let root = scratch.join("My Projects");
        cleanup.directory(&scratch).unwrap();

        let mut destination = Destination::new(GenesisForm::new(source.into()).unwrap(), root.clone());
        destination.name.set("Act 1 Import");
        for name in ["Sonic 3", "Angel Island"] {
            let mut folder = Field::default();
            folder.set(name);
            destination.new_folder = Some(folder);
            assert!(destination.draft_folder());
        }
        destination.relative.pop();
        destination.refresh();
        assert_eq!(destination.folders, ["Angel Island"]);
        destination.enter("Angel Island");
        assert!(!root.exists());

        let project = create(&destination).unwrap();
        assert_eq!(project, root.join("Sonic 3/Angel Island/Act 1 Import.lemon"));
        let bytes = fs::read(&project).unwrap();
        assert!(create(&destination).is_err());
        assert_eq!(fs::read(&project).unwrap(), bytes);

        let moved = scratch.join("Moved");
        fs::rename(destination.folder(), &moved).unwrap();
        let file = os_flp::FlpFile::parse(&fs::read(moved.join("Act 1 Import.lemon")).unwrap()).unwrap();
        let loaded = os_flp::project::load(&file).unwrap();
        assert!(loaded.channels.iter().all(|channel| channel.volume == IMPORT_VOLUME));
        let levels: Vec<_> = loaded.patterns[0]
            .controls
            .iter()
            .filter(|point| point.param() == ControlPoint::VOLUME)
            .map(|point| point.value)
            .collect();
        assert!(levels.iter().any(|&value| value > 0));
        assert!(levels.iter().all(|&value| (0..=6400).contains(&value)));

        let drums = loaded.channels.iter().position(|channel| channel.plugin.as_deref() == Some("FPC")).unwrap();
        assert_eq!(loaded.patterns[0].notes.iter().filter(|note| usize::from(note.channel) == drums).count(), 531);
        assert_eq!(fs::read_dir(moved.join("Project Samples")).unwrap().count(), 13);
        let state = loaded.channels[drums].plugin_state.as_ref().unwrap();
        let paths = lemon_drum_sampler::params::stored_paths(state);
        let samples: Vec<_> = paths.iter().filter(|path| !path.is_empty()).collect();
        assert_eq!(samples.len(), 13);
        for path in samples {
            assert!(path.starts_with("Project Samples/"), "{path}");
            assert!(moved.join(path).is_file(), "{path}");
        }

        // The test creates only its process-specific scratch directory.
        fs::remove_dir_all(scratch).unwrap();
    }
}
