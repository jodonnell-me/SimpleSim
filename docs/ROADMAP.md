# Roadmap to version 1.0

> **Draft for owner review.** Usable first, simplest things first. Every milestone ends
> in a build the owner can use. Most early work is porting FEASolver code onto the new
> data model and commands.

## Estimates (AI working hours)
Time agents spend actively building, including review and CI. Calendar time depends on
the owner's Claude Pro usage limits (likely one to three weeks in total).

| M0 | M1 | M2 | M3 | M4 | M5 | M6 | M7 | M8 | M9 | Total |
|---|---|---|---|---|---|---|---|---|---|---|
| 1–2 h | 3–6 h | 2–4 h | 2–5 h | 3–5 h | 2–4 h | 3–6 h | 2–4 h | 2–3 h | 1–3 h | ~21–42 h |

## M0 — Foundations
- [x] Repository, licence, CI (Windows + Linux), "latest build" download, agent setup
- [x] Data model types (`simplesim-core`), with units (mm, N, MPa) and Z-up, including
      the 2D study settings (used from M4)
- [x] Commands + unlimited undo/redo
- [x] `.ssim` save/open (format version 1), crash-safe writes
- [x] Headless command line: open a project, run commands

## M1 — First usable build
Final window layout (adjustable later), only the M1 buttons active.
- [x] Open a STEP/IGES part (Gmsh), see it in the viewport, orbit/pan/zoom
- [x] Pick faces; fixed fixture, force, pressure
- [x] Pick a material from a starter list
- [x] Automatic mesh: Tet4 draft (default), Tet10 high quality option
- [x] Run in the background with progress and Cancel
- [x] Plots: von Mises, displacement, factor of safety; deformed shape; legend; probe
- [x] Save/open project
- [x] Resizable right and bottom panels; light/dark

## M2 — Everyday tools
- [x] Section view, max/min markers, display styles, symbols on/off
- [x] Space-bar view cube; S-key shortcut box with pinned tools
- [x] Measure tool
- [x] Face groups; Ctrl-click and Alt-click selection
- [x] Roller fixture (built in M3), gravity load
- [x] Full material library (metals, plastics, 3D printing) and user materials

## M3 — Trust (accuracy and speed proof)
- [x] Benchmark suite: analytical, NAFEMS LE1/LE10/LE5/LE3, MacNeal–Harder, Cook's membrane
- [x] Automatic scoreboard (`docs/SCOREBOARD.md`), nightly full run
- [x] FieldCraft speed/accuracy comparison
- [x] Solve checks: force balance, residual, free-moving part detection

## M4 — 2D and axisymmetric
- [x] New study types: plane stress (with thickness), plane strain, axisymmetric
- [x] 2D shape from the part: cut with a plane, or use a flat face; axis check for
      axisymmetric
- [x] 2D mesh (Gmsh triangles): Tri3 draft, Tri6 high quality
- [x] Edge picking and edge groups; fixed, roller, force and pressure on edges; gravity
      on the whole section
- [x] Results: 2D plots; hoop stress for axisymmetric; option to spin the result into 3D
- [x] Benchmarks: NAFEMS LE1 (plane stress), Lamé thick cylinder (axisymmetric and plane
      strain), Kirsch plate with hole (plane stress)
- [x] Every later milestone builds its loads, supports and results for 3D and 2D together
      where they apply (torque, bearing, hinge and remote load are 3D only) — rule in force
      from M4; 0.4.0 already applies it to the stress checks, export and mesh quality

## M5 — Studies
Done in 0.5.0 (owner decisions 2026-12-18: one manager for 2D and 3D, only Material links
between them; Compare without a difference plot; automatic re-run on by default).
- [x] Study manager (Ansys-style cells), link by drag, copy by Ctrl+drag
- [x] Compare studies side by side
- [x] Automatic re-run after changes (when the last run took ≤10 s)

## M6 — Full static feature set
Done in 0.6.0 (owner decisions 2026-12-18: soft springs / inertia relief off by default;
orthotropic direction from part axes or a picked edge or face; cosine bearing load; rigid
remote load by default; all of M6 in one release).
- [x] Fixtures: hinge, prescribed displacement, elastic support
- [x] Loads: torque, bearing, remote load/mass
- [x] Mesh controls (size slider, local faces, sphere/box), mesh quality plot (mesh
      quality plot built early, 0.4.0)
- [x] Strain, reactions, shear/moment diagrams, iso/clip, hot-spot list
- [x] Export VTU (ParaView), CSV, PNG (built early, 0.4.0)
- [x] STEP re-import keeping fixtures and loads (built early, 0.4.0)
- [x] Principal stresses (P1, P2, P3) and Tresca (max shear) plots; factor of safety by
      max shear, Mohr-Coulomb or max normal stress for brittle materials (owner decision
      2026-12-18; built early, 0.4.0)
- [x] Results along a path (graph) and a list of values at picked points; deformation
      animation; soft springs / inertia relief for parts without full fixtures;
      orthotropic materials (wood, 3D printing) (owner decision 2026-12-18; deformation
      animation built early, 0.4.0)

## M7 — AI assistant
Done in 0.7.0 (owner decisions 2026-12-19: a bridge program and a private local pipe, no
network port; the AI reads freely and every change, runs too, waits for Apply; the AI can see
but not move the 3D view; Ask AI about this queues the item and copies a question).
- [x] MCP server in the app: read the model, suggest changes (Apply / Reject)
- [x] Agent tab: status, suggestions, log with undo; "Ask AI about this"
- [x] Headless MCP with full access (for automated testing) (built early, 0.4.0)

## M8 — Examples and help
Done in 0.8.0 (owner decisions 2026-12-19: examples ready to run; show-and-tell tours; Start
page at every start; help inside SimpleSim; tooltips with F1; Simple mode hides advanced
supports, loads and plots; a real line support first so NAFEMS LE10 matches the test).
- [x] Eight examples: bracket, plate with hole, shaft in torsion, pressure tube,
      two-study compare, NAFEMS LE10, 2D plate with a hole (plane stress),
      axisymmetric pressure vessel
- [x] Start page, guided tours, tooltips, offline help pages
- [x] Simple / Advanced mode
- [x] Supports on 3D edges (line support), stress-component and displacement X/Y/Z plots
      (added in M8)

## M9 — Release 1.0
The first part shipped as the 0.9.0 test release (owner decisions 2026-12-19, open question 12:
polish chosen by the owner, speed on one core, recovery tests plus a hand-check list, a fuller
zip with an update script, About window). The v1.0 tag waits until the owner has tried 0.9.0.
- [x] Polish pass, performance pass
- [x] Autosave and crash recovery verified (built early in 0.4.0; verified in 0.9.0)
- [x] Portable Windows zip (0.9.0)
- [ ] Tagged v1.0 (after the 0.9.x releases; owner decision)

## After 0.9.0: releases 0.9.1 to 0.9.6
Owner decisions 2026-12-20: no built-in AI chat (the MCP assistant from M7 stays); the old
"Ideas" list joins the plan; work goes simplest first, in the releases below. Size: S =
small, M = medium, L = large, XL = very large. Each release ends in a build the owner can use.

### 0.9.1 — Fixes from trying 0.9.0 (done, version 0.9.1)
The owner's fix list only (owner decisions 2026-12-20; details in `docs/UI.md`, "0.9.1 — owner
decisions 2026-12-20"; GitHub milestone "0.9.1"):
- [x] 1. [S] Top row shows the file name only
- [x] 2. [M] Work tree: always the overlay, fold arrow, icons, double-click and single-click flash
- [x] 3. [S] 3D view: triad beside the work tree, ◀ ▶ plot buttons under the colour scale
- [x] 4. [M] View cube: names printed on the faces, click zooms to fit, smooth view changes
- [x] 5. [M] Study manager: foldable, coloured link arrows
- [x] 6. [M] Results tab: fixed top four plots, folding groups
- [x] 7. [S] Materials tab: alternating category backgrounds
- [x] 8. [S] S box: Recent commands, keys shown
- [x] 9. [L] Keys and mouse: one binding table, a Settings tab, profiles

### 0.9.2 — Extra loads and fixtures, design study and report (done, version 0.9.2)
Moved here from 0.9.1 (owner decision 2026-12-20). Details decided by the owner on 2026-12-20
(`docs/UI.md`, "0.9.2 — owner decisions 2026-12-20"): all seven items in 0.9.2; GitHub
milestone "0.9.2".
- [x] 1. [S] Load by equation: pressure and force per area; x, y, z, r (global or a local
      system); formula box with a colour preview on the faces
- [x] 2. [S] Centrifugal load: rpm; axis from a round face/edge or global X/Y/Z; angular
      acceleration in Advanced mode; the load in Simple mode
- [x] 3. [S] Local coordinate systems: 3 points, face + edge or typed; used by loads, fixtures
      and results; work tree folder and triad; Advanced mode
- [x] 4. [M] Cylindrical fixture: radial / round the axis / along the axis, each free, fixed or
      a given movement; axis from the round face; Advanced mode
- [x] 5. [M] Error estimate plot: Zienkiewicz–Zhu, % plot plus an overall %, "refine here" hint
      with a one-click local mesh control; plot Advanced, hint in both modes when over 10 %
- [x] 6. [M] Design study: one load/fixture value, material or mesh size; from/to/steps or a
      list; table, graph and Compare view; runs one by one; only the table is saved
- [x] 7. [M] PDF report: new library krilla (MIT OR Apache-2.0, owner OK 2026-12-20); title
      page with optional logo; set-up, mesh, chosen results, checks, design study, notes

### 0.9.3 — Better meshes, loads on part of a face (done, version 0.9.3)
Details decided by the owner on 2026-12-21 (`docs/UI.md`, "0.9.3 — owner decisions
2026-12-21"); GitHub milestone "0.9.3".
- [x] 1. [M] Adaptive meshing with a convergence graph (uses the 0.9.2 error estimate): 3D and
      2D; target error, pass and size limits; sharp corners found, marked and left out
- [x] 2. [M] Split lines: a load or fixture on part of a face (plane cut, circle, line between
      two points, offset from an edge; a point on a 2D edge)
- [x] 3. [S] Small open points: error estimate on coarse meshes, local systems in the 2D
      editors, component plots in the Plot menu and the PDF report

### 0.9.4 — Assemblies (done, version 0.9.4)
Details decided by the owner on 2026-12-22 (`docs/UI.md`, "0.9.4 — owner decisions
2026-12-22"); GitHub milestone "0.9.4". 3D studies only.
- [x] 1. [L] Several parts in one study: tick list on import, move a part, own material per part;
      joints found automatically (bonded, sliding, not joined), shared or tied mesh
- [x] 2. [L] Connectors: rigid links, springs, pins, bolts (in this order)
- [x] 3. [M] Adaptive meshing for assemblies

### 0.9.5 — Submodelling (done, version 0.9.5)
Details decided by the owner on 2026-12-23 (`docs/UI.md`, "0.9.5 — owner decisions
2026-12-23"); GitHub milestone "0.9.5". 3D studies with one part only.
- [x] 1. [L] Submodelling (a fine model of one area, driven by a coarse run)

### 0.9.6 — Shells and beams (done, version 0.9.6)
Details decided by the owner on 2026-12-23 (`docs/UI.md`, "0.9.6 — owner decisions
2026-12-23"); GitHub milestone "0.9.6". 3D studies only.
- [x] 1. [XL] Shells: from picked faces or a surface CAD file, thickness per face, sheet joints, stress
      at top, middle and bottom; NAFEMS LE3 and LE5 become gated with shells
- [x] 2. [L] Beams: drawn or from CAD lines, basic cross-sections, hinges, force and moment graphs
- [x] 3. [L] Beams with shells, and shells with solids, in one study
- [x] 4. [L] Bolts and pins in sheets, adaptive meshing on shells, design study of thicknesses and sizes

### After 0.9.6
One more 0.9.x release comes next, not 1.0 (owner, 2026-12-26). The owner has not decided its features yet: ask
before any work on it starts.

### Later (no release yet)
Left out of 0.9.6 by the owner (2026-12-23): automatic middle surface, beam from a long solid, standard
steel profiles, typed section values, beams joined to solids, beam diagrams in the 3D view, table of
beams ·
Held warping of twisted open beam sections in the calculation (0.9.6 only warns; owner, 2026-12-23) ·
Fine models: a more detailed CAD file for the area, assemblies, 2D studies, a sphere as the area, a
section in the PDF report (left out of 0.9.5 by the owner, 2026-12-23) ·
Welds as a connector · assemblies in 2D studies, with split lines and in design studies (left out of
0.9.4 by the owner, 2026-12-22) ·
Frequency (natural vibration modes) · buckling (uses the frequency eigenvalue solver) ·
thermal, then thermal stress (NAFEMS LE11) · nonlinear and contact · CFD (fluid flow).
