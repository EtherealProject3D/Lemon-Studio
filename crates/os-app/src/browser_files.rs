// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! File management for disk entries in the Browser.

use std::path::{Path, PathBuf};

use crate::app::{App, State};
use crate::dialog::{Answer, Kind, Msg, Then, spans};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    NewFolder,
    Rename,
    Copy,
    Move,
    Recycle,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NameAction {
    NewFolder(PathBuf),
    Rename(PathBuf),
}

impl NameAction {
    pub(crate) fn title(&self) -> &'static str {
        match self {
            Self::NewFolder(_) => "New folder name",
            Self::Rename(_) => "New file or folder name",
        }
    }

    pub(crate) fn apply(&self, s: &mut State, name: &str) -> Result<String, String> {
        let name = entry_name(name)?;
        match self {
            Self::NewFolder(parent) => {
                let path = parent.join(name);
                std::fs::create_dir(&path).map_err(|e| format!("Could not create folder: {e}"))?;
                crate::browser::reread(s);
                Ok(format!("Created folder {name}"))
            }
            Self::Rename(source) => {
                check_mutable(s, source)?;
                let target = source.with_file_name(name);
                if target == *source && source.file_name() == target.file_name() {
                    return Ok("Name unchanged".into());
                }
                // The system move refuses to replace a different entry and permits case-only renames.
                platform::move_item(source, &target, false).map_err(|e| format!("Could not rename: {e}"))?;
                crate::browser::disk_moved(s, source, &target);
                Ok(format!("Renamed to {name}"))
            }
        }
    }
}

/// Reject paths, alternate data streams, and Windows names that do not represent an ordinary directory entry.
fn entry_name(name: &str) -> Result<&str, String> {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|s| matches!(s, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"));
    if name.trim().is_empty() || name.ends_with(['.', ' '])
        || name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered
    {
        return Err("Enter a valid Windows file or folder name".into());
    }
    Ok(name)
}

fn key(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().replace('/', "\\").to_lowercase())
    } else {
        path
    }
}

fn real_key(path: &Path) -> PathBuf {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    key(&real)
}

/// Compare both the on-disk identity and the route the project uses to reach it.
fn covers(source: &Path, source_real: &Path, path: &Path) -> bool {
    key(path).starts_with(source) || real_key(path).starts_with(source_real)
}

fn check_mutable(s: &State, path: &Path) -> Result<(), String> {
    if path.file_name().is_none() || !path.is_absolute() {
        return Err("Select a file or folder inside a Browser location".into());
    }
    let source = key(path);
    let real = real_key(path);
    if s.browser_folders.iter().any(|p| covers(&source, &real, p)) {
        return Err("This item contains a Browser location. Remove the location from the Browser first.".into());
    }
    let data = crate::data_folder_ui::folder(s);
    let project = s.session.path.as_deref();
    if project.into_iter().chain(data.as_deref()).any(|p| covers(&source, &real, p)) {
        return Err("This item is part of the open project".into());
    }
    let mut used = crate::project_files_ui::project_channel_files(s).chain(stock_plugin_files(s));
    if used.any(|p| {
        covers(&source, &real, &p) || p.is_relative() && project.and_then(Path::parent)
            .into_iter().chain(data.as_deref()).any(|dir| covers(&source, &real, &dir.join(&p)))
    }) {
        return Err("This item contains a file used by the open project".into());
    }
    platform::ordinary_entry(path).map_err(|e| format!("Could not access this item: {e}"))?;
    Ok(())
}

/// Stock instruments expose these paths in their portable saved state.
fn stock_plugin_files(s: &State) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for (row, ch) in s.session.project.channels.iter().enumerate() {
        let plugin = ch.plugin.as_deref().unwrap_or(if ch.kind.is_sampler() { "Lemon Sampler" } else { "" });
        let field = match plugin {
            "Lemon Sampler" | "Lemon Trio" | "Lemon Slicer" | "Fruity Slicer" => "sample-path",
            "Lemon Drum Sampler" | "FPC" => "sample-paths",
            "Lemon SoundFont Player" | "Fruity soundfont player" | "SoundFont Player" => "font-path",
            _ => continue,
        };
        let live = s.session.plugins.state(row);
        for state in live.as_deref().into_iter().chain(ch.plugin_state.as_deref().map(Vec::as_slice)) {
            let (_, json) = crate::plugins::state_json(state);
            let Ok(state) = serde_json::from_slice::<serde_json::Value>(json) else { continue };
            let field = &state["fields"][field];
            let decoded = field.as_str().and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok());
            let value = decoded.as_ref().unwrap_or(field);
            let files: Vec<&str> = match value {
                serde_json::Value::String(p) => vec![p],
                serde_json::Value::Array(a) => a.iter().filter_map(|v| v.as_str()).collect(),
                _ => Vec::new(),
            };
            paths.extend(files.into_iter().filter(|p| !p.is_empty()).map(|p| {
                PathBuf::from(crate::plugins::resolve_sample(&s.session.settings, p))
            }));
        }
    }
    paths
}

impl App {
    pub(crate) fn browser_manage(&mut self, command: Command, path: PathBuf) -> Option<String> {
        if matches!(command, Command::Rename | Command::Move | Command::Recycle) {
            if let Err(message) = check_mutable(&self.state, &path) {
                return Some(message);
            }
        }
        match command {
            Command::NewFolder | Command::Rename => {
                use crate::patterns::{BOX_H, BOX_W, BoxTarget, open_name_box};
                let s = &mut self.state;
                let at = (self.mouse.0.min(s.screen.0 - BOX_W).max(0.0), self.mouse.1.min(s.screen.1 - BOX_H).max(0.0));
                open_name_box(s, BoxTarget::BrowserFile, at);
                if let Some(b) = s.pat_ui.name_box.as_mut() {
                    b.browser_file = Some(if command == Command::Rename {
                        b.text = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        NameAction::Rename(path)
                    } else {
                        NameAction::NewFolder(path)
                    });
                }
            }
            Command::Copy | Command::Move => {
                let copy = command == Command::Copy;
                let title = if copy { "Copy to folder" } else { "Move to folder" };
                let target = real_key(&path);
                let root = self.state.browser_folders.iter().filter(|p| target.starts_with(real_key(p)))
                    .max_by_key(|p| p.components().count());
                let start = root.map(PathBuf::as_path).or_else(|| path.parent()).map(Path::to_path_buf);
                let dlg = crate::filedlg::FileDlg::new(crate::filedlg::Mode::Folder, title, "browser transfer", Then::BrowserTransfer { source: path, copy });
                self.file_dialog(dlg.start(start.as_deref()));
            }
            Command::Recycle => {
                let label = path.display().to_string();
                let text = spans(&["Move ", &label, " to the Windows Recycle Bin?"]);
                let msg = Msg::new(Kind::Question, "Move to Recycle Bin", text, &[Answer::Cancel, Answer::Yes], Then::BrowserRecycle(path))
                    .labelled(&["Cancel", "Recycle"]);
                self.show_msg(msg);
            }
        }
        None
    }

    pub(crate) fn browser_transfer(&mut self, source: &Path, destination: &Path, copy: bool) {
        let result = (|| {
            if !copy {
                check_mutable(&self.state, source)?;
            }
            let metadata = platform::ordinary_entry(source).map_err(|e| format!("Could not read the source: {e}"))?;
            let name = source.file_name().ok_or("Select a file or folder inside a Browser location")?;
            let target = destination.join(name);
            if std::fs::symlink_metadata(&target).is_ok() {
                return Err(format!("There is already an item named {}", name.to_string_lossy()));
            }
            if metadata.is_dir() && real_key(destination).starts_with(real_key(source)) {
                return Err("A folder cannot go inside itself".into());
            }
            if copy {
                platform::copy_item(source, &target).map_err(|e| format!("Could not copy: {e}"))?;
                crate::browser::reread(&mut self.state);
            } else {
                if let Err(error) = platform::move_item(source, &target, true) {
                    crate::browser::reread(&mut self.state);
                    return Err(format!("Could not move: {error}"));
                }
                crate::browser::disk_moved(&mut self.state, source, &target);
            }
            Ok(format!("{} {}", if copy { "Copied" } else { "Moved" }, name.to_string_lossy()))
        })();
        self.state.message = Some(result.unwrap_or_else(|e| e));
        self.invalidate();
    }

    pub(crate) fn browser_recycle(&mut self, path: &Path) {
        let result = check_mutable(&self.state, path)
            .and_then(|()| platform::recycle(path).map_err(|e| format!("Could not move to the Recycle Bin: {e}")));
        self.state.message = Some(match result {
            Ok(()) => {
                crate::browser::reread(&mut self.state);
                format!("Moved {} to the Recycle Bin", path.display())
            }
            Err(e) => e,
        });
        self.invalidate();
    }
}

#[cfg(windows)]
mod platform {
    use std::fs::{self, Metadata};
    use std::io;
    use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
    use std::path::Path;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{
        FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FOF_NOERRORUI, FOF_NO_CONNECTED_ELEMENTS,
        FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName,
    };

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    pub(super) fn ordinary_entry(path: &Path) -> io::Result<Metadata> {
        let meta = fs::symlink_metadata(path)?;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 || !(meta.is_file() || meta.is_dir()) {
            return Err(io::Error::other("links, junctions and other special entries are not supported"));
        }
        Ok(meta)
    }

    pub(super) fn move_item(source: &Path, target: &Path, allow_cross_volume: bool) -> io::Result<()> {
        ordinary_entry(source)?;
        let (from, to) = (wide(source), wide(target));
        // Without REPLACE_EXISTING, Windows leaves an existing destination intact.
        let move_result = unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVE_FILE_FLAGS(0)) };
        match move_result {
            Ok(()) => Ok(()),
            Err(error) if allow_cross_volume && error.code().0 as u32 == 0x80070011 => {
                // ERROR_NOT_SAME_DEVICE: finish the entire copy before retiring the source.
                copy_item(source, target)?;
                recycle(source).map_err(|e| io::Error::other(format!(
                    "the complete copy is at the destination, but Windows could not recycle the original: {e}"
                )))
            }
            Err(error) => Err(io::Error::other(error)),
        }
    }

    /// Stage on the destination volume, then publish the complete copy in one no-overwrite move.
    pub(super) fn copy_item(source: &Path, target: &Path) -> io::Result<()> {
        let parent = target.parent().ok_or_else(|| io::Error::other("destination folder is missing"))?;
        let staging = tempfile::Builder::new().prefix(".lemon-copy-").tempdir_in(parent)?;
        let entry = staging.path().join("entry");
        copy_tree(source, &entry)?;
        move_item(&entry, target, false)
    }

    fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
        if ordinary_entry(source)?.is_dir() {
            fs::create_dir(target)?;
            for child in fs::read_dir(source)? {
                let child = child?;
                copy_tree(&child.path(), &target.join(child.file_name()))?;
            }
            Ok(())
        } else {
            fs::copy(source, target).map(|_| ())
        }
    }

    pub(super) fn recycle(path: &Path) -> io::Result<()> {
        ordinary_entry(path)?;
        struct Com;
        impl Drop for Com {
            fn drop(&mut self) {
                unsafe { CoUninitialize() };
            }
        }
        let path_w = wide(path);
        // This apartment reference is balanced even when the shell operation fails or is cancelled.
        let result = unsafe {
            (|| -> windows::core::Result<bool> {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
                let _com = Com;
                let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
                op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD | FOFX_EARLYFAILURE | FOF_NOERRORUI | FOF_NO_CONNECTED_ELEMENTS)?;
                let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path_w.as_ptr()), None)?;
                op.DeleteItem(&item, None)?;
                op.PerformOperations()?;
                Ok(op.GetAnyOperationsAborted()?.as_bool())
            })()
        }.map_err(io::Error::other)?;
        if result || fs::symlink_metadata(path).is_ok() {
            return Err(io::Error::other("Windows did not recycle the item"));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use std::{fs::Metadata, io, path::Path};

    fn unavailable<T>() -> io::Result<T> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Browser file management requires Windows"))
    }

    pub(super) fn ordinary_entry(_: &Path) -> io::Result<Metadata> { unavailable() }
    pub(super) fn move_item(_: &Path, _: &Path, _: bool) -> io::Result<()> { unavailable() }
    pub(super) fn copy_item(_: &Path, _: &Path) -> io::Result<()> { unavailable() }
    pub(super) fn recycle(_: &Path) -> io::Result<()> { unavailable() }
}
