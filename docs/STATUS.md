# Status

_Last updated: 2026-12-27_

Short on purpose: read this first. Per-PR detail with the exact public API names of earlier
work is in [STATUS-HISTORY.md](STATUS-HISTORY.md) (search it by name when you need it).

## Now

**0.9.6 — shells and beams: done** (version 0.9.6), ready for the owner to try. Two PRs: engine
`feat/0.9.6-engine` (#380), then screens `feat/0.9.6-screens` (#382). Owner decisions
2026-12-23 and 2026-12-24 in `docs/UI.md` ("0.9.6 — owner decisions 2026-12-23"). GitHub milestone "0.9.6",
issues #361 to #374. File format 12. Then two corrections: notes for five known errors of shells (#383), and
sheet walls in two blocks or longer than their block (#384, results change).

What 0.9.6 added (where to look):
- #361 done: solver `beam` (axes and signs in its module comment).
- #362 done: core `shell`, `beams`, `cross_section`; file format 12; `docs/DATA_MODEL.md` "Shells and
  beams"; the search for joints of sheets and beams (mesh `sheet_joints`). Raise `SHEET_SEARCH` in core
  `assembly` when that search finds other joints than before.
- #363 done: mesh `read_cad`, `pick_shell`, `mesh_study`; `FeMesh.shells` and `FeMesh.beams`.
- #364, #365 done: solver `thin`, results in `RunResults::thin` (core `thin_results`). NAFEMS LE3 and LE5 are
  gated as shells (limits 1 % and 3 %).
- Pressure on a sheet acts on its real side and counts in the stress (`thin/sides.rs`, `thin/push.rs`). Parts
  joined edge to edge count as one closed shape.
- #366 done: joints between sheets, beams and solids (`thin/joints.rs`, `thin/hats.rs`).
- #367 done: limits 10 and 3 (`thin/limits.rs`, `docs/BENCHMARKS.md` section 19).
- #368 done: bolts and pins in sheets. #369 done: adaptive meshing on shells (section 18). #370 done: design
  studies of sheet thickness and beam sizes.
- #371 to #374 done (screens branch): editors, result screens (`results/thin_draw.rs`, `beam_graphs.rs`,
  `layout/results_thin.rs`), report, command line and MCP, two examples with tours, help.

Known limits of 0.9.6 (measured in `docs/BENCHMARKS.md`):
- Bracket shapes on a solid block with a foot thicker than the upright, or below 90°, move too far: about 10 %
  (accepted by the owner), 14 % to 47 % for thicker feet and sharper angles (owner: "Just show a note").
- Adaptive meshing of solids can stop just above the target: #381, later (owner).
- A channel pushed along its web, as beams, moves far too much where held warping matters; a warning is shown.
- One part with two sheet thicknesses at a corner moves up to 40 % too much. From about 10 % on a note gives the
  estimate, within 7 points of the solids.
- Two parts, a thin round wall with a thick lid that goes beyond it: 9 % to 15 % too much. A note from about 10 % on.
- A sheet wall that goes less than 1.5 thicknesses into a solid moves up to 27 % too much. A note from about 10 % on. With
  draft elements a wall in a solid can also move up to 17 % too little, without a note.
- Where a buried sheet leaves its solid through a face on which it has no edge or joint (round or slanting walls, a block below the middle of a
  wall, a pocket, a hole), nothing holds it on that line. The hold of the foot beside the solid stands for it, by chance about right: −20 % to +22 %
  against solids (BENCHMARKS section 19, elements of 8 and 5 mm). Without that a quarter-round wall is +27 % to +40 % off. The right thing is a hold
  along the line where the sheet crosses the face, which needs a new kind of joint.
- The same wall drawn as several faces, split near where it leaves the block, moves up to 43 % too much (that is a slanting wall with 5 mm elements; with 8 mm: a flat wall longer than its
  block +29 % at 1 thickness and +6 % at 2, a quarter circle +24 % to +33 %, a slanting wall +16 % to +31 %; as one face −17 % to +11 %). The face with the
  upright end stops before the block ends, so the search finds no joint there. As before the correction.
- A rib in a corner that goes 1.5 thicknesses or more into both sides moves 23 % to 29 % less than the solid (elements of 8 and 5 mm; draft 26 % to
  39 %), one held on three sides 30 % to 39 % less (draft 32 % to 49 %), without a note. At the surface and 1 thickness deep it is within 9 %. As before this
  correction; the cause is not known yet.
- At the surface (0 deep) a wall whose middle is 0.5 or 2 mm outside the side of its block moves 40 % to 76 % less than the solid, half a thickness
  deep 12 % to 38 % less; a quarter-round wall that goes on beyond its block 18 % to 30 % less at the surface.
- A wall whose sheet is divided by a line exactly at the surface of the solid is not joined there.
- The note on sheets in a solid (`thin/sunk.rs`) is silent where another edge of the sheet is held below the surface (an edge
  with a step 14 % to 31 %, a rib in a corner up to 38 %), for S-shaped walls (14 % to 21 %), and for a wall over two blocks
  with 25 mm elements (21 % to 24 %). One tested U shape has an early note (10 % said, 7.8 % real; accepted by the
  owner, 2026-12-26).
- A sheet wall that leans by more than 30° against a solid moves 9 % to 37 % too much also if it ends at the surface, without a note.
- Large elements at a T of shells make it too stiff. From about 10 % on there is a note (some cases of 10 % to
  14 % have none). With two parts and very large elements it often warns although the movement is right by chance.
- Shells with small elements at a T that is held only at the end of its plate move 16 % to 24 % more than a solid,
  without a note of their own.
- Shells with a U shape or ribs that stand on a solid move 17 % to 27 % more than one solid when pushed down, without a
  note. The cause is not known yet.
- Draft shell elements at a fold show up to half too little stress; a note tells it with an estimate. Where a sheet is
  held they show too little too (15 % with the automatic mesh in two tests), without a note.
- Not tried yet: CAD files from other programs, and the window with a real mouse. Windows is tested by CI.

To keep in mind: a shell or beam node has a second "turning" node at the same point, whose three unknowns are its
rotations (module comment of `thin`). Studies of solids do not change.

**0.9.5 — submodelling: done** (version 0.9.5), ready for the owner to try. Owner decisions 2026-12-23
in `docs/UI.md` ("0.9.5 — owner decisions 2026-12-23"). GitHub milestone "0.9.5". File format
11 (0.9.6, built at the same time, uses 12). Two PRs: engine `feat/0.9.5-engine` (#377),
then screens `feat/0.9.5-screens` (#378).
- #352 done: solver `submodel` (the cut moves as the full run moved it; Tet4 and Tet10).
- #353 done: core `fine_model` (data, commands, suggested boxes, `fine_model_inputs_hash`).
- #354 done: mesh `fine` (`mesh_fine_area`).
- #355 done: solver `run_fine_study` is the one entry point (runs the full study first when
  needed, at high quality when it is set to draft); `fine_loads`, `cut_check`, `fine_sharp`;
  core `fine_piece`, `fine_results`.
- #356 done: `docs/BENCHMARKS.md` section 15.
- #357, #358 done: window screens (`simplesim-app/src/fine/`, `SIMPLESIM_FINE` pictures).
- #359 done: `simplesim-cli fine`, MCP `fine_tools` and `fine_report`.
- #360 done: example `examples/plate-fine-model.*` (tested in
  `simplesim-cli/tests/example_fine.rs`), tour, help, release notes, version 0.9.5.

**0.9.4 — assemblies: done** (version 0.9.4), ready for the owner to try. Owner decisions
2026-12-22 in `docs/UI.md` ("0.9.4 — owner decisions 2026-12-22"). GitHub milestone "0.9.4":
issues #337–#350. Two PRs: `feat/0.9.4-engine` (#351), then `feat/0.9.4-screens` (#375). No git
release tags until 1.0.

What 0.9.4 added (where to look):
- #337 done: file format 10, assembly data and commands (`docs/DATA_MODEL.md`,
  "Assemblies").
- #338 done: `simplesim_mesh::bodies` (`read_bodies`, `new_bodies`,
  `replace_file`), moved parts and single bodies in every reader of a CAD file
  (`import::open_part_file`), `Placement::put_face_on`.
- #339 done: `simplesim_mesh::joints` (`find_joints`, `with_joints`,
  `apply_with_joints`, which keep joints up to date in the same undo step). Every front end
  keeps joints up to date (window `joint_search`, CLI and MCP `assembly_tools::refresh_joints`);
  `assembly::run_problems` stops a run for loose
  parts, overlaps and joints that are out of date.
- #346 done: import tick list, Parts folder, hide / see-through / show only,
  exploded view, Move part editor, material per part, replace-assembly window, loose-part
  selection (`SIMPLESIM_PARTS` screenshots, `docs/screenshots/0.9.4-parts-*.png`). The joint
  search after an edit runs on a worker (`joint_search`) and joins the edit's undo step.
  CLI and MCP are #349. Joint and connector editors (#347): `editors/joint.rs`,
  `editors/connector.rs`, `status_assembly.rs`, round-edge picking in `view3d/round_edges.rs`,
  equal holes in core `bolt_holes`. Assembly results (#348):
  `results/shown_parts.rs`, `layout/results_assembly.rs`, `simplesim-report/src/assembly.rs`.
  CLI and MCP (#349): `simplesim-mcp/src/assembly_tools.rs` (tools, also the CLI script
  steps), `assembly_report.rs`, core `assembly_edit.rs` (rules shared with the app).
  Example and help (#350): `examples/bolted-bracket.*` (script in
  `simplesim-cli/examples/scripts/`, STEP made by `tests/make_example_step.rs`), tour, help
  pages `parts`, `joints`, `connectors`, pictures `docs/screenshots/0.9.4-*.png`.
- #340 done: solver `assembly`, `ties` (two meshes tied by calculation),
  `assembly_report`; core `assembly_results` (all numbers and notes for the screens, in
  `RunResults::assembly`); mesh `assembly` (one mesh through parts that touch).
- #341 to #343 done: solver `rigid`, `patches`, `connectors`.
- Places in results (`HotSpot`, `RefineHint.faces`, `SharpCorner.part_edges`) are a part and the
  part's own face or edge. MCP tools that take face or edge numbers need a `part` argument in a study
  with several parts (#349).
- #344 done: adaptive meshing with several parts; refusals in
  `assembly::run_problems` and `design_run::run_design`.
- #345 done: `docs/BENCHMARKS.md` section 14; the bracket example is solved in a
  CLI test (#68).

Fixed after the first 0.9.4 build (#379): the factor of safety of assemblies whose parts have
different yield strengths (`RunResults::check_strengths`, `FieldSampler`).

## Next

The owner tries 0.9.4 to 0.9.6 (the rolling "latest" build). Notes for five of the known limits of
0.9.6 are merged (#383; solver `thin/coarse_tees.rs`, `sheet_corners.rs`, `sunk.rs`, `draft_folds.rs`), and so is the fix of
sheet walls in two blocks or longer than their block (#384; solver `thin/joints.rs`, mesh `sheet_joints`). Next is one more 0.9.x release, not
1.0 (owner, 2026-12-26). Its features are not decided: ask the owner first (`docs/ROADMAP.md`).

## Open points (small follow-ups)
- Fine models: the first "cut too near" inputs gave a false alarm (5.07 % against 5 % on a
  right answer; the benchmark now uses inputs with a clear margin); no time is saved on
  small parts (one larger block: 25 s and 1 GB against 58 s and 8.3 GB, `docs/BENCHMARKS.md`
  section 15); a passed cut check is no proof (452 runs: 3 of
  128 bad results missed, 93 of 324 good ones flagged); the test helper `box_mesh` can fold an
  element at high distortion. Two cut faces on one side of the box get the same name in the
  command line's list ("low Y side" twice). The `cut-warning` pictures' box fails at 5.01 %
  against 5 %, so another computer's mesh can make it pass.
- Assemblies: Measure reads one part at a time (no distance between parts). The sources of the
  tied joints and some bolt sizes are marked "to be checked". How a hole gives way round a bolt
  or pin in a normal steel part is not compared with a reference.
- Local systems: hot spots and kept points do not know them; the component plot's max/min pins
  show plain numbers.
- Cylindrical fixture: where two non-square conditions of different fixtures meet at one node,
  each fixture's own reaction is approximate (the total is exact).
- Error estimate (examined in 0.9.3, #329, numbers in `docs/BENCHMARKS.md` section 10): on the
  app's own meshes it is now within 5 % of the true error on the known-answer cases. Still
  open: a very coarse regular mesh of a strongly curved part reads high (1.7× at 48
  elements), because one quadratic cannot follow the turning stress; a part one element thick
  falls back to averaging and under-estimates.
- Adaptive meshing: load borders, borders between two sliding faces, and corners on the axis of
  an axisymmetric shape are not looked at as sharp corners (an edge whose CAD shape cannot be
  read is not either: the mesh then has a note); the errors of earlier passes are
  not worked out again after a sharp corner is found.
- A split line or point suggested by an AI program is worked out on the window thread (12 to
  31 ms on the bracket example). Gmsh has one lock, so the window can stop until the mesh is
  done if a run is meshing at that moment (read from the code, not seen).
- Design study: no work-tree folder; graph for number values only.
- PDF report: the CLI/MCP report has pictures only when the `simplesim` program is next to it;
  2D studies get result pictures only.
- Book references still marked "to be checked" (Timoshenko & Goodier §32/§33, Roark Table
  13.5, ZZ 1992 tables, others in `docs/BENCHMARKS.md`).
- The quick-access search bar is still disabled ("coming later").
- Parallel agents on one cloud machine: the shared build folder can give false "missing field"
  errors from another worktree; touch `crates/*/src/lib.rs` and rebuild. Do not delete build
  files while another agent builds.

## Blockers
None.

## Decisions log
| Date | Decision |
|---|---|
| 2026-12-27 | Owner (0.9.6): merge the fix of sheet walls in two blocks or longer than their block (#384), although results change and a few shapes get 4 to 7 points less exact (a wall over a hole, a plate on a block). |
| 2026-12-26 | Owner: the release after 0.9.6 is one more 0.9.x, not 1.0. Its features are not chosen yet. |
| 2026-12-26 | Owner (0.9.6): show a note for five known errors of shells (#383); no result changes. One early note on a U shape (10 % said, 7.8 % real) is accepted. |
| 2026-12-25 | Owner (0.9.6): bracket shapes on a solid block that move 14 % to 47 % too much (thick foot, sharp angle): show a note, do not stop the run. |
| 2026-12-24 | Owner (0.9.6): pressure on a curved sheet acts on the drawn surface, also when that is the middle of the wall (stress about 8 % too high for a tube of 10 times its wall with pressure inside, 4 % at 20). Replaced later the same day: the pressure acts on the real side of the sheet (`docs/UI.md`). |
| 2026-12-23 | Owner (0.9.6): loose lines in a CAD file do not change the mesh of a solid; the automatic mesh becomes finer at held edges of thin curved sheets; small tabs and stubs below 3 times get one note and do not stop the run. |
| 2026-12-23 | Owner (0.9.6): the corner peak in inside corners of beam sections counts in the highest stress and the factor of safety, for a rounding as large as the wall; warnings about stress higher than shown appear in Simple mode too when more than about 10 % is missing. |
| 2026-12-23 | Owner (0.9.6): the extra stress of twisted open beam sections at a held end (held warping) is not calculated in 0.9.6; the results warn with the beam's name and an estimated number. |
| 2026-12-23 | Owner (0.9.6 question session): shells and beams both in 0.9.6; shells from picked faces and surface files, thickness measured and changeable; beams drawn or from CAD lines, basic sections with typed sizes; beams with shells and shells with solids, not beams with solids; warn below about 10 times, stop below about 3 times, both to be checked against solids; stress plot opens with the higher of both sides; shells start at high quality; bolts, adaptive meshing and design study work with shells. Details: docs/UI.md "0.9.6 — owner decisions 2026-12-23". |
| 2026-12-23 | Owner (0.9.5 question session): a fine model is a box inside its full study, from a hot spot, picked faces or by hand; loads and fixtures copied and locked; cut check warns above 5 % (Advanced can change it) and never hides results; a draft full run is run again at high quality first, for the fine model only (changed the same day after a test showed 58 % error); the cut check uses the difference that 95 % of a cut face stays within, as a share of the highest stress away from sharp corners and fixture edges; out of date = marked, Run does both; results in the see-through part, small table and side by side; 3D with one part only, same CAD shape. Details: docs/UI.md "0.9.5 — owner decisions 2026-12-23". |
| 2026-12-22 | Owner (0.9.4 question session): bonded parts, then rigid links, springs, pins and bolts (welds later); shared mesh where faces touch, tied meshes otherwise with a note; joints found automatically, bonded / sliding / not joined; gap limit 0.01 mm or 0.01 % of the assembly size; larger overlap or a loose part stops the run; joint edges and areas near bolts and pins marked not reliable; 3D only; adaptive meshing works with assemblies, split lines and design studies do not yet. Details: docs/UI.md "0.9.4 — owner decisions 2026-12-22". |
| 2026-12-21 | Owner (0.9.3 question session): adaptive meshing and split lines both in 0.9.3; target = overall estimated error 5 %, limits 5 passes and 300 000 nodes, error at the highest stress shown too; sharp corners are marked and left out of the target with a message; high-quality elements by default; re-importing a changed CAD file removes all splits. Details: docs/UI.md "0.9.3 — owner decisions 2026-12-21". |
| 2026-12-20 | Owner (0.9.2 question session): all seven items in 0.9.2; real PDF with the new library krilla; details in docs/UI.md "0.9.2 — owner decisions 2026-12-20". Owner (after 0.9.2 used most of the plan's usage): leaner team rules — Opus builders only for accuracy work, at most two builders at once, reviews scaled to risk, a fixed checklist in every issue (docs/WORKFLOW.md). |
| 2026-12-20 | Owner (0.9.1 question session): 0.9.1 = the owner's fix list from trying 0.9.0 only (top row, work tree, 3D view, view cube, study manager, Results tab, Materials tab, S box, keys and mouse with profiles); load by equation, centrifugal load, local coordinate systems, cylindrical fixtures and the error estimate move to 0.9.2. No release tags until 1.0. Details: docs/UI.md "0.9.1 — owner decisions 2026-12-20". |
| 2026-12-20 | Owner: no built-in AI chat (the MCP assistant stays). After 0.9.0: 0.9.1 = the owner's 0.9.0 fix list first, then load by equation, centrifugal load, local coordinate systems, cylindrical fixtures, error estimate plot; 0.9.2 = design study, PDF report; 0.9.3 = adaptive meshing, split lines; 0.9.4 = multibody (bonded) + connectors; 0.9.5 = submodelling; 0.9.6 = shells and beams; then stop and ask the owner. Later: frequency, buckling, thermal, nonlinear and contact, CFD. Details: docs/ROADMAP.md. |
| 2026-12-18 | Owner (M4): 2D shape from a plane through the part or a flat face; axisymmetric axis always picked by the user, far half dropped automatically (with a note when the part is not symmetric); results flat plus Spin into 3D (Off / Full 360° / ¾ cut-away), Show thickness for plane stress; Tri3 draft / Tri6 high quality; M4 ships as 0.4.0; new agent team (Opus builder, Sonnet builders, Haiku scribe, Sonnet reviewers). Roadmap: M6 gains principal stresses / brittle safety factors, path graphs, animation, soft springs, orthotropic materials; other SolidWorks gaps on an Ideas list; assemblies, connectors and thermal stress stay after 1.0. Early start of M6/M7/M9 items in parallel with M4. |
| 2026-12-18 | Owner (M2): M2 releases as 0.3.1 (after 0.3.0; version numbers only go up). Face picking in editors works like SolidWorks: a click adds a face, clicking a picked face removes it (Ctrl-click the same); outside editors a click selects one face. |
| 2026-12-18 | Owner (M2): ~30 built-in materials (metals, plastics, 3D printing) with a public source per material, not MatWeb; section view = one plane normal to X/Y/Z with slider and flip; max/min = two labelled pins (hot-spot list stays M6); measure tool = everything in docs/UI.md; gravity = −Z 1 g default, ±X/±Y/±Z or opposite a picked face normal, multiple of g; display style, symbols on/off and max/min pins on/off are personal app settings; S-key pins are a personal setting; citations marked "to be checked" stay as they are. |
| 2026-12-17 | Owner (M3): the ~1 M speed row is the bracket at 0.88 M unknowns (9.1 GB, fits 16 GB); the LE10 medium goes back to 480 k; the scoreboard notes that a 1 M thick plate does not fit 16 GB yet. Lower-precision or iterative solving goes to the M9 performance pass. |
| 2026-12-17 | Owner: a task that fails review twice moves to an Opus agent (docs/WORKFLOW.md). The solver memory fix #64 goes to Opus directly. Owner (M3): fix solver memory in M3 so the ~1 M-unknown speed model fits (#64); the automatic-mesh guard stays at ~36 k nodes with a plain-English note when it keeps the mesh coarser than thin walls need (#59). |
| 2026-12-17 | Owner (M3): MacNeal–Harder curved beam in-plane is gated against the closed-form curved-beam value 0.08856 (SimpleSim and two hand calculations agree to 0.05 %); the remembered paper value 0.08734 is recorded as unverified. Straight-bar twist uses Saint-Venant theory (0.0341) instead of the unverified paper value 0.03208. The default mesh must resolve thin walls (2–3 elements through the thickness), accepting slower runs on thin parts (#59). |
| 2026-12-17 | M3 (Claude): force balance = size of (applied + reactions) divided by the largest of the applied size, the reactions size and the sum of nodal force sizes (so a pure torque or a movement-only study is judged fairly); OK below 0.1 %. Solver residual OK below 1e-6. Free-motion rank limit 1e-6 on singular values (a borderline case falls to the after-solve check instead of blocking a run). |
| 2026-12-17 | M3 (Claude): a result within 1e-6 relative error counts as exact and is exempt from "error must fall" (bands unchanged). |
| 2026-12-17 | Owner (M3): "error must fall" stays strict while the error is above the fine-mesh band; once the earlier error is inside the band (1 % displacement / 3 % stress), a rise of up to a quarter of the band (0.25 / 0.75 percentage points) to the next size is allowed. Point stresses below ~1 % move ±0.3 % with the mesh. Bands unchanged. The cantilever stress is gated again (PR #54). |
| 2026-12-17 | Owner (M3): FieldCraft (MIT/Apache) runs in the nightly CI only, from a pinned commit, never shipped. Comparison = time to reach 1 % and 5 % error, Tet10, on the cantilever, NAFEMS LE10 and bracket.step (bracket reference from a very fine mesh), 4–5 mesh sizes each. |
| 2026-12-17 | Owner (M3): NAFEMS LE5 and LE3 (thin-shell tests) are built as solid models and shown on the scoreboard as "tracked", not gated, until shell elements exist. Unconfirmed details (LE5 point A side, mid-surface sizes; LE3 18° hole) go on the case sheets made in #44. |
| 2026-12-17 | Owner (M3): solve checks show as one status-strip line ("Checks: all OK"), details on hover. |
| 2026-12-17 | Owner (M3): version numbers follow milestones — M3 releases as 0.3.0; M2 becomes 0.2.0 when done. |
| 2026-12-17 | M3 (Claude): the nightly workflow commits the regenerated `docs/SCOREBOARD.md` to `main` as github-actions[bot] (generated file only — the one exception to "never commit straight to main", noted in docs/BENCHMARKS.md). No new Rust dependencies for M3. |
| 2026-12-17 | Owner: keep the draft mesh (Tet4) as the default, with its "Draft mesh – approximate" warning and "Re-run at high quality" button (on bracket.step draft peak stress is ~108 MPa vs ~205 MPa high quality). |
| 2026-12-17 | Owner: the results legend stays at the bottom right of the 3D view (docs/UI.md updated). |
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
