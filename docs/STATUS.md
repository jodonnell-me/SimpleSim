# Status

_Last updated: 2026-12-17_

## Now
**M0 — Foundations in progress.** Issues #5 (data model), #6 (commands + undo),
#7 (`.ssim` file), #8 (command line).

## Done
- M0: data model types in `simplesim-core` (units, Z-up, ids, 2D sections and edge
  groups, project checks) — #5 / PR #9.
- M0: `.ssim` save/open — zip with `project.json` + embedded STEP files, format
  version 1, crash-safe write, checksum check on open, migration hook and a frozen
  version-1 sample file — #7 / PR #10.
- M0: undoable commands (25 kinds) run through a session with unlimited undo/redo;
  every change is checked, refused changes leave the project untouched, linked cells
  and "needs re-run" status are handled — #6 / PR #11.
- Vision, data model, UI, roadmap, benchmarks and agent workflow written down
  (all drafts for owner review).
- Repository set up: Rust workspace with six empty crates, GPL licence, CI on Windows and
  Linux, "latest build" workflow, `Update SimpleSim.cmd`, agent definitions.

## Next
1. M0: the headless command line (#8), then the M0 wrap-up.
2. LE5 and LE3 benchmark models wait for confirmed dimensions (M3).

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
