# Status

_Last updated: 2026-12-17_

## Now
**M1 — First usable build is done** (version 0.1.0). The owner makes the git tags
`v0.1.0` (and the missing `v0.0.2`) on the GitHub Releases page; the Release workflow then
builds the Windows download with Gmsh and its source attached.

## Done
- M1: Run in the background (Run / F5) with progress, counts and Cancel; Results tab with
  von Mises (default), displacement and factor of safety in a ◀ ▶ cycle, legend with units
  (FoS clamped at ≥ 10), Viridis / Rainbow, deformed shape with "Shown N× larger", probe,
  "Out of date – Run to update" from the inputs hash, study status derived from the
  results, Draft → "Re-run at high quality"; results are hidden while a set-up editor is
  open so clicks pick faces — #21 / PR #32.
- M1: set-up in the app: Import part (background Gmsh read; one undo step), starter
  materials (`simplesim_core::materials::starter_materials`, six with sources) in the
  Materials tab, Fixed / Force / Pressure editors that replace the work tree (✓ OK / ✗ Cancel,
  faces picked in the 3D view), Draft / High quality mesh choice, work tree Edit / Suppress /
  Delete — #20 / PR #31.
- M1: grouped undo in core (`Session::apply_group`): several commands, one undo step,
  all or nothing.
- M1: 3D viewport (wgpu): shaded part with CAD edges, orbit/pan/zoom (middle/right drag,
  wheel), F fit, Ctrl+1…7 views, triad, face hover/selection, fixture/load symbols,
  results contour API (Viridis/Rainbow) with deformed shape and node probe,
  `simplesim --screenshot out.bmp [file]` — #19 / PR #29. Also PR #30 restored the
  reviewed #24 fixes that the squash merge had missed (merges now pin the head sha).
- M1: `simplesim-cli solve <file.ssim> [--study <name>]` meshes and solves a study like the
  app's Run button and prints max von Mises, max displacement, min factor of safety and
  the force balance (part of #21).
- M1: app window shell (`simplesim`): docs/UI.md layout with only M1 buttons active
  (Phosphor icons), translucent work tree with ✓/⚠, resizable right and bottom panels,
  study manager columns, light/dark remembered, New/Open/Save/Undo/Redo with the
  unsaved-changes question, `simplesim --version` — #17 / PR #24.
- M1: linear static solver (`simplesim_solver::{solve, run_study}`), Tet4 and Tet10,
  faer sparse Cholesky; fixed fixture, force (vector/normal, total/per face) and pressure
  as consistent loads. Benchmarks: patch tests (1e-8), bar in tension (0.1 %), cantilever
  Tet10 tip vs Timoshenko 0.80 % (gate 2 %), stress at L/2 0.21 % (gate 5 %), force
  balance; Tet4 cantilever error recorded, not gated — #16 / PR #23.
- M1: automatic volume mesh (`simplesim_mesh::mesh_part`): Tet4 draft / Tet10 high quality
  with curved mid nodes, outward boundary triangles per CAD face, progress and Cancel
  between Gmsh steps — #18 / PR #27.
- M1: Windows package bundles Gmsh 4.13.1 (licence + source note; releases attach the
  Gmsh source); `simplesim-cli import` and `simplesim-cli gmsh`; the latest-build check
  opens `bracket.step` from the packaged build — #25.
- M1: Gmsh wrapper and STEP/IGES import (`simplesim_mesh::import_cad`): one solid per
  part, face facts (type, area, centre, outward normal, fitted cylinder axis/radius) and
  stable fingerprints, coarse display mesh with CAD edges — #15 / PR #22.
- M1: setup — owner decisions recorded, workspace dependencies, Gmsh 4.13.1 in CI
  (`scripts/fetch-gmsh.*`; `scripts/fetch-gmsh-pypi.sh` for cloud sessions that cannot
  reach gmsh.info), `simplesim_core::run` (DisplayMesh, FeMesh, RunResults, RunControl,
  study inputs hash).
- M0: data model types in `simplesim-core` (units, Z-up, ids, 2D sections and edge
  groups, project checks) — #5 / PR #9.
- M0: `.ssim` save/open — zip with `project.json` + embedded STEP files, format
  version 1, crash-safe write, checksum check on open, migration hook and a frozen
  version-1 sample file — #7 / PR #10.
- M0: undoable commands (25 kinds) run through a session with unlimited undo/redo;
  every change is checked, refused changes leave the project untouched, linked cells
  and "needs re-run" status are handled — #6 / PR #11.
- M0: headless command line `simplesim-cli` (`new`, `info`, `run <script.json>`);
  a failing step saves nothing — #8 / PR #12.
- Vision, data model, UI, roadmap, benchmarks and agent workflow written down
  (all drafts for owner review).
- Repository set up: Rust workspace with six empty crates, GPL licence, CI on Windows and
  Linux, "latest build" workflow, `Update SimpleSim.cmd`, agent definitions.

## Next
M2 — Everyday tools (see [ROADMAP](ROADMAP.md)): section view, max/min markers, display
styles; view cube and S-key shortcut box; measure tool; face groups with Ctrl/Alt-click;
roller fixture and gravity; full material library (open question 3).

Waiting for the owner (asked in the M1 summary):
- Draft mesh as the default: on bracket.step the draft mesh's peak stress is about half
  the high-quality mesh's (108 vs 205 MPa), so it under-estimates stress and
  over-estimates the factor of safety. Keep the draft default with its warning, or change
  the default?
- Legend position: bottom right of the 3D view (docs/UI.md sketch shows it on the left,
  where the work tree overlay sits). Keep right, or move left?

Smaller follow-ups for M2: live arrow preview while placing a load; mouse settings
(FEASolver's Settings > Mouse not ported); greyed-out results look instead of hiding them;
cache the inputs hash per undo step; `simplesim --screenshot` does not draw the legend.

## Blockers
None.

## Decisions log
| Date | Decision |
|---|---|
| 2026-12-17 | Merges pin the PR head sha (`-f sha=…`): one squash merge (#24) had taken an older head; PR #30 restored the lost commit. |
| 2026-12-17 | Deformed-shape scale rounds to 1, 2, 2.5 or 5 × 10ⁿ ("Shown 250× larger", as in docs/UI.md). Factor of safety colour range 0–10, shown "≥ 10" above. |
| 2026-12-17 | Results are hidden (not greyed) with "Out of date – Run to update" when the inputs hash changes, and while a set-up editor is open. Study status (✓ up to date / needs re-run / running / failed) is derived from the results held in memory, not saved. |
| 2026-12-17 | Automatic mesh size kept as in FEASolver (bounding diagonal / 25, 12 elements per circle): bracket.step gives ~1.9 k Tet4 nodes in 0.2 s. A finer default would be an accuracy/speed trade-off for the owner; revisit with the M3 benchmarks. |
| 2026-12-17 | Owner approved M1 libraries: Gmsh 4.13.1 SDK (GPL-2.0-or-later with an extra-permission exception; bundled, source published with releases), libloading (ISC), eframe/egui/egui-wgpu 0.38 + wgpu (MIT/Apache), glam (MIT/Apache), bytemuck (MIT/Apache/Zlib), faer (MIT), rfd (MIT), egui-phosphor (MIT/Apache), approx (tests, MIT/Apache). |
| 2026-12-17 | Minimum Rust raised from 1.85 to 1.95 (needed by egui 0.38; owner OK). |
| 2026-12-17 | Gmsh pinned at 4.13.1 (open question 6). Toolbar icons: Phosphor (open question 4). Result colour scale: Viridis by default, with a toggle for rainbow. |
| 2026-12-17 | Runs (mesh + results) live in `simplesim_core::run`, not in project.json. Results are out of date when `study_inputs_hash` no longer matches the run's hash; renames don't count. Tet10 mid-edge nodes are stored in VTK order (`TET_EDGES`). |
| 2026-12-17 | Owner approved M0 libraries: serde, serde_json, zip, thiserror, sha2, tempfile (tests only). All MIT or MIT/Apache. |
| 2026-12-17 | `zip` pinned to version 2 (MIT, deflate only): newer versions need a newer Rust than the workspace minimum (1.85). |
| 2026-12-17 | Undo uses whole-project snapshots (simple, always exact); heavy data (faces, STEP bytes) is shared so snapshots stay cheap. All object ids come from one project counter, so an id is unique across kinds. |
| 2026-12-16 | Owner review of docs: tree summary on hover, Results plot cycle, study manager scroll/zoom + green active study, speed goal "equivalent to FieldCraft". 2D/axisymmetric added as new M4 (after Trust; later milestones renumbered M5–M9), with two 2D examples; data model carries 2D from M0. |
| 2026-12-16 | Foundation plan approved: Rust, Gmsh, egui+wgpu viewer, GPL, static stress first, mm-N-MPa internal, Z-up, usable-first roadmap, Opus/Sonnet/Haiku agents. |
