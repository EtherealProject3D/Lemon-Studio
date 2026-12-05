// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The project's forms (`crate::project_forms`), painted as dialogs in the message boxes' frame: Rename project (Save as
//! and New project: `views::save_form`).
// spec: ui/data-folder.md §6

use os_ui::{kit, Font, Rect};

use super::dialog::{button, field, frame, hit, panel, place, BTN_H, BTN_W};
use crate::app::{Action, State, Ui};
use crate::dialog::{DHit, Field, Modal};
use crate::project_forms::{FHit, Form, Rename};

/// Paints form `f` of dialog `m`.
pub fn paint(ui: &mut Ui, s: &State, m: &Modal, f: &Form) {
    match f {
        Form::Rename(f) => rename(ui, s, m, f),
        Form::Save(f) => super::save_form::paint(ui, s, m, f),
        Form::Export(f) => super::export_form::paint(ui, s, m, f),
        Form::Midi(f) => super::midi_form::paint(ui, s, m, f),
        Form::Genesis(f) => genesis(ui, s, m, f),
        Form::GenesisDestination(f) => genesis_destination(ui, s, m, f),
    }
}

/// A label at (x, y).
pub(super) fn label(ui: &mut Ui, x: f32, y: f32, text: &str, enabled: bool) {
    let t = ui.t;
    ui.c.text(Font::new(13), x, y, if enabled { t.text } else { t.text_faint }, text);
}

/// A check at left edge `x`, centred on `cy`: a small box, ticked when `on`, and its label; greyed when not `enabled`.
pub(super) fn check(ui: &mut Ui, x: f32, cy: f32, text: &str, on: bool, enabled: bool, h: FHit, hint: &'static str) {
    let t = ui.t;
    let f = Font::new(13);
    let w = 20.0 + ui.c.text_width(f, text);
    let hov = enabled && hit(ui, Rect::new(x, cy - 10.0, w, 20.0), DHit::Form(h), hint);
    let b = Rect::new(x, (cy - 6.5).round(), 13.0, 13.0);
    ui.c.fill_rrect(b, 2.0, t.s(0x141516));
    ui.c.stroke_rrect(b, 2.0, 1.0, if hov { t.glyph_dim } else { t.text_dim });
    if on {
        kit::tick(ui.c, b, if enabled { t.glyph } else { t.text_faint });
    }
    let lh = ui.c.line_height(f);
    ui.c.text(f, x + 20.0, (cy - lh / 2.0).round(), if !enabled { t.text_faint } else if hov { t.glyph } else { t.text }, text);
}

/// A text field that cannot be typed in now: its text, greyed.
fn field_off(ui: &mut Ui, r: Rect, text: &str) {
    let mut fl = Field::default();
    fl.set(text);
    field(ui, r, &fl, false, DHit::Body, "");
    let bg = ui.t.s(0x282c2d);
    ui.veil(r, bg);
}

/// The bottom right buttons: the main one (`main`), then Cancel.
fn buttons(ui: &mut Ui, r: Rect, main: &str, main_hint: &'static str) {
    let f = Font::new(13);
    let mw = (ui.c.text_width(f, main) + 28.0).max(BTN_W).round();
    let cw = (ui.c.text_width(f, "Cancel") + 28.0).max(BTN_W).round();
    let by = r.bottom() - 12.0 - BTN_H;
    let b = Rect::new(r.right() - 12.0 - cw - 6.0 - mw, by, mw, BTN_H);
    let act = Action::Dlg(DHit::Form(FHit::Main));
    let down = ui.down(b, &act);
    let hov = ui.hit(b, act, main_hint);
    button(ui, b, main, true, hov, down, false);
    let c = Rect::new(b.right() + 6.0, by, cw, BTN_H);
    let act = Action::Dlg(DHit::Cancel);
    let down = ui.down(c, &act);
    let hov = ui.hit(c, act, "Close without renaming (Esc)");
    button(ui, c, "Cancel", false, hov, down, false);
}

/// Rename project, FL's 469 x 246 (spec: ui/data-folder.md §6).
fn rename(ui: &mut Ui, s: &State, m: &Modal, f: &Rename) {
    let r = place(s, m, 469.0, 246.0);
    frame(ui, r, Rename::TITLE);
    panel(ui, Rect::new(r.x + 5.0, r.y + 28.0, r.w - 10.0, r.h - 28.0 - 55.0));
    let (x, w) = (r.x + 16.0, r.w - 32.0);
    label(ui, x, r.y + 38.0, Rename::FIELDS[0], true);
    field(ui, Rect::new(x, r.y + 56.0, w, 24.0), &f.name, f.focus == 0, DHit::Form(FHit::Field(0)), "The project's new name");
    check(ui, x, r.y + 100.0, Rename::CHECKS[0], f.rename_folder, true, FHit::Check(0), "Rename the data folder too");
    let fr = Rect::new(x + 20.0, r.y + 114.0, w - 20.0, 24.0);
    if f.folder_editable() {
        field(ui, fr, &f.folder, f.focus == 1, DHit::Form(FHit::Field(1)), "The data folder's new name");
    } else {
        field_off(ui, fr, if f.rename_folder { f.folder_name() } else { &f.folder.text });
    }
    check(ui, x + 20.0, r.y + 152.0, Rename::CHECKS[1], f.use_name, f.rename_folder, FHit::Check(1), "Name the data folder as the project");
    buttons(ui, r, Rename::MAIN, "Rename the project (Enter)");
}


fn genesis(
    ui: &mut Ui,
    s: &State,
    m: &Modal,
    f: &crate::genesis_import::GenesisForm,
) {
    let r = place(s, m, 570.0, 575.0);
    frame(ui, r, "Import Genesis audio");

    panel(ui, Rect::new(
        r.x + 5.0,
        r.y + 28.0,
        r.w - 10.0,
        r.h - 83.0,
    ));

    let x = r.x + 18.0;
    let y = r.y;

    let source = f.path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Genesis audio".into());

    let short_source: String = source.chars().take(54).collect();

    label(ui, x, y + 39.0, &short_source, true);

    label(
        ui, x, y + 60.0,
        &format!(
            "VGM {}.{:02X}   |   Duration: {:.3} seconds",
            f.version >> 8,
            f.version & 255,
            f.duration,
        ),
        true,
    );

    let loop_text = match f.loop_start {
        Some(start) => format!(
            "Loop: {:.3} - {:.3} seconds",
            start, f.duration
        ),
        None => "No loop defined in source".to_string(),
    };

    label(ui, x, y + 80.0, &loop_text, true);

    label(ui, x, y + 112.0, "Tempo (BPM)", true);

    field(
        ui,
        Rect::new(x + 128.0, y + 106.0, 116.0, 24.0),
        &f.tempo,
        true,
        DHit::Form(FHit::Field(0)),
        "Reference tempo for the project grid",
    );

    let tempo_hint = f.tempo_estimate.map_or_else(
        || "No clear tempo. Enter BPM manually.".to_owned(),
        |bpm| format!("Estimated {bpm:.3} BPM. Edit if needed."),
    );
    label(ui, x + 254.0, y + 112.0, &tempo_hint, true);

    label(ui, x, y + 145.0, "YM2612 FM channels", true);

    for i in 0..6usize {
        let text = if f.counts[i] > 0 {
            format!("FM {}  -  {} notes", i + 1, f.counts[i])
        } else {
            format!("FM {}  -  No FM notes", i + 1)
        };

        check(
            ui,
            x + 4.0,
            y + 177.0 + i as f32 * 23.0,
            &text,
            f.mask & (1u16 << i) != 0,
            f.counts[i] > 0,
            FHit::Tile(i as u8),
            "Include this FM channel",
        );
    }

    label(
        ui, x + 270.0, y + 145.0,
        "SN76489 PSG channels", true,
    );

    for i in 6..10usize {
        let name = match i {
            6 => "PSG Tone 1",
            7 => "PSG Tone 2",
            8 => "PSG Tone 3",
            _ => "PSG Noise Guide",
        };

        let text = if f.counts[i] > 0 {
            format!("{name} - {}", f.counts[i])
        } else {
            format!("{name} - Silent")
        };

        check(
            ui,
            x + 274.0,
            y + 177.0 + (i - 6) as f32 * 23.0,
            &text,
            f.mask & (1u16 << i) != 0,
            f.counts[i] > 0,
            FHit::Tile(i as u8),
            "Include this PSG channel",
        );
    }

    let selected = format!(
        "{} channels selected | {} notes or regions",
        f.mask.count_ones(),
        f.selected_notes(),
    );

    label(ui, x, y + 326.0, &selected, true);

    for (i, text) in ["Select all", "Select none"].iter().enumerate() {
        let b = Rect::new(
            x + 270.0 + i as f32 * 140.0,
            y + 280.0,
            136.0,
            25.0,
        );

        let act = Action::Dlg(
            DHit::Form(FHit::Check(i as u8 + 1))
        );

        let down = ui.down(b, &act);
        let hov = ui.hit(b, act, "Change channel selection");

        button(ui, b, text, false, hov, down, false);
    }

    check(
        ui, x + 4.0, y + 351.0,
        "Import original pitch automation",
        f.pitch,
        true,
        FHit::Check(0),
        "Preserve original FM and PSG pitch changes",
    );

    check(
        ui, x + 4.0, y + 376.0,
        "Import original PSG volume automation",
        f.volume,
        true,
        FHit::Check(3),
        "Preserve PSG attenuation envelopes",
    );

    if std::env::var_os("LEMON_GENNY_TEMPLATE").is_some() {
        check(ui, x + 4.0, y + 401.0, "Combine matching FM instruments", f.combine_fm,
            f.mask & 0x3f != 0, FHit::Check(7), "Share a piano roll across compatible patches and automate FM operator levels");
        label(ui, x, y + 434.0, "FM track order", true);
        for (i, (order, text)) in crate::genesis_import::FmOrder::OPTIONS.into_iter().enumerate() {
            let b = Rect::new(x + i as f32 * 178.0, y + 455.0, 169.0, 25.0);
            let act = Action::Dlg(DHit::Form(FHit::Check(i as u8 + 4)));
            let down = ui.down(b, &act);
            let hov = ui.hit(b, act, "Change FM track order");
            button(ui, b, text, f.order == order, hov, down, false);
        }
    }

    let status = if f.bpm().is_none() {
        "Enter a tempo between 10 and 400 BPM"
    } else if f.selected_notes() == 0 {
        "Select at least one Genesis channel"
    } else {
        "Lemon Trio instruments - noise is a guide"
    };

    label(ui, x, y + 489.0, status, f.valid());

    let by = r.bottom() - 12.0 - BTN_H;

    let b = Rect::new(
        r.right() - 194.0, by, 88.0, BTN_H
    );

    let act = Action::Dlg(DHit::Form(FHit::Main));
    let down = f.valid() && ui.down(b, &act);
    let hov = f.valid() && ui.hit(
        b, act, "Import selected Genesis channels"
    );

    button(ui, b, "Import", f.valid(), hov, down, false);

    let c = Rect::new(
        r.right() - 100.0, by, 88.0, BTN_H
    );

    let act = Action::Dlg(DHit::Cancel);
    let down = ui.down(c, &act);
    let hov = ui.hit(c, act, "Cancel Genesis import");

    button(ui, c, "Cancel", false, hov, down, false);
}

fn genesis_destination(ui: &mut Ui, s: &State, m: &Modal, f: &crate::genesis_project::Destination) {
    use crate::genesis_project::FOLDERS_PER_PAGE;
    let r = place(s, m, 600.0, 480.0);
    frame(ui, r, "Create Genesis Project");
    panel(ui, Rect::new(r.x + 5.0, r.y + 28.0, r.w - 10.0, r.h - 83.0));
    let x = r.x + 18.0;
    let y = r.y;
    let width = r.w - 36.0;
    let action = |ui: &mut Ui, rect, label, event, enabled| {
        let act = Action::Dlg(DHit::Form(event));
        let down = enabled && ui.down(rect, &act);
        let hov = enabled && ui.hit(rect, act, "Project folder");
        button(ui, rect, label, false, hov, down, false);
    };
    label(ui, x, y + 39.0, "Project name", true);
    field(ui, Rect::new(x, y + 60.0, width, 25.0), &f.name, f.new_folder.is_none(),
        DHit::Form(FHit::Field(0)), "Name of the new Lemon Studio project");
    let location = if f.relative.as_os_str().is_empty() {
        "My Projects".to_owned()
    } else {
        format!("My Projects / {}", f.relative.display())
    };
    label(ui, x, y + 98.0, &location, true);
    action(ui, Rect::new(x, y + 121.0, 120.0, 25.0), "Up one folder", FHit::Check(0), !f.relative.as_os_str().is_empty());
    action(ui, Rect::new(x + 128.0, y + 121.0, 110.0, 25.0), "New folder", FHit::Check(1), true);
    if let Some(new) = &f.new_folder {
        field(ui, Rect::new(x + 246.0, y + 121.0, width - 324.0, 25.0), new, true,
            DHit::Form(FHit::Field(1)), "Name of the new subfolder");
        action(ui, Rect::new(x + width - 70.0, y + 121.0, 70.0, 25.0), "Add", FHit::Check(2), true);
    }
    for (i, folder) in f.folders.iter().skip(f.page * FOLDERS_PER_PAGE).take(FOLDERS_PER_PAGE).enumerate() {
        action(ui, Rect::new(x, y + 157.0 + i as f32 * 28.0, width, 24.0),
            folder.as_str(), FHit::Item(i as u8), true);
    }
    if f.folders.is_empty() {
        label(ui, x, y + 161.0, "No subfolders", false);
    }
    if f.folders.len() > FOLDERS_PER_PAGE {
        action(ui, Rect::new(x, y + 329.0, 90.0, 24.0), "Previous", FHit::Check(3), f.page > 0);
        action(ui, Rect::new(x + 98.0, y + 329.0, 90.0, 24.0), "Next", FHit::Check(4),
            (f.page + 1) * FOLDERS_PER_PAGE < f.folders.len());
    }
    let name = f.name.text.trim();
    let preview = if f.file().exists() {
        format!("{name}.lemon already exists here")
    } else {
        format!("Will create {name}.lemon and Project Samples")
    };
    label(ui, x, y + 369.0, &preview, true);
    let by = r.bottom() - 12.0 - BTN_H;
    let main = Rect::new(r.right() - 268.0, by, 160.0, BTN_H);
    let act = Action::Dlg(DHit::Form(FHit::Main));
    let down = f.valid() && ui.down(main, &act);
    let hov = f.valid() && ui.hit(main, act, "Create and import the project");
    button(ui, main, "Create & Import", f.valid(), hov, down, false);
    let cancel = Rect::new(r.right() - 100.0, by, 88.0, BTN_H);
    let act = Action::Dlg(DHit::Cancel);
    let down = ui.down(cancel, &act);
    let hov = ui.hit(cancel, act, "Cancel without creating files");
    button(ui, cancel, "Cancel", false, hov, down, false);
}
