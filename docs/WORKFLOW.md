# How the AI agents work

## Roles
| Role | Model | Does |
|---|---|---|
| Orchestrator | Opus | Breaks the roadmap into GitHub issues with acceptance tests; assigns work; final review of solver, data model and file-format changes; merges; keeps `docs/STATUS.md` current; talks to the owner. |
| Reviewer | Sonnet (`.claude/agents/reviewer.md`) | Reviews every pull request against the issue, `CLAUDE.md` and the tests. Also builds the hard parts: solver maths, data model, meshing, MCP. |
| Builder | Haiku (`.claude/agents/builder.md`) | Builds well-specified tasks: UI wiring, labels, docs, tests, examples, ports with a clear spec. |

An agent never reviews its own work.

**Escalation to Opus** (owner decision 2026-12-17): when a task fails review twice
(two "changes needed" verdicts on the same pull request for problems in the work itself,
not for merges or small doc fixes), Opus rebuilds or finishes it as an Opus agent. Sonnet
still reviews it; the orchestrating Opus session (a different session from the one that rebuilt it)
reviews it too, as for solver changes.
The owner can also send any single task to Opus directly (as with #64).

## The loop
1. **Issue.** Opus writes a GitHub issue: what, why, acceptance tests, files likely touched,
   who builds it (Haiku or Sonnet; Opus on escalation).
2. **Build.** The builder works on a branch (`feat/…`), writes code and tests, runs
   `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, opens a pull request.
3. **CI.** GitHub Actions runs the same checks on Windows and Linux, plus benchmarks and
   GUI screenshot comparisons as they come online.
4. **Review.** The reviewer reads the diff and the issue; asks for changes or approves.
   Opus also reviews solver, data model and file-format changes.
5. **Merge.** Opus merges when CI is green and review approved, then syncs
   `c:\dev\SimpleSim` and updates `docs/STATUS.md`.
6. **Build for the owner.** Every merge to `main` updates the "latest" Windows build on
   GitHub. Milestones are tagged (v0.1, v0.2, …).

## When the owner is asked
Only for: accuracy trade-offs, GUI layout/look changes that differ from `docs/UI.md`, new
dependencies or licences, or a blocker. Everything else Claude decides and records in
`docs/STATUS.md`.

## When the owner hears from us
Small PRs merge to `main` continuously (easier to review, problems found early). The
owner is told at the **end of each milestone**: the milestone is tagged (v0.1, v0.2, …),
and Claude sends a short plain-English summary of what's new and what to try. The rolling
"latest" build exists for curiosity only.

## Where work runs
- On request, in a local Claude Code session or a Claude cloud session (cloud sessions use
  the owner's Claude Pro limits). No standing Claude schedule.
- GitHub Actions (free for this public repo) runs all tests, and the nightly benchmarks.

## Keeping track
- `docs/STATUS.md` is the single source of "where are we". Update it with every merge.
- GitHub issues hold the task details; pull requests link their issue.
