# Status

_Last updated: 2026-12-23_

Short on purpose: read this first. Per-PR detail with the exact public API names of earlier
work is in [STATUS-HISTORY.md](STATUS-HISTORY.md) (search it by name when you need it).

## Now

**0.9.3 — better meshes, loads on part of a face: done** (version 0.9.3), ready for
the owner to try. Owner decisions 2026-12-21 in `docs/UI.md` ("0.9.3 —
owner decisions 2026-12-21"). GitHub milestone "0.9.3": issues #326–#334. Two PRs:
`feat/0.9.3-engine` (#335), then `feat/0.9.3-screens` (#336). No git release tags until 1.0.

What 0.9.3 added (where to look):
- File format 9 (split lines and points, adaptive settings, the design switch and the
  unreliable-row mark).
- Split lines: core `split`, mesh `split` / `split_points`; app `editors/split_line.rs`,
  `split_point.rs`, `splits.rs`; CLI and MCP `simplesim-mcp` `splits.rs`, `splits_tools.rs`.
- Adaptive meshing: core `adaptive`, solver `adaptive/`; app `editors/mesh_adaptive.rs`,
  `convergence/` (graph, table, marks); report `convergence.rs`.
- Coordinate systems in the 2D editors (`editors/plane_axes.rs`), component plots in the Plot
  menu and the report; error estimate steadier (#329).
- Benchmarks: `docs/BENCHMARKS.md` sections 10 and 13. With adaptive meshing off and nothing
  split, stresses and displacements are unchanged.

The owner confirmed Claude's four 0.9.3 choices (Convergence group in Advanced mode only, sharp-corner
mark on all stress and strain plots, no "refine here" hint for adaptive results, split lines in mm on
the command line and MCP) on 2026-12-22.

## Next

**0.9.4 — assemblies: being built.** Owner decisions 2026-12-22 in `docs/UI.md` ("0.9.4 — owner
decisions 2026-12-22"). GitHub milestone "0.9.4". Two PRs: `feat/0.9.4-engine`, then
`feat/0.9.4-screens`.
- #337 done (engine branch): file format 10, assembly data and commands (`docs/DATA_MODEL.md`,
  "Assemblies").
- #338 done (engine branch): `simplesim_mesh::bodies` (`read_bodies`, `new_bodies`,
  `replace_file`), moved parts and single bodies in every reader of a CAD file
  (`import::open_part_file`), `Placement::put_face_on`. No screens yet.
- #339 done (engine branch): `simplesim_mesh::joints` (`find_joints`, `with_joints`,
  `apply_with_joints`, which keep joints up to date in the same undo step). Every front end
  must apply its commands through the last two; **the window, CLI and MCP do not yet**, that
  comes with the screens pull request; `assembly::run_problems` stops a run for loose
  parts, overlaps and joints that are out of date.
- #340 done (engine branch): solver `assembly`, `ties` (two meshes tied by calculation),
  `assembly_report`; core `assembly_results` (all numbers and notes for the screens, in
  `RunResults::assembly`); mesh `assembly` (one mesh through parts that touch).
- #341 to #343 done (engine branch): solver `rigid`, `patches`, `connectors`.
- Places in results (`HotSpot`, `RefineHint.faces`, `SharpCorner.part_edges`) are a part and the
  part's own face or edge. MCP tools that take face or edge numbers refuse a study with several
  parts until they have a `part` argument (#349).
- #344 done (engine branch): adaptive meshing with several parts; refusals in
  `assembly::run_problems` and `design_run::run_design`.
- #345 done (engine branch): `docs/BENCHMARKS.md` section 14; the bracket example is solved in a
  CLI test (#68).
- Next: the screens branch.

**0.9.6 — shells and beams: started** on `feat/0.9.6-engine`, on top of the 0.9.4 engine branch, at the
same time as 0.9.5. Owner decisions 2026-12-23 in `docs/UI.md` ("0.9.6 — owner decisions 2026-12-23").
GitHub milestone "0.9.6". File format 12 (0.9.5 uses 11). No pull request before 0.9.4 is in `main`.
- #361 done (engine branch): solver `beam` (stiffness, uniform line load and end forces of a straight
  beam with shear; axes and signs in its module comment). Not used by a study yet (#365). Channels and
  angles need more than it has.
- #362 done (engine branch): core `shell`, `beams`, `cross_section`; file format 12;
  `docs/DATA_MODEL.md` "Shells and beams". `migrate_v10_to_v11` is a placeholder for the 0.9.5 one.
  Studies with a shell or frame are refused (`assembly::not_run_yet`) until #363 to #366.
- #363 built (engine branch), in review: `simplesim_mesh` reads solids, surfaces and lines of a CAD file
  (`read_cad`), measures sheets (`pick_shell`), meshes shells and frames (`mesh_study`); `FeMesh.shells`
  and `FeMesh.beams`.
- #364 first part done (engine branch): solver `shell`. LE3 is within 0.1 % and LE5 within 2.8 % on the
  fine mesh (bands 1 % and 3 %). At most 90°/4 per six-node element on curved sheets; thin cones need 8 or
  more in 90°; three-node elements are not fit for thin curved sheets.
- #365 first part done (engine branch): solver `section_values` (work values out once per section and
  material: up to 0.15 s each), `Beam::general`, `held_warping_stress`, `inside_corner_factor`.
- Being built: shells and beams in a study run (second parts of #364 and #365).
- Plan for the solver: a shell or beam node gets a second "turning" node at the same point, whose three
  unknowns are its rotations. Ordering, constraints and assembly then stay as they are, with three
  unknowns per node, and studies of solids do not change. Checks that use positions or movements
  (size, free motion, balance) must leave the turning nodes out or treat them as rotations.

## Open points (small follow-ups)
- Assemblies: CLI and MCP print the notes, but not yet the forces per joint and connector. The
  sources of the tied joints, the pin and bolt formulas and some bolt sizes are marked "to be
  checked".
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
| 2026-12-23 | Owner (0.9.6): the corner peak in inside corners of beam sections counts in the highest stress and the factor of safety, for a rounding as large as the wall; warnings about stress higher than shown appear in Simple mode too when more than about 10 % is missing. |
| 2026-12-23 | Owner (0.9.6): the extra stress of twisted open beam sections at a held end (held warping) is not calculated in 0.9.6; the results warn with the beam's name and an estimated number. |
| 2026-12-23 | Owner (0.9.6 question session): shells and beams both in 0.9.6; shells from picked faces and surface files, thickness measured and changeable; beams drawn or from CAD lines, basic sections with typed sizes; beams with shells and shells with solids, not beams with solids; warn below about 10 times, stop below about 3 times, both to be checked against solids; stress plot opens with the higher of both sides; shells start at high quality; bolts, adaptive meshing and design study work with shells. Details: docs/UI.md "0.9.6 — owner decisions 2026-12-23". |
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
