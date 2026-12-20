# How the AI agents work

## Roles
Team for M4 onwards (owner decision 2026-12-18), made leaner on 2026-12-20 (owner decision, to
save plan usage): Opus builders only for accuracy work, at most two builders at once, and
reviews that scale with risk.

| Role | Model | Does |
|---|---|---|
| Orchestrator | Opus (the main session) | Plans; breaks the roadmap into GitHub issues with acceptance tests; assigns work; reviews solver, data-model and file-format changes; does all merges; keeps `docs/STATUS.md` current; talks to the owner. |
| Opus builder | Opus (`.claude/agents/opus-builder.md`) | Only real accuracy work: anything numerical or geometric that can pass tests while being wrong (element maths and stress recovery, cutting sections from parts, curved elements, spinning results into 3D), file-format changes and migrations, root-cause work on accuracy failures. Started with the Agent tool, model "opus". |
| Sonnet builders | Sonnet (`.claude/agents/builder.md`) | The main builders for everything that is not accuracy work: UI, editors, picking, benchmarks with clear specs, CLI. **At most two builders at once** (Opus and Sonnet together), on pieces that don't touch the same code; the orchestrator's brief names the exact files to read. |
| Haiku scribe | Haiku (`.claude/agents/scribe.md`) | Docs, CHANGELOG/STATUS, issue text, PR bodies, screenshots and pictures for the owner. No code changes. |
| Sonnet reviewers | Sonnet (`.claude/agents/reviewer.md`) | Review code pull requests against the issue, `CLAUDE.md` and the tests. Solver and file-format pull requests get a Sonnet review **and** the orchestrator's review. Docs-only and very small pull requests (a few lines, no behaviour change) get only the orchestrator's quick check. |

An agent never reviews its own work.

**Escalation to Opus** (owner decision 2026-12-17, kept for M4): when a Sonnet task fails
review twice (two "changes needed" verdicts on the same pull request for problems in the
work itself, not for merges or small doc fixes), the Opus builder rebuilds or finishes it.
A Sonnet reviewer still reviews it, and the orchestrator reviews it too.
The owner can also send any single task to Opus directly (as with #64).

**Cloud-session notes:** `gh pr` and GraphQL do not work; use the REST API (`gh api
repos/jodonnell-me/SimpleSim/pulls …`, merge with `-X PUT …/pulls/N/merge -f
merge_method=squash -f sha=<head sha>`). A branch that conflicts with `main` gets no CI
run: merge `origin/main` first. Git tags cannot be pushed from a cloud session: the owner
makes milestone tags on the GitHub Releases page.

## The loop
1. **Issue.** Opus writes a GitHub issue: what, why, acceptance tests, files likely touched,
   who builds it (Sonnet builder, Opus builder for accuracy work, Haiku scribe for docs), and
   this fixed checklist (most review rounds in 0.9.2 were about these):
   - values shown and typed in the project's display units (internal mm, N, MPa);
   - results from before a change are marked out of date, never shown as current;
   - Simple / Advanced mode as `docs/UI.md` says; Simple mode stays uncluttered;
   - 2D (plane stress, plane strain, axisymmetric) too, where the feature applies;
   - every user action is an undoable Command, also reachable from MCP and the CLI;
   - a screenshot of every changed screen in `docs/screenshots/` through a `SIMPLESIM_*` hook;
   - a file-format change bumps `format_version`, with a migration and an old-file test.
2. **Build.** The builder works on a branch (`feat/…`), writes code and tests, runs
   `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, opens a pull request.
3. **CI.** GitHub Actions runs the same checks on Windows and Linux, plus benchmarks and
   GUI screenshot comparisons as they come online.
4. **Review.** A Sonnet reviewer reads the diff and the issue; asks for changes or approves.
   The orchestrator also reviews solver, data-model and file-format changes. Docs-only and
   very small pull requests get only the orchestrator's quick check.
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
