# Angel Island Act 1 GENNY FM handoff

The local test work started at the deployed UI source `4e3de9e2420553e46ac09ec3ab4525239f1e4365`.
The clean publication candidate uses upstream `c8f404f85d0f8d289a0ef45688e2157449197c31`
as its parent. Its source snapshot carries forward the deployed UI changes and
uses synthetic preset fixtures.

- Genesis import assigns GENNY x64 state from a compatible local single-instrument
  template when the test launcher sets `LEMON_GENNY_TEMPLATE`. The template and
  extracted reference audio remain local.
- The import dialog orders FM tracks by hardware channel, family, or preset.
  Each exact configuration stays on its own lane, preserving its instrument state
  and independent automation. PSG retains its existing path.
- Angel Island Act 1 contains 1,259 decoded FM notes and 791 supported sustained
  register writes. The initial same-sample key-off resolves the previously
  ambiguous note to snapshot 10. The saved verification project had 2,041 total
  notes and 5,661 GENNY parameter points.
- The user accepted live FM playback and MP3 export by ear, with slight differences
  on direct comparison. WAV export sometimes cuts off bass notes and is deferred.
  This work does not establish sample-perfect reproduction.
- DAC percussion is outside this FM checkpoint. The permanent installation and
  user profile are outside the test build.

The source changes cover the Genesis import and its dialog, the FM timeline and
GENNY state encoder, the preset tests, and VST2 parameter ranges used for pattern
automation. Verification uses the local Angel Island VGZ and GENNY template
through the `GENESIS_TEST_VGM` and `LEMON_GENNY_TEMPLATE` environment variables.

## December 4 local acceptance build

Working checkout: `codex/genesis-genny` at `4e3de9e2` plus local changes.
Genesis import now saves a named project in a chosen My Projects folder. New
subfolders are staged until confirmation. The project creates a sibling
Project Samples directory, loads the sliced DAC samples into Lemon Drum Sampler,
and places editable hits in the pattern. The Browser folder and category
menus now store an icon tint per folder or category.

The new work is in os-app's genesis_project, project_forms, browser and views,
with sample path resolution in os-session's drums module. The local Angel Island
test checked 531 drum hits, 13 project-relative WAV paths, moving and reopening
the project, and rejecting a duplicate name. All 86 VGM decoder tests passed.
The isolated test launcher points at the project folders build. Live playback
and folder color persistence are pending user acceptance.

## Browser label colors and single-instrument split

Based on the local `codex/genesis-genny` test checkout at `4e3de9e2` plus the
project-folder changes above. The saved Browser folder/category color now
applies to its label too. The Channel Rack instrument menu moves its current
pattern notes, control points and per-channel loops into a new named pattern.
Matching clips go on unused Playlist tracks in each arrangement, preserving
clip timing, windows and mute state. The split is one undo step.

Changed the Browser view, the Channel Rack menu and command, the session
pattern editor and command dispatch. The application regression test covers
two arrangements, a trimmed clip, a muted repeat, automation and undo.
Manual color and listening checks are pending in the isolated test build.

Validation: the test build compiled and the launcher was updated. The app
suite passed 1,046 tests, with the loopback connection test passing separately
and 26 tests ignored. The local Angel Island import regression ran in that suite.

The instrument split now selects the new pattern without opening the Piano Roll. The rack regression passed with the Piano Roll initially closed, and the test launcher was updated.

## Matching FM instruments

Local test checkout `codex/genesis-genny` at `4e3de9e2` plus the changes above.
The opt-in Genesis import checkbox combines exact matching FM configurations
across selected hardware channels when their note intervals stay separate at
the project's tick resolution. Stereo settings are part of that identity.
Unassigned notes and channel 3 special mode retain independent rows.

Changes are in the Genesis importer, project creation, form controller, and
dialog view. Eight Genesis tests passed. Angel Island Act 1 used 39 GENNY
rows instead of 49, with all 1,259 FM notes and 791 supported sustained
writes retained. Headless renders of the separate and combined projects had
the same length, with an RMS difference of 0.00000102 relative to full
scale. The test launcher and the two local comparison project folders are
ready for user listening. No copyrighted audio or extracted presets were
added to version control.

## FM operator-level variations

The Combine matching FM instruments checkbox now consolidates single-hardware
variants whose exact snapshots differ only in operator total levels. It
writes the original levels at key-on and retains the sustained register
automation. Patches with slower releases keep their separate level variants.
An isolated check reproduced brief spikes on such a patch before that guard.

The importer and Genesis dialog tooltip changed on the local working
snapshot based at `4e3de9e2`. All eight Genesis tests passed. The FM 2 F5
melody went from seven rows to one, and the full comparison went from 39 FM
rows in the previous grouped project to 24. All 1,259 FM notes and 791
supported sustained writes were retained. The two full 65.54-second renders
differ by 0.00000452 RMS and 0.000101 peak relative to full scale. Listening
acceptance remains pending.

## Responsive Channel Rack controls

Based on the same local `4e3de9e2` checkout. Instrument state bytes are now
shared between project snapshots. Plugin state edits replace the state or
copy it on write. The FLP and Lemon project formats are unchanged. The
Channel Rack draws instrument pan as a centered control in themes with a
value arc. Automation clip range knobs retain their unipolar display.

The loaded Angel Island project holds 59,840,356 bytes of instrument state.
A project snapshot measured 7.66 ms before sharing and 0.13 ms afterward.
The updated executable rendered the same project byte for byte. An app
regression checks left and right knob values, shared state identity, and
live delivery of the changed volume and pan. Mouse feel and live audio
latency on the user's device are pending acceptance.

The app, FLP and session library suites passed 1,375 tests in total, including the local socket and concurrent file replacement tests run separately with Windows access. The isolated test launcher now points to the responsive controls build.

## Desktop test shortcut

Use the existing desktop shortcut named Lemon Studio Test for subsequent
acceptance builds. It opens Open Lemon Studio Test.cmd in the isolated
Lemon Studio Development\Test Build folder. Update the executable behind
that shortcut and verify its hash against the tested build. Keep its
existing profile and the GENNY template setting. The separate launcher in
GENNY Playback is superseded for user acceptance. The permanent Lemon
Studio shortcut and installation are outside this test workflow.

The desktop shortcut was verified against the Responsive Channel Knobs
executable and its earlier executable and launcher were backed up locally.

## Tempo estimates and 50% import levels

Local checkout based at `4e3de9e2`. The Genesis import dialog now estimates
an editable beat rate from recurring DAC, FM and PSG onsets. A close loop
duration refines the estimate, and weak or conflicting evidence leaves the
field for manual entry. The song timeline stays in source time. All newly
imported channel levels start at 50%. PSG automation is scaled by a
constant gain so it retains its shape without overriding the quieter range.

Changed the Genesis form, project writer, and new tempo estimator module.
All ten Genesis tests passed, including saved levels and source duration.
Full renders with GENNY reopened successfully for Angel Island Act 1
(131.838 BPM), Flying Battery Act 1 (150.000 BPM), and Sky Sanctuary
(147.650 BPM). On Angel Island the output RMS went from 0.139 to 0.060.
The existing Lemon Studio Test desktop shortcut was verified against the
updated executable. Manual beat-grid and playback acceptance is pending.

## Permanent checkpoint

The accepted desktop test executable was promoted to C:\Program Files\Lemon Studio
using the established deployment script with a staging-only source path. The
regular launcher uses the installed local GENNY template and retains the
D:\Audio Production user profile. The previous installation is backed up under
D:\Audio Production\Lemon Studio\Backups\20261204-205853.

The installed executable matched the accepted test executable byte for byte.
A smoke render reopened Angel Island and hosted all 24 FM rows in GENNY.
Profile file hashes were unchanged during installation.
