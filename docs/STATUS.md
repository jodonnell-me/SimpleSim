# Status

_Last updated: 2026-12-17_

## Now
**M0 — Foundations is done** (version 0.0.2; the git tag `v0.0.2` could not be made from the cloud session — make it from the GitHub Releases page or a local session). Next is M1 — First usable build.

## Done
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
M1 — First usable build (see [ROADMAP](ROADMAP.md)). Suggested order of issues:
1. Gmsh wrapper in `simplesim-mesh`: fetch/pin Gmsh (open question 6), import STEP/IGES,
   fill `Part.faces` with face facts and fingerprints (port from FEASolver).
2. Window shell in `simplesim-app` (egui + wgpu), layout per docs/UI.md, light/dark,
   resizable panels; Open/Save via the core file module and commands.
3. Viewport: show the part, orbit/pan/zoom, face picking.
4. Fixed fixture, force, pressure from picked faces; starter material list.
5. Automatic Tet4/Tet10 mesh; solver port (Tet4, Tet10) with benchmark tests.
6. Background run with progress and Cancel; von Mises, displacement, factor-of-safety
   plots, deformed shape, legend, probe.
LE5 and LE3 benchmark models still wait for confirmed dimensions (M3).

## Blockers
None.

## Decisions log
| Date | Decision |
|---|---|
| 2026-12-17 | Owner approved M0 libraries: serde, serde_json, zip, thiserror, sha2, tempfile (tests only). All MIT or MIT/Apache. |
| 2026-12-17 | `zip` pinned to version 2 (MIT, deflate only): newer versions need a newer Rust than the workspace minimum (1.85). |
| 2026-12-17 | Undo uses whole-project snapshots (simple, always exact); heavy data (faces, STEP bytes) is shared so snapshots stay cheap. All object ids come from one project counter, so an id is unique across kinds. |
| 2026-12-16 | Owner review of docs: tree summary on hover, Results plot cycle, study manager scroll/zoom + green active study, speed goal "equivalent to FieldCraft". 2D/axisymmetric added as new M4 (after Trust; later milestones renumbered M5–M9), with two 2D examples; data model carries 2D from M0. |
| 2026-12-16 | Foundation plan approved: Rust, Gmsh, egui+wgpu viewer, GPL, static stress first, mm-N-MPa internal, Z-up, usable-first roadmap, Opus/Sonnet/Haiku agents. |
