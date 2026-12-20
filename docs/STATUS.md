# Status

_Last updated: 2026-12-20_

## Now

**0.9.2 — in progress.** The owner answered the 0.9.2 questions on 2026-12-20 (`docs/UI.md`,
"0.9.2 — owner decisions 2026-12-20"): no 0.9.1 fixes first (link arrows stay nearly straight);
all seven items in 0.9.2; load by equation for pressure and force per area with x, y, z, r and
a colour preview; centrifugal load in rpm (axis from a round face/edge or global X/Y/Z;
angular acceleration Advanced); local coordinate systems (3 points, face + edge, typed; loads,
fixtures, results; Advanced); cylindrical fixture with the axis from the round face
(Advanced); error estimate by Zienkiewicz–Zhu in % with a "refine here" hint (plot Advanced,
hint in both modes over 10 %); design study (one load/fixture value, material or mesh size;
table, graph, Compare; only the table saved); a real PDF report with the new library krilla
(MIT OR Apache-2.0, owner OK) with an optional logo. GitHub milestone "0.9.2".

**0.9.1 — the owner's fix list from trying 0.9.0 is done** (version 0.9.1). All decisions were
taken by the owner on 2026-12-20 (`docs/UI.md`, "0.9.1 — owner decisions 2026-12-20"). GitHub
milestone "0.9.1" (number 9): issues #268–#282; PRs #283 (docs), #284–#296 and this release PR.
No git release tags until 1.0 (owner decision 2026-12-20): the owner tests the rolling "latest"
build. Next was 0.9.2 (now in progress, see above).
- Project files are now format 6 (link direction and colour, #295); 0.9.0 files open with a
  stable rule for old links (docs/DATA_MODEL.md).
- Decisions taken by Claude during 0.9.1 (recorded for the owner): link arrows run nearly
  straight in the gaps between study columns (drawn behind the columns) so they never cover
  cell text, and the column gap grew from 6 to 28 pt; "Home view" for the glide is the
  heads-up Isometric button (there is no separate Home view); the wheel and pinch also stop a
  glide; the Stress group (incl. 2D hoop/radial/axial stress) is Advanced only in the Results
  tab, as the spec says, but those plots stay in the Plot menu; Fusion-like keeps SimpleSim's
  fit and view keys (no verified Fusion defaults); profile key lists come from search summaries
  of the vendor pages (those hosts were not reachable from the cloud session), with a trust
  level per row in docs/UI.md.
- #308: unused settings `tree_open` / `tree_width` removed (old files still load; test in `settings.rs`).
- Open points: the quick-access search bar is still disabled ("coming later"), so "keys in the
  search bar results" applies once it exists (it must set `pending_action` so Recent counts it);
  the shared build
  folder of parallel agents needs `touch crates/simplesim-app/build.rs` after another worktree
  built it.

**0.9.2 format 7 (#299).** One file-format change for all of 0.9.2 (`FORMAT_VERSION` = 7,
`file::migrate_v6_to_v7`: empty lists and the default report; every v6 load and fixture is
written with the same JSON, so it means and hashes the same). Frozen sample
`crates/simplesim-core/tests/data/format_v6_sample.ssim`; tests `tests/format_v7.rs` (core)
and `crates/simplesim-mcp/tests/format_v7.rs`. Spec: `docs/UI.md` "0.9.2 — owner decisions
2026-12-20"; data: `docs/DATA_MODEL.md`. New ids `CsId`, `DesignStudyId`. New core modules:
- `expr`: `Expr::parse(text) -> Result<Expr, ExprError { message, position }>`,
  `Expr::eval(&Vars)`, `eval_checked`, `is_constant`, `uses(Var)`; `Vars::at(x, y, z)`
  (r = sqrt(x² + y²)); `MAX_LENGTH` 500. Names not case sensitive; `^` right-assoc, above a
  leading minus. Never panics (10 000 random strings test).
- `coords`: `CoordinateSystem { id, name, definition: CsDefinition, frame: Frame }`,
  `CsDefinition::{ThreePoints { origin, x_point, xy_point }, FaceEdge { part, face, edge },
  Typed { origin, angles_deg }}`, `Frame { origin, x, y, z }` (`GLOBAL`, `from_directions`,
  `to_local`, `to_global`, `vector_to_global`, `vector_to_local`, `vars_at`,
  `cylindrical_at` -> [radial, hoop, axial], `z_axis`, `problems`), `resolve(project, def)`,
  `face_edge_frame`, `axes_from_angles` (R = Rz·Ry·Rx), `frame_of(project, Option<CsId>)`,
  `face_axis`, `edge_axis` (uses `PartEdge::circle`, else `circle_through`),
  `round_faces_axis(faces, size)` (same rule as the hinge, `SAME_AXIS` 1e-6), `same_line`,
  `spin_axis(project, &SpinAxis) -> Axis` (unit direction), `rpm_to_rad_per_s`.
- `design`: `DesignStudy { id, name, study, parameter, values, table }`,
  `DesignParameter::{Load { load, field: LoadField::{Size, AngularAcceleration} }, Fixture
  { fixture, field: FixtureField::{X, Y, Z, Stiffness, Radial, Tangential, Axial} },
  Material, MeshSize}`, `DesignValues::{Range { from, to, steps }, List { values },
  Materials { materials }}` (steps = number of runs, 2–`MAX_RUNS` 50), `DesignValue::{Number
  { value }, Material { material }}`, `DesignRow { value, state: RowState::{NotRun, Done,
  Failed { message }, Cancelled}, max_von_mises, max_displacement, min_factor_of_safety,
  pass }`; `expand`, `empty_table`, `values_problem`, `warnings`, `apply(scratch, ds,
  value)` (for the runner, never the user's project), `set_load_field`, `set_fixture_field`.
- `report`: `ReportSettings { title, author, company, notes, plots: Vec<ReportPlot> }`
  (default plots von Mises, displacement, FOS), `ReportPlot::{VonMises, Displacement,
  FactorOfSafety, Tresca, Principal1..3, EquivalentStrain, ErrorEstimate, Component {
  component: ResultComponent { quantity: ComponentQuantity::{Displacement, Stress},
  component: Component::{X, Y, Z, Xy, Yz, Zx, Radial, Hoop, Axial}, system: Option<CsId> }
  }}`.
Model: `Project::{coordinate_systems, design_studies, report}` (+ lookups
`coordinate_system(_mut)`, `design_study(_mut)`); `LoadKind::Pressure { value: Magnitude }`;
`Magnitude::{Value(f64), Equation { text, system }}` (untagged; `constant`, `system`,
`check`, `compile(project) -> CompiledMagnitude` with `at(point)`); `LoadKind::ForcePerArea
{ value: Magnitude, direction: AreaDirection::{Normal, Vector { direction, system }} }`;
`LoadKind::Centrifugal { rpm, axis: SpinAxis, angular_acceleration }`, `SpinAxis::{Face {
part, face }, Edge { part, edge }, Global { axis: PartAxis }, System { system }, Line { axis
}}`; `FixtureKind::Cylindrical { radial, tangential, axial }` with `Movement::{Free, Fixed,
Given { value }}`; `ForceDirection::Vector { force, system }` and `FixtureKind::Displacement
{ x, y, z, system }` (`system: Option<CsId>`, skipped in JSON while `None`);
`PartEdge::circle: Option<EdgeCircle { centre, normal, radius }>` (filled by
`simplesim-mesh` import from the Measure circle fit). Commands: `AddCoordinateSystem { name,
definition }`, `UpdateCoordinateSystem { id, definition }`, `AddDesignStudy { name, study,
parameter, values }`, `UpdateDesignStudy { id, study, parameter, values }` (table restarts),
`RecordDesignRow { id, index, row }` (undoable; a runner may group rows),
`ClearDesignTable { id }`, `SetReportSettings { settings }`; `Rename`/`Delete` cover
coordinate systems and design studies (delete refused while used: loads, fixtures, report
plots for a system; design studies for their study, load, fixture, materials). Validation
messages for all new kinds (`validate.rs` `check_format7`; warnings for a cylindrical
fixture with every direction free and for design-study references not in the base study).
`study_inputs_hash` includes the frames of the systems a study uses. Re-import: a face +
edge system whose face or edge is gone becomes `ThreePoints` with the same frame; a lost
spin face or edge becomes `SpinAxis::Line` (`ReimportReport::picks_kept` says so). Solver:
`run::not_solved_yet(fixtures, loads)` refuses equation pressures, force per area,
centrifugal loads, cylindrical fixtures and forces/movements along a local system with a
plain message ("Load 'Spin': centrifugal loads are not solved yet. Suppress it to run the
study."), checked first in `solve_inner`; issues #300/#301 remove those lines. MCP: new
tools `add_coordinate_system`, `add_design_study`, `set_report_settings` (also suggested by
the live server); `add_load` kinds `force_per_area`, `centrifugal`, `equation` and
`coordinate_system` args; `add_fixture` kind `cylindrical` and displacement
`coordinate_system` (`crates/simplesim-mcp/src/format7.rs`). CLI: every command through
`run` scripts; `info` lists coordinate systems, design studies (with their table) and the
report. App: only placeholders (icons reuse hinge/pressure/torque; summaries; no editor
opens for the new kinds, an equation pressure, or a force/movement along a local system, so
the existing editors never save them back as something else); editors are #303/#304.

**0.9.2 design study runner and GUI (#306).** Runner: `simplesim_solver::design_run`
(`run_design(project, id, solve, control, on_event)` -> `DesignEvent::{Started{index,total},
Row{index,row,results}}`, `run_design_row`); each value is applied to a scratch clone with
`design::apply`, the base study solved by the caller's `solve` function (the app, CLI and MCP
pass the Run button's mesh + solve), a failing run gives `RowState::Failed{message}` and the
rest go on, Cancel gives the running and later rows `Cancelled`. Row numbers and the pass rule
are in core `design_table` (`done_row`, `failed_row`, `cancelled_row`, `DesignColumn`,
`to_csv`, `value_text`, `parameter_label/unit`): **Pass = min von Mises factor of safety >= 1** with the
factor of safety = yield strength / von Mises (`RunResults::factor_of_safety`, the same as the
MCP results summary); a material without a yield strength gives no factor of safety and no
pass/fail; no stress at all passes with no number. Core types are unchanged. Headless:
`simplesim_mcp::design_run` (`solve_study` 2D/3D, `run_table`, `find_design_study`);
`simplesim-cli design <file> <name> [--csv f]` (prints the table, the file is not changed);
MCP tool `run_design_study` (headless: runs and records the rows as one undo step; live:
`SuggestedChange::RunDesign` / `Applied::DesignRunRequested`, runs after Apply). App:
`crates/simplesim-app/src/design/` (`DesignState`, `worker` = one thread, one run after
another, same `RunControl`/`solve_study` as Run; the status strip shows "Run 3 of 7" and
Cancel; `form` = set-up boxes -> `AddDesignStudy`/`UpdateDesignStudy`; `window`; `graph` =
egui painter line graph; `screenshot` = `SIMPLESIM_DESIGN=1`, picture
`docs/screenshots/0.9.2-design-study.png`). Entry point: toolbar button "Design study"
(`Action::DesignStudy`), **Advanced mode only** (docs/UI.md does not say; Simple mode stays
as it was). Each finished row is recorded with `RecordDesignRow` (one undo step per run;
`ClearDesignTable` first when Run starts). Results of runs are kept in memory only (last 12,
`design::MAX_KEPT`); clicking a row shows it in the 3D view (`ResultsPanel::show_design_run`:
counts as current although its inputs differ, only while the base study is active) and a row
not in memory is run again; "Open in Compare" feeds in-memory results to Compare
(`CompareState::enter_design`, `DesignRun`, synthetic pane ids counted down from
`u64::MAX`; the study tick boxes do nothing in that mode). Values and results are typed and shown in
the project's display units (`design_table::{to_display, from_display, kind_unit, ParamKind}`; CLI/MCP say mm, N, MPa).
**Format 8 (#306 review):** `DesignRow::inputs_hash` = `study_inputs_hash` of the BASE study on the user's
project before the value is applied (set by the runner); `design_table::is_out_of_date` (a finished row
without or with another hash); `migrate_v7_to_v8`; frozen `tests/data/format_v7_sample.ssim`, test
`tests/format_v8.rs`. Out of date tables show a banner, greyed rows, cannot be shown or compared, and
the CSV/CLI/MCP mark them. This changes the shape of `DesignRow` (one new optional field). Not done: the work tree has no design study folder.


**0.9.2 load and fixture editors (#304).** App only (no core change; no file-format change).
- `editors/magnitude.rs`: the formula box shared by pressure and force per area, 3D and 2D.
  `read(text) -> Result<Typed::{Number, Equation}, String>` (plain message plus
  "(character N)"), `magnitude(text, system, units, quantity, what) -> Result<Magnitude, String>`
  (a fixed 0 is refused, a formula is not), `text_of`, `varies`, `range_of(&CompiledMagnitude,
  points) -> RangeNote = Result<Range { min, max, bad }, RangeProblem>`, `range_text`, `color_of`
  (Viridis), `box_label`, `draw_box`, `system_choice` (the coordinate-system drop-down;
  `shows_system_choice(mode)` is Advanced only; in Simple mode a formula keeps its stored
  system and says so). A formula is always MPa with x, y, z in mm, whatever the display units
  (its text is stored as typed); plain numbers still use the display units.
- `editors/load.rs`: `LoadChoice::ForcePerArea` (+ `title()`, `base_name()`, `takes_formula()`);
  `LoadEditor` gains `system`, `direction_system`, `range` (no longer `Eq`); force per area is
  "into the face" (`AreaDirection::Normal`) or X/Y/Z (`Vector`, optional system). Same for the
  2D `EdgeLoadEditor` (`editors/edges.rs`; direction along u/v of the section; a force per area
  along a local system has no 2D editor yet, so it does not open). `Editor::draw` and
  `EdgeEditor::draw` take the mode.
- `editors/centrifugal.rs`: `CentrifugalEditor` (rpm, `SpinChoice::{Picked, X, Y, Z}`, picked
  round face or CAD edge through the same edge reader as the fixed support
  (`Editor::edge_picks`), angular acceleration box Advanced only, `kept: Option<SpinAxis>` for a
  stored coordinate-system or typed-line axis so editing never changes it). `Target::Body`.
  3D and 2D: in a 2D study there is no axis to pick; axisymmetric = `SpinAxis::Line` of
  `Section::axis` (no acceleration box, always 0), plane = a `Line` square to the section
  through typed X/Y/Z (starts at the middle of the shape's edge points), exactly what #316's
  `spin_in_section` accepts. Opens as `Editor::Centrifugal` (not an edge editor);
  `section2d::draw_spin` draws the axis line (axisymmetric) or a curved arrow (plane).
  Tests solve both kinds of 2D example (needs Gmsh) through `run_study_2d`.
  Hook `SIMPLESIM_EDITOR=centrifugal-2d` (= `SIMPLESIM_SECTION2D=spin`) on a 2D example gives
  `docs/screenshots/0.9.2-centrifugal-2d.png` (plate-2d.ssim, plane) and
  `0.9.2-centrifugal-2d-axisymmetric.png` (vessel-axisymmetric.ssim); a positive speed turns
  counter-clockwise seen from the plane's +normal, checked in the picture.
- `editors/cylindrical.rs`: `CylindricalEditor` (faces or face group; three `MoveRow`s Free /
  Fixed / Move by; radial and axial in display length, round the axis in degrees). New default
  radial Fixed, others Free. Round faces on one axis are checked as the core does.
- `editors/preview.rs` + `view3d/preview.rs`: colour preview. Each frame `editors::frame` calls
  `preview::update`, which works out the range of a formula on the picked faces (corners of the
  display triangles) or edges (ends and middles of the section edges), caches it
  (`Setup::preview`), tells the editor (`range`) and sets `ViewState::preview` (`LoadPreview`).
  3D: `PartDisplay::vertices_at` gives each triangle corner its colour; 2D:
  `section2d::Marks::preview` draws the edges in colour piece by piece. Nothing is saved.
- Actions `AddForcePerArea` (Simple), `AddCentrifugal` (Simple, 3D and 2D), `AddCylindrical`
  (Advanced, 3D only); `kind_icons::{FORCE_PER_AREA (wave-sawtooth), CENTRIFUGAL (fan),
  CYLINDRICAL (cylinder)}`; tooltips in `ui_help` (+ `more.rs` for the editor fields); help pages
  Loads and Supports (both were at the 400-word limit, so the details are in the new help page
  "Formulas", id `formulas`; `help::PAGES` has 23 pages). The Simple-mode menu tests in
  `simple_mode.rs` now list Force per area and Centrifugal load (Simple) and Cylindrical fixture
  (Advanced). `THREE_D_ITEMS` lists the two new 3D-only buttons.
- Symbols (`view3d/symbols.rs`): `SymbolKind::{Centrifugal, CylinderRadial, CylinderRound,
  CylinderAxial}` and `Symbol::sign`. Centrifugal: dashed axis and a purple curved arrow
  at the middle of the part, turning the way the speed turns, label "3000 rpm". Cylindrical:
  green cones for a held direction, arrows for a given movement; a free direction draws
  nothing; one label lists the given movements. Force per area reuses the pressure and force
  arrows (a formula is drawn as a positive value).
- Screenshot hooks `SIMPLESIM_EDITOR=pressure-equation|centrifugal|cylindrical` ->
  `docs/screenshots/0.9.2-load-equation.png`, `0.9.2-centrifugal.png`,
  `0.9.2-cylindrical-fixture.png`.
- Open: until #300/#301 merge a run with these kinds stops with the plain message of
  `run::not_solved_yet`. A formula
  in a non-metric project is MPa; if the owner wants the formula in display units that needs a
  decision (it would change what the stored text means).
**0.9.2 coordinate systems in the window (#303).** Advanced mode only; Simple mode lists, draws
and offers nothing (tested). Work tree: folder "Coordinate systems" (`status::coordinate_systems_row`,
inserted by `work_tree::contents` before "Diagrams and probes"; icon `kind_icons::COORDINATE_SYSTEM`);
single click selects (`Setup::selected_cs`, its triad shows; any other row clears it) and flashes like
other rows; double-click on a system or `editors::edit_item` opens the editor; double-click on the
folder or its right-click "New coordinate system" opens a new one (`editors::open_coord_system`);
the system's menu has Edit, Rename (`face_group::RenameDialog` reused) and Delete (the core's plain
refusal listing the users goes to the error box). Editor `editors/coord_system.rs`
(`Editor::CoordSystem(Box<CoordSystemEditor>)`): `Way::{ThreePoints, FaceEdge, Typed}`, typed
numbers in display length units, blank = 0 for typed, all nine needed for three points; corners are
picked in the 3D view (`Pick::Vertex`, the point selected by radio, next click fills the next), face
and edge by `Pick::Face` / `Pick::Edge` (CAD curve number = `PartEdgeId`); the part's corners and edges
are read on a thread (`solid_topology`) like the direction editor; OK = `AddCoordinateSystem`, or
`UpdateCoordinateSystem` plus `Rename` as one undo step; every refusal is `coords::resolve`'s own
message. Triad: new `SymbolKind::CoordinateAxis` (arrow from the origin, labelled X/Y/Z, red/green/
blue; follows "symbols on/off" because it is an ordinary symbol); `coord_system::triads(project, mode,
editor, selected)` adds the selected system, the system of the open Force/Prescribed displacement
editor and the editor's live frame (viewport.rs). Force and displacement symbols follow the system
(`symbols::axes_of`, `frame.vector_to_global`). Load/fixture editors: `coord_system::system_choice`
drop-down (Advanced, and only when the project has a system or the item already uses one) in the
Force editor (X, Y, Z components) and the Prescribed displacement editor on faces
(`DisplacementFields::system`); items that use a system now open in them (the "no editor yet"
refusals are gone). #318 (equation, centrifugal, cylindrical editors) was merged while this was
built: its drop-downs for the equation variables (`LoadEditor::system`) and the force per area
direction (`direction_system`) stay as they are; the Force editor's own is `LoadEditor::force_system`;
the centrifugal editor got the choice "Coordinate system" (`SpinChoice::System`, `CentrifugalEditor::system`,
Advanced, offered once a system exists, saved as `SpinAxis::System`). The 2D edge editors still refuse (plain message) a force or movement
that uses a system, instead of saving it back along the global axes. Results: new plot
`Plot::Component` (Advanced, not for axisymmetric results, listed under "Plots in the cycle"; in
`groups::EXTRA`), the choice lives in `ResultsPanel::component` (`results::component::ComponentPlot`:
`ResultComponent` + the frame of its system, looked up again every frame so a changed system redraws,
a deleted one drops the plot); values `component::plot_data` from `result_components::component_in`,
labels `component_label` ("Hoop stress (in 'Bore')"), colour-bar title adds the unit
(`ResultsPanel::legend_title`, `value_text`, `current_plot_data`). The Results tab section is
`layout/results_component.rs` (quantity, component, system, "Show the plot"; a displacement offers no
shear; the plot follows later changes at once). Hot spots and kept points do not know the component
plot (they say "not available for these results"). Pictures: `SIMPLESIM_EDITOR=coordsystem`
(docs/screenshots/0.9.2-coordinate-system.png: editor plus triad, on the part's first round face) and
`SIMPLESIM_COMPONENT=stress:hoop` with `--run` (docs/screenshots/0.9.2-hoop-stress.png on examples/pressure-tube.ssim; adds the
"Bore" system as the hook; `stress:xy:global` etc.).

**0.9.2 cylindrical fixture and local coordinate systems in the solver (#301).** The
solver now solves `FixtureKind::Cylindrical { radial, tangential, axial }` (3D; refused in 2D
as before) and forces / set movements along a local system (`ForceDirection::Vector { force,
system }`, `FixtureKind::Displacement { .., system }`, 3D and 2D); their lines are gone from
`run::not_solved_yet`. New solver module `local_axes` (private): `system_frame`, `to_world`,
`cylinder_axis` (axis by `coords::round_faces_axis`, the first face's direction sets the
signs), `add_cylindrical` (per node r̂·u, t̂·u = θ_rad·r, â·u through the nodal coordinate
transformation of `constraints`: exact in skewed directions; the turn is the
small-displacement linear rotation u = θ â × d, stated in the doc comment),
`cylindrical_reaction`. API: `SolveInput::coordinate_systems: &[CoordinateSystem]` (new
field; every literal sets it, `run_study` passes `&project.coordinate_systems`);
`SolvedFields::support_own: Vec<Option<Point>>` (cylindrical [radial N, torque about the
axis N·mm, axial N]; set movement along a system: force in its axes);
`run::FixtureReaction::own: Option<run::OwnReaction>` with `OwnReaction::{Axes { system,
force }, Cylindrical { radial, torque, axial }}`. Results: new core module
`simplesim_core::result_components`: `component_in(&RunResults, &ResultComponent, &Frame) ->
Result<Vec<f64>, String>` (per node; displacement u·a, stress aᵀσb; radial/hoop/axial about
the frame's Z; on the axis the frame's X/Y stand in), `component_values(&Project,
&RunResults, &ResultComponent)` (looks the frame up), `component_quantity`,
`component_label(&ResultComponent, Option<&str>)` ("Hoop stress (in 'Bore')"),
`tensor_component(&[f64; 6], a, b)`. Works on 3D and 2D results (they store world
tensors). MCP: new tool `result_component` (quantity, component, coordinate_system, points;
min/max over the nodes; points refused in axisymmetric studies) and `results_summary`
reactions carry `own_directions`. CLI: `results … component:stress:hoop[:ID]` (smallest and
largest) and `solve` prints reactions in their own directions. Benchmarks: docs/BENCHMARKS.md
section 11 (`tests/cylindrical_lcs.rs`, bench case `cylindrical-lame`). Open: the app still
has no editor or plot menu entry for these (#303/#304 and the results GUI builder use
`component_values` / `component_label`); probes and path graphs stay in global axes (UI.md).
**0.9.2 load by equation and centrifugal load, solver (#300).** The solver now solves
pressures given by an equation, force per area (`LoadKind::ForcePerArea`, along the normal or
a fixed direction, global or along a coordinate system's axes) and the centrifugal load
(`LoadKind::Centrifugal`), in 3D, plane stress, plane strain and axisymmetric; their lines are
gone from `run::not_solved_yet` (cylindrical fixtures and forces/movements along a local
system stay there for #301). New field `SolveInput::coordinate_systems: &[CoordinateSystem]`
(the project's systems, for an equation's x, y, z, r, a force per area's direction and a spin
axis; `&[]` when none is used; `run_study` passes `&project.coordinate_systems`). New solver
module `field_loads` (crate-private): `tri_rule_degree6` (16-point collapsed Gauss rule,
exact to degree 6, checked on all monomials), `tet_rule_degree5` (64 points), `gauss_5`
(5-point Gauss–Legendre, checked to degree 9), `compile_magnitude` (an equation that uses no
position is folded to its number, so it is solved exactly like the plain value, bit for bit),
`value_at` (plain refusal where an equation has no value, e.g. a division by zero),
`area_direction`, `spin_line`, `spin_values`, `centrifugal_force`. Faces:
`loads::FaceLoad::Field { value, direction }` with the 16-point rule (a plain pressure keeps
the 6-point rule); edges: `loads2d::add_edge_field_load` with 5-point Gauss; bodies:
`loads::add_body_force_field` (3D) and `element2d::body_field_2d` (2D), at the element Gauss
points with the material density (never lumped). Centrifugal body force ρ(ω² r⊥ − α a × r⊥),
ω = rpm·2π/60: the inertia (d'Alembert) load, so a positive α (speeding up, right-handed
about the axis direction) gives a load that resists it. 2D: plane studies need the axis square
to the plane; axisymmetric needs the symmetry axis and α = 0 (a twist cannot be shown); plain
refusals otherwise. `run_study` resolves face, edge and system spin axes to `SpinAxis::Line`
from the project before solving (`study::resolve_spin_axes`); a direct `solve` call reads face
axes from `part_faces`. The force and moment balances include the new loads (they are nodal
loads like the others; axisymmetric radial ring loads are left out of the totals as before).
Tests `crates/simplesim-solver/tests/field_loads.rs` (closed-form resultants and moments of
linear pressures to 1e-10 in 3D, plane stress and axisymmetric; constant equation = plain value
bit for bit and to 1e-12; local-system equation; centrifugal totals and moment to 1e-10 in 3D
and 2D; spin axis from face, system and line agree; refusals; rotating disc in 3D, plane
stress, plane strain and axisymmetric within 0.2 %). Benchmarks (docs/BENCHMARKS.md section
11): `linear-pressure-bending` (3D) and `linear-pressure-bending-2d` (exact), `spinning-disc-2d`,
`spinning-disc-axisym` (pull request) and `spinning-disc-3d` (nightly). Open: the
Timoshenko & Goodier section numbers and the disc formulas are from memory (to be checked;
unit tests check they satisfy equilibrium, compatibility and the free rim, and the solver
agrees to 0.05 %); the issue text wrote "+ α × r" for the angular acceleration, the solver uses
the d'Alembert sign − α a × r⊥ (see above).

**0.9.2 error estimate (#302).** Zienkiewicz–Zhu estimate (IJNME 24 (1987) 337–357), a
guide that changes no result (the solve is untouched; `run_with` works it out afterwards from
the solved fields). Core module `simplesim_core::error_estimate`: `ErrorEstimate {
element_error_energy, element_energy, element_volume, element_percent, overall_percent }` (element order =
`tets` / `tris`), `ErrorEstimate::from_energies(error, energy, volume)`, `share_percent(e)`, `overall_line()` ("Estimated overall error:
4 %"), `nodal_percent(&FeMesh)` (mean of the element values at each node, for a smooth plot),
`refine_hint(&FeMesh, count, target_percent) -> RefineHint { overall_percent, target_percent,
elements_above_target, worst: Vec<WorstElement { element, percent, share_percent, centre,
size, suggested_size }>, faces: Vec<FaceId> (3D), edges: Vec<EdgeId> (2D) }`,
`DEFAULT_TARGET_PERCENT` (5), `percent_text`. Element % (plotted) = √(‖e‖²_K/V_K) /
√((‖u‖² + ‖e‖²)/V) × 100: the element's error as a share of the part's stress level, V_K the
element volume (2D: t·A, 1 mm·A or 2πr·A), V = Σ V_K; independent of element count and
grading; its volume-weighted RMS = overall % (fix after #311: it was ZZ's count-based share,
which read up to 116 % on graded meshes). ZZ's count-based η_K = ‖e‖_K / √((‖u‖² + ‖e‖²)/N)
stays as `share_percent` and gives the suggested size h / (η_K/η̄)^(1/p); the worst elements
and `elements_above_target` use the plotted %, so the hint points where the plot is red.
Bracket example (Tet10, 9664 elements): overall 3.9 %, largest element 50 %.
`RunResults::error_estimate: Option<ErrorEstimate>`; new `ResultField::ErrorEstimate` (key
`error_estimate`, label "Error estimate (%)", no unit, nodal values) for MCP, the CLI and the
path diagram list; the app plot, hint and one-click mesh control are #305 (below). Solver:
`simplesim_solver::error_estimate(&SolveInput, &SolvedFields)` and, for verification,
`energy_error_against(&SolveInput, &SolvedFields, &dyn Fn(Point) -> [f64; 6])`. Recovery:
Tet4/Tri3 the averaged nodal stress (what the plots show); Tet10/Tri6 superconvergent patch
recovery (ZZ 1992), because averaging under-estimates more and more on quadratic elements
(effectivity 0.6 falling to 0.4 on the Lamé cylinder). Straight Tet4/Tet10 are integrated
exactly through nodal values and the reference mass matrix; curved Tet10 with a 36-point
collapsed Gauss rule (checked on all monomials to degree 4). Tests
`crates/simplesim-solver/tests/error_estimate.rs` (patch tests ~1e-15; Lamé plane strain,
axisymmetric and 3D: estimate falls over three meshes, effectivity in [0.8, 1.25]);
docs/BENCHMARKS.md section 10. Open: very coarse quadratic meshes over-estimate (effectivity
about 2 at 48 Tet10 on the Lamé tube), and a strip one element thick, where no patch can be
fitted, falls back to averaging and under-estimates (0.4).

**0.9.2 error estimate GUI (#305).** `Plot::ErrorEstimate` ("Error estimate (%)", unit `%`,
Advanced only, `is_advanced`), per element from `element_percent` (nodal values for the probe
from `nodal_percent`), colour range 0 to the largest; listed as an extra tick under Mesh
quality (`groups::EXTRA`, not in a folding group) and as "Error estimate" in the Plot menu
(`Action::Plot2d`). A run without an estimate: `unavailable_reason` says "Run again to see the
error estimate." Module `results::refine` holds the rules: `shows_hint(mode, overall)`
(Advanced above `DEFAULT_TARGET_PERCENT`, Simple above `SIMPLE_MODE_THRESHOLD` = 10 %),
`hint_text`, `refine_size` (median of the worst elements' `suggested_size` above the target,
3 figures), `refine_command` / `apply_refine` (one `SetMeshSettings` that adds a local size,
growth 1.3, on the hint's faces (3D) or edges (2D); a size already on exactly those faces is
made finer, not listed twice) and `highlight_shape`. The hint and the "Refine the mesh here"
button are drawn by `layout::error_estimate` in the Results tab (both modes, any plot); pointing at
the hint or the button (hover only, nothing persistent) marks the faces (`ResultsPanel::show_hint_faces`) and `results::draw_overlays` tints
them. Hint worked out once per results (`ResultsPanel::refine_hint`, 5 worst elements). The
one-line status strip is not used for the hint. Picture:
`SIMPLESIM_RESULTS_TAB=advanced SIMPLESIM_PLOT=error-estimate` (docs/screenshots/
0.9.2-error-estimate.png; add `hint` to tint the faces as on hover; `behind` or `below` turn the camera to see far-side or underside faces). The tint
(`reactions::draw_focus`) now skips triangles facing away (`reactions::faces_viewer`: a front face has a negative cross product on the y-down screen; tested with a real `Camera::view_proj`): it has no
depth test, so far-side faces showed through the part. `draw_overlays` also draws the tints before the colour bar, so a tinted face no longer paints over the bar (that was the stray triangle at the bar's edge).

**0.9.2 PDF report (#307).** New crate `simplesim-report` (core, mesh, solver and the new
dependency **krilla 0.8.x**, MIT OR Apache-2.0, owner OK 2026-12-20; no window needed):
`model` (`Document { title_page, blocks, footer }`, `Block::{Heading, SubHeading, Text,
Bullets, Pairs, Table, Picture, Check, Chart, Spacer, PageBreak}`, `Picture` RGBA, `Logo`
PNG/JPEG), `font` (bundled Roboto Regular, `include_bytes!` of the app's file; widths read
from its `cmap`/`hmtx` tables, `Metrics::clean` swaps a missing character for `?`), `layout`
(A4 pages, `wrap`, tables that repeat their heading row, pictures never split, headings kept
with their text, footer "Page n of N" on every page after the first; `Page::text()` gives a
page's text so tests need no PDF reader), `pdf` (`write_pdf`, `write_pages`: krilla, Roboto
embedded as a subset, document title/author/date in the metadata), `content`
(`build(&ReportInput) -> Document`, `Pictures`, `plot_stats`, `plot_name`; set-up with
material, fixtures and loads tables; mesh with element type, counts, quality, error estimate
line; results table of smallest and largest per ticked plot, reaction forces, pictures;
solve checks from `SolveChecks::lines` plus the error-estimate check (over 10 % warns);
design studies of the study that have run rows, as a table and a von Mises graph; notes) and
`headless` (`write_report(project, study, results, out, logo)`: runs `simplesim --report`
from the folder of the caller or `SIMPLESIM_APP` for pictures, else writes the text-only
report and says so; `solve`, `write_text_only`). App: `report_pictures` draws the part, one
picture per fixture and per load (only that item's symbols, `symbols_for_only`), the mesh
(style Mesh coloured by element quality) and one per ticked plot, with the window's camera
(headless: isometric) through `screenshot::render_image` and `draw_legend`; plots the view
cannot draw yet (components in a local system, radial/hoop/axial) are listed under "Not
included". 2D studies draw their results only (no set-up pictures). The Report window
(`layout::report_window`, button `qa.report` in the top row) edits `ReportSettings` through
`SetReportSettings` (text boxes commit on losing focus, ticks at once) and keeps the logo path
in `UiSettings::report_logo` (not in the project); Save as PDF runs on a thread and only
uses results that match the study (fresh). `simplesim --report out.pdf file.ssim [--study n]
[--logo f]`, `simplesim-cli report file.ssim out.pdf [--study n] [--logo f]`, MCP
`write_report` (`crates/simplesim-mcp/src/report_tool.rs`, headless set only). Tests:
`crates/simplesim-report/tests/report.rs` (bracket example: starts with `%PDF`, page objects =
laid-out pages, title in the metadata, texts per section, pdftotext when installed). Pictures:
`SIMPLESIM_REPORT=1` (docs/screenshots/0.9.2-report-window.png) and
docs/screenshots/0.9.2-report-page1.png (first page of a report made by `simplesim --report`,
rendered with `pdftoppm`, not a crate dependency). Open: a design study graph for materials
(the horizontal axis needs numbers); component plots in a local system once the results code
for them lands.

**0.9.1 Study manager link arrows (#275), file format 6.** New core module
`simplesim_core::links`: `CellLink { cell, from, to, colour }` (re-exported), stored in
`Project::links`; `COLOUR_COUNT` (8); `reconcile(&mut Project)` (drops links whose studies no
longer share the cell, keeps each sharing group a tree, adds links for unexplained sharing by
the stable rule: study order, each study linked from the one before it; new links get the
lowest free colour); `record(p, from, to, cell)` (called by `LinkCell` with the direction
given); `drop_stale`; `link_of(p, study, cell)` (incoming link first). `apply_command` calls
`reconcile` after every command, so undo/redo keep links. `FORMAT_VERSION` = 6;
`migrate_v5_to_v6` adds an empty list and `file::from_bytes` fills it by the stable rule for
files older than 6 (a v6 file only drops stale links). Frozen sample
`crates/simplesim-core/tests/data/format_v5_sample.ssim`; tests `tests/format_v6.rs`. Rule in
`docs/DATA_MODEL.md`. App: new `layout::study_links` (`colour(index, dark)`: Okabe–Ito hues
with a light-mode and a dark-mode shade, contrast >= 3:1 on both backgrounds, tested;
`cell_edge`, `COLUMN_GAP`, `arrow_curve`, `arrowhead`, `shapes`). The manager draws a coloured
edge on linked cells; arrows run from the facing column edge to just outside the target
column, painted behind the columns (opaque backgrounds; columns 28 pt apart), so they never
cross a cell's text and long hops show only in the gaps; `Mark::Linked` (the arrows-left-right mark) is removed and
a source-scan test keeps U+21C4 out of the app. Hover adds "Linked from X" / "Linked to Y".
Picture `docs/screenshots/0.9.1-link-arrows.png` (hook `SIMPLESIM_STUDIES=1` on a four-study
project).

**Key and mouse binding table (#278).** New module `simplesim_app::keys`. `ActionId`
(mouse: `Rotate`, `Pan`, `ZoomDrag`, `SelectAdd`; app: `New`, `Open`, `Save`, `Undo`, `Redo`,
`Help`, `Fit`, `View(StandardView)`, `ViewCube`, `ShortcutBox`, `NextPlot`, `PreviousPlot`,
`FoldWorkTree`, `FoldStudyManager`; `Tool(Action)` for every non-plot toolbar command and
`Plot(Plot)` for every plot). `ActionId::ordered()` is the fixed Settings-tab order (mouse
first, then the most-used keys, then the rest in toolbar order); `name()`/`from_name()`
(stored names; toolbar ones equal their `ui_help` ids), `label()`, `kind()` (`ActionKind::Key
| Drag | Click`), `is_advanced()`, `works_in(mode)`, `works_while_typing()`,
`default_slots()`. `KeyCombo { key, mods }` and `MouseCombo { button, mods }` with
`Mods::{None, Ctrl, Shift, CtrlShift}` (no Alt); `KeyCombo::from_egui(key, modifiers)` /
`MouseCombo::from_egui(button, modifiers)` capture a press and return `Err(plain message)`
for Alt (`ALT_REFUSED`) and Esc/Enter/Tab (`FIXED_REFUSED`); `Combo::{Key, Mouse}`;
`Slot::{Main, Second}`. `Bindings` (in `UiSettings::bindings`, stored as the differences from
the defaults; old files load with the defaults): `get`, `slots`, `keys`, `mouse`,
`label_for(action) -> Option<String>` (main binding, "Ctrl+Z" / "Right drag"),
`action_for(combo)`, `check(action, combo)` and `assign(action, slot, combo) -> Result<(),
String>` ("Ctrl+M is already used by 'Measure'. Change that one first."; nothing changes on
`Err`), `clear`, `reset(action) -> Result`, `reset_all`, `is_default`, `extras` /
`set_extras(MouseExtras)` (reverse wheel, zoom at cursor, speeds clamped to `SPEED_RANGE`
0.5–2.0), `camera_controls()`. A whole `Bindings` value can be swapped (profiles, #280).
`FIXED_CONTROLS` lists Esc, Enter, Tab, wheel, click, right-click and Alt+click for the
Settings tab (#279). Dispatch: `keys::dispatch::handle` (called from
`SimpleSimApp::shortcuts`) runs every key action; `dispatch::take(ctx, bindings, action,
mode)` consumes one action's key; `dispatch::allowed` holds the rules (exact modifiers; while
typing only Ctrl/F-key bindings of New/Open/Save/Undo/Redo/Help/Run; Space not while a widget
has focus; Advanced-only actions not in Simple mode). `view_cube::handle_keys` and
`shortcut_box::handle_keys` keep Esc and use `take`; `compare::view::handle_keys` keeps only
Esc. `ViewState::controls: CameraControls` (copied from the table each frame, also into each
Compare pane) drives rotate/pan/zoom drags, wheel and pinch, zoom anchor and Ctrl-click add in
`view3d::widget` and the 2D section edge picking. New app fields `work_tree_folded`,
`study_manager_folded` (not saved) with `toggle_work_tree()` / `toggle_study_manager()` (T and
M); the fold UIs (#269, #274) read them. Tooltips name the current key
(`ui_help::set_bindings`, `key_action`, `with_current_key`); toolbar menu items show the key at
the right; the quick-access search hint follows the S box key. S box rows are left to #281
(`label_for`). Source-scan test: no `Key::` outside `src/keys/` except Esc/Enter/Tab and the
tour's page keys (`tour/view.rs`). Default keys: `docs/UI.md` "Default keys". Behaviour
changes: modifiers must match exactly (Ctrl+right-drag no longer rotates; Shift+S is the
shortcut box's default second key, so the old habit still works).

**0.9.1 Smooth view changes (#273).** New module `view3d::glide`: `CameraGlide` (`begin`,
`hold`, `release`, `start`, `advance`, `stop`, `gliding`), `GLIDE_SECONDS` = 0.3, `between`,
`turn_between`. Z-up ends (screen-right level, as every standard view, cube pick and orbit)
glide as a turn about world Z plus a tilt about the level right axis, each the short way
(no horizon roll); other ends use the short-way slerp. Target moves linearly and the zoom
geometrically, with smoothstep easing. `ViewState`: `show_view` (now glides), `look_from(rot)`
(cube click: turn + fit, same end as F), `glide_to_fit` (F, Fit button; `zoom_to_fit` stays an
instant fit for new parts and section shapes), `glide_with(change)` (hot spot fly to),
`stop_glide`, `gliding`, `set_motion(smooth, now)` (set by the app each frame; views the app
does not drive, such as screenshots and tests, jump). `prepare` calls `update_camera(bounds,
aspect)` (fit, then glide). A pressed button, drag, wheel or pinch on the view
(`widget::stops_glide`) or a press on either cube (`CubeEvent::pressed`) stops the glide where
it is shown. Compare: `CompareState::show_view` / `glide_to_fit` / `stop_glide` /
`set_motion`; the shared 3D camera glides (`LinkedCameras::glide`, `advance_glide`), flat 2D
panes are refitted at once. Setting `UiSettings::smooth_view_changes` (serde default true) with
the switch "Smooth view changes" in the Settings window. Request-view (2D result face-on), new
parts and the section editor's alignment still jump.

**0.9.1 Key profiles (#280).** New `keys::profiles`: `built_in(name)` gives the SimpleSim / SolidWorks-like / Fusion-like / Ansys-like `Bindings` (each = SimpleSim defaults with that program's changes on top; a SimpleSim command whose key a profile takes loses it; `Bindings::set_slots` is the unchecked setter only this uses). `Profiles { asked, active, user: Vec<UserProfile> }` lives in `UiSettings::profiles` (serde default, so 0.9.0 files load as not asked): `is_modified`, `note_edit` (editing a built-in makes the unsaved copy name "X (my copy)"), `save`/`save_as`/`rename`/`delete` (own only, names checked), `switch_to`, `switch_with_answer(name, bindings, SwitchAnswer)` (the three answers of `PROMPT`; Save and switch saves "My keys", "My keys 2"…), `answer_first_start`. `layout::keys_tab::show(ui, &mut UiSettings)` draws the profile row first. `layout::profile_question` is the first-start modal; `SimpleSimApp::ask_profile` is set only in `SimpleSimApp::new` (not by `with_settings`, so tests and screenshots are never asked, and not while a tour starts). `view3d::dead_zone::LeftDrag` (`DEAD_ZONE` 4 pt) in `view3d::widget`: with rotate/pan/zoom on the left button a small press is a click, a larger one a drag that never picks (`ViewState::left_drag`). Hook `SIMPLESIM_PROFILE_QUESTION=1` (`screenshot_profile.rs`); picture `docs/screenshots/0.9.1-first-start-question.png`. Sources and per-profile tables: `docs/UI.md` "Profiles" and "Profile sources" (values come from search summaries of the vendor pages; see the trust notes there). No built-in profile uses left-drag rotate.

**0.9.1 Settings Keys and mouse tab (#279).** `layout::settings_window` now has tabs (General, Keys and mouse; the chosen tab is egui temp data). `layout::keys_tab::show(ui, &mut Bindings)` draws the tab: search, Print key list, Reset all, a grid of `ActionId::ordered()` rows (Mouse then Keyboard; key rows are capture buttons with a clear button, mouse rows are drop-downs of button + Ctrl/Shift; "Advanced" tag; Reset per row), the mouse extras (checkboxes, log sliders 0.5-2.0 with Reset) and `FIXED_CONTROLS` greyed (hidden while searching). `keys::capture` holds `KeysTabState` (search, waiting button, message; egui temp data), `rows`/`matches` (search by name or key) and `capture_events`; `capture::run` is called first in `SimpleSimApp::shortcuts` and takes the pressed key (and its text) out of the frame so no shortcut also runs; Esc cancels; a refusal leaves its plain message. `keys::print` makes the standalone HTML (`html`), writes it to the temp folder (`SimpleSim-key-list.html`) and opens it with the system opener (`xdg-open`/`open`/`cmd start` through `std::process`; eframe has no `links` feature here and no dependency was added). Hook `SIMPLESIM_KEYS=1` (`screenshot_keys.rs`); picture `docs/screenshots/0.9.1-keys-tab.png`. Tests: `keys/tab_tests.rs`.

**0.9.1 Study manager fold (#274).** New module `layout::study_fold`: `Summary::of(columns, active)` (count, active study number/name/results mark, `needs_rerun`) and `text()`; `fold_button` (caret at the left of the Studies heading, hover names the current key from the binding table), `folded_bar` (click to unfold). The folded manager is drawn in a separate bottom panel id (`study_manager_folded`, fixed `BAR_HEIGHT`) so the saved open height is not disturbed. Fold state is `SimpleSimApp::study_manager_folded` (not saved), toggled by `toggle_study_manager()` (key M from #278). Picture `docs/screenshots/0.9.1-studies-folded.png` (hook `SIMPLESIM_STUDIES=folded`).
**0.9.1 S box Recent and keys (#281).** `shortcut_box::RecentCommands` (kept in `ShortcutBox::recent`, not saved) records the used `Action` in `SimpleSimApp::handle_pending_action`, the one place the toolbar, keys (`keys::dispatch::run`) and the S box all end. `recent()` returns the last 5 not pinned (a command pinned under another name with the same action also counts as pinned). Rows show `Bindings::label_for`. Box body is now `shortcut_box::contents` (shared with the screenshot hook `SIMPLESIM_CUBE=sbox`, picture `docs/screenshots/0.9.1-s-box.png`). The quick-access search bar is still disabled ("coming later"), so nothing is recorded there yet; when it is connected it must set `pending_action`.

**0.9.1 Materials bands (#277).** New `layout::material_bands`: each starter-material category in the Materials tab is drawn on a full-width grey band, two greys that alternate (light and dark mode), square corners. A test checks that neighbouring bands differ and that normal, strong and weak text keep a contrast of at least 4.5:1 on both greys. Screenshot hook `SIMPLESIM_MATERIALS=light|dark` (`screenshot_materials.rs`) draws the tab alone; picture `docs/screenshots/0.9.1-materials-bands.png` (light left, dark right).

**0.9.1 Triad and plot buttons (#271).** `view3d::widget::triad_origin(rect, inset)` puts the triad `inset + 50` pt from the left edge; `ViewState::triad_inset` is set each frame from `layout::work_tree::right_inset(app)` (gap + current overlay width + frame, so folded, unfolded and editor/Measure open are all right; Compare panes keep inset 0). New `results::plot_buttons`: `step_plot(app, forward)` is the one code path for the arrow keys (`keys::dispatch`) and the ◀ ▶ buttons (single view: `ResultsPanel::step`; Compare: new `CompareState::step_plot`, same `cycle_order`, over the plots every ticked study has); `show` draws the pair right-aligned under the colour bar, hover text from `bindings.label_for(PreviousPlot/NextPlot)`. The colour bar now uses `legend::bar_area(area)` (a `BUTTON_STRIP` of 30 pt freed at the bottom) in the window and in Compare; exported pictures keep their old place. Screenshot: `SIMPLESIM_RESULTS_TAB=buttons` (with `--run`) also draws the tree, triad and buttons; picture `docs/screenshots/0.9.1-legend-buttons.png`.

**0.9.1 Top row and tree fold (#269).** The quick-access row shows `layout::quick_access::title_text` (file name plus `*`, no version; `document::window_title` still has it). `TreeStyle` and the `tree_style` setting are removed (old saved files still load: unknown fields are ignored; test in `settings.rs`). `layout::work_tree::overlay` is the only tree; a caret in its header and a `FOLDED_WIDTH` (18 pt) strip with a caret read and toggle `SimpleSimApp::work_tree_folded` through `toggle_work_tree()` (key T is in the binding table). An open editor or Measure always shows the full width. Screenshot hook `SIMPLESIM_TREE=folded|open` (`screenshot_tree.rs`); pictures `docs/screenshots/0.9.1-tree-folded.png` and `0.9.1-tree-open.png`.
**0.9.1 View cube stickers (#272).** Face names on the corner cube and the Space popup are
printed on the faces (`view_cube_sticker.rs`): the name's glyph mesh is carried onto the face
by the cube's own parallel projection, so it is the exact projected sticker, never mirrored on
a visible face. Fades between cos 0.5 and 0.15 (face normal · view), hidden below 0.15.
One font size for all six names, laid out at the final on-screen size so the widest fills 72 %
of the face width (crisp at any pixels-per-point), with a slight faux-bold second copy.
Picking and camera code unchanged. Screenshot hook `SIMPLESIM_CUBE=stickers` (drawn at two
pixels per point through the new `screenshot::draw_overlay_scaled`); picture
`docs/screenshots/0.9.1-cube-stickers.png`.

**0.9.1 Tree clicks and icons (#270).** New `layout::kind_icons` (one icon per fixture and load kind; the toolbar menus and the tree both read it; `TreeChild::icon`). New `layout::tree_clicks`: `click_item` / `click_row` start a `Flash` (about 1 s, `FLASH_SECONDS`) kept in `ManagerState::flash`; `tick` (called from the editors frame) adds the flashing faces to `view.selected_faces`, ends the flash and publishes the cell flash that `study_manager::draw_cell` reads through `cell_flash`. `open_row` does the double-click targets (Mesh editor, Materials tab via `Setup::material_focus` / `material_scroll`, Results, Properties). Double-click on a folder heading toggles once more, so the two clicks net one fold or unfold. Picture `docs/screenshots/0.9.1-tree-icons.png` (hook `SIMPLESIM_TREE=icons`). Face groups and 2D edge groups flash the Geometry cell (they belong to the part); 2D edge groups flash no faces (only face targets do).

**M9 — 0.9.0 test release** (version 0.9.0) is done. The owner tried it and sent the 0.9.1 fix
list. 1.0.0 is not prepared (owner decision 2026-12-19); the v1.0 tag box in `docs/ROADMAP.md`
M9 stays open.

M9 was GitHub milestone "M9 Release 1.0" (number 6): issues #241–#252; PRs #240, #253 (in #255),
#254–#259, #261–#266 (and this release PR). Owner decisions: open question 12 (2026-12-19), plus
two asked during M9 (2026-12-20): Gmsh smooths only bad curved elements (about 9x faster high
quality meshing; results move up to 0.8 % in the benchmarks, all in band; the full nightly passed
first), and egui's built-in Ubuntu font is replaced by Roboto (Apache-2.0).
- Polish: Plot menu fits the study, tooltips everywhere (#241/#242), negative hot spots (#243),
  2D iso lines (#244), moment balance check (#245), section view details (#246).
- Performance (#247): stage timings and a bit-for-bit compare tool (#257), faster ordering,
  pattern and assembly with identical results (#259), faster curved-element smoothing (#263).
- Autosave and crash recovery verified (#248/#262; hand checks `docs/RECOVERY_CHECKS.md`).
  A half-written autosave temporary file left by a kill is never offered and is deleted at
  the next start once 10 minutes old (#315).
- Portable zip with a Windows CI smoke test (#249/#264); About window, version in the title
  bar, third-party licences, new font (#250/#265); README and release notes (#251/#266).
- Checked by hand in the real window under Xvfb (release build of main): Start page with 8
  examples and the version in the title, the bracket example with its tour, a run (1.6 s) with
  the checks hover (forces, moments, solver accuracy with tick icons), Help → About SimpleSim,
  the Plot menu of a 3D study, hot spots "Most negative values" (−12.2 MPa = the legend minimum),
  and crash recovery (kill after autosave → restart → Restore brings back the set-up). Not tested
  here (Windows only): the zip on a real Windows PC, `%APPDATA%`, Task Manager, the update script
  downloading a real release.
- Decisions taken by Claude during M9 (recorded for the owner): PRs whose only conflict was the
  CHANGELOG were merged after a docs-only merge of main when the code had passed CI; the README
  uses full GitHub links (the zip has no docs folder).
- Open points for after 0.9.0: the licence list on the About page uses very small text; a
  restored project shows "Untitled*" in the title; the Recent list does not follow
  `SIMPLESIM_SETTINGS_DIR` (test-only setting); pins behind material on the kept side of a
  section are still drawn.

0.9.1 #276 (Results tab): new `results::groups` (`TOP_FOUR`, `PlotGroup` Stress/Displacement/Strain with `plots(dimension)` and `shown_in(mode)`, `cycle_order()`); `PlotCycle` now steps in `cycle_order` (von Mises, displacement, factor of safety, mesh quality, then the rest) and ticks mesh quality at first. `Plot::MeshQuality` is no longer advanced (Simple mode shows it in the tab, Plot menu, search and S box). The tab (`layout::results_tab`) draws ◀ ▶ before the plot name, the top four (criterion under factor of safety, poor-element count under mesh quality), then folded groups; Simple mode: Displacement group plus "More in Advanced mode". `layout::results_extra` sections Notes, Reactions, Hot spots start folded (Picked points open; folding is not remembered); `open_all_sections(ctx)` opens them for tests and the screenshot hook (`SIMPLESIM_RESULTS_TAB=…,open` and `…,advanced`). Pictures `docs/screenshots/0.9.1-results-tab-{simple,advanced}.png`. No file-format change. Simple mode shows no stress group at all (spec), so the 2D-only hoop/u/v stress plots are ticked only through the Plot menu there.

**README and release notes (#251).** `README.md` is written for users first (what SimpleSim does,
download, first steps, accuracy, AI assistant, updating, settings, licence); developer notes are at the
end. `RELEASE-NOTES.md` is the plain-English 0.9.0 test-release note (what it does, what is new, the
plan after 0.9.0, known limits, how to report). Docs only, no code. The README's links to `docs/` and its pictures are full GitHub links, because the zip has no `docs/`
folder. Pictures from `docs/screenshots/` load from `main`, so m9-start-page.png shows once this is merged.

**M9 — About window and version in the title (issue #250).** New `simplesim_app::about`
(`VERSION`, `BUILD_DATE` from `build.rs` / `SOURCE_DATE_EPOCH`, `SOURCE_URL`, `LICENSE_TEXT`,
`THIRD_PARTY_LICENSES`, `AboutState`, `filter_list`, `draw`). `HelpState::open_about`,
`shows_about`, `about_state_mut`; the Help list has an "About SimpleSim" entry under Tours
(`SIMPLESIM_HELP="about|words"` makes the picture `docs/screenshots/m9-about.png`).
`document::window_title` now gives "SimpleSim <version> – <file>[*]" (`title_with_version` for
tests). `THIRD-PARTY-LICENSES.txt` (repo root) is made from `cargo tree` by
`crates/simplesim-app/tests/licences.rs`; to write it again run
`SIMPLESIM_UPDATE_LICENCES=1 cargo test -p simplesim-app --test licences`. Tests fail when it is
out of date or a licence is not on the GPL-2.0-or-later allow-list. Font change (owner decision 2026-12-20): egui's default fonts (Ubuntu Font Licence, not
GPL-compatible) are off in the shipped program (`eframe` without `default_fonts`; `egui`'s
`default_fonts` is a dev-dependency only, so tests that use `Context::default()` still work).
`crate::fonts::definitions()` installs Roboto Regular 2.138 (Apache-2.0) and Hack Regular 3.003
(MIT) from `crates/simplesim-app/fonts/` (sources and licence files in its README). The
licence test now reads `cargo tree` (normal dependencies, so test-only features do not count)
and has no exception list. No OFL font is in the binary (egui's Noto Emoji and emoji-icon-font
need `monochrome_emoji_fonts`, which is off). Picture: `docs/screenshots/m9-font.png` (top: before, no run; bottom: after, with a finished run and the checks hover open;
bottom after). Open points: (1) A project is always open, so the title always shows "Untitled" or a file name.
(2) Characters the text fonts lack (check mark, warning sign, cross, arrow) are drawn as Phosphor icons through `crate::glyphs::glyphs` wherever core texts are shown; the test `every_character_in_a_window_text_is_in_the_font_chain_or_swapped_for_an_icon` scans the sources. (3) The build date is the day `build.rs` last ran (set `SOURCE_DATE_EPOCH` for a repeatable date).
**Recovery verified (#248).** `crates/simplesim-app/tests/recovery_process.rs`: the test program
starts itself as a child that runs `SimpleSimApp` (no window) and is killed (`Child::kill`);
cases: never saved, saved (user file bytes and mtime unchanged), Discard, Later, normal close
(`eframe::App::on_exit`), save, no changes. Runs on Windows and Linux in CI; the real window is
covered only by the hand-check list `docs/RECOVERY_CHECKS.md` (walked on Linux under Xvfb). New
API: `SimpleSimApp::start_recovery`, `SimpleSimApp::autosave` (now `pub`),
`recovery::configured_interval`; test-only env `SIMPLESIM_SETTINGS_DIR` (moves the settings
folder) and `SIMPLESIM_AUTOSAVE_SECONDS`. Fix: the restore question uses the project name.
Autosave never writes over a copy it did not write itself (numbered name `…-<hash>-2.ssim`).
Open: a restored project shows as "Untitled*" in the title.

**M8 — Examples and help** (version 0.8.0) is done.

M8 was GitHub milestone "M8 Examples and help": issues #214–#220, #222, #227, #235; PRs #213,
#221, #223–#226, #228–#234, #236, #237 (and the release PR). Owner decisions (open question 11,
`docs/UI.md` "M8"): examples ready to run; show-and-tell tours; Start page at every start
without a file; help window inside SimpleSim; tooltips with F1; Simple mode hides advanced
supports, loads and plots; the owner reviews tour and help texts in the program; one 0.8.0
release. Asked during M8: build a real line support first so the NAFEMS LE10 example matches
the test (#227).
- Examples (`examples/`, `simplesim_core::examples`, `simplesim-cli examples build`, #214/#233),
  Start page (#217), help window and 22 pages (#215), tooltips + Settings window + anchors
  (#218), tours (#219), Simple mode (#216), supports on 3D edges with file format 5 (#227),
  stress-component and displacement X/Y/Z plots (#235), cube below windows (#236), faster
  PR-level benchmark run (#222), bridge connection check (#221).
- Checked by hand in the real window under Xvfb: the Start page at start, an example opening as
  an unsaved copy with its tour, tour Next with the arrow on Material, a tooltip with "F1: learn
  more", F1 opening the Supports page, Simple-mode Fixture menu, a run of the bracket example,
  the Help window above the corner cube and the cube still turning the view.
- Decisions taken by Claude during M8 (recorded here for the owner): "New from STEP…" asks for
  the file first and keeps the Start page if cancelled; the stress-component plots are Advanced
  only (displacement X/Y/Z show in Simple mode); the example pictures are read by a small PNG
  reader in the app; the PR-level benchmark test runs cases side by side in separate processes
  (same gates); the LE10 example uses the benchmark's steel (E 210 GPa, ν 0.3), not a library
  material.
Pictures: `docs/screenshots/m8-*.png`.

Bench time (#222): the pull-request test runs each case in its own `simplesim-bench run
--level pr --case NAME --json FILE` process, 2–4 at a time (each process has its own Gmsh), and
joins the reports; same records and gates as one run (tests
`cases_side_by_side_give_the_same_records_as_one_run` and, by hand,
`the_whole_pr_level_side_by_side_matches_one_run`). Here 64 s (loaded) / about 52 s (idle) →
17.5 s (idle). The CLI and scoreboard keep one process (times stay comparable). No case moved
to nightly; no band, reference or gate changed.
Bridge fix (M8, after #213's flaky run): before a tool call on an older connection the bridge
sends its own ping (`id: "simplesim-bridge-probe"`, answer not passed on); if that gets no
answer it reconnects (replaying `initialize`) and sends the call there. The restart test was
racy because a socket can still take a write after the window closed it (e.g. its descriptor
was copied into a process another test started); fake windows in the bridge tests answer the
probe without counting it.

M9 #244 (iso lines in 2D studies): `view3d::iso::IsoMode::Lines` (hook `SIMPLESIM_ISO=lines:LEVEL`), `IsoOverlay::lines` (segments in mm) and `iso_line_vertices`; `iso::apply` calls `simplesim_core::iso::iso_lines` (no second contouring routine), keeps the plot whole and returns the overlay; a non-2D mesh (the spun and the thick view) gives the plain error "Lines are drawn on the flat 2D view only…" (lines are NOT drawn on the spun view, by decision). Lines are on the original shape: `ViewState::drawn_scale` returns `None` for Lines as for the surface. Drawn with the outline line pipeline (thin, dark) over the surface; `widget.rs` adds them to the line buffer. Panel: fourth choice "Lines at the level" (enabled for 2D only; the iso surface stays 3D only), `Model::lines` for the note "No line at this level". Tri6 elements: `iso_lines` splits each into 4 straight-sided pieces through the mid-edge nodes and takes linear crossings on their edges, so the lines are exact for the piecewise-linear field of those pieces and differ from the full quadratic interpolation by a small share of the range (the test bounds it at 5 % of the range on the plate with a hole; the lines get finer with the mesh). Runs on the UI thread (no new threads). Not saved, not a command. Help page iso-clip, tooltips, picture `docs/screenshots/m9-iso-lines-2d.png`. Tests: `view3d::iso` (linear field exact, empty outside the range, 3D mesh refused, original shape) and `layout::iso_panel` (real egui click on the Lines choice; note texts; a real Gmsh run of `examples/plate-2d.ssim` with the line points read back through the sub-triangles to 1e-9 of the range, and through the Tri6 shape functions within 5 %). Used the plate-with-a-hole example (not kirsch-2d or LE1-2D).
M9 #243 (hot spots, largest or most negative): `results::hot_spots::{offers_choice, effective_extreme}` and `HotState::chosen: Option<Extreme>` (view setting, not saved, not a command); `hot_spots::list` takes the `Extreme`; `signed_hint` is gone (the choice replaces it); `ResultsPanel::hot_extreme`. The list cache key holds the end. Choosing the other end clears the pin (its row number would point at another place). Plots that never go negative and the factor of safety ignore the choice. P3 and E3 now offer it too (their default end is still the most negative). The AI subject (`agent::ask`) follows the end shown. MCP `hot_spots` (`smallest`) and the CLI already had the choice; their defaults are unchanged. UI ids `results.hot-largest`, `results.hot-negative`; hook word `negative` for `SIMPLESIM_RESULTS_TAB`. Picture `docs/screenshots/m9-hot-spots-negative.png`. Tests: `layout::results_extra` (real clicks through the registered button anchors) and `results::hot_spots`.
M9 #241 (Plot menu fits the study): `SimpleSimApp::plot_dimension()` (kind of the latest results,
else of the active study) feeds `toolbar::items_for(items, mode, dimension)` / `toolbar::fits_study`
and `shortcut_box::{commands_in, matches, pinned}(.., dimension)`; the rule is `Plot::applies_to`
(no new list). Simple-mode hiding and the "More in Advanced mode" note are unchanged. The Studies
heading has 4 points of room above it (`study_manager::show`). Tests: `layout/toolbar/plot_menu_tests.rs`
(real pointer click on Plot, drawn text read back), `results_tab` tick-list test. Pictures:
`docs/screenshots/m9-plot-menu-3d.png`, `m9-studies-heading.png`. Open: the heading test checks
a margin (the cut shows only with the real window's layout), not the cut itself.

M9 #242 (tooltips everywhere): the table entries for the set-up editors, face menu, Measure, Compare
bar, Materials tab, Diagram window and Results-tab small buttons are in `ui_help/more.rs`
(`more::TABLE`, ids in `more::ids`); `ui_help::info` and the new `ui_help::all()` look in both
tables. `editors::header(ui, title, verdict, HelpArea)` takes the help area (OK opens that
page with F1; `HelpArea::ok_id`). State-dependent texts use `meta_text` (2D mesh elements,
2D "Re-run at high quality"). Tests: `ui_help/tooltip_tests.rs` (real hover + F1 over the Force
editor's OK, a Compare-bar button and the Results-tab "More" button; tooltips off; a scan
that fails if an `on_hover_text` call returns in those files, with an allow-list of 7 data texts:
property hints, graph note and read-out, a material's source, the safety-criterion hints).
Picture: `docs/screenshots/m9-editor-tooltip.png`. Open: buttons that never had a hover text
(for example Fewer in the hot spots, most editor radio buttons) are not in the table yet.

M9 #246 (section view details): pins: `results::maxmin::is_cut_away(results, node, deform,
section)` and `maxmin::visible_pins(pins, results, deform, section)`; `maxmin::draw` and
`hot_spots::draw_pin` skip a node on the cut-away side (`SectionPlane::keeps` with
`CLIP_TOLERANCE`, as the probe does). Only the plane side is tested; a pin on the kept side that
is behind other material is still drawn (as before; pins were never occlusion-tested). The
Results tab lists are unchanged. Mesh lines: `slice::slice_mesh_lines` (segments where the plane
cuts the faces of the corner tetrahedra, each shared face once, both ends set exactly on the
plane), `ResultsSurface::cut_line_vertices`, `Renderer::set_cut_lines` (own pipeline, vertex
shader `vs_cut_line` pulls them 2e-4 of the clip depth towards the viewer so they win against
the cut face; made with the cut face, only in Mesh style). A quadratic element's cut is the
straight-sided corner tetrahedron, like the mesh edges drawn on the surface. Wireframe + section:
`scene::wireframe_fill` marks the unselected triangles with `WIRE_HIDDEN_TINT` (alpha 5) instead
of dropping them; `shader.wgsl` discards them from the front (and without a section) and draws
their back faces in the neutral cut colour. 2D axis: `section2d::axis_segment(computed)` and
`section2d::dash_dot(a, b)`; the flat view already drew a dashed axis (the STATUS note was out of
date), now dash-dot (12, 4, 2, 4 points). Pictures: `docs/screenshots/m9-section-mesh-lines.png`
(bracket, Mesh style, section Y), `m9-axis-2d.png` (the vessel example). Tests: `results/
tests_section_pins.rs` (needs Gmsh), `view3d` tests for the lines, the wireframe cut face and the
axis.

M9 #245 (moment balance check): `simplesim_core::run::SolveChecks::moment_balance:
Option<MomentBalance>` (`reference`, `applied`, `reaction`, `scale`; `MomentBalance::imbalance()`
= |applied + reaction| / scale), `SolveChecks::moment_ok()`, `MOMENT_BALANCE_LIMIT` = 1e-3 (as
the force check); `all_ok()` includes it; `lines()` puts "✓ Moments balance (x %)" / "⚠ Moments do
not balance (x % off). Check the loads that turn the part (torques, remote loads, bearing loads)
and the supports." right after the unchanged force line (so a free-parts line is now 4th in 3D and
plane 2D). Solver: `checks::MomentTerms`, `checks::moment_balance(terms, reference, plane)`,
`checks::box_centre`. Reference = centre of the mesh bounding box (2D: of the 2D mesh, in its
plane): every arm is at most half the part's diagonal wherever the part sits. Applied = nodal loads
(all kinds incl. flexible remote) + rigid remote (p − c) × F + M; reaction = constrained-direction
reactions (fixtures, rollers, hinges, prescribed movements, edge supports, the inertia-relief hold
points) + spring forces (elastic supports, soft springs) + the inertia loads (they count with the
reactions, as in the force check). Scale = Σ |r × f| over every term + |M| of rigid remote
moments. Plane 2D: the moment about the section normal only, reported along the normal in world
axes; axisymmetric: `None` (no line; ring loads have no moment about the axis). Not saved
(`SolveChecks` is not in the project file), so no format change. The existing
`SolvedFields::applied_moment`/`reaction_moment` (about the origin, 3D) are unchanged. Tests:
`checks` unit tests (hand-worked bracket, a dropped reaction flagged, rigid remote term),
`tests/moment_balance.rs` (cantilever F L, own weight W L / 2, tube torque / remote moment −T,
remote cantilever F (L + d), a fixture left out of the sum flagged), the 2D tilted cantilever,
`common::moments_balance` asserted in the existing tests of every load and support kind
(imbalance < 1e-8), and `simplesim-bench/tests/moment_balance.rs` (Gmsh: `cantilever`,
`torsion`, `torsion-remote`, `remote-cantilever`, Tet10 and Tet4, reaction moment vs statics to
1e-6). Benchmarks and scoreboard unchanged (the check adds no value to the records). Open: the
bench report does not record the moment imbalance (only the force balance), and the statics
citation (Beer & Johnston) is from memory, to be checked.

**M9 — Release 1.0 (first part)** ended with the 0.9.0 test release (above). Owner
decisions: open question 12. Performance note (2026-12-19): the solve (sparse Cholesky, faer)
uses all cores; meshing (Gmsh), building the equations and stress recovery use one core (owner
decision: no multi-core changes).

Curved-element smoothing (owner decision 2026-12-20, #247 part 3, `simplesim_mesh` `volume.rs`
and `section.rs`): Gmsh smooths only the bad curved (Tet10/Tri6) elements
(`Mesh.HighOrderOptimize` 1, was 2). Meshing a 475 000-unknown bracket goes from about 41 s to
4.6 s. The mesh changes, so results move a little (33 of 198 PR-level benchmark numbers, up to
0.8 %), all inside their bands. Owner condition: the full nightly run must pass every band.

M9 #247 (performance, part 1: measuring). `simplesim_core::timing`: stage timings, off unless
`timing::start()` is called on the run's thread (`timing::Stage::begin(name)` / `.end()`,
`timing::time(name, f)`, `timing::add(name, seconds)`, `timing::is_on()`, `timing::finish() ->
Vec<(&str, f64)>`); stages in `simplesim_mesh::mesh_part` / `mesh_section` (and Gmsh's own
step times read from its log, `volume::gmsh_log_stages`), `simplesim_solver` (assembly, order,
pattern, factorisation, recovery) and the app's first picture (`SIMPLESIM_TIMINGS=1 simplesim
--screenshot out.bmp --run file.ssim` writes the table to the error output).
`simplesim-bench stages [--model NAME --index N | --case NAME --size S [--draft]] [--repeat N]`
prints one run's stages (best of N) as a Markdown table (`simplesim_bench::stages`);
`simplesim-bench compare before.json after.json [--max-relative X]` compares two reports
(`simplesim_bench::compare::compare`, `Comparison::passes`): runs, counts, failures, force
balance, every measure's value, error, reference, source and component, every gate (gated,
passed, each check's band name, result and detail), and the draft-against-high-quality rows;
runs or gates missing or twice are reported. Not compared: `info` and `speed` (date, machine,
times). Exit 1 on any problem, or when a number differs (beyond X if given; default bit for
bit). The PR benchmark run before and after this change: 530 numbers, all equal to the bit.

Measured here (4 cores shared with two other builds, best of 2), bracket Tet10 medium (475 155
unknowns) and the 2D Kirsch plate Tri6 fine (60 300 unknowns):

| Stage | bracket 3D | Kirsch 2D |
|---|---:|---:|
| read the part and its faces (set-up) | 0.22 s | 0.11 s |
| Gmsh generate (all) | 41.2 s | 0.25 s |
| — of which 3D volume / 2D surfaces / 1D | 1.91 / 0.31 / 0.01 s | |
| — second-order (mid-edge) nodes | 1.41 s | |
| — **curved nodes, elastic analogy (`Mesh.HighOrderOptimize` 2)** | **36.7 s** | |
| — optimisation of tetrahedra / curved nodes | 0.22 / 0.34 s | |
| read nodes and elements from Gmsh, convert, edge lines | 0.07 + 0.11 + 0.05 s | 0.01 s |
| equation order (nested dissection) | 2.47 s | 0.13 s |
| matrix pattern | 0.81 s | 0.04 s |
| element matrices | 0.33 s | 0.02 s |
| add element matrices into K | 1.96 s | 0.04 s |
| symbolic factorisation (faer) | 0.94 s | 0.02 s |
| numeric factorisation (faer, all cores) | 13.3 s | 0.21 s |
| forward and back substitution (faer) | 0.57 s | 0.01 s |
| stress recovery and reactions | 0.34 s | 0.01 s |
| app: plot values, results surface, vertices, buffers, first picture | 0.19 s in all | |

Our own one-core steps add up to about 6.5 s of the bracket's ~62 s; Gmsh's elastic analogy for
the curved Tet10 nodes is about 60 % of the whole run. Changing that Gmsh option changes the mesh;
the owner chose it on 2026-12-20 (curved-element smoothing, above).

M9 #247 (performance, part 2: one-core speed-ups, results identical to the bit). `SymCsc::pattern`
now takes the node graph that the ordering already made (`pattern(&graph, &eq, n_eq, &extra)`) and
writes each column straight into the compressed arrays (each column of a node is a tail of one
sorted list); `scatter` finds each node's rows of a column with one search (the next rows follow;
the next column of the same node reuses the index, checked); `ordering::nested_dissection` builds
each piece's own graph once (`Piece`, positions within the piece) for its components and all
27 trial cuts, and sorts on per-axis coordinate arrays. The old routines stay as test references
(`SymCsc::pattern_reference`, `scatter_reference`, `ordering::reference`); tests compare them
on random meshes and frames: same pattern, same K and right-hand side bits, same node order.
Bracket Tet10 medium, best of 2 back to back (loaded machine): nested dissection 2.37 → 2.10 s,
pattern 0.79 → 0.20 s, adding element matrices 1.92 → 1.40 s; our one-core steps about
5.9 → 4.6 s. Same results: PR benchmarks 530 of 530 numbers equal to the bit (`compare`); the bracket medium
CSV export (every node, every field) byte-identical. Not done (would change round-off or the
mesh): adding elements in equation order for memory locality, a different ordering, the Gmsh
elastic-analogy option. Measured with `HighOrderOptimize` 1 instead of 2 (not committed): bracket
medium meshing 41 s → 4.6 s, but 33 of 198 PR benchmark values move, by up to 0.8 % (sphere
coarse hoop stress, error 3.56 % → 4.34 %; others improve); an owner decision.

M8 #235 (stress component and displacement X/Y/Z plots): nine new `results::Plot` variants
(`StressX|Y|Z`, `StressXY|YZ|ZX`, `DisplacementX|Y|Z`), listed in `Plot::ALL` (now 37). Values come
from `Plot::result_field()` -> `ResultField::values`, the same nodal numbers MCP `sample_points`
reads (no second recovery). Stress components: 3D only, advanced (`is_advanced`); displacement
X/Y/Z: 3D and plane studies (not axisymmetric), Simple mode. Compare shows "Max · Min" for these
(`Plot::is_signed_component`). Hook values for `SIMPLESIM_PLOT`: `ux uy uz stress-x|y|z sxy syz szx`.
CSV/VTU already held all components. Tests: `results/tests_components.rs`. Open: hot spots list
only the largest positive values (a hint points to the Min pin); displacement X/Y/Z for
axisymmetric studies not offered.

M8 #215 (help window and offline help pages): `crate::help` (`help::PAGES: &[(id, title)]` with
the 22 page ids, `help::page_exists(id)`, `help::page_source(id)`, `help::page_title(id)`,
`help::search(query) -> Vec<Hit { id, title, line }>`, `help::FIRST_PAGE`), `help::render`
(`parse`, `parse_inline`, `Block`, `Span`, `draw`: headings `#`/`##`, paragraphs, `-` lists,
bold, code, `[text](page-id)` links; anything else stays plain text), `help::HelpState` as
`SimpleSimApp::help`, and `SimpleSimApp::open_help(page_id)` (an unknown id opens
`getting-started` and writes a note in the status line). The pages are Markdown files in
`crates/simplesim-app/help/<id>.md` (`include_str!`). Help button (question mark, after
Settings) in the quick-access row and F1 (opens `getting-started`; the tooltips issue #218
calls `open_help` for "F1: learn more" on a hovered button). The window is resizable, keeps
its size, and has the page list and search box on the left and Back above the page. Pictures
without a window: `SIMPLESIM_HELP="supports|soft springs" simplesim --screenshot out.bmp
file.ssim` (page id, then search words); picture `docs/screenshots/m8-help.png`. The accuracy
page quotes the scoreboard of 2026-12-19 (docs/SCOREBOARD.md: 42 of 42 gated quantities in
their bands; cantilever tip 0.86 % with high quality elements, 32.27 % draft at the automatic
size). Open points: the help text must be updated when #216 (Simple mode) changes what Simple
hides; the units page says the window has no switch for the display units (true today);
Scale and Transparency buttons are greyed and left out of the pages.

M8 #219 (guided tours, show and tell): `crate::tour` (`mod.rs` engine, `data.rs` files, `view.rs`
box). One JSON file per example in `crates/simplesim-app/tours/<example-id>.json`
(`{id, title, summary, steps:[{target, text}]}`; `target` is a `ui_help` id, `"viewport"`,
`"right-panel"` or null for a centred box). `build.rs` lists the folder, so the tour of a new
example (NAFEMS LE10 later) is one new file; a test fails for a manifest example without one.
`tour::start_for_example(app, id) -> bool` starts a tour at step 1; `app.tour: TourState`
(`start`, `go_next`, `go_back`, `close`, `current`). `tour::frame(app, ctx)` runs after the panels and
reads `ui_help::anchor`; a target that is not drawn (Simple mode, closed panel) gives a centred
box with "(this button is not shown now)". Keys (Esc, right arrow / Enter, left arrow) work only
while the pointer is over the box (`tour::keys` runs before the window's shortcuts; focus on a tour
button is released when the pointer leaves). A tour changes nothing in the project and does not
move the camera. Opening an example (`open_example`) starts its tour; opening any other project
ends it. The help window has a "Tours" entry above the pages; "Show me" goes through
`request_start_action(OpenExample)` ("Save changes?" first). Open point: the NAFEMS LE10 tour is
one new file `tours/<id>.json` once its example is on main. Pictures:
`docs/screenshots/m8-tour-*.png`.

M8 #218 (tooltips, F1 help and button anchors): `crate::ui_help` has one table
(`ui_help::TABLE: &[UiInfo { id, tooltip, help_page }]`, `ui_help::info(id)`) for the toolbar
commands and menus, every plot, the quick-access row, the heads-up buttons, the right-panel
tabs, the work tree rows, the study manager, the Results plot name, the 2D shape panel and the
Agent status line. `UiId` is a `&'static str`; the ids that are not commands are the constants
in `ui_help::ids`, a toolbar command has `ui_help::action_id(Action)` and a plot
`ui_help::plot_id(Plot)`. At each button: `ui_help::meta(ui, response, id)` (or
`meta_text(ui, response, id, Some(text))` for a state-dependent text such as "Undo: Add
force") shows the tooltip with "F1: learn more" under it, remembers the button's rectangle and
what the pointer is over. Tours: `ui_help::anchor(ctx, id) -> Option<Rect>` is the rectangle
drawn in the current frame (None when not drawn: Simple mode, a closed menu, another tab);
`ui_help::register(ctx, id, rect)` does the same for an area. The window clears the anchors
first thing each frame (`ui_help::set_tooltips`). F1 over a button opens its page
(`ui_help::hovered_help_page`), elsewhere `getting-started`; it works with tooltips off.
Settings: the gear in the quick-access row now opens a small Settings window
(`layout::settings_window`, `SimpleSimApp::settings_open`) with "Show tooltips"
(`UiSettings::show_tooltips`, on by default, personal). A disabled button keeps its own
"why it is grey" hover text. Not yet in the table (they keep their own hover texts): the
set-up editors, Measure, Compare bar, Materials tab, Diagram window, the small buttons inside
the Results tab. Picture `docs/screenshots/m8-tooltip.png`.

M8 #227 part 2 of 2 (the editor): the Fixed support and Prescribed displacement editors pick
faces or CAD edges (`editors::part_edges`: `EdgeReader` in `Setup::part_edges` reads
`simplesim_mesh::topology` on a thread and hands the 3D view the Measure overlay without
corners; `part_edges::{frame, picked, target_of, edges_of, draw_picked}`, `HINT` "Click faces
or edges", `PICK_SOMETHING`, `NOT_BOTH`; `Editor::edge_picks()`; `FixtureEditor::edges` and
`FixtureKindEditor::edges` with `picks_edges()`). `ViewEvent::MeasureClick` has `hide` (Alt),
so Alt-click still hides a face while edges are drawn. Symbols along the edge (start, middle,
end from `Part::edges`). Screenshot hook `SIMPLESIM_EDITOR=edge` (a set movement Z = 0 on the
longest edge nearest mid-height, side view, edges drawn): `docs/screenshots/m8-edge-support.png`
(LE10 from `simplesim-bench save --case nafems-le10`). App tests drive the same click event
the 3D view sends (`editors::part_edges::tests`). A part from a format 4 file (no
`Part::edges`): edges are read from the stored STEP bytes and can be picked; the editor shows
`part_edges::OLD_FILE_NOTE` (symbols appear after "Replace with a newer STEP file…").
M8 #217 (Start page): the Start page fills the 3D view area (`layout::start_page::show`, drawn
instead of `layout::viewport::show` while `app.start.open`). It is open at every start without a
file (`SimpleSimApp::new` closes it when a file is given), the Home button toggles it
(`toggle_start_page`), Esc closes it. State and button logic: `crate::start` (`StartState`,
`ExamplesList::{Ready, NotFound, Broken}`, `load_examples`, `StartAction`,
`request_start_action` (asks "Save changes?" through `Discard::Start` only when the project has
changes), `open_recent`, `open_example(id)`, `install_document`). `Document::from_example(project,
title)` is an unsaved copy named "Title (example)" (no path, counts as changed). Recent list:
`UiSettings::recent_projects` (`RecentProject { path, when }`, `note_recent`, `remove_recent`,
`MAX_RECENT = 8`), noted on open and save. Card pictures are read by `crate::png_picture::decode`
(ordinary 8-bit RGB/RGBA PNGs without interlacing; no new dependency). Hook for the tours issue: the one-line stub
`SimpleSimApp::start_tour_for_example(&mut self, id)` in `start.rs`, called after an example
opens. Later clean-up: one shared inflater (core `test_png.rs`, app `png_picture.rs` and core `deflate` tests hold separate copies of the tables). "New from STEP…" asks for the file first, so a cancelled dialog leaves the page and project as they were. Open points: the 3D-view export is not blocked while the page is open; the page has no
tooltips yet (#218).
Picture: `docs/screenshots/m8-start-page.png`.

Fix after #230 (nightly regression): the twisted-beam STEP (a loft) also holds its 19
section outlines as free curves; Gmsh meshes them with line elements whose nodes no
tetrahedron uses, and the new edge-line reading refused the whole mesh. Now only the curves
bounding the solid's faces are part edges and get edge lines (`import::solid_curves`), edge
lines are built leniently (an odd curve is left out, never a mesh failure), and the solver
refuses, naming the edge, a support on an edge without mesh segments (no used edge is
dropped silently). `mh-twisted-*` pass their nightly gates again with the same numbers. The fixture
editor's edge overlay reads `simplesim_mesh::solid_topology` (only the solid's curves and
corners), so loose curves are never offered; the Measure tool keeps `topology` (every curve).

M8 #227 part 1 of 2 (supports on 3D edges, a line support; file format **5**): core, mesher,
solver, file format, MCP and benchmark.
- Core: `PartEdgeId(u32)` (the CAD reader's curve number), `PartEdge { id, kind: EdgeKind,
  length, start, end, midpoint, fingerprint }`, `Part::edges: Arc<Vec<PartEdge>>` (serde
  default; empty = not known), `Part::edge(id)`, `Target::PartEdges { part, edges }`.
  `Command::AddPart` and `Command::ReplacePartGeometry` take `edges: Vec<PartEdge>` (serde
  default). Validation: edge ids must be on the part when its edges are known; only
  `FixtureKind::Fixed` and `Displacement` may hold edges
  (`simplesim_core::validate::edge_kind_problem(&FixtureKind) -> Option<&str>`); loads and
  mesh controls on part edges are refused; an empty edge list warns "needs edges"; the
  inputs hash adds `TargetKey::PartEdges` (sorted, deduplicated; other hashes unchanged,
  tested on the frozen `format_v4_sample.ssim`). Re-import: `reimport::match_edges(old,
  new) -> EdgeMatch` (fingerprint, then same kind, midpoint within `POSITION_TOLERANCE` ×
  part size, `LENGTH_RATIO_LIMIT` = 2), `ReimportReport::edges_changed: Vec<EdgeChange>`,
  and `reimport::plan` now takes the new `&StepFile` and `&[PartEdge]` too (a part without
  edge facts keeps its edge ids only for the identical file).
- Format 5: `migrate_v4_to_v5` gives every part `edges: []`. Sample
  `crates/simplesim-core/tests/data/format_v4_sample.ssim` (frozen, written by the v4 code).
- Mesher: `ImportedPart::edges` (kind from the Measure tool's circle test, OpenCASCADE length,
  ends and mid-parameter point, `edge_fingerprint`), `FeMesh::edge_lines: BTreeMap<PartEdgeId,
  Vec<[usize; 2]>>` from Gmsh's line elements (checked to be element edges); Tet10 mid nodes
  come from the tetrahedra, as for faces.
- Solver: a fixed support or set movement on `Target::PartEdges` holds every node of the edge
  lines (Tet10 mid-edge nodes too) with the same nodal constraints as on faces; reactions and
  checks include it; other kinds are refused in plain words.
- MCP: `add_fixture` takes `edges` (headless and live suggestion; not together with faces);
  `project_info` lists each part's `edges` (id, kind, length, start, end, midpoint, with units).
- App (only what the model needs): imports and re-imports pass the edges on
  (`import::add_part_with_edges`); the work tree says "on 2 edges" / "needs edges".
- Bench: `Case::part_edge_fixtures: Vec<PartEdgeFixtureSpec>` with `PartEdgePick::CurvedOnPlane`
  and `case::resolve_part_edges`. `nafems-le10` now holds EE' with "No Z movement on the line
  EE'" (an app edge fixture) instead of `extra_constraints` (which LE3 and tests still use).
  Same nodes (tested against `cases::line_support`), bit-identical displacements and sigma_yy
  at D on the coarse Tet4 and Tet10 meshes; gate, band and -5.38 MPa unchanged. Nightly
  numbers before and after are in the PR. `simplesim-bench save --case nafems-le10` now works.
- The seven `examples/*.ssim` are rebuilt in format 5 (`simplesim-cli examples build
  examples`; only the version and the parts' edges change). The LE10 example follows (below).
- Nightly LE10 Tet10 coarse is not repeatable run to run, also on `main` (-5.5697 to -5.5733
  MPa in three runs: Gmsh's second-order optimisation of that mesh varies); on one mesh the
  edge support and the old constraints agree bit for bit.
- Open: a project from a format 4 file has no edge facts until its part is re-imported, so
  `project_info` lists no edges for it (ids are then not checked).
M8 #214 (seven examples, ready to run; no Start page yet): `examples/` at the top of the
repository holds `examples.json`, `<id>.ssim` and `<id>.png` (about 320 x 200, a run, made with
`simplesim --screenshot --run`) for `bracket`, `plate-with-hole`, `shaft-torsion`,
`pressure-tube`, `two-study-compare` (bracket, studies "Steel" and "Aluminium", only the material
differs), `plate-2d` (plane stress) and `vessel-axisymmetric`. Manifest rows:
`{ id, title, summary, file, picture, kind }`, `kind` = `"3D"`, `"2D plane stress"`,
`"2D axisymmetric"` or `"Compare"`. Core: `simplesim_core::examples::{Example, ExampleKind,
load_manifest(dir) -> Result<Vec<Example>, String>, examples_dir() -> Option<PathBuf>,
examples_dir_for(exe), MANIFEST_FILE}`; `Example::{file_path(dir), picture_path(dir)}`.
`examples_dir()` is `<exe dir>/examples` when it holds `examples.json`, else (run from a Cargo
`target` folder) the repository's `examples/`. `load_manifest` errors are plain English (list
missing, not valid JSON, a listed file missing). The `.ssim` files are made by
`simplesim-cli examples build <out-dir> [--source <dir>]` (new `simplesim-cli/src/examples.rs`):
each example is a script `crates/simplesim-cli/examples/scripts/<id>.json` (the usual `run`
steps, plus the new step `{"step": "add_library_material", "name": "<library name>"}`) run on a
new project named after the title; STEP files: `bracket.step`, `plate_with_hole.step`,
`tube.step`, `shaft.step` and `vessel.step` (the last two are new, made with Gmsh's OCC kernel by
`simplesim_mesh::testing::{cylinder_step, vessel_step}`; the ignored test
`tests/make_example_step.rs` makes them again).
Building twice gives identical files (zip timestamps are fixed); a PR-level test also compares
the build with the committed files, so `examples/` cannot go stale (after changing a script or
STEP file run `simplesim-cli examples build examples`, then remake the pictures). Meshes:
Tet10 / Tri6 at fixed sizes. Run times (release, a cloud PC; mesh + solve, CLI `solve`): bracket 2.4 s, plate with a hole 5.0 s,
shaft 2.1 s, pressure tube 2.9 s, steel or aluminium 2.6 + 2.5 s, plate (2D) 0.3 s, vessel 0.2 s.
Nightly (not PR level): `cargo test --release -p simplesim-cli
--test examples -- --ignored` (a step of `nightly.yml`) runs every study and checks every solve
check is OK and prints the times. Packaging: `scripts/package.ps1` copies the whole `examples/`
folder (and `bracket.step`); the latest and release workflows check `examples/examples.json` is
in the package. `bracket_setup.json` now picks faces (the old follow-up, #68). M8 LE10 example (#227): `nafems-le10` is the 8th example (kind "3D", title "NAFEMS LE10 thick plate") with the true NAFEMS supports: rollers on x = 0 and y = 0, no X or Y on the outer curved face, no Z along the line EE' (`verification/models/nafems_le10_split.step`), 1 MPa on the top, the benchmark's steel (E 210 GPa, nu 0.3), Tet10 130 mm. New script step `add_part_edge_fixture` (`{study, name, part, curved_on_plane: {normal, offset, centre, farthest}, kind}`: the curved edge on a plane farthest from / nearest to a point, as the bench's `line_ee`; no edge numbers). Result at D (2000, 0, 300): -5.348 MPa against the NAFEMS -5.38 MPa (0.6 %) at this mesh; 2.5 s release. The example shows no reference value.
M8 #216 (Simple mode hides advanced supports, loads and plots): one place decides:
`Action::is_advanced()` / `Action::shown_in(UiMode)` (`actions.rs`) and `Plot::is_advanced()`
(`results/plots.rs`; principal P1-P3, Tresca, mesh quality, every strain plot). Used by
`toolbar::visible_items(items, mode)` (Fixture ▾, Load ▾, Plot ▾), `shortcut_box::{commands_in,
matches, pinned}` (now take a `UiMode`), `results_tab::{tick_list, shows_strain_group}` and the
arrow-key / ◀ ▶ plot cycle. New module `simple_mode.rs`: `MORE_HINT`, `visible_plots`,
`follow_mode` (when the mode changes to Simple while a hidden plot is shown, selects von Mises
and sets the status note; a view change, not a command; `SimpleSimApp::last_mode`). Items
already in a project show and edit as before. The face right-click menu only offers Fixed,
Force and Measure, so it has nothing to hide. Picture: `docs/screenshots/m8-simple-menus.png`.

M7 #189 (suggestion and questions model, no UI yet): `simplesim_core::assistant`
(re-exported): `Assistant` with `propose(&Project, Option<String> summary, String reason,
SuggestedChange, String client) -> Result<SuggestionId, String>` (tries the commands on a copy
like `apply_group`; refused with the command's message), `pending()`, `get(id)`,
`preview(id, &Project) -> Result<Project, String>`, `apply(id, &mut Session) -> Result<Applied,
String>` (one undo step labelled with the summary; `Applied::{Changed { description },
RunRequested { study }}`), `apply_all(&mut Session)`, `reject(id) -> bool`,
`withdraw(id, client) -> Result<(), String>`, `log() -> &[LogEntry]` (`LogEntry::{text(),
outcome()}`, `LogKind::{Applied { undo_len, step }, RunStarted, Rejected, Failed(String),
Withdrawn, Dropped(String)}`), `Assistant::can_undo(&LogEntry, &Session)`,
`undo_entry(index, &mut Session)`, `clear_for_new_project(&str)`, questions `ask(title,
details, serde_json::Value) -> QuestionId`, `questions()`, `question(id)`, `mark_read(id)`,
`remove(id)`, `generation()`, `unseen_count()`, `mark_seen()`. `SuggestionId(u64)` shows as
"s1", `QuestionId(u32)` as "q1"; both parse "s1"/"1" with `FromStr`. `SuggestedChange::{Commands(Vec<Command>),
Run { study }}`; `Suggestion { id, summary, reason, change, client, created }`; text is cut to
`assistant::MAX_TEXT_CHARS` (300). `ago_text(then, now)` ("just now", "2 min ago", "1 h ago",
"3 days ago"). `Session::undo_len()` and `Session::last_step()` (a serial number per undo
step, unique in the program and kept through undo/redo, so the log's Undo can never reverse
someone else's step). A suggestion of several commands that create objects is refused at Apply
if the new ids would come out differently (the project changed meanwhile). App:
`crate::agent::{AgentState { assistant, selected, clients, toast }, ClientInfo, Toast}` as
`SimpleSimApp::agent`; `SimpleSimApp::{apply_suggestion(id), reject_suggestion(id),
apply_all_suggestions(), undo_log_entry(index)}`; a run suggestion makes its study active and
starts like Run, or waits in the "Run all" queue (`RunQueue::push`) while a run is going.
New / Open / restoring a recovery copy drop suggestions and questions (logged "Dropped").
`Document::{session(), session_mut()}`.

M7 #192 (Agent tab): `layout/agent_tab.rs` (`show`, `TabAction` + `perform` (every button
calls it), pure `connect_lines` / `connect_lines_for` / `bridge_path`, `badge_text`, `log_line`,
`question_line`, `paint_badge`), `layout/agent_toast.rs` (`show`, `contents`),
`agent/status.rs` (`AgentStatus` from `AgentState::status()`, `AgentState::note_arrivals`,
`toast_text`, `toast_expired`, 6 s). New `AgentState` fields `other_window` (the pipe issue sets
it) and `toasted`. `SimpleSimApp::agent_frame` runs every frame: Agent tab open marks suggestions
seen; otherwise new ones set the toast (never switches the tab); the selection always points at a
pending suggestion (first one by default; the ghost issue draws it). The tab scrolls and is
drawn by `right_panel`. Screenshot hook `SIMPLESIM_AGENT=empty|suggestions|log simplesim
--screenshot out.bmp file.ssim` (`screenshot_agent.rs`; real commands on the opened project:
a fixture on the lowest flat face, the first force load x1.5, a run). Pictures:
`AgentState::bridge_override` (screenshots only: shows `C:\SimpleSim\` as the example folder). Pictures: `docs/screenshots/m7-agent-not-connected.png`, `m7-agent-suggestions.png`, `m7-agent-log.png`.
Open points: the log's "Withdrawn" and "Dropped" lines are worded here (`log_line`), not by
`LogEntry::text`; the log is not capped, the tab scrolls.
M7 #190 (in-app tool set, no transport yet): `simplesim_mcp::live`. `trait LiveHost {
project(&self) -> &Project; can_undo_redo(&self) -> (bool, bool); assistant(&mut self) ->
&mut Assistant; results(&self, StudyId) -> Option<(&RunResults, bool /*fresh*/)>;
active_study(&self) -> Option<StudyId>; file_name(&self) -> Option<String>;
view_picture(&mut self) -> PictureReply }`; `enum PictureReply { Ready(Result<Vec<u8>,
String>), Later(Receiver<Result<Vec<u8>, String>>) }`; `LiveSession::{new(), client_name(),
handle_line(&mut self, &mut dyn LiveHost, &str) -> Option<LiveReply>, picture_reply(&Value,
Result<Vec<u8>, String>) -> String}`; `enum LiveReply { Now(String), WaitPicture { picture:
Receiver<…>, id: Value } }`; `live::definitions()`, `live::initialize_result(&Value)`,
`live::INSTRUCTIONS` (for the bridge when the window is closed); `MemoryHost` (a `LiveHost`
in memory: `session`, `assistant`, `results`, `active`, `file`, `picture`, `picture_later`)
for tests. The JSON-RPC layer is shared with the headless `Server` (`protocol::Dispatch`);
headless tools are split into "arguments → command" (`fixture_command`, `load_command`,
`material_choice`, `orientation_command`, …) used by both. Base64 encoder in
`simplesim-mcp/src/base64.rs`. Tool table: docs/MCP.md "In the app".
M7 #194 ("Ask AI about this"): core `simplesim_core::assistant_ask` (re-exported:
`AskSubject::{Part, Material, Fixtures, Fixture(id), Loads, Load(id), Mesh, Study,
Results { field, unit, spot }, Warning { text }, HotSpot { field, unit, rank, spot }}`,
`Spot { value, value_text, lowest, point, face, edge, on_boundary }`, `AskDetails { title,
details, data, question, context }`, `ask_details(&Project, StudyId, &AskSubject) ->
Option<AskDetails>` (None for a study without a part, a missing item, an empty warning),
`question_text(&AskDetails, QuestionId)`; in the module: `ask(&mut Assistant, &Project,
StudyId, &AskSubject) -> Option<(QuestionId, String)>`, `subject_of_item(&Project, id)`,
`plain(f64)` (6 significant figures, scientific below 1e-4, never "0" for a non-zero value)).
Numbers use the project's display units; `data` is JSON with `{ value, unit }` pairs.
Result values arrive already formatted by the plot (`Spot::value_text`, in the plot's own
unit, MPa / mm as on screen). App: `SimpleSimApp::{ask_ai(&Context, AskSubject) -> bool,
can_ask_ai, ask_ai_entry(ui, subject), results_subject(), hot_spot_subject(rank),
face_ask_choices(face)}` in `agent/ask.rs`; the toast is the Agent tab's (`layout/agent_toast.rs`): a
two-line text ("Copied — paste it into Claude\nAlso added to Questions for the AI") shows the
second line instead of "Open the Agent tab". Menus: tree items (`editors::tree_menu`), tree rows Part / Material /
Fixtures / External loads / Mesh / Results, colour bar, plot name and draft-mesh line in
the Results tab, hot-spot rows, the solve-checks line (when it has a warning), face menu
(fixtures and loads on that face). Open points: the face menu exists only while no results
are shown, so it asks about fixtures and loads only; result values stay in MPa / mm like
the legend.

M7 #191 (bridge + pipe + app server): `simplesim_mcp::pipe::{Listener::bind(name),
Listener::accept(), connect(name), Stream (Read + Write, try_clone), default_name(),
location(name), PIPE_ENV = "SIMPLESIM_PIPE", OWNED_ELSEWHERE}` — Unix socket
`$XDG_RUNTIME_DIR/simplesim.sock` (else `/tmp/simplesim-<uid>/`, 0700; stale file replaced),
Windows named pipe `\\.\pipe\simplesim-<user>` (`pipe/windows.rs`, `windows-sys` 0.61, DACL
for the current user only, `PIPE_REJECT_REMOTE_CLIENTS`, `FILE_FLAG_FIRST_PIPE_INSTANCE`;
the only `unsafe` outside Gmsh). One request at a time per connection (both ends read and
write in turn). `simplesim_mcp::live::{expects_reply, is_initialize, offline_reply,
busy_reply, tool_error_reply, is_safe_to_resend, not_text_reply, NOT_OPEN, BUSY}`. A tool call
that reached the window but got no answer is never resent: the bridge replies
`simplesim_bridge::CLOSED_BEFORE_ANSWER` (only initialize / ping / tools/list are resent). New crate `simplesim-bridge` (binary
`simplesim-bridge`, `--version`; `simplesim_bridge::run(input, output, pipe_name)`): forwards
stdin lines to the pipe; with SimpleSim closed answers initialize / ping / tools/list itself
and tool calls with "SimpleSim is not open…"; reconnects per message and replays
`initialize`. App: `agent/server.rs` — `SimpleSimApp::{start_agent_server(ctx),
start_agent_server_on(name, ctx, ui_timeout), agent_pump()}` (pump called in `ui` after
`run_frame`; the window starts the server in `SimpleSimApp::new`, tests and screenshots do
not), `server::{Connection::{Off, Listening, OtherWindow, Failed}, UI_TIMEOUT (30 s),
PICTURE_TIMEOUT, PICTURE_NOT_AVAILABLE, PictureRequest}`, `AgentState::{connection,
picture_requests}`; `AgentState::status()` (agent/status.rs, from #199) now reads
`connection` (no separate `other_window` flag) and gained `AgentStatus::Unavailable(reason)`
for a pipe that could not start. `agent_pump(Some(&ctx))` runs before `agent_frame` and asks
for a repaint when a line changed the suggestions or questions. Pictures: see M7 #195. `ViewState::fingerprint()`
(camera, deformed, style, section, iso). Packaging copies and checks `simplesim-bridge.exe`.
M7 #195 (view picture, read-only): `agent/picture.rs`: `scale_down(rgba, w, h, max_side) ->
(w, h, rgba)` (box filter, pure), `picture_png(&ColorImage, Rect, ppp)` (cut with
`export::view_rgba`, scale to `MAX_SIDE` = 1024, `png_bytes`), `SimpleSimApp::{view_description(),
pictures_frame(ctx)}`, `CAPTURE_TIMEOUT` (10 s), plain errors `NOT_ON_SCREEN`, `COMPARE_MODE`,
`NO_ANSWER`. `AppHost::view_picture` queues a `PictureRequest`; `pictures_frame` (end of
`agent_pump`) asks egui for ONE window screenshot (`ctx.request_screenshot`; egui 0.38 has a
callback, not an `Event::Screenshot`, so tests complete the `ViewportCommand::Screenshot`
callback by hand), keeps the requests queued, and when the image arrives in a later frame cuts
`export.view_rect`, scales, encodes and answers the requests that were queued when it was asked
for (later ones get the next capture). Errors: Compare, no view area, minimised window, no answer
in 10 s (the capture is dropped, the next call works). mcp: `LiveHost::view_description()`
(default empty; `MemoryHost::description`), `LiveReply::WaitPicture` and `picture_reply` carry
the description, which is appended to the reply text ("Study: …. Plot: … in MPa. Deformed
shape: on (shown 250× larger). Section: off."). `start_agent_server_with(name, ctx, ui_timeout,
picture_timeout)`; `PICTURE_NOT_AVAILABLE` and `AgentState::test_picture` are gone. Picture:
`docs/screenshots/m7-view-picture.png` (what the tool returned in the real window). Open
points: the cut uses the view rectangle of the frame in which the picture was asked for; the
text says "Plot: …" from the plot cycle, also for a plot not available for the study.
M7 #193 (ghost preview): `view3d/ghost.rs`: pure `ghost_diff(current, preview, study) ->
GhostDiff` (added / changed / removed fixture and load ids, `load_labels` "500 N → 750 N" in the
display units, `lines` for material, mesh and solver changes), `run_line`, `ghost_symbols`,
`GhostState` (cached in `AgentState::ghost`; `SimpleSimApp::refresh_ghost` runs at the start of
the viewport frame and only works while the Agent tab is open and a suggestion is selected).
`symbols_for_only` (filter by id), `Symbol::ghost: Option<GhostKind>` (`New`: washed towards
white, `Removed`: grey; applied in `symbol_vertices`), `section2d::draw_symbols_only` for flat
2D views (labels become text lines there). Text lines are drawn under the heads-up row. A
changed load's ghost stands beside the real one (slot +1). Screenshot:
`SIMPLESIM_AGENT=ghost` (one suggestion: add a fixture + load x1.5), `docs/screenshots/m7-ghost.png`.
Open points: no half-transparency (the symbol shader has no alpha), light colour is used instead;
the ghost is only for the active study.

M7 #205 (suggestion summaries): `simplesim_core::assistant_summary` (`describe_command(before,
cmd, after, outcome)`, `run_summary`, `number`): the summary of a suggestion is always worked out
from the project before and after each command, in the display units (fixture and load add /
change / remove / switch off, material, mesh, solver, cell link / copy / unlink, duplicate study;
other commands keep their own label). `Assistant::propose_timed(.., took)` adds the last run time
to a run ("(about 4 s)"); `propose` is the same without a time. A summary the AI gives is no
longer the summary: it is shown in front of the reason ("<its summary> — <reason>"). New
`LiveHost::last_run_time` (app: `ResultsStore::last_took`; `MemoryHost::run_times`). The tab
swaps "→" for the icon-font arrow when drawing. Open points: a suggestion of several commands
joins the texts with "; " and is cut at 300 characters.
M7 #204 (smaller PNGs): `simplesim_core::deflate::{zlib_compress, adler32}` — LZ77 with hash
chains over the 32 KiB window and fixed Huffman codes (RFC 1950/1951), stored blocks when
that is smaller. `export::png_bytes` (same signature) filters each row (None / Sub / Up /
Average / Paeth, smallest sum of absolute values) and writes RGB when every pixel is opaque,
else RGBA. The AI's picture of a 1024 × 459 cantilever view: 1.41 MB → 58.5 KB, encoded in
20 ms (release); 1024 × 1024 noise in 0.14 s. Export PNG gets the same. Test-only PNG reader
and inflater: `simplesim-core/src/test_png.rs` (also included by the app's picture tests),
checked against a zlib-made stream (`tests/data/zlib_fixed.bin`).

M6 #159 (fixture and load editors): `editors/fixture_kinds.rs` (`FixtureKindEditor`,
`EdgeFixtureKindEditor`, `FixtureChoice`, `SpringBasis`), `editors/load_kinds.rs`
(`LoadKindEditor`, `LoadKindChoice`, `TorqueAxis`), new `Action`s `AddHinge`,
`AddDisplacement`, `AddElastic`, `AddTorque`, `AddBearing`, new symbols in
`view3d/symbols.rs` (`SymbolKind::{Hinge, Displacement, Spring, Torque, Bearing}`,
`Symbol::new`). Screenshot hook: `SIMPLESIM_EDITOR=hinge|displacement|elastic|torque|bearing
simplesim --screenshot out.bmp file.ssim` (first round face for hinge/torque/bearing, first
flat face otherwise; example values filled in). Pictures: `docs/screenshots/m6-editor-*.png`.
Symbols with text (`Symbol::label`, drawn by `view3d::symbols::draw_labels`). Open points: a 2D elastic support is per area only.

M6 #162 (diagram, iso / clip): `diagram/` (`data.rs`: numbers, series and CSV from
`simplesim_core::section_forces` and `results_sampling`; `graph.rs`: painter graphs; `mod.rs`:
`DiagramState`, window, `handle_action`, `take_pick`), toolbar Diagram ▾ with actions
`DiagramShearMoment` and `DiagramPath`; `view3d/iso.rs` (`IsoMode`, `IsoState`, `IsoOverlay`,
`apply`, `FaceIndex`), `ViewState::{set_iso, iso, iso_open, iso_overlay}` and
`layout/iso_panel.rs`. Hooks: `SIMPLESIM_ISO=ge:120|le:120|surface:120` and
`SIMPLESIM_DIAGRAM=ax,ay,az,bx,by,bz` (`screenshot_diagram.rs`). Pictures:
`docs/screenshots/m6-diagram-*.png`, `m6-iso-*.png`. Open points: the iso surface is 3D only
(2D has ≥ and ≤); a 2D edge chain is typed as edge numbers; the diagram computes on the UI
thread (50 stations); no 2D iso-lines yet (`iso_lines` exists in core).

M6 #163 (remote load, free-part setting, orthotropic UI): `editors/remote.rs`
(`RemoteEditor`, `CONNECTION_NOTE`), `editors/orthotropic.rs` (`OrthoDraft`, `FIELDS`),
`editors/direction.rs` (`DirectionEditor`, `Way`, `StraightEdge`, `arrows`),
`layout/free_parts.rs` (`menu`, `command`, `strip_text`, `CHOICES`), new `Action::AddRemote`,
`SymbolKind::{Remote, MaterialDirection}` (+ `Symbol::to`, `Symbol::color`),
`MaterialDraft.orthotropic: Option<OrthoDraft>`, `MaterialEditor::new_orthotropic`.
The free-part setting lives in **Run ▾** (active study; documented in docs/UI.md). The direction
editor opens from the Materials tab ("Set direction…"); it reads the part's edges on a thread
(like Measure) and picks edges and faces through the Measure overlay (`ViewState::measure`,
`ViewEvent::MeasureClick`). Screenshot hook: `SIMPLESIM_EDITOR=remote|direction|orthotropic|freeparts
simplesim --screenshot out.bmp file.ssim`. Pictures: `docs/screenshots/m6-remote-load.png`,
`m6-direction.png`, `m6-orthotropic.png`, `m6-free-parts.png` (the last two show the panel only, beside
the plain part, not the whole window; the orthotropic one shows typed example values, the real editor
starts with empty boxes). Open points: edge picking needs Gmsh to
read the edges (faces and axes work without); a run is refused until #153 / #157 / #158 land.
M6 #176 (rotatable view cube): `view_cube::{interact, drag_camera, CubeEvent}` (the cubes take a `half`
size; drag = `Camera::orbit`), the corner cube in `layout/corner_cube.rs` (`show`, `rect`, `hidden`,
called from one line in `viewport.rs`), `section_panel::contents` split out for the screenshot hook
`SIMPLESIM_CUBE=corner|popup|section` (`screenshot_cube.rs`). The popup cube area is now 200 points
so a corner of the cube is not cut off. Pictures `docs/screenshots/m6-cube-*.png`.

M7 clipboard fix: the workspace `eframe` dependency now has its `clipboard` feature (owner approved
2026-12-19; arboard, clipboard-win, smithay-clipboard). Before, `ctx.copy_text` only filled egui's own
clipboard, so every Copy button did nothing outside the window. Guard test
`crates/simplesim-app/tests/clipboard_feature.rs`. The Ask AI "Copied" toast now also shows while the
Agent tab is open (`AgentState::note_arrivals` keeps it; suggestion toasts still do not show there).

M7 fix: a real click on a suggestion card selects it (`agent_tab::suggestions` read `press_origin`, which egui clears on the frame of the release; now `interact_pos`). Test `a_real_click_on_a_card_selects_it` sends real press / release events.

Known follow-ups (not blocking):
- M6: no 2D iso lines yet (core `iso_lines` exists; the 2D Iso panel has ≥ and ≤ only); the
  diagram and the iso slider compute on the UI thread (a short pause on very large meshes);
  a 2D edge chain for a path is typed as edge numbers.
- M6: the hot-spot list shows the largest positive values (a hint says to use P3/E3 for the
  most negative); the reactions table shows solver round-off (e.g. 1.5e-25 N) as it is, with
  a hover note; the "Studies" heading is slightly clipped at the top of the study manager.
- M6: citations marked "to be checked": Jones and Lempriere (orthotropic), Bond and Ting
  (rotation), Lekhnitskii (orthotropic hole, nightly case not gated), Hill / Chen & Han
  (equivalent strain), RBE3 / coupling and bearing sources, SOLIDWORKS / Nastran (soft
  springs).
- M6: moment balance is not yet a solve check (forces only).
- M5: the drag picture does not show the reason label by the pointer; Compare has no
  max/min pins and no section slider of its own.
- Tri3 (draft) 2D results are 13–14 % off on LE1 and Kirsch at the default mesh (tracked,
  not gated); typed element sizes get no extra refinement near holes (#136 notes).
- A section cut of a spun result has no coloured cut face.
- Book section numbers and some reference citations are still marked "to be checked".
- MCP protocol version and Claude setup steps in docs/MCP.md (menu names, config file
  location) are "to be checked" against the current Claude documentation.
- M7: a run the AI asked for that waits in the queue is lost if the current run is stopped or
  fails (the existing "Run all" queue clears then); the view picture's text is read when the
  request arrives, so it can differ slightly from the picture if the view changes in that
  frame; a fixture summary gives the number of faces, not a name ("the bottom"); the ghost of a
  new load on the same face as an existing one sits behind the real arrow; after a "SimpleSim
  is busy" reply (30 s) the suggestion may still be queued (it still needs Apply); on Linux
  `$XDG_RUNTIME_DIR` is used without a permission check.
- Material values (32 built-ins) are typical values written from memory, marked "typical
  value, to be checked" in each source note; check them against the named handbooks and
  datasheets when those sites can be read.
- Check the textbook / MacNeal–Harder / NAFEMS citations marked "to be checked".
- FieldCraft comparison: FieldCraft's mesher ignores coarse sizes on the bracket, so most rows
  read "at most"; consider finer FieldCraft sizes.
- Gmsh meshing is the memory peak on ~1 M-unknown models; lower-precision or iterative
  solving for 1 M thick plates — M9 performance pass.
- Small view follow-ups: a slope term for the back-face depth bias at grazing angles.
  (Pins under the cut, mesh lines on the cut face, the Wireframe cut face and the 2D axis line
  are done, see "M9 #246" below.)

## Done
- **Portable zip (#249).** `scripts/package.ps1` (params `-GmshVersion`, `-GmshSource`) now adds
  `Read me first.txt`, `Update SimpleSim.cmd` and `update.ps1` (from `packaging/`),
  `RELEASE-NOTES.md` (stub until #251), `THIRD-PARTY-LICENSES.txt` (only a warning while the file
  is missing; make it required once #250 has merged: add it to `$required` in `package.ps1` and
  `$files` in `scripts/smoke-zip.ps1`) and `gmsh\gmsh-<ver>-source.tgz` (downloaded from
  gmsh.info into `dist\`, also attached to the release). It fails on a missing required file.
  `scripts/smoke-zip.ps1` unzips into a new folder and checks files, `--version` of all three
  programs, `simplesim-cli gmsh`, a solve of `plate-2d.ssim`, STEP import, a `--screenshot --run`
  picture, `update.ps1` parse, the choice prompt (piped input, `-DryRun`) and a real replace with
  `-FromFile`. Run by `.github/workflows/package.yml` (pull requests touching packaging) and by
  `latest.yml` and `release.yml` (same script). The repo-root `Update SimpleSim.cmd` is unchanged.
- M7 — AI assistant (0.7.0): M7 was GitHub milestone "M7 AI assistant": issues #189–#196, #204, #205; PRs #188, #197–#203,
  #206–#211 (and the release PR). Owner decisions (open question 10, `docs/UI.md` "M7", mock-ups
  `docs/ui/m7-*-mockup.png`): bridge program + private local pipe, no network port; the AI reads
  freely, every change and every run is a suggestion that waits for Apply; it can see but never
  move the 3D view; Ask AI about this queues the item and copies a question; badge + toast, nothing
  pops open; one 0.7.0 release; Agent tab in both modes. Clipboard: the owner approved turning on
  eframe's `clipboard` feature (2026-12-19; the only new dependency of M7).
  - Core: suggestions and questions (`simplesim_core::assistant`, #189), summaries that say what
    changes (`assistant_summary`, #205), Ask AI details and question text (`assistant_ask`, #194),
    compressed PNG (`deflate`, #204).
  - MCP: the in-app tool set (`simplesim_mcp::live`, #190), the pipe (`simplesim_mcp::pipe`) and
    the bridge program (`simplesim-bridge`, #191).
  - App: Agent tab (#192), ghost preview (#193), Ask AI menus (#194), view picture (#195),
    clipboard (#208), card selection fix (#210), arrow glyph in the status line (#211).
  - Checked by hand in the real window under Xvfb with the real bridge: connect, suggestions with
    badge and toast, ghost, Apply / Reject, log Undo, Ctrl+Y, a run only after Apply, Ask AI
    (clipboard text read back), Claude reads the question ("Claude has read it"), a 64 KB picture.
  - Decisions taken by Claude during M7 (recorded here for the owner): times show as "2 min ago"
    (no clock-time dependency); suggestions, questions and the log belong to the open window and
    are not saved in the project; several AI programs may connect at once; the log's Undo works
    only while that change is the newest undo step; a suggestion of several commands is refused
    at Apply if the project changed so that its new items would get other ids; an AI's own
    summary is shown with its reason and never replaces SimpleSim's; Windows pipe code is the one
    place besides the Gmsh wrapper with `unsafe` (raw Win32 through the existing `windows-sys`).
  Pictures: `docs/screenshots/m7-*.png`.
- M6 — Full static feature set (0.6.0): GitHub milestone "M6 Full static feature set", issues #151–#164 and #174–#176, PRs #165–#183, #185–#187 — file format 4, hinge / elastic support / bearing / remote load / soft springs / inertia relief / orthotropic in the solver, mesh controls and editor, strain, reactions, path sampling, section forces, hot spots, iso/clip, Diagram ▾, the Results tab, square corners, centred heads-up row, rotatable view cube. Pictures `docs/screenshots/m6-*.png`.
- M5 — Studies (0.5.0): GitHub milestone "M5 Studies", issues #140–#144, PRs #139 and #145–#150 — `ResultsStore` (#141), cell link/copy rules and `DuplicateStudy` (#140), Run ▾ and automatic re-run (#144), Compare (#143), study manager (#142). Pictures `docs/screenshots/m5-*.png`.
- M6: bearing and remote loads in the solver (#153). New modules `simplesim-solver/src/bearing.rs` (`bearing_axis`, `across` (refuses an axial part above `AXIAL_TOLERANCE` = 1e-6 of the force), `add_bearing`: traction −p₀ cos θ n_r on the half facing the force, consistent loads, p₀ from the discrete resultant, the rest shared ∝ |g_i| so Σ = F to round-off) and `coupling.rs` (`RigidCoupling`, `slave_map`, `columns`, `nodal_weights`, `add_flexible`). Rigid remote = kinematic coupling by elimination: face nodes get no equations of their own, six reference equations per remote load are numbered last, elements touching them go through `scatter_coupled` (K' = colᵀ K col), `SymCsc::pattern` takes extra pairs; `LinearSystem` gained `couplings`, `slave_of`. Flexible = distributing coupling (weights ∫ N_i dA). Remote mass adds m·Σ(gravity). `SolvedFields.applied_moment`, `reaction_moment` (about the origin, 3D; zero in 2D). The #151 flexible refusal is lifted; with #158 and #157 nothing is left in `unsupported.rs`, so the module is removed (`tests/unsupported.rs` now checks that those set-ups run). Tests: unit (bearing cosine profile pinned: column forces at 60° / 80° over 0° = 0.5 / 0.17365 to 1e-6 on a 180-column ring, a uniform or cos² shape fails it; bearing resultant 1e-9, far half empty, no twist, pushes into the material, hole and shaft; flexible Σf = F and moment about P; collinear refusal; rigid columns), `tests/remote_bearing.rs` (rigid remote cantilever tip 0.73 % / σ 0.14 % vs Timoshenko, reaction moment F(L+d) to 7e-11; rigid vs flexible same resultants and moments, end face rigid 1e-16 vs flexible warps; remote moment on a tube τ 0.36 %, twist 0.05 %, base takes −T; remote mass reaction (m_part + m) g; refusals; bearing on a bore). Bench (nightly): `torsion-remote` gated (UY 0.0003 %, SYZ 0.4 % fine), `remote-cantilever` and `bearing-plate` tracked. With #157: soft springs work with remote loads (springs on coupled nodes go through `scatter_coupled`); inertia relief with a rigid remote load is refused (its load is on the point). Citations (Cook et al. ch. 9, Abaqus / Nastran coupling definitions, the cosine bearing model) to be checked.
- M6: orthotropic materials in the solver (#158). New module `simplesim-solver/src/orthotropic.rs`: `material_stiffness` (inverse of `core::orthotropic::compliance`, normal block by Gauss–Jordan; shears G12 → xy, G23 → yz, G13 → zx), `rotate` (fourth-order tensor rotation = Bond transformation; Voigt with engineering shear so D_IJ = C_ijkl), `elasticity_3d`, `elasticity_for_2d` (rotated into (u, v, n); plane strain / axisymmetric take the [uu, vv, nn, uv] rows and columns, plane stress the inverse of the in-plane compliance block; refused unless a material direction is within 1e-6 of the normal / hoop direction), `ORTHOTROPIC_CRITERIA_NOTE` (pub, added to `FeMesh.notes` of an orthotropic run). `SolveInput.material_orientation: Option<&MaterialOrientation>` (None = default; `run_with` passes the material cell's). The #151 orthotropic refusal is lifted (`unsupported::input_refusal(loads)`). Tests: unit (iso-as-ortho matrix in any orientation, uniaxial engineering strains along each tilted direction, rotation round trip, plane stress strains at 30°, 2D refusal), `tests/orthotropic.rs` (3D iso-as-ortho vs isotropic code 1e-9 Tet4/Tet10; uniaxial bar along directions 1, 2, 3 patch-grade; turned problem = aligned 1e-9; 2D plane stress at 30° in a tilted plane, iso-as-ortho for all three 2D kinds, axisymmetric rod; refusal; pure shear in the 1-2, 2-3 and 1-3 planes with three different G, aligned and tilted (non-symmetric R), γ = τ/G to 1e-13, a G13/G23 swap is caught; plane strain pull with in-plane axes at 30° against the hand result incl. σ_nn). The note is added once. With #155's strain: orthotropic plane stress takes its thickness strain from the section compliance (`plane_stress_nn_strain`, checked ε33 = −ν13σ11/E1 − ν23σ22/E2 to 1e-9). Bench: `MaterialSpec.orthotropic`, case `orthotropic-hole-2d` (nightly, tracked). Citations (Jones, Bond, Ting, Lekhnitskii) to be checked. Results tab itself has no note (the solve-checks hover, CLI `solve` and MCP `results_summary` show it).
- M6: Results tab — strain plots, reactions table, hot spots, picked points (#161). `Plot` gains 15 strain variants (`EquivalentStrain`, `StrainX/Y/Z`, `ShearXY/YZ/ZX`, `PrincipalE1/E2/E3`, `StrainU/V`, `StrainRadial/Axial/Hoop`; `Plot::is_strain`, `Plot::ALL` has 28); values in new `results::strain` (`values`, `plots_for`, `has_strain`; 2D strain rotated into the section frame with the tensor shears γ/2). New modules `results::reactions` (`table`, `Table`, `Row`, `focus_shape`, `draw_focus`, `flash_alpha`, `arrow_on_screen`, `is_round_off`), `results::hot_spots` (`list`, `HotState`, `extreme_for`, `turn_to`, `draw_pin`), `results::picked` (`PickedPoints`, `rows`, `cells`, `csv`, `copy_text`) and UI in `layout::results_extra` (notes, Reactions, Hot spots, Picked points); `ResultsPanel` holds their state (`reactions()`, `hot()`, `picked()`, `refresh_hot_spots`, `keep_probe`, `keep_point`, `clear_picked`). The Results tab scrolls. Screenshot hook `SIMPLESIM_RESULTS_TAB` (`screenshot_results.rs`); `screenshot::draw_overlay` now takes an `FnMut` closure (egui runs a sizing pass for grids). Pictures `docs/screenshots/m6-results-*.png`. Not done: no MCP tool or CLI output for the tables (the numbers are in `results_sampling`, `hot_spots` and the run's `reactions` already); strain is not in `ResultField` (picked points read the shown plot's node values).
- Centred heads-up row (#175). New `layout/heads_up_row.rs`: pure `place(area, info, row_size, right_reserved)` (centred; moved right of the part info plus `GAP`; else on its own line below it) and `overlay_anchor` (below the part info, independent of the row). `viewport.rs` draws the part info first, then the row at the position worked out from the row's size measured on the previous frame (any number of buttons; one repaint when the size changes). Top-right panel widths and anchors live in `layout/top_right.rs` (shared by the Section panel, the Iso / clip panel and the row): `reserved_width(section_on, iso_open)` is the right reserve (the corner cube's width while the cube is shown, `corner_cube::hidden`); a wrapped row also stays clear of it. Screenshots `docs/screenshots/heads-up-1920.png`, `heads-up-1100.png`.
- M6: soft springs and inertia relief for parts without enough fixtures (#157). New module `simplesim_solver::free_parts` with `solve_with_settings(input, &SolverSettings, control)` (re-exported at the crate root; `run_study` / `run_study_2d` use it with the study's settings), `SOFT_SPRING_FACTOR` (1e-9). Core: `run::FreePartsUsed::{SoftSprings { spring_share }, InertiaRelief { support_share, acceleration, angular_acceleration }}` with `ok()` and `line()`, `SolveChecks.free_parts` (an extra check line on every such run, counted by `all_ok`), `SOFT_SPRING_SHARE_LIMIT` (1e-3, same as the force-balance limit), `INERTIA_SUPPORT_LIMIT` (1e-6). Soft springs: one spring per node (3D x/y/z; 2D u/v; axisymmetric axial), total 1e-9 × E × size (axisymmetric E × axial length, plane stress E × t, plane strain E × 1 mm); share reported, warns above 0.1 %; the best-fit rigid-body motion of the displacements is reported in the line (`rigid_motion`, `elastic_motion`, "The part moved about 0.500 mm as a whole on the soft springs") and warns when it is larger than the part's own movement (the drift stays in the results); loads that do not balance are refused ("Soft springs cannot hold this part …"). Inertia relief: m, c, J_c by quadrature, a = F/m, α = J_c⁻¹ M_c, consistent inertia loads −ρ(a + α × r), 3-2-1 hold (furthest node from c, furthest from it, furthest from that line), reactions reported; 2D plane: 2 translations + turn; axisymmetric: axial only; refused without density, with fixtures (decision: inertia relief is for parts with no fixtures), and with a remote load that has a mass (until #153). The free-motion check and "no fixture" refusal are skipped when either is on; inertia loads count with the reactions so the force balance holds. The old refusal in `unsupported.rs` is gone. Tests (`tests/free_parts.rs`): bar pulled at both ends, no supports, Tet4/Tet10 on a distorted mesh: both methods match the fixed model within 1.4e-8 of F/A (limit 0.5 %), spring share 1.4e-8 (limit 0.1 %); free bar pulled at one end, inertia relief: Tet10 σxx = (F/A)(1 − x/L) to 3e-13 (limit 0.5 %; Tet4 3.4 %, not gated), hold share 3e-14, a = F/(ρV) to 1e-9; off-centre side load (3D Tet10 40 × 8 × 8 and 2D Tri6 80 × 16): α = M_c/J_c to 1e-9, bending moment along the bar within 0.08 % (3D) / 0.02 % (2D) and shear within 1.5 % / 0.43 % of beam statics with the inertia loads (shear recovery error falls with the mesh: 5.4 % at 20 × 4 × 4), mid-span top fibre within 0.22 % of M c / I; soft-spring drift (one end 1e-6 harder): share 5e-7 but 0.5 mm drift vs 0.025 mm stretch, warned, stresses still within 0.5 %; 2D plane stress (tilted plane) Tri3/Tri6 and axisymmetric tube: same checks, Tri6 to 2e-13; Stop unchanged (same result as `solve`, no extra line); refusals in plain English; CLI `solve` and MCP `run_study` / `results_summary` always print the line (tested). Case table in docs/BENCHMARKS.md item 7.
- Bench time budget (#155 follow-up): `Case::fine_level` (fine mesh nightly only; `run::sizes_at`, `run::run_case_at`, `gate::evaluate_at`, `gate::FINE_NIGHTLY_ONLY`), used by `hinge-torsion`; `elastic-*` cases on coarser meshes (exact on any mesh).
- M6: strain and per-fixture reactions (#155). `RunResults.strain: Vec<[f64; 6]>` (world xx, yy, zz, engineering γxy, γyz, γzx; nodal average of element B·u, `element::nodal_strain`, `element2d::nodal_strain_2d`; 2D out-of-plane: plane stress −ν/(1−ν)(εuu+εvv), plane strain 0, axisymmetric u_r/r; `PlaneFrame::strain_to_world`). `RunResults.reactions: Vec<FixtureReaction { fixture, name, force, moment }>` (moment about the world origin, `solver/src/reactions.rs::fixture_moments`, springs included; 2D moments M = R m + o × F, axisymmetric o × F_axial); `SolvedFields` gains `strain` and `support_moments`. New module `simplesim_core::strain`: `principal_strains`, `equivalent_strain` (√(2/3 e′:e′), Hill 1950 — to be checked); `RunResults::equivalent_strain()` / `principal_strains()`. VTU arrays "Strain" and "Equivalent strain", CSV strain columns appended at the end; MCP `results_summary` `reactions` and `max_equivalent_strain`; CLI solve prints "Reactions by fixture" and the maximum equivalent strain. Tests: uniaxial bar strain exact (3D Tet4/Tet10 2e-14, plane stress / plane strain / axisymmetric ≤ 1e-13), pure-shear patch γ = τ/G (1e-13), cantilever wall moment (10 000, −200 000, 0) N·mm, two fixtures sharing a load sum to the total, spring moments, 2D moments in an offset frame; consistent spring matrix under a varying movement (review nit from #171). No GUI plot of strain yet.
- Square corners everywhere (#174, owner decision 2026-12-18). `layout::square_corners(ctx)` zeroes every `widgets.*.corner_radius`, `window_corner_radius` and `menu_corner_radius` in both themes (called each frame, a no-op once square; also in the screenshot painter); explicit radii in the work tree, study manager cells, mesh swatches, symbol labels, results legend, pins and probe labels, measure labels and Compare labels are 0. Tests `layout::square_tests` (all radii zero in both themes, also after switching; a guard that greps this crate for rectangle calls with a non-zero literal radius). The work-tree overlay is now capped above the study manager (it used to run under the "Studies" heading).
- M6 follow-ups (#164). Export: `export::vtu_string` / `write_vtu` / `csv_string` / `write_csv` take a `FosCriterion` (new `export::fos_title`, `FosCriterion::short_name`); field / column "Factor of safety (Tresca)"; the app passes the Results tab's choice, `simplesim-cli export --criterion`. Colour bar: `plots::range_ends` (moved from `compare::scale`) writes both ends with the larger end's decimals and never a non-zero value as "0" ("< 0.1"); `legend_labels` uses it for the first and last label. `RunError::WrongPart` text ends "Open the fixture (load, mesh control) and pick the faces on part 'A' again."; `export::fos_left_out_note` says when a criterion's factor of safety could not be exported (app status line and CLI `Note:`); `range_ends` uses the two-figure rule (`cells::foreign_part_problems`).
- M6: file format 4 (#151). `FORMAT_VERSION` 3 → 4, `file::migrate_v3_to_v4` (materials get `orthotropic: null`, material cells the default orientation, remote loads `connection: "rigid"`; a missing `free_parts` reads as stop), frozen sample `tests/data/format_v3_sample.ssim` (`format_v3_sample_opens`). Model: `Material.orthotropic: Option<Orthotropic { e1, e2, e3, g12, g13, g23, nu12, nu13, nu23 }>` with `Material::keep_in_step` (E = E1, ν = ν12; called by `AddMaterial` / `UpdateMaterial`); `MaterialCell.orientation: MaterialOrientation { source, direction1, direction2, direction3 }` (resolved unit vectors, right-handed), `OrientationSource::{PartAxes { direction1, stacked }, Edge { direction, stacked }, Face { part, face: Option<FaceId>, normal_is, other }}`, `PartAxis::{X, Y, Z}`, `NormalIs::{Direction1, Direction3}`; `LoadKind::Remote.connection: RemoteConnection::{Rigid (default), Flexible}`; `SolverSettings { free_parts: FreeParts::{Stop (default), SoftSprings, InertiaRelief} }` (default written as `{}`). New module `simplesim_core::orthotropic`: `compliance`, `normal_block_minors`, `orthotropic_problems`, `material_problems`, `directions_from`, `resolve_orientation`, `describe_orientation`, `PARALLEL_LIMIT_DEG` = 1°. `validate` refuses non-positive moduli, a compliance that is not positive definite (Sylvester on the √E-scaled normal block; citations to be checked), E/ν out of step with E1/ν12, and directions that are not unit, square and right-handed (or do not match their part-axes / edge source); the isotropic 0 ≤ ν < 0.5 rule applies to isotropic materials only. Commands `SetSolverSettings { study, settings }` (that study only) and `SetMaterialOrientation { cell, orientation: OrientationSource }` (resolves the vectors; refuses same axis twice, a curved or missing face, an axis within 1° of the main direction; every study using the cell needs a re-run). `study_inputs_hash` includes the orthotropic values, a non-default orientation (orthotropic materials only; `SetMaterialOrientation` likewise marks studies "needs re-run" only then), a flexible remote connection and non-default solver settings (defaults are left out of the JSON, so version 3 hashes are unchanged; pinned by `format_v3_sample_keeps_its_inputs_hashes`). `cell_summary` (Material) says "Pine (orthotropic), direction 1 along X, layers stacked in Z". Re-import: a face direction follows its face (vectors worked out again) or, if the face is lost, keeps its vectors with `face: None`; `ReimportReport.orientations_kept` and `Project::warnings()` say so; deleting a part refuses while a material direction uses one of its faces. Solver: new `simplesim-solver/src/unsupported.rs` refuses, before meshing, orthotropic materials, soft springs / inertia relief and flexible remote loads (`SolveError::NotSupported`, also at the start of `solve` for direct callers). MCP: tools `set_solver_settings`, `set_material_orientation`, `update_material`; `set_material.custom.orthotropic`; `add_load` kind `remote` with `connection`; moment and mass units; `project_info` shows `orthotropic`, `material_orientation`, `free_parts`. App: `MaterialDraft.orthotropic` carries the values through the material editor unchanged (editor fields come with #163).
- M6: Mesh editor (#160). `editors/mesh.rs`: `MeshEditor` (element, overall size slider / typed size, `Draft` local sizes with `DraftRegion` Faces | Edges | Group | Ball | Box, selected index, picks), `slider_factor` / `factor_slider` (log scale, 3x coarser to 4x finer, centre = Auto; snaps to Auto within 0.015), `element_text`, `draw` (Simple mode hides local sizes), `draw_overlay` (rings for balls, 12 edges for boxes, in the colour of the list swatch; faces and edges are tinted by the existing selection colour, all one tint). OK is one `SetMeshSettings` (core `mesh_control_problems` refuses bad numbers; faces / edges must be picked). Face picks use `Editor::picks`; 2D edge picks go through `edges::frame`. The automatic size comes from the new `simplesim_mesh::automatic_element_size(part)` (same thin-wall rule as the mesher; read when the editor opens); in 2D it is the plain rule from the outline ("about"). The estimate is `estimate_element_count` on a background thread, re-asked when the settings change and the mouse is up; 2D shows none. Review nits from #167: `estimate_element_count` now errors on a face it cannot measure; DATA_MODEL says a finer control lowers the smallest allowed size when no `min_size` is typed. Screenshot hook `SIMPLESIM_MESH_EDITOR=advanced|simple` (`screenshot_mesh.rs`): `docs/screenshots/m6-mesh-*.png`; the 2D picture shows the panel only (the hook draws the 3D view). Not built: dragging ball / box handles.
- M6: results sampling, section forces, hot spots, iso / clip (#156). New core modules (views of a run: no commands, nothing saved). `results_sampling`: `Locator` (spatial grid; finds the element holding a point by its straight corner shape, reads values with the full Tet10 / Tri6 shape functions; `BOUNDARY_TOLERANCE` = 5 % of an element's height for points just outside, e.g. on curved faces, marked `Location::inside = false`; 2D points taken into the plane: plane stress refuses points beyond t/2, axisymmetric uses the radius from the axis), `Location::{value, value_of, weights}`, `ResultField` (17 fields, `key`/`label`/`quantity`/`values`), `FieldSampler`, `sample_points`, `PointValue` (value + `inside`; just-outside points are flagged in MCP `near_boundary` and the CLI text), `PathSpec::{Line, Polyline}` + `points`, `PathSample`, `sample_path` (outside = gap), `edge_chain` (2D edges → ordered polyline), `mesh_size`, `MAX_POINTS`. `section_forces`: `cut_forces`, `section_forces_of`, `section_forces`, `SectionForces` (area, centroid, axes, axial, shear_1/2, torque, bending_1/2; 2D: only axial, shear_1, bending_2), `SectionStation`, `MAX_STATIONS`; traction σ·n integrated over the cut (7-point degree-5 triangle rule, 3-point Gauss on 2D lines; exactness tested), moments about the cut centroid; plane stress × thickness, plane strain per 1 mm; axisymmetric refused (decision). `hot_spots`: `hot_spots`, `HotSpot`, `Extreme`, `default_separation`, `DEFAULT_SEPARATION_SHARE` (greedy, sorted, ties by node number, nearest face / edge). `iso`: `iso_surface` (marching tetrahedra, Tet10 split into 8), `iso_lines` (Tri6 into 4), `clip_mask`, `ClipSide`, `IsoSurface`, `IsoLines`. MCP tools `sample_points`, `sample_path`, `section_forces`, `hot_spots`; CLI `simplesim-cli results`. Tests: linear field exact (Tet4/Tet10/Tri3/Tri6, error < 1e-11); cantilever 200 × 20 × 20 Tet10 40 × 4 × 4 from 0.2 L to 0.8 L: shear error 1.16 % (limit 2 %), moment error < 0.001 % (limit 3 %); same through MCP on a Gmsh 5 mm Tet10 mesh: shear ≤ 0.43 %, moment ≤ 0.12 %; axial bar: error ~3e-14 (limit 1 %); iso-surface of a linear field on a plane to 1e-12; clip mask vs brute force; hot spots on a three-bump field. Known limit: the axial force and the off-axis shear of the cantilever (0 by statics) read up to 89 N and 2.9 N (8.9 % and 0.3 % of the 1000 N load): the error of the averaged nodal stress, falling with a finer mesh (79, 39, 19 N at 20, 40, 60 cells at x = 103 mm); regression ceilings |N| < 0.15 |P|, |V1| < 0.01 |P|, |T| < 1e-4 |P| L (observed bounds, not issue tolerances); stated in the module doc, the MCP tool text and docs/MCP.md.
- M6: hinge and elastic supports in the solver (#152). New modules `simplesim-solver/src/hinge.rs` (`HingeAxis`, `hinge_axis`, `add_hinge`: radial and axial constraints per node of the hinge's cylinder faces through the nodal transformation, axis from `Face::axis`; refuses non-cylinders and faces on different axes, 1e-6 tolerance) and `springs.rs` (`Spring`, `face_springs` for Tri3 / Tri6 faces, `edge_springs` for 2D edges with thickness / 1 mm / 2πr, consistent matrix ∫ k N_i N_j n⊗n dA, `spring_forces`, `restraint_blocks`). `SolveInput` gains `part_faces: &[Face]` (the part's faces; `run_study` passes `part.faces`). `LinearSystem.springs` are assembled like elements (`scatter`); `reactions_with_springs` adds K_s u to the internal forces and the springs' force −K_s u to each elastic support's reaction and to the total. The free-motion checks take spring restraint blocks (3D and 2D) and hinge axes (message "The part can turn about the hinge axis — add a fixture or load path to stop it." when that turn is the only free motion). 2D refuses hinges ("'Pin' is a hinge, which works in 3D studies only."). Tests: `tests/hinge_elastic.rs` (elastic bar Tet4/Tet10 exact to 3e-14; hinge torsion of a ring Tet10 0.04 %; hinge-held Lamé quarter tube 0.003 % displacement, 0.03 % hoop stress), `tests/solver2d.rs` (elastic plane stress / plane strain / axisymmetric exact; prescribed displacement plane stress and axisymmetric; refusals). Bench cases `elastic-bar`, `elastic-bar-2d`, `elastic-rod-axisym`, `hinge-torsion`, `hinge-lame` (all `Level::Pr`, gated). Not done: the MCP `add_fixture` tool has no `elastic` kind yet.
- M6: mesh controls in the Gmsh mesher (#154). New module `simplesim_mesh::controls` (crate-private): each `MeshControl` becomes a size field, the smallest of all (and of the 2D automatic spots) is the background size. Faces (3D, `Target::Faces`, face id = Gmsh surface tag) and edges (2D, `Target::Edges`) use `Distance` + `Threshold`; `MeshRegion::Sphere` uses `Ball`, `MeshRegion::Box` uses `Box`, both in world coordinates (on a 2D section the plane cuts them, giving a circle / rectangle). Growth: size = control size + (growth - 1) x distance until the overall size (`DistMax` / `Thickness` = (G - h) / (growth - 1)). Without an explicit `min_size` the smallest allowed size is lowered to the finest control; with one, a finer control is held to it and the mesh gets a note; a control not finer than the overall size gets a note ("no effect"). No controls: no field is set, the mesh is as before. `simplesim_mesh::estimate_element_count(part, settings)` gives a rough tet count (3D only; `estimate.rs`, formulas in the module notes; 11 143 against 11 014 real for the plate test). `simplesim_core::mesh_controls`: `mesh_control_problems(settings, who)` (size > 0, growth > 1, radius > 0, box min < max; also run by `Project::validate`) and `Project::resolve_mesh_settings` (face / edge groups to plain lists); `run_with` in the solver checks and resolves before calling the mesher, so mesher callers other than `run_study` / `run_study_2d` must resolve groups themselves (the mesher refuses a group target with a message). Tests `crates/simplesim-mesh/tests/controls.rs`: plate with a diameter 20 hole at 5 mm overall: 1 mm face control gives a mean edge of 1.005 mm on the hole face (1.10 mm within 0.5 mm of the hole) against 4.35 mm without, 5.7 mm far away, 2 306 to 11 014 elements; sphere and box (2 mm in 8 mm: mean edge 2.7 and 2.6 mm inside, 8.5 mm outside); 2D edge control 1.10 mm at the hole, 4.5 mm far; circle / rectangle 1.5 mm in 8 mm (1.49 / 1.47 inside, 6.8 outside). Gmsh edge lengths run about 1.0 to 1.4 times the requested size.
- M5: cell link / copy rules, Duplicate study, CLI and MCP tools (#140). New module `simplesim_core::cells`: `link_check(p, from, to, cell) -> Result<(), String>` (material between any studies; geometry, mesh, fixtures, loads only 3D↔3D or 2D↔2D; 2D fixtures / loads need the same section; 2D geometry needs an axis for an axisymmetric target; then a trial `validate` on a copy catches what the rules do not name), `cell_summary(p, study, cell)` (display units) and `shared_with(p, study, cell)`. `LinkCell` / `CopyCell` call `link_check` and refuse with `CommandError::Rejected`; `LinkCell` of 2D geometry also sets `section`. New `Command::DuplicateStudy { study, name }` (study id first in `created`). CLI steps `link_cell`, `copy_cell`, `unlink_cell`, `duplicate_study` (new module `simplesim-cli/src/cells.rs`; studies by name or id) and cell lines with "(shared with …)" in `info`. MCP tools `link_cell`, `copy_cell`, `unlink_cell`, `duplicate_study`; `project_info` has `cell_info` (summary, shared_with) per study. No file-format change. The study manager GUI is a separate issue.
- M5: Compare studies side by side (#143). New module `crates/simplesim-app/src/compare/`: `CompareState` (in `app.compare`; a view mode, not saved, no command) with `enter`/`leave`/`toggle`/`set_plot`/`sync`/`fit_cameras`/`place_cameras`/`probe_click`/`probe_point`/`probe_line`; `default_ticks` (active study + the next with results), `toggle_tick` (2 to 4, `AT_MOST_FOUR` / `AT_LEAST_TWO`), `can_compare`. `scale`: `shared_range` (min/max over the panes' own ranges from `plots::plot_data`, so the factor of safety stays 0–10), `common_plots`, `scale_text`, `pane_summary`. Every pane's `ResultsView` gets the shared range (tested); the one colour bar has its own strip on the right (`layout::split_legend`, `LEGEND_STRIP`), so it covers no pane (tested for 2–4 panes); the bar's scale text writes both ends with the larger end's decimals (`scale::range_ends`: "0.0 – 25.9 MPa", never a bare "0" for a value that is not zero); one deformed-shape scale (smallest suggested scale, or true size). `camera::LinkedCameras`: one shared camera for 3D (and spun / slab 2D) panes, own face-on camera per flat 2D pane, zoom factor passed to every pane. `probe::read_at`: nearest node of the pane's mesh to the point (the clicked node's place; the hit point on a cut face), distance shown above `NEAR_SHARE` = 1 % of the box diagonal, "—" when the point is further than that from the part (inside test per element, else distance to the boundary triangles / segments: Ericson's point–triangle routine, citation "to be checked"); 2D panes take the point into their plane (axisymmetric: radius from the axis; plane stress: outside beyond t/2; plane strain: projected). Each pane is its own `ViewState` drawn by `view3d::widget::show`; F and Ctrl+1–7 act on all panes; Esc leaves. Toolbar Compare is live (`Action::Compare`), greyed with "Needs two studies". Screenshot hook `SIMPLESIM_COMPARE=1|all`, `SIMPLESIM_COMPARE_PROBE=x,y,z` (`compare/screenshot.rs`). Pictures `docs/screenshots/m5-compare-*.png` (bracket steel vs aluminium, von Mises and deformed displacement; tube 2D axisymmetric vs 3D, flat and spun). Not done: max/min pins in panes, the section panel's slider in Compare (the section set in the single view applies to 3D panes; flat 2D panes are not cut), the spin / thickness buttons in Compare (the single view's choice applies).
- Release 0.4.0 (#112): workspace version 0.4.0, M4 boxes ticked in `docs/ROADMAP.md` (and the M6/M7 items built early), CHANGELOG section v0.4.0.
- M4: 2D benchmarks (#108). `simplesim-bench` cases `nafems-le1-2d` (plane stress, flat face z = 0 of `nafems_le1.step`, σyy at D = 92.7 MPa, same citation as the 3D case), `lame-axisym` (wall section through the Z axis, `SectionFrom::ThroughAxis`, explicit axes u = X, v = Z, rollers on both ends so ε_z = 0), `lame-plane-strain` (quarter ring, flat end face) and `kirsch-2d` (80 × 80 mm quarter plate, 20 hole diameters wide), all `Level::Pr`. `Case.two_d: Option<TwoD>` holds dimension, section (`SectionSpec`) and edge fixtures / loads picked by geometry (`EdgePick::{OnPlane, MidpointRadius, Curved}`; never by id); `prepare` builds them with `section_shape` + `Command::NewStudy2d`, `run_study_2d` solves them. Records are named Tri6 / Tri3 (`Case::high_element` / `draft_element`; the gate reads Tri6), 2 equations per node. `sample.rs` reads points on Tri3 / Tri6 meshes (Newton on the curved Tri6, tested in a tilted plane). Scoreboard: "2D accuracy" and "2D draft mesh (Tri3)" sections (only when 2D rows exist; the stored 3D snapshot is unchanged). `docs/SCOREBOARD.md` is regenerated by the nightly. Case sheets in `docs/BENCHMARKS.md`. All gated Tri6 bands pass (default mesh: LE1 1.53 %, Kirsch 1.17 % after the 2D auto-mesh fix #137); nothing was loosened.
- M4: the automatic 2D mesh resolves small holes and narrow parts (#136). Root cause: Gmsh's curvature setting (12 per full circle) only sized the elements *along* a curved edge; the elements next to it were the plain size (shape diagonal / 25), so the stress falling away from a Ø4 hole spread over one element (Kirsch 10.2 %, LE1 5.01 % on Tri6). New module `simplesim_mesh::section_size` (pure geometry on the edges' polylines): curved edges get spots of size TAU·ρ/(3·curvature) (local radius of curvature ρ; 36 per circle at the default 12; 0 turns it off) as Gmsh `Ball` fields growing by 0.3 of the distance to the plain size (`Min` field as the background size); the plain size is capped at the narrowest width / 2.5 (two edges that do not touch, straight across within ~80°, material midway, so slot gaps and chamfer corners do not count); guard at 18 000 triangles (about 36 000 Tri6 nodes, the 3D node limit) scales every size together and adds `COARSE_NOTE_2D` to `FeMesh.notes`. Only `MeshSize::Auto`; a typed size is used as before. Gmsh wrapper gains `field_add`, `field_set_number(s)`, `field_set_as_background`. 3D path unchanged. Default-mesh results (Tri6): Kirsch 1.17 %, LE1 1.53 %, Lamé axisymmetric 0.05 %, Lamé plane strain 0.34 %. Tests: unit (width, slot, chamfer, arc and ellipse spots, guard) and Gmsh (Ø4 hole in an 80 mm plate: every element within 1 mm of the hole ≤ π·4/12; 100 × 4 strip ≥ 3 elements across; 2000 × 1 strip gets the note).
- M4: edge picking, edge groups, fixtures and loads on edges (#110). `editors/edges.rs`: `EdgeFixtureEditor` (Fixed / Roller), `EdgeLoadEditor` (force along u, v or the edge normal, total or per edge; pressure), `EdgeGravityEditor` (`Target::Body`, ±u / ±v; axisymmetric ±v only), `EdgeGroupEditor` (`AddEdgeGroup`, `Rename` + `SetEdgeGroupEdges` as one step), all in `Editor::Edge(EdgeEditor)`; `edges::handle_action` takes the toolbar buttons over while the active study is 2D, `edit_item` / `tree_menu` serve the work tree. Edge clicks are `ViewEvent::EdgeClick { edges (nearest first), add, behind }`, pushed by `layout/viewport.rs::flat_view` from `section2d::pick_edge_candidates`; `edges::frame` turns them into picks (`SectionState.idle_edges`, `edge_selection`, `hover_edge`). `section2d::draw_symbols` draws the fixture hatch, roller wheels and load arrows (material side found with the display triangles). Toolbar: Face group shows as Edge group, 3D-only items hover "3D studies only" (`toolbar::shown_label`, `disabled_hint`). Work tree: "Edge groups" row. Screenshot hook `SIMPLESIM_SECTION2D=stress,setup`. Screenshots `docs/screenshots/2d-edges-setup-*.png`.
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

## Blockers
None.

## Decisions log
| Date | Decision |
|---|---|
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
