# Changelog

All notable user-visible changes. Newest first.

## v0.9.6 — shells and beams
- **Shells (#362 to #364, #371).** A thin part can be calculated as a surface with a thickness.
  Make one from picked faces of a thin solid (the thickness is measured and can be changed), or
  import a STEP or IGES file with surfaces. Sheets that touch are joined by themselves, and each
  joint is in the work tree. Shells start at high quality, and the automatic mesh is finer at held
  edges of curved sheets.
- **Beams (#361, #365, #371).** Tubes, bars and profiles can be drawn point by point or read
  from the lines of a CAD file. Sections have typed sizes. A beam end can be a hinge
  (Advanced mode).
- **Deleting and leaving (#371).** Beams can be deleted from the work tree, unless a load, a
  fixture, a hand-made joint or a design study uses them. Leaving a half-drawn set of beams asks
  "Keep the beams you are drawing?".
- **Together (#366, #368).** Beams with shells and shells with solids work in one study, bolts and
  pins go through holes in shells, and beams with solids are refused.
- **Pressure on a curved or folded sheet (#365).** The pressure acts on the side of the real sheet
  that it pushes on, wherever the drawn surface is. Parts that are joined edge to edge count as one
  closed shape. A force per area with a direction keeps exactly that direction. Advanced mode shows
  a note when the load differs by more than 1 % from the pressure times the drawn area.
- **Limits (#367).** Below about 10 times (size against thickness, or length against section height)
  a run warns; below about 3 times it stops. Warnings also tell where the stress can be higher than
  shown (twisted open beam sections held at an end) and where thin-walled tube corners give way.
- **Adaptive meshing and design studies (#369, #370).** Adaptive meshing refines shells at high
  quality; it refuses draft shells. A design study can vary the thickness of a shell and the sizes
  of a beam section.
- **Command line and AI tools (#373).** Both can import surfaces and lines, make shells, draw
  beams, set sections and read the results; the report shows shells and beams.
- **Result screens for shells and beams (#372).** Sheets are drawn with their thickness and show
  the higher of both sides; Advanced mode adds a list with the top, the middle and the bottom.
  Beams are drawn with their real cross-section, coloured by the result, also bent. Advanced mode
  adds graphs of pull, shear, bending moment and torque along a beam. The warnings of the run are
  in the Results tab, and the report has pictures, values and (made in Advanced mode) the graphs.
- **Examples, tours and help (#374).** Two new examples, "Sheet metal bracket" (a shell) and
  "Small tube frame" (beams), each with a short tour; Help pages on shells, beams, the graphs and
  the limits; version 0.9.6.
- **Project files.** File format 12: projects made with 0.9.5 and earlier open as before. Projects
  saved by 0.9.6 do not open in 0.9.5.
- **Not in this version.** Beams joined to solids, buckling, the automatic middle surface of a thin
  solid, standard steel profiles, and iso or clip plots for shells and beams. No shear and moment
  diagram in a study with shells or beams, and no fine models. In a study with only shells and
  beams you can keep points on the plot, but the tool for values along a line does not work. The extra stress of a twisted open beam section at a held
  end is only estimated.
- **Known limits.** Some bracket shapes on a solid block move too much: a foot thicker than the
  upright, or less than 90 degrees between the legs. Two shapes are about 10 % too high (foot 5 mm
  and upright 3 mm; 60 degrees). Others are 14 % (6 and 3 mm), 24 % (8 and 3 mm), 21 % (45 degrees)
  and 47 % (30 degrees) too high. The results have a note. One shell part with two thicknesses at a
  corner can move up to 40 % too much; from about 10 % on there is a note. Where one sheet stands on
  another one, elements that are too large make the movement less exact; from about 10 % on there is a
  note too. With very small elements such shells can move more than the real part (16 % to 24 % in
  tests, without a note of its own). A sheet that goes less than
  1.5 times its thickness into a solid moves too much, and draft shells show too little stress at a
  fold; from about 10 % on there is a note. With draft shells there is no such note where a sheet is
  held, or for a wall that goes deeper into a solid. A sheet that leans by more than 30 degrees
  against a solid moves too much, also without a note. Adaptive meshing of a solid can stop just above
  the target error (#381).
- **Fixed: sheet walls inside more than one block, or longer than their block (#366). Results
  change.** A sheet wall that went one thickness or more into two blocks, or beyond the end of its
  block, moved up to 45 % too little (up to 80 % with draft shells and large elements). Two joints
  held the same place, one of them also beside the block, where there is nothing. And where two
  blocks touch, the wall got joints that it should not have. Joints of old projects are
  searched again when you open them, and results of studies with a sheet inside a solid are out of
  date: run them again. A joint that you renamed or changed and that is not found any more stays in
  the list; the run stops and tells you to switch it off.
- **Fixed: a possible crash while meshing.** SimpleSim could close without a message when no good
  curved elements could be made for a part. Now the run goes on with a note, or stops and says what
  to do: a smaller element size, or draft elements.
- **Help** pages now show numbered steps as a list.
- **Update file in the zip.** It now says to choose 2 (latest build). Option 1 (newest release) does
  not work before version 1.0, because there is no release yet.

## v0.9.5 — fine models (2026-12-23)
- **Fine models (#353 to #358).** A fine model is a small area of a part with its own much finer
  mesh. It moves at its cut faces as the full study moved there. Make one with **Look closer
  here** on a hot spot or on picked faces, or with **Add fine model** in the menu of a study.
  Drag the sides of the box. Loads and fixtures in the area apply by themselves and are changed
  only in the full study. Advanced mode adds typed box sizes, the mesh size and the limit of
  the cut check.
- **Fine model results (#358).** The area shows in colour and the rest of the part in
  see-through grey. A table compares the full run and the fine model; **Side by side** shows
  both with one colour scale. A cut check compares the stress on the cut faces. Above 5 % it
  warns, colours the failing faces magenta and offers **Make the area larger**. The results
  stay visible.
- **Out of date.** A change to the full study marks its fine models "Out of date". A study set
  to draft quality is run again at high quality, for the fine model only.
- **Command line and AI tools (#359).** Both can add, change, run and delete fine models and
  read their results. The AI assistant can suggest a fine model run; it waits for **Apply**.
- **Limits.** 3D studies with one part and no connectors only. No 2D studies and no
  assemblies. A passed cut check is no proof that the answer is right. No section in the PDF
  report.
- **Time and memory.** No time is saved on small parts. On one larger block with three holes, a
  full run and three fine models took 25 s and 1 GB; one full run with an equally fine mesh at
  the holes took 58 s and 8.3 GB.
- **Project files (#353).** File format 11: projects made with 0.9.4 and earlier open as
  before, and their results stay valid. Projects saved by 0.9.5 do not open in 0.9.4.
- **Example and help (#360).** A tenth example, "Look closer at a hole", with a tour; a Help
  page on fine models; version 0.9.5.

## v0.9.4 — assemblies (2026-12-23)
- **Fixed: factor of safety when the parts of an assembly have different yield strengths.** At a
  point or along a path, the value shown was the von Mises stress in MPa, not the factor of
  safety; please read again any such value from the first 0.9.4 build. The factor of safety
  plot was greyed out for these assemblies and now shows, also in Compare. The values per part
  in the table and the report were right.
- **Project files can hold assemblies (#337).** Several parts in one 3D study, moved parts,
  joints, connectors and a material per part. Projects made with 0.9.3 and earlier open as
  before, and their results stay valid. Projects saved by this version do not open in 0.9.3.
- **CAD files with several solid bodies can be read (#338).** Each
  body becomes a part; parts can be moved, turned and put face on face; a changed file is
  matched body by body.
- **Joints are found automatically (#339).** Faces of different
  parts that touch, or are closer than the gap limit, get a joint; parts that go too deep into
  each other, and parts that nothing holds, stop the run with their names.
- **Parts on screen (#346).** A file with several bodies opens a tick list; another import adds
  its part beside the others. The work tree has a Parts folder (tick per study, eye, material).
  Right-click a part to hide it, make it see-through, show only it, move it (typed values or
  face on face) or give it its own material (or drop a material on it). An exploded view slider
  moves the parts apart on screen only. Replacing the file of an assembly shows which body
  becomes which part and asks where that is not clear. A part that nothing holds is named, and
  a click selects it.
- **Joints and connectors on screen (#347).** The work tree of an assembly has Joints and
  Connectors folders. A joint can be renamed, set Bonded, Sliding or Not joined, switched off or
  added by picking faces; the gap that counts as touching can be typed (Advanced). Bolts are
  picked on the round edges of the holes, with a size suggestion, "Same bolt in all equal
  holes" and a tick that makes a Bonded joint Sliding in the same undo step. Pins, springs and
  rigid links are picked on faces (Advanced).
- **Assemblies, corrections before release (#346 to #350).** Fixture, load and mesh editors pick
  on every part and keep their part when opened again; Measure works on every part, one at a
  time; the mesh estimate counts all parts; exports say which part each node is of; the report
  names the part of fixtures and loads; "Run all" waits while joints are being found; redo after
  an automatic joint gives back exactly the undone state; a turning angle left out by a command
  or AI tool stays as it is.
- **Results of assemblies (#348).** Results move with their parts in the exploded view, hidden
  parts are hidden, and "Show results for" limits the plot, the colour scale and the highest and
  lowest values to one part. The Results tab lists the values per part, the forces in joints and
  connectors, the check of pins and bolts with its formula, where the stress is not reliable and
  every note. The PDF report gets the same sections for an assembly; a report of one part is as
  before. "Refine the mesh here" and clicks on a fixture work on every part.
- **Assemblies from the command line and from AI tools (#349).** Importing chosen bodies,
  the parts of a study, typed and face-to-face placement, a material per part, the gap limit,
  joints, all four connectors, replacing a CAD file with a chosen body mapping, and the
  results per part, joint and connector. Face numbers need the part when a study has several.
  The joints are found again after every change. A material with the same name and values as
  one in the project is used again instead of being added twice. A command-line project or
  tool import into a study that has a part now adds the new part beside it, as the app does.
- **Studies with several parts are solved (#340).** Each part has its
  own material. Bonded parts share one mesh where they touch and then give the same result as one
  solid; elsewhere two meshes are tied by calculation and the results name the joint and its gap.
  Sliding joints have no friction and say where they pull. No part of a contact stays unjoined
  without a note, however small it is.
- **A material direction turns with its part (#340).** Typed or picked: when a part of wood or
  another material that is stiffer in one direction is turned, its directions turn too, and the
  texts say where they point now. Parts that are not turned are as before.
- **Rigid links, springs, pins and tightened bolts (#341, #342, #343).** Results give
  the forces in each, and for pins and bolts a factor of safety against yield with its formula. The
  force typed for a bolt is the force in it when all bolts are tightened and nothing else loads
  the parts. Contact is not calculated; the results say what that leaves out, and when the head
  or nut hangs over an edge.
- **Adaptive meshing with several parts (#344).** All parts are refined together; the edges of
  joints and the areas at connectors are left out of the target and named. 2D, split lines and
  design studies with several parts are refused with a clear message.
- **The bracket example of the command line is solved in a test (#68).**
- **Example and help (#350).** A ninth example, "Bolted bracket" (a steel bracket bolted to
  an aluminium plate), with a tour; Help pages on parts, joints and connectors with their
  limits; version 0.9.4.

## v0.9.3 — better meshes, loads on part of a face (2026-12-22)
- **Split lines: a load, a fixture or a finer mesh on part of a face (#327).** A face can be
  divided by a plane cut (flat and round faces), a circle, a line between two points or an
  offset from an edge (flat faces), and an edge of a 2D shape by a point at a distance or at
  a percentage. The shape of the part does not change, and a part without splits gives
  exactly the same mesh as before. The mesh, the 3D view, the 2D shape, the pictures of the
  report and the Measure tool all see the pieces. A split that does not divide a face is
  refused with the reason.
- **Split lines in the window (#330).** Right-click the Part row ("Split a face…", or "Split an
  edge…" in a 2D study), or use "Split this face…" in a load or support editor (what you have
  typed there is kept). The 3D view draws the new lines as you type. A "Split lines" folder
  below the part lists them (Edit, Rename, Delete, all undoable); it shows only when there is a
  split. Loads and supports that would be left without faces are named before you confirm.
- **Split lines and adaptive meshing from the command line and MCP (#333).** New script steps
  and MCP tools add, change, delete and list splits and set adaptive meshing and the design
  study's switch; you give only the split, the pieces are worked out. In the Agent tab a split
  is a suggestion that waits for Apply.
- **Adaptive meshing in the window (#331).** A tick box "Improve the mesh automatically" in the Mesh editor
  (limits in Advanced mode); progress shows the pass number; a warning and a mark on the model
  wherever a sharp corner makes the maximum stress unreliable (the PDF report gives the place in
  words, with its coordinates); a
  "Convergence" group with a graph and a table of the passes; a switch in the design study.
- **Fixes from review (#330, #332).** Hot spots, the design study graph, MCP replies and "Ask
  AI" also say when a stress is not reliable; a displacement component is not marked. "Split
  this face" on a face that is already split keeps the right pieces picked. Exported CSV and
  VTU files carry no mark.
- **Fixes (#330, #332).** A tall editor scrolls instead of being cut off; split lines have an
  icon in the tree; an axisymmetric support saved by an earlier version that does not hold the
  part along the axis now says so on every run, not only when it is opened. The same is now
  true of plane stress and plane strain shapes that are not in the XY plane. **Check every
  prescribed movement on such a shape made in 0.9.2 or earlier:** some cases cannot be told
  from a movement that was meant.
- **Coordinate systems in the 2D editors, component plots in more places (#332).** In
  Advanced mode, a 2D force, force per area or prescribed displacement can follow a coordinate
  system (one that lies flat on the shape). The Plot menu has "Component in a coordinate
  system", and the report can include component plots, including radial and hoop ones.
  Fixed: in an axisymmetric study, an "axial" movement typed in the window was saved as a
  movement in Y. A value of 0 then held nothing, and any other value was refused at Run. It
  is now saved as Z. Open such a support, tick axial again and click OK, then re-run.
- **Error estimate steadier on high-quality meshes (#329).** On some meshes a few badly shaped
  spots on the surface raised the estimated error of the whole part (up to 1.24 times the true
  error on a known-answer case); it is now within 5 % of the true error on those cases. The
  percentages you see may change a little. No stress, displacement or other result changes.
- **Adaptive meshing, the calculation part (#328).** A study can improve its own mesh: it runs,
  makes the mesh finer where the estimated error is large (a little coarser where it is
  small), and runs again until the target error, the pass limit or the node limit, in 3D and
  2D, with draft or high-quality elements. On a known answer with a stress peak it reached
  0.17 % true error with 4 200 nodes, where an even mesh of 23 800 nodes still had 1 %. Sharp
  inside corners and the borders of fixtures, where the stress never settles, are found,
  named and left out of the target; the maximum is still shown and marked as not reliable, and
  so is the row of a design study (in its CSV and in the command line and MCP table).
  The command line and MCP show the passes and these messages (the window: #331). Studies with adaptive meshing do not re-run automatically. With
  adaptive meshing off, results are exactly as before.
- **MCP `run_study` and `simplesim-cli export` now also run 2D studies (#328).**
- **Project files are now format 9 (#326).** They can hold split lines (a face divided into
  areas), split points on the edges of a 2D shape, and the adaptive meshing settings. Files
  from older versions open as before, and their results stay up to date. A file saved by
  0.9.3 cannot be opened by 0.9.2.

## v0.9.2 — extra loads and fixtures, design study and report (2026-12-20)
- **Coordinate systems in the window (#303), Advanced mode.** The work tree has a new folder
  "Coordinate systems" (double-click it, or right-click, to make one; double-click a system to
  change it; right-click for Rename and Delete, which says plainly what still uses it). A system
  is made from three points (click corners of the part, or type them), from a face and an edge,
  or from a typed origin and three angles, and a small labelled X / Y / Z triad shows in the
  3D view while you edit it, while it is picked in the tree, and while the open load or support
  editor uses it. Forces typed as X, Y, Z components and Prescribed displacement have a
  "Coordinate system" drop-down; their arrows follow the system. The Results tab has
  "Components in a coordinate system": a displacement or a stress along X, Y, Z, the three
  shears, or radial, hoop and axial about the system's Z axis, drawn like any other plot (3D,
  plane stress and plane strain studies). Simple mode shows none of it. Forces and movements
  along a system in a 2D study can be run, but their editors there do not offer the drop-down
  yet (they open with a plain message instead of dropping the system).
- **Design study: run one setting over a range and compare (#306).** In Advanced mode the
  toolbar has a "Design study" button (next to Compare). The window makes a design study from
  a study, one setting (a load or fixture value, the material, or the mesh size) and its
  values (from / to / number of runs, or a typed list such as `100, 200, 450`; materials are
  a ticked list). Run does the runs one after another in the background ("Run 3 of 7" in the
  progress strip, Cancel stops it: finished runs stay in the table, the rest say Cancelled);
  each run uses a copy of your study, so your own study is never changed. A run that fails
  shows its reason in its row and the others go on. The table lists the value, the largest
  von Mises stress, the largest displacement, the smallest von Mises factor of safety and
  Pass (the smallest factor of safety, yield strength divided by von Mises stress, is at
  least 1), all in your display units. If you change the study after a run, the table says
  "These results are from before a change - run again" and cannot be shown or compared
  (project files are now format 8, older tables read as out of date). A graph shows any column against the value. Click a run number to see that run
  in the 3D view, tick two to four runs and press "Open in Compare" to see them side by side,
  and "Export CSV" writes the table (in display units, with the units in the header). Only the set-up and the table are saved;
  the full results of the last 12 runs stay in memory and a run is made again when you click
  or compare one that is not. Also `simplesim-cli design <file.ssim> <name> [--csv out.csv]`
  and the AI tools `run_design_study` (the app's live connection suggests it; Apply starts
  the runs).


- **PDF report (#307).** The new Report button in the top row (PDF icon) opens a window with
  the title, author, company, notes, the plots to include (von Mises stress, displacement and
  factor of safety are ticked) and an optional company logo (PNG or JPEG, remembered for every
  project). "Save as PDF" writes a real PDF file: a title page, the set-up (part, material,
  fixtures and loads, each with a picture), the mesh (type, counts, quality, the error
  estimate when there is one, picture), the results (each ticked plot with its smallest and
  largest value, drawn from the view you have now), the solve checks (pass or warning), the
  design study table and graph, and your notes. The texts and ticks are saved with the
  project and are undoable. `simplesim-cli report file.ssim out.pdf [--study name]`,
  `simplesim --report out.pdf file.ssim` and the AI tool `write_report` make the same
  report without a window (pictures drawn from the isometric view). New library: krilla
  (MIT OR Apache-2.0) and its helper crates, listed in `THIRD-PARTY-LICENSES.txt`.
- **Editors for load by equation, the centrifugal load and the cylindrical fixture (#304).**
  The Pressure editor and the new **Force per area** (in the Load menu) take a **formula**
  such as `0.1 + 0.02*z` as well as a number, in 3D and 2D. A typing mistake shows at once
  under the box ("Unknown name 'q'. Use x, y, z or r. (character 7)"), with the smallest and
  largest value on the picked faces or edges, and the picked faces or edges are coloured by
  the formula while the editor is open. In Advanced mode a drop-down chooses the axes the
  formula uses (global, or a coordinate system). The new **Centrifugal load** (Load menu,
  Simple mode, 3D and 2D) takes the speed in rpm (rad/s shown beside it) and the axis from a
  round face or round edge, or global X, Y or Z; the angular acceleration is Advanced only.
  In a 2D study an axisymmetric part spins about its symmetry axis (no acceleration) and a
  plane study spins about an axis square to the shape through a point you type (it starts in
  the middle of the shape); a curved arrow or the axis line shows it in the flat view. The new
  **Cylindrical fixture** (Fixture menu, Advanced mode, 3D) holds a round face radially,
  round the axis and along the axis, each Free, Fixed or a set movement. Each has its own
  icon in the menus and the work tree, a symbol in the 3D view, and tooltips. Until the
  solver learns these kinds (#300, #301) a run stops with a plain message, as before.
- **Load by equation and spinning parts are solved (#300).** A pressure or a force per area
  whose size is an equation of the position (for example `0.1 + 0.02*z`), and the new
  centrifugal load (a part spinning at so many rpm), now run in 3D, plane stress, plane strain
  and axisymmetric studies instead of stopping with a message. The equation is worked out at
  many points over every loaded face or edge, and the spinning load in every element with the
  part's density. A plain number typed as an equation gives exactly the same result as the
  number. In a 2D study the spin axis must be square to the plane (or, axisymmetric, the axis
  of symmetry, without speeding up); otherwise the run stops with a plain message. Five new
  benchmarks compare against textbook answers: a bar bent by a pressure that grows across its
  end (exact), and a spinning disc in plane stress, axisymmetric and 3D (within 0.4 % on every
  mesh).
- **Error estimate plot and "refine here" hint (#305).** Advanced mode has a new plot,
  "Error estimate (%)" (Results tab, under Mesh quality, and the Plot menu), drawn per element
  with the line "Estimated overall error: N %". When the overall error is above 5 % (Simple
  mode: above 10 %) the Results tab says "The mesh may be too coarse near the highlighted
  faces (estimated error 12 %)." Pointing at it or at the button highlights those faces (edges
  in a 2D study) in the 3D view. The button "Refine the mesh here" adds a finer local mesh
  size on them (one undo step); run again to see the effect. A run from an older version
  says "Run again to see the error estimate." The estimate is a guide; it changes no result.
- **Error estimate: element values relative to the part's stress level (#302).** Each
  element's error is now its stress error as a percentage of the part's overall stress
  level, so it no longer depends on how many elements there are or how the mesh is graded
  (it could read over 100 % before). The overall figure is unchanged.
- **0.9.2 file format 7 (#299).** Projects can now hold the set-up for the 0.9.2 features:
  your own coordinate systems (made from three points, a face and an edge, or a typed origin
  and angles), a pressure or a new "force per area" load whose size is an equation of the
  position (for example `0.1 + 0.02*z`; a typing mistake gives a plain message such as
  "Unknown name 'q'. Use x, y, z or r."), a centrifugal load (a spinning part, in rpm, about a
  round face or edge, a global axis or a coordinate system), a cylindrical fixture (radial,
  round the axis and along the axis, each free, fixed or a given movement), forces and set
  movements along a coordinate system's axes, design studies (one setting run over a range
  of values, with a results table) and the PDF report's title, author, company, notes and
  plots. All are undoable and reachable from the AI connection (new tools
  `add_coordinate_system`, `add_design_study`, `set_report_settings`, new kinds in
  `add_load` and `add_fixture`) and the command line (`run` scripts; `info` lists them).
  The editors and the solving come in the next 0.9.2 changes: until then a run with an
  equation, force per area, centrifugal load, cylindrical fixture or a direction along a
  coordinate system stops with a plain message, so no result changes silently (the
  cylindrical fixture and directions along a coordinate system solve since #301). Projects
  are saved in file version 7; 0.9.1 files open unchanged in meaning.
- **Cylindrical fixture and your own coordinate systems now solve (#301).** A round face can
  be held radially, round its axis and along its axis, each free, fixed or moved by a given
  amount (mm; round the axis in degrees, as a small turn of the face). Forces and set
  movements along a coordinate system's axes now solve too, in 3D and 2D, so those runs no
  longer stop with "not solved yet". The reaction of such a fixture is also given in its own
  directions (for a cylindrical fixture: radial force, turning moment about the axis and
  axial force). Displacement and stress can be read along a coordinate system's axes or as
  radial, hoop and axial components about its Z axis through the AI connection (new tool
  `result_component`) and the command line (`results … component:stress:hoop`); the plots
  and editors in the app come with the next 0.9.2 changes. New accuracy checks against the
  Lamé thick cylinder and a turned-cube test (docs/BENCHMARKS.md, section 11).
- **Error estimate, behind the scenes (#302).** Every run now also works out how far the
  stresses are from a smoothed stress field (the Zienkiewicz–Zhu method), element by element,
  with one overall figure ("Estimated overall error: 4 %"). It is a guide to where the mesh
  is too coarse and changes no result. The plot, the "refine here" hint and its button come
  in the next step (#305); for now the field can be read through MCP and the command line as
  `error_estimate` ("Error estimate (%)"), and the line chart along a path lists it too.

## v0.9.1 — fixes from trying 0.9.0 (2026-12-20)
The owner's fix list from trying 0.9.0 (owner decisions 2026-12-20). Projects saved by 0.9.1
use file format 6 (studies remember which way a link goes); 0.9.0 files open as before.
- **Study manager: coloured link arrows (#275).** Linked cells are now joined by a coloured
  arrow that points from the study the cell was dragged from to the study it was dropped on,
  and both cells get an edge in the same colour. Arrows run in the gaps between the studies
  and never cover a cell's text (the studies sit a little further apart for this). Each link keeps its colour (one
  of eight colours that are easy to tell apart, also with colour blindness) while it exists.
  The old "linked" mark is gone; hovering a linked cell still says who it is shared with, and
  now also "Linked from ..." or "Linked to ...". Right-click a cell to unlink, as before.
  Projects are saved in file version 6; older projects open with arrows in study order
  (from the lower study number to the higher).
- **Smooth view changes (#273).** Clicking a face, edge or corner of the view cube (corner
  cube or Space popup) and Ctrl+1 to Ctrl+7 now turn to that view and zoom to fit the whole
  part, like F. Every view change (view cube, Ctrl+1 to Ctrl+7, F, the Isometric and Fit
  buttons, a hot spot's "fly to", and Ctrl+1 to Ctrl+7 or F in Compare, where all 3D panes
  move together) glides there in about 0.3 s, keeping Z up. Any click or drag in the view or
  on the cube stops it at once. New setting "Smooth view changes" in Settings (on by default;
  off jumps at once; older settings load with it on).
- **Key profiles and the first-start question (#280).** Settings, Keys and mouse now starts
  with a Profile drop-down: SimpleSim, SolidWorks-like, Fusion-like and Ansys-like (their mouse
  style and their keys for the things SimpleSim also has). Built-in profiles cannot be changed:
  editing one makes "... (my copy)". Save your own sets under any name, rename or delete them;
  switching with unsaved changes asks "Switching replaces your changes. Save them as 'My keys'
  first?". The first time SimpleSim starts (and once after updating from 0.9.0) it asks "Which
  program are you used to?". If you put rotate on the plain left mouse button, a click that
  barely moves still picks a face and a drag turns the view. The keys of each profile and
  where they come from are in `docs/UI.md`. Picture: `docs/screenshots/0.9.1-first-start-question.png`.
- **Settings: Keys and mouse tab (#279).** The Settings window (gear) has a new tab. A search
  box finds a command or a key; every command is listed in a fixed order (mouse first, then the
  most used keys) with a main and a second key. Click a key button and press the new key (Esc
  cancels); a key that another command uses is refused with a plain message and the old key
  stays. Advanced-only commands carry a grey "Advanced" tag. Each row has Reset, and there is
  "Reset all to SimpleSim defaults". Rotate, pan, zoom and add-to-selection pick their mouse
  button (with optional Ctrl or Shift) from a list; Reverse wheel zoom, Zoom at cursor and
  half-to-double speed sliders for rotate, pan and zoom are below. "Print key list" opens a
  plain page of all current keys in your browser (nothing is sent anywhere). Picture:
  `docs/screenshots/0.9.1-keys-tab.png`.
- **Axis triad and plot buttons.** The X, Y, Z triad now sits just right of the work tree
  (it follows the tree's width, also when folded or when an editor is open) instead of hiding
  behind it. Two small ◀ ▶ buttons under the colour scale step the plot, the same as the Results
  tab and the arrow keys; in Compare one pair under the shared scale steps every pane together.
- **Work tree clicks and icons.** Fixtures and loads in the tree show the same icon as in the
  toolbar menus. A click on an item flashes it for a second: fixtures, loads and face groups
  flash their faces in the 3D view, and their study manager cell (Fixtures, Loads, or Geometry for face groups); Part,
  Material, Mesh and Results flash only their cell. Double-click opens the counterpart: Mesh
  opens the mesh editor, Material the Materials tab with the assigned material highlighted and
  its details open, Results the Results tab, Part the Properties tab. Double-click on a folder
  heading (Fixtures, External loads, Face groups) folds or unfolds it.
- **Top row and work tree.** The title in the top row shows the file name only (with * for
  unsaved changes); the window title keeps the version. The work tree is always the see-through
  overlay (the Overlay/Panel choice is gone; old settings still load). A small arrow folds it to
  a narrow strip at the left edge, and the strip brings it back (key T).
- **Study manager folds to a summary bar (#274).** A small down-arrow at the left of the
  "Studies" heading folds the manager to a thin bar such as "Studies (3) - Active: 2 Bracket
  heavy load" with the active study's status mark, plus an amber mark when any study needs a
  re-run. Click the bar (or press M) to bring it back. The fold is not saved.

- **S box: Recent commands and keys**: before you type, the S box shows your pinned commands, then "Recent" with the last five commands you used (from the toolbar, a key or the S box; a pinned one is not repeated). Recent starts empty at each start. Every row shows its current key on the right.
- **One table for every key and mouse control.** All keys now come from one list (the Settings
  tab to change them follows). New keys: **T** folds or unfolds the work tree, **M** the study
  manager (neither works while you type in a box), **Ctrl+M** opens Measure, **Ctrl+Shift+F**
  adds a fixed support, **Ctrl+Shift+L** a force and **Ctrl+Shift+M** makes the mesh. Toolbar
  menus show each command's key at the right, and tooltips name the current key. Keys must now
  be pressed exactly (Shift+S still opens the shortcut box, as a second key). Ctrl+right-drag
  no longer turns the view (right-drag and middle-drag still do).
- **Materials tab: alternating category backgrounds (#277).** Each starter-material category (Steel, Aluminium, ...) now sits on its own grey band, alternating light and dark grey, so it is clear where a category starts and ends. Text stays easy to read in light and dark mode.
- **View cube names are printed on the faces like stickers** (issue #272). On the corner cube
  and the Space popup cube, "Front", "Top" and the other names now lie on their faces: they
  tilt, turn and shrink with the face as the cube turns, instead of floating flat on top. A
  name fades out as its face turns edge-on and is gone when the face is nearly edge-on. The
  names are larger (the longest fills about three quarters of its face), sharper and darker
  than before. Picture: `docs/screenshots/0.9.1-cube-stickers.png`.
- **Results tab: four fixed plots and folding groups (#276).** Von Mises, Total displacement,
  Factor of safety (with the Safety criterion) and Mesh quality are always listed first and
  ticked at first, in both modes; the cycle runs in that order. Mesh quality now shows in
  Simple mode too. Other plots sit in folding groups (Stress, Displacement, Strain), Simple
  mode has only Displacement and "More in Advanced mode". The ◀ ▶ buttons sit before the
  plot name. Notes, Reactions, Hot spots, Deformed shape and Colour scale start folded.

## v0.9.0 — M9 test release (2026-12-20)
- **README rewritten for users; release notes.** The README now starts with what SimpleSim
  does, how to download and try it, how accurate it is, the AI assistant, updating and
  settings; developer notes are at the end. `RELEASE-NOTES.md` has the plain-English notes
  for the 0.9.0 test release: what it can do, what is new, what is not in it yet, known limits,
  and how to report a problem.
- **New text font.** SimpleSim now draws its text with Roboto (Apache-2.0) and numbers and code
  with Hack (MIT). The old font (Ubuntu) has a licence that does not fit the GPL, so it is no
  longer in the program. The text looks a little wider; all labels still fit.
- **About SimpleSim, and the version in the title bar.** The Help window has a new entry,
  **About SimpleSim** (under Tours). It shows the version, the build date, the licence
  (GPL-2.0-or-later, with the text one click away), the Gmsh version, where the source code is,
  and a searchable list of the third-party parts SimpleSim uses with their licences. The same
  list is the file `THIRD-PARTY-LICENSES.txt`. The window title now reads
  "SimpleSim 0.8.0 – Bracket.ssim" (version, then the file name; `*` for unsaved changes).
- **High quality meshing about 9 times faster.** Gmsh now smooths only the badly shaped curved
  elements, not all of them. A 475 000-unknown bracket meshes in about 5 s instead of 41 s.
  Because the mesh is a little different, results with high quality elements can move slightly
  (in the benchmarks by up to 0.8 %; every benchmark stays inside its accuracy band). Draft
  meshes are not changed.
- **Portable Windows zip, more complete.** The zip now holds "Read me first.txt" (how to start,
  where your settings and recovery copies are, how to update), the release notes, the Gmsh source
  code (`gmsh\gmsh-4.13.1-source.tgz`) and an update file for zip users. Double-click **Update
  SimpleSim.cmd** in the unzipped folder: it asks "1 = newest release, 2 = latest build (less
  tested)" each time, then asks once more before it replaces the program files. It runs only when
  you start it; SimpleSim itself never goes online. Your settings stay in `%APPDATA%\SimpleSim`.
  Every pull request that changes the packaging now unzips the zip into a new folder and tests it.
- **Autosave and crash recovery checked.** New tests stop the program by force and check that
  the spare copy is written, offered at the next start, restored, discarded or removed as
  expected, and that your own file is never written by autosave. A written check list for
  Windows is in `docs/RECOVERY_CHECKS.md`.
- **Crashed work is never overwritten.** If a recovery copy is still waiting for your answer
  (you chose Later) and you open and change the same project again, the new autosave uses a new
  file name. The old copy stays and is offered at the next start.
- The restore question now shows the project name as you typed it, for example
  "Plate with a hole (flat)" instead of "Plate with a hole _flat_".
- **Slightly faster runs, same results.** SimpleSim's own one-core steps of a run (ordering,
  building and adding up the equations, stresses) of a 475 000-unknown model take about 4.6 s
  instead of 5.9 s: the matrix layout is built about 4 times faster, the element matrices are
  added in 27 % less time and the equation order is found 11 % faster. Every result is the same
  to the last digit (all pull-request benchmarks, and the full result file of the bracket at
  475 000 unknowns). Most of the time of a big high-quality run is still Gmsh's smoothing of
  the curved element edges and the solve itself.
- **Where the time goes (for checking speed work):** `simplesim-bench stages --model bracket
  --index 1` (or `--case NAME --size coarse|medium|fine|auto`) lists the time of every step of
  one run: reading the part, each Gmsh meshing step, building and solving the equations and the
  stresses. `simplesim-bench compare before.json after.json` puts every result, reference value and
  accuracy band of two benchmark runs side by side, to show that a change leaves the results the same. No result changes.
- **Moment balance check.** After a run, the checks also say whether the moments balance:
  "✓ Moments balance (0.000 %)", or a warning such as "⚠ Moments do not balance (1.000 % off).
  Check the loads that turn the part (torques, remote loads, bearing loads) and the supports."
  The moments are taken about the centre of the box around the part. 2D plane studies check the
  turn in their plane; axisymmetric studies have no moment check (round loads cannot turn the
  part). The "Forces balance" line is unchanged, and no result values change.
- **Iso lines in 2D studies.** The Iso / clip panel of a 2D study now has **Lines at the
  level**: lines of equal value are drawn over the flat 2D result, at the level of the slider.
  The colours stay. If no place has the level, the panel says "No line at this level". The
  lines are drawn on the original shape (not the deformed one) and not on the spun or thick
  view; the panel says so. The Help page "Iso and clip" has the new choice.
- **Hot spots: largest or most negative.** For a plot that can be negative (a stress or strain
  component, a shear, a principal value, a displacement), the Hot spots list on the Results tab
  has a choice above it: **Largest values** or **Most negative values**. Before, the list held
  only the largest values and sent you to the Min pin. The choice is not saved. The factor of
  safety and the plots that are never negative keep their list as before.
- **Plot menu fits the study.** The Plot menu, the shortcut box (S) and its search now list only
  the plots that fit the study: no hoop, radial, axial or u / v stress in a 3D study, and no
  stress or strain components X, Y, Z, XY, YZ, ZX in a 2D study. (The Results tab list already
  did this.)
- The "Studies" heading at the bottom is no longer cut at the top.
- **Tooltips in more places.** The set-up editors (OK, Cancel, remove, the 2D shape and mesh
  choices), the face menu, Measure, the Compare bar, the Materials tab, the Diagram window and
  the small buttons in the Results tab now follow the Tooltips switch in Settings and show
  "F1: learn more" with their help page. A greyed button still says why it is greyed.
- **Section view details.** With the **Mesh** style, the cut face now shows the mesh lines where
  the plane cuts the elements. With **Wireframe**, a section view now draws the flat blue-grey
  cut face too (the part stays see-through). A **Max/min** pin, or a **Hot spots** pin, whose
  point is cut away by the section is hidden while the section is on; it comes back when you turn
  the section off, and the Results tab still lists the value. The flat view of a round
  (axisymmetric) study draws the symmetry axis as a dash-dot line.

## v0.8.0 — M8 Examples and help (2026-12-19)
A Start page, eight ready-to-run examples with guided tours, a help window, tooltips, a simpler
Simple mode, supports along a line, and more plots.
- **Start page.** Every time SimpleSim starts without a file it shows **New from STEP…**,
  **Open…**, **New empty project**, your **recent projects** (up to 8; a moved file shows "File
  not found" and Remove) and a card for each example. The Home button shows it again; Esc
  closes it. An example opens as a new unsaved copy ("Bracket (example)"); the shipped file is
  never changed.
- **Eight example projects**, ready to run: bracket, plate with a hole, shaft in torsion,
  pressure tube, steel or aluminium (two studies for Compare), the NAFEMS LE10 thick plate (held
  as in the NAFEMS test), a flat 2D plate (plane stress) and a spun pressure vessel
  (axisymmetric). Open one and press Run.
- **Guided tours:** each example has a short show-and-tell tour. A small box points at one
  button at a time (Next, Back, Close). It starts when you open the example from the Start
  page; **Help > Tours** lists them. A tour changes nothing and never moves the view.
- **Help window:** the **?** button or F1 opens 22 offline help pages with links, Back and a
  search box.
- **Tooltips:** every button has a short plain-English tooltip; "F1: learn more" opens its help
  page. **Settings** (the gear) has **Show tooltips**.
- **Simple mode is simpler:** it hides hinge, prescribed movement, elastic support, torque,
  bearing and remote load, and the principal, Tresca, strain, stress-component and mesh-quality
  plots ("More in Advanced mode" ends each such menu). Items already in a project always show.
- **Supports along a line:** a fixed support or a set movement can hold edges of a 3D part, not
  only faces. Click edges in the editor. The NAFEMS LE10 benchmark now uses this real support
  (results unchanged). Project files are now format 5; older files open as before.
- **New plots:** stress in X, Y, Z and shear stress XY, YZ, ZX (Advanced mode), and displacement
  in X, Y, Z (also in Simple mode), signed, in world axes.
- Fixes: the Help and Settings windows stay above the corner view cube; the AI helper program
  checks the connection before it passes on a change, so the first request after restarting
  SimpleSim works.

## v0.7.0 — M7 AI assistant (2026-12-19)
Connect Claude (Claude Desktop or Claude Code) to the open SimpleSim window. Claude can read
your project and results and suggest changes; nothing changes until you click Apply.
- **Agent tab** (Simple and Advanced mode): "Claude connected" / "No AI connected", a short
  "How to connect Claude" panel with the settings block and the Claude Code command to copy,
  Claude's suggestions with Apply / Reject / Apply all, "Questions for the AI", and a log of
  applied and rejected suggestions with Undo on the newest change (Ctrl+Z works too).
- **Suggestions only:** every change Claude asks for waits as a suggestion with a one-line
  summary that SimpleSim works out itself ("Change load 'Push': 500 N → 750 N"), Claude's
  reason and a light-coloured **ghost preview** in the 3D view (click a suggestion to see its
  ghost). Apply is one normal undo step. A run Claude asks for ("Run study 'Bracket' (about
  4 s)") starts only after you apply it.
- New suggestions show a red badge on the Agent tab and a small note at the bottom right for
  6 seconds; nothing opens by itself.
- **Ask AI about this:** right-click a work tree item, the colour bar, the plot name, a hot
  spot, a warning or a face's fixture or load. The item and its details go into "Questions for
  the AI" (you see when Claude has read it) and a ready-made question is copied for you to
  paste into Claude ("Copied — paste it into Claude").
- **Claude can see the 3D view:** it can ask for a picture of the view exactly as you see it.
  It can never turn the camera or change the plot, section, deformed shape or iso/clip.
- New helper program **`simplesim-bridge.exe`** in the download. Claude starts it; it talks to
  the open window through a private local pipe that only your Windows user can open. Nothing
  uses the network.
- Fixes: Copy buttons now really copy to the clipboard (also in Measure and picked points);
  PNG files (Export → PNG and Claude's pictures) are compressed and much smaller; the status
  line shows the arrow in suggestion texts instead of a box.

## v0.6.0 — M6 Full static feature set (2026-12-19)
Also in this release (owner decisions 2026-12-18): square corners everywhere, centred heads-up buttons, and a rotatable view cube in the corner and in the Space popup.

- **Bearing loads and remote loads now run** (3D). A bearing load pushes a pin's force on the half of the hole (or shaft) that faces it, with the classic cosine shape, and always adds up to exactly the force you typed; a force along the hole is refused ("a bearing force must be across the hole, not along it."). A remote load acts at a point away from the part: **rigid** (the default) keeps the picked faces from deforming, **flexible** lets them deform while the load still adds up to the same force and moment. A remote mass adds its weight at the point when the study has gravity. A rigid remote load on faces that touch a support (they share points with it, for example a side face next to a fixed end) is refused with a plain message; a flexible one works there.
- New nightly benchmarks: `torsion-remote` (a shaft twisted by a remote moment, gated), `remote-cantilever` and `bearing-plate` (tracked).
- **Orthotropic materials now run**, in 3D and in 2D (plane stress, plane strain and axisymmetric), with draft and high-quality elements. The material directions set in the study's Material cell are used. A 2D study needs one material direction pointing straight out of the 2D shape (for a round part: round the axis); otherwise the run stops and says so. After an orthotropic run the solve checks (hover) and the command line say that von Mises, principal stresses and the factors of safety treat the material as if it were the same in every direction, so they are only a rough guide.
- New nightly benchmark `orthotropic-hole-2d` (an orthotropic plate with a hole, Lekhnitskii's factor 4.39), shown on the scoreboard but not gating until its reference is checked.
- **Strain plots** in the Results tab (a folding group "Strain plots (no unit)") and in Plot ▾: equivalent strain, εx / εy / εz, shear strains γxy / γyz / γzx and principal strains E1 / E2 / E3 for 3D studies; for 2D studies equivalent and principal strain plus εu / εv (plane stress and strain) or radial, axial and hoop strain (axisymmetric). Strain has no unit; a value that is not zero is never written "0" ("3e-4"). The shears are engineering shear strains (γ = 2ε). A run made before strain existed says "This run holds no strain. Run the study again."
- **Reactions** table in the Results tab: a row per fixture (force, and moments on request, in your display units), the sum of the reactions, the applied loads and the balance error. Click a row: the fixture's faces flash and a red arrow shows its reaction. Tiny values (solver round-off) are written as they are, with a hover note.
- **Hot spots** list: the 5 highest values of the shown plot (the lowest for the factor of safety and the most negative principal stress and strain), "More" up to 20, kept apart from each other, with the nearest face or edge. Click a row: a numbered pin on the model and the view turns to it.
- **Picked points**: after a probe, "Keep this point" adds it to a table (X, Y, Z, the shown plot's value, displacement). The values follow the plot shown and refresh after a run; a point the results do not reach says "outside the part", a point just outside it says so in a Note column, and a plot with no value for a point (mesh quality, strain on an old run) still lists the point with "no value for this plot". Numbers use three significant figures in every row. Copy (with the note column) for a spreadsheet, Export CSV, Clear. The Hot spots list says when a plot's list holds only the largest positive values, and the Reactions table repeats the 2D note (per 1 mm; totals around the full circle).
- The Results tab shows the mesher's notes (for example that the automatic mesh was kept coarser than thin walls need) and now scrolls.
- Screenshots: `SIMPLESIM_PLOT` takes the strain plot names (`strain`, `strain-x`, `e1`, …) and `SIMPLESIM_RESULTS_TAB` draws the Results tab beside the 3D view (`docs/UI.md`).
- The buttons along the top of the 3D view are now **centred** on the view; on a narrow window they move right (or onto their own line) instead of covering the part information. The top right stays free.
- **Remote load / mass** in the Load ▾ menu (3D studies; greyed in 2D with "3D studies only"): pick faces, type the point, a force, a moment and an optional mass (kg, or lb in inch units), and choose the connection, **Rigid** (default) or **Flexible**. OK is one undo step; double-click the load in the work tree to change it. The 3D view draws a purple point with a line to each picked face. A run is refused with a plain message until the solver handles it.
- **Parts without enough fixtures** (Run ▾ menu, for the active study): Stop and say what is missing (default), Add soft springs, or Balance with inertia (inertia relief). Each change is one undo step. When a run used soft springs or inertia relief, the status strip says so while the results are current.
- **Materials tab → New material → Orthotropic**: E1, E2, E3, G12, G13, G23, ν12, ν13, ν23 with a short plain hint under each value, plus density and strengths. Impossible values are refused with a plain message. An orthotropic material shows its E1, E2 and E3 in the list, and is no longer mistaken for an ordinary material that has the same E1.
- **Material direction** (Materials tab → "Set direction…", shown when the study's material is orthotropic): along the part's X, Y or Z with "layers stacked in" another axis, from a picked straight edge (click it in the 3D view), or from a picked flat face (click it; its normal is direction 3 or direction 1). Arrows 1 (red), 2 (green) and 3 (blue) show on the part while the editor is open. OK is one undo step.
- `simplesim --screenshot` with `SIMPLESIM_EDITOR=remote|direction|orthotropic|freeparts` draws these editors.
- **Parts without enough fixtures** (study setting, off by default): **Soft springs** hold the part with very weak springs at every point, so a part pulled equally from both sides can be solved without fixtures; **Inertia relief** balances the loads with the part's own mass, as if it were accelerating freely (for example a part in flight; it needs a density, and is for parts with no fixtures). Every run that uses one says so in its checks, for example "Soft springs on — results assume the part is held only by weak springs. They take 0.0000 % of the load." with a warning when the springs take more than 0.1 % of the load. Loads that do not balance cannot be held by soft springs, and the run says so. 3D and 2D (axisymmetric: along the axis only).
- **Strain** is now part of every result: strain at each node in X, Y, Z and the shear strains (engineering shear, γ = 2ε), worked out from the movement, not from the stress. 2D studies also give the strain across the plane (plane stress: from Poisson's ratio; plane strain: 0; round parts: the hoop strain). Exported to VTU ("Strain", "Equivalent strain") and CSV (seven new columns at the end). New helpers for principal strains and the equivalent (von Mises) strain √(2/3 e′:e′); for a bar in plain tension this is 2(1+ν)/3 × σ/E.
- **Reactions per fixture**: each fixture's reaction force and its moment about the origin (elastic supports count their springs). The command line `solve` prints a table "Reactions by fixture" and the maximum equivalent strain; the MCP `results_summary` lists `reactions` and `max_equivalent_strain`.
- **Corner view cube**: a small view cube is always shown in the top right of the 3D view and turns with the model. Click a face, edge or corner to look at it (the hover text names it, for example "Top-Front edge"), or **drag it with the left mouse button** to turn the model live: left and right turn about Z, up and down tilt, and Z stays up, the same as a middle-drag in the main view. The Space popup cube can be dragged too; a drag does not close it, a click on a place still does. The Section panel and the Iso / clip panel take the corner: while one is open the corner cube is hidden. It is not shown in the flat view of a 2D study. `simplesim --screenshot` with `SIMPLESIM_CUBE=corner|popup|section` draws them.
- **Square corners everywhere**: buttons, menus, popups, text boxes, tabs, windows, tooltips, the work tree and the labels and panels drawn in the 3D view no longer have rounded corners, in Light and Dark mode.
- **Export** writes the factor of safety by the criterion chosen in the Results tab (not always von Mises). The VTU field and the CSV column say which: "Factor of safety (Tresca)". A material that lacks a strength the criterion needs gets no VTU field and an empty CSV column, and the app's status line and the command line say so ("The factor of safety by Mohr-Coulomb was left out: the material has no compressive strength."). `simplesim-cli export` takes `--criterion` (as `solve` does).
- The colour bar of the single view writes its two ends like Compare's bar. The end with the larger size is written as before. The smaller end uses that end's decimals, raised to what it needs for two significant figures but by at most one more ("1.2" – "8", "0.5" – "8", "-50" – "120"). If it needs more than that, a value that is not zero is never written "0": it reads "< 0.1" (or "< 1", by the larger end's decimals, and "> -0.1" when negative), for example "< 0.1" – "25.9". Only an exact zero reads "0". Compare's scale text follows the same rule (it used to read "0.0").
- A run refused because a fixture, load or mesh control is on another part now says how to fix it: "Fixture 'Hold' is on part 'B', but this study analyses part 'A'. Open the fixture and pick the faces on part 'A' again."
- Project files are now **version 4**. They can hold **orthotropic materials** (stiffer in one direction, like wood or 3D-printed parts: E1, E2, E3, G12, G13, G23, ν12, ν13, ν23), the **material direction** of each study's material cell (direction 1 along the part's X, Y or Z with "layers stacked in" another axis, along a picked straight edge, or from a picked flat face; default: direction 1 along X, layers stacked in Z), a remote load's **connection** (rigid, the default, or flexible) and the study setting **"Parts without enough fixtures"** (stop, the default; soft springs; inertia relief). Older files open unchanged: every material stays the same in every direction, directions are the default, remote loads are rigid and runs stop when the part can move freely.
- Impossible orthotropic values are refused with a plain message naming the material (a stiffness that is not above zero, or Poisson's ratios that do not fit the stiffnesses). For an orthotropic material, E and ν show E1 and ν12.
- This version cannot solve these yet and says so instead of ignoring them: "Orthotropic materials cannot be solved in this version." and a remote load with a flexible connection (soft springs and inertia relief are solved now, see above). Later M6 builds lift these.
- If a re-imported CAD file loses the face that set a material direction, the direction is kept as it was and the project says so.
- Command line and MCP: new commands `set_material_orientation` and `set_solver_settings`; MCP tools `set_material_orientation`, `set_solver_settings` and `update_material`; `set_material` takes orthotropic values; `add_load` takes `remote` loads (point, force, moment, mass, connection; moments in N*mm, N*m or lbf*in, masses in kg, g, t or lb).
- **Mesh editor**: an **overall size slider** (Coarse to Fine; the centre is Automatic, the ends are 3 times coarser and 4 times finer) with the size, the automatic size and, in 3D, a rough element estimate ("Element size 0.59 mm (Auto: 0.82 mm)", "\u2248 35 000 elements"); "Type a size instead" takes a number in your units. In **Advanced** mode, **Local sizes**: add a size on faces (edges in a 2D study), in a ball (a circle) or in a box (a rectangle), each with a size and a growth rate; ball centres, radii and box corners are typed. The faces and edges are tinted and the balls and boxes drawn in the view while the editor is open. Simple mode hides local sizes (it says how many are set). OK is one undo step. In a 2D study the automatic size shown is the plain rule ("about"), and there is no element estimate. Balls and boxes are not dragged in the view yet.
- **Diagram ▾** in the toolbar (M6). *Shear and moment between two points*: type A and B (or press Pick on part and click the part) and the window draws the shear force, bending moment, axial force and torque across cuts square to the line A to B, with Export CSV. *Graph along a path*: any result along a straight line A to B, or in a 2D study along a chain of edges (type the edge numbers), 100 points, with Export CSV. Values are in your display units. Where the line or cut is outside the part the graph has a **gap** (never a zero); a point just outside the part shows the nearest element's value with a ring. The axial force is worked out from the averaged stress, so a small axial force on a cut that has none by statics is stress recovery error and gets smaller on a finer mesh. 2D studies show the axial force, in-plane shear and bending moment (plane strain: per mm of thickness). Axisymmetric studies are refused with a plain message. A diagram is a view of the results: nothing is saved or added to Undo.
- **Iso / clip** heads-up button (funnel, with results): show only where the plotted value is at or above (≥) or at or below (≤) a level, or draw the iso surface at the level (3D studies). A slider over the colour-bar range and a typed level. The rest of the part is a light see-through ghost (drawn with every second pixel left out, so what is behind shows through; the iso surface shows the part as an outline). On a result of more than 200 000 elements the slider applies when you let go. The colour bar and the probe still use the whole result. An element is shown when any of its corner or mid-edge nodes meets the test, so a shown element can also hold values on the other side of the level; the panel says so. The iso surface is drawn on the original shape, not the deformed one. A view setting for this session; nothing is saved.
- `simplesim --screenshot` hooks: `SIMPLESIM_ISO=ge:120|le:120|surface:120` (with `--run`) and `SIMPLESIM_DIAGRAM=ax,ay,az,bx,by,bz` (also `path:...` and `path=displacement:...`, points in mm; the picture shows the 3D view and the graphs, not the whole Diagram window). With `SIMPLESIM_ISO` the picture also shows the Iso / clip panel.
- Results can be read at points, along a line or a chain of points, as **section forces** (axial force, two shear forces, torque and two bending moments at evenly spaced cuts between two points: the numbers behind the shear and moment diagrams) and as **hot spots** (the 5 highest values, at least 5 % of the part size apart, with the nearest face or edge). Points outside the part give no value, never 0. 2D studies give the axial force, in-plane shear and in-plane bending (plane strain per 1 mm of thickness); axisymmetric studies do not have section forces yet and say so. Iso-surfaces, iso-lines and clip masks are ready for the Iso / clip view. The window parts come later.
- Command line: `simplesim-cli results <file.ssim> point:X,Y,Z | path:X,Y,Z:X,Y,Z | section:X,Y,Z:X,Y,Z | hot-spots` with `--field`, `--count` and `--study`. MCP server: tools `sample_points`, `sample_path`, `section_forces` and `hot_spots` (every number with its unit). These are views: the project does not change.
- **Hinge** support now runs (3D studies): pick the round faces of a hole; they stay in place across and along their axis but can turn about it. A hinge on a face that is not round is refused ("A hinge needs round faces (cylinders)."), and so are round faces on different axes in one hinge. A part held by nothing but a hinge is stopped before solving with "The part can turn about the hinge axis — add a fixture or load path to stop it." In 2D studies a hinge is refused ("3D studies only").
- **Elastic support** now runs, in 3D (on faces) and in 2D (on edges: plane stress, plane strain and axisymmetric): springs straight into the surface, with a stiffness per area (N/mm³). It counts as holding the part in the direction across the surface, and the force it takes is part of the reaction total and of the force balance check.
- New benchmarks with exact answers, run on every pull request: `elastic-bar` (3D), `elastic-bar-2d` (plane stress), `elastic-rod-axisym` (axisymmetric), `hinge-torsion` (a ring turned in a hinge) and `hinge-lame` (a pipe squeezed onto a hinge). Prescribed displacement is now also checked in 2D (plane stress and axisymmetric).
- **Local mesh controls** now shape the mesh. A control on faces (3D) or edges (2D), a sphere (a circle on a 2D shape) or a box (a rectangle) asks for a smaller element size there; the size grows back to the overall size at the control's growth rate. Several controls work together (the smallest size wins). A control finer than the smallest allowed element size, or not finer than the overall size, is not silently changed: the mesh carries a note saying so. A control with a size or radius of zero, a growth rate of 1 or less, or a box with no volume is refused with a plain message before the run. No file-format change.
- Plans for M6 (full static feature set) agreed with the owner: new fixtures and loads, mesh controls, new results views, soft springs / inertia relief (off by default), orthotropic materials; all in 0.6.0 (pictures in `docs/ui/m6-*-mockup.png`).
- **Hinge, Prescribed displacement and Elastic support** in the Fixture ▾ menu, and **Torque** and **Bearing load** in the Load ▾ menu (M6). Each editor works like the others: pick faces, fill in the values, OK (one undo step) or Cancel (changes nothing); double-click the item in the work tree to change it. Values are typed in your display units (mm, inch or metre; N, lbf; MPa, psi, Pa) and stored in mm, N and MPa.
  - *Hinge*: round faces only (a hole or a pin). Picking a flat face shows "A hinge needs round faces…" and OK stays greyed.
  - *Prescribed displacement*: tick a direction to set it ("Displacement in X (UX)"); an unticked direction stays free; a ticked 0 holds that direction still. In a 2D study the directions are right / up on screen (axisymmetric: radial / axial).
  - *Elastic support*: a spring along the face normal. Type the stiffness per area, or one total stiffness for all the picked faces (stored per area, using the total area of the faces). 2D studies take it per area.
  - *Torque*: a value (above zero), the axis from the picked round faces (flat faces are refused) or X, Y or Z through a typed point, and a **Reverse** tick box.
  - *Bearing load*: a force in X, Y and Z, with a note that the force is spread as a cosine shape over the half of the hole that faces it.
  - Symbols in the 3D view: a hinge is a green curved arrow round a dashed axis; a displacement is green arrows with the value next to each ("0.5 mm"; a direction held at 0 is a green cone marked "held"); an elastic support is a row of green springs under the face; a torque is a red curved double arrow round the axis (Reverse turns it the other way); a bearing load is red arrows across the half of the hole facing the force, longest in the middle. The work tree hover text names the values, for example "Torque 50 N·m on 1 face".
  - Hinge, Torque and Bearing are greyed in 2D studies with the hover text "3D studies only".
  - The solver does not handle these kinds yet (it comes with a later change): a run says so in plain English instead of ignoring them.
  - MCP server: `add_fixture` takes `kind` `elastic` (`stiffness_per_area` or `stiffness_total`, each with a unit) and `hinge` / `displacement` as before; `add_load` takes `kind` `torque` (`torque`, `axis`, `reverse?`) and `bearing` (`bearing` force vector). No file-format change.
  - `simplesim --screenshot` with `SIMPLESIM_EDITOR=hinge|displacement|elastic|torque|bearing` draws that editor next to the 3D view with its symbols.

## v0.5.0 — M5 Studies (2026-12-18)
- **Run ▾** menu (small arrow next to Run): Run active study (F5), **Run all studies that need a re-run** (one after another, in study order, skipping studies without a part; Stop stops the queue; the progress strip says "Study 2 of 3 · …"), and the switch "Re-run automatically (runs of 10 s or less)".
- **Automatic re-run**, on by default: after a change (including undo and redo) that makes the active study's results out of date, a study whose last run took 10 s or less runs again by itself 1 s after your last change. Keep editing: a new change restarts the wait, or cancels an automatic run and starts it again. The results show "Out of date – re-running…" meanwhile and the status bar says "Re-ran automatically in 3 s" afterwards. A study that never ran is never started by itself, runs over 10 s still say "Out of date – Run to update", and renaming does not trigger a run. The switch is a personal setting, not saved in the project.
- Sharing cells between studies has rules now (owner decision). The **material** can be linked or copied between any two studies, 3D or 2D. **Geometry, mesh, fixtures and loads** only between studies of the same kind (both 3D, or both 2D: plane stress, plane strain and axisymmetric count as 2D). 2D fixtures and loads also need the same 2D shape, and linking 2D geometry points the study at the same part and the same 2D shape. A refused link says why, for example "Only the material can be shared between a 3D study and a 2D study." or "These fixtures are on another 2D shape. Link the Geometry first." Nothing changes when a link is refused.
- **Duplicate study**: a new study like another one (same kind, part and 2D shape) with its own copies of the material, mesh, fixtures and loads, in one undo step. It needs a run.
- Command line: script steps `link_cell`, `copy_cell`, `unlink_cell` and `duplicate_study` (studies by name or id); `info` shows each study's cells and "(shared with Study 2)". MCP server: tools `link_cell`, `copy_cell`, `unlink_cell` and `duplicate_study`; `project_info` lists each cell's summary and which studies share it. No file-format change.
- **Compare** studies side by side: the toolbar's Compare button (greyed with "Needs two studies" while the project has one) splits the 3D view into 2 to 4 panes, one per ticked study. A bar above the panes has a tick box per study (a fifth is refused with a short note), the Plot choice (only plots every ticked study has: hoop stress only when all are axisymmetric) and the scale, for example "Shared scale: 0 – 210 MPa". Every pane uses that **one colour scale** and one colour bar, and one deformed-shape scale, so the colours and shapes can be compared directly. Each pane says its study, kind (3D, 2D axisymmetric, …) and "Max 205 MPa · Max displacement 0.12 mm". The cameras move together: turning, moving or zooming one pane moves the others; 2D panes stay face-on but zoom with the rest (spun into 3D they turn with the 3D panes). Click a point in one pane and every pane reads it: "1: 152 MPa · 2: 149 MPa"; a pane with a different mesh reads its nearest node and says how far away it is when that is more than 1 % of the part size, and a pane whose part does not reach the point shows "—". 2D studies read the point turned round their axis (axisymmetric) or moved onto their plane. A study without up-to-date results says "Run to compare" with a Run button. Esc, Leave or Compare again goes back to the single view. Compare is a view only: nothing is saved and nothing is added to Undo. There is no difference plot.
- `simplesim --screenshot` with `SIMPLESIM_COMPARE=1` (`all`: the first four studies) draws the Compare view; with `--run` every study is run first. `SIMPLESIM_COMPARE_PROBE=x,y,z` reads a point in every pane.
- Each study keeps its latest results: click a study to see them. Running study 2 no longer throws away study 1's results; the Results cell of every study shows up to date, needs re-run or not run. The results are kept while the project is open (they are not saved in the file), and the time each run took is remembered.
- **Study manager** (bottom of the window) rebuilt: one column per study with its kind ("3D", "2D plane stress", "2D plane strain", "2D axisym.") and six cells (Geometry, Material, Mesh, Fixtures, Loads, Results), each with a one-line summary and a mark: check = ready, warning = needs attention, circular arrows = needs re-run, two arrows = shared with another study (hover says "Shared with Study 2"). **Drag** a cell onto the same cell of another study to link it; hold **Ctrl** when you let go to copy it instead. While you drag, cells that cannot take it are greyed and the reason is shown next to the pointer (for example "Only the material can be shared between a 3D study and a 2D study."); letting go there does nothing. Right-click a shared cell for **Unlink** (greyed with "Not shared" otherwise). Right-click a study name for **Rename**, **Duplicate study** and **Delete** (asks "Delete study 'X'? Its results are lost."; the only study cannot be deleted). Click a column to make it active; double-click a cell to open its editor (Material: Materials tab; Mesh: mesh editor; Fixtures and Loads: the item's editor; 2D Geometry: the 2D shape panel; Results: the Results tab). **Zoom** with Ctrl and the mouse wheel over the manager or with the slider at its right end; below 60 % each study becomes a compact block (name and status). The zoom is a personal setting and is remembered. Every drop and menu choice is one undo step. The study manager is a little taller by default so all six rows fit.
- Plans for the study manager, Compare and automatic re-run agreed (pictures in `docs/ui/m5-*-mockup.png`).

## v0.4.0 — M4 2D and axisymmetric (2026-12-18)
Also in this release, built early from later milestones: MCP server for AI tools, autosave
and crash recovery, export (VTU, CSV, PNG), deformation animation, mesh quality plot,
principal stresses / Tresca / brittle safety factors, STEP re-import.

- Benchmarks for 2D: NAFEMS LE1 as a flat plate (plane stress), the thick-walled cylinder as an axisymmetric wall section and as a plane strain quarter ring, and the Kirsch plate with a hole (plane stress) are checked against their known answers on every pull request and nightly. The scoreboard gets a "2D" section with the same pass bands as 3D (6-node triangles gated, 3-node triangles shown).
- 2D studies: the automatic mesh is now fine where the stress changes fast. Around small holes, notches and fillets the elements are small right at the edge and grow gradually away from it, and narrow parts get at least 2 to 3 elements across. A plate with a small hole now reads the stress at the hole within about 1 % (was about 10 % low). If this would make a very large mesh, the mesh is kept coarser and a note says so: "The automatic mesh is coarser than this shape's small holes or narrow parts need — pick a smaller element size for better accuracy."
- Edges in 2D studies: in the flat 2D view you pick edges (blue when you point at one, orange when selected; Ctrl-click adds or removes, Alt-click reaches an edge that lies behind another). Fixed, Roller, Force, Pressure and Gravity work on edges; the buttons are the same, and Face group becomes **Edge group**. Forces are typed along the shape's two directions (or along the edge normal), with a short note about what the number means for plane stress, plane strain and axisymmetric studies. In an axisymmetric study gravity can only act along the axis. Hinge, Torque, Bearing and Remote load are greyed with "3D studies only". Fixtures and loads are drawn on the edges (hatch, wheels, arrows).
- New study ▾ in the toolbar: Static (3D), or Static 2D — plane stress (thin plate), plane strain (long body) or axisymmetric (round body). A 2D study opens the **2D shape** panel: take the shape from a plane through the part (X, Y, Z or, for round bodies, through the axis; slider and typed position, Flip side) or from a flat face you click. For a round body you always pick the axis: X, Y or Z through the origin, or click a round face or a straight edge. The cut is drawn over the part while you choose, a check line says "all on one side of the axis" or why it is not possible (OK stays greyed), and plane stress asks for the thickness. OK makes the study and its 2D shape in one undo step; the view then turns face-on and shows only the flat shape. Double-click "2D shape" in the work tree to change it later.
- 2D studies now run and show results in the app. Run (F5) solves a plane stress, plane strain or axisymmetric study with the 2D mesher; progress, Stop and messages work as for 3D, and mesher notes (for example "only the side you picked is used") show in the status strip. The result is drawn flat, seen face-on, with all the usual plots, the probe, max/min pins, the deformed shape and the colour bar.
- New 2D plots in Plot ▾ and the Results tab: **Hoop stress (around the axis)**, **Radial stress** and **Axial stress** for round parts; **Stress in the u direction** and **in the v direction** for plane stress and plane strain. They are offered only for results they belong to.
- **Spin into 3D** heads-up button for round-part results: Off / Full 360° / ¾ cut-away turns the 2D result round its axis so you can see the whole part; the cut-away shows the inside. View only: the numbers (probe, max/min, colour bar) are always the 2D result's.
- **Show thickness** heads-up button for plane-stress results: draws the plate as a slab of its thickness (view only).
- The Results tab says what the numbers mean: "Results are per 1 mm of thickness" (plane strain) and "Forces are totals around the full circle" (round parts).
- `simplesim --screenshot --run` works on 2D projects; `SIMPLESIM_SPIN=full|wedge` spins a round part, `SIMPLESIM_THICKNESS=1` shows the plate slab, and `SIMPLESIM_PLOT` also takes `hoop`, `radial`, `axial`, `stress-u`, `stress-v`.
- A switched-off fixture or load that lost its faces after a re-import is no longer listed as "needs faces" by `simplesim-cli info`, matching the app.
- Command line: 2D studies. A script step `new_study_2d` cuts the 2D shape from a part (a plane or a flat face; for axisymmetric the axis is `"x"`, `"y"`, `"z"`, `{"face": N}` or `{"edge": N}`) and adds the section and study in one undoable step. Fixtures and loads can target section edges and edge groups. New `simplesim-cli section <file> <section>` lists the edges; `info` lists sections, edges and edge groups; `solve` runs 2D studies and prints the maximum hoop stress for axisymmetric ones. Two examples in `crates/simplesim-cli/examples`: a plate with a hole and a pressurised tube.
- Replace a part with a newer version of its CAD file and keep your set-up: right-click **Part** in the work tree → "Replace with a newer STEP file…". Before anything changes, a report says how many faces were found and which fixtures, loads and face groups lost faces (for example "Load 'Pressure 1' lost all its faces (was a round hole or pin, 16 mm across)"). Faces that moved a little (a hole moved 5 mm) are found by position. Anything that lost all its faces is kept and marked "needs faces", never deleted. One Undo puts the old file back. Command line: `simplesim-cli reimport <file.ssim> [--part <name>] <new.step>`. 2D sections of the part are cut again from the new file, and fixtures and loads on their edges follow; a section whose new shape lacks an edge that something uses keeps its old shape, and the report says why.
- Export results: the new Export button (top row, next to Save; greyed until you have results) saves the results as a **VTU** file for ParaView, a **CSV** file with one row per node (in your project's units, the unit in each column title), or a **PNG** picture of the 3D view. Numbers are saved in full, so the files hold exactly the values in the results. The command line does the same: `simplesim-cli export <file.ssim> [--study NAME] [--vtu out.vtu] [--csv out.csv]`. The factor of safety in the files is the von Mises one (for ductile materials), whatever criterion the Results tab shows.
- Headless MCP server: `simplesim-cli mcp` lets scripts and AI assistants (Claude Desktop, Claude Code) set up and run studies without a window: new, open and save projects, import a STEP part, add fixtures, loads, material and mesh settings (with units such as kN, in, psi), run a study and read the main results. Every call is one undo step. Nothing listens on the network. Tools and set-up steps are in `docs/MCP.md`.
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
