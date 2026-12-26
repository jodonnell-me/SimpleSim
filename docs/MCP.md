# MCP: tools for AI assistants

SimpleSim has an MCP server so scripts and AI assistants (Claude Desktop, Claude Code, …)
can set up and run studies. MCP is a standard way for an assistant to call tools.

- **Headless** (`simplesim-cli mcp`, built in M7, described below): full access, no window.
  Used for scripts, automated testing and benchmarks.
- **In the app** (M7, see "In the app" below): an assistant connects to the running
  SimpleSim, can **read** everything and **suggest** changes. Suggestions appear as pending
  changes in the Agent tab with a ghost preview; the user clicks Apply or Reject. A run is a
  suggestion too: the assistant asks, and the run starts only after Apply (owner decision
  2026-12-19). The assistant may also ask for a picture of the 3D view (read-only). It cannot
  move the view (camera, plot, section, iso/clip): only the user does that.

Nothing listens on the network. The headless server talks over the program's standard input
and output only. The app's connection uses a private local pipe, never a network port
(CLAUDE.md rule 7).

## Protocol
- JSON-RPC 2.0, one JSON message per line, on standard input (requests) and standard output
  (replies). Messages and replies never contain a line break.
- Methods: `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`.
- Protocol version offered first: `2025-06-18`. The server also accepts `2025-03-26` and
  `2024-11-05` when the client asks for them. **To be checked** against the MCP
  specification (it could not be read when this was written).
- Errors in the message itself are JSON-RPC errors: `-32700` not JSON, `-32600` not a
  request (batches are not supported), `-32601` unknown method, `-32602` unknown tool or
  missing tool name.
- A tool that cannot do its job (bad arguments, a refused command, a failed run) returns a
  normal result with `"isError": true` and a plain-English message. The session goes on.
- A line that is not valid UTF-8 gets a `-32700` reply and the session goes on.
- Anything the CAD kernel prints is sent to standard error, so standard output carries
  replies only.

## Conventions
- Every tool maps to commands in `simplesim-core`. One tool call is one undo step.
- Every number carries its unit: `{"value": 50, "unit": "mm"}`, and vectors
  `{"x": 0, "y": 0, "z": -500, "unit": "N"}` (a missing component is 0). Units are converted
  to mm, N, MPa at the edge; numbers in replies use the project's display units.
  Accepted units: length `mm cm m in`; force `N kN lbf`; stress and pressure
  `Pa kPa MPa GPa psi ksi`; density `t/mm3 kg/m3 lb/in3`; acceleration `mm/s2 m/s2 in/s2 g`; moment
  `N*mm N*m lbf*in` (or with `·`); mass `kg g t lb`.
- A tool result is a single text item holding the reply `{ "ok", "message", "data" }`. `ok`
  is `false` exactly when `isError` is `true`; `data` is `null` then.
- `study` is a study id (number) or its name. It can be left out when the project has one
  study.
- Results are kept in memory by `run_study` and are not saved in the project. After the
  study changes, `results_summary` says the results are out of date.

## Tools

| Tool | Arguments | What it does |
|---|---|---|
| `project_new` | `name?` | Starts a new empty project (replaces the one in memory). |
| `project_open` | `path` | Opens a `.ssim` file. |
| `project_save` | `path?` | Saves; without a path, to the file opened or saved last. |
| `project_info` | – | Parts with faces (kind, area, centre, normal, radius) and CAD edges (`edges`: id, kind `line`/`arc`/`other`, length, start, end, midpoint, with units; empty for a part from a format 4 file until it is re-imported), studies (`parts`, `part_materials`, `gap_limit`, `joints`, `connectors`; material with `orthotropic` true/false, `material_orientation`, `free_parts`, mesh, fixtures, loads, status; `cell_info` has each cell's `summary` and `shared_with`, the ids of the other studies using the same cell), materials, face groups, cells, sections, edge groups, problems. |
| `list_bodies` | `path` | The solid bodies of a STEP/IGES file: number, name, faces, centre, size, volume. Changes nothing. |
| `import_bodies` | `path`, `bodies?` (numbers or names; all when left out), `name?` (one body), `study?` | Imports bodies as parts and adds them to the study beside its parts (makes "Study 1" when there is none). Joints between touching parts are found. One undo step. |
| `set_study_parts` | `parts` (names or ids, first one first), `study?` | Sets all the parts of a 3D study. |
| `place_part` | `part`, `moved?` (`{x, y, z, unit}`: how far the middle of the part is from where its CAD file has it), `turned?` (`{x, y, z}` degrees about its middle), `reset?` | Places a part by typed values; a value left out stays. |
| `face_to_face` | `part`, `face`, `onto_part`, `onto_face`, `same_way?`, `gap?` | Moves `part` so its face meets the face of another part (flat on flat, or round on round: one axis). |
| `set_part_material` | `part`, `study?` and one of `library`, `material_id`, `custom`, `use_study_material` | One part's own material, or the study's again. A project material with the same name and values is used again. |
| `set_gap_limit` | `gap_limit` (length or `"default"`), `study?` | The gap that counts as touching for the automatic joints. |
| `add_joint` | `a`, `b` (`{part, faces}` or `{face_group}`), `type?` (`bonded`, `sliding`, `not_joined`), `name?`, `gap_limit?`, `study?` | A joint between picked faces. Parts that touch are bonded by themselves. |
| `update_joint` | `joint` (id or name), and any of `name`, `type`, `a`, `b`, `gap_limit` | Changes a joint. Switch off with `apply_command` `set_suppressed`, delete with `delete`. |
| `add_connector` | `kind` (`rigid_link`, `spring`, `pin`, `bolt`), `name?`, `study?`; rigid link: `a`, `b`; spring: `a`, `b?` (left out: ground), `stiffness` (N/mm, N/m, lbf/in), `sideways_stiffness?`, `turning_stiffness?` (N*mm/rad, N*m/rad, lbf*in/rad), `start_force?`, `direction?`; pin: `holes` (list of `{part, faces}`; a hole in a sheet by its round edge, `{part, edge}` or `{part, circle_at}`), `diameter?`, `library`/`material_id`/`custom` or `stiff`, `hold_turning?`, `hold_sliding?`; bolt: `head` (`{part, edge}` or `{part, circle_at}`), `nut` (the same) or `thread` (`{part, faces}`; not in a sheet, which has no wall); rigid link and spring go on faces, also of sheets, `size?` (`"M8"` or `{diameter, head_diameter?, stress_area_mm2?}`; the size that fits the hole when left out), `strength` (`"8.8"` or `{material_id|library|custom}`), `tightening?` (`"none"`, `{"force"}` or `{"torque", "friction_factor?"}`; a torque gives the force only to about ±25 to 30 %) | Adds a connector. No contact; the bolt and pin check is not a design-code check. |
| `update_connector` | `connector` (id or name), `name?`, or `kind` with all fields of that kind | Changes a connector. |
| `replace_part` | `path`, `part?` (any part of the old file), `bodies?` (`[{"part", "body": n or null}]`) | A newer CAD file for the part and the other parts of its file. Where it is not clear which body a part becomes it is refused and says which bodies there are. |
| `import_part` | `path`, `name?` | Reads a STEP/IGES file as a part. If the project has no study, also makes "Study 1" (one undo step). |
| `apply_command` | `command` | Any `simplesim_core::Command` as JSON, the same JSON as in `simplesim-cli run` scripts. New commands (for example the 2D studies of M4) work with no new tool. `add_part` is refused: use `import_part`. `replace_part_geometry` is refused too (the new file would be missing): use `simplesim-cli reimport` or the app. |
| `undo`, `redo` | – | One step back or forward. |
| `add_fixture` | `kind` (`fixed`, `roller`, `hinge`, `displacement`, `elastic`, `cylindrical`), `faces` or `face_group` or `edges` (`part?`: needed when the study has several parts, since numbers start again on each; CAD edge ids of the part, a support along a line; only `fixed` and `displacement`; not with faces), `study?`, `name?`; displacement: `x?`/`y?`/`z?` (lengths, with units; at least one), `coordinate_system?` (id: the movements are along its axes); elastic: `stiffness_per_area` (`{"value", "unit"}`, units `N/mm3`, `lbf/in3`, `N/m3`) or `stiffness_total` (units `N/mm`, `lbf/in`, `N/m`; stored per area, divided by the total area of the faces) ; cylindrical: `radial?`, `tangential?`, `axial?`, each `"free"` (default), `"fixed"` or a movement (`{"value", "unit"}`; tangential in `deg`) | Adds a support. A cylindrical fixture is for round faces on one axis (3D). A hinge is for round faces (3D only; the solver refuses it in 2D). |
| `add_load` | `kind` (`force`, `pressure`, `gravity`, `torque`, `bearing`, `remote`, `force_per_area`, `centrifugal`), `faces` or `face_group`, `part?` (several parts), `study?`, `name?`; force: `force` (vector, N) or `normal` (force) and `distribution?` (`total` or `per_face`); pressure: `pressure` or `equation` (text of x, y, z, r in mm giving MPa, e.g. `"0.1 + 0.02*z"`); `coordinate_system?` (id: the equation's axes, and a force or force-per-area direction along its axes); force_per_area: `force_per_area` (stress unit) or `equation`, `direction?` (`{x, y, z}`, no unit; default into the face); centrifugal: `rpm`, `spin_axis` (`{"face": n}`, `{"edge": n}`, `{"global": "x"|"y"|"z"}` or `{"coordinate_system": id}`), `angular_acceleration?` (rad/s²); gravity: `acceleration?` (vector; default 1 g down); torque: `torque` (value above zero, with a moment unit `N*mm`, `N*m` or `lbf*in`), `axis` (`{"from_face": true}` for the axis of the first round face, or `{"direction": "x"|"y"|"z", "point": {x, y, z, unit}}`), `reverse?` (boolean); bearing: `bearing` (force vector with a unit); remote: `point` (vector, length), `force?` (vector), `moment?` (vector, moment), `mass?` (mass), `connection?` (`rigid`, default, or `flexible`) | Adds a load. Gravity and centrifugal act on the whole part. Equations, force per area, centrifugal loads and cylindrical fixtures are stored now; runs refuse them with a plain message until the solver supports them. Torque, bearing and remote are 3D only. Other loads: `apply_command`. |
| `set_material` | `study?` and one of `library` (name), `material_id`, `custom` (`name`, `youngs_modulus`, `poisson_ratio`, `density`, `yield_strength?`, `ultimate_strength?`, `compressive_strength?`, `orthotropic?`) | Chooses the study's material. A library name is an exact name or a text that fits only one built-in material. `orthotropic` = `{e1, e2, e3, g12, g13, g23}` (stresses with units) and `{nu12, nu13, nu23}` (numbers); then `youngs_modulus` and `poisson_ratio` may be left out (E1 and ν12 are used). One undo step. |
| `update_material` | `material_id`, `material` (the same fields as `custom`) | Replaces a material's values (its notes and source stay). Every study using it needs a re-run. |
| `set_material_orientation` | `study?`, `source` (`part_axes`, `edge`, `face`); part_axes: `direction1?` (`x`/`y`/`z`, default `x`), `stacked?` (default `z`); `part?` (several parts: the part that gets directions of its own, and the face is on it); edge: `edge_direction` (`{x, y, z}`, no unit, all three numbers), `stacked?`; face: `face` (a flat face of the study's part), `normal_is?` (`direction3`, default, or `direction1`), `other?` (axis for the other direction; default `x` when the normal is 3, `z` when it is 1) | Sets the material directions 1, 2, 3 of the study's material cell (only matters for an orthotropic material; linked studies share them). The axes are the part's own and turn with the part; `edge_direction` is given as the edge lies now. Returns the `directions` as they point now. A choice that gives no directions (same axis twice, a curved face, an axis along the normal) is refused in plain English. |
| `set_solver_settings` | `study?`, `free_parts` (`stop`, `soft_springs`, `inertia_relief`) | What a run does when the fixtures leave the part free to move. Default `stop`. `soft_springs`: weak springs to the ground at every node (the run's checks say what share of the load they take; above 0.1 % they warn). `inertia_relief`: the loads are balanced by the part's own inertia (needs a density; refused for a part with fixtures, or with a remote load that has a mass). Either way `run_study` and `results_summary` list a check line that says so. |
| `set_mesh` | `study?`, `quality?` (`draft` or `high`), `size?` (`"auto"` or a length) | Changes the study's mesh settings; what you leave out stays. |
| `add_split_line` | `kind`, `part?`, `name?`, `length_unit?` (`mm` default) | Divides faces of a part. `kind`: `{"type": "plane", "faces": [..], "plane": {"type": "axis", "axis": "x", "position": 40}}` (or `{"type": "parallel", "to": face, "distance": d}`), `{"type": "circle", "face", "centre": {x,y,z}, "diameter"}`, `{"type": "line", "face", "from": {x,y,z}, "to": {x,y,z}}` or `{"type": "offset", "face", "edge", "distance"}`. Only the split is given; SimpleSim works out the pieces. `needs_picking` names the loads and fixtures that will need faces. One undo step. |
| `add_split_point` | `place` (`{"edge", "from": "start"|"end", "at": {"type": "distance", "distance"} or {"type": "percent", "percent"}}`), `section?`, `name?`, `length_unit?` | Divides an edge of a 2D shape. One undo step. |
| `update_split_line`, `update_split_point` | `id`, `kind` or `place`, `length_unit?` | Changes a split. One undo step. |
| `delete_split` | `id` | Deletes a split line or point. One undo step. |
| `list_splits` | none | `split_lines`, `face_pieces` (`face`, `parent_face`, `area_mm2`, `centre_mm`), `split_points`, `edge_pieces` (`edge`, `parent_edge`, `length_mm`, `middle_mm`). Changes nothing. |
| `set_adaptive_meshing` | `on`, `study?`, `target_percent?` (5), `max_passes?` (5), `max_nodes?` (300000) | Turns adaptive meshing on or off; on also selects high quality elements. One undo step. |
| `set_design_study_adaptive` | `design_study`, `on` | Whether each run of a design study uses adaptive meshing. A change clears the table. One undo step. |
| `link_cell` | `from`, `to` (study id or name), `cell` (`geometry`, `material`, `mesh`, `fixtures`, `loads`) | `to` shares `from`'s cell. The material goes between any studies; the other cells only between two 3D or two 2D studies (2D fixtures and loads: same 2D shape). A refusal is a plain-English tool error and nothing changes. One undo step. |
| `copy_cell` | same | `to` gets its own copy (not for geometry). Same rules. |
| `unlink_cell` | `study?`, `cell` | The study gets its own copy of a cell it shares; refused if it is not shared. |
| `add_coordinate_system` | `name`; and `origin`, `x_point`, `xy_point` (vectors, length) or `face`, `edge` (of the study's part; `study?`) or `angles` (`{x, y, z}` degrees, turned about global X, then Y, then Z) with `origin?` | Adds a local coordinate system. Points on one line, an edge along the face's normal or a face that is neither flat nor round are refused in plain English. One undo step. |
| `add_design_study` | `name`, `study?`, `setting` (`{"load": id, "field?": "size"|"angular_acceleration"}`, `{"fixture": id, "field": "x"|"y"|"z"|"stiffness"|"radial"|"tangential"|"axial"}`, `{"thickness_of": part id, "faces?": [numbers]}` for a part calculated as a shell, `{"cross_section": id, "field": "diameter"|"height"|"width"|"side"|"wall"|"web"|"flange"|"thickness"}` for beams (side = height and width together), `"material"` or `"mesh_size"`), `values` (`{"from", "to", "steps"}` with steps = number of runs, 2–50; `{"list": [..]}`; or `{"materials": [ids]}`) | Adds a design study (set-up and an empty table; runs come later). Values in mm, N, MPa, N·mm, rpm, multiples of g, degrees as the setting needs. One undo step. |
| `set_report_settings` | `title?`, `author?`, `company?`, `notes?`, `plots?` (`von_mises`, `displacement`, `factor_of_safety`, `tresca`, `principal1`–`3`, `equivalent_strain`, `error_estimate`) | Sets the PDF report's texts and plots; missing texts are kept. Component plots in a coordinate system: `apply_command` with `set_report_settings`. One undo step. |
| `write_report` | `path`, `study?`, `logo?` (PNG or JPEG file) | Writes the study's PDF report to `path` (title page, set-up, mesh, results with the ticked plots, solve checks, design studies, notes; texts and plots from `set_report_settings`). Runs the study when it has no fresh results. Pictures are drawn when the `simplesim` program is next to the server (or named in `SIMPLESIM_APP`); otherwise the report has no pictures and the reply says so. Headless set only (it writes a file outside the project). No undo step. |
| `duplicate_study` | `study?`, `name` | A new study like `study` with copies of its material, mesh, fixtures and loads. The new study's id is first in `created`. |
| `run_study` | `study?` | Meshes and solves (3D and 2D) and returns the summary; with adaptive meshing, `adaptive` lists every pass and the messages (why it stopped, sharp corners). It blocks until the run ends and cannot be cancelled yet (while it runs, the server answers nothing else). Errors are the same plain-English ones as the app's Run button. |
| `run_design_study` | `design_study` (id or name) | Runs the design study: the base study once per value, one after another (blocks until all end, cannot be cancelled yet). Records the table (max von Mises, max displacement, min factor of safety, pass when the factor of safety is at least 1) as one undo step; a failing run shows in its row and the rest go on. The runs' results are not kept. |
| `results_summary` | `study?` | Results of the last run: maximum von Mises stress, maximum displacement, minimum factor of safety, `assembly` (null for one part without connectors; `parts`, `joints`, `connectors` with forces, `bolt_and_pin_check` with formula and source, `not_reliable`, `notes`), applied and reaction totals, `reactions` (per fixture: `fixture` id, `name`, `force` and `moment_about_origin`, in display units, and for a cylindrical fixture or a set movement along a coordinate system `own_directions`: `radial_force`, `torque_about_axis`, `axial_force`, or `coordinate_system` and `force` along its axes; 2D: plane strain per 1 mm, axisymmetric axial only), `max_equivalent_strain` (unit "none"), the solve checks. With adaptive meshing, `adaptive` has `passes` (nodes, elements, unknowns, estimated error %, maximum von Mises stress and displacement), `target_reached`, `stop_reason`, `sharp_corners` (message and position), `maximum_stress_is_reliable` and `messages`. The numbers match `simplesim-cli solve`. |
| `sample_points` | `points` (list of vectors, lengths), `field?`, `study?` | A result of the last run at each point. A point outside the part has `value: null`, never 0. A point just outside it (up to 5 % of an element's size, for example on a curved face) gets the nearest element's value with `near_boundary: true` and a note; every other row has `near_boundary: false`. 2D: the point is taken into the 2D plane (axisymmetric: its distance from the axis). A view: no undo step. |
| `sample_path` | `start` and `end` (vectors), or `points` (list of corners of a chain), `count?` (default 50), `field?`, `study?` | The result at `count` evenly spaced points along the line or chain: `distance`, `point`, `value` (null outside the part: a gap), `near_boundary` (true when just outside and the value is the nearest element's). A view. |
| `section_forces` | `start`, `end` (vectors), `stations?` (default 11, both ends included), `study?` | Cuts square to start→end at each station: `area`, `centroid`, the axes (`normal` along the line; `axis_2` = world Z made square to it, world X for a vertical line; `axis_1` = `axis_2` × `normal`), `axial` (N, + = tension), `shear_1`, `shear_2` (N), `torque`, `bending_1`, `bending_2` (moments about the cut's centroid). They are what the part beyond the cut puts on the part before it. A station whose cut misses the part has `cut: false`. 2D: only `axial`, `shear_1` (in-plane) and `bending_2` (in-plane); the others are null; plane strain is per 1 mm of thickness (`note` says so). Axisymmetric studies are refused. The forces come from the averaged nodal stress, so a force that statics says is zero shows a small value: recovery error that falls as the mesh gets finer (axial force on a cantilever's bending cut: 79, 39, 19 N for a 1000 N load at 20, 40, 60 elements along the beam). A view. |
| `hot_spots` | `field?`, `count?` (default 5), `separation?` (length; default 5 % of the part size), `smallest?` (default true for `factor_of_safety`), `study?` | The highest (or lowest) nodal values, at least `separation` apart, hottest first: `value`, `point`, `node`, nearest `face` (3D; with `part` when there are several) or `edge` (2D) and `distance_to_boundary`. A view. |
| `result_component` | `component` (x, y, z, xy, yz, zx, radial, hoop, axial), `quantity?` (displacement or stress; default stress), `coordinate_system?` (id; default the global axes), `points?`, `study?` | A displacement or stress component along a coordinate system's axes, or radial / hoop / axial about its Z axis (issue #301): `label`, the smallest and largest nodal value with their `point`, and the value at each point (3D and plane studies; points are refused in axisymmetric studies). A view. |

`field` is one of `von_mises` (default), `displacement`, `ux`, `uy`, `uz`, `sxx`, `syy`,
`szz`, `sxy`, `syz`, `szx`, `p1`, `p2`, `p3`, `tresca`, `hoop` (axisymmetric only) and
`factor_of_safety` (no unit; a point between nodes gets yield strength / the von Mises
stress read there; "no limit" is `value: null` with a note). The query tools need fresh
results (like `results_summary`) and change nothing. Methods and limits (corner-shape
search of curved elements, the 5 % boundary allowance, how section forces are integrated)
are in the module notes of `simplesim_core::results_sampling` and
`simplesim_core::section_forces`.

2D studies are made through `apply_command`; `run_study` and `results_summary` handle them.

### Fine models
A **fine model** is a small box of a part with its own, much finer mesh, for the stress at a
detail. Its cut faces move as the **full study** moved them. Loads and fixtures in the box apply
automatically and are locked: change them in the full study. Only 3D studies with one part and
no connectors can have them; a study can have several.

| Tool | Arguments | What it does |
|---|---|---|
| `add_fine_model` | `study?`, `name?`, one way to give the box, `quality?` (`high` default, `draft`), `element_size?` (`"auto"` default, or a length), `cut_limit_percent?` (default 5, at most 50) | Adds a fine model (one undo step). The box: `centre` and `size` (full lengths), or `corner1` and `corner2` (each with all of `x`, `y`, `z` and a unit), or `around_faces` (face numbers), or `around_hot_spot` (1 is the highest von Mises hot spot; needs current results). A suggested box says so in `notes`: it is only a start. |
| `update_fine_model` | `fine_model` (id or name), `name?`, and the arguments of `add_fine_model` | Changes or renames; what is not given stays. A new box or mesh makes the results out of date; a new name or limit does not. |
| `delete_fine_model` | `fine_model` | One undo step. |
| `list_fine_models` | `study?` | Boxes, mesh, limit and `results`: not run, up to date or OUT OF DATE. |
| `run_fine_model` | `fine_model?`, `study?`, `criterion?` | Meshes and solves it (waits). Returns the report below. |
| `fine_results` | `fine_model?`, `study?`, `criterion?` | The report of the last run again. Refused when out of date. |

**The full study.** When it has no current results it runs first, and those become the study's
results (the reply says why it ran). A study set to **draft** quality is run at **high** quality
first, for its fine models only: the study's settings and its own results do not change, and the
high-quality run is never reported as the study's results.

**The report** (text, and data in the project's display units): `table` (highest von Mises stress,
lowest factor of safety by `criterion`, largest displacement: full study, fine model, difference in
%), `highest_stress_is` (on, next to or away from the cut), `cut_check`, `loads_and_fixtures` (what
became of each), `cut_force` and `cut_moment_about_origin`, `reactions`, `reaction_total`,
`applied_total`, `fixture_disagreement_at_cut`, `full_run` (`own` or `high_quality`) and `notes`.

**The cut check** compares the stress on the cut faces in the full study and the fine model:
`difference_percent` (always shown), `limit_percent`, `passed`, `warning` when it fails (the cut is
too close to a detail, or the full study mesh is too coarse there), and both `reference_stress` (what
the percentages are of) and `highest_stress`. A failed check does not hide the results. **A passed
check is not a proof** that the fine model is right.

**Reading a fine model.** `sample_points`, `sample_path`, `section_forces`, `hot_spots`,
`result_component` and `results_summary` take `fine_model`. They then read that fine model (its area
only); without it they read the full study. The reply's `read_from` says which.

In the app, the AI can read `list_fine_models` and `fine_results`, and suggest `add_fine_model`,
`update_fine_model`, `delete_fine_model` and `run_fine_model` (with `reason`). A suggested run starts
only when you click Apply, as a study's run does; it waits for a run that is already going. A box
round faces needs current results of the study there. `fine_results` and reading a fine model
(`fine_model` in the queries above) work for the fine models you have run in this window since the
project was opened; results that are out of date are refused. The high-quality run that SimpleSim
makes of a draft study is never given to the AI as the study's results.

### Shells and beams
3D studies only; a 2D study refuses with its full reason, as do a joint between beams and a solid
and a run of a sheet or beam shorter than 3 times its thickness. Every change is one undo step,
and the joints are found again after it.

| Tool | Arguments | What it does |
|---|---|---|
| `list_cad_items` | `path` | Everything in a STEP/IGES file: solid bodies, loose surfaces, loose lines. Changes nothing. |
| `import_cad` | `path`, `surfaces?`, `lines?`, `bodies?`, `name?`, `study?` | Surfaces become a part calculated as a shell, lines a set of beams ("frame"). In a file with solids, surfaces and lines are left out unless `true`. Makes "Study 1" when there is none. |
| `make_shell` | `faces` or `face_group`, `part?`, `thickness?` | A shell from faces of a thin solid (all the faces of the shell, one side of the sheet). `data.faces` has `measured`, `typed` and `thickness_used` (null when missing); `data.thickness_notes` says why there is no measured one and which walls are left out. |
| `set_shell` | `part?`, `faces?` (all), `thickness?` (`{value, unit}` or `"measured"`), `position?` (`middle`, `top`, `bottom`; surface files) | Thickness and position of faces of a shell. |
| `set_part_solid` | `part?` | Back to a solid. |
| `add_cross_section`, `update_cross_section` | `shape`, `name?` / `section` | `{"type": "rectangle", "height": 20, "width": 10, "unit": "mm"}`; also `round_bar`, `round_tube`, `rectangular_tube`, `i_section`, `channel`, `angle`, `t_section`. |
| `add_frame` | `points` (vectors), `beams?` (`[[1,2],[2,3]]`; default one after the other), `section?`, `name?`, `study?` | Draws a frame. Points and beams are numbered from 1 as given. |
| `add_beams`, `move_beam_points`, `delete_beams` | `frame?`, `points`, `beams` | Edits a frame. |
| `set_beams` | `frame?`, `beams?` (all), `section?`, `direction?`, `hinge_a?`, `hinge_b?`, `a?`, `b?` | Section, its direction, hinges, ends. |
| `set_study_frames`, `set_frame_material` | `frames`; `frame` and a material | Which frames a study calculates, and their material. |
| `list_joints` | `study?` | Joints with id, type, whether switched off, and what they join. Changes nothing. |
| `switch_joint` | `joint`, `on` | Switches a joint off or on. |
| `replace_frame` | `path`, `frame?` | The lines of a newer CAD file for a frame that was read from a file (headless and command line only). |
| `beam_results` | `beam`, `frame?`, `study?` | Along one beam: at each place the six forces and the highest stress. Changes nothing. |

**What is refused.** The tools in this table refuse a key they would not read (the message
names the one that was probably meant), an empty list and a change that would change nothing.
The same holds for the sides of `add_joint` with `edges`, `beams` or `points`, and for the
`thickness_of` and `cross_section` settings of `add_design_study`, whose values are in mm.

**A newer CAD file.** `replace_part` also replaces the surfaces of a part from a surface file,
and measures a shell made from a solid again in the same undo step; the reply says what it
found. `replace_frame` does the same for beams from lines.

**Not for shells and beams yet.** `section_forces` refuses a study with shells or beams.
`sample_points` and `sample_path` refuse a study of shells and beams only; in a study that also
has solids they read the solids. For a beam use `beam_results`.

**Units of warnings.** Warnings and notes are sentences written in the units of the run. After a
change of the display units, `results_summary` and `beam_results` add `units_note`: "Warnings and
notes are in the units of the run (MPa, mm). Run again to see them in psi, in."

**Signs of the forces inside a beam** (`beam_results`, `results_summary` and the command line
print the same): the forces are what the part of the beam beyond a cut (towards end b) puts on
the part before it (towards end a), at the middle of the section's area. The beam's own axes: x
runs from end a to end b, y is the section's first axis, z is at right angles to both
(z = x × y). A pull above zero stretches the beam; below zero it is pressed together. Shear y
and shear z are the forces along y and z. Torque, bending y and bending z are moments about x, y
and z by the right-hand rule. A bending y above zero pulls the side of the section at z above
zero and presses the other side. A bending z above zero presses the side at y above zero and
pulls the other side.

**Loads and fixtures** use `add_load` and `add_fixture`: `edges` (with `part?`) for the edges of a
shell, or `frame` with `beams` or `points` for a frame. `add_joint` also takes `{part, edges}` and
`{frame, beams}` or `{frame, points}`. `set_mesh` has `shell_quality` (`high` unless set to
`draft`). Beams need a cross-section before their joints can be found.

**Results.** `results_summary` and `run_study` add `warnings` (those Simple mode shows too; the
message repeats them after "WARNING:") and `shells_and_beams`: `items` (stress, factor of safety,
movement and mass per part and frame), `shells` (highest von Mises stress at top, middle, bottom
and the higher of both sides), `frames` (per beam: forces at both ends and their ranges, highest
stress, factor of safety), `other_warnings` and every one of the `notes`. Joint forces are in
`assembly.joints`, reactions in `reactions`. `write_report` has the shells, beams and warnings
as text and tables.

### The same from the command line

`simplesim-cli run <file> <script.json>` takes the steps `add_split_line`, `add_split_point`,
`update_split_line`, `update_split_point` and `delete_split` (`{"step": "add_split_line",
"part": 1, "kind": {..}}`, lengths in mm) and the commands `set_adaptive_meshing` and
`set_design_study_adaptive`. Split commands written by hand (with their pieces) are refused.
`info` lists the splits, the pieces and the adaptive settings; `solve` prints the passes, why
it stopped and the sharp-corner notes; `design` prints the table.

Several parts: a script takes the steps `import_bodies`, `set_study_parts`, `place_part`,
`face_to_face`, `set_part_material`, `set_gap_limit`, `add_joint`, `update_joint`,
`add_connector`, `update_connector`, `replace_part` and `replace_frame` with the arguments of the tools of the
same names (paths are relative to the script's folder). `bodies` lists a file's bodies,
`import --bodies 0,2` and `reimport --body <part>=<n>` choose them (`reimport --frame <name>`
replaces the lines of a frame), `info` lists parts,
materials, joints and connectors (`--json yes`: every number), `measure --part` picks the
part, and `solve` prints the numbers per part, joint and connector with every note. Both the
command line and the tools find the automatic joints again after every change.

Shells and beams: `import` of a file without a solid makes a shell from its surfaces and a
frame from its lines, and `bodies` lists them. A script takes the steps `import_cad`,
`make_shell`, `set_shell`, `set_part_solid`, `add_frame`, `add_beams`, `move_beam_points`,
`set_beams`, `delete_beams`, `add_cross_section`, `update_cross_section`, `set_study_frames`,
`set_frame_material` and `switch_joint` with the arguments of the tools; loads and fixtures are
the commands `add_load` and `add_fixture`. `info` lists shells, frames, cross-sections and
joints, `solve` prints the warnings, sheet stresses, beam end forces and joint forces, and
`results <file> "beam:Frame 1:2"` the values along a beam.

### Fine models from the command line
Lengths are typed and printed in the project's display units. Nothing is run or saved unless said.

```
simplesim-cli fine add bracket.ssim --centre 5,25,45 --size 20,30,30
simplesim-cli fine add bracket.ssim --faces 4          # or --hot-spot 1, or --corners X,Y,Z:X,Y,Z
simplesim-cli fine change bracket.ssim "Fine model 1" --size 25,30,30 --limit 7
simplesim-cli fine rename bracket.ssim "Fine model 1" Root
simplesim-cli fine list bracket.ssim
simplesim-cli fine run bracket.ssim Root --csv root.csv --vtu root.vtu
simplesim-cli fine delete bracket.ssim Root
```

`fine run` keeps nothing in the file, so it always runs the full study first.

### Example
Request (one line in practice):

```json
{"jsonrpc": "2.0", "id": 5, "method": "tools/call",
 "params": {"name": "add_load", "arguments": {"kind": "force", "faces": [4],
   "force": {"x": 0, "y": 0, "z": -1, "unit": "kN"}}}}
```

Reply:

```json
{"jsonrpc": "2.0", "id": 5, "result": {"isError": false, "content": [{"type": "text",
 "text": "{\"ok\":true,\"message\":\"Done: Add load 'Force'.\",\"data\":{\"created\":[31],\"description\":\"Add load 'Force'\"}}"}]}}
```

A tool that fails:

```json
{"ok": false, "message": "This project has no study yet. Import a part first.", "data": null}
```

`results_summary` data (values in the project's display units):

```json
{"study": {"id": 2, "name": "Study 1"},
 "mesh": {"element": "Tet10", "elements": 1960, "nodes": 3523, "notes": []},
 "max_von_mises": {"value": 29.9, "unit": "MPa"},
 "max_displacement": {"value": 1.02, "unit": "mm"},
 "min_factor_of_safety": {"value": 8.3, "note": "Minimum factor of safety (yield strength / von Mises)."},
 "applied_total": {"x": 0, "y": 0, "z": -1000, "unit": "N"},
 "reaction_total": {"x": 0, "y": 0, "z": 1000, "unit": "N"},
 "reactions": [{"fixture": 3, "name": "Fixed support",
   "force": {"x": 0, "y": 0, "z": 1000, "unit": "N"},
   "moment_about_origin": {"x": 10000, "y": -200000, "z": 0, "unit": "N·mm"}}],
 "max_equivalent_strain": {"value": 1.4e-4, "unit": "none", "note": "Von Mises equivalent strain sqrt(2/3 e':e') (no unit); strains use engineering shears."},
 "checks": [{"ok": true, "text": "✓ Forces balance (0.000 %)"}, {"ok": true, "text": "✓ Moments balance (0.000 %)"}],
 "all_checks_ok": true, "mesh_seconds": 0.4, "solve_seconds": 0.1}
```

(The numbers above only show the shape of the reply; they are not a benchmark.)

## In the app
While SimpleSim is open, an AI program (Claude Desktop, Claude Code) can connect to the
window and use the tools below. The protocol, the error codes and the reply shape
`{ok, message, data}` are the same as in the headless server.

The AI program starts SimpleSim's helper program `simplesim-bridge` (no arguments). The
bridge passes each message to the open window through a private local pipe (see "The pipe"
below). Only one window at a time can hold the pipe.

### What the AI may do
- **Read freely.** The AI can read the project, the latest results, the list of your
  questions and its own suggestions. Reading changes nothing.
- **Suggest, never change.** Every change the AI wants is a pending suggestion. It has a
  one-line summary, the AI's reason and a ghost preview in the 3D view. Nothing changes until
  you click **Apply** (one normal undo step) or **Reject**. **Apply all** applies every
  pending suggestion. Reject tells the AI no.
- **Runs need Apply.** A run the AI asks for ("Run study 'Bracket'") is a suggestion. It
  starts only after you click Apply. It can also wait in the "Run all" queue while another
  run is going.
- **Pictures.** `view_picture` gives a PNG of the 3D view exactly as you see it. It does not
  turn the camera or change what is shown.
- **It cannot move the view.** The AI cannot change the camera, the plot, the section, the
  deformed shape or iso/clip. Only you change those.
- **Not offered in the app:** `project_new`, `project_open`, `project_save`, `import_part`,
  `list_bodies`, `import_bodies`, `replace_part`, `replace_frame`, `list_cad_items`, `import_cad`,
  `undo` and `redo`. You do those yourself.
- **Questions for the AI.** Right-click an item and choose **Ask AI about this**. Items: a
  work tree item, a result plot, a warning or a hot spot. The item goes to the Agent tab's
  "Questions for the AI" list, and the AI can read it. A ready-made question is also copied
  to the clipboard, so you can paste it into Claude. The AI marks each question as read.
  Remove a question with **Remove**.

### Live tools
Each suggest tool takes the same arguments as its headless tool (see the table above), plus
`reason` (required: one line for the user) and `summary?`. The user always sees a one-line
summary that SimpleSim works out itself from the change (`Add fixture 'Base': fixed, on 1 face`,
`Change load 'Push': 500 N → 750 N`, `Run study 'Bracket' (about 4 s)`). A `summary` the AI
gives never replaces it: it is shown with the reason (`Claude: "<summary> — <reason>"`). The reply
is, for example: `Suggested (s3): Add fixture 'Base': fixed, on 1 face. Nothing changes until
the user clicks Apply.` Every number carries its unit.

| Tool | Arguments | What it does |
|---|---|---|
| `project_info` | – | Same as headless: describes the project. Changes nothing. |
| `results_summary` | `study?` | Same as headless: the main results of the last run. Results are the window's latest; out-of-date results say so. |
| `app_status` | – | What is open in SimpleSim: the file, the study you have chosen, the display units, how many of its suggestions wait for you and how many questions you have sent. Changes nothing. |
| `sample_points` | `points`, `field?`, `study?` | Same as headless: a result at each point. Points outside the part have no value (null), never 0. A view: changes nothing. |
| `sample_path` | `start` and `end`, or `points`, `count?`, `field?`, `study?` | Same as headless: a result along a straight line or a chain of points. Changes nothing. |
| `section_forces` | `start`, `end`, `stations?`, `study?` | Same as headless: the force and moment carried across cuts along a line. Changes nothing. |
| `hot_spots` | `field?`, `count?`, `separation?`, `smallest?`, `study?` | Same as headless: the highest (or lowest) values of a result, with their position. Changes nothing. |
| `result_component` | `component`, `quantity?`, `coordinate_system?`, `points?`, `study?` | Same as headless: a displacement or stress component in a coordinate system (radial, hoop, axial too). Changes nothing. |
| `list_questions` | – | Your "Questions for the AI", and whether the AI has read each. Changes nothing. |
| `read_question` | `id` (for example `"q1"`) | Reads one question in full (its details and data) and marks it as read for you. |
| `list_suggestions` | – | Your pending suggestions, and the log: applied, run_started, rejected, failed (with why), withdrawn or dropped. Changes nothing. |
| `view_picture` | – | A PNG of the 3D view as you see it now, with a text line that says what it shows (study, plot and unit, deformed shape on or off with its scale, section on or off). Read-only. |
| `add_fixture` | as headless, plus `reason`, `summary?` | Suggests a fixture. Nothing changes until Apply. |
| `add_load` | as headless, plus `reason`, `summary?` | Suggests a load. Nothing changes until Apply. |
| `set_material` | as headless, plus `reason`, `summary?` | Suggests the study's material. Nothing changes until Apply. |
| `update_material` | as headless, plus `reason`, `summary?` | Suggests new values for a material. Nothing changes until Apply. |
| `set_material_orientation` | as headless, plus `reason`, `summary?` | Suggests the directions of an orthotropic material. Nothing changes until Apply. |
| `set_solver_settings` | as headless, plus `reason`, `summary?` | Suggests what a run does when the part can move freely. Nothing changes until Apply. |
| `set_mesh` | as headless, plus `reason`, `summary?` | Suggests mesh settings. Nothing changes until Apply. |
| `add_split_line`, `update_split_line`, `add_split_point`, `update_split_point`, `delete_split` | as headless, plus `reason`, `summary?` | Suggests a split; the reply's `needs_picking` names what will need faces. Nothing changes until Apply. A split suggestion is refused if the splits changed after it was made. |
| `set_adaptive_meshing`, `set_design_study_adaptive` | as headless, plus `reason`, `summary?` | Suggests the adaptive meshing setting. Nothing changes until Apply. |
| `list_splits` | none | As headless. Changes nothing. |
| `link_cell` | as headless, plus `reason`, `summary?` | Suggests sharing a cell between two studies. Nothing changes until Apply. |
| `copy_cell` | as headless, plus `reason`, `summary?` | Suggests giving a study its own copy of a cell. Nothing changes until Apply. |
| `unlink_cell` | as headless, plus `reason`, `summary?` | Suggests that a study takes its own copy of a shared cell. Nothing changes until Apply. |
| `duplicate_study` | as headless, plus `reason`, `summary?` | Suggests a new study like an existing one. Nothing changes until Apply. |
| `apply_command` | as headless, plus `reason`, `summary?` | Suggests any change written as a core command. Nothing changes until Apply. |
| `add_coordinate_system`, `add_design_study`, `set_report_settings` | as headless, plus `reason`, `summary?` | Suggests a coordinate system, a design study or report settings. Nothing changes until Apply. |
| `list_joints`, `beam_results` | as headless | As headless. Changes nothing. |
| `make_shell`, `set_shell`, `set_part_solid`, `add_frame`, `add_beams`, `move_beam_points`, `set_beams`, `delete_beams`, `add_cross_section`, `update_cross_section`, `set_study_frames`, `set_frame_material`, `switch_joint` | as headless, plus `reason`, `summary?` | Suggests a change to shells or beams. `make_shell` measures the thickness when it is suggested; the reply says what it found. Nothing changes until Apply. |
| `run_study` | `study?`, `reason`, `summary?` | Suggests a run. The run starts only when you click Apply. Read the results afterwards with `results_summary`. |
| `list_fine_models`, `fine_results` | as headless | As headless. Changes nothing. |
| `add_fine_model`, `update_fine_model`, `delete_fine_model` | as headless, plus `reason`, `summary?` | Suggests a fine model or a change to one. Nothing changes until Apply. |
| `run_fine_model` | `fine_model`, `study?`, `reason`, `summary?` | Suggests running a fine model (its full study first when needed). The run starts only when you click Apply. Read the report afterwards with `fine_results`. |
| `run_design_study` | `design_study`, `reason`, `summary?` | Suggests running a design study (its base study once per value). The runs start only when you click Apply; the table fills in the app's Design study window and is saved in the project. |
| `withdraw_suggestion` | `id` (for example `"s3"`) | Takes back one of the AI's own suggestions that still waits for you. |

The suggest tools' descriptions in the program start with "Suggests a change to the user:"
and end with "Nothing changes until the user clicks Apply."

### The Agent tab
The **Agent** tab (in Simple and Advanced mode) shows:
- the connection line: **"Claude connected"** (with a count when several programs are
  connected), or **"No AI connected"**;
- your pending suggestions, with Apply and Reject (a red badge shows how many are new);
- the **log** of what happened, in order (applied, rejected, run started, could not apply,
  withdrawn, dropped). An applied change has **Undo**, which works only on the newest step.
  Ctrl+Z works too. A run has no Undo: it changes no setting;
- **Questions for the AI**.

When new suggestions arrive while the Agent tab is closed, a small note at the lower right
says, for example, "Claude suggests 3 changes". Click it to open the tab. Nothing opens by
itself.

When no program is connected, the tab shows the panel **"How to connect Claude"** (below).

### The bridge
`simplesim-bridge` is a small program in the download, next to `simplesim.exe`. It passes
requests from the AI program to SimpleSim and passes the replies back. It connects again for
each request, so it works if you open SimpleSim after the AI program starts. If the window
closes and opens again, the bridge connects to it again on the next request.

With SimpleSim closed, the bridge answers itself:
- `initialize`, `ping` and `tools/list` are answered as usual, so the AI program still sees
  the tool list;
- every tool call gets the reply "SimpleSim is not open. Open SimpleSim and try again."

Other replies from the bridge:
- "SimpleSim is busy — try again." The window did not answer within 30 seconds.
- "SimpleSim closed before it answered. Check list_suggestions, then try again." The window
  may have received a tool call that changes things (for example a suggestion) and did not
  answer. The bridge never sends such a call twice, so a suggestion never appears twice. Check
  `list_suggestions` before you try again.

Only one SimpleSim window can hold the pipe. A second window shows "Another SimpleSim window is
connected to the AI." in its own Agent tab; the bridge talks to the first window.

The picture tool waits up to 10 seconds for the window. Its plain-English errors are: the
view is in Compare mode, the window is minimised, and "no answer in 10 seconds".

### The pipe
The bridge and the window talk through a private local pipe. Nothing else can reach it, and
it is never a network port, not even on localhost.
- **Windows:** a named pipe `\\.\pipe\simplesim-<your Windows user name>`. It admits only your
  user account and refuses clients from other computers.
- **Linux:** a Unix socket named `simplesim.sock` in `$XDG_RUNTIME_DIR` (a folder only your
  user can open). If that is not set, the socket is in `/tmp/simplesim-<your user id>/`, a
  folder made with permissions 700.
- **`SIMPLESIM_PIPE`:** an environment variable that sets another pipe name. Tests use it. Most
  people never need it.

### Connect Claude Desktop / Claude Code
Open the **Agent** tab. When no program is connected, the panel **"How to connect Claude"**
shows two boxes, each with a **Copy** button. The text below is what the tab shows, with the
real folder of your SimpleSim program (here the example folder `C:\SimpleSim\`; the tab shows
the folder where `simplesim.exe` is).

1. Open Claude Desktop → Settings → Developer → Edit config (Claude Code: run the command at
   the end of step 2 in a terminal).
2. Paste this inside `"mcpServers"` in that file (if the file is empty, paste the whole
   block). It starts SimpleSim's small helper program; nothing uses the network:

```json
{
  "mcpServers": {
    "simplesim": { "command": "C:\\SimpleSim\\simplesim-bridge.exe" }
  }
}
```

   Claude Code, in a terminal:

```
claude mcp add simplesim -- "C:\SimpleSim\simplesim-bridge.exe"
```

3. Restart Claude. This line turns green in the Agent tab: **"Claude connected"**.

The menu names in step 1 and the config file location are **to be checked** against the
current Claude documentation.

Claude can read the model and suggest changes. It cannot change anything or start a run
until you click Apply.

## Headless server: use it from Claude Desktop or Claude Code
SimpleSim needs Gmsh to read CAD files (see the install notes). Use the full path of
`simplesim-cli`.

**Claude Code** (local server, command and arguments):

```
claude mcp add simplesim -- C:\dev\SimpleSim\simplesim-cli.exe mcp
```

**Claude Desktop**: open Settings → Developer → Edit Config and add the server to
`claude_desktop_config.json`, then restart Claude Desktop:

```json
{
  "mcpServers": {
    "simplesim": {
      "command": "C:\\dev\\SimpleSim\\simplesim-cli.exe",
      "args": ["mcp"]
    }
  }
}
```

The menu names and the config file location above are **to be checked** against the current
Claude documentation. To try the server by hand, run `simplesim-cli mcp` and type
`{"jsonrpc":"2.0","id":1,"method":"tools/list"}` followed by Enter.
