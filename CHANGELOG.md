# Changelog

All notable user-visible changes. Newest first.

## Unreleased — M4 2D and axisymmetric (will be 0.4.0)
- Deformation animation: a new Animate button (next to Deformed shape, once there are results) moves the part smoothly from rest to the shown deformed size and back, about once a second; the colours stay with the material. Click it again to stop; a new run also stops it. It is a view setting only: nothing is saved in the project.
- Mesh quality plot: Plot ▾ → Mesh quality (and a tick in the Results tab's plot list) colours every element by its aspect ratio (1 = a perfect element, bigger = more squashed), one flat colour per element, not smoothed. The Results tab says how many elements are worse than 10:1. Also measured for quadratic elements: how much the curved edges bend (scaled Jacobian), ready for 2D triangles.
- Autosave and crash recovery: while a project has unsaved changes, SimpleSim keeps a recovery copy on this computer every 2 minutes and after each run (never over your own file). The status bar shows "Autosaved … ago". Closing normally (saved or "Don't save") removes the copy. After a crash, the next start asks "SimpleSim closed unexpectedly. Restore your work …?" with Restore, Discard or Later. A restored project is shown as changed and has no file name, so your original file stays untouched until you save.
- New result plots: principal stress P1, P2 and P3, and Tresca stress (max shear). Find them in Plot ▾ or tick them in the Results tab. They work for 3D and 2D results.
- Factor of safety by four criteria: choose Max von Mises (default), Max shear (Tresca), Mohr-Coulomb or Max normal stress in the Results tab. The last two are for brittle materials such as cast iron and use the compressive strength. If the material lacks a strength the criterion needs, SimpleSim says which one. The colour bar names the criterion.
- Materials have a new optional **compressive strength** (editor field). Grey cast iron in the built-in library has one (752 MPa, typical value, to be checked); other built-in materials leave it empty.
- Project files are now file version 3 (for the compressive strength). Older files open as before and are upgraded when saved; a file saved by this version needs this version or newer to open.
- `simplesim-cli solve` prints the largest and smallest principal stress, the Tresca stress and the factor of safety by `--criterion von-mises|tresca|mohr-coulomb|max-normal`.
- Plan for 2D studies agreed: pick the 2D shape with a plane through the part or a flat face; for round parts you pick the axis yourself; results can be spun into 3D. Mock-up in `docs/ui/m4-2d-section-mockup.png`.
- Project files are now file version 2: 2D sections remember the edges of their shape, so fixtures and loads stay on the same edges when the section changes. Older files open as before and are upgraded when saved; a file saved by this version needs this version or newer to open.
- Groundwork for 2D studies (plane stress, plane strain, axisymmetric): a 2D study and its section can be made in one step (one undo), and the project checks give plain messages for forces that point out of the section plane, gravity that is not along the symmetry axis of an axisymmetric study, edges that are not on the section, and section directions that are not set up correctly. Nothing in the app uses this yet.
- 2D shapes can now be cut from a part (a plane through it, or one of its flat faces) and meshed with triangles: Tri3 for draft, Tri6 for high quality with the mid points on curved edges. For round parts the half beyond the axis is dropped; if the part is not the same on both sides of the axis you get a note saying only the side you picked is used. An axis that is not in the cut plane, or nothing left on your side, is refused: "The 2D shape crosses the axis. Pick another axis or cut plane." Edges keep the same numbers each time the same shape is made. Not yet reachable from the app or the command line.
- The solver can now solve 2D studies: plane stress (a thin plate of given thickness), plane strain (a long body, per 1 mm) and axisymmetric (a round part, forces are totals round the full circle), with draft (3-node) and high-quality (6-node, curved edges) triangles. Fixed and roller supports, forces, pressures and gravity go on the edges of the 2D shape. Results are shown like 3D results: the stress across the section plane is the out-of-plane stress (the hoop stress for round parts). Checked against the textbook thick cylinder and cantilever. Nothing in the app starts a 2D run yet.

## v0.3.1 — M2 Everyday tools (2026-12-18)
- `simplesim --screenshot` now draws the colour legend (bottom right) for a solved project, at true size by default. Set `SIMPLESIM_DEFORMED=1` to show the deformed shape with its "Shown N× larger" label, so benchmark pictures explain themselves.
- Materials tab: the list is grouped (metals, plastics, 3D printing, My materials) and search covers them all. New material, or Copy and edit on any built-in material, makes your own material with checked values (for example "Poisson's ratio must be between 0 and 0.5"). My materials is kept on this computer and shared by all projects; Edit and Delete work on your own materials. A project keeps the values it copied when you assign a material.
- Gravity: Load ▾ → Gravity opens an editor. It pulls straight down (−Z) at 1 g by default; choose up, ±X or ±Y, or "opposite to a picked face's normal" (click one flat face). The size is a multiple of g (1 g = 9.80665 m/s², the standard value). The work tree shows it as "Gravity 1 g, down"; a purple arrow marks it at the centre of the part. Double-click it to edit. Results with gravity use the new gravity solver.
- The solver can now apply gravity to the whole part (weight from the material's density, straight down by default). A material without a density gets a plain message. The Gravity button in the app is in the same release. A new benchmark, a steel bar hanging under its own weight, checks it against the textbook formulas.
- Face groups: Face group in the toolbar names a set of faces on the part. Edit, rename or delete them from the work tree's Face groups folder. Deleting a group that a fixture or load uses is refused, with the name of that fixture or load.
- Fixed, Roller, Force and Pressure can apply to a face group instead of picked faces ("Apply to").
- Selecting faces: a plain click picks only that face; Ctrl-click adds or removes a face; Alt-click hides a face so you can reach the faces behind it (hidden faces come back when the editor closes).
- Right-click a face in the 3D view for: add fixture here, add load here, add to face group, new face group with this face, hide. Measure is greyed until the measure tool arrives.
- Press **Space** for the view cube: a small cube at the cursor that turns the view to a face, an edge or a corner. Click one to look at it; Esc closes it. The heads-up "View cube" button opens the same cube.
- Press **S** for the shortcut box at the cursor: type to find any command by name, and right-click a command to pin or unpin it. Pins are kept in your app settings (not in the project). Keys do nothing while you are typing in a text box.
- Measure tool: toolbar **Measure** opens a panel where you click faces, edges and corners in the 3D view to read areas, perimeters, radii and diameters, lengths, positions, the shortest distance between two picks (with its X, Y and Z parts, drawn in the view), angles, and the distance between two hole centres. With nothing picked it shows the part's volume and mass (from the study's material). Values follow the project's units and can be copied. Exact values from the CAD model.
- Measure fixes: two parallel faces now read 0° whichever way they face (as in SolidWorks), corner positions are exact, picking more things is quicker (the CAD file is read once, not on every click), and `simplesim-cli measure <file> list` shows plain words and your display units. SimpleSim also waits for CAD work to finish when it closes.
- Command line: `simplesim-cli measure <file.ssim> [list] [face:N|edge:N|corner:N …]` gives the same numbers without the window.
- Section view: the Section button at the top of the 3D view cuts the part with a flat plane across X, Y or Z, so you can see inside. Move the plane with a slider or type its position in mm, and Flip keeps the other side. On results, the cut face is filled with the result colours (the same colour bar), and clicking it gives the value there.
- Max/min markers: the Max/min button over the 3D view shows two labels on the model, at the highest and the lowest value of the plot on screen (for example "Max 205 MPa" and "Min 0 MPa"). They follow the deformed shape and change with the plot. The setting is remembered.
- Built-in material library of 32 materials in three groups (metals, plastics, 3D printing). Each one names its public source; hover the values to read it. Values marked "typical value, to be checked" have not yet been compared with the named source.
- The solver can now apply gravity to the whole part (weight from the material's density, straight down by default). A material without a density gets a plain message. The Gravity button in the app follows in a later step. A new benchmark, a steel bar hanging under its own weight, checks it against the textbook formulas.
- Display styles and symbols: the Style button over the 3D view offers Shaded, Shaded with edges, Wireframe (only the CAD edges) and Mesh (the finite element mesh once you have run; before that it says "No mesh yet — Run first"). The eye button shows or hides the fixture and load symbols. Both choices are remembered between runs and work with the section view and with result colours.
- Section view: the probe on a cut face now shows the value at the exact point you click (it used to show the nearest corner's value), so the number matches the colour. Dragging the section slider on a big model is much smoother (only the cut face is redrawn), edges on the far wall no longer show through the cut face, and hovering the cut face no longer picks the wall behind it.

## v0.3.0 — M3 Trust: accuracy and speed proof (2026-12-17)
- Faster solver that needs about half the memory on big models (same answers). Very big models now get a plain message — "too big for the memory on this computer — use a larger element size" — instead of a wrong "can move freely".
- The nightly scoreboard gets a "FieldCraft comparison": how long SimpleSim and FieldCraft (another open-source simulation program, used only in the nightly test run and never shipped) each take to reach 5 % and 1 % error on the same cantilever, NAFEMS LE10 and bracket models.
- The scoreboard now shows speed: how long meshing and solving take on fixed models of about 50 000, 500 000 and (bracket) 880 000 unknowns, peak memory, and a warning when tonight is more than 15 % slower than last night.
- The speed section adds a bracket run of about 880 000 unknowns (1.0 mm), and the LE10 plate medium goes back to about 480 000 unknowns (52 mm), now that solving needs less memory.
- Command line: a script's `import_step` step now reads the STEP file's faces, so face-picked fixtures, loads and face groups work in scripts (it gave a part with no faces before).
- The automatic mesh now puts 2–3 elements through thin walls, so thin parts give much more accurate results by default (runs on thin parts take longer). If a part is too big for that, a note says so and suggests a smaller element size.
- NAFEMS LE5 (Z-section) and LE3 (hemisphere) thin-shell tests run as solid models and are shown on the scoreboard for information.
- MacNeal–Harder benchmark set (straight, curved and twisted beams, nearly incompressible thick cylinder) and Cook's membrane added to the scoreboard; high quality meshes stay accurate even for rubber-like materials (Poisson's ratio 0.4999).
- Textbook benchmarks: thick cylinder (Lamé), plate with a hole (Kirsch), thick sphere and shaft in torsion all agree with the formulas to within 1 % at high quality.
- `simplesim-bench save --case nafems-le1 --out le1.ssim` saves a benchmark as a project you can open and run in SimpleSim.
- NAFEMS LE1 and LE10 standard benchmarks pass at high quality (0.15 % and 0.48 % from the published answers).
- docs/SCOREBOARD.md: an automatic accuracy scoreboard, refreshed every night from the full benchmark run.
- Roller support: Fixture ▾ → Roller holds a flat face so it can only slide along itself (for symmetry models). Shown as a blue cone.
- After a run the status line shows "Checks: all OK" (or how many warnings); hover to see each check.
- Every run now checks itself: a part that can move freely is caught before solving, with a message saying how it can move ("The part can spin about Z — add a fixture or roller."); after solving, force balance and solver accuracy are checked (`simplesim-cli solve` prints them).
- New benchmark tool `simplesim-bench`: runs textbook test cases through the real mesher and solver and checks the answers against the published values.
- The solver can now handle roller (symmetry) supports on flat faces, set movements per direction and a torque on faces. (The app's Fixture menu gets Roller in a later step.)

## v0.1.0 — M1 First usable build (2026-12-17)
- Import part from the toolbar (STEP or IGES); it is read in the background and shows as "Importing …" in the status line.
- Starter materials (steel, stainless steel, aluminium, titanium, ABS, PLA) with their handbook sources, in the Materials tab: search, then Assign.
- Fixed support, Force and Pressure: click faces in the 3D view, type the value, OK. Right-click a fixture or load in the work tree to edit, suppress or delete it.
- Mesh button: choose Draft (fast) or High quality.
- Run a study in the background (Run button or F5) with a progress bar, elapsed time and Cancel. Results show von Mises stress, displacement and factor of safety plots (step with the arrow keys), a colour legend, the deformed shape and a probe that reads the value where you click. Viridis or Rainbow colours. Results are hidden with "Out of date – Run to update" when the project changes. A draft mesh can be re-run at high quality.
- 3D view: see the part, turn it with the middle mouse button, zoom with the wheel, F to fit; faces light up under the mouse; fixtures and loads show as green and red symbols.
- New command `simplesim-cli solve project.ssim`: runs a study without the window and prints the main results.
- The SimpleSim window: toolbar, work tree, study manager, right-hand tabs, light and dark mode, open/save/undo/redo.
- Stress solver for solid parts (draft and high-quality elements), checked against textbook answers for a bar in tension and a cantilever.
- Automatic mesh: draft (fast) or high quality, made from the part's own CAD shape.
- The Windows download now includes Gmsh. New command-line commands: `simplesim-cli import part.step project.ssim` and `simplesim-cli gmsh`.
- SimpleSim can read STEP and IGES parts (through Gmsh 4.13.1), and works out each face's type, size and position.

## v0.0.2 — M0 Foundations (2026-12-17)
- Projects save as `.ssim` files: one file holding the setup and the original CAD file, so it opens on any PC. Saving can't damage the old file if the PC crashes mid-save.
- Every change can be undone and redone, without limit.
- New command-line tool `simplesim-cli` can create a project, add parts, materials, studies, fixtures and loads from a script, and save it.
- Project set up: plans, documents and an empty Rust workspace. Nothing to run yet.
