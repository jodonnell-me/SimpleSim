# MCP: tools for AI assistants

SimpleSim has an MCP server so scripts and AI assistants (Claude Desktop, Claude Code, …)
can set up and run studies. MCP is a standard way for an assistant to call tools.

- **Headless** (`simplesim-cli mcp`, built in M7, described below): full access, no window.
  Used for scripts, automated testing and benchmarks.
- **In the app** (M7, tool set built; the connection comes next, see "In the app" below): an assistant connects to the running SimpleSim, can
  **read** everything and **suggest** changes. Suggestions appear as pending changes in the
  Agent tab with a ghost preview; the user clicks Apply or Reject. A run is a suggestion
  too: the assistant asks, and the run starts only after Apply (owner decision 2026-12-19).
  The assistant may also ask for a picture of the 3D view (read-only). It cannot move the
  view (camera, plot, section, iso/clip): only the user does that.

Nothing listens on the network. The headless server talks over the program's standard input
and output only (CLAUDE.md rule 7).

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
| `project_info` | – | Parts with faces (kind, area, centre, normal, radius), studies (material with `orthotropic` true/false, `material_orientation`, `free_parts`, mesh, fixtures, loads, status; `cell_info` has each cell's `summary` and `shared_with`, the ids of the other studies using the same cell), materials, face groups, cells, sections, edge groups, problems. |
| `import_part` | `path`, `name?` | Reads a STEP/IGES file as a part. If the project has no study, also makes "Study 1" (one undo step). |
| `apply_command` | `command` | Any `simplesim_core::Command` as JSON, the same JSON as in `simplesim-cli run` scripts. New commands (for example the 2D studies of M4) work with no new tool. `add_part` is refused: use `import_part`. `replace_part_geometry` is refused too (the new file would be missing): use `simplesim-cli reimport` or the app. |
| `undo`, `redo` | – | One step back or forward. |
| `add_fixture` | `kind` (`fixed`, `roller`, `hinge`, `displacement`, `elastic`), `faces` or `face_group`, `study?`, `name?`; displacement: `x?`/`y?`/`z?` (lengths, with units; at least one); elastic: `stiffness_per_area` (`{"value", "unit"}`, units `N/mm3`, `lbf/in3`, `N/m3`) or `stiffness_total` (units `N/mm`, `lbf/in`, `N/m`; stored per area, divided by the total area of the faces) | Adds a support. A hinge is for round faces (3D only; the solver refuses it in 2D). |
| `add_load` | `kind` (`force`, `pressure`, `gravity`, `torque`, `bearing`, `remote`), `faces` or `face_group`, `study?`, `name?`; force: `force` (vector, N) or `normal` (force) and `distribution?` (`total` or `per_face`); pressure: `pressure`; gravity: `acceleration?` (vector; default 1 g down); torque: `torque` (value above zero, with a moment unit `N*mm`, `N*m` or `lbf*in`), `axis` (`{"from_face": true}` for the axis of the first round face, or `{"direction": "x"|"y"|"z", "point": {x, y, z, unit}}`), `reverse?` (boolean); bearing: `bearing` (force vector with a unit); remote: `point` (vector, length), `force?` (vector), `moment?` (vector, moment), `mass?` (mass), `connection?` (`rigid`, default, or `flexible`) | Adds a load. Gravity acts on the whole part. Torque, bearing and remote are 3D only. Other loads: `apply_command`. |
| `set_material` | `study?` and one of `library` (name), `material_id`, `custom` (`name`, `youngs_modulus`, `poisson_ratio`, `density`, `yield_strength?`, `ultimate_strength?`, `compressive_strength?`, `orthotropic?`) | Chooses the study's material. A library name is an exact name or a text that fits only one built-in material. `orthotropic` = `{e1, e2, e3, g12, g13, g23}` (stresses with units) and `{nu12, nu13, nu23}` (numbers); then `youngs_modulus` and `poisson_ratio` may be left out (E1 and ν12 are used). One undo step. |
| `update_material` | `material_id`, `material` (the same fields as `custom`) | Replaces a material's values (its notes and source stay). Every study using it needs a re-run. |
| `set_material_orientation` | `study?`, `source` (`part_axes`, `edge`, `face`); part_axes: `direction1?` (`x`/`y`/`z`, default `x`), `stacked?` (default `z`); edge: `edge_direction` (`{x, y, z}`, no unit, all three numbers), `stacked?`; face: `face` (a flat face of the study's part), `normal_is?` (`direction3`, default, or `direction1`), `other?` (axis for the other direction; default `x` when the normal is 3, `z` when it is 1) | Sets the material directions 1, 2, 3 of the study's material cell (only matters for an orthotropic material; linked studies share them). Returns the resolved `directions`. A choice that gives no directions (same axis twice, a curved face, an axis along the normal) is refused in plain English. |
| `set_solver_settings` | `study?`, `free_parts` (`stop`, `soft_springs`, `inertia_relief`) | What a run does when the fixtures leave the part free to move. Default `stop`. `soft_springs`: weak springs to the ground at every node (the run's checks say what share of the load they take; above 0.1 % they warn). `inertia_relief`: the loads are balanced by the part's own inertia (needs a density; refused for a part with fixtures, or with a remote load that has a mass). Either way `run_study` and `results_summary` list a check line that says so. |
| `set_mesh` | `study?`, `quality?` (`draft` or `high`), `size?` (`"auto"` or a length) | Changes the study's mesh settings; what you leave out stays. |
| `link_cell` | `from`, `to` (study id or name), `cell` (`geometry`, `material`, `mesh`, `fixtures`, `loads`) | `to` shares `from`'s cell. The material goes between any studies; the other cells only between two 3D or two 2D studies (2D fixtures and loads: same 2D shape). A refusal is a plain-English tool error and nothing changes. One undo step. |
| `copy_cell` | same | `to` gets its own copy (not for geometry). Same rules. |
| `unlink_cell` | `study?`, `cell` | The study gets its own copy of a cell it shares; refused if it is not shared. |
| `duplicate_study` | `study?`, `name` | A new study like `study` with copies of its material, mesh, fixtures and loads. The new study's id is first in `created`. |
| `run_study` | `study?` | Meshes and solves and returns the summary. It blocks until the run ends and cannot be cancelled yet (while it runs, the server answers nothing else). Errors are the same plain-English ones as the app's Run button. |
| `results_summary` | `study?` | Results of the last run: maximum von Mises stress, maximum displacement, minimum factor of safety, applied and reaction totals, `reactions` (per fixture: `fixture` id, `name`, `force` and `moment_about_origin`, in display units; 2D: plane strain per 1 mm, axisymmetric axial only), `max_equivalent_strain` (unit "none"), the solve checks. The numbers match `simplesim-cli solve`. |
| `sample_points` | `points` (list of vectors, lengths), `field?`, `study?` | A result of the last run at each point. A point outside the part has `value: null`, never 0. A point just outside it (up to 5 % of an element's size, for example on a curved face) gets the nearest element's value with `near_boundary: true` and a note; every other row has `near_boundary: false`. 2D: the point is taken into the 2D plane (axisymmetric: its distance from the axis). A view: no undo step. |
| `sample_path` | `start` and `end` (vectors), or `points` (list of corners of a chain), `count?` (default 50), `field?`, `study?` | The result at `count` evenly spaced points along the line or chain: `distance`, `point`, `value` (null outside the part: a gap), `near_boundary` (true when just outside and the value is the nearest element's). A view. |
| `section_forces` | `start`, `end` (vectors), `stations?` (default 11, both ends included), `study?` | Cuts square to start→end at each station: `area`, `centroid`, the axes (`normal` along the line; `axis_2` = world Z made square to it, world X for a vertical line; `axis_1` = `axis_2` × `normal`), `axial` (N, + = tension), `shear_1`, `shear_2` (N), `torque`, `bending_1`, `bending_2` (moments about the cut's centroid). They are what the part beyond the cut puts on the part before it. A station whose cut misses the part has `cut: false`. 2D: only `axial`, `shear_1` (in-plane) and `bending_2` (in-plane); the others are null; plane strain is per 1 mm of thickness (`note` says so). Axisymmetric studies are refused. The forces come from the averaged nodal stress, so a force that statics says is zero shows a small value: recovery error that falls as the mesh gets finer (axial force on a cantilever's bending cut: 79, 39, 19 N for a 1000 N load at 20, 40, 60 elements along the beam). A view. |
| `hot_spots` | `field?`, `count?` (default 5), `separation?` (length; default 5 % of the part size), `smallest?` (default true for `factor_of_safety`), `study?` | The highest (or lowest) nodal values, at least `separation` apart, hottest first: `value`, `point`, `node`, nearest `face` (3D) or `edge` (2D) and `distance_to_boundary`. A view. |

`field` is one of `von_mises` (default), `displacement`, `ux`, `uy`, `uz`, `sxx`, `syy`,
`szz`, `sxy`, `syz`, `szx`, `p1`, `p2`, `p3`, `tresca`, `hoop` (axisymmetric only) and
`factor_of_safety` (no unit; a point between nodes gets yield strength / the von Mises
stress read there; "no limit" is `value: null` with a note). The query tools need fresh
results (like `results_summary`) and change nothing. Methods and limits (corner-shape
search of curved elements, the 5 % boundary allowance, how section forces are integrated)
are in the module notes of `simplesim_core::results_sampling` and
`simplesim_core::section_forces`.

2D studies and results (maximum hoop stress) are reached through `apply_command` once M4
lands; `results_summary` will report them then.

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
 "checks": [{"ok": true, "text": "✓ Forces balance (0.000 %)"}],
 "all_checks_ok": true, "mesh_seconds": 0.4, "solve_seconds": 0.1}
```

(The numbers above only show the shape of the reply; they are not a benchmark.)

## In the app
While SimpleSim is open, a connected assistant gets this tool set (`simplesim_mcp::live`). The
protocol, error codes and reply shape `{ok, message, data}` are the same as headless. The
assistant starts the helper program `simplesim-bridge` (no arguments), which talks to the open
window through a private local pipe (Windows named pipe `\\.\pipe\simplesim-<user>`, a Unix
socket on Linux; no network port). With SimpleSim closed the bridge answers tool calls with
"SimpleSim is not open. Open SimpleSim and try again." The full setup text comes with the docs.

| Tool | What it does |
|---|---|
| `project_info`, `results_summary`, `sample_points`, `sample_path`, `section_forces`, `hot_spots` | Read, same arguments and replies as headless. Results are the window's latest; out-of-date results say so |
| `app_status` | Open file, chosen study, display units, pending suggestions, questions |
| `list_questions`, `read_question {id: "q1"}` | The user's "Questions for the AI"; reading one marks it read |
| `list_suggestions` | Pending suggestions and the log (applied, run_started, rejected, failed, withdrawn, dropped) |
| `view_picture` | A PNG of the 3D view as the user sees it (MCP image content, long side at most 1024 px) and a text line saying what it shows (study, plot and unit, deformed on/off and scale, section on/off). Read-only; errors in plain English (Compare, minimised, no answer in 10 s) |
| `add_fixture`, `add_load`, `set_material`, `update_material`, `set_material_orientation`, `set_solver_settings`, `set_mesh`, `link_cell`, `copy_cell`, `unlink_cell`, `duplicate_study`, `apply_command` | Suggest: same arguments as headless plus `reason` (required) and `summary`. The change waits for Apply. The user sees a one-line summary that SimpleSim works out itself (`Add fixture 'Base': fixed, on 1 face`, `Change load 'Push': 500 N → 750 N`, `Run study 'Bracket' (about 4 s)`); a `summary` you give is shown with the reason (`Claude: <summary> — <reason>`). Reply: `Suggested (s3): Add fixture 'Base': fixed, on 1 face. Nothing changes until the user clicks Apply.` |
| `run_study` | Suggests a run; it starts only after Apply |
| `withdraw_suggestion {id: "s3"}` | Takes back the program's own pending suggestion |

Not offered in the app: `project_new`, `project_open`, `project_save`, `import_part`, `undo`,
`redo` (the user does those), and nothing that turns the camera or changes the plot, section,
deformed shape or iso/clip.

## Use it from Claude Desktop or Claude Code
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
