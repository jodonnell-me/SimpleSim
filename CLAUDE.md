# CLAUDE.md — rules for AI agents working on SimpleSim

Read [docs/STATUS.md](docs/STATUS.md) first: it says what is done and what is next.

## Who is who
- **Owner** = project manager, not a programmer. Talk in plain English, no jargon.
- **Claude (Opus)** handles all code, git, reviews and merges. Ask the owner only about:
  1. accuracy trade-offs (anything that could make results less accurate),
  2. GUI layout or look changes that differ from [docs/UI.md](docs/UI.md),
  3. new dependencies or licences.
- Team (owner decision 2026-12-18, made leaner 2026-12-20 to save plan usage): **Opus
  builder** only for real accuracy work (solver maths, stress recovery, file formats and
  migrations, accuracy root-causes); **Sonnet builders** for everything else, **at most two
  builders at once**, on pieces that don't touch the same code; **Haiku scribe** for docs and
  pictures (no code). **Reviews scale with risk:** solver and file-format PRs get a Sonnet
  reviewer **and** the orchestrator; other code PRs get a Sonnet reviewer; docs-only and very
  small PRs get only the orchestrator's quick check. A Sonnet task that fails review twice
  moves to the Opus builder. Every issue carries the fixed checklist in
  [docs/WORKFLOW.md](docs/WORKFLOW.md), which also has the build → review → merge loop.

## Working with the owner
- **Ask before assuming.** The owner prefers many clear, multiple-choice questions when
  defining something new (a feature, a screen, a milestone) over a finished plan built on
  guesses. Keep each question self-contained and plain English.
- **Report at milestones, not per PR.** Each 0.9.x release has **two PRs** (owner decision
  2026-12-20; see [docs/WORKFLOW.md](docs/WORKFLOW.md)). The owner hears from you at the end
  of each milestone: the latest build (no tags until 1.0) plus a short
  plain-English summary of what's new and what to try. Between milestones, only raise the
  three escalation items above, or a blocker.
- **The owner's PC may be off.** Don't rely on it for testing; CI and cloud sessions do
  that. The owner gets new versions by double-clicking `Update SimpleSim.cmd`.
- **Claude Pro plan.** Agent time uses the owner's plan limits, so keep sessions focused;
  GitHub Actions (free, public repo) does the heavy testing.
- **History:** this is the owner's third attempt. FEASolver (`c:\dev\FEASolver`) is the
  approach they liked; FreeSim (`c:\dev\FreeSim`) was dropped for being too rigid and
  slow to reach anything usable. Keep process light and get to usable builds fast.

## Hard rules
1. All code we write is **Rust**. Dependencies may be any language (e.g. Gmsh, C++).
2. Licence is GPL-2.0-or-later. New dependencies need a GPL-compatible licence and owner OK.
3. Every user action is an undoable **Command** in `simplesim-core`. GUI, MCP and CLI all go
   through commands. No GUI-only features.
4. Internal units are **mm, N, MPa** (mass t, time s), f64, **Z-up**. Convert only at the
   edges (UI, MCP, file import/export).
5. Never weaken a benchmark: never loosen a tolerance or edit an expected value. Every
   reference value cites its source. Details: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).
6. Never hide or change results silently.
7. No network use by the app (no telemetry, no update checks). MCP is local only.
8. User-facing text is plain English: "Displacement in X (UX)", "The part can move freely —
   add a fixture". Simple mode stays uncluttered.
9. Library code: no `unwrap()`/`expect()`; document public items; `unsafe` only in the
   Gmsh wrapper, with a `// SAFETY:` comment.
10. A file-format change bumps `format_version`, adds a migration and a test with an old file.

## Done means
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace` pass (CI runs them on Windows and Linux).
- Reviewer approved. `docs/STATUS.md` updated. User-visible changes noted in `CHANGELOG.md`.

## Git
- Never commit straight to `main`. Branch `feat/…`, `fix/…`, `docs/…`, `chore/…`.
- Conventional Commit titles (`feat: add pressure load`). One commit per piece of work; two
  PRs per release (engine, then screens and release).
- After merging, sync the owner's local copy at `c:\dev\SimpleSim` (`git pull`).

## Porting from FEASolver
`c:\dev\FEASolver` (same owner, GPL) has working solver, Gmsh and viewer code. Port it
piece by piece onto SimpleSim's data model and commands, with tests. Don't copy its file
format or structure wholesale.

## Key documents
[VISION](docs/VISION.md) · [ROADMAP](docs/ROADMAP.md) · [DATA_MODEL](docs/DATA_MODEL.md) ·
[UI](docs/UI.md) · [BENCHMARKS](docs/BENCHMARKS.md) · [MCP](docs/MCP.md) ·
[OPEN_QUESTIONS](docs/OPEN_QUESTIONS.md)
