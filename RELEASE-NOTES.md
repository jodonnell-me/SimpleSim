# SimpleSim 0.9.1 (test release)

This is a test release. Please try it. Tell us what goes wrong. The list of known limits
is at the end of these notes.

## What SimpleSim can do now

### Set up the model

- Open a STEP or IGES CAD file as a part. Or start a new, empty project.
- Choose a material. There are 32 built-in materials. You can also make your own.
  Orthotropic materials are supported. Their stiffness differs by direction, as in wood.
- Add fixtures. A fixture holds the part in place. Kinds: fixed, roller, hinge, set
  movement, and elastic support (springs). Fixtures can hold faces. Fixed and set movement
  can also hold edges of a 3D part.
- Add loads: force, pressure, gravity, torque, bearing load, and remote load with a mass.
  Torque, bearing load and remote load work on 3D parts only.
- Group faces into face groups.
- Measure areas, lengths, angles, volume and mass.
- Cut the part with a section view, to see inside it.
- Simple mode shows the common tools. Advanced mode shows all of them.

### Mesh

- SimpleSim makes the mesh for you. Choose **Draft** (fast) or **High quality**.
- Change the overall size with the size slider.
- Make the elements smaller in one area with a local mesh control.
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
- Export to ParaView (VTU), to CSV, and to a PNG picture.

### Studies

- Several studies in one project. The study manager shows them all.
- Compare two to four studies side by side.
- Duplicate a study.
- Share the material, mesh, fixtures or loads between studies, or copy them.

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
- Eight examples are ready to run. Each one opens as a new copy, with a short guided tour.
- The help window has pages for each part of the program, with a search box. Press **?**
  or **F1**.
- Hover over a button to see what it does. Press **F1** to open its help page.
- If SimpleSim stops by accident, it offers to restore your last work the next time you
  start it.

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
  want the newest release or the latest build. It then asks once more before it replaces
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

The plan after 0.9.1 is below. The order can change after your comments.

- **0.9.2:** load by equation. Centrifugal load (a spinning part). Local coordinate systems.
  Cylindrical fixtures. An error estimate plot, which shows where the mesh is too coarse. A
  design study, which runs one setting over a range of values. A PDF report.
- **0.9.3:** adaptive meshing, with a convergence graph. Split lines, for a load or a
  fixture on part of a face.
- **0.9.4:** assemblies. Parts bonded together. Connectors: bolts, pins, springs, welds and
  rigid links.
- **0.9.5:** submodelling, which models one area finely.
- **0.9.6:** shells and beams.
- **Later:** natural vibration modes, buckling, heat (thermal) and thermal stress,
  nonlinear behaviour and contact, and fluid flow (CFD).

## Known limits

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
- **Restored projects** show "Untitled*" in the title bar.
- **AI setup steps** are not yet checked against the current Claude instructions.

## How to report a problem

1. Go to the [issues page](https://github.com/jodonnell-me/SimpleSim/issues) on GitHub.
   You need a free GitHub account. Click **New issue**.
2. Write the steps you took, one step per line.
3. Write what you expected, and what happened instead.
4. Write the version: 0.9.1.
5. If you can, attach the project file (`.ssim`) or a picture of the screen.
   Remove any private information first. Anyone can read an issue.
