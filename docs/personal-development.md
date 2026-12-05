# LP-010A personal development safeguards

- Fork main: `68e59a57ccff2c59c2a769c7625050fa86e2cd54`.
- Genesis checkout: `24ca3d28baccc6b165f9f8d25d011072f34e8189`. Fork Genesis branch: `4a33f21fc9a52dd2f62e3236041c04197ed16cf2`.
- Previous upstream base: `cfce31d6194de5d2169d3301722e487fa69aa6ac`.
- Verified upstream main: `c8f404f85d0f8d289a0ef45688e2157449197c31`.
- Integration commit: `1b5d8506ff492b2915bee7f60e01208164b4e712` on the local `codex/lemon-lp-010a` branch.

## Synchronize

Inspect the active Genesis checkout and read fork and upstream heads. Use an isolated clone of the chosen Genesis commit so commits that exist only locally are included. Fetch fork and upstream into that clone, review divergence and merge the reviewed upstream SHA into a dedicated personal branch. Keep the upstream merge and personal changes in separate commits. Review any overlap with Genesis with particular attention to shared open/import and playlist code. Confirm both reviewed inputs are ancestors of the candidate. Keep the fork's stable main and the Genesis branch out of personal integration.

## Windows regression gate

1. Run `cargo test --locked -p os-vgm`, `cargo test --locked -p os-app --lib genesis_import` and `cargo build --locked -p lemonstudio`. For real-track assertions, set `GENESIS_TEST_VGM` to an approved local fixture. Review individual test output when no fixture is supplied. Run the existing workspace CI for a release candidate.
2. Launch the source build with `OPENSTUDIO_USER_DIR` set to a new absolute staging profile in that process. Leave release-channel build variables unset. Store smoke projects in staging and test with copies of library samples. Select Classic in the staged profile.
3. Verify application startup, audio playback, opening and saving a copied project, and Genesis VGM/VGZ import with channel selection, PSG and FM playback, and YM2612 preset export. Verify the browser points at `D:\Audio Production` and that samples resolve. Close and reopen the staged project. Record pass, fail or pending for each check.
4. With the permanent app closed and the candidate committed, run `pwsh -File tools/Backup-PersonalInstall.ps1`. The script copies and hashes the full installation, verifies a candidate Git bundle and copies its report to the clipboard. Save a separate copy of the actual per-user settings folder before a deployment that can migrate settings. The default settings folder is `%APPDATA%\Lemon Studio`; an absolute `OPENSTUDIO_USER_DIR` overrides it.
5. Deploy to `C:\Program Files\Lemon Studio` only after manual acceptance. Record the deployed binaries and their hashes. Keep user settings and the shared library outside the installation replacement. For rollback, close the app, preserve the failed installation under a separate name and restore the verified installation snapshot. Verify installed hashes and launch using the original profile. Restore its settings snapshot if the candidate migrated settings.

LP-010A uses source builds and isolated staging. The verified custom update channel is LP-010B.


## Validation on 2026-12-03

- The first merge compiled neither Genesis importer nor its shared MIDI caller because upstream added MIDI bank/program fields and per-channel plugin state. Commit 86cdfa7e8c814d0187123d10e6942028f9f5b762 fixes this in `crates/os-app/src/genesis_import.rs` and `crates/os-app/src/midi_file.rs`, using default MIDI metadata and no imported plugin state for Genesis.
- Windows build passed. All 82 decoder tests and 5 app Genesis tests passed with the local Angel Island Zone Act 1 fixture. All 16 MIDI import tests passed.
- Classic, named Citrus in the current UI, rendered in the staging profile. The staged Windows app opened with a separate profile configured to list the shared library.
- Manual playback, import/export, browser sample resolution and project save/reopen acceptance remain pending. Workspace CI and deployment remain pending.

## LP-001 internal window snapping

Baseline: LP-010A commit 6f878156 on the isolated personal checkout. Implementation and interaction coverage are in `crates/os-app/src/app.rs` and `crates/os-app/src/win_clamp.rs`.

Moving an internal window or dragging an existing resize handle aligns nearby edges with the workspace or another visible internal window within eight logical pixels. Holding Alt bypasses the magnets. The Channel Rack keeps its existing row and step increments. Native window sizing uses its existing event handlers.

Windows build passed. Application suite passed 1,044 tests with 26 ignored, including Genesis tests with the reference fixture. In the Classic desktop build, the Channel Rack snapped to the workspace and resizing the Mixer snapped its top edge against the rack while its bottom stayed in place. Vital appeared in the instrument picker and its editor opened. LP-010A hands-on Genesis playback, preset export and save/reopen are still pending. No permanent deployment was performed.

### Keep windows inside the workspace

Follow-up to 22efbf74628ae2f926a619f8e756f5ccf71bf347. Window moves and built-in resize handles stop at the workspace edges, even with Alt held. If a minimum-size window or fixed-size plugin editor is too large, it is pinned at the top or left of the workspace on the oversized axis. The same position constraint applies to docked Windows plugin editors. Detached windows retain their existing desktop behavior.

Changed `crates/os-app/src/app.rs`, `crates/os-app/src/win_clamp.rs`, and `crates/lemonstudio/src/frames/win32.rs`. Windows build and isolated Classic startup passed. The app suite passed 1,043 tests with 26 ignored, including movement, resize, workspace shrink and the Genesis fixture. The Windows plugin-frame change was build-checked; plugin editor dragging was not manually retested.

## LP-002 named workspace layouts

Baseline: 5658892b9179c51cc262f9adc8fd9d59f0f552cf. In Browser → All → Workspace layouts, choose Save current layout, enter a unique name, then click a saved layout to recall it. Layouts keep the Playlist, Mixer and Piano Roll geometry and maximize/collapse state, the Channel Rack, supported tool positions, window visibility and stacking order, and Browser width. Layouts live in the user settings and are available across projects. Detached desktop windows and hosted plugin editors are outside the snapshot.

Changes are in `crates/os-app/src/{app,browser,layout,patterns}.rs`, `crates/os-app/src/views/{browser,patterns}.rs`, and `crates/os-session/src/settings_file.rs`. Duplicate names are rejected case-insensitively. A failed save leaves the previous saved layouts in place.

Windows build passed. The app suite passed 1,044 tests with 26 ignored, including the Genesis fixture and the Browser save/recall regression. Four settings tests passed. In the isolated Classic build, a named layout saved to disk, restored the hidden Channel Rack on recall, and remained listed after restart. Permanent deployment and the broader LP-010A manual checks remain pending.

## LP-003 Windows desktop snapping

Baseline: e7597f64d1804510b25978685db91ac313fffea5. The main Windows window uses the native dark title bar and system resize borders. Dragging empty app toolbar space also enters the native move loop, which Windows Snap and FancyZones observe. The minimum Windows client size is 780 × 400 logical pixels. LP-001 internal magnets and LP-002 workspace snapshots still operate inside the window. Detached editor windows retain their existing frame handling.

Changed `crates/lemonstudio/src/main.rs`, `crates/os-app/src/app.rs`, and `crates/os-app/src/views/toolbar.rs`. Windows build passed. The app suite passed 1,044 tests with 26 ignored, including the Genesis fixture. On Windows 11 the staged build showed the native caption; dragging the restored window to the top edge maximized it. Started the installed PowerToys and confirmed FancyZones was running with the active three-zone layout. The user accepted the staged behavior. An automated Shift-drag zone drop and flyout selection were not recorded. PowerToys settings and the permanent installation were left untouched.

## LP-004 open projects from the Browser

Baseline: e41c4870b64d7f1f022ae898f98482c044dbf571. In the Browser, right-click a .lemon or .flp and choose Open project, or drag the entry into the main workspace. Both paths reuse the existing Save / Discard / Cancel flow. A missing project file leaves the current session in place. Project rows remain eligible for Browser favorites.

Changed `crates/os-app/src/browser.rs` and `crates/os-app/src/views/browser.rs`. The Windows build compiled. At the user's request, tests and desktop acceptance were left to them. The staged Classic profile lists two copied projects under LP-004 Test Projects. The permanent installation and the original projects were left untouched.

## LP-005 Windows Browser file management

Baseline: df3f51a9063447de00f36cd1680ad4748d7c1e5a, accepted by the user. Verified fork main 68e59a57ccff2c59c2a769c7625050fa86e2cd54 and upstream main c8f404f85d0f8d289a0ef45688e2157449197c31.

Right-click disk entries in the Browser to create folders, rename items on disk, copy or move to a chosen folder, or send an item to the Recycle Bin. Existing destination items are preserved. Copies publish once complete. A cross-drive move completes the copy before recycling the original and reports if the original could not be recycled. Browser locations, the open project and its data folder, and known open-project sample and stock instrument references are protected against rename, move and recycling. Path checks do not inspect closed projects or third-party plugin internals. File-management actions are exposed on Windows.

Changed `Cargo.lock`, `crates/os-app/Cargo.toml`, `crates/os-app/src/{app,browser,browser_files,dialog,lib,patterns,project_files_ui}.rs`, and `crates/os-app/src/views/patterns.rs`. The locked Windows build compiled. Functional testing is reserved for the user. The separate Classic profile includes disposable files under LP-005 Test Files, including a WAV to use for reference protection. The permanent installation and original library files were left untouched.

### LP-005 retest fixes

Baseline: 7057fd8f663b1027eca8f1f692ab2d8d238188d2. Users can drag a disk file or folder onto another Browser folder, including one that is collapsed. Dropping uses the same no-overwrite move and open-project reference checks as the context menu. Project drops into the main workspace still open projects.

Copy/Move to folder starts at the most specific configured Browser location containing the source. Folder navigation clears the old child name so the folder just opened can be selected directly. Naming and File → Save fields show a caret even when empty or when the initial name is selected. The naming prompt now uses the shared text editing keys.

Changed `crates/os-app/src/{browser,browser_files,filedlg,patterns}.rs` and `crates/os-app/src/views/{browser,dialog,mod,patterns}.rs`. The locked Windows build compiled. Hands-on retesting is reserved for the user. The updated Classic profile has fresh Source and Destination folders, and the prior test files and permanent installation remain untouched.

### LP-005 caret and click-to-edit

Baseline: c4629c5de45c16489a5057fd1a1d8caade1eb2d6. Clicking a name clears the initial selection and places the caret at the nearest character boundary. The caret follows the Windows blink preference. Both the Browser naming prompt and the shared fields used by Save As and Rename Project use this behavior.

Changed crates/os-app/src/{app,dialog,patterns,project_forms,project_info_ui,save_form}.rs and crates/os-app/src/views/{dialog,patterns}.rs. The locked Windows build compiled. Hands-on testing is reserved for the user in a separate Classic profile and disposable folder.

### LP-005 drag selection follow-up

Baseline fcdaa0826b423454083f878ed68bb99d278e3b5f. Save dialogs, Browser Rename, rack instrument naming and Playlist inline renaming support selecting part of the text by dragging. A press inside Playlist rename now edits the text without dismissing the box. The user reports that the inherited zoom and pan already meet the LP-015 goal. LP-016 remains pending.

Changed crates/os-app/src/{app,dialog,patterns,playlist,project_forms}.rs and crates/os-app/src/views/{dialog,patterns,playlist}.rs. Locked Windows build passed. Hands-on retesting is reserved for the user in a separate Classic profile.

### LP-002 default workspace

Baseline cf0225bf360bafb62ed44d9b2e8622973bf4d656. Right-click a named workspace in the Browser to set or clear the default. The Browser marks the selected layout. The stored default applies on desktop startup and when creating an empty or template-based project. Opening an existing project during the session does not apply the default. An absent or stale layout name uses the ordinary behavior.

Changed crates/os-app/src/{app,browser,layout,templates}.rs and crates/os-app/src/views/browser.rs. The locked Windows build passed. Hands-on acceptance is reserved for the user in a separate Classic profile.

### LP-003 integrated toolbar follow-up

Baseline eb4c5609d7aaabd0e90376788dea76f0782a84ac. The user accepted the default workspace and authorized the integrated toolbar. The default Classic toolbar arrangement on Windows puts the menu, volume and transport on the first row and the hint panel on the second. The window buttons use reserved space at the upper right. The Lemon mark has separate space on the second row. User-defined toolbar arrangements retain their panel order. The Windows sizing borders, system maximize hit target and existing native drag path are retained.

Changed crates/lemonstudio/src/{main,main_caption}.rs, crates/os-app/src/{app,toolbar}.rs and crates/os-app/src/views/{mod,toolbar}.rs. The locked Windows build passed. Runtime checks found a 7 px top frame matching the side frame, a native maximize target at 2048 px and 805 px client widths, and no maximize target in the logo row. The staged button toggled maximize and restore. Physical Snap Layout hover, top-edge dragging and FancyZones placement remain for desktop acceptance.

### December 3 permanent deployment checkpoint

The user confirmed the upstream update already fixed LP-016 (persistent playhead). LP-015 and LP-016 are both covered by upstream behavior based on the user's checks. No separate implementation was added.

The user authorized promotion of the shared test candidate at 4e3de9e2420553e46ac09ec3ab4525239f1e4365. The installed executable hash matched the candidate (SHA-256 A72B11B8E24E42505FB58DBECD846AD86FE8226E879259C8CB889213E489B237), and its main window opened with the regular shared profile. The installation and all 28 active profile files were backed up and verified in 20261203-215943-b6175c2f under the local development Backups folder. The shared test build stays behind the single Lemon Studio Test Desktop shortcut.

Development is paused. Physical Snap Layouts hover, top-edge dragging, FancyZones placement, and full Genesis playback, preset export, and save/reopen were not rechecked as part of deployment. LP-018 and LP-010B remain open.

### December 5 stable baseline

The stable baseline includes the accepted personal workflow and the December 4 GENNY importer and project workflows. The deployed GENNY executable matched the local acceptance executable. Its source was snapshotted in de37fa684b92e1cd0de582258c689fc7a9160aed. Repository-header fixes are in 9fb24f89fd8b5730ac5d743155dded7453ec2b1d. See [the Genesis handoff](genesis-genny-handoff.md) for behavior and prior listening checks. The Windows installation and working Genesis checkout were left in place.

Windows locked build and the full locked workspace regression run passed (2820 passed, 95 ignored). The run used the local Angel Island reference and GENNY template, with project creation, moved-project reopen, DAC sample paths and the YM2612 decoder tests exercised. The first workspace run needed the cross-platform dependency cache. The next passed all behavioral tests and identified missing source headers, which were corrected before the final run. WAV bass-note cutoffs remain deferred.

The previous main at 68e59a57ccff2c59c2a769c7625050fa86e2cd54 was saved in a verified local Git bundle. The prior Windows deployment backup and the earlier installation/profile backups were verified. The tracked source snapshot excludes local ROMs, recordings, extracted samples and preset banks, the GENNY template, and app/plugin build outputs.
