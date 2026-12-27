# Open questions

Decisions still to make. Claude adds to this list; the owner answers.

1. **NAFEMS targets.** LE5 σxx = −108 MPa and LE3 ux = 0.185 m appear in several vendor
   manuals (Abaqus Benchmarks Manual, Ansys Verification Manual, Altair OptiStruct
   verification, ESRD guide) — seen only in search summaries so far; section numbers are
   unverified until someone reads the manuals. Answered in part 2026-12-17: both are tracked, not gated. Still open:
   LE5 point A location across the section and mid-surface vs outer sizes; whether LE3
   has an 18° polar hole (those manual sites are blocked in cloud sessions).
2. ~~**FieldCraft comparison details.**~~ Answered 2026-12-17: nightly, pinned commit,
   time to reach 1 % / 5 % error, Tet10, cantilever + LE10 + bracket.step.
3. ~~**Built-in material list.**~~ Answered 2026-12-18: about 30 materials (metals, plastics,
   3D printing), each with a public source (handbooks, makers' datasheets; not MatWeb).
4. ~~**Icons.**~~ Answered 2026-12-17: Phosphor icons (MIT).
5. ~~**Example tour scripts.**~~ Answered 2026-12-19 (see 11): Claude writes the tour and help
   texts in plain English; the owner reviews them in the program after the 0.8.0 release.
6. ~~**Gmsh version.**~~ Answered 2026-12-17: pin 4.13.1.
7. ~~**2D section workflow.**~~ Answered 2026-12-18 (mock-up `docs/ui/m4-2d-section-mockup.png`):
   a plane through the part or a flat face; the user always picks the axis for
   axisymmetric (X/Y/Z through the origin, round face or straight edge); the far half is
   dropped automatically and a shape that crosses the axis is refused; results flat plus
   "Spin into 3D" (Off / Full 360° / ¾ cut-away); Tri3 draft / Tri6 high quality (draft and high-quality triangles); M4 ships
   as 0.4.0; no new dependency.
8. ~~**Study manager, Compare and automatic re-run (M5).**~~ Answered 2026-12-18 (mock-ups
   `docs/ui/m5-study-manager-mockup.png`, `m5-compare-mockup.png`, `m5-auto-rerun-mockup.png`):
   2D and 3D studies share one study manager; **only the Material cell** links or copies
   between a 2D and a 3D study (Geometry, Mesh, Fixtures and Loads only between studies of
   the same kind, 3D with 3D or 2D with 2D); Compare shows 2–4 studies side by side with
   one shared colour scale, linked cameras and the probe read at the same point in every
   pane, 2D and 3D together, **no difference plot**; automatic re-run is **on by default**,
   switched in the Run ▾ menu (personal setting); M5 ships as 0.5.0; no new dependency.
9. ~~**Full static feature set (M6).**~~ Answered 2026-12-18 (mock-ups
   `docs/ui/m6-fixtures-loads-mockup.png`, `m6-mesh-controls-mockup.png`,
   `m6-results-mockup.png`):
   - **Parts without enough fixtures:** Run still stops by default and says what is missing.
     A study setting "Parts without enough fixtures" offers **Soft springs** or **Inertia
     relief**, **off by default**. When one is on, every run says so in the status strip
     and the Results tab (accuracy trade-off: the result depends on an assumption, not on
     real supports).
   - **Orthotropic materials:** the direction is set per study in its Material cell, **both
     ways**: along the part's X, Y or Z (direction 1 = grain or print path, plus "layers
     stacked in Z" for 3D printing) by default, or from a picked straight edge or flat face.
   - **Bearing load:** the classic cosine shape over the half of the hole facing the force.
     **Remote load:** rigid connection by default.
   - **Release:** all of M6 ships as **0.6.0**.
   Decided by Claude (recorded here; the owner may change them):
   - Mesh controls live in the **Mesh editor** (not the work tree). Simple mode shows the
     element choice and the overall size slider; local sizes (faces or edges, ball, box) show
     in Advanced mode only. Mesh controls are listed under the Mesh row of the work tree.
   - **Hinge** holds a round face so it can only turn about its own axis (no slide along the
     axis; the mock-up's "free to slide" tick box is not built). **Elastic support** acts
     straight into the face (normal stiffness), typed per area or as a total for the faces.
   - Shear/moment diagrams, path graphs, picked points, iso/clip and the hot-spot list are
     **views of the results**: not saved in the project and not undo steps (like the
     section view). The CLI and MCP server can ask for the same numbers.
   - Hot-spot list: 5 places by default (up to 20), at least 5 % of the part size apart.
   - Remote load also offers a **Flexible** connection as an option.
   - No new dependency.
10. ~~**AI assistant (M7).**~~ Answered 2026-12-19:
   - **Connection:** a small helper ("bridge") program shipped with SimpleSim. The user adds
     one line to the AI program's settings (Claude Desktop, Claude Code) that starts the
     bridge; the bridge talks to the open SimpleSim window through a private local pipe. No
     network port (CLAUDE.md rule 7). The Agent tab shows the line to copy.
   - **What the AI may do:** suggest only. Every change shows as a pending suggestion with a
     ghost preview; nothing changes until the user clicks Apply (or Apply all) or Reject. The
     AI must also **ask before it starts a run** (a pending "Run study" suggestion). Reading
     the model and the latest results needs no approval.
   - **Ask AI about this** (right-click on an item, result plot, warning or hot spot): the item and its
     details go into a "Questions for the AI" list in the Agent tab that the connected AI can
     read, **and** a ready-made question is copied to the clipboard.
   - **3D view (added 2026-12-19):** the AI can **ask for a picture** of the current 3D view
     (read-only). The AI **cannot move the view**: it never turns the camera or changes the
     plot, section, deformed shape or iso/clip. Only the user moves the view (owner decision).
   - **Suggestions:** each shows a one-line summary, Claude's reason and a ghost preview;
     **Apply** / **Reject** / **Apply all**. Apply is one normal undo step. The log lists
     applied and rejected suggestions, with Undo. New suggestions: a badge on the Agent tab
     and a small toast; nothing pops open. The questions list shows read / not read.
   - **Release:** one release, **0.7.0**. The Agent tab shows in Simple and Advanced mode,
     with a short "How to connect Claude" panel when nothing is connected. No new dependency. No built-in chat is planned (owner decision 2026-12-20; earlier it was kept for after 1.0).
   - **Clipboard (asked 2026-12-19):** the Copy buttons did nothing because the window library
     was built without its clipboard part. Owner decision: turn on the window library's clipboard
     (adds arboard, clipboard-win and smithay-clipboard; MIT / Apache-2.0 / BSL-1.0 licences).
11. ~~**Examples and help (M8).**~~ Answered 2026-12-19:
   - **Examples** open **ready to run** (material, fixtures, loads and mesh set); press Run.
   - **Guided tours** are **show and tell**: a small box points at one button at a time with a
     short text; Next / Back / Close. A tour never waits for the user to do the step.
   - **Start page** shows **every time** SimpleSim starts without a file (no switch to turn it
     off); the Home button opens it too.
   - **Help pages** open **inside SimpleSim** (a help window with the pages and a search box).
   - **Tooltips** on every button, plain English, ending with "F1: learn more" where a help page
     exists (F1 opens it). A Settings switch turns tooltips off.
   - **Simple mode** hides the advanced supports and loads (hinge, prescribed movement, elastic
     support, torque, bearing, remote load) and the advanced plots (principal stresses, Tresca,
     strain, mesh quality). It keeps diagrams, iso/clip, Compare, local mesh sizes and 2D studies.
     Items already in a project always show, whatever the mode.
   - **Words:** Claude writes the tour and help texts; the owner reviews them in the program.
   - **Release:** one release, **0.8.0**. No new dependency.
12. ~~**Release 1.0 (M9).**~~ Answered 2026-12-19:
   - **Polish for 1.0:** (a) menus and hover texts: the Plot ▾ menu offers only plots that fit
     the study (no 2D-only plots in a 3D study and the reverse); the older hover texts in the
     set-up editors, Measure, Compare, the Materials tab, the Diagram window and the Results tab
     buttons move to the tooltip table with "F1: learn more"; the "Studies" heading is no longer
     clipped. (b) Result extras: the hot-spot list can also show the most negative values; iso
     lines in 2D studies; the solve check also checks moment balance. (c) 3D view details: max/min
     pins hide when the section cuts their point away; mesh lines on the section cut face;
     Wireframe + section draws the cap; the flat 2D view draws the symmetry axis.
     **Waits until after 1.0:** checking the "to be checked" book citations (the books cannot be
     read here; no mark is removed unless someone reads the source), and the other known
     follow-ups in `docs/STATUS.md`.
   - **Performance:** goal "everyday models faster" (up to about 500 000 unknowns), best effort,
     no fixed number. Measure first, then speed up the slow parts **on one core**, results
     unchanged (proven by the benchmarks and the scoreboard). **No multi-core changes** for 1.0
     (meshing, building the equations and stress recovery stay on one core; the solve already
     uses all cores). **No change for very big models** (memory use as it is; no approximate
     solver).
     - **Curved-element smoothing (asked 2026-12-20):** Gmsh smooths only the bad curved
       (Tet10/Tri6) elements (`Mesh.HighOrderOptimize` 1, was 2). Meshing a 475 000-unknown
       bracket goes from about 41 s to 4.6 s. The mesh changes, so results move a little (33
       of 198 PR-level benchmark numbers, up to 0.8 %), all inside their bands. Owner
       condition: the full nightly run must pass every band.
   - **Portable Windows zip:** the program, the command-line tool, the AI bridge, the examples
     with a sample part, the Gmsh library with its licence, README, LICENSE, CHANGELOG, a short
     "Read me first.txt", the release notes, **the Gmsh source code inside the zip** (and still
     attached to the release), `THIRD-PARTY-LICENSES.txt` and an **update script** (all of this already in the 0.9.0 zip).
   - **Update script in the zip:** it **asks each time** which build to download: the newest
     release or the rolling latest build. It asks before replacing and never runs by itself (the
     program itself never goes online, rule 7). The owner's own `Update SimpleSim.cmd` in
     `c:\dev\SimpleSim` stays.
   - **Settings, own materials and recovery copies** stay in the user folder
     (`%APPDATA%\SimpleSim`), as now.
   - **Autosave / crash recovery "verified"** = automated tests on Linux and Windows (CI) plus a
     written hand-check list the owner can follow. Cases: a never-saved project and a saved one
     (the user's own .ssim file is never written over); "Don't restore" removes the copy, a
     normal close removes it, a project with no changes leaves no copy. (Forced close while
     editing or during a run was not chosen as a required case; the automated tests still leave a
     copy behind the way a crash does, to test the restore offer.)
   - **Version text:** an **About SimpleSim** entry in the Help window (version, build date,
     licence GPL-2.0-or-later, Gmsh version and licence, where the source code is, the
     third-party licences list) **and** the version in the title bar ("SimpleSim 0.9.0 – project
     name"; it always shows the current version).
   - **Third-party licences:** a list made automatically from the project's library list (a
     small script, no new program dependency), shipped as `THIRD-PARTY-LICENSES.txt`; the About
     window shows it.
   - **README and release notes:** README rewritten for users first (what SimpleSim does,
     download, first steps, accuracy, the AI bridge, licence), developer notes lower down; plain
     English release notes (for 0.9.0 now; the 1.0.0 notes wait for the owner) with what SimpleSim does, what is not in yet (the ROADMAP sections "After 0.9.0" and "Later")
     and known limits.
   - **Release:** a **0.9.0 test release** first (all the work above), the owner tries it. Then
     **stop**: the owner expects many things to work on after 0.9.0, so 1.0.0 is **not**
     prepared now (owner message 2026-12-19). The owner's list of fixes after trying 0.9.0 comes
     first; 1.0.0 follows when the owner says so.

13. ~~**0.9.2 details.**~~ Answered 2026-12-20 in a six-round question session: all seven items
    in 0.9.2; real PDF with krilla; details in `docs/UI.md`, "0.9.2 — owner decisions
    2026-12-20".
14. ~~**0.9.3 details.**~~ Answered 2026-12-21 in a six-round question session: adaptive meshing
    and split lines both in 0.9.3; details in `docs/UI.md`, "0.9.3 — owner decisions
    2026-12-21".
15. ~~**0.9.4 details.**~~ Answered 2026-12-22 in an eight-round question session: assemblies,
    joints and connectors; details in `docs/UI.md`, "0.9.4 — owner decisions 2026-12-22".
16. ~~**0.9.5 details.**~~ Answered 2026-12-23 in a three-round question session: fine models
    (submodelling); details in `docs/UI.md`, "0.9.5 — owner decisions 2026-12-23".
17. ~~**0.9.6 details.**~~ Answered 2026-12-23 in a four-round question session: shells and beams;
    details in `docs/UI.md`, "0.9.6 — owner decisions 2026-12-23".
18. **Features of the next 0.9.x release.** The owner wants one more 0.9.x release before 1.0
    (2026-12-26) and has not chosen its features. No work on it starts before that.
