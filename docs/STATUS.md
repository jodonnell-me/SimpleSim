# Status

_Last updated: 2026-12-18_

## Now
**M4 — 2D and axisymmetric is in progress** (will ship as 0.4.0; owner decision 2026-12-18).
GitHub milestone "M4 2D and axisymmetric": issues #103–#112. Order: core data model (#104)
→ section cut and 2D mesh (#105) and 2D solver (#106) in parallel → CLI (#107), 2D study
panel (#109), edge picking (#110) → benchmarks (#108), 2D results and spin (#111) →
release (#112).

Owner decisions for M4 (2026-12-18): plane through the part or flat face; axis always
picked by the user; far half dropped automatically, crossing shapes refused; results flat
plus "Spin into 3D" (Off / Full 360° / ¾ cut-away); Tri3 draft / Tri6 high quality (draft and high-quality triangles); no new
dependency. New agent team: see `docs/WORKFLOW.md`.

The owner still makes the git tag `v0.3.1` on the GitHub Releases page if missing.

## Done
- M4: the automatic 2D mesh resolves small holes and narrow parts (#136). Root cause: Gmsh's curvature setting (12 per full circle) only sized the elements *along* a curved edge; the elements next to it were the plain size (shape diagonal / 25), so the stress falling away from a Ø4 hole spread over one element (Kirsch 10.2 %, LE1 5.01 % on Tri6). New module `simplesim_mesh::section_size` (pure geometry on the edges' polylines): curved edges get spots of size TAU·ρ/(3·curvature) (local radius of curvature ρ; 36 per circle at the default 12; 0 turns it off) as Gmsh `Ball` fields growing by 0.3 of the distance to the plain size (`Min` field as the background size); the plain size is capped at the narrowest width / 2.5 (two edges that do not touch, straight across within ~80°, material midway, so slot gaps and chamfer corners do not count); guard at 18 000 triangles (about 36 000 Tri6 nodes, the 3D node limit) scales every size together and adds `COARSE_NOTE_2D` to `FeMesh.notes`. Only `MeshSize::Auto`; a typed size is used as before. Gmsh wrapper gains `field_add`, `field_set_number(s)`, `field_set_as_background`. 3D path unchanged. Default-mesh results (Tri6): Kirsch 1.17 %, LE1 1.53 %, Lamé axisymmetric 0.05 %, Lamé plane strain 0.34 %. Tests: unit (width, slot, chamfer, arc and ellipse spots, guard) and Gmsh (Ø4 hole in an 80 mm plate: every element within 1 mm of the hole ≤ π·4/12; 100 × 4 strip ≥ 3 elements across; 2000 × 1 strip gets the note).
- M4: new 2D study and the 2D shape panel (#109). New study ▾ in the toolbar (`Action::NewStudy3d` / `NewStudyPlaneStress` / `NewStudyPlaneStrain` / `NewStudyAxisymmetric`). `editors/section.rs`: `SectionPanel` (modes `New(StudyType)` / `Edit`, plane X/Y/Z/Through axis/Kept, position, flip, flat face, axis World/Picked/Waiting, thickness in display units) → `request()` → `ShapeRequest` → `compute()` (`suggest_axes` + `section_shape` on a background thread, `ShapeFeed`) → `commands()` (`NewStudy2d`, or `UpdateSection` + `SetStudyDimension` as one group). The panel replaces the right tabs (`right_panel.rs`); `SectionState` lives in `app.section`; `section::frame` runs before `editors::frame` and takes the panel's face / `MeasureClick` events (straight-edge axis picks reuse the Measure overlay and `simplesim_mesh::topology`). `view3d/section2d.rs` draws the face-on shape and the cut preview with egui's painter through the camera (`ViewState::flat` turns orbit off; `face_on`, `apply_fit`, `pick_edges` ready for #110). Work tree row "2D shape" (`status::shape_row`, double-click → `section::open_edit`). Screenshot hook `SIMPLESIM_SECTION2D=stress|strain|axisym[,panel]` (`screenshot2d.rs`; `screenshot::draw_overlay` paints any egui content over a picture). Screenshots in `docs/screenshots/2d-shape-*.png`.
- M4: 2D results, hoop stress and spin into 3D (#111). The app's Run calls `run::solve_study` (3D: `run_study` + `mesh_part`; 2D: `run_study_2d` + `mesh_section`), also used by `simplesim --screenshot --run`; mesher notes show as for 3D. 2D results are drawn flat: `view3d/surface2d.rs` (`plane_surface`: Tri3 as is, Tri6 split in four through the mid nodes, mesh edges = element edges; `boundary_segments`: unshared element edges, inside on the left) used by `ResultsSurface::new` when `mesh.is_2d()` (two-sided lighting, no culling, so one triangle per piece). Camera face-on (`ViewState::request_view` → `Camera::look_along`, applied after the part-change reset; flat: back = n, up = v). New plots `HoopStress`, `RadialStress`, `AxialStress` (axisymmetric) and `StressU`, `StressV` (plane) from `section_components()`, `Plot::applies_to(dimension)`, `Action::Plot2d`. `results/spin.rs`: Rodrigues rotation about (origin, v), `R u = cos θ u − sin θ n`; nodes, displacements (R d) and stress (σ' = R σ Rᵀ) turned; 72 steps per turn, only boundary nodes copied round; closed outward surface (swept boundary + both cut faces for the ¾ cut-away, which leaves out 270°–360°, the +u, +n quarter); slab = ± t/2 along n with side walls. The first drawn nodes are the 2D nodes (max/min pins unchanged); `Shaped::source` maps drawn → 2D node for the probe. `results/plane2d.rs`: `Shape { Solid, Flat, Spun, Slab }`, `shaped_view`, camera per shape, Results tab note. Heads-up `layout/spin_button.rs` (Spin into 3D menu for axisymmetric, Show thickness toggle for plane stress; session view settings in `ResultsPanel`, not saved). Mesh quality per node includes Tri6 mid nodes; spun/slab views draw it per node. Hooks `SIMPLESIM_SPIN=full|wedge`, `SIMPLESIM_THICKNESS=1`, `SIMPLESIM_PLOT=hoop|radial|axial|stress-u|stress-v`. Tests: spun node count and radii (1e-12), closed outward surface with the exact polygon volume (1e-9), cut-away quarter left out, turned tensor keeps von Mises and hoop (1e-12) and principal stresses, radial displacement stays radial, slab volume, probe on the spun view returns the 2D node value (synthetic and Gmsh tube), Gmsh runs of a plate with a hole (plane stress, slab) and a tube (hoop within 5 % of Lamé as a sanity check, not a benchmark). Pictures `docs/screenshots/2d-*.png`. Not done: the axis is not drawn in the flat view; a section view of a spun result cuts it without a coloured cut face.
- Re-import follow-ups: switched-off fixtures and loads are no longer listed as "needs faces" (matches the app's checks before a run); doc comment of `unknown_edges` restored.
- M4: CLI runs 2D studies (#107). Script step `{"step": "new_study_2d", name, dimension, part, section_name?, source?, axes?, axis?}` (new module `simplesim-cli/src/two_d.rs`): `axis` is `"x"|"y"|"z"|{"face": N}|{"edge": N}`; no `source` with an axis uses `plane_from_axis`; no `axes` uses `suggest_axes`; edges come from `section_shape`, then one `Command::NewStudy2d` (one undo step; mesher notes are printed as `Note:`). Edge targets and edge groups work through the normal `add_fixture` / `add_load` / `add_edge_group` commands (`{"type": "edges", "section": S, "edges": [..]}`). `simplesim-cli section <file> <name or id>` lists edges; `info` lists sections, edges and edge groups; `solve` calls `run_study_2d` for 2D studies and prints the maximum hoop stress (axisymmetric). Examples `tube_setup.json` (+ `tube.step`) and `plate_setup.json` (+ `plate_with_hole.step`). Note: the default mesh is Tri3 (draft), so the examples set Tri6 with `set_mesh_settings`. Tests (`tests/two_d.rs`): tube hoop stress vs Lamé within 2 % (Tri6), plate example, `section`, undo is one step, plain-English errors for a bad axis, a shape crossing the axis and an edge not in the section.
- Re-import a changed STEP file (#121, M6 item built early). `Command::ReplacePartGeometry { part, step, faces, sections }` (one undo step); matching in the new module `simplesim_core::reimport` (`match_faces`: fingerprint, then same kind + nearest centre within 10 % of the part size, areas within ×2, normals/axes within 1°, radii within ×1.25; `plan` → `ReimportReport` with plain-English `lines()`). Lost faces are dropped from face groups and targets; an item with no faces left is kept and listed by the new `Project::warnings()` ("needs faces"; the project stays valid and saveable, the solver refuses an empty target). Flat-face sections follow their face or become a cutting plane at its old place; `sections` takes new edges with the `UpdateSection` rules; `simplesim_mesh::reimport_sections` (new module `simplesim-mesh/src/reimport.rs`) computes them with `section_shape` (#105) at `reimport::section_source_after` and pre-checks them with `reimport::check_section_edges`, leaving out (with a plain reason in the report) a section whose cut fails or whose new shape lacks an edge in use. App: right-click the Part row → "Replace with a newer STEP file…" → report dialog with Replace / Cancel; ⚠ and "needs faces" hover text in the work tree. CLI: `simplesim-cli reimport <file.ssim> [--part P] <new.step>`; `info` lists "Needs attention before running". Gmsh tests on `Solid` plates (hole moved 5 mm, hole removed, identical file, undo). No file-format change.
- M6: export results (#118). `simplesim_core::export`: `write_vtu` (ASCII VTU, Tet4 = VTK 10, Tet10 = VTK 24 in the same node order as `TET_EDGES`; point data "Displacement (mm)", "Displacement magnitude (mm)", "Stress (MPa)" (6 components), "Von Mises stress (MPa)", "Factor of safety" when the material has a yield strength; where the stress is zero the factor of safety has no limit; VTU files show it as 1e300, CSV files say "no limit"), `write_csv` (one row per node, display units in the column titles), `png_bytes` (PNG written by hand with uncompressed deflate blocks: no new dependency; `png` and `image` are in Cargo.lock only through egui). Numbers use `{:e}`, so they read back as the same f64 (tested). App: Export button in the quick-access row (not a File menu: there is none yet), greyed without results; PNG is the 3D view area cut out of an egui window capture at on-screen size (a chosen size is not done). CLI: `simplesim-cli export`. Tri3 (VTK 5) / Tri6 (VTK 22) are written for 2D meshes. Not yet opened in ParaView (cloud session): the VTU follows the VTK XML file format 1.0 from memory, to be checked.
- M7 (started early, #116): headless MCP server `simplesim-cli mcp` (crate `simplesim-mcp`): JSON-RPC 2.0 over stdin/stdout, tools `project_new/open/save/info`, `import_part`, `apply_command` (any core Command as JSON), `undo`, `redo`, typed helpers `add_fixture`, `add_load`, `set_material`, `set_mesh` (units converted at the edge), `run_study`, `results_summary`. One tool call = one undo step; results are kept in memory and refused when the study changed since the run. The CAD kernel's own messages are moved to stderr (`simplesim_mesh::reserve_stdout`) so stdout holds replies only. Tests: in-process JSON-RPC session (cantilever from STEP to results, undo, units, errors, never a panic) and the real binary (every stdout line is JSON; max von Mises equals `simplesim-cli solve`). Protocol version string and the Claude Desktop / Code set-up steps in `docs/MCP.md` are marked "to be checked" (the MCP specification could not be read from the cloud session). The 2D `results_summary` (hoop stress) waits for M4.
- M4: cut the 2D shape from the part and mesh it (#105). New module `simplesim_mesh::section`: `section_shape(part, source, axes, axis) -> SectionShape { frame, area, edges, outline, positions, triangles }` (plane: solid ∩ large square on the plane; flat face: a copy of the face; axisymmetric: every piece cut at the axis, near side kept, far side dropped; `CROSSES_AXIS` only when nothing is left on the near side or the axis is not in the plane; the far side is mirrored across the axis (`occ_mirror`) and compared with the near side, and a difference over 1e-6 of the area adds `NOT_SYMMETRIC_NOTE` to `SectionShape.notes` and `FeMesh.notes`). Edge ids 1, 2, … sorted by rounded midpoint then length (independent of Gmsh tags); fingerprint `kind|l=|m=|e=;` rounded to 1e-6 of the part diagonal (`fit::edge_fingerprint`); ellipse and spline lengths by Richardson-extrapolated polylines (OpenCASCADE's curve length is ~1e-4 off for those). `mesh_section(part, section, settings, control) -> FeMesh`: Tri3 / Tri6 (mid nodes on the CAD curves), auto size = `auto_size` of the shape's diagonal, CCW in (u, v), `edge_segs` with the same ids, axisymmetric nodes within 1e-9 of the size snapped to r = 0, Cancel between steps. Helpers `suggest_axes(part, source, axis)` and `plane_from_axis(axis)`. Gmsh wrapper gains `occ_boolean_entities` (any dimension, keep inputs), `occ_remove`, `occ_copy`, `occ_mirror`, `occ_add_polygon_surface`. Gmsh tests: plate with hole (5 edges, exact area 1e-9, Tri6 area 1e-4, mid nodes on the circle 1e-9·R, stable ids), tube one wall / two walls, axis not in the plane refused, point-symmetric parallelogram and off-centre bar keep the near half with the note, round bar and tube without a note, slanted ellipse cut, plane lying on a face, `edge_segs` cover the boundary once.
- M6: deformation animation and mesh quality plot (#119). Animate heads-up button (`view3d/animation.rs`: phase = time mod 1 s, scale factor = ½(1 − cos 2π·phase), so rest → full → rest; `ViewState::drawn_scale()` is the one place that decides the scale drawn; a new run stops it; view setting only, off at start, not saved). Screenshot hooks `SIMPLESIM_ANIMATE_PHASE=0..1` and `SIMPLESIM_PLOT=von-mises|displacement|safety|mesh-quality`. Mesh quality: `simplesim_mesh::quality` (aspect ratio R/(3r) tets, R/(2r) triangles; scaled Jacobian = min/max of the Jacobian determinant at the nodes of Tet10 / Tri6, 1 for any straight element; the formulas are standard but not checked against a reference: "to be checked"). Plot "Mesh quality (aspect ratio)" is in the Plot list, not in the arrow-key cycle until ticked; per-element flat colours on the surface and on the section cut face (`ResultsView.element_values`); probe and max/min pins use the worst element at each node; colour bar 1 to the worst value, top at "≥ 10"; flat or broken elements are drawn as 10⁶ and read "flat or broken". The Results tab says "N elements worse than 10:1". The scaled Jacobian is computed but not shown yet. Pictures in `docs/screenshots/`.
- M4: 2D solver (#106). `solve` handles a 2D `FeMesh` (`plane` set) with `SolveInput.dimension` (plane stress × thickness, plane strain per 1 mm, axisymmetric × 2πr) and `SolveInput.edge_groups`; `run_study_2d(project, study, mesh_section, control)` with `mesh_section: FnOnce(&Part, &Section, &MeshSettings, &RunControl) -> Result<FeMesh, String>` (sets `mesh.plane` from `PlaneFrame::for_section`; `run_study` refuses a 2D study with `RunError::WrongMesher`, new `RunError::NoSection`); `RunResults.dimension` is the study's. Element maths in `element2d.rs` (D matrices, Tri3/Tri6 isoparametric stiffness: Tri3 1-point plane / 3-point axisymmetric, Tri6 6-point Dunavant; nodal stress, body load) and `loads2d.rs` (edge force / normal force / pressure by 3-point Gauss, edge normals, segment orientation); `solve2d.rs` keeps 3 unknowns per node with the out-of-plane one fixed, so numbering, assembly, Cholesky and reactions are shared with 3D (`solve_linear`, `reactions` split out of `solve`). Fixed / roller (local normal on curved edges) / prescribed displacement on edges; free-part check with 2D rigid modes (plane 3, axisymmetric 1: "slide along the axis"); axis nodes get u_r = 0 automatically (owned by no fixture); axisymmetric totals and force balance are axial; stress written as the world tensor via `PlaneFrame::stress_to_world`. Tests: patch tests (distorted, curved Tri6, all kinds) to 1e-10, rigid modes, axisymmetric expansion (exact values derived), σzz = ν(σxx+σyy) to 1e-12, cantilever 0.23 % (limit 1 %), Lamé axisymmetric and plane-strain quarter ring (bore u ≤ 0.002 %, hoop ≤ 0.13 %), load totals to 1e-10, solid cylinder on the axis exact, free-motion messages, refusals, `run_study_2d` pipeline. Book section numbers are marked "to be checked".
- M9: autosave and crash recovery (#117). `recovery.rs`: a recovery copy of a project with unsaved changes is written to `<settings folder>/recovery/<name>-<hash>.ssim` every 2 minutes and after a run (crash-safe write, never the user's file); a clean close, a save or "Don't save" removes it; on start each copy gets Restore / Discard / Later (a damaged copy gets a plain-English reason and Discard). A restored project has no file name and counts as changed (`Document::from_recovered`). The status bar says "Autosaved N minutes ago" (relative, not hh:mm: the standard library has no local time and no new dependency is allowed). Two SimpleSim windows open at once would see each other's copies as crashed. No file-format change.
- M6 (built early, #120): principal stresses, Tresca and brittle factor-of-safety criteria. New module `simplesim_core::stress`: `principal_stresses(&[f64; 6]) -> [f64; 3]` (P1 ≥ P2 ≥ P3, cyclic Jacobi, accurate for repeated values), `tresca`, `max_shear`, `Strengths`, `FosCriterion { VonMises (default), Tresca, MohrCoulomb, MaxNormal }` with `check` (plain-English `MissingStrength`), `factor_of_safety(_from)`. Formulas cite Shigley's 10th ed. ch. 5 (section numbers to be checked). `RunResults` gains `ultimate_strength`, `compressive_strength`, `strengths()`, `principal_stresses()`, `tresca()`, `factor_of_safety_by(criterion)`; the inputs hash sees all three strengths. `Material.compressive_strength: Option<f64>` (positive; `validate` refuses ≤ 0) → `FORMAT_VERSION` 3 with `migrate_v2_to_v3` (adds `null`); tests: hand-written v2 file, frozen `format_v2_sample.ssim`, round trip. Built-in grey cast iron gets 752 MPa (Shigley's Table A-24, to be checked); no other built-in has one. App: plots P1 / P2 / P3 / Tresca (Plot ▾ and ticks, not ticked by default), Safety criterion choice in the Results tab (display only, not saved), legend title names the criterion and widens to fit, material editor field (old library files still load). CLI `solve --criterion …` prints P1, P3, Tresca and the chosen FoS. Screenshot hooks `SIMPLESIM_PLOT`, `SIMPLESIM_FOS`. Pictures (Kirsch plate, steel and a grey cast iron demo): `docs/screenshots/stress-criteria-*.png`.
- M4: 2D study data model, section edges, file format v2 (#104). `SectionEdge { id, kind: EdgeKind (line | arc | other), length, start, end, midpoint, fingerprint }` and `Section.edges: Arc<Vec<SectionEdge>>`, passed in `AddSection` / `UpdateSection` (core never calls Gmsh). `FORMAT_VERSION` = 2; migration v1 → v2 adds `"edges": []` to every section (hand-written v1 test file with a section, a 2D study and an edge group). `Command::NewStudy2d { name, dimension, part, section_name, source, axes, axis, edges }` makes the section and the study with new cells in one undo step; refused for Solid3d. `UpdateSection` re-maps edges in fixtures, loads, mesh controls and edge groups by fingerprint and refuses, naming them, when an edge is lost; an empty edge list means "not known". Axisymmetric convention (`axes.v` along the axis, `axes.u` radial, axis in the section plane, kept half r ≥ 0) written in DATA_MODEL and checked by `validate`, plus: edges exist on the section (when known), a 2D target is on the study's section, 2D force vectors lie in the plane, axisymmetric gravity is along the axis. `simplesim_core::run`: `PlaneFrame { origin, u, v }` (`for_section`, `to_local`, `to_world`, `normal`, `stress_to_world`, `stress_to_section`), `tri_area`, `FeMesh` gains `tris`, `tri_mid`, `edge_segs`, `plane` (Tri3/Tri6 names, 2 equations per node, CCW check), `RunResults.dimension`, `section_components()`, `hoop_stress()`. The study inputs hash sees section edges; edge groups are resolved to their edges. The solver still makes 3D results (`dimension: Solid3d`) until #106.
- Roadmap: M6 gains principal stresses, Tresca and brittle-material safety factors, path graphs, animation, soft springs and orthotropic materials; other SolidWorks gaps are on an Ideas list; assemblies, connectors and thermal stress stay after 1.0 (owner decisions 2026-12-18).
- M4: decisions recorded (open question 7 answered, mock-up `docs/ui/m4-2d-section-mockup.png`, `docs/UI.md` 2D studies); new agent team (Opus builder, Sonnet builders, Haiku scribe, Sonnet reviewers) in `docs/WORKFLOW.md`, `CLAUDE.md` and `.claude/agents/` — #103.
- M2: `simplesim --screenshot --run` draws the colour legend (same code as the window, painted by egui and composited) at true size; `SIMPLESIM_DEFORMED=1` shows the deformed shape with its "Shown N× larger" label. The drawing tests skip without a GPU, the hook parsing is unit-tested — #85 / PR #91.
- M2: Materials tab (#78): the list is grouped (Metals / Plastics / 3D printing / My materials) and searched across all groups. "New material" and "Copy and edit" (on any built-in) open an editor in the tab with OK / Cancel; Edit and Delete work on My materials. My materials is a personal library file in the SimpleSim settings folder (shared by all projects); assigning still copies a material into the project through AddMaterial / SetStudyMaterial, one undo step. Values are typed in the project's display units and checked with plain-English messages. Library edits are saved at once and are not in the project undo history. Module `user_materials` (no project file-format change).
- M2: Measure follow-ups (#99): parallel faces give 0 degrees whichever way they face and the angle
  conventions are written down in docs/UI.md; corner positions come from the corner itself; the part's
  CAD file stays open in Gmsh between measurements (cache cleared by anything else that uses Gmsh;
  `cad_reads` counter tests it); CLI `measure ... list` uses display units and plain words;
  `simplesim_mesh::wait_idle()` is called from `App::on_exit` and by app tests that start Gmsh jobs
  (`testing::WaitForGmsh`), the suspected cause of the intermittent Windows access violation.
- M2: display styles and symbols on/off (#80). The heads-up Style button opens a menu: Shaded / Shaded with edges (default) / Wireframe / Mesh; the eye button shows or hides fixture and load symbols. Both are personal app settings (`UiSettings.display_style`, `.show_symbols`; old saved settings still load), not project data, so no command. `view3d/style.rs` decides what is drawn (`DisplayStyle::plan`): Wireframe = CAD edges only (selected and hovered faces and symbols stay filled so picking is visible); Mesh = the boundary edges of the FE mesh of the shown plot (each shared edge once, deformed shape followed), clipped by the section plane in the shader like the CAD edges; Mesh without results stays shaded with edges and shows "No mesh yet — Run first". A plot is never hidden: with Wireframe it stays shaded and a note says so. Contours work in all styles. Tests: settings round trip and old-file load, style plan, GPU pictures of all four styles and of the mesh edges with and without a section cut. Screenshots: `SIMPLESIM_STYLE=wireframe|mesh|shaded|edges simplesim --screenshot out.bmp [--run] file`.
- M2: gravity editor (#76) — Load ▾ → Gravity: down (−Z) at 1 g by default, up, ±X, ±Y or opposite a picked flat face's normal; size as a multiple of g (1 g = 9806.65 mm/s², core standard gravity). Creates `LoadKind::Gravity` on `Target::Body` through AddLoad / UpdateLoad (one undo step); work tree row "Gravity 1 g, down"; purple gravity arrow at the part centre. Results with gravity use the solver from #75.
- M2: gravity body load in the solver (`LoadKind::Gravity` on `Target::Body`): consistent nodal weight f = ∫ Nᵀ ρ a dV per element (Tet4 V/4 each corner; Tet10 −V/20 corners, V/5 mid-edges; curved Tet10 by a 4×4×4 collapsed Gauss rule exact for degree 5), included in `applied_total` so force balance holds; plain-English error when the material has no density. Tests: total ρVa to 1e-10 (Tet4, Tet10, curved Tet10), exact moments of a curved element to 1e-12, hanging bar within 0.5 %. Gated bench case `gravity-bar` (pr level). The editor and toolbar button are #76.
- M2: face groups (#84): Face group in the toolbar makes and changes a named set of faces (one undo step for rename + faces); Face groups folder in the work tree edits, renames and deletes them (a group a fixture or load uses is refused with its name); Fixed, Roller, Force and Pressure can apply to a face group. Selection: plain click picks only that face, Ctrl-click adds or removes, Alt-click hides a face while picking (hidden faces return when the editor closes); right-click a face for add fixture / add load / add to face group / new face group / hide. Measure in that menu is greyed until the measure tool lands.
- M2: **Space — view cube** popup at the cursor (also the heads-up "View cube" button): a cube that turns with the model; click a face, edge or corner (26 views) to look at it; Esc or a click outside closes it. **S — shortcut box** at the cursor: type to search every toolbar command (greyed ones too), Enter runs the first match, right-click a command to pin or unpin it. Pins are a personal setting, defaults Measure, Add fixture, Add load, Section view, Probe, Run. Section view is live (same action as the Section heads-up button); Measure runs the toolbar Measure action; Probe stays greyed until connected (#82).
- M2: Measure tool (#83): toolbar **Measure** opens a panel in place of the work tree; click faces,
  CAD edges and corners (edges and corners are picked within a few pixels, corners first). It shows
  every value that applies: face area, perimeter, radius/diameter, centre; edge length (arc length),
  circle radius/diameter/centre; corner position; for two picks the shortest distance with its X/Y/Z
  parts (drawn as a line in the view), the angle (inside angle for two flat faces, sharper angle for
  lines, axes and planes) and the distance between hole centres/axes; several faces or edges add a
  total; nothing picked shows the whole part: volume, mass (study material), surface area, centre of
  mass. Values are in the project's display units; click a value or use the copy buttons. Same
  numbers from `simplesim-cli measure <file.ssim> [list] [face:N|edge:N|corner:N …]`. All exact from
  OpenCASCADE (mass properties, `BRepExtrema` distance), nothing from the display mesh —
  `simplesim_mesh::measure` / `topology`.
- M2: section view (#79). The heads-up Section button opens a small panel: cut across X, Y or Z, a slider plus typed position (mm), Flip, Turn off; per session, not saved (display settings, no project command). The part and its edges are clipped by the shader; a part without results gets its neutral cut face by drawing the inside (back faces) of the closed display mesh in a flat colour, so no polygon is computed. With results, the finite element mesh is sliced (`view3d/slice.rs`, marching tetrahedra; Tet10 as eight linear sub-tets through the mid-edge nodes) and the cut face is filled with the same colour map and range by interpolating the node values; the probe works on it (value of the nearest node of the cut element). Tests: exact linear field and area of a sliced box (mid-plane and through a node layer), Tet10 slicing, picking through the cut. Pictures: bracket cut in X (part, von Mises) with `SIMPLESIM_SECTION=x simplesim --screenshot out.bmp [--run] file`.
- M2: section view follow-ups (#96). Probe on the cut face shows the value interpolated at the clicked point (`ResultsSurface::pick_probe` returns a `ProbeHit` with the barycentric value of the cut triangle; `ViewEvent::NodeProbe.value`), so the number matches the colour; the outer surface still reports the nearest node. The slider no longer rebuilds the surface: `GpuScene` keeps the `ResultsSurface` and its buffers while only the plane changes, remakes the cut face (`ResultsSurface::set_section`) and uploads only it (`Renderer::set_cap`); a per-axis `SliceIndex` (slab lists of elements, built once per drawn shape) lets a cut look only at the elements near the plane (same triangles as the full scan, tested). Under a section view faces seen from behind are drawn by their own pipeline pulled slightly towards the viewer, so CAD edges on the far wall no longer show through the cut face, and picking ignores faces seen from behind (no hover or pick of the far wall through the cut). Tests: probe value equals the linear field at the hit point, the plane moves without a surface rebuild (counter), indexed = full slice, far-wall edge hidden (picture; fails without the change), picking through the cut. Timing: see the PR (`cargo test --release -p simplesim-app slider_timing -- --ignored --nocapture`). Pictures: `SIMPLESIM_SECTION=... simplesim --screenshot`.
- M2: max/min markers — the heads-up "Max/min" button (after Fit) shows two labelled pins on
  the model at the highest and lowest value of the shown plot ("Max 205 MPa", "Min 0 MPa";
  for the factor of safety "Max ≥ 10", "Min 1.2"). Pins follow the deformed shape and the
  plot cycle. Drawn as 2D overlays with the view's camera (`results/maxmin.rs`); the 3D
  render is not touched. On/off is a personal setting (off by default), remembered. Issue #81.
- M2: built-in material library (#77): 32 materials (13 metals, 11 plastics, 8 3D-printing) with `builtin_materials()` returning `(MaterialGroup, Material)`; `starter_materials()` kept (same order). Source named per material; all except the original four metals say "typical value, to be checked" because the books and datasheets could not be read from the cloud session. The Materials tab groups them and shows the source on hover. No file-format change.
- M2: gravity body load in the solver (`LoadKind::Gravity` on `Target::Body`): consistent nodal weight f = ∫ Nᵀ ρ a dV per element (Tet4 V/4 each corner; Tet10 −V/20 corners, V/5 mid-edges; curved Tet10 by a 4×4×4 collapsed Gauss rule exact for degree 5), included in `applied_total` so force balance holds; plain-English error when the material has no density. Tests: total ρVa to 1e-10 (Tet4, Tet10, curved Tet10), exact moments of a curved element to 1e-12, hanging bar within 0.5 %. Gated bench case `gravity-bar` (pr level). The editor command and toolbar button are separate issues — #75.
- M3: solver uses its own nested-dissection ordering (vertex-cover separators, AMD on small
  pieces; as good as METIS within ±2 %) and holds K once: peak memory about halved and big
  solves 2–6× faster, same answers to 1e-12 (bracket 475 k unknowns 6.5 → 3.9 GB; LE10 480 k
  11.2 → 6.2 GB; bracket 0.88 M runs in 9.1 GB). Honest errors: "too big for the memory on
  this computer" and "no stiffness near (x, y, z)" instead of "can move freely" — #64 / PR #69.
- M3: FieldCraft time-to-accuracy comparison (nightly only): `simplesim-bench fieldcraft --cli <fieldcraft-cli> --merge bench-nightly.json` runs the cantilever, NAFEMS LE10 and a bracket at 5 element sizes in both programs (Tet10), finds the time (mesh + solve) to 5 % and 1 % error by log-log interpolation and adds it to the results file; the scoreboard shows it as "FieldCraft comparison". FieldCraft is built in the nightly workflow from pinned commit 78e74b97ba11 (cached), never a Cargo dependency. The bracket is `crates/simplesim-mesh/tests/data/bracket.step`; its reference is a fine SimpleSim mesh (labelled "not a published value"). The first real FieldCraft run is the first nightly after merge — #46 / PR #66.
- M3: speed models in the nightly run (`simplesim-bench speed`, one child process each):
  bracket.step Tet10 at ~51 k and ~475 k unknowns, NAFEMS LE10 at ~49 k and ~276 k, with mesh
  and solve time and peak memory; "⚠ slower than last night" flags a solve > 15 % slower
  (same mesh only); draft vs high quality row on the bracket. The ~1 M row waits for the
  solver memory fix (#64) — #45 / PR #62.
- M3: the automatic mesh resolves thin walls — size capped at thinnest wall / 2.5 from
  CAD face pairs (parallel planes, coaxial cylinder and bore), guarded at ~25 000 elements
  (~36 k Tet10 nodes, owner decision) with a plain-English note when the guard keeps it
  coarser; notes travel on `FeMesh.notes` (CLI prints them, app shows them on hover).
  MacNeal–Harder straight-bar twist default mesh 8.4 % → 0.65 %; most default results
  improve; thin plates now mesh with 15–25× more elements (LE1 default ~8 s) — #59 / PR #60.
- M3: NAFEMS LE5 (Z-section, σxx at A: Tet10 −109.0 to −109.6 MPa vs −108, 1–1.5 %, after PR #61
  ended the flanges at the mid-surface width) and LE3 (hemisphere,
  ux at A: Tet10 fine 183.4 mm vs 185, 0.87 %) as solid models, tracked not gated (owner
  decision). LE3's 2 kN loads are the quarter-model loads. Unconfirmed points (LE5 point A,
  mid-surface sizes, torque sign; LE3 18° hole) are on the case sheets — #44 / PR #58.
- M3: MacNeal–Harder solid variants (straight bar ×4, curved beam ×2, twisted beam ×2, thick
  cylinder ν = 0.49/0.499/0.4999) and Cook's membrane, all gated; Tet10 shows no locking at
  ν = 0.4999. Geometry built in Rust (`Solid::prism`, `Solid::twisted_bar`). The straight-bar
  twist fails the default (Auto) band (8.4 %) until #59 lands. Paper reference values were
  written from memory and are marked "to be checked" — #43 / PR #57.
- M3: textbook cases, all gated (Tet10 fine): Lamé thick cylinder (hoop 0.23 %, bore 0.01 %),
  Kirsch plate with a hole (0.89 %), thick sphere (hoop 0.54 %, bore 0.04 %), shaft in
  torsion (twist 0.001 %, shear 0.40 %); the bench takes force balance from the solver
  checks. Textbook section numbers were written from memory and are marked "to be checked
  against the book" — #41 / PR #55.
- M3: `simplesim-bench save --case NAME --out case.ssim [--draft] [--size …]` saves a
  benchmark as a project the app opens and runs (cases with a bench-only line support, such
  as LE10, are refused).
- M3: NAFEMS LE1 (σyy at D = 92.7 MPa; Tet10 fine 0.15 %) and LE10 (σyy at D = −5.38 MPa;
  Tet10 fine 0.48 %, uz held only on the outer mid-plane line via
  `verification/models/nafems_le10_split.step`) gated in the nightly run. Published solid
  results for LE10 (Abaqus −5.64, COMSOL −5.57) sit further from the target than ours;
  reason not established — #42 / PR #52.
- M3: automatic scoreboard `simplesim-bench scoreboard results.json --out docs/SCOREBOARD.md`
  (accuracy, Tet4 recorded, speed and draft-vs-high sections when present; JSON schema 2,
  reads 1); every PR runs the pr-level bench on Linux and uploads the scoreboard; nightly
  workflow (03:17 UTC + manual) runs the full suite and commits docs/SCOREBOARD.md from
  main only — #40 / PR #51.
- M3: app — Roller in the toolbar Fixture ▾ menu (same editor as Fixed, one undo step, blue
  cone symbol); after a run the status strip shows "Checks: all OK" / "Checks: ⚠ N warning(s)"
  with each check on hover (Simple and Advanced) — #38 / PR #53. This also covers the roller
  half of the M2 box "Roller fixture, gravity load" (gravity is still M2).
- M3: solve checks on every run — free-moving part found before solving and named in plain
  English ("The part can slide in Y … — add a fixture or roller."), solver residual and force
  balance (`simplesim_core::run::SolveChecks`, `RunResults.checks`; `simplesim-cli solve` prints
  them). The app line comes with #38 — #37 / PR #50.
- M3: benchmark crate `simplesim-bench` (`simplesim-bench run --level pr|nightly --json`):
  cases built through commands, Gmsh OCC geometry builder (`simplesim_mesh::{Solid, build_step}`),
  Tet4/Tet10 point sampling, gates as docs/BENCHMARKS.md; cases bar (rollers, ν 0.3),
  cantilever tip (gated, Tet10 fine 0.75 %), cantilever stress (gated again since the owner's
  "small rise inside the band" rule, PR #54; it had been recorded only: errors
  0.002–0.3 % are mesh noise, so "error must fall" cannot hold; the M1 solver test still
  gates it at 5 %) — #39 / PR #49.
- M3: solver supports rollers on flat faces of any direction, prescribed displacement
  per axis and torque on faces (nodal coordinate transformation, Cook et al. §9.4);
  `SolvedFields::support_reactions` per fixture — #36 / PR #48.
- M1: Run in the background (Run / F5) with progress, counts and Cancel; Results tab with
  von Mises (default), displacement and factor of safety in a ◀ ▶ cycle, legend with units
  (FoS clamped at ≥ 10), Viridis / Rainbow, deformed shape with "Shown N× larger", probe,
  "Out of date – Run to update" from the inputs hash, study status derived from the
  results, Draft → "Re-run at high quality"; results are hidden while a set-up editor is
  open so clicks pick faces — #21 / PR #32.
- M1: set-up in the app: Import part (background Gmsh read; one undo step), starter
  materials (`simplesim_core::materials::starter_materials`, six with sources) in the
  Materials tab, Fixed / Force / Pressure editors that replace the work tree (✓ OK / ✗ Cancel,
  faces picked in the 3D view), Draft / High quality mesh choice, work tree Edit / Suppress /
  Delete — #20 / PR #31.
- M1: grouped undo in core (`Session::apply_group`): several commands, one undo step,
  all or nothing.
- M1: 3D viewport (wgpu): shaded part with CAD edges, orbit/pan/zoom (middle/right drag,
  wheel), F fit, Ctrl+1…7 views, triad, face hover/selection, fixture/load symbols,
  results contour API (Viridis/Rainbow) with deformed shape and node probe,
  `simplesim --screenshot out.bmp [file]` — #19 / PR #29. Also PR #30 restored the
  reviewed #24 fixes that the squash merge had missed (merges now pin the head sha).
- M1: `simplesim-cli solve <file.ssim> [--study <name>]` meshes and solves a study like the
  app's Run button and prints max von Mises, max displacement, min factor of safety and
  the force balance (part of #21).
- M1: app window shell (`simplesim`): docs/UI.md layout with only M1 buttons active
  (Phosphor icons), translucent work tree with ✓/⚠, resizable right and bottom panels,
  study manager columns, light/dark remembered, New/Open/Save/Undo/Redo with the
  unsaved-changes question, `simplesim --version` — #17 / PR #24.
- M1: linear static solver (`simplesim_solver::{solve, run_study}`), Tet4 and Tet10,
  faer sparse Cholesky; fixed fixture, force (vector/normal, total/per face) and pressure
  as consistent loads. Benchmarks: patch tests (1e-8), bar in tension (0.1 %), cantilever
  Tet10 tip vs Timoshenko 0.80 % (gate 2 %), stress at L/2 0.21 % (gate 5 %), force
  balance; Tet4 cantilever error recorded, not gated — #16 / PR #23.
- M1: automatic volume mesh (`simplesim_mesh::mesh_part`): Tet4 draft / Tet10 high quality
  with curved mid nodes, outward boundary triangles per CAD face, progress and Cancel
  between Gmsh steps — #18 / PR #27.
- M1: Windows package bundles Gmsh 4.13.1 (licence + source note; releases attach the
  Gmsh source); `simplesim-cli import` and `simplesim-cli gmsh`; the latest-build check
  opens `bracket.step` from the packaged build — #25.
- M1: Gmsh wrapper and STEP/IGES import (`simplesim_mesh::import_cad`): one solid per
  part, face facts (type, area, centre, outward normal, fitted cylinder axis/radius) and
  stable fingerprints, coarse display mesh with CAD edges — #15 / PR #22.
- M1: setup — owner decisions recorded, workspace dependencies, Gmsh 4.13.1 in CI
  (`scripts/fetch-gmsh.*`; `scripts/fetch-gmsh-pypi.sh` for cloud sessions that cannot
  reach gmsh.info), `simplesim_core::run` (DisplayMesh, FeMesh, RunResults, RunControl,
  study inputs hash).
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
M4 — 2D and axisymmetric (see [ROADMAP](ROADMAP.md)): plane stress, plane strain and
axisymmetric studies; 2D shape from the part (cut with a plane or a flat face); Tri3/Tri6 mesh;
edge picking and edge groups; 2D results; 2D benchmarks. Open question 7 (2D section
workflow) needs a mock-up and owner answers first.

Follow-ups:
- Material values (32 built-ins) are typical values written from memory, marked "typical
  value, to be checked" in each source note; check them against the named handbooks and
  datasheets when those sites can be read.
- Check the textbook / MacNeal–Harder / NAFEMS citations marked "to be checked".
- FieldCraft comparison: FieldCraft's mesher ignores coarse sizes on the bracket, so most rows
  read "at most"; consider finer FieldCraft sizes.
- Gmsh meshing is the memory peak on ~1 M-unknown models; lower-precision or iterative
  solving for 1 M thick plates — M9 performance pass.
- `crates/simplesim-cli/examples/bracket_setup.json` loads the whole body (#68, M8).
- Small view follow-ups: max/min pins are not hidden when their node is cut away by the
  section; Mesh style draws no mesh lines on the section cut face; with Wireframe + section the
  neutral cap is not drawn; a slope term for the back-face depth bias at grazing angles.

## Blockers
None.

## Decisions log
| Date | Decision |
|---|---|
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
