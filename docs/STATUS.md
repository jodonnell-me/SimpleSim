# Status

_Last updated: 2026-12-16_

## Now
**Planning done; owner reviewing the documents.** No feature code yet.

## Done
- Vision, data model, UI, roadmap, benchmarks and agent workflow written down
  (all drafts for owner review).
- Repository set up: Rust workspace with six empty crates, GPL licence, CI on Windows and
  Linux, "latest build" workflow, `Update SimpleSim.cmd`, agent definitions.

## Next
1. Owner reviews the documents; open points are in [OPEN_QUESTIONS.md](OPEN_QUESTIONS.md).
2. NAFEMS LE1 and LE10 models are in `verification/models/` (done); LE5 and LE3 wait for confirmed dimensions.
3. Start M0: data model types, commands + undo, `.ssim` save/open, headless CLI.

## Blockers
None.

## Decisions log
| Date | Decision |
|---|---|
| 2026-12-16 | Foundation plan approved: Rust, Gmsh, egui+wgpu viewer, GPL, static stress first, mm-N-MPa internal, Z-up, usable-first roadmap, Opus/Sonnet/Haiku agents. |
