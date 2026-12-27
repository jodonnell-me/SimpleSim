# SimpleSim 0.9.6 (test release)

This is a test release. Please try it. Tell us what goes wrong. The list of known limits
is at the end of these notes.

## What SimpleSim can do now

### Set up the model

- Open a STEP or IGES CAD file as a part. Or start a new, empty project.
- Choose a material. There are 32 built-in materials. You can also make your own.
  Orthotropic materials are supported. Their stiffness differs by direction, as in wood.
- Add fixtures. A fixture holds the part in place. Kinds: fixed, roller, hinge, set
  movement, cylindrical (radial, round the axis, along the axis), and elastic support
  (springs). Fixtures can hold faces. Fixed and set movement
  can also hold edges of a 3D part.
- Add loads: force, pressure, force per area, gravity, centrifugal (a spinning part),
  torque, bearing load, and remote load with a mass. A pressure or a force per area can be a
  formula of the position. Torque, bearing load and remote load work on 3D parts only.
- Make your own coordinate systems, for load and fixture directions and for results.
- Group faces into face groups.
- Split a face, so that a load or a fixture can act on a part of it.
- Calculate thin parts as **shells** and long parts as **beams** (3D only).
- Put several parts in one 3D study. Move and turn them, and give each its own material.
- Look closer at a hole or corner with a fine model: a small area with a much finer mesh.
- Join parts where their faces meet, and connect them with bolts, pins, springs and rigid
  links.
- Measure areas, lengths, angles, volume and mass.
- Cut the part with a section view, to see inside it.
- Simple mode shows the common tools. Advanced mode shows all of them.

### Mesh

- SimpleSim makes the mesh for you. Choose **Draft** (fast) or **High quality**.
- Change the overall size with the size slider.
- Make the elements smaller in one area with a local mesh control.
- Let SimpleSim improve the mesh by itself (adaptive meshing), with a convergence graph.
- A mesh quality plot shows how good the elements are.

### Run

- A run goes on in the background. A bar shows the progress. **Cancel** stops the run.
- Run one study, or run all studies that need a new run.
- A short run (10 seconds or less) runs again by itself after you change the model.
- Before a run, SimpleSim finds a part that can move freely. It says how to hold the part.
- You can let a free part run with soft springs, or balance it with inertia.
- After a run, SimpleSim checks that the forces balance, that the moments balance, and
  that the solve is accurate.

### Results

- Plots of von Mises stress, principal stresses, Tresca stress, stress in each direction,
  displacement in each direction, strains, and the factor of safety.
- The deformed shape, and an animation of the movement.
- A reactions table: the force at each fixture.
- Hot spots: the highest or the lowest values, with where they are.
- Values at points you pick, and values along a line or a chain of points.
- Section forces, and shear and moment diagrams.
- Iso surfaces in 3D. Iso lines in 2D.
- An error estimate plot shows where the mesh is too coarse, with a "refine here" button.
- Export to ParaView (VTU), to CSV, and to a PNG picture. Write a PDF report.

### Studies

- Several studies in one project. The study manager shows them all.
- Compare two to four studies side by side.
- Duplicate a study.
- Share the material, mesh, fixtures or loads between studies, or copy them.
- A design study runs one setting over a range of values and compares the results.

### 2D studies

- Plane stress, plane strain and axisymmetric (round parts).
- Draft and high quality 2D meshes.
- An axisymmetric result can be spun into 3D.

### AI assistant (optional)

- Connect an AI program, such as Claude Desktop or Claude Code, to the open window.
- The AI can read your project and results, and it can suggest changes.
- Every suggestion waits. Click **Apply** to use it, or **Reject** to drop it.
- The AI cannot change anything on its own.

### Help and examples

- The **Start page** opens when SimpleSim starts without a file.
- Twelve examples are ready to run. Each one opens as a new copy, with a short guided tour.
- The help window has pages for each part of the program, with a search box. Press **?**
  or **F1**.
- Hover over a button to see what it does. Press **F1** to open its help page.
- If SimpleSim stops by accident, it offers to restore your last work the next time you
  start it.

## What is new in 0.9.6

Shells and beams: a much quicker way to calculate thin parts and frames.

- **Shell.** A thin part (sheet metal, a tank, a thin wall) is calculated as a surface with a
  thickness. Click **Shell** and pick the faces on one side of the part. SimpleSim measures the
  thickness; you can type another. A STEP or IGES file with surfaces works too.
- **Beams.** Tubes, bars and profiles are calculated as lines with a cross-section.
  Click **Beams**, place points and join them, and type the sizes of the section. A CAD file with
  lines works too.
- **Together.** Beams work with shells, and shells with solids. Beams cannot be joined to solids.
- **Results.** Sheets show the higher of their two sides. Beams are drawn with their real shape.
  In Advanced mode you also get the top, middle and bottom of a sheet, and graphs of the forces
  along a beam.
- **Warnings.** A sheet or beam that is less than 10 times as long as thick gets a warning; below
  3 times the run stops and tells you to use a solid. Other warnings say where the stress or the
  movement can be larger than shown.
- **Two new examples**, "Sheet metal bracket" and "Small tube frame", with tours, and new Help
  pages on shells, beams, the graphs and the limits.
- **Command line and AI.** Both can make shells and beams and read their results.
- **Project files:** projects saved by 0.9.6 use file version 12. 0.9.5 and older projects open as
  before. 0.9.5 cannot open a project saved by 0.9.6.

### Accuracy in 0.9.6

Studies with solids only give the same results as before. Shells and beams were checked against
textbook formulas and against solid models (details in `docs/BENCHMARKS.md`):

- **Plates, tanks and a bent bracket** as shells: mostly within 2 % of theory or of the solid
  model. At the held edge of a tube the stress can read up to about 8 % low.
- **Folded sheets:** the movement is mostly within 5 % of solid models when the legs are 10 times
  as long as thick. It is 10 % to 47 % too large for sharp angles or a thick foot with a thin
  upright, see "Known limits".
- **Joints** of sheets and beams: mostly within 6 % of solid models. A thick bar standing on a
  thin plate can move 12 % too much. With draft elements a post on a sheet can move up to 14 %
  too little.
- **Thin-walled tubes joined as beams** can move much more than calculated, because their walls give
  way. At a corner of two short, thin-walled tubes the real movement can be twice the calculated
  one. Where one tube stands on the side of another it can be more than 3 times. SimpleSim warns
  about such places; it has a number only for some simple corners.
- **Pressure on a curved or folded sheet** acts on the side of the real sheet that it pushes on,
  wherever the drawn surface is. Parts that are joined edge to edge count as one closed shape. A
  force per area with a direction keeps exactly that direction. Advanced mode shows a note when
  the load differs by more than 1 % from the pressure times the drawn area.

## What is new in 0.9.5

Fine models: a closer look at one small area of a part.

- **What it is.** A box round a hole or a corner gets a much finer mesh. The sides where the
  box cuts the part move as they moved in your study of the whole part (the **full study**).
- **Make one.** Click **Look closer here** under **Hot spots**, or right-click a face. You can
  also use **Add fine model** in the menu of a study. Drag the sides of the box and click
  **OK**. Then click **Run** beside the fine model in the work tree. The full study runs first
  if it has to.
- **Loads and fixtures** in the box apply by themselves. Change them in the full study.
- **Results.** The box shows in colour. The rest of the part is grey and see-through. A table
  compares the full study with the fine model. **Side by side** shows both.
- **Cut check.** SimpleSim compares the stress on the cut sides of both. If they differ by
  more than 5 %, it warns you, colours the bad sides magenta and offers **Make the area
  larger**. The results stay on screen.
- **A new example**, "Look closer at a hole", with a tour, and a Help page on fine models.
- **Command line and AI.** Both can make and run fine models. The AI only suggests; you click
  **Apply**.
- **Fixed: factor of safety in assemblies whose parts have different yield strengths.** At a
  point or on a path graph, the first 0.9.4 build showed the stress in MPa in its place. Please read
  such values again. The factor of safety plot now shows for these assemblies too.
- **Project files:** projects saved by 0.9.5 use file version 11. 0.9.4 and older projects
  open as before. 0.9.4 cannot open a project saved by 0.9.5.

### Accuracy in 0.9.5

No result of an ordinary study changed. The fine model was checked against known answers
(details in `docs/BENCHMARKS.md`, section "Fine models"):

- **Plate with a hole:** the coarse full study was 10 % low at the hole. The fine model was
  0.4 % off.
- **Rounded step in a bar:** the coarse full study was 4.1 % off, the fine model 1.8 %. The
  reference here is a very fine run of SimpleSim itself, not an independent one.
- **A box cut too near a hole:** the fine model was 7 % wrong, and the cut check failed.

**A passed cut check is no proof.** If the mesh of the full study is too coarse, both can
agree and both be wrong. In 452 test runs the check missed 3 of 128 bad results. It also
warned on 93 of 324 good ones.

On small parts, fine models save no time. On larger parts they can save time and memory. We
measured one block with three holes. A full run and three fine models took 25 seconds and
1 GB of memory. One full run with an equally fine mesh at the three holes took 58 seconds and
8.3 GB. The highest stresses agreed within 1.3 %. Other parts give other numbers.

## What is new in 0.9.4

Assemblies: several parts in one study.

- **Parts.** A CAD file with several solid bodies opens a tick list. Another import adds its
  part beside the others. Move and turn parts, or put a face against a face. Hide a part,
  make it see-through, or pull the parts apart on screen with the exploded view.
- **Joints.** SimpleSim finds the faces that touch and joins them: **Bonded** at the start,
  or **Sliding** or **Not joined**. A part that nothing holds is named before the run.
- **Connectors.** Bolts (M3 to M36, strength class 4.6 to 12.9, tightened with a force or a
  torque), and in Advanced mode pins, springs and rigid links.
- **Results.** Stress and factor of safety per part, the forces in joints and connectors, and
  a check of each pin and bolt. The PDF report has the same.
- **A new example**, "Bolted bracket", with a tour, and Help pages on parts, joints and
  connectors.
- **Command line and AI.** Both can do all of the above.
- **Project files:** projects saved by 0.9.4 use file version 10. 0.9.3 and older projects
  open as before. 0.9.3 cannot open a project saved by 0.9.4.

### Accuracy in 0.9.4

A study with one part gives the same results as in 0.9.3. The checks of assemblies are
listed in `docs/BENCHMARKS.md`. In short:

- **No contact.** Faces cannot open, press or rub. A sliding joint warns where it pulls.
- **Tied joints** (two meshes that could not be one) are less exact within one or two elements
  of the joint. In the test of a cantilever with such a joint, the movement of the end was
  0.007 % off the one-mesh answer.
- **Bolts and pins:** stresses within about one hole diameter are not reliable. A torque gives
  only an approximate tightening force, about ±25 to 30 %. The check of a bolt or pin is not a
  check to a design code. Some sources of the formulas are still to be checked.
- **Joint edges:** the stress there can keep rising with a finer mesh. It is marked, and the
  highest stress away from joints and connectors is given too.

## What is new in 0.9.3

Better meshes, and loads on a part of a face.

- **Adaptive meshing.** In the Mesh editor, tick **Improve the mesh automatically**.
  SimpleSim runs, makes the mesh finer where the estimated error is large, and runs again,
  until the estimated overall error is 5 %, or 5 passes, or 300 000 nodes. Advanced mode can
  change all three. The elements change to high quality. It works in 3D and in 2D. These
  studies do not run again by themselves after a change.
- **Sharp corners.** At a perfectly sharp inside corner the stress never settles. SimpleSim
  then says that the maximum stress and the factor of safety are not reliable, marks the place
  on the model, and leaves that small area out of the target. The PDF report gives the place
  in words, with its coordinates. Model the rounding of the real part to get a value you can
  use.
- **Convergence graph** (Advanced mode, Results tab, and in the PDF report): maximum stress,
  maximum displacement and estimated error for each pass, with a table.
- **Split lines.** Divide a face with a plane cut, a circle, a line between two points or an
  offset from an edge; in 2D, divide an edge at a point. Then put a load or a fixture on one
  piece. The shape of the part does not change.
- **Coordinate systems in the 2D editors**, and component plots in the Plot menu and the PDF
  report.
- **Command line and AI.** Both can make splits, turn adaptive meshing on and read the passes.
- **Fixed:** in an axisymmetric study, an "axial" movement typed in the window was saved as a
  movement in Y, so it did not hold the part. Open such a support, tick axial again and click
  OK. Every run of such a study now says so.
- **Check old 2D movements.** If you have a set (prescribed) movement on a 2D shape that is
  not in the XY plane, made in 0.9.2 or earlier, open it and check it. The window saved "right"
  and "up" as X and Y, so a direction could be left free or the wrong one held. SimpleSim warns
  where it can tell; it cannot tell in every case.
- **Project files:** projects saved by 0.9.3 use file version 9. 0.9.2 and older projects
  open as before. 0.9.2 cannot open a project saved by 0.9.3.

### Accuracy in 0.9.3

With adaptive meshing off and nothing split, the stresses and displacements are the same as
in 0.9.2. The percentage of the error estimate may change a little on high-quality meshes.
Details are in `docs/BENCHMARKS.md`.

- **Split lines:** the supports carry the load on a piece as pressure times area. It is exact
  to better than 1e-12 for straight borders, and 0.011 % for a circle.
- **Adaptive meshing**, thick cylinder under pressure: 0.173 % error with 4 153 nodes, where
  an even mesh of 23 844 nodes has 0.963 %. Thick ball: 0.872 % with 17 538 nodes, where an
  even mesh of 30 921 nodes has 7.18 %.
- **The target is for the whole part.** A small rounding can still have a large error at its
  peak when the target is met (0.5 mm rounding: 11 % at the peak, 0.3 % overall). The error at
  the highest stress is shown for this reason.

## What is new in 0.9.2

Extra loads and fixtures, an error estimate, design studies and a PDF report.

- **Load by equation.** A pressure, or the new **force per area**, can change with position:
  type a formula such as `0.1 + 0.02*z` instead of a number. You can use x, y, z (mm) and r
  (the distance from the Z axis). A typing mistake shows a plain message under the box. The
  picked faces show the load as colours while the editor is open, with the smallest and
  largest value. Formulas are always in MPa and mm.
- **Centrifugal load.** A spinning part: type the speed in rpm (rad/s is shown beside it).
  The axis is a round face, a round edge, or the X, Y or Z axis. It uses the part's density,
  like gravity. In Advanced mode you can also add speeding up or slowing down. It works in 3D
  and in 2D studies (an axisymmetric part spins about its symmetry axis).
- **Local coordinate systems** (Advanced mode). Make your own X, Y, Z axes from three
  points, from a face and an edge, or by typing an origin and angles. They are in a new
  "Coordinate systems" folder in the work tree, with a small X/Y/Z marker in the 3D view. Use
  them for force directions, set movements, the x, y, z and r of a formula, and a spin axis.
  In the Results tab, plot displacement and stress along their axes, or as radial, hoop and
  axial values.
- **Cylindrical fixture** (Advanced mode, 3D). Pick a round face. For each direction (radial,
  round the axis, along the axis) choose free, fixed, or a set movement (mm, or degrees round
  the axis). The reactions are listed in those directions too.
- **Error estimate** (a guide; it changes no result). Every run now estimates how far the
  stresses are from a smoothed stress field (the Zienkiewicz–Zhu method). In Advanced mode the
  plot "Error estimate (%)" shows where the mesh is too coarse, with one line such as
  "Estimated overall error: 4 %". When the error is high, a hint says where, and the button
  **Refine the mesh here** adds a local mesh control there (you can undo it). The hint also
  shows in Simple mode when the overall error is over 10 %.
- **Design study** (Advanced mode). Run one setting over a range of values: a load or
  fixture value, the material, or the mesh size. Type from / to / number of runs, or a list.
  The runs go one after another, with progress and Cancel. A table shows the largest stress,
  the largest movement, the smallest factor of safety and pass/fail for each run, with a
  graph. Click a run to see it in the 3D view, open several in Compare, or export the table to
  CSV. Only the set-up and the table are saved. If you change the model after a run, the
  table says it is out of date.
- **PDF report.** The new **PDF** button in the top row opens the report window: title,
  author, company, notes, an optional company logo, and the plots you want. **Save as PDF**
  writes a report with a title page, the set-up (with a picture of each fixture and load), the
  mesh, the results with pictures, the checks, the design study table and your notes. The
  report uses your display units.
- **Smaller changes.** A half-written autosave left by a crash is never offered as a recovery
  copy, and old leftovers are cleaned up. Two unused settings were removed.
- **Project files:** projects saved by 0.9.2 use file version 8. 0.9.1 and older projects
  open as before. 0.9.1 cannot open a project saved by 0.9.2.

### Accuracy in 0.9.2

No existing result changed. The new features were checked against known answers (details in
`docs/BENCHMARKS.md`):

- **Spinning disc** (rotating solid disc, Timoshenko & Goodier): radial and hoop stress
  within 0.4 % on the coarsest mesh and within 0.1 % on the fine mesh, in plane stress,
  axisymmetric and 3D.
- **Linearly varying pressure** (a beam bent by a pressure that grows along it): exact
  (0.0000 %) in 3D and 2D.
- **Thick tube with a cylindrical fixture** (Lamé): hoop stress at the bore within 0.1 %,
  radial stress within 1.2 %, bore movement within 0.02 %, torque within 0.002 %.
- **Error estimate:** the estimate falls as the mesh is refined, and on test cases with a
  known answer it is between 0.8 and 1.25 times the true error (on the finest meshes about
  1.0). On very coarse high-quality meshes it can over-estimate (up to about 2 times), which
  errs on the safe side.

## What is new in 0.9.1

These are the fixes from your list after trying 0.9.0.

- **Top row:** shows only the file name. The window title still shows the version.
- **Work tree:** always the see-through panel over the view. Click the small arrow (or press
  **T**) to fold it to a strip at the left edge. Fixtures and loads show the same icon as in
  the toolbar menus. A single click flashes the item (its faces and its study manager cell).
  A double-click opens it: Mesh opens the mesh editor, Material opens the Materials tab at the
  assigned material, Results opens the Results tab, Part opens Properties.
- **3D view:** the X, Y, Z axes sit just right of the work tree. New ◀ ▶ buttons under the
  colour scale step through the plots (one pair for all panes in Compare).
- **View cube:** the face names are printed on the faces and turn with them; they fade as a
  face turns away. A click on the cube (or Ctrl+1 to Ctrl+7) turns the view and fits the
  whole part. Every view change now glides in about 0.3 s; any click stops it. Switch it off
  in Settings: **Smooth view changes**.
- **Study manager:** fold it to a thin bar with the small arrow or **M**. Linked cells are
  joined by a coloured arrow from the study you dragged from to the study you dropped on, and
  get a matching coloured edge.
- **Results tab:** von Mises stress, total displacement, factor of safety and mesh quality are
  always first and ticked, in Simple and Advanced mode. Other plots are in folding groups
  (Stress, Displacement, Strain). Less-used sections start folded.
- **Materials tab:** each category has its own grey band.
- **S box:** shows your pinned commands, then your last five commands, each with its key.
- **Keys and mouse:** a new tab in Settings. Change any key or mouse button, search, reset,
  set the wheel direction and the rotate, pan and zoom speeds, and print a key list. Choose a
  profile: SimpleSim, SolidWorks-like, Fusion-like or Ansys-like. On the first start you are
  asked which program you are used to.
- **New keys:** T folds the work tree, M folds the study manager, Ctrl+M Measure,
  Ctrl+Shift+F adds a fixed support, Ctrl+Shift+L adds a force, Ctrl+Shift+M makes the mesh.
- **Project files:** projects saved by 0.9.1 use a new file version (it remembers which way a
  link goes). 0.9.0 projects open as before. 0.9.0 cannot open a project saved by 0.9.1.

## What is new in 0.9.0

- **Windows zip, more complete.** The zip has a "Read me first" text file, the release
  notes, the Gmsh source code, and an update file.
- **Update file.** Double-click **Update SimpleSim.cmd**. It asks each time whether you
  want the newest release or the latest build. Before version 1.0 there is no release, so type
  **2** (latest build). It then asks once more before it replaces
  the program files.
- **Autosave and crash recovery checked.** Automatic tests and a written hand-check list
  confirm that recovery copies are saved, offered, restored and removed as expected.
- **Crashed work is never overwritten.** If a recovery copy is still waiting for your
  answer, the next recovery copy gets a new name. The old copy stays.
- **Restore question shows the project name** as you typed it.
- **High quality meshing about 9 times faster.** Gmsh smooths only the badly shaped curved
  elements now. A bracket with 475 000 unknowns meshes in about 5 s, not 41 s. The mesh is a
  little different, so results with high quality elements can move slightly. In the
  benchmarks they move by up to 0.8 %. Every benchmark stays inside its accuracy band. Draft
  meshes do not change.
- **Some steps of a run are faster.** The results do not change.
- **New text font.** SimpleSim draws its text in Roboto, a font whose licence fits the GPL.
  The old built-in font did not. The text looks a little wider. All labels still fit.
- **About SimpleSim.** The Help window has an **About SimpleSim** page. It shows the version,
  the build date, the licence, the Gmsh version and the licences of the other libraries.
- **Version in the title bar.** The window title shows the version and the file name, for
  example "SimpleSim 0.9.0 – Bracket.ssim".
- **Third-party licences list.** The zip holds `THIRD-PARTY-LICENSES.txt`, the licences of
  the libraries SimpleSim uses.
- **Moment balance check.** The checks after a run say whether the moments balance.
- **Iso lines in 2D studies.** The Iso / clip panel of a 2D study has **Lines at the level**.
- **Hot spots: largest or most negative.** For plots that can be negative, you can choose
  which end of the list to see.
- **Plot menu fits the study.** Only the plots that suit the study are listed.
- **More tooltips.** More buttons show a short tooltip, with "F1: learn more".
- **Section view details.** A cut face shows the mesh lines. Wireframe shows the cut face.
  Pins that are cut away are hidden. The flat 2D view shows the symmetry axis.

## Not in this release

The plan after 0.9.6 is below. The order can change after your comments.

- **Next:** one more 0.9.x release, before 1.0. You decide what is in it.
- **Later:** welds, natural vibration modes, buckling, heat (thermal) and thermal stress,
  nonlinear behaviour and contact, and fluid flow (CFD).

## Known limits

- **Shells and beams:** 3D studies only. Beams cannot be joined to solids. No buckling check: a
  thin part that is pushed on can fold long before its stress is high. No iso or clip plots. No
  standard steel profiles, and no middle surface made from a thin solid by itself.
- **Shells and beams:** no shear and moment diagram (for drawn beams use **Graphs along a
  beam**). With only shells and beams you can keep points on the plot, but the tool for values
  along a line does not work. No fine models.
- **Adaptive meshing** refuses draft shells. Set the shells to High quality.
- **Adaptive meshing of solids** can stop just above the target error, with the message that no
  area is left that a finer mesh would improve. Look at the error that it shows.
- **One shell part with two thicknesses** moves too much where the two meet at a corner: up to 40 %
  in our tests. From about 10 % on, a note tells you the estimate. Two parts with a joint are more
  exact (up to 6 %) if the lid ends at the wall. If a thick lid goes beyond a thin round wall, they
  move 9 % to 15 % too much. From about 10 % on there is a note.
- **A sheet that goes only a little way into a solid** (less than 1.5 sheet thicknesses) moves too
  much, up to 27 % in most of our tests. From about 10 % on there is a note for flat and evenly curved
  walls. There is no note if the edge has a step, if more than one edge of the sheet is inside the
  solid (a rib in a corner: up to 38 %), or if the wall has an S shape. The note can also come a little early: for one U shape it
  said 10 % where 8 % is real. Draw it to the surface, or at
  least 1.5 thicknesses deep. With draft elements draw it to the surface: deeper walls moved up to
  17 % too little, and there is no note. A sheet that leans by more than 30 degrees against a solid
  moves 9 % to 37 % too much, also if it ends at the surface; use a solid there.
- **Old projects with a sheet inside a solid:** run them again. A sheet wall in two blocks, or longer than
  its block, moved up to 45 % too little before (up to 80 % with draft shells and large elements). This is
  corrected. From 1.5 thicknesses on, with elements of 5 mm and 8 mm, flat walls in one or two blocks,
  or up to twice as long as their block, now move 1 % to 11 % less than a solid (draft shells 2 % to
  18 % less). The wall longer than its block, pushed along itself: 8 % to 13 % less (draft 11 % to
  19 %). If a joint that you renamed or changed is not found any
  more, the run stops and tells you to switch it off.
- **A sheet inside a solid that leaves it through a side** where the sheet has no edge or joint (round
  or slanting walls, a pocket or a hole below the wall): the movement was 20 % too small to 22 % too
  large in our tests with elements of 5 mm and 8 mm (draft shells or elements of 25 mm: up to 26 % too small),
  without a note in some cases. Use a solid if the movement matters.
- **A wall drawn as more than one face that goes on beyond its block**, with the line between two faces near
  the place where it leaves the block: it moved up to 43 % too much in our tests, also flat walls. Draw the
  wall as one face there, or use a solid.
- **A rib with two or three edges 1.5 thicknesses or more inside a solid** moved 23 % to 39 % less than a solid in
  our tests (draft shells up to 49 % less), without a note. Draw it only to the surface of the solid.
- **A sheet with only a part of its thickness on a solid** (its middle is outside the side of the block)
  is held too much: it moved 40 % to 76 % less than a solid when it ends at the surface, and up to
  45 % less when it goes half a thickness in. Use a solid there.
- **A T joint of shells** (one sheet stands on another one). Large elements make the movement less
  exact. From about 10 % on there is a note, but some cases of 10 % to 14 % have none. With two parts
  and elements of 30 mm or more, the note often shows although the movement is right. Very small
  elements do not solve this: the shells then moved 16 % to 24 % more than a solid in our tests. If the
  movement matters, calculate the parts as one solid.
- **Shells with a U shape or ribs on a solid block** moved 17 % to 27 % more than one solid in our
  tests when pushed down. There is no note. Use one solid if the movement matters.
- **Draft shells at a fold** show too little stress: 20 % with the automatic mesh in our tests, up to
  half with large elements. A note tells you the estimate. Where a sheet is held, draft shells show
  too little stress too (about 15 %), without a note. Use High quality.
- **Some bracket shapes on a solid block** move too much: a foot thicker than the upright, or less
  than 90 degrees between the legs. Our tests with a 3 mm upright gave 10 % for a 5 mm foot, 14 %
  for 6 mm and 24 % for 8 mm. An angle of 60 degrees gave 11 %, 45 degrees 21 % and 30 degrees
  47 %. The results have a note. Use a solid for such a bracket if the movement is important.
- **Twisted open beam sections** (I, channel) held at an end: the extra stress there is only
  estimated, and warned about.
- **Fine models:** 3D studies with one part and no connectors only. They do not work in 2D
  studies or with assemblies. They do not work with soft springs. The box has its sides along
  X, Y and Z. The fine model uses the same CAD shape as the full study.
- **Fine models:** a passed cut check is no proof that the answer is right. The PDF report has
  no section on fine models. A design study does not run them.
- **Assemblies:** 3D studies only. There is no contact and no friction. A study with several
  parts or a connector cannot use split lines, and has no welds.
- **Measure** reads one part at a time. It cannot measure from one part to another.
- **Very big models** may not fit in the memory of your computer. SimpleSim then says
  "too big for the memory on this computer" and suggests a larger element size.
- **Only one processor core** does the meshing, the building of the equations, and the
  stress calculation after the solve. The solve uses all cores.
- **Draft 2D results are less exact.** At the default size, the draft 2D mesh gives results
  about 14 % off in two tests: NAFEMS LE1 and the plate with a hole.
- **Some reference sources are not yet checked.** Some book references are still marked
  "to be checked". Some material values are typical values, marked "to be checked" in
  each material's source note. Check a material value against its source before you rely
  on it.
- **A typed element size** does not make the mesh finer near a hole by itself.
- **A section cut of a spun (axisymmetric) result** has no coloured cut face.
- **Compare** has no Max/min pins and no section slider of its own.
- **Iso lines** are drawn only on the flat 2D view. They are not drawn on the deformed or
  the spun view.
- **Large meshes:** the window may pause for a moment when you move the iso slider or
  open a Diagram.
- **AI runs:** if a run the AI asked for is waiting, and the current run is stopped or
  fails, the waiting run is lost.
- **AI split suggestions:** if an AI program suggests a split while a mesh is being made,
  the window may stop until the mesh is done.
- **Restored projects** show "Untitled*" in the title bar.
- **AI setup steps** are not yet checked against the current Claude instructions.
- **Sharp corners** are not looked for at the borders of loads, at borders between two
  sliding faces, or on the axis of an axisymmetric shape.
- **Exported files** (CSV and VTU) carry no mark on a stress that is not reliable because of
  a sharp corner.
- **Splits** are removed when you import a changed CAD file.
- **Error estimate** is a guide. On very coarse high-quality meshes it can show a larger
  error than the true one. On a part only one element thick it can show a smaller one.
- **PDF report from the command line or the AI** has pictures only when the SimpleSim
  program is in the same folder.

## How to report a problem

1. Go to the [issues page](https://github.com/jodonnell-me/SimpleSim/issues) on GitHub.
   You need a free GitHub account. Click **New issue**.
2. Write the steps you took, one step per line.
3. Write what you expected, and what happened instead.
4. Write the version: 0.9.6.
5. If you can, attach the project file (`.ssim`) or a picture of the screen.
   Remove any private information first. Anyone can read an issue.
