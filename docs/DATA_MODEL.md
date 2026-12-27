# Data model

> **Draft for owner review.** Nothing is built yet. Changes after M0 need a file-format
> version bump and a migration.

## Units and axes
- Internally every number is an f64 in **mm, N, MPa (N/mm²)**, with mass in tonnes (t),
  density in t/mm³ and time in seconds. This is a consistent set: no conversion factors in
  the solver.
- **Z is up**; gravity points in −Z by default.
- The user picks display units per project: **mm-N-MPa** (default), **IPS** (in, lbf, psi)
  or **SI** (m, N, Pa). Conversion happens only at the edges: the UI, MCP tools and
  import/export. MCP numbers always carry their unit (`{"value": 50, "unit": "mm"}`).

## Structure

```
Project { format_version, name, display_units }
├─ parts[]           Part { id, name, step (embedded file + hash), faces[], edges[],
│                            split_lines[], division?,                (file version 9)
│                            body? { index, name? }, placement?,
│                            file_geometry? { faces[], edges[] },     (file version 10)
│                            shell? { source, faces[], edges[] } }    (file version 12)
│                     Face { id, kind (plane | cylinder | cone | sphere | other),
│                            area, centroid, normal or axis, radius, fingerprint }
│                     PartEdge { id, kind (line | arc | other), length,
│                                start, end, midpoint, fingerprint,   (file version 5)
│                                circle? { centre, normal, radius } }  (file version 7)
├─ face_groups[]     FaceGroup { id, name, part, faces[] }
├─ materials[]       Material { id, name, E, ν, ρ, yield, ultimate, compressive, notes, source,
│                               orthotropic? }
├─ material_cells[]  { id, name, material, orientation } ┐  Project-level "cells".
│                     + own[] { part, material, orientation }        (file version 10)
│                     + own_frames[] { frame, material }             (file version 12)
├─ mesh_cells[]      { id, name, MeshSettings }      │  A study points at one of each.
├─ fixture_cells[]   { id, name, fixtures[] }        │  Two studies pointing at the same
├─ load_cells[]      { id, name, loads[] }           ┘  cell are linked.
├─ sections[]        Section { id, name, part, source, axes, axis?, edges[] }  (2D studies)
│                     SectionEdge { id, kind (line | arc | other), length,
│                                   start, end, midpoint, fingerprint }
│                     + split_points[], division?                       (file version 9)
├─ edge_groups[]     EdgeGroup { id, name, section, edges[] }          (2D studies)
├─ studies[]         Study { id, name, kind, dimension, section?, part, material_cell,
│                      mesh_cell, fixture_cell, load_cell, solver_settings, status,
│                      assembly { more_parts[], joints[], connectors[],
│                                 gap_limit?, search?,                 (file version 10)
│                                 frames[] },                          (file version 12)
│                      fine_models[] }                                  (file version 11)
├─ links[]           CellLink { cell, from (study), to (study), colour 0–7 }   (file version 6)
├─ coordinate_systems[]  CoordinateSystem { id, name, definition, frame }     (file version 7)
├─ frames[]          BeamFrame { id, name, points[], beams[], source? } (file version 12)
├─ cross_sections[]  CrossSection { id, name, shape }                  (file version 12)
├─ design_studies[]  DesignStudy { id, name, study, parameter, values, table[] } (file version 7;
│                                row.inputs_hash = base study inputs fingerprint, file version 8;
│                                adaptive_in_each_run, file version 9)
└─ report            ReportSettings { title, author, company, notes, plots[] } (file version 7)
```

### Parts and faces
- A part is one STEP/IGES file, **embedded** in the project so it opens on any PC.
- Every CAD face gets geometric facts (type, area, centre, normal/axis, radius) and a
  **fingerprint** built from them. Fingerprints let fixtures and loads find "the same face"
  again after the part is re-imported or swapped.
- One solid body per part. The bodies of a file with several become parts that share the
  one embedded file (file version 10, see "Assemblies").
- Every CAD edge (curve) of the part gets facts too (`Part::edges`, file version 5): its
  kind (straight, circle or arc, other curve), exact length, ends, the point halfway along
  its parameter range and a fingerprint. Its id is the CAD reader's curve number, like a
  face id. Supports along a line use them. A part from a version 4 file has no edge facts
  (an empty list) until its CAD file is replaced; its edge ids are then not checked.

### Split lines and split points (file version 9)
```
SplitLine  { id, name, kind }          on a part
kind = plane  { faces[], plane: axis { axis: x|y|z, position } | parallel { to (flat face),
                                                    distance (positive into the part) } }
     | circle { face, centre, diameter }                 flat face
     | line   { face, from, to }                         flat face; runs on to its edges
     | offset { face, edge, distance }                   flat face; straight or round edge
SplitPoint { id, name, place { edge, from: start|end, at: distance { distance } |
                               percent { percent } } }   on a 2D section
```
Code: `simplesim_core::split` (its module text has the full rules). A split divides a face
into pieces that loads, fixtures, mesh controls and groups can use; the shape stays the same.
- **Whole faces and pieces.** A split always names whole faces and edges of the CAD file, so
  the order in which splits are made does not matter. Whole ids never change. Pieces have ids
  above all of them. While a part has splits, `faces` and `edges` are the divided lists and
  `division` keeps the whole ones and which piece belongs to which; without splits nothing
  extra is stored. `Section` works the same way with its edges.
- **Who works out the pieces.** The core never calls the CAD library: `simplesim_mesh::split`
  works the pieces out (`add_line`, `update_line`, `delete_line`, `add_point`, … build the
  command; `preview_line` and `preview_point` serve a preview) and the command carries them
  (`DividedPart`, `DividedSection`). To draw or pick, read a part with `split::import_part`
  and a section with `split::divided_section_shape`, never the CAD file alone. The core
  checks them (areas and lengths add up, faces that are not split did not change, no number
  is given to another face) and refuses pieces that do not fit.
- **Found again by geometry.** The pieces are cut again each time a part is drawn or meshed
  and matched to the stored ones by kind, area, centre and border. Pieces that do not match
  are an error, never a guess. Two tiny limits apply: a piece thinner than 1/10 000 of the
  part's diagonal, and a split point that close to a corner, are refused.
- **Loads, fixtures, mesh controls and groups** keep exactly the area they had: on a split
  face they stay on all the pieces; when a split is deleted or moved, an item that was on all
  the pieces goes back to the whole face (or to all the new pieces). An item that was on only
  some of them keeps no faces and "needs faces" (`Project::warnings`; a run stops until
  faces are picked). `split::plan` lists these items before the command is applied.
- Spin axes, material directions, coordinate systems and the flat face of a 2D shape may name
  a whole face or a piece: the plane or axis is the same.
- **2D shapes are cut from the whole part.** Split lines of the part do not change its
  sections; a section has its own split points.
- **A changed CAD file removes all splits** of the part and of its sections (owner decision
  2026-12-21), in the undo step of the replacement and listed in its report. The identical
  file changes nothing.

### Re-importing a changed CAD file
`ReplacePartGeometry { part, step, faces, sections }` replaces a part's embedded file and
faces in one undo step (`simplesim_core::reimport`). Face ids are the CAD reader's
numbers, so the new file's ids are new; every old face is looked up in the new file:
1. **fingerprint** exactly equal → the same face (unchanged);
2. otherwise the **nearest new face of the same kind** that passes all tolerances:
   centres at most 10 % of the part size apart (part size = diagonal of the box around
   all old and new face centres), areas within a factor of 2, plane normals within 1°,
   cylinder/cone axes within 1° (either sign), cylinder/sphere radii within a factor
   of 1.25. Best score first (centre distance / part size + |ln area ratio| + |ln radius
   ratio|); each new face is used once.

CAD edges of fixtures on the part (`Target::PartEdges`) are found the same way
(`reimport::match_edges`): fingerprint, then the nearest edge of the same kind whose
midpoint is at most 10 % of the part size away and whose length is within a factor of 2. A
fixture that loses all its edges is kept and listed as "needs edges". When the old edge
facts are not known (version 4 file), the ids are kept only if the file is identical.

Face groups and fixture, load and mesh-control targets on the part keep the faces found,
under their new ids. A face not found is dropped from the list. An item that loses
**all** its faces is kept with an empty list and listed by `Project::warnings()` as
"needs faces" (never deleted, CLAUDE.md rule 6). The project stays valid so it can be
saved; the solver refuses an empty target. A section cut on a flat face follows that
face; if the face is gone the section becomes a cutting plane at the old face's place.
A material direction picked on a flat face follows that face too (its vectors are worked
out again from the new face); if the face is gone the material cell keeps its vectors,
its source's `face` becomes `null`, the report says so and `Project::warnings()` lists it.
`sections` carries new edges for sections of the part (`UpdateSection` rules: refused,
naming them, when an edge in use is lost); a section not listed keeps its edges. The app
and CLI compute them with `simplesim_mesh::reimport_sections`: the section is cut from
the new part where it will be (`reimport::section_source_after`) with `section_shape`,
and the edges are checked first (`reimport::check_section_edges`). A section whose cut
fails, or whose new shape lacks an edge that a fixture, load, mesh control or edge group
uses, is left out (it keeps its old 2D shape) and the report gives the reason, so one
section does not block the whole re-import.
`reimport::plan` gives the report shown before applying ("6 of 7 faces found … Load
'Pressure 1' lost all its faces (was a round hole or pin, 16 mm across)"). Re-importing
the identical file changes nothing. No file-format change (commands are not saved).

### Assemblies (file version 10)
Code: `simplesim_core::assembly` (data, checks), `placement`, `bodies`, `fasteners`.
Everything here is left out of the file while it is at its start value, so a one-part study
is saved, and keeps its inputs fingerprint, exactly as in 0.9.3.

**Bodies.** `Part.body` says which solid of the file the part is (its place in the CAD
kernel's list, from 0) and its name there; absent for a file with one solid. Parts made from
one file share its bytes in memory and one `parts/` entry in the project file (they have the
same checksum). `AddBodies` adds the ticked bodies and puts them in 3D studies.
`ReplaceBodies` replaces the file: `bodies::match_bodies` finds each old body by its name when
only one body has it in both files, then by position (centres within 10 % of the size of the
file, volumes within a factor 2, best pair first). A matched part follows the re-import rules
above and keeps its name, place and material. A part whose body is gone leaves its 3D studies
but stays in the project; items on it keep no faces ("needs faces"). `bodies::plan` lists all
of it beforehand.

**Place.** `Part.placement` = `{ offset (mm), angles_deg [x, y, z] }`: world = Rz·Ry·Rx·p +
offset, with p the place in the CAD file (turned about the file's X, then Y, then Z). `faces`
and `edges` are in world position; `file_geometry` holds them as in the file while the part is
moved, so many moves never add up rounding and putting a part back is exact. Areas, lengths,
radii and fingerprints do not change. Coordinate systems and spin axes picked on the part follow
it; typed load directions and typed points do not. **Material directions**, typed or picked, turn
with the part (owner decision 2026-12-22): `MaterialCell.orientation` and `PartMaterial.orientation`
are in each part's own axes (as in its CAD file), and `Project::part_directions(study, part)` gives
them as they point now. An edge picked on a turned part is turned back first
(`Part::own_direction`). For a part that is not moved nothing changes. A part with split lines or
2D sections cannot be moved (refused with the reason), and a moved part cannot be split.

**Parts of a study.** `part` is the first and `assembly.more_parts` the others
(`Study::parts()`). The study's material applies to all; `MaterialCell.own` holds the parts
with their own (`Project::part_material`). Several parts need a 3D study, and are refused with
split lines on a part, whichever comes second.

**Joints.** `Joint { id, name, a, b, kind (bonded | sliding | not_joined), suppressed, by_hand,
edited, gap_limit?, facts? { area, gap, overlap } }`. They belong to the study: duplicating it
copies them with new ids, linking its geometry does not share them. Finding them needs the CAD
kernel, so `simplesim_mesh::joints` searches and `SetFoundJoints` stores the result with a
fingerprint of what it depends on (`joints_key`: parts, files, bodies, places, gap limits,
faces picked by hand). While that no longer fits, `run_problems` refuses the run. A search
keeps what the user changed on a joint. The gap that counts as touching is the joint's own,
else the study's, else max(0.01 mm, 0.01 % of the diagonal of the box around the study's
parts). Two parts deeper in each other than that are recorded in `search.overlaps` and stop
the run.
Faces that touch only along a line are not joined. The shared area of parallel flat faces is
exact; of other faces it is measured on a grid of points (a few percent). Front ends change a
project through `simplesim_mesh::joints::with_joints` (works on a copy, so it can run in the
background) or `apply_with_joints`, which add the search to the same undo step.

**Connectors.** `Connector { id, name, suppressed, kind }`, forces in N, stiffness in N/mm or
N·mm/rad, torque in N·mm:
```
rigid_link { a, b }
spring     { a, b? (absent = ground), stiffness, sideways_stiffness, turning_stiffness,
             start_force (above 0 pulls the ends together), direction? }
pin        { holes[] (one per part or sheet), diameter? (absent = the smallest hole), material?,
             stiff, hold_turning, hold_sliding }
bolt       { head (round edge), end: nut { edge } | thread { hole },
             size: metric { m } | custom { diameter, head_diameter?, stress_area? },
             strength: class { class } | material { material },
             tightening: none | force { force } | torque { torque, friction_factor } }
```
Values that make no sense are refused. Whether holes line up can change when a part moves, so
that is a warning and stops the run, but does not stop the edit. Sizes and strength classes:
`fasteners` (sources there; several values are still marked "to be checked").

**Results of a study with several parts or connectors.** One mesh holds all parts, each with its
own nodes: `FeMesh.parts` gives their ranges, and faces and edges have mesh keys
(`FeMesh::face_key(part, face)`, `edge_key`; the ids themselves with one part). Everything else
in the results that names a face or edge gives the part and the part's own id
(`FeMesh::cad_face`, `cad_edge`). A joint is one mesh only when that covers all of its contact;
otherwise the whole joint is tied, and a face of a joint that nothing connects is named in the
notes.
`RunResults.assembly` (`simplesim_core::assembly_results::AssemblyResults`, never saved) has the
numbers per part, joint and connector, the areas where the stress is not reliable and the notes,
which are in `FeMesh.notes` too. With different materials `RunResults` has a strength for the
whole study only when all parts share it; each `PartResult` has its own. Fingerprints of
one-part studies without connectors are those of 0.9.3.
A `JointResult` gives what its sides are on (`items`, parts or frames, and their `names`), the force
on the first side and its moment about `point`, the joined `area` (faces) or `length` (edges, beams),
and for sheets and beams the `distance` between the middles. Every joint with a sheet or beams has
an `UnreliableArea`: `elements` are tetrahedra, `shells` elements of the shells. `AssemblyResults` is
there too for a single shell whose sheets are joined.

### Shells and beams (file version 12)
Code: `simplesim_core::shell`, `beams`, `cross_section`; joints in `assembly`. Everything here is
left out of the file while it is at its start value, so a project of solids is saved, and its
studies keep their inputs fingerprint, exactly as before. 3D only: a 2D study, and split lines on
a shell, are refused whichever comes second.

**What runs:** any mix of solids, shells and frames in one 3D study, held by fixtures and joined by
joints. Things that touch without a joint, or whose joint is switched off, are calculated as not
joined: a note names the faces or beams and the place, for every place where a joint does not hold them,
also between two places of one sheet; and a part that nothing holds stops the run. Refused before the mesh is
made (`assembly::run_problems`) is a material that is stiffer in one direction on a shell or a frame;
and by the solver beams that touch a solid (they cannot be joined yet) and adaptive meshing of a study
with beams only. Connectors go on solids and shells, not on beams.

**Error estimate** (`RunResults::error_estimate`): one percentage for the solids and shells together,
as the energies of both add up. Its lists have the tetrahedra first and then the shell elements
(`FeMesh::shell_number`). On a sheet it counts the stress over the whole thickness, so both sides,
and never takes a mean over a fold, a step in the thickness or a joint. **Beams have no estimate:**
`beams_left_out` gives their number and the text says "without the beams".
At an edge where a sheet ends or folds it adds the error of the thin layer there, about a third of the
thickness wide, which larger elements cannot show (`thin/rims.rs`); `in_edge_layer` names the elements in which
that is the larger part, so that adaptive meshing makes them small enough at once. For curved sheets whose elements are
too large at a held edge, adaptive meshing makes a second pass also when the first one meets the
target, and raises the estimate if the energy of the second mesh shows that the first was too low. Without room
for that pass (one pass, or the node limit) the target does not count as reached: the run stops at its limit and
says that the estimate is within the target but not certain (`AdaptiveOutcome::meets_target_uncertainly`).
**Draft shells** (`draft_shells` of the estimate): the real error can be 2 times the estimate or more, and
the text beside the number says so. The number is not changed.

**Shells.** `Part.shell` is absent for a solid:
```
Shell     { source: solid_faces | surface_file, faces[], edges[] (empty = not known) }
ShellFace { face, measured? (mm), typed? (mm; wins), position?: middle | top | bottom }
```
`face` and `edges` are the numbers of the CAD file, so loads, fixtures, groups and mesh controls on
them mean the same as on the solid. `Part.faces` keeps all faces of the file. The top of a sheet is
the side that the face's normal points to. Picked faces of a solid are always the top (the shell is
half the thickness below them); a surface from a file starts as the middle.
`SurfacePosition::middle_offset` gives the distance from the CAD face to the middle.
- `SetPartShell` makes a shell or changes it (it sends all faces); the measured thickness and the
  edges come from the front end, as the core has no CAD kernel. Items on faces and edges that are
  not in the shell lose them and "need faces" when none are left; `shell::plan` lists them
  beforehand. `SetPartSolid` goes back; it is refused for a file with surfaces only
  (`AddSurfacePart`), and while a load or a joint made by hand needs the shell.
- A face without a thickness is allowed, is in `Project::warnings` and stops a run.
- **A changed CAD file:** faces found again keep their typed thickness and position. Measured
  thicknesses and the list of edges are cleared, and the front end measures again (a face can be the
  same while the sheet is not). New faces of a surface file join the shell without a thickness, so
  that a run cannot leave them out without a word; new faces of a solid do not.
- `MeshSettings.draft_shells`: shells have high-quality elements unless this is set, whatever
  `element` says for the solids (owner decision 2026-12-23).

**Cross-sections** are shared by all frames. Sizes in mm, height along the section's first axis y,
width along its second axis z, sharp corners:
```
round_bar { diameter }                 round_tube { diameter, wall }
rectangle { height, width }            rectangular_tube { height, width, wall }
i_section { height, width, web, flange }      channel { height, width, web, flange }
angle     { height, width, thickness }        t_section { height, width, web, flange }
```
`SectionShape::outline` gives the outside and the hole as loops of (y, z) points about the centre of
the area, where the beam's line goes. The stiffness values are the solver's.

**Frames.** Points and beams have numbers of their own in the frame, given by the caller:
```
BeamFrame { id, name, points[] { id, position }, beams[], source? { step, lines[] } }
Beam      { id, a, b (points), section?, direction?, hinge_a, hinge_b, line? }
```
- x runs from `a` to `b`, y is `direction` made square to x, z = x × y. Without a direction y points
  up, and for an upright beam (within 1°) along X. The pieces of a curve that is upright somewhere
  need a direction, or the rule changes along it.
- Beams that share a point are joined stiffly. A hinge passes on no bending moment, about either
  axis; twist, pull and shear go through.
- A beam without a cross-section is allowed, is in `Project::warnings` and stops a run. Two
  points at the same place, whose beams are therefore not joined, give a warning only.
- **From a CAD file:** `source` has the embedded file and its lines (with the facts of a part's
  edges) and `Beam.line` says which line a beam came from. A curve is a chain of straight beams, in
  order along the line. Moving a point of a line, giving a beam other ends or deleting one beam of
  a chain turns the beams of that line into drawn ones.
- **A changed CAD file** (`ReplaceFrameFile`, `beams::plan`): lines are found again by the rules for
  edges. Their beams keep section, direction and hinges, and their numbers when there are as many
  as before; when not, a load on all beams of the line stays on all of them, and one on some of
  them "needs beams" and a hinge inside the line is gone (the report names it). Beams of a line that is gone are removed, new lines become beams without a
  section, and lines whose beams were deleted or redrawn stay out. Drawn beams stay.

**Studies.** `Study.assembly.frames` holds the frames beside the parts, or alone
(`Study::items()` gives both). The study's material applies to a frame unless
`MaterialCell.own_frames` has its own (`Project::frame_material`). Copies and links of the geometry
take the frames along. The inputs fingerprint has the points that a beam, a load, a fixture or a
joint uses, not the others, and `draft_shells` only in a study with a shell.

**What loads and fixtures can be on.** Besides faces (as for solids):

| Target | Loads | Fixtures |
|---|---|---|
| `part_edges` of a shell | force with a direction, torque | fixed, set movement |
| `beams { frame, beams[] }` (along their length) | force with a direction | fixed, set movement |
| `beam_points { frame, points[] }` | force with a direction, torque (a moment at the point) | fixed, set movement |

Everything else is refused with the reason (`validate::load_target_problem`,
`beam_fixture_problem`). Fixed also stops turning on a shell or a beam; a set movement never does,
so 0 in all three directions is "held in place, free to turn". A total force is shared by length on
edges and beams and equally on points; "per face" means per edge, beam or point. A torque is always
the total. Mesh controls do not go on beams.

**Joints** (`assembly::joint_problem`). Besides faces of two parts, a joint can join edges of a shell
with faces or edges of another part or of the same shell, two sheets of one shell part, and beams or
points of a frame with faces of a shell. Refused: beams on a solid, edges of a solid, beams on beams
(they share a point), beams on edges. Only faces on faces can slide. `JointFacts` has the `length`
along which edges and beams touch and the `distance` between what is calculated on the two sides
(middle surface, beam line or solid face). There can be many such joints between two parts: a search
gives them in `FoundJoints.sheets`, they are found again by their picks (the same parts and kinds of
pick, at least one pick in common on each side), so a joint that was switched off stays off, and
they are named after them ("Bracket: edge 7 – face 3").

*How they are found* (`simplesim_mesh::sheet_joints`): the search compares the **material**, not the
middles that are calculated. A sheet reaches as far as the solid it was picked on is thick, or the
typed thickness; two surfaces that are drawn touching count too. Found are edges on faces (T), edges
on edges (corner, butt), faces on faces (lap), edges and faces on solids, beams along a sheet, their
ends on one, and two sheets of one part that touch although they share no edge. A study is searched as
soon as it has several parts, a shell of several faces, or a shell and a frame, and again after a
change of a thickness, a position, a cross-section or a place (`joints_key`). `SHEET_SEARCH` is the
version of the search in that key: studies saved by a build that could not search sheets are
searched once more. Not found, but named in the notes of the run: a face that touches itself, a fold
that lies on another sheet, the line where a sheet goes through another one, and a beam that goes
through a sheet between its ends.

*How they are calculated* (`simplesim_solver`, `thin/joints.rs`, with the formulas): a stiff arm between
the two middles that carries force and moment, for any two meshes. The joint holds the mean opening
under each hat function of one side, so even forces pass exactly and the joint does not stiffen the
sheets along it. A sheet on a solid passes its bending moment on spread over its thickness. The
end of a beam holds the sheet below its cross-section as if that were rigid, and the mesh is made finer
there by itself (`adaptive::FootToMesh`), with any mesh settings.

*Held edges of curved sheets* (owner decision 2026-12-23): `StudyToMesh::held` lists the edges and faces of
shells that fixtures and joints hold, edges that a force pushes, and the round edges of other sheets that stand on a shell. The
**automatic** mesh has elements of 0.3 √(R t) there if the sheet is curved along the edge
(`simplesim_mesh`, `held.rs`), also where a curved sheet meets another one of its part at a fold. A typed element size, a
smallest size or a mesh control on the face, and a sphere or a box inside it, win if the control is finer than the
overall size, and then a note tells when the elements there are too
large (`ThinResults::coarse_edges`).

**Connectors on shells** (`simplesim_core::sheet_holes`; `simplesim_solver`, `thin/holes.rs`, with the
method). They join sheets to sheets and to solids, also two sheets of one shell part (bolts and pins):

| Kind | On a shell |
|---|---|
| Bolt | the round edge of a hole in a flat sheet, for the head and for the nut. The bolt goes from the outside of one sheet to the outside of the other, through the real thicknesses; `bolt_place` gives these places. A thread needs the wall of a hole, so on a shell it is refused |
| Pin | the round edge of a hole in a flat sheet. The faces of a round shell are refused |
| Rigid link, spring | faces, as on solids. A spring acts on the CAD face that was picked. A rigid link holds the turns too, so its faces must not touch a fixture that stops turning |

Refused as well: a round edge whose sheet is not flat or not square to the hole, that is the outside of a
sheet, or that lies between sheets of different thicknesses. What lies on each other is held by a
**Sliding** joint, as with solids: it presses and cannot open, without friction; contact is not
calculated, and the results say so. Without a joint the sheets are held by the bolt or pin alone.
`bonded_joints_of` names the Bonded joints of faces that a bolt or pin goes through, also between two
sheets of one part, and not those along edges, which cannot slide.

### Fine models (file version 11)
Code: `simplesim_core::fine_model`. A small area of a part with its own fine mesh; its cut faces
move as the run of the full study moved them (`docs/UI.md`, 0.9.5).
```
FineModel { id, name,
            area { centre, size },                (mm, sides along global X, Y, Z; full lengths)
            mesh { element (tet10 at the start), size: auto | value },
            cut_limit }                           (a fraction, 0.05 at the start)
```
- They belong to the study and are left out of the file when there are none. Only a 3D study
  with one part and no connectors (switched off ones count too) can have them
  (`fine_model::refusal`). A command that would make a study with fine models 2D, or give it
  more parts or connectors, is refused and names them.
- Allowed: finite numbers, lengths and element size above zero, `cut_limit` above 0 and at most
  0.5 (50 %).
- **Out of date:** `study_inputs_hash` of the full study does not see its fine models.
  `fine_model_inputs_hash` covers that fingerprint, the area and the mesh. So a change to the full
  study marks both out of date, a change to a fine model only that one. The name and `cut_limit`
  are not inputs: the measured difference is judged again (`FineModel::cut_check_passes`).
- **Duplicate study** copies them with new ids; deleting the study deletes them (undo brings them
  back); linking cells does not share them.
- **The box is in global coordinates**, like every typed place. It stays where it is when the CAD
  file is replaced, the part is moved or the study gets another part or none; the results are then
  out of date, and the re-import report says that the box should be checked.
- **Design studies** vary the full study only: they do not run fine models, and a fine model does
  not make a table out of date.
- **Suggested boxes** (`suggest_box_around_point`, `suggest_box_around_faces`; the part's size is
  the diagonal of the box round it): round a hot spot 10 % of the part's size to each side; round
  picked faces half the faces' own diagonal, but 5 to 20 % of the part's size. A side within 2 % of
  the outside of the part, or past it, goes 2 % outside, so that no thin slice is cut off along a
  surface. These shares are Claude's choice: a starting suggestion, not a promise of accuracy. The
  cut check after the run is what judges the box. `FineBox::covers` tells when a box holds the
  whole part and so cuts nothing.

### Face groups and edge groups
- A named set of faces on one part ("bolt holes", "base"). Fixtures, loads and mesh
  controls target a face group or a plain list of faces.
- In 2D studies loads and supports act on **edges** of the 2D section, so the same idea
  applies to edge groups. Edges get fingerprints like faces.

### 2D and axisymmetric
```
Study.dimension = solid_3d | plane_stress { thickness } | plane_strain | axisymmetric
Section { id, name, part, source: plane { origin, normal } | flat_face { face },
          axes (in-plane u and v directions in world coordinates),
          axis? (axisymmetric only: the symmetry axis, a line in the section plane),
          edges[] (the edges of the 2D shape, with fingerprints; empty = not known) }
```
- **Section edges.** The app or CLI works out the 2D shape (through `simplesim-mesh`, which
  cuts the part with Gmsh) and passes its edges in `AddSection` / `UpdateSection` /
  `NewStudy2d`; core never calls Gmsh. Each edge has an id local to the section, a kind
  (line, arc, other), its length, start, end and midpoint (world, mm) and a fingerprint.
  When a section changes (`UpdateSection`), edges whose fingerprint matches keep their place
  in fixtures, loads, mesh controls and edge groups under their new ids; if any of those
  uses an edge the new shape does not have, the change is refused and names them
  ("Fixture 'Fixed 1' uses edges that the new 2D shape does not have. Change or delete it
  first."). The app must always send the **full** edge list of the new shape: an empty
  list clears the section's edges and means "not known" (as for sections from file
  version 1), and the edge checks are skipped until the edges are known.
- **Axes.** `axes.u` and `axes.v` are unit vectors at right angles that lie in the section
  plane; the section normal is n = u × v. `validate` checks this (to 1e-6).
- **Axisymmetric convention** (checked by `validate`): `axes.v` is the axis direction,
  `axes.u` the radial direction, and the axis line (`axis`) lies in the section plane,
  parallel to `axes.v` (either sign; `axes.v` sets which way a is positive). With o = `axis.origin`, a point p has
  r = (p − o)·u and a = (p − o)·v, and the kept half of the shape is where r ≥ 0. The half
  on the far side of the axis is dropped automatically when the shape is made; a shape
  that still crosses the axis is refused with a plain-English message.
- **One step:** `NewStudy2d { name, dimension, part, section_name, source, axes, axis,
  edges }` makes the section and the study (with new cells) as one undo step, so a CLI
  script needs no ids in advance. Refused for `solid_3d`.
- `dimension` (and the plane-stress thickness) lives **only on the study**. Sections are a
  project-level collection, so several studies can share one; a study points at one by id
  (`section` is empty for 3D studies). Edge groups point at a section.
- The 2D shape is the part cut by a plane, or one of its flat faces. Axisymmetric
  sections must lie entirely on one side of the axis.
- Internally a 2D section uses its own in-plane (u, v) coordinates. Axisymmetric uses
  (r, a): r is the distance from the axis (r ≥ 0) and a is the position **along the
  symmetry axis** — in-plane, not the world Z. Results map back to world coordinates for
  display (and can be spun around the axis).
- **Loads in 2D:**
  - Axisymmetric forces are entered as the **total around the full circle** (not per
    radian or per unit length).
  - In axisymmetric studies a **radial** force component (a force vector with a radial
    part, a normal force, or a pressure on a sloping or vertical edge) is a
    self-balancing ring load: it acts outwards (or inwards) all round, so its total
    around the circle is zero. The solver applies it in full but leaves it out of the
    totals: applied and reaction totals, each fixture's reaction and the force balance
    check are the axial part only.
  - A force given as a vector must lie in the section plane (checked by `validate`).
  - Plane stress uses the study's thickness; plane strain is per unit thickness (1 mm).
  - Pressures and stresses stay per unit area (MPa) and are never rescaled.
  - Gravity is a body load on the whole section; in axisymmetric studies it can only act
    along the axis (checked by `validate`).
  - Edges in a target or edge group must be edges of that section, and a 2D study's
    targets must be on the study's own section (checked by `validate`).
  - A displacement fixture's (x, y, z) becomes (u, v) in 2D, (r, a) in axisymmetric.
- 3D-only items (no 2D equivalent): torque, bearing load, fixed hinge, remote load/mass.

### Materials
- `E` Young's modulus, `ν` Poisson's ratio, `ρ` density, yield and ultimate strength.
- `compressive_strength` (MPa, optional, a **positive** number; file version 3): the
  ultimate compressive strength S_uc, used by the brittle factor-of-safety criteria.
  `validate` refuses zero or negative values. Built-in materials have it only where a
  source names one (grey cast iron, Shigley's Table A-24, to be checked).
- Factor of safety (results, not saved; `simplesim_core::stress`): the criterion is a
  display choice. Max von Mises (default) n = S_y / σ_vm; Max shear (Tresca)
  n = S_y / (P1 − P3); Mohr-Coulomb (brittle) 1/n = max(P1, 0)/S_ut − min(P3, 0)/S_uc;
  Max normal (brittle) 1/n = max(max(P1, 0)/S_ut, −min(P3, 0)/S_uc). S_ut is the
  material's ultimate strength. A criterion whose strengths are missing says which in
  plain English. P1 ≥ P2 ≥ P3 come from the world stress tensor (Jacobi), so 3D and 2D
  results are handled alike (2D: the out-of-plane stress is one of the three).
- `orthotropic` (optional, file version 4): a material stiffer in one direction (wood,
  3D-printed parts) has `Orthotropic { e1, e2, e3, g12, g13, g23, nu12, nu13, nu23 }`
  (MPa, dimensionless) in its own directions 1, 2, 3 (ν_ij: contraction in j when pulled
  in i). Then `E` = E1 and `ν` = ν12 (`AddMaterial` / `UpdateMaterial` keep them in step,
  `Material::keep_in_step`). `validate` refuses a modulus that is not above zero and a
  compliance matrix that is not positive definite (Sylvester's criterion on the scaled
  normal block; `simplesim_core::orthotropic`, sources in its documentation, to be
  checked); the 0 ≤ ν < 0.5 rule applies to materials that are the same in every
  direction only. The solver uses the full orthotropic stiffness turned to world axes
  with the material cell's directions (issue #158, `simplesim-solver/src/orthotropic.rs`;
  2D studies need one material direction along the section normal, the hoop direction
  for axisymmetric). Von Mises, principal stresses and factors of safety are unchanged
  (isotropic criteria); a run says so in its notes.
- **Material directions** live in the material cell (`MaterialCell.orientation`, file
  version 4), so each study (or linked group of studies) sets its own:
  `MaterialOrientation { source, direction1, direction2, direction3 }`. The three unit
  vectors are stored resolved (at right angles, right-handed: 1 × 2 = 3), so the solver
  needs no geometry. `source` (owner decision 2026-12-18, "both ways"):
  - `part_axes { direction1, stacked }`: direction 1 along the part's X, Y or Z, the
    layers stacked along another axis (direction 3). **Default: 1 along X, 3 along Z.**
  - `edge { direction, stacked }`: direction 1 along a picked straight edge (its
    direction is stored); direction 3 is the `stacked` axis made square to it.
  - `face { part, face, normal_is, other }`: the normal of a picked flat face is direction
    3 (`direction3`, layers stacked along it) or 1 (`direction1`); the `other` axis, made
    square to the normal, gives the other of the two.
  An axis closer than 1° to the main direction is refused
  (`orthotropic::PARALLEL_LIMIT_DEG`). `SetMaterialOrientation { cell, orientation }`
  works the vectors out (`orthotropic::resolve_orientation`). The directions only change
  results (the inputs hash, "needs re-run") when the cell's material is orthotropic. `cell_summary` names the
  direction for an orthotropic material ("Pine (orthotropic), direction 1 along X,
  layers stacked in Z").
- `source`: built-in or user. Built-in materials carry a source note for every value.
- User materials live in the user's personal library (shared by all projects) and are
  **copied into** each project that uses them, so the project is self-contained.
- Built-in groups: metals (steels, stainless, aluminium, titanium), plastics, 3D-printing
  materials (with a note that printed parts are weaker across layers).

### Cells, linking and copying (the study manager)
The bottom study manager shows each study as a column of cells, like Ansys Workbench:
Geometry → Material → Mesh → Fixtures → Loads → Results.
- **Drag** a cell onto another study = **link**: both studies point at the same cell.
  Editing it changes both, and both become "needs re-run".
- **Ctrl+drag** = **copy**: a new cell with a new id; afterwards independent.
- Right-click **Unlink** on a linked cell = copy it for this study only.
- Which cells may be shared (owner decision 2026-12-18; `simplesim_core::cells::link_check`,
  the same check for link and copy, refusing with a plain reason and changing nothing):

  | Cell | 3D ↔ 2D | 3D ↔ 3D | 2D ↔ 2D |
  |---|---|---|---|
  | Material | yes | yes | yes |
  | Geometry, Mesh | no | yes | yes (geometry also moves the 2D shape; an axisymmetric target needs a shape with an axis) |
  | Fixtures, Loads | no | yes | only with the same 2D shape (`Study.section`) |

  Linking 2D **Geometry** points the target at the same part and the same section.
  Anything else a link would break (for example the target's own fixtures sit on another
  2D shape) is found by `validate` on a trial copy and refused with its message.
  `cell_summary` gives the one-line text for a cell ("Steel AISI 1020", "Draft (Tet4)",
  "2 fixtures", "tube.step + 2D shape"; numbers in display units); `shared_with` lists the
  other studies using the same cell. **Duplicate study** (`DuplicateStudy`) makes a study
  with the same kind, dimension, part and section and copies (new ids) of its four cells, its
  joints, connectors and fine models.
  Deleting a study deletes the cells no other study uses.
- Geometry works the same way: a study points at a part; swapping the part keeps fixtures
  and loads where face-group names or fingerprints match, and lists the rest for review.
- **Link directions and colours** (file version 6, issue #275; `simplesim_core::links`).
  Sharing is still decided by the cells (two studies pointing at the same cell, or the
  same part and section for Geometry). `Project.links` only adds, for each link, which study
  it came **from** (the cell was dragged from there, or `from_study` of `LinkCell` in MCP
  and CLI) and which study it went **to**, plus a colour number 0–7 that stays the same
  while the link exists. The study manager draws an arrow from → to in that colour. The
  list is kept in step after every command (`links::reconcile`, called by the command
  code, so undo and redo restore it with the project):
  1. A link is dropped when its two studies no longer share that cell (Unlink, a copy over
     it, a link to another study, a deleted study). In one group of studies sharing a cell
     each pair is joined by at most one path of links (a tree).
  2. **Stable rule** for sharing no recorded link explains (files older than version 6, a
     duplicated study sharing its part, a new study on the same part): take the studies of
     the group in study order (1, 2, 3, … as shown in the manager); each study not yet
     joined to the one before it gets a link **from that previous study to it**. Cells are
     handled in the order Geometry, Material, Mesh, Fixtures, Loads.
  3. A new link gets the lowest colour number no other link uses; when all eight are used,
     the least-used one (lowest number on a tie).

  Opening a version 6 file keeps its links as saved and only drops links that do not match
  the shared cells; nothing is added. Results never depend on the links.

### Fixtures
```
Fixture { id, name, suppressed, target, kind }
kind = fixed | roller (slides in the face plane) | hinge (rotates about a cylinder axis)
     | displacement { x?, y?, z?, system? } | elastic { stiffness per area }
     | cylindrical { radial, tangential, axial }                 (file version 7)
       each Movement = free | fixed | given { value }  (mm; tangential in degrees)
target = faces / face group (3D), edges of the 3D part (3D, file version 5)
         or edges / edge group (2D)
```
A fixture on **edges of a 3D part** (`Target::PartEdges { part, edges }`) holds the part
along a line: every mesh node on those CAD edges (Tet10 mid-edge nodes too) gets the same
conditions as the nodes of a face. Only `fixed` and `displacement` (any of X, Y, Z) may
hold edges; a roller, hinge or elastic support needs faces and is refused in plain words.
Loads and mesh controls go on faces. One fixture holds faces or edges, not both.

**Cylindrical fixture** (file version 7, 3D only, Advanced mode): on round faces
(cylinders) that share one axis (the face's own axis, as for the hinge;
`coords::round_faces_axis`); each of radial, round the axis and along the axis is free,
fixed or a given movement (mm; degrees round the axis). Refused on edges, on flat faces and
in 2D studies; every direction free is a warning ("holds nothing"). A **displacement**'s
optional `system` (file version 7) names a local coordinate system whose x, y, z axes the
movements are along; left out of the file while global, so a version 6 fixture reads and
hashes the same.

### Loads
```
Load { id, name, suppressed, target, kind }
kind = force { vector { force, system? } or normal, total | per face }
     | pressure { value: Magnitude }
     | gravity { acceleration } | torque { value, axis } | bearing { force }
     | remote { point, force, moment, mass?, connection: rigid (default) | flexible }
     | force_per_area { value: Magnitude, direction: normal | vector { direction, system? } }
     | centrifugal { rpm, axis: SpinAxis, angular_acceleration (rad/s², default 0) }
Magnitude = a number (MPa) | { text: "0.1 + 0.02*z", system? }        (file version 7)
SpinAxis = face { part, face } | edge { part, edge } | global { axis: x | y | z }
         | system { system } (its Z axis) | line { axis }
```
**File version 7 (0.9.2).** A pressure or force per area is a `Magnitude`: one number, or
an **equation** of x, y, z and r (mm) stored as its text (`simplesim_core::expr`: numbers,
`+ - * / ^`, brackets, `pi`, `sin cos tan` in radians, `sqrt abs exp ln`, `min max`; names
are not case sensitive; `^` binds tighter than a leading minus and groups from the right).
x, y, z are in the global axes or in the equation's `system`; r is the distance from that
system's Z axis. The number is saved as a plain JSON number (untagged), so a version 6
pressure reads unchanged. A bad equation is refused with the parser's plain message and
position (`ExprError`); `Magnitude::compile(project)` gives a `CompiledMagnitude` whose
`at(point)` evaluates it. **Force per area** (N/mm² = MPa) pushes along the face normal
(positive into the face, like a pressure) or a fixed direction (global or along a local
system's axes); faces (3D) or edges (2D), not the body. A force's vector may name a
`system` (components along its axes). A **centrifugal** load acts on the whole part
(`Target::Body`), uses each part's density like gravity, and spins at `rpm` (ω = rpm·2π/60
rad/s) about the axis of a round face or round CAD edge, a global axis through the origin,
a local system's Z axis, or a typed line (`coords::spin_axis` resolves it to a point and a
unit direction; a round edge uses `PartEdge::circle`, read by the CAD reader from file
version 7, or the circle through its start, middle and end for an older arc). When a
replaced CAD file loses the picked face or edge, the axis is kept as a typed line. The
solver solves equation pressures, force per area and centrifugal loads (issue #300; the
centrifugal body force is the d'Alembert load ρ(ω² r⊥ − α a × r⊥), so a positive angular
acceleration, right-handed about the axis direction, gives a load that resists speeding up).
Until issue #301 lands, a run refuses an unsuppressed cylindrical fixture or a force/movement
along a local system with a plain message (`run::not_solved_yet`), so nothing is solved
silently differently.

A remote load's `connection` (file version 4) says how the point is joined to its faces:
`rigid` (default; the faces move as one rigid body with the point) or `flexible` (the
faces may deform). Solver (issue #153, `simplesim-solver/src/coupling.rs`): rigid =
kinematic coupling, the face nodes eliminated onto six unknowns (u, θ) at the point;
flexible = distributing coupling, F and M shared out by nodal area so they add up to F
and to M about the point (no stiffness added). A remote `mass` adds m·a at the point for
each gravity load in the same load list. A rigid remote load is refused, with a plain
message, when any node of its faces is also held by a support (even a face that only
touches a fixed face along an edge shares those edge nodes), or when two rigid ones
share nodes; a flexible remote load has no such limit. Inertia relief with a rigid
remote load is refused too (its load acts on the point, not on nodes). A **bearing** load presses the
half of its round faces that the force pushes on with p₀ cos θ, scaled so the resultant
is the force exactly; an axial part is refused (`bearing.rs`). A rigid connection is
left out when saved (like `free_parts: stop`), so version 3 remote loads keep their
inputs hash.
Every item has a user-editable **name** and a **suppress** switch (temporarily off).

### Local coordinate systems (file version 7)
```
CoordinateSystem { id, name, definition, frame: Frame { origin, x, y, z } }
definition = three_points { origin, x_point, xy_point }
           | face_edge { part, face, edge }
           | typed { origin, angles_deg: [a, b, c] }
```
Code: `simplesim_core::coords`. The `frame` is the resolved origin and unit axes (global,
at right angles, right-handed), worked out by `coords::resolve` when a command adds or
changes the system, so the solver needs no geometry. Three points: X towards `x_point`, Y
in the plane towards `xy_point` (Gram–Schmidt). Face + edge: Z = the flat face's normal or
the round face's axis, X along the edge made square to Z, origin at the edge's start (flat)
or on the round face's axis nearest the edge's start. Typed: R = Rz(c)·Ry(b)·Rx(a) (turn
about global X, then Y, then Z, degrees). Points on one line, an edge along Z, a face that
is neither flat nor round give plain messages. Cylindrical form about the frame's Z axis:
radial, hoop = Z × radial, axial. Used by loads (force direction, equation variables, spin
axis), fixtures (set movement directions) and results (`report::ResultComponent { quantity,
component, system? }`, components X/Y/Z, shears and radial/hoop/axial); not by probes and
path graphs. Deleting a system is refused while a load, fixture or report plot uses it.
Changing it re-runs the studies whose loads or fixtures use it (the frames are in
`study_inputs_hash`). A replaced CAD file that loses its face or edge turns a face + edge
system into three points giving the same frame.

### Design studies (file version 7)
```
DesignStudy { id, name, study, parameter, values, table[] }
parameter = load { load, field: size | angular_acceleration }
          | fixture { fixture, field: x | y | z | stiffness | radial | tangential | axial }
          | material | mesh_size
          | thickness { part, faces[]? }                         (file version 12)
          | cross_section { cross_section, size: diameter | height | width | side | wall |
                            web | flange | thickness }           (file version 12)
values = range { from, to, steps (number of runs, 2–50) } | list { values[] (1–50) }
       | materials { materials[] }   (only for parameter material)
DesignRow { value: number { value } | material { material },
            state: not_run | done | failed { message } | cancelled,
            max_von_mises?, max_displacement?, min_factor_of_safety?, pass?,
            stress_unreliable?, note? }
```
Code: `simplesim_core::design`. Only the set-up and the table are saved; each run's full
results stay in memory. `design::expand` gives the values (a range ends exactly at `to`);
the table has one row per value, in that order. `design::apply(scratch, ds, value)` sets a
value on a scratch copy of the project for a run (never the user's project). Values are in
internal units (N, MPa, N·mm, rpm, multiples of g, rad/s², mm, degrees, N/mm³). The load,
fixture or materials must still be in the base study (`Project::warnings` says when not);
deleting the base study, the load, fixture, part, cross-section or a listed material is refused
while a design study uses it. Commands: `AddDesignStudy`, `UpdateDesignStudy` (the table starts again),
`RecordDesignRow { id, index, row }` (undoable; a runner may group a whole run of rows),
`ClearDesignTable`; `Rename`/`Delete` as for any object.
`adaptive_in_each_run` (file version 9, on unless turned off, left out of the file while on;
`SetDesignStudyAdaptive`): off means that each run leaves out the study's adaptive meshing and
uses its starting mesh. Changing it clears the table when the study uses adaptive meshing.
`stress_unreliable` of a row (file version 9, left out of the file unless true; set by the
run): the largest stress is at a sharp corner, so the stress, factor of safety and pass of the
row are not reliable. The CSV and the CLI/MCP table say so in the State column.

**Sheets, beams and several parts** (file version 12, issue #370). `thickness` sets the typed
thickness (mm) of a part calculated as a shell, on all its faces or on `faces`; these follow a changed CAD
file, and an empty list must be picked again. `cross_section` sets one size (mm) of a cross-section; `side` is
height and width together, while they are the same. A design study works for any 3D study, also with several
parts, shells and beams. Where a value moves what touches what (`joints_key`), the runner has the joints
found again on the scratch copy before the run (`design_run::run_design` takes the search,
`simplesim_mesh::joints_for_row`), so a row is to the last bit the run that the user gets by typing the
value. `note` of a row names joints that are gone or new with its value. A value that makes no section,
or a sheet or beam below the limit of 3, gives a failed row with the reason. Another material is refused when
everything in the study has its own.

### Report settings (file version 7)
`ReportSettings { title, author, company, notes, plots[] }` (`simplesim_core::report`),
changed with `SetReportSettings`. Default plots: von Mises, displacement, factor of safety.
`ReportPlot` = von_mises | displacement | factor_of_safety | tresca | principal1–3 |
equivalent_strain | error_estimate | component { ResultComponent }. The logo path is an app
setting, not stored in the project.

### Mesh settings
```
MeshSettings { element: tet4 (draft, default) | tet10 (high quality)
                        (2D: tri3 draft | tri6 high quality),
               size: auto | value, min_size, curvature (elements per circle),
               controls[]: { faces | sphere | box, size, growth },
               adaptive?: { target_percent (5), max_passes (5), max_nodes (300 000) } }
```
`adaptive` (file version 9, 3D and 2D; absent = off): run, make the mesh finer where the error
is large, run again, until the estimated error of the whole model is at most `target_percent`
or a limit is reached. The other settings are the mesh the first pass starts from.
`SetAdaptiveMeshing` turns it on or off; turning it on also sets high-quality elements in the
same undo step (draft can be chosen afterwards). Allowed: target above 0 and up to 50 %, 1 to
20 passes, 1000 to 10 000 000 nodes. It also turns the draft elements of shells off, and `SetMeshSettings`
refuses them while it is on (`adaptive::NO_DRAFT_SHELLS`; the solver refuses such a project too), because
their estimate can be too low. Shells and
solids are made finer together, each kind at the rate of its own elements; the elements of beams stay
as they are, and a message says so. On shells the sharp places are inside corners, corners and
borders of fixtures, folds and the borders of loads inside a sheet: they are left out only when the
passes show that the stress there does not settle. The areas at joints of sheets are always left out
of the target, and named, but may become finer.
A control only makes a mesh finer: one that is not finer than the overall size does nothing, and a note says so. Where two
sizes meet the smaller one holds, except at the held edges of curved sheets (above), where the control wins.
A control finer than the overall size lowers the smallest allowed element size for the whole
mesh when no `min_size` is typed (a typed `min_size` is kept, and a finer control is held to it
with a note on the mesh).
Pressing Run with no settings meshes automatically at draft quality, as fast as possible.

### Studies
```
Study { id, name, kind: static_stress, part, material_cell, mesh_cell,
        fixture_cell, load_cell, solver_settings, status, assembly, fine_models[] }
status = up_to_date | needs_re_run | running | failed
solver_settings = SolverSettings { free_parts: stop (default) | soft_springs | inertia_relief }
```
`free_parts` ("Parts without enough fixtures", file version 4; owner decision 2026-12-18):
by default a run stops and says what is missing. Soft springs and inertia relief are
opt-in, because the results then depend on an assumption, not on real supports. Solved
since #157 (`simplesim_solver::free_parts`); a run with either says so in its checks
(`SolveChecks::free_parts`, `FreePartsUsed`; not saved). The default settings are written as `{}`. Changed with
`SetSolverSettings { study, settings }` (per study, not a shared cell).
Other study kinds (thermal, frequency, …) appear greyed "coming soon" in the New study menu.

### Reading CAD files with surfaces and lines, and their mesh (0.9.6)
Code: `simplesim_mesh` (`read_cad`, `pick_shell`, `mesh_shell`, `mesh_frames`, `mesh_study`),
types in `simplesim_core::run` (`ShellMesh`, `BeamMesh`).

**`read_cad`** gives a `CadFile`: solids (`bodies`), all loose surfaces as one part (`surfaces`) and
all loose lines as one frame (`lines`); `items()` is the list for the import window. With a solid in
the file only the solids are ticked at the start. Surfaces or lines that cannot be read are left out
with a note (`CadFile::notes`); that is an error only when nothing else is in the file. A closed skin of surfaces is offered both as a
solid (as before) and as surfaces (`sewn`), but not when it has no volume. A solid that shares its
file with other solids or loose surfaces gets `Part.body`, so it is taken out of the file; loose
lines do not change how a solid is read, nor any mesh (owner decision 2026-12-23): they are taken out of
the model before a part is meshed or its thickness is measured. The measuring tool still offers them.
- *Touching:* edges of surfaces and ends of lines within 0.01 mm, or 1/10 000 of the size of what is
  read when that is less, are joined (`TOUCHING_LINES`, `TOUCHING_SHARE`). A surface that stands in
  the middle of another one is not joined. Where a line ends on the middle of another (measured to the
  curve itself), that one is divided there and the beams share the point (`CadLines::joined`). Lines
  that only cross are not joined, and of lines on each other one is kept; notes tell both.
  Joints on a line that are nearer to each other than 0.1 mm (`SHORTEST_BEAM`; 1/500 of the size in a small
  frame) become one point, and shorter lines are left out; notes tell both. No point moves by more
  than that; the longest line there keeps its end. So `AddFrame` takes every
  frame that is read.
  A note tells ends that miss a line by up to 1 mm.
- *Curved lines* become straight beams that turn by at most 7.5° each (`MOST_TURN_DEG`; 0.0022 of the
  radius away from the curve at most). `CadLines::deviation` has the measured distance. Where the
  automatic section direction would jump along the curve, the beams get directions of their own.

**`pick_shell`** measures the sheet below picked faces at about 10 000 points a flat face (2 500 a curved
one) and beside every edge of its back. The triangles of the part's skin find the back quickly, and
curved backs are then measured on the exact CAD surface. The result is one of:
- *constant:* the thinnest places agree within 1 % (`SAME_THICKNESS`), and everything else is a wall or rib
  that stands behind, like the side walls of a box, or a chamfer, rounding or countersink of the back
  along a hole or the border. In a wall no circle wider than 3 thicknesses fits (`NARROW`),
  and it has two different faces as its sides, where the material really ends (a curved back is no side);
  in doubt there is no number. A round boss (a welded stud, a press-in nut) of at most that width counts
  too, but only on a flat sheet. Notes say how much of the face that is and between which faces, as the
  shell leaves it out; not for a wall of which a side is picked too;
- *varies* (smallest and largest value): a step, a pad, a boss, a pocket. It stays open and must be typed;
- *varies, because walls cover most of the face:* more than half (`COVERED`), counted with the clear strips
  that are narrower than the walls beside them. A block with grooves is no sheet with ribs;
- *unknown:* the part has too many details to be measured in a sensible time. The thickness must be typed;
- *no opposite face*, *the rim of a sheet*, or *too thick to be a sheet*: refused in words.

Both sides of one sheet, and one arm of a bracket from outside with the other from inside, are refused
too; the message names the face to pick instead. When picked faces are parts of one sheet but not what
is between them, like the bend of a bracket, a note names that. Both functions take a `RunControl` for
Cancel.

**`FeMesh.shells`:** triangles with 6 nodes (3 with `draft_shells`) on the CAD faces. The nodes stay on
the picked face; `ShellFaceMesh` has the thickness and the position, and `ShellMesh::middle_of` gives the
middle of the sheet. Normals are the exact ones of the CAD face at every node of every element, so a
fold keeps both. Corners run anticlockwise seen from the top. For a solid the top is the outside; a
connected sheet of surfaces has one top, that of its lowest numbered face, or the outside when it is
closed. Where three or more surfaces share an edge, the sheet goes on into the one that runs straight on
(within about 30°); a wall standing there is a sheet of its own. When none runs straight on, or a sheet
has no one top side, a note says so, and a position other than the middle is refused. A node between two corners is at the
same distance from both to a millionth of the edge (`SLIP`).
- *Size:* the automatic size of the shape, and on bends 4 elements in 90° (`curvature` changes it), but
  none below a quarter of the thickness (`LEAST_ON_BENDS`) and in total up to about 40 000 elements with
  the automatic size; a note says when a bend gets less.
  Mesh controls come on top: they do not count in that limit and do not make other bends finer. A tube gets
  at least about 6 elements round it. A mesh of more than about 80 000 elements gets a note with the number.
- *Tight bends:* with an inside radius below half the thickness a note says that a shell does not give the
  real stress inside the bend. A sheet thicker than the outside radius of its bend is refused. At the tip
  of a cone that always happens on a small spot, so there it is a note.
- `face_tris` and `edge_lines` have the faces and edges of shells too, for loads and fixtures.

**`FeMesh.beams`:** a node at each point where a beam ends, and one element for each beam unless
`StudyToMesh::beam_elements` asks for more.

**Several items** (`mesh_study`): `FeMesh.parts` lists solids and shells in the order of the study (tets
only in `MeshPart::elements`; `ShellMesh::parts` and `BeamMesh::frames` have the others). Every item has
nodes of its own. A study of solids only gets exactly the mesh of `mesh_part` or `mesh_assembly`.

### Runs (results)
Code: `simplesim_core::run` (`FeMesh`, `PlaneFrame`, `RunResults`, `RunControl`,
`study_inputs_hash`).
```
Run { inputs_hash, mesh, displacement, stress, strain, reactions, checks[], timings }
```
- Held in memory. The latest run per study is kept; no run history in v1.
- **2D meshes** (`FeMesh` with `plane: Some(PlaneFrame { origin, u, v })`): triangles in
  `tris` (counter-clockwise in (u, v)), mid-edge nodes of edges (0,1), (1,2), (2,0) in
  `tri_mid` (Tri6; empty for Tri3), boundary segments per section edge in `edge_segs`.
  Nodes stay in **world coordinates** on the section plane, so viewer code works
  unchanged; `PlaneFrame::to_local` / `to_world` convert. For axisymmetric the frame origin
  is the axis origin, so local (s, t) = (r, a). 2 equations per node.
- **2D results:** `RunResults.dimension` says which kind. Stress stays the world
  6-component tensor; for 2D it is the in-plane state rotated into world axes, with the
  out-of-plane component along the section normal (σzz of plane strain, the hoop stress
  σθθ of axisymmetric, 0 for plane stress). `section_components()` gives (σuu or σrr,
  σvv or σaa, σnn or σθθ, τuv) per node; `hoop_stress()` gives σθθ (axisymmetric only).
- **Shells and beams:** `RunResults.thin` (`simplesim_core::thin_results::ThinResults`, never saved;
  absent in a study of solids only, whose results are as before).
  - Movements are those of the middle of the sheet or of the beam's line, with `rotation` for the
    turns of every node. The nodes of the mesh stay on the CAD face. A load on a face acts on the
    picked face, a load on an edge and every fixture act in the middle of the sheet.
  - `RunResults::stress` and `von_mises` have at each node the side, sheet or place in the section
    with the highest von Mises stress. The highest one of a beam can be between nodes: ask
    `RunResults::highest_von_mises`, `lowest_factor_of_safety` and `ThinResults::items`, which has
    the numbers and the place for each part and frame, solids too.
  - `shells[]`: for every node **and sheet** the stress at the top, middle and bottom, the forces and
    moments per length, the normal and the thickness. Values are averaged only over elements of the
    same smooth sheet: not over a fold, a line where sheets meet or a change of thickness.
    `value_of` gives the value of each corner of an element.
  - *Pressure on a sheet* counts in its stress: along the normal −p at the side it pushes on, 0 or its own
    pressure at the other, and the mean in the middle. A pressure above zero pushes from the top, one
    below zero from the bottom (a sheet has one face for both sides). So does the part along the normal of any
    force spread over a face; bearing and remote loads do not. A support on the same face takes its share.
    At the edge of the loaded area a node has the mean of the elements round it. `membrane`, `moment`,
    `shear`, the movements and the error estimate do not have it (solver, `thin/push.rs`). The strain at a
    node of a sheet is that of its whole stress by Hooke's law, so it includes the stress of the pressure.
  - *The force of a pressure on a sheet* is the pressure times the area of the real side that it pushes on, with the
    thickness (owner decision 2026-12-24; solver, `thin/sides.rs`). A force per area with a direction d is that on
    the drawn surface times 1 + (real area/drawn area − 1) |n·d|, along d. `pushed_sides[]`: for each part where the
    load differs from that on the drawn area by more than 1 %, by how much, and a note; not for Simple mode. An
    equation counts with its value on that side.
  - `frames[]`: for each beam the forces and moments at its stations, their
    extremes with the place, and the highest stress with its place. Where a joint along the beam acts on a node
    there are two stations at one place, the forces before and after it; at an end they are what a fixture or load puts
    on the beam (nothing at a free end) and what is inside. Such a beam has 96 elements, others up to 12
    (`thin/frames.rs`). `FrameResult::picture` has the
    stress round the section for a picture of the real shape. Peaks in inside corners count, for a
    rounding as large as the thinner wall.
  - `warnings[]`: stress that is higher than shown (held warping), with the beams, the estimate and
    `in_simple_mode`, the 10 % rule of `docs/UI.md`.
  - `items[].highest_stress_elsewhere` is the highest stress away from joints and connectors.
  - `slenderness[]`: for every smooth sheet its length (middle diameter if it closes round, `across`: its
    width beside a fold or joint) against its thickness, for every member of a frame its length against its
    height, one entry per cross-section; a member goes on through steps, smooth curves and past other
    beams. Below `WARN_BELOW` (10) there is a warning, one per part or frame, with the worst; below
    `STOP_BELOW` (3) the run stops. `detail`: less than a tenth of a part or frame that is thin enough
    otherwise, one note for all. `soft_corners[]`: frames of thin-walled beams whose corners give way, with an
    estimate (`share`), and the points of joints that have none (`without_number`). `sheet_corners[]`:
    folded and joined sheets that move too much because their real corner is a block. `coarse_tees[]`: elements too large for the
    stress at the end of a line where one sheet stands on another one. `sunk_sheets[]`: sheets that go only a little way into a solid.
    `draft_folds[]`: parts whose draft elements show too little stress at a fold. All with an estimate (`share`). `simple_mode_warnings()` has
    all that Simple mode shows too. How it is worked out is in the module `limits` of the solver.
- `inputs_hash` tells whether results still match the setup. After any change: re-run
  automatically in the background if the last run took 10 s or less; otherwise grey the
  results and show "Out of date – Run to update".
- `checks`: automatic sanity checks on every solve (force balance, solver residual,
  free-moving part detection before solving).

## Commands and undo
Every change is a **Command** (e.g. `AddFixture`, `SetMaterial`, `LinkCell`) run by the
session. The GUI, MCP and command line all use the same commands. Unlimited undo/redo,
including AI changes. In the app, AI changes arrive as **pending** commands that the user
applies or rejects. Commands are serializable so they can be logged and tested.

`Outcome::notes` says in plain sentences what else a command changed that the user made, for
example a load that lost some of its faces, or beams that no longer follow their CAD file. Every
front end shows them with the result (the app's status line and suggestion card, the CLI's `Note:`
lines, `notes` in MCP). The commands of version 12 fill it; older ones have a plan to show
beforehand instead.

A command that brings in a CAD file cannot come from JSON, because the contents of the file are not
in it (`Command::refused_from_json`, asked by MCP and the CLI).

Undo uses snapshots of the project (cheap: faces and STEP bytes are `Arc`-shared). Commands
carry no new ids; ids are allocated on apply and returned in `Outcome::created`. One user
action made of several commands (e.g. import = add part + set the study's part) runs as a
**group** (`Session::apply_group`): all or nothing, and one undo step. A command
that would leave the project invalid is refused and changes nothing.

| Group | Commands |
|---|---|
| Project | `SetProjectName`, `SetDisplayUnits`, `Rename` (any object), `Delete` (any object; refused while in use) |
| Geometry | `AddPart`, `ReplacePartGeometry`, `AddFaceGroup`, `SetFaceGroupFaces`, `AddSection`, `UpdateSection`, `AddEdgeGroup`, `SetEdgeGroupEdges` |
| Assemblies (v10) | `AddBodies`, `ReplaceBodies`, `SetPartPlacement`, `SetStudyParts`, `SetPartMaterial`, `SetGapLimit`, `SetFoundJoints`, `AddJoint`, `UpdateJoint`, `AddConnector`, `UpdateConnector` (`Rename`, `Delete` and `SetSuppressed` work on both; an automatic joint of parts that touch cannot be deleted) |
| Splits (v9) | `AddSplitLine`, `UpdateSplitLine`, `DeleteSplitLine`, `AddSplitPoint`, `UpdateSplitPoint`, `DeleteSplitPoint` (`Delete` works for the last split of a part or section) |
| Shells (v12) | `AddSurfacePart`, `SetPartShell`, `SetPartSolid` |
| Beams (v12) | `AddFrame`, `AddBeams`, `MoveBeamPoints`, `UpdateBeams`, `DeleteBeams`, `ReplaceFrameFile`, `SetStudyFrames`, `SetFrameMaterial`, `AddCrossSection`, `UpdateCrossSection` (`Rename` and `Delete` work on frames and cross-sections) |
| Materials | `AddMaterial`, `UpdateMaterial`, `SetStudyMaterial`, `SetMaterialOrientation` |
| Studies | `NewStudy`, `NewStudy2d`, `SetStudyDimension`, `SetStudyPart`, `SetMeshSettings`, `SetAdaptiveMeshing` (v9), `SetSolverSettings` |
| Fixtures and loads | `AddFixture`, `UpdateFixture`, `AddLoad`, `UpdateLoad`, `SetSuppressed` |
| Cells | `LinkCell`, `CopyCell`, `UnlinkCell` (`CellKind` = geometry, material, mesh, fixtures, loads) |
| Coordinate systems (v7) | `AddCoordinateSystem`, `UpdateCoordinateSystem` |
| Design studies (v7) | `AddDesignStudy`, `UpdateDesignStudy`, `RecordDesignRow`, `ClearDesignTable`, `SetDesignStudyAdaptive` (v9) |
| Fine models (v11) | `AddFineModel`, `UpdateFineModel` (`Rename` and `Delete` work on them; none of these changes the study's status) |
| Report (v7) | `SetReportSettings` |

Any command that changes something a study uses sets that study to "needs re-run"; renames do not.

## The `.ssim` file
A zip file:
```
project.json            readable setup: everything above except mesh and results
parts/<part-id>.step    original CAD files, embedded; each file once, under its first part
frames/<frame-id>.step  the CAD file of a frame, unless a part has the same file (version 12)
runs/<study-id>/…       ONLY if the user ticks "Include mesh and results" in Save As/Export
```
- Mesh and results are **not saved by default** (small files; draft re-runs are quick).
  Shipped examples include results so they open instantly.
- Camera and panel layout are not saved; projects open to an isometric, fit view.
- `format_version` starts at 1. Each change: bump, migration, test with an old sample file.
  Version 2 (M4) adds `Section.edges`; opening a version 1 file gives every section an
  empty edge list. Version 3 (M6) adds `Material.compressive_strength`; opening a version 2
  file gives every material `null` (not known). Version 4 (M6) adds
  `Material.orthotropic`, `MaterialCell.orientation`, the remote load's `connection` and
  `SolverSettings.free_parts`; opening a version 3 file gives `null` (same in every
  direction), the default directions (1 along X, 3 along Z), a rigid connection and
  "stop", so results do not change. Version 5 (M8) adds `Part.edges` and the target
  `part_edges`; opening a version 4 file gives every part an empty edge list (not known).
  Version 6 (0.9.1) adds `Project.links` (link directions and colours); opening a version 5
  file fills them by the stable rule above. Which cells are shared does not change.
  Version 7 (0.9.2) adds `Project.coordinate_systems`, `Project.design_studies`,
  `Project.report`, the kinds force per area, centrifugal and cylindrical, equations
  (`Magnitude`), `system` on force vectors and set movements, and `PartEdge.circle`;
  opening a version 6 file gives empty lists and the default report, and every load and
  fixture of it is written exactly as before (same JSON, same inputs hash). Frozen sample
  `crates/simplesim-core/tests/data/format_v6_sample.ssim`, tests `tests/format_v7.rs`.
  Version 9 (0.9.3) adds split lines, split points, adaptive mesh settings and the design
  study switch for them; opening a version 8 file gives none of them (adaptive meshing off,
  switch on), so its studies keep their fingerprints. Frozen sample
  `crates/simplesim-core/tests/data/format_v8_sample.ssim`, tests `tests/format_v9.rs`.
  Version 10 (0.9.4) adds assemblies (above); opening a version 9 file gives one-part studies
  with whole, unmoved files, so its studies keep their fingerprints. Frozen sample
  `crates/simplesim-core/tests/data/format_v9_sample.ssim`, tests `tests/assembly.rs`.
  Version 11 (0.9.5) adds `Study.fine_models`; opening a version 10 file gives none, so its
  studies keep their fingerprints. Frozen sample
  `crates/simplesim-core/tests/data/format_v10_sample.ssim`, tests `tests/fine_model.rs`.
  Version 12 (0.9.6) adds shells and beams (above); opening an older
  file gives none, so its studies keep their fingerprints. Frozen sample
  `crates/simplesim-core/tests/data/format_v10_bodies_sample.ssim` and
  `format_v11_sample.ssim`, tests `tests/shells_and_beams.rs`.
- Crash safety: write to a temporary file, then rename. Autosave keeps a recovery copy and
  offers to restore it after a crash. The app asks before closing with unsaved changes.

**Design study table fingerprint** (file version 8, issue #306). Each finished row of a design
study's table carries `inputs_hash`: the `study_inputs_hash` of the BASE study as it was in
the user's project when the run started (before the varied value was applied to the scratch
copy). A table is out of date when a finished row's hash differs from the base study's hash
now, or is missing (every version 7 row; `migrate_v7_to_v8` only changes the version number).
So editing the varied load, a fixture, the mesh or the material after a run marks the table
out of date; the app, CSV, CLI and MCP say so and never show it as current. Frozen sample:
`crates/simplesim-core/tests/data/format_v7_sample.ssim`.
