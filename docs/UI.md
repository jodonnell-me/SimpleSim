# User interface

> **Draft for owner review.** Layout and look changes need the owner's OK.
> Owner sketches: [whiteboard layout](ui/layout-sketch.jpeg) ·
> [SolidWorks toolbar reference](ui/solidworks-toolbar.png).

## Layout

```
┌ ⌂ 🗋 📂 💾 ↶ ↷ ⚙            Bracket.ssim                [Search (S)]  Dark  Simple ┐
├────────────────────────────────────────────────────────────────────────────────────────┤
│ ▣ Import part │ ◈ Material   ⚓ Fixture ▾ │ ▦ Mesh       │ ▤ Plot ▾   │ ↔ Measure       │
│ ▢ New study   │ ⬡ Face group ↓ Load ▾    │ ▶ Run  ■ Stop│ ≡ Diagram  │ ⇔ Compare       │
├──────────────┬────────────────────────────────────────────┬──────────────────────────────┤
│ Work tree    │ Part info [sym][deformed]…[iso] [cube]     │ [Results][Agent][Props][Mat] │
│ ▸ Part       │ (left)   (buttons centred)    (top right)  │                              │
│ ▸ Material   │                                            │  tab content                 │
│ ▸ Fixtures   │              3D viewport                   │                              │
│ ▸ Loads      │                                            │                              │
│ ▸ Mesh       │                                            │                              │
│ ▸ Results    │   legend                                   │                              │
│ ▸ Face groups│ z                                          │                              │
│ ▸ Diagrams   │ └ x  (triad)                               │                              │
├──────────────┴────────────────────────────────────────────┴──────────────────────────────┤
│ Study manager:  [1 Geometry|Material|Mesh|Fixtures|Loads|Results] ──link──▶ [2 …]        │
├────────────────────────────────────────────────────────────────────────────────────────┤
│ ▰▰▰▰▱▱▱ Solving 60% · about 4 s left · 120 000 equations · [Cancel]                     │
└────────────────────────────────────────────────────────────────────────────────────────┘
```

**Resizable:** drag the right panel's edge left/right and the study manager's edge up/down.
Sizes are remembered per user.

## Top
- **Quick-access row:** home (start page), new, open, save, undo, redo, settings, help; the file
  name; the **search bar** (finds commands); **Dark** and **Simple/Advanced** switches.
- **Toolbar:** one bar, **no tabs and no big pictures**. Commands are small icon + label,
  **stacked two high**, grouped left to right in workflow order:
  `Import part / New study | Material, Face group / Fixture ▾, Load ▾ | Mesh / Run, Stop |
  Plot ▾ / Diagram | Measure / Compare`.
  **Simple mode** hides hinge, prescribed movement, elastic support, torque, bearing and
  remote load (Fixture ▾, Load ▾, shortcut box, search) and the principal, Tresca and strain
  plots (Plot ▾ and the Results tab ticks; mesh quality shows in both modes since 0.9.1); each menu with hidden entries ends
  with a grey "More in Advanced mode". Items already in a project always show and can be
  edited, whatever the mode. Switching to Simple while a hidden plot is shown switches the
  view to von Mises. The mesh editor keeps its own Simple-mode rule. Studies are not tabs: they live in the study manager.

## Left: work tree
- Part → Material → Fixtures → External loads → Mesh → Results, plus Face groups and
  Diagrams/Probes folders.
- Each item shows a status (✓ ready, ⚠ needs attention). Its one-line summary
  ("500 N on 2 faces") appears only when the mouse hovers over it.
- Always a **translucent overlay** on the viewport, foldable to a strip at the left edge
  (0.9.1; the old solid-panel setting is gone).
- **Editing** an item swaps the tree for its editor, exactly like the SolidWorks
  PropertyManager: ✓ OK / ✗ Cancel at the top, a selection box that fills as faces are
  clicked in the viewport, and a live preview of arrows and symbols.

## Centre: 3D viewport
- **Part info** (top left): part name, material, study status.
- **Heads-up buttons** (top, **centred** on the width of the view): scale readout/options, section view, display style (shaded /
  with edges / wireframe / mesh), show/hide load and fixture symbols, deformed shape on/off
  with scale, zoom to fit, max/min markers, isometric view. The row is centred whatever the
  number of buttons. On a narrow window it moves right so it never covers the part info
  (kept a small gap from it); if it still does not fit it goes on a line of its own below the
  part info, centred (and still clear of the top right). The top right stays free for the
  Section panel, the Iso / clip panel and the corner view cube; the row keeps clear of
  whichever panel is open. The work tree overlay starts below the part info and does not
  move with the row, except that when the row wraps onto its own line the overlay moves down
  by the row's height.
- **Corner cube** (top right of the 3D view, always shown): a small view cube that turns
  with the model. Click a face, edge or corner to look at it; drag it with the left mouse
  button to turn the model live (left/right about Z, up/down to tilt; Z stays up, the same
  feel as middle-drag). The Section panel and the Iso / clip panel, which open in the
  same corner, take priority: while one is open the corner cube is hidden. It is not
  shown in the flat view of a 2D study.
- **Triad** (bottom left, just right of the work tree overlay; 0.9.1), Z up.
- **Probe is always on** in results: click the model to read the value there.
- After a run, the bottom status strip shows one solve-checks line ("Checks: all OK" or
  "Checks: ⚠ 1 warning"), in Simple and Advanced mode alike (one short line); hovering
  lists each check (force balance, moment balance, solver accuracy).
  A part that can move freely stops the run before solving, with a plain-English message
  such as "The part can slide in X — add a fixture or roller."
- Simple mode, draft results: one small line "Draft mesh – approximate · Re-run at high
  quality". Accuracy warnings (sharp corners, thin walls) appear in Advanced mode only.

## Right: tabbed panel
- **Results:** **von Mises stress is shown by default.** Every other plot (principal
  stresses, components; displacement total and X/Y/Z; strain; factor of safety;
  reactions vs applied loads; shear/moment diagrams) has a **checkbox**. The ticked plots
  form a cycle: step through them with the **left/right arrow keys** or the **◀ ▶ buttons**
  at the top of the tab.
- **Agent + MCP:** whether an AI is connected; the AI's suggestions as pending changes
  (ghost preview in the viewport, **Apply / Reject**); a log of applied AI actions with
  undo. New suggestions show a badge on the tab and a small toast; nothing pops open.
  No built-in chat is planned (owner decision 2026-12-20).
- **Properties:** details of the selected item.
- **Materials:** searchable library, click to assign, edit/create (copy a built-in one),
  property details with sources, favourites.

## Bottom
- **Study manager**, like Ansys Workbench: each study is a column of cells
  (Geometry, Material, Mesh, Fixtures, Loads, Results). Drag a cell to another study to
  **link** it, Ctrl+drag to **copy**. Linked cells are joined by a coloured arrow (0.9.1); right-click to unlink.
  New study menu: Static (3D), Static 2D — plane stress, plane strain, axisymmetric;
  future study types greyed "coming soon".
- The study manager **scrolls left/right** and **zooms in/out** (Ctrl+wheel, or a small
  zoom slider) so many studies fit in the small area; zoomed out, each study shows as a
  compact block with its name and status.
- **Active study:** light green background and a green border on its column. Other
  states: amber marker = needs re-run, animated stripe = running, red marker = failed.
- **M5 decisions (owner, 2026-12-18; mock-up `ui/m5-study-manager-mockup.png`):**
  (The three M5 mock-ups were drawn before the answers; where they differ, for example
  the Compare "difference" pane, this text wins. Small details such as the 1 s wait and
  the status texts come from the mock-ups.)
  - Each column shows the study name, a kind tag ("3D", "2D plane stress", "2D plane
    strain", "2D axisym.") and six cells: Geometry, Material, Mesh, Fixtures, Loads,
    Results. Each cell has a one-line summary ("Steel AISI 1020", "Draft (Tet4)",
    "2 fixtures", "500 N") and a mark: ✓ ready, ⚠ needs attention, ↻ needs re-run,
    and, for a linked cell, a coloured edge matching its link arrow (0.9.1; the old ⇄ mark is
    gone).
  - **Drag** a cell onto the same cell of another study = link; **Ctrl+drag** = copy.
    While dragging, cells that cannot take the drop are greyed, with the reason on hover.
    Right-click a linked cell → **Unlink**. Right-click a study name → Rename, Duplicate
    study, Delete. Click a column = make it active; double-click a cell = open its editor;
    click the Results cell = show that study's results.
  - 2D and 3D studies share one manager. **Only Material** links or copies between a 2D
    and a 3D study. Geometry, Mesh, Fixtures and Loads link only 3D with 3D or 2D with 2D
    (2D fixtures and loads also need the same 2D shape: they sit on that shape's edges,
    so this is a technical limit, not a choice). Reason shown, e.g. "Fixtures on
    faces cannot go to a 2D study — 2D studies use edges".
- **Automatic re-run** (owner decision 2026-12-18; mock-up `ui/m5-auto-rerun-mockup.png`):
  after a change, the **active** study runs again by itself if its last run took 10 s or
  less. On by default; switch "Re-run automatically (runs of 10 s or less)" in the
  **Run ▾** menu, a personal setting (not saved in the project). Waits 1 s after the last
  change; a new change restarts it; you can keep editing. A study never run is not started
  by itself. Other changed studies show ↻ needs re-run; Run ▾ → "Run all studies that need
  a re-run". Undo and redo count as changes. Status bar: "Re-ran automatically in 3 s".
- **Progress strip:** stage and percent, time estimate, mesh/equation counts, Cancel.

## Keys and mouse
SolidWorks defaults, all rebindable in Settings → Keys and mouse (0.9.1, see below):
- Middle-drag rotate, Ctrl+middle-drag pan, wheel zoom, F zoom to fit.
- **Animate** (heads-up, next to Deformed shape): moves the part between rest and the shown deformed size, 1 s per cycle; click to stop. **Mesh quality** (Plot ▾): aspect ratio per element, flat colours; the Results tab says "N elements worse than 10:1".
- **Autosave:** a recovery copy is written every 2 minutes while there are unsaved changes (status bar "Autosaved … ago"); after a crash the next start offers Restore / Discard / Later for each copy.
- Ctrl+1…7 standard views. Ctrl+N/O/S new/open/save. Ctrl+Z/Y undo/redo.
- **S** — shortcut box at the cursor: command search plus pinned tools. Defaults:
  Measure, Add fixture, Add load, Section view, Probe, Run. The user can pin more.
- **Space** — orientation popup with a clickable view cube (faces, edges, corners). Drag
  the cube (here or in the corner) with the left button to rotate the model; a click
  without movement picks the place. A drag does not close the popup; a click on a place
  does, and so does Esc or a click outside.
- While an editor is open, clicking a face adds it, and clicking a picked face again removes it (like SolidWorks); Ctrl-click does the same. Outside an editor a plain click selects just that face and Ctrl-click adds or removes. Alt-click hides a face while picking.

## Right-click menus
- On a face: add fixture here, add load here, measure, add to face group, hide.
- On the work tree's Part row: **Replace with a newer STEP file…** Pick the changed CAD
  file; after it is read, a dialog shows the re-import report ("6 of 7 faces found in
  the new file (4 unchanged, 2 found by position)", then one line per fixture, load or
  face group that lost faces, with what each lost face was) and **Replace** / **Cancel**.
  2D sections of the part are cut again from the new file; a section that cannot be
  updated (for example a load uses an edge the new shape lacks) keeps its old shape and
  the report says why. Replace is one undo step. A fixture, load or face group that lost all its faces stays
  in the tree with ⚠ and the hover text "on no faces (needs faces: pick them again)".
  Command line: `simplesim-cli reimport <file.ssim> [--part <name>] <new.step>` prints the
  same report and saves.
- On a tree item: edit, rename, suppress, delete, copy to another study.
- Anywhere: **Ask AI about this** (adds the item to "Questions for the AI" in the Agent tab and copies a ready-made question).

## 2D studies
Owner decisions 2026-12-18 (open question 7); mock-up the owner chose from:
[m4-2d-section-mockup.png](ui/m4-2d-section-mockup.png). Details not drawn in the mock-up
(edge groups, gravity along the axis, 3D-only items greyed) follow `docs/DATA_MODEL.md`.

- **New study ▾** (toolbar): Static (3D), Static 2D — plane stress (thin plate), plane strain
  (long body), axisymmetric (round body). The 2D entries open the **2D shape** panel; Static
  (3D) adds a 3D study on the shown part. Both need a part first (plain message otherwise).
- The **2D shape** panel takes the place of the right-hand tabs while it is open (OK / Cancel
  at the top, like the other editors):
  - **Take the shape from** ◉ **a plane through the part** (X / Y / Z, plus **Through axis**
    for axisymmetric; a slider with a typed position in display units, over the part's
    extent; **Flip side**) or ○ **a flat face** (click it; a face that is not flat is
    refused with a message).
  - **Axis** (axisymmetric only): the user always picks it. A new panel starts with no axis
    chosen and OK greyed ("Pick the axis: …"). X / Y / Z through the origin,
    or click a round face (cylinder or cone axis) or a straight edge (the part's CAD edges
    are read in the background while this choice is on). The half on the far side of the
    axis is dropped automatically; if the part is not the same on both sides, the note
    from the section (`SectionShape.notes`) is shown under the check line.
  - **Thickness** (plane stress only), in display units. It starts as tall as the part
    (the plane starts across Z).
  - **Live check line** under the entries: "✓ The shape is all on one side of the axis."
    (or "✓ The 2D shape is ready."), "Working out the 2D shape…" while Gmsh cuts it, or the
    plain-English problem (for example "The 2D shape crosses the axis. Pick another axis or
    cut plane."). OK is greyed with the same text as its hover while it is not ready.
  - **Live preview** over the 3D part while the panel is open: the cut face tinted orange,
    its outline, and the dash-dot axis. It follows the entries (the cut runs on a background
    thread).
  - OK is one undo step: `NewStudy2d` (the study and its 2D shape together). Cancel changes
    nothing. The new study becomes the active one.
- The viewport then shows the 2D shape flat, face-on (the camera looks along the section's
  normal; orbit and the standard views are off, pan, zoom and F still work). The filled
  shape and one line per edge are drawn; an axisymmetric shape also shows the symmetry axis as a dash-dot line.
- **2D shape** is a row in the work tree of a 2D study. Double-click it (or right-click →
  Change the 2D shape) to open the same panel with the stored choices; OK applies
  `UpdateSection` (and the thickness, in the same undo step). If a fixture, load or edge
  group uses an edge the new shape does not have, the command is refused and the message
  names them; the panel stays open.
- Checking it without a window: `SIMPLESIM_SECTION2D=stress|strain|axisym simplesim
  --screenshot out.bmp file.ssim` draws the face-on view of a 2D study made from the
  project's part (or of its active 2D study); add `,panel` (for example `axisym,panel`) to
  draw the part with the cut preview and the panel beside it.
- Picking selects **edges** instead of faces (the work tree and the editors say "edges"):
  - Edges are picked on the screen within a few pixels of the line, like Measure. The edge
    under the pointer turns blue, selected edges are heavy orange. A click selects one edge;
    in an editor a click adds the edge and a click on a picked edge removes it (Ctrl-click
    does the same outside an editor: add or remove). **Alt-click** picks the next-nearest edge
    under the pointer (within the same few pixels), which is the edge behind when two edges lie
    on top of each other, and may be a close neighbour otherwise.
  - **Edge group** takes the place of Face group in the toolbar while a 2D study is active.
    The editor makes, renames, changes and deletes a named set of edges of the shape; the
    work tree row is "Edge groups". A group a fixture or load uses cannot be deleted (the
    message names the user). One undo step for rename plus edges.
  - **Fixed** and **Roller** ("slides along the edge, held straight into it") pick edges or
    an edge group. **Force** is typed along the shape's two in-plane directions (plane
    studies: right and up on screen, with the world axis they match; axisymmetric: radial
    and axial) or along the edge normal; the value is a total shared by the edges or per
    edge. Under the force fields: axisymmetric "Total force around the full circle.", plane
    strain "Forces are per 1 mm of thickness.", plane stress "Forces act on the whole
    thickness of the plate." **Pressure** is positive into the edge. **Gravity** acts on the
    whole section: in plane studies up, down, left or right (default: down, the in-plane
    direction closest to −Z); in axisymmetric studies along the axis only, the two radial
    choices are greyed with the hover text "In an axisymmetric study gravity can only act
    along the axis."
  - 3D-only items (Hinge, Torque, Bearing, Remote load) stay greyed in 2D studies with the
    hover text "3D studies only".
  - Symbols are drawn on the edges in the face-on view (the eye button hides them): a green
    hatch on the outside of a fixed edge, blue wheels for a roller, red arrows for forces and
    pressure (pointing the way they push, into the material for a positive pressure) and one
    purple "g" arrow for gravity.
  - Each editor's OK is one undo step. Double-click an item in the work tree to change it.
  - Checking it without a window: add `,setup` to `SIMPLESIM_SECTION2D` (for example
    `stress,setup`) to draw a fixed left edge, a roller on the hole (or the bottom edge when there is no hole), a pressure on the right
    edge and the top edge selected.
- Results: shown flat with the same plots, plus hoop, radial and axial stress for
  axisymmetric. A heads-up **Spin into 3D** button (Off / Full 360° / ¾ cut-away) spins an
  axisymmetric result into 3D for viewing only. Plane stress has an optional "Show
  thickness" slab (view only).
- Elements: Tri3 draft (default), Tri6 high quality — as Tet4/Tet10 in 3D.

### 2D results (built, #111)
- Run solves 2D studies like 3D ones (same progress strip, Stop and messages). The result is
  drawn flat on its section plane and the view turns face-on (the section's v direction up;
  for round parts the axis is up). The same plots, probe, max/min pins, deformed shape and
  colour bar as 3D.
- Extra plots (Plot ▾ and the Results tab ticks, offered only where they apply): round parts
  — Hoop stress (around the axis), Radial stress, Axial stress; plane stress and plane strain
  — Stress in the u direction, Stress in the v direction.
- Heads-up **Spin into 3D** (round parts only, after Animate): a small menu Off / Full 360° /
  ¾ cut-away. The cut-away leaves out one quarter so the inside shows; the view turns to look
  into it. View only, per session, not saved: the probe, max/min pins and colour bar always
  read the 2D result.
- Heads-up **Show thickness** (plane stress only): draws the plate as a slab of the study
  thickness, view only. Plane strain has no slab.
- Results tab notes: "Results are per 1 mm of thickness" (plane strain), "Forces are totals
  around the full circle" (round parts). "Re-run at high quality" switches to Tri6 for 2D.
- Pictures without a window: `SIMPLESIM_SPIN=full|wedge`, `SIMPLESIM_THICKNESS=1`,
  `SIMPLESIM_PLOT=hoop|radial|axial|stress-u|stress-v` with `simplesim --screenshot out.bmp
  --run file.ssim`. Examples in `docs/screenshots/2d-*.png`.

## M6 — full static feature set
Owner decisions 2026-12-18 (open question 9). Mock-ups:
[fixtures and loads](ui/m6-fixtures-loads-mockup.png) ·
[mesh controls](ui/m6-mesh-controls-mockup.png) · [results views](ui/m6-results-mockup.png).
The mock-ups were drawn **before** the answers; where they differ, this text wins (for
example: the hinge has no "free to slide" tick box; the soft-springs choice is off by
default; the orthotropic direction can also come from a picked edge or face).

- **Fixture ▾** gains Hinge (round faces only), Prescribed displacement (tick a direction
  to set it; unticked = free; 2D: right/up or radial/axial) and Elastic support (normal
  stiffness, per area or total). **Load ▾** gains Torque (axis from the picked round face
  or X/Y/Z through a typed point; reverse tick box), Bearing load (force vector; cosine
  push over the half of the hole facing the force) and Remote load / mass (point, force,
  moment, optional mass; connection **Rigid** (default) or Flexible). Hinge, Torque,
  Bearing and Remote load are greyed in 2D studies with the hover text "3D studies only".
  Each editor works like the existing ones (OK / Cancel, blue selection box, live
  symbols as drawn in the mock-up). Each OK is one undo step.
- **Mesh editor:** element choice and an **overall size slider** (Coarse ↔ Fine, with the
  size and an element estimate; "Type a size instead") in Simple and Advanced mode;
  **Local sizes** (on faces or edges, in a ball or circle, in a box or rectangle, each with
  a size and growth) in Advanced mode only. The listed controls are drawn in the view while
  the editor is open (tinted faces; ball and box outlines).
- **Results tab:** strain plots (equivalent strain, components, principal strains; no unit),
  a **Reactions** table (each fixture, sum of reactions, applied loads, balance error;
  moments on request), the **Hot spots** list (5 by default, up to 20; click a row to pin
  and turn to it) and **Picked points** (probe → "Keep this point"; copy, export CSV,
  clear).
- **Diagram** (toolbar): **Shear and moment between two points** (pick or type A and B;
  graphs of shear, moment, axial force and torque along A→B) and **Graph along a path**
  (straight line A→B or a chain of edges). Export CSV.
- **Iso / clip** (heads-up button): show only where the value is ≥ or ≤ a level, or an iso
  surface at the level; slider over the colour-bar range; the rest of the part is a light
  ghost. The probe and colour bar still read the full result.
- **Study settings → Parts without enough fixtures:** Stop and say what is missing
  (default) · Soft springs · Inertia relief. When on, the status strip says so after
  every run.
- **Where the choices live (built in #163):** *Parts without enough fixtures* is in the
  **Run ▾** menu and applies to the active study (one undo step per change; the status strip
  adds "Soft springs were used…" or "Inertia relief was used…" while the results are
  current). The orthotropic direction opens from the Materials tab: when the study's material
  is orthotropic the tab shows "Material direction: …" and **Set direction…**. In the editor
  click an edge or a face in the 3D view; arrows 1, 2 and 3 are drawn on the part.
- **Materials tab → New → Orthotropic:** E1, E2, E3, G12, G13, G23, ν12, ν13, ν23 (plus
  density and strengths). The direction is set per study in its Material cell: along part
  X, Y or Z (with "layers stacked in Z" for 3D printing), or from a picked straight edge
  or flat face; arrows show directions 1, 2, 3 on the part while editing.

## M7 — AI assistant
Owner decisions 2026-12-19 (open question 10). Mock-ups:
[suggestions](ui/m7-agent-suggestions-mockup.png) · [Ask AI](ui/m7-ask-ai-mockup.png); where
they differ, this text wins. Pictures of the built tab: [not connected](screenshots/m7-agent-not-connected.png),
[suggestions](screenshots/m7-agent-suggestions.png), [log](screenshots/m7-agent-log.png),
[ghost preview](screenshots/m7-ghost.png), [Ask AI](screenshots/m7-ask-ai.png).
- **Agent** tab (Simple and Advanced mode). Its top line is the connection status: **"Claude
  connected"** (with a count when several programs are connected), **"No AI connected"**, or
  "Another SimpleSim window is connected to the AI". When nothing is connected, a **"How to
  connect Claude"** panel shows two text boxes, each with a **Copy** button: the settings text
  for Claude Desktop and the command for Claude Code. The text starts SimpleSim's bridge program
  (`simplesim-bridge`, next to `simplesim.exe`); nothing uses the network. Step 3 says to restart
  Claude; the line **"Claude connected"** turns green when it has connected.
- **Suggestions:** every change the AI asks for is a pending suggestion with a plain one-line
  summary, Claude's reason (one line) and a ghost preview in the 3D view. Click a suggestion to
  see its ghost. **Apply** and **Reject** work on each suggestion; **Apply all** applies every
  pending one. Apply is one normal undo step and runs the same commands as the buttons. A run
  the AI asks for is also a suggestion ("Run study 'Bracket'") and starts only after Apply. If
  a run is already going, it waits in the "Run all" queue.
- **Toast:** when suggestions arrive while the Agent tab is closed, a small dark note at the
  lower right says, for example, "Claude suggests 3 changes" (or "Claude suggests 1 change"). The
  tab's badge shows how many are new. Clicking the note opens the Agent tab. The note goes away
  by itself after a few seconds. Nothing else opens, and the tab does not switch by itself.
- **Log:** what happened, in order: applied, rejected, run started, could not apply (with why),
  withdrawn by Claude, dropped (with why). An applied change has **Undo**. Only the newest step can
  be undone: an older entry's Undo is greyed out, with the hint "Undo the later changes first
  (Ctrl+Z)". Undo is the normal Undo (Ctrl+Z works too). A run has no Undo: it changes no setting.
- **3D view:** the AI can ask for a picture of the current view (read-only). It cannot move
  the view: the camera, plot, section, deformed shape and iso/clip change only when the user
  changes them (owner decision 2026-12-19).
- **Questions for the AI:** right-click → **Ask AI about this** (on a work tree item, a
  result plot, a warning or a hot spot) adds the item (with its details) to the Agent tab's
  "Questions for the AI" list, which the AI can read, and copies a ready-made plain-English
  question to the clipboard. The toast then says "Copied — paste it into Claude" with the line
  "Also added to Questions for the AI". Each entry shows whether Claude has read it ("Claude
  has read it" or "not read yet") and has **Remove**.
- Suggestions, questions and the log belong to the open window: they are not saved in the
  project file. They are cleared when you start a new project or open another one. Times show
  as "2 min ago" (decided by Claude: no new dependency for clock times).

## M8 — Examples and help
Owner decisions 2026-12-19 (open question 11). No mock-ups: the owner reviews in the program.
- **Start page:** opens at every start without a file. The **Home** button in the quick-access
  row opens it too. It shows recent projects (with the date), **New from STEP…**, **Open…**, and
  one card per example (picture, name, one line, **Open**). It fills the window area of the 3D
  view. **Esc** closes it. Any action on the page closes it.
- **New from STEP…** asks for the CAD file first. If you cancel the file dialog, the Start page
  stays open and your project is unchanged. If the project has changes, SimpleSim asks "Save
  changes?" first.
- **Examples** (shipped in the `examples` folder, listed in `examples.json`): bracket, plate with
  a hole, shaft in torsion, pressure tube, steel or aluminium (two studies for Compare), NAFEMS
  LE10 thick plate (held as in the NAFEMS test, with a line support), plate with a hole (flat,
  2D plane stress) and pressure vessel (spun, 2D axisymmetric). Each opens
  ready to run, as a new unsaved copy. The shipped file is never changed. Press **Run** to solve
  it.
- **Tours** (show and tell): a small box with an arrow points at one button or area at a time.
  The box shows the tour name and "step 2 of 7", a short text, **Back**, **Next** and **Close**. The tour does not
  wait for you to do the step. A tour changes nothing in the project and does not move the camera.
  An example's tour starts when the example opens. The **Tours** entry at the top of the
  help window lists every tour, with a **Show me** button for each. The **About SimpleSim**
  entry below it shows the version, build date, licence, Gmsh version, the source address and
  the third-party licence list (searchable).
- **Tour keys:** Esc closes the tour, the right arrow or Enter goes to the next step, and the
  left arrow goes back. The keys work only while the mouse pointer is over the tour box.
- **Tooltips:** most buttons and menus have one short plain-English text. Where a help page
  exists, the text ends with "F1: learn more". Press F1 over a button to open its page. Press F1
  anywhere else to open the first help page. F1 works even when tooltips are off.
- **Settings window:** the gear in the quick-access row opens it. It has one switch, **Show
  tooltips** (on by default).
- **Help window** (question-mark button after Settings, or F1): the page list is on the left, the
  page is on the right, and a search box sits above the list. **Back** returns to the last page.
  The window can be resized. The pages are built into the program, so they work offline. They
  cover getting started, most toolbar commands, supports, loads, mesh, results and plots,
  studies and Compare, 2D studies, the AI assistant, units, how accurate SimpleSim is, and keys
  and mouse.
- **Simple mode** hides hinge, prescribed movement, elastic support, torque, bearing and remote
  load from the Fixture ▾ and Load ▾ menus, the shortcut box and the search. It also hides the
  principal, Tresca and strain plots from the Plot ▾ menu and the Results tab (mesh quality shows
  in both modes since 0.9.1, see "0.9.1 — owner decisions"). Each
  menu with hidden items ends with a grey "More in Advanced mode". The right-click menu on a face
  has no Advanced-only entries, so it has nothing to hide. Items already in a project
  always show and can be edited, whatever the mode. If a hidden plot is on screen when you
  switch to Simple mode, the view changes to von Mises.
- **Supports on edges** (issue #227; owner decision 2026-12-19, so NAFEMS LE10 is held as in
  the real test): the **Fixed support** and **Prescribed displacement** editors pick faces
  **or** edges of a 3D part. While one is open, the part's CAD edges are drawn over the part.
  Click an edge to add it, and click it again to remove it. Picked edges are highlighted. Under
  the faces list: "Click faces or edges", "1 edge picked." and **Clear edges**. One fixture holds
  faces or edges, not both ("Pick faces or edges, not both. Make a second fixture for the
  other."). A roller, hinge or elastic support takes faces only. Alt-click still hides a face.
  Symbols stand along the edge (at both ends and the middle). The work tree says "Fixed on 1
  edge". Fixed support works in Simple and Advanced mode. Prescribed displacement is Advanced
  only, as above. A part from a format 4 project file stores no edge facts. Its edges are still
  read from the stored STEP file and can be picked. The editor then says that the symbols show
  after "Replace with a newer STEP file…". Picture: `docs/screenshots/m8-edge-support.png`.

## M9 — Release 1.0
Owner decisions 2026-12-19 (open question 12). No mock-ups.
- **Plot ▾ menu** lists only the plots that fit the current study: a 3D study shows no 2D-only
  plots (hoop, radial, axial, u and v stress) and a 2D study no 3D-only plots. The Results tab
  list follows the same rule.
- **Hover texts:** the set-up editors, Measure, the Compare bar, the Materials tab, the Diagram
  window and the small buttons in the Results tab use the same tooltip style as the toolbar
  (one short plain-English text, "F1: learn more" where a help page exists).
- **Study manager:** the "Studies" heading is drawn in full (not clipped at the top).
- **Hot spots:** the hot-spot list can show the largest values or the most negative values
  (a choice above the list).
- **2D iso lines:** the 2D Iso panel can draw lines of equal value, as well as the ≥ and ≤ areas.
- **Solve checks:** the checks after a run also say whether the moments balance (not only the
  forces).
- **Section view:** a max/min pin whose point is cut away by the section is hidden; Mesh style
  draws the mesh lines on the cut face; Wireframe + section draws the cut face too.
- **Flat 2D view** of an axisymmetric study draws the symmetry axis (a dash-dot line).
- **About SimpleSim:** an entry in the Help window: version, build date, licence
  (GPL-2.0-or-later), Gmsh version and licence, where the source code is, and the third-party
  licences list (from `THIRD-PARTY-LICENSES.txt`).
- **Title bar:** "SimpleSim 0.9.0 – project name" (the current version after the program name).

## 0.9.1 — owner decisions 2026-12-20
The owner's fix list from trying 0.9.0, decided in a question session on 2026-12-20. No
mock-ups. Where this section differs from the older text above, this section wins.
**Fold states are not remembered:** every start uses the defaults below (work tree, study
manager and Results tab folds).

### 1. Top row
- The quick-access row shows the **file name only** (with `*` for unsaved changes), not
  "SimpleSim <version>". The operating-system window title keeps "SimpleSim <version> – file".

### 2. Work tree (left)
- The **Overlay / Panel choice is removed**: the tree is always the translucent overlay. An
  old saved "Panel" setting is read safely and ignored.
- A small **◂ fold arrow** on the overlay folds it to a narrow strip at the left edge; click the
  strip to bring it back. Key **T** (not while typing in a box).
- Each **fixture and load row** shows the same Phosphor icon its kind has in the toolbar's
  Fixture ▾ / Load ▾ menus (tree only; not the study-manager cells or editor titles).
- **Double-click** opens the counterpart: Mesh → mesh editor; Material → Materials tab, scrolled
  to the part's material, highlighted with its details open; Results → Results tab; Part →
  Properties tab; fixtures, loads, face groups and diagrams → their editors (as before).
  Double-click on a folder heading (Fixtures, External loads, Face groups…) only folds or
  unfolds it.
- **Single click** = a brief flash (about 1 s, like clicking a reaction row): fixtures, loads
  and face groups flash their faces in the 3D view **and** their study-manager cell; items
  without faces (Mesh, Material, Part, Results) flash only their study-manager cell.

### 3. 3D view
- The **XYZ triad** sits just right of the work tree overlay (no longer hidden behind it) and
  follows the overlay's width (editor open, tree folded).
- **◀ ▶ plot buttons**, side by side, no text, directly under the colour scale (bottom right).
  They step the same plot cycle as the Results tab and the arrow keys. In Compare mode one
  pair sits under the shared legend and steps every pane together.

### 4. View cube (corner cube and Space popup)
- Face names are printed **on the face like a sticker**: perspective-mapped with the face, so
  they tilt, turn and shrink with it and never slide.
- Names **fade out** as their face turns edge-on, and vanish when it is nearly edge-on.
- Clicking a face, edge or corner (corner cube and Space popup), and Ctrl+1–7, turns to that
  view **and zooms to fit** the whole part (same as F).
- Every camera change **glides in about 0.3 s**: cube, Ctrl+1–7, F, Home view, hot-spot
  "fly to". Any click or drag stops the glide at once. Personal setting **"Smooth view
  changes"**, on by default.

### 5. Study manager (bottom)
- **Fully foldable:** a ▾ button on its heading folds it to a thin bar, e.g.
  "Studies (3) · Active: 2 Bracket heavy load ✓", with an amber mark if any study needs a
  re-run. Click the bar to unfold. Key **M** (not while typing in a box).
- **Linked cells are joined by a coloured curved arrow.** One colour per link, from a fixed
  colour-blind-safe set of about 8 colours that read on light and dark backgrounds; a link
  keeps its colour while it exists. The arrowhead points from the study the cell was dragged
  from to the study it was dropped on. The linked cells get a coloured edge matching their
  arrow. The ⇄ "linked" mark is **removed**. Arrows are only a picture (no hover or click);
  Unlink stays on right-clicking the cell.

### 6. Results tab
- Top line: **[◀][▶] side by side, then the plot name** (the arrows never move).
- Always visible, always first, ticked by default, in **both** Simple and Advanced mode:
  1. Von Mises stress (locked on, "always")
  2. Total displacement
  3. Factor of safety, with the Safety criterion choice directly under it
  4. Mesh quality, with "N elements worse than 10:1" directly under it

  Mesh quality is now shown in Simple mode too. Default cycle: von Mises → total
  displacement → factor of safety → mesh quality, then any extra ticked plots.
- Below them, **folding groups, all folded at start**: Stress (P1, P2, P3, Tresca and the stress
  components), Displacement (X, Y, Z), Strain (the strain list). Simple mode shows the top 4
  and the Displacement group only; Stress and Strain are Advanced only, ending with a grey
  "More in Advanced mode".
- **Folded at start:** Notes about this run, Reactions, Hot spots, Deformed shape and the
  colour-scale settings. Picked points stays open.

### 7. Materials tab
- Alternating material categories get **two different grey backgrounds**, so it is clear where
  each category starts and ends. Text contrast is checked in light and dark mode. Materials
  tab only.

### 8. S box
- Before typing: **Pinned** first, then **Recent** with the last five commands used. A recent
  command that is already pinned is not shown in Recent.
- A command counts as used however it was run (toolbar, key, search bar, S box).
- Recent is not remembered between sessions (empty at each start).
- Each row shows its current key on the right.

### 9. Keys and mouse (new tab in Settings ⚙)
One central binding table, used everywhere. Bindings are personal app settings (like the pins),
not project data, so they are not undoable Commands.
- Covers **every command** (the toolbar and menu commands the search bar and S box use; most
  start with no key) and the **mouse controls**: rotate, pan and zoom drags, wheel, and click
  modifiers (Ctrl-click add, Alt-click hide while picking).
- Fixed most-used-first order chosen by us (not a usage count). Mouse first, then keyboard.
  Search box at the top.
- Advanced-only commands carry a small grey "Advanced" tag; their keys work only in Advanced
  mode.
- A key binding is any key alone or with Ctrl, Shift or Ctrl+Shift (no Alt). Each command can
  have a main key and a second key.
- Mouse bindings: rotate, pan and zoom can each be on left, middle or right drag, with optional
  Ctrl/Shift.
- **Strict conflicts:** each key or mouse combination is used by one action in the whole
  program. Pressing a taken combination is refused with a plain message, e.g. "Ctrl+M is
  already used by 'Measure'. Change that one first." The old key stays.
- Fixed and not bindable: Esc, Enter, Tab.
- Reset one action, and "Reset all to SimpleSim defaults".
- New default keys: **T** = fold/unfold the work tree, **M** = fold/unfold the study manager
  (neither works while typing in a box), and a few SolidWorks-like keys for common commands.
- Current keys show everywhere: tooltips, toolbar menus, search bar results and the S box, and
  they update when changed.
- Mouse extras: Reverse wheel zoom; Zoom at cursor (on by default; off = zoom to the view
  centre); speed sliders for rotate, pan and zoom from half to double speed (today's speed in
  the middle), each with Reset.
- **Print key list:** writes a simple HTML page of the current keys and opens it in the browser
  for printing (no new dependency, no network).
- **Profiles:** a drop-down at the top of the tab. Built-in: **SimpleSim** (today's keys plus
  the new ones), **SolidWorks-like** (follows SolidWorks more closely where it differs, even if
  it drops some of our extras), **Fusion-like** and **Ansys-like** (their mouse style plus their
  keys for things SimpleSim also has: fit, views, undo, measure…; our own commands keep
  SimpleSim keys unless they would clash). Each is built from that program's published default
  shortcut and mouse lists; the sources are listed below. Built-in profiles are read-only
  (editing one makes a copy). Users can save any number of named profiles, and rename or
  delete their own. Switching while the user has their own changes asks: "Switching replaces
  your changes. Save them as 'My keys' first?" [Save and switch] [Switch] [Cancel].
- A profile may put rotate on plain left-drag. Then a click (with a small movement dead zone)
  still picks faces, and a drag rotates.
- First start (and once for anyone updating from 0.9.0): a one-time question "Which program
  are you used to?" with the four profiles.
- **Profile sources:** see "Profile sources" below the profile tables.

#### Profiles (built in #280)
The drop-down lists the four built-in profiles, then the user's own. Editing a built-in one
renames the working set to "<name> (my copy)" (kept only when saved with **Save**); the row
has **Save**, **Save as** (a name), **Rename** and **Delete** (own profiles only; names must
be new and not a built-in name). Picking another profile while the keys differ from the
saved profile asks: "Switching replaces your changes. Save them as 'My keys' first?"
**[Save and switch]** (saves "My keys", or "My keys 2"…) **[Switch]** **[Cancel]**. "Reset all
to SimpleSim defaults" also picks the SimpleSim profile. Profiles and the "asked" flag are
personal app settings (`UiSettings::profiles`; old files load as "not asked yet").

First start: a window "Which program are you used to?" with one button per built-in profile
(picture `docs/screenshots/0.9.1-first-start-question.png`). It shows once on a new install
and once for settings saved by 0.9.0. It is never shown by tests, screenshots or command-line
runs (only the real window start sets it).

Rotate on the plain left button (any profile or own set): a press that moves 4 points or less
is still a click and picks faces; a longer movement rotates and does not pick
(`view3d::dead_zone`). None of the four built-in profiles uses it (all keep the left button for
picking); the Keys and mouse tab can bind it.

Every built-in profile passes the strict conflict check (no two actions share a key or mouse
combination; test `keys::profiles`). Where a profile gives a key to one of its own actions,
the SimpleSim command that had it loses it (for example Fusion-like gives plain L to Add
force, so nothing else keeps L). Wheel zoom (towards the cursor) is the same in all four.

**SolidWorks-like** (follows SolidWorks where it differs, drops our extras: right-drag rotate,
Shift+S): Rotate middle drag; Pan Ctrl+middle drag; Zoom drag Shift+middle drag; F zoom to
fit; Ctrl+1 … Ctrl+7 views; Space view cube; S shortcut box; Ctrl+Z / Ctrl+Y; Ctrl+N / O / S;
F1 help. Everything else as SimpleSim.

**Fusion-like**:

| Action | Key or mouse |
|---|---|
| Rotate / Pan / Zoom drag | Shift+middle drag / middle drag / Ctrl+Shift+middle drag |
| Measure | I |
| Add fixture / Add load | C / L (Fusion's Simulation workspace) |
| Undo / Redo, New / Open / Save | Ctrl+Z / Ctrl+Y, Ctrl+N / O / S |
| Everything else (fit F, views Ctrl+1…7, S box, Run F5, T, M…) | as SimpleSim |

**Ansys-like** (Mechanical):

| Action | Key or mouse |
|---|---|
| Rotate / Pan / Zoom drag | middle drag / Ctrl+middle drag / Shift+middle drag |
| Zoom to fit | F7 |
| Run (Solve) | F5 |
| Front / Bottom / Right | 1 / 2 / 3 |
| Left / Top / Back | 7 / 8 / 9 |
| Isometric | H, and 0 |
| Everything else (undo Ctrl+Z, S box, Space cube, T, M…) | as SimpleSim |

Ansys's numbers 4, 5, 6 (previous view, isometric, next view) and F2, F3, F6 have no SimpleSim
counterpart yet and are not used.

#### Profile sources
The vendor pages themselves could not be opened from the cloud session that built this
(their servers were not reachable). **Every value below was taken from search-result summaries
of these pages, not from reading the pages in full.** Trust: "Official" = a summary quoted the
vendor's own help or blog page; "3rd-party" = only reseller or cheat-sheet pages, several
agreeing. Values with no source, or where sources disagreed, were not used (Fusion's zoom to
fit and standard view keys, any Measure key in SolidWorks or Ansys, Ansys right-drag box
zoom). Worth re-checking against the pages when they can be opened.

| Profile | What was used | Trust | Page |
|---|---|---|---|
| SolidWorks | Middle rotate, Ctrl+middle pan, Shift+middle zoom, zoom about the pointer | Official | https://help.solidworks.com/2015/english/solidworks/sldworks/r_Middle_Mouse_Button.htm |
| SolidWorks | Space = view orientation, Ctrl+Space = view selector | Official | https://help.solidworks.com/2015/English/SolidWorks/sldworks/r_Keyboard_Shortcuts.htm |
| SolidWorks | F fit; Ctrl+1…7 views; Ctrl+Z / Ctrl+Y; Ctrl+N / O / S; S shortcut bar | 3rd-party (agree) | https://www.brennersw.com/resources/solidworks/keyboard-shortcuts , https://www.mlc-cad.com/solidworks-help-center/solidworks-keyboard-mouse-shortcut-reference/ , https://www.innova-systems.co.uk/solidworks-keyboard-shortcuts/ , https://www.cati.com/landing/solidworks-keyboard-shortcuts/ |
| Fusion | Shift+middle orbit, middle pan, Ctrl+Shift+middle zoom | Official | https://help.autodesk.com/view/fusion360/ENU/?guid=GUID-878489CD-3A23-4303-8450-C2F4F8E410B1 and https://help.autodesk.com/view/fusion360/ENU/?guid=GUID-F0491540-0324-470A-B651-2238D0EFAC30 |
| Fusion | I = Measure; Ctrl+Z / Ctrl+Y; Ctrl+N / O / S; S = toolbox search; Simulation C = Structural Constraint, L = Structural Loads | Official (shortcut reference) | https://help.autodesk.com/view/fusion360/ENU/?guid=GUID-F0491540-0324-470A-B651-2238D0EFAC30 , https://www.autodesk.com/shortcuts/fusion-360 |
| Ansys Mechanical | F7 zoom to fit, F5 solve, H isometric | Official (hotkey page) | https://ansyshelp.ansys.com/public/Views/Secured/corp/v251/en/wb_sim/ds_shortcut_keys.html |
| Ansys Mechanical | Number-key standard views (1 front, 2 bottom, 3 right, 7 left, 8 top, 9 back, 0 isometric) | Official (DesignModeler page; same list in Mechanical guide copies) | https://ansyshelp.ansys.com/public/views/secured/corp/v251/en/wb_dm/dmVIsometricView.html |
| Ansys Mechanical | Middle rotate | Official | https://ansyshelp.ansys.com/public/Views/Secured/corp/v242/en/wb_sim/ds_Triad_View_Control.html |
| Ansys Mechanical | Ctrl+middle pan, Shift+middle zoom | Official for DesignModeler (the sister program); assumed the same in Mechanical, not confirmed | https://ansyshelp.ansys.com/public/Views/Secured/corp/v251/en/wb_dm/dm_graphicalselection.html |

#### Default keys (SimpleSim profile, built in #278)
Today's keys stay; T and M and five SolidWorks-like keys are new. Every key works only outside a
text box, except the Ctrl and F-key bindings of New, Open, Save, Undo, Redo, Help and Run (as
before). Modifiers must match exactly (Shift+T is not T; the shortcut box keeps Shift+S as its second
key).

| Action | Main | Second | Note |
|---|---|---|---|
| Rotate the view | Right drag | Middle drag | as before |
| Pan the view | Ctrl+Middle drag | | as before |
| Zoom the view (drag) | – | | new action, no default; the wheel zooms |
| Add a face to the selection | Ctrl+click | | as before |
| Undo / Redo | Ctrl+Z / Ctrl+Y | | as before |
| Save / Open / New project | Ctrl+S / Ctrl+O / Ctrl+N | | as before |
| Zoom to fit | F | | as before (every pane in Compare) |
| View cube | Space | | as before |
| Shortcut box | S | Shift+S | as before (Shift+S kept as a second key) |
| Run | F5 | | as before |
| Measure | Ctrl+M | | new |
| Fixed support ("Add fixture") | Ctrl+Shift+F | | new |
| Force ("Add load") | Ctrl+Shift+L | | new |
| Mesh | Ctrl+Shift+M | | new |
| Next plot / Previous plot | Right arrow / Left arrow | | as before |
| Fold or unfold the work tree | T | | new |
| Fold or unfold the study manager | M | | new |
| Help | F1 | | as before |
| Front, Back, Left, Right, Top, Bottom, Isometric view | Ctrl+1 … Ctrl+7 | | as before |
| Every other toolbar command and plot | – | | can be given a key |

Fixed, never bindable: Esc (close or cancel), Enter (confirm), Tab (next box), the mouse wheel
(zoom; Reverse wheel and the speed apply), a plain click (pick a face), right-click (face
menu), Alt+click (hide a face while picking, or pick the face behind).

Why these new keys: SimpleSim already uses the plain letters S, F, T, M and Space, and
SolidWorks itself has Ctrl+letter keys for its common commands. SolidWorks Simulation ships no
default keys for fixtures, loads or meshing as far as we know (to be checked), so the new ones
follow the same Ctrl / Ctrl+Shift pattern and keep the plain letters free.

## 0.9.2 — owner decisions 2026-12-20
Extra loads and fixtures, design study and PDF report, decided in a question session on
2026-12-20 (six rounds of multiple-choice questions). No mock-ups. Where this section differs
from the older text above, this section wins.

### 0. Scope and 0.9.1 feedback
- **All seven items are in 0.9.2** (no split into 0.9.3). Build order: loads and fixtures
  first, then the error estimate, the design study, and the PDF report last.
- **No fixes from 0.9.1 come first.** The owner has not looked closely at the study-manager
  link arrows yet: they **stay nearly straight** in the gaps between columns (as built in
  0.9.1). Ask again only if the owner raises it.

### 1. Load by equation
- **Which loads:** **pressure** and **force per area** (a force spread over the picked faces
  whose size changes with position). 3D faces and 2D edges. Displacement by equation is not
  in 0.9.2.
- **Variables:** `x`, `y`, `z` (mm) in the global axes, or in a local coordinate system
  (item 3) if one is picked; `r` = distance (mm) from that system's Z axis (global Z when no
  system is picked). No angle variable.
- **Entry:** a **formula box** (e.g. `0.1 + 0.02*z`). Typing errors show at once as a plain
  message under the box ("Unknown name 'q'. Use x, y, z or r."). Operators `+ - * / ^`,
  brackets, `pi` and common functions (sin, cos, tan, sqrt, abs, exp, ln, min, max); sin, cos
  and tan take radians (the help text says so).
- **Preview:** the picked faces show the load as **colours in the 3D view** while the editor
  is open, with the min and max value and units (MPa for pressure, MPa = N/mm² for force per
  area) under the box.
- A plain number in the box is the same as today's fixed value.

### 2. Centrifugal load
- **Speed in rpm** (rad/s shown beside it, read-only).
- **Axis:** pick a **round face or round edge** (its axis), or choose **global X, Y or Z**.
- **Angular acceleration** (rad/s², speeding up or slowing down): **Advanced mode only**.
- The load itself is in **Simple mode**. Uses each part's density, like gravity.

### 3. Local coordinate systems
- **Made by:** (a) **3 points** (origin, a point on X, a point in the XY plane); (b) a **face
  plus an edge** (Z = the face normal, or a round face's axis; X along the edge); (c) **typed**
  origin (mm) and three angles (degrees).
- **Used in:** **loads** (force direction, the equation's x/y/z/r, the centrifugal axis),
  **fixtures** (prescribed movement directions), **results** (displacement and stress
  components along its axes, and in cylindrical form: radial, hoop, axial). Not in probes and
  path graphs (they stay in global axes).
- **Shown:** a new **"Coordinate systems" folder in the work tree**; each system shows as a
  small labelled X/Y/Z triad in the 3D view while it is selected or used by the open editor.
  **Advanced mode only**, so Simple mode stays uncluttered.

### 4. Cylindrical fixture
- On a **round face**. Three directions: **radial**, **round the axis**, **along the axis**;
  each one **Free**, **Fixed**, or a **given movement** (mm; round the axis in degrees).
- **Axis from the picked round face** (as the hinge does today); a local coordinate system is
  not needed. **Advanced mode.** 3D only.

### 5. Error estimate plot (accuracy topic; a guide only, it changes no result)
- **Method: Zienkiewicz–Zhu (ZZ)** smoothing: compares each element's raw stress with a
  smoothed stress. Explained to the owner: standard in most FEA programs, good at finding
  coarse areas, tends to under-guess the true error a little on very coarse meshes; it is
  also the base for 0.9.3 adaptive meshing.
- **Shown as a colour plot in %** (error per element as a percentage of the stress level)
  plus **one line "Estimated overall error: 4 %"**.
- **"Refine here" hint** in plain text ("The mesh may be too coarse near the picked faces
  (error 12 %)") with a **one-click button** that adds an (undoable) local mesh control on
  those faces. The user runs again themselves.
- **Mode:** the plot is **Advanced**; the short hint also shows in **Simple mode** when the
  overall error is **over 10 %**.

### 6. Design study (run one setting over a range and compare)
- **What can vary:** a **load or fixture value** (force, pressure, torque, speed, prescribed
  movement, …), the **material** (a list), the **mesh size**. One setting per design study
  (no grids of two settings).
- **Values:** **from / to / steps** or a **typed list** ("100, 200, 450"). Materials are
  always a list.
- **Compared:** a **table** (one row per run: varied value, max von Mises, max displacement,
  min factor of safety, pass/fail), a **graph** of any column against the varied value, click
  a row to see that run's 3D plot, **open runs side by side in the Compare view**, export the
  table to CSV.
- **Runs one after another** (each run already uses all cores), with progress and Cancel.
- **Saved:** the design study set-up and its **table** are saved in the project; the full
  results of each run are **not** saved (they stay in memory during the session; after
  reopening, clicking a row or comparing re-runs that row).

### 7. PDF report
- **A real PDF file**, written directly by SimpleSim with the new library **krilla**
  (MIT OR Apache-2.0, GPL-compatible; owner OK 2026-12-20). Its helper libraries must also
  have GPL-compatible licences (listed in `THIRD-PARTY-LICENSES.txt`).
- **Content:** set-up (part picture, material, fixtures and loads with a picture each, study
  type, units); mesh (element type and count, picture, quality and error-estimate summary);
  results and checks (chosen plots with min/max, solve checks with pass/warning); the design
  study table and graph if there is one; a **notes** box the user types in.
- **Title page:** report title, author, company, date and an **optional logo** (PNG/JPG)
  picked once and remembered in Settings.
- **Pictures:** the user ticks the plots wanted (von Mises, displacement and factor of safety
  ticked by default); each is drawn from the **current camera view**.

### Small cleanup riding along
- The unused settings `tree_open` and `tree_width` are removed (old settings files still load).

### Details chosen by Claude (not asked; change on request)
- The formula box's list of functions, and that sin/cos/tan take radians.
- The cylindrical fixture is 3D only (like the hinge; in 2D the existing roller and
  displacement fixtures already act along the axes).
- Design study (#306): the entry point is a toolbar button "Design study" next to Compare,
  **Advanced mode only** (Simple mode shows nothing new); it opens a floating window with the
  set-up, Run / Cancel, the table and the graph. Pass (column "Pass (von Mises)") means the
  smallest von Mises factor of safety (yield strength divided by von Mises stress) is at
  least 1, the same as the command line and MCP. Values are typed and results shown in the
  project's display units; the CSV is in display units with the units in its header (the
  command line and MCP say "mm, N, MPa"). A table made before the study changed (any
  load, fixture, mesh, material or part edit) shows "These results are from before a change -
  run again", its rows are greyed, it cannot be shown or compared, and the CSV, command line
  and MCP mark it out of date (each row keeps a fingerprint of the base study's inputs, file
  format 8). The full results of the last 12 runs stay in memory. Picture: `docs/screenshots/0.9.2-design-study.png`.
- The "over 10 %" Simple-mode threshold, the default ticked report plots, the design-study
  table columns (incl. pass/fail) and its CSV export were written in the answer options the
  owner chose; they are recorded as answered.

## 0.9.3 — owner decisions 2026-12-21
Better meshes and loads on part of a face, decided in a question session on 2026-12-21 (six
rounds of multiple-choice questions). No mock-ups. Where this section differs from the older
text above, this section wins.

### 0. Scope and 0.9.2 feedback
- **Both items are in 0.9.3**: adaptive meshing with a convergence graph, and split lines.
- **Nothing in 0.9.2 to fix first.** Three small open points ride along: the error estimate on
  very coarse high-quality meshes (examine, improve if possible), the coordinate-system
  drop-down in the 2D edge editors, and the component plot in the Plot menu and the PDF report.

### 1. Adaptive meshing (accuracy topic)
SimpleSim runs the study, finds where the error estimate is large, makes the mesh finer there
and runs again. It applies to 3D and 2D studies (plane stress, plane strain, axisymmetric).
- **Stops at a target error** (5 % at the start). It also stops at **5 passes** or **300 000
  nodes**; all three can be changed per study. When a limit stops the run before the target,
  SimpleSim says so clearly.
- **The target is the overall estimated error.** The estimated error **at the highest stress**
  is shown too, with a warning when it is above the target.
- **Refines everywhere by error:** each area gets the element size its error needs; areas with
  a small error may become a little coarser.
- **Sharp corners** (the stress keeps rising and never settles): SimpleSim says that the
  stress at this point does not settle and the maximum is not reliable, **marks the point in
  the 3D view**, **stops refining there**, goes on in the other areas, and leaves that small
  area out of the target error, with a message that says so.
- **Kept:** the full 3D result of the **last pass only**, plus the numbers of every pass.
- **Mode:** Simple mode shows one tick box in the Mesh editor, **"Improve the mesh
  automatically"**. Advanced mode also shows the target error, the passes and the size limit.
- **Elements:** turning it on changes the element type to **high quality**, and the editor says
  so. The user can change back to draft.
- **Run again:** every run starts from the study's own mesh settings, so the same input always
  gives the same answer. The **automatic re-run is off** for adaptive studies.
- **Design study:** a switch **"Adaptive meshing in each run"**, shown only when the study uses
  adaptive meshing, **on at the start**. Off = one run per row on the normal mesh; the table
  then says that adaptive meshing was off. The window warns that on takes longer.

### 2. Convergence graph
- **Values:** maximum von Mises stress, maximum displacement, and estimated error % (with the
  target as a dashed line). One value at a time, picked from a list.
- **Horizontal axis:** pass number, with a small switch to the number of elements.
- **Place:** a **"Convergence" group in the Results tab** with the graph and the table of
  passes; it opens in a larger window. The **PDF report includes it automatically** when the
  study used adaptive meshing.

### 3. Split lines (a load or fixture on part of a face)
The part's shape does not change; a face is only divided into pieces that can be picked.
- **Four ways to split a 3D face:** a **plane cut** (X, Y or Z at a position, or parallel to a
  flat face; flat and round faces), a **circle on a flat face** (centre and diameter), a
  **line between two points** on a flat face (it runs on to the edges of the face), and an
  **offset from a straight or round edge** (flat faces only).
- **2D studies:** an edge of the 2D shape is split at a point, given as a distance from one end
  or a % of its length.
- **Work tree:** a **"Split lines" folder below the part**, shown only when there is a split.
  Added from the part's right-click menu or from the load and fixture editors. Simple and
  Advanced mode.
- **Existing loads and fixtures** on a face that is then split **stay on all its pieces**, so
  the physics does not change. Results show as out of date because the mesh changes.
- **Re-importing a changed CAD file removes all splits** of that part. The import window lists
  them before the user accepts. A load or fixture that was on **all** the pieces of a face goes
  back to the full face; one that was on **only some** pieces is kept as **"needs faces"**, so
  Run stops until a face is picked. One undo restores everything.

### Details chosen by Claude (not asked; change on request)
- The table of passes belongs to the results: like all results it stays in memory during the
  session and is not saved in the project file.
- Re-importing the **identical** CAD file still changes nothing, so splits stay.
- Areas are not made coarser than the user's own local mesh sizes, and only a little coarser
  than the first mesh.
- A pass whose mesh would go over the node limit is made to fit the limit or is not solved.

## 0.9.4 — owner decisions 2026-12-22
Assemblies: several parts in one study, joined together and with connectors. Decided in a
question session on 2026-12-22 (eight rounds of multiple-choice questions). No mock-ups. Where
this section differs from the older text above, this section wins.

### 0. Scope and 0.9.3 feedback
- **Nothing in 0.9.3 to fix first.** The choices Claude made in 0.9.3 (docs/STATUS.md) are
  confirmed as they are.
- **In 0.9.4:** bonded parts, then the connectors **rigid link, spring, pin, bolt, in that
  order**. If something unexpected happens, the last one moves to a later release and the owner
  is told. **Welds come later.**
- **Riding along:** only the test that closes issue #68 (the command-line bracket example).
- **A study with one part** looks the same and gives exactly the same results as in 0.9.3.

### 1. Parts
- **A CAD file with several solid bodies** opens a window with a tick list: name (from the CAD
  file when it has one) and size X × Y × Z per body, all ticked at the start; pointing at a row
  lights up the body. Each ticked body becomes its own part at its place in the file. A file with
  one body opens directly, with no window, as before.
- **More files:** "Import part" adds the new part to the active 3D study, beside the parts already
  there. The CAD position is kept. A **Move part** editor moves and turns a part with typed
  values (X, Y, Z and angles) or puts a picked face against a face of another part.
- **Parts per study:** each study has its own list of parts with ticks.
- **Replace the CAD file:** old and new bodies are matched by name, position and size, and the
  list is shown before the user accepts. Loads, fixtures, joints and connectors on matched parts
  stay. New bodies are added. A missing body is listed, and items that used it are kept as "needs
  faces". One undo restores everything.
- **Materials:** the study's material applies to all parts; any part can have its own (right-click
  the part, or drop a material on it). The factor of safety uses each part's own strength.
  A material direction (wood, layers), typed or picked, **turns with its part**; the editor and the
  results show where it points after the turn (owner decision 2026-12-22).
- **A loose part** (not joined, connected or held) stops the run before it starts, with its name:
  "The part 'Lid' is not held or joined. Add a joint, a connector or a fixture, or remove it from
  this study." A click selects the part. The soft-springs setting works as before.

### 2. Joints (accuracy topic)
- **Found automatically**, and listed in the work tree. The user can change or switch off a joint,
  or add one by picking faces on two parts.
- **Three types:** **Bonded** (at the start), **Sliding** (the faces can slide but not separate or
  go into each other, no friction; a warning shows where the joint pulls, because real faces would
  open there) and **Not joined**. Real contact comes in a later release.
- **Mesh:** a shared mesh across the joint where the faces really touch (as exact as one solid). Where
  that is not possible (small gap, difficult geometry), two separate meshes are tied together by
  calculation; the results then name the joint and say that the stress within one or two elements
  of it is less exact.
- **Gap that counts as touching:** 0.01 mm, or 0.01 % of the assembly size if that is larger. The
  user can type a larger gap for the study or for one joint; the results name the joint and its
  gap.
- **Overlap:** below the gap limit it counts as touching. A larger overlap stops the run with the
  names of both parts and the depth.
- **Joint edges:** the stress there can keep rising and never settle. The number stays visible
  with the "not reliable" mark of 0.9.3, and the results also give the highest stress away from
  joints and connectors.

### 3. Connectors (accuracy topic)
Each connects faces of one part to faces of another part.
- **Rigid link:** picks only; the two places move as one stiff piece. Results: force and moment.
- **Spring:** between two parts, or a part and the ground. Stiffness along its line; Advanced mode
  adds sideways and turning stiffness and a starting force. Results: force, moment, and how much
  it gets longer or shorter.
- **Pin:** pick the round hole faces it goes through. A real pin at the start (diameter from the
  hole, material; it bends and shears); a tick makes it fully stiff. The parts can turn round it;
  two ticks also stop turning and sliding along it.
- **Bolt:** pick the round edge under the head, then the round edge under the nut, or the hole face
  for a threaded hole. SimpleSim suggests the size from the hole; "Same bolt in all equal holes"
  copies it. Size M3 to M36 and strength class 4.6 to 12.9, or a custom diameter and material.
  Tightening as a force, or as a torque with a friction factor (0.2 at the start); a torque gives
  only an approximate force (about ±25 to 30 %), and the results say so.
- **Bolt or pin through a bonded joint:** the editor shows a tick, on at the start, "Change the
  joint between these parts from Bonded to Sliding" (one undo with the bolt or pin).
- **Results per bolt and pin:** pull, shear, bending, torque and a factor of safety against yield,
  with the formula and its source, and a note that this is not a full check to a design code (no
  thread stripping, fatigue or slip).
- **Near holes:** without contact the pressure on the hole wall, plates that open and load carried by
  friction cannot be shown. The stress within about one hole diameter of a bolt or pin gets the
  "not reliable" mark, with a plain sentence in the results and the report.

### 4. Screens
- **Work tree:** folders **Parts** (each part's material and an eye icon), **Joints** and
  **Connectors**. The last two show only when the study has several parts or a connector. With one
  part the tree looks as before.
- **Show and hide:** right-click a part in the tree or the 3D view: Hide, See-through, Show only
  this, Show all; the eye icon hides. View only: a hidden part is still calculated, and the status
  line says how many are hidden.
- **Exploded view:** a simple slider that moves the parts away from each other, on screen only;
  results move with the parts.
- **Results:** all visible parts have one colour scale; a **"Show results for"** list limits the
  plot, scale, maximum and minimum to one part. A table gives the highest stress and lowest factor
  of safety per part. Groups **Joints** and **Connectors** list the forces.
- **Simple mode:** Parts and Joints folders, Bonded / Not joined, move a part, material per part,
  bolts with size, class and force, and the bolt's "Bonded to Sliding" tick. **Advanced mode** adds
  Sliding by hand, the gap limit, pins, springs, rigid links and all extra values.
- **PDF report:** automatic for an assembly: parts with material and mass, joints, connectors with
  values, highest stress and factor of safety per part, forces per joint and connector, the bolt and
  pin check, and the "not reliable" notes. A one-part report stays as before.
- **Example:** one new example, a bracket bolted to a plate of another material, with a short tour.

### 5. Together with other features
- **Adaptive meshing works** with assemblies: all parts are refined together, and joint edges and the
  areas near connectors are left out of the target, like sharp corners.
- **Refused with a clear message in 0.9.4:** several parts or connectors in a **2D study** (one part, as
  before) and **split lines** on a part of an assembly study. Both work as before with one part.
- A **design study** of an assembly study was refused too until 0.9.6; it works now (see 0.9.6).

## 0.9.5 — owner decisions 2026-12-23
Fine model (submodelling): a small area of a part gets its own fine mesh. Its cut faces move as
the run of the full part (the "full run") moved them. Decided in a question session on 2026-12-23
(three rounds of multiple-choice questions). No mock-ups. Where this section differs from the older
text above, this section wins. On screen the words are **Fine model** and **full study**, not
"submodel".

### 1. Area and place in the program
- **Pick the area** in three ways, all of which end in a **box**: "Look closer here" on a hot spot
  in the results, "Look closer here" on picked faces, or a box by hand (typed centre and size, or
  dragged sides in the 3D view). A sphere is not in 0.9.5.
- **Inside the full study:** a fine model is an item in the work tree below its study, not a study
  of its own. A study can have several.
- **Study types:** 3D studies with one part only. Assemblies and 2D studies refuse with a clear
  message.
- **Shape:** the fine model uses the same CAD shape as the full part. A second CAD file with more
  details comes later.

### 2. Loads and fixtures
- The part of each load and fixture that is in the area applies automatically, with the same
  pressure or force per area. Gravity and spin apply too. They are **locked**: the user changes
  them only in the full study.

### 3. Accuracy
- **Cut check:** the stress on the cut faces is compared between the full run and the fine model.
  Above the limit a warning shows, the cut face is coloured and "Make the area larger" is offered.
  The results stay visible, and the measured difference always shows.
- **Limit:** 5 % of the highest stress in the fine model **away from sharp inside corners and the
  edges of fixtures** (owner decision 2026-12-23): there the stress rises without end as the mesh
  gets finer, which would make the check easier to pass. Both stresses are shown. Without such
  places they are the same. Advanced mode can change the 5 %.
- **Measure:** the difference that 95 % of the area of a cut face stays within; the largest
  difference at one point is shown too (owner decision 2026-12-23, after 452 test runs: 3 of 128 bad
  runs missed, 93 of 324 good runs flagged). The program never calls a passed check a proof.
- **Draft full run:** SimpleSim first runs the full study again at high quality, for the fine model
  only, and says so. The user's mesh setting does not change. (Owner decision 2026-12-23. It
  replaces the first answer, "allow with a warning", after a test: 58 % stress error in the fine
  model with a draft full run of 2 elements through the depth, 0.1 % with high quality.)
- **Out of date:** a change to the full study marks its results and those of its fine models "Out
  of date". Run on a fine model then runs the full study first, then the fine model, and says so.

### 4. Results and modes
- **3D view:** the full part in grey and see-through, the fine area in colour at its place. A switch
  changes between "Fine area" and "Full part".
- **Compare:** a small table (highest stress, lowest factor of safety and largest displacement in
  the area: full run, fine model, difference in %, and the cut check), and side by side with the
  compare view, one colour scale and one camera. **No section in the PDF report** in 0.9.5.
- **Simple mode:** "Look closer here" with the suggested box and automatic mesh. **Advanced mode**
  adds typed box sizes, mesh size and the warning limit.

### 5. Claude's choices (the owner can change them)
- The box has its sides along global X, Y and Z.
- The fine model has a high-quality mesh at the start.
- Where a fixture and the cut meet, the fixture wins; the largest disagreement is reported.
- A load that has no simple force per area (bearing, remote) is accepted only when its faces are
  fully in the area or fully outside it. If the cut goes through them, the run stops and names the
  load.
- The warning names both possible causes: the cut is too near the detail, or the mesh of the full
  run is too coarse there.

### 6. As built (#357, #358; details chosen by Claude, the owner can change them)
- **Work tree:** one click on a fine model shows its results; a double-click opens its editor.
  **Run** is beside the name.
- **Back to the full study:** click **Results** in the work tree.
- **3D view:** the grey, see-through part is drawn behind the coloured fine area.
- **Failing cut check:** the failing cut faces are painted magenta, a colour that neither
  colour map uses, with "Cut check failed here" beside the switch.

## 0.9.6 — owner decisions 2026-12-23
Shells and beams: thin parts calculated as a surface with a thickness, and long parts calculated as
a line with a cross-section. Decided in a question session on 2026-12-23 (four rounds of
multiple-choice questions). No mock-ups. Where this section differs from the older text above, this
section wins.

### 0. Scope
- **Shells and beams together** in 0.9.6 (the owner did not want two releases).
- **3D studies only.** A study with solids only looks the same and gives exactly the same results as
  before.
- **Not in 0.9.6** (offered and not chosen): the automatic middle surface of a thin solid, a beam made
  from a long solid, standard steel profiles (IPE, HEA …), typed section values, beams joined to
  solids, force and moment diagrams in the 3D view, a table of beams.

### 1. Shells
- **From picked faces:** the user picks faces of a thin solid; SimpleSim makes the shell half the
  thickness below them.
- **From a surface CAD file:** a STEP or IGES file with surfaces that have no thickness.
- **Thickness:** measured and shown for a thin solid, and the user can type another value. For a
  surface file the user must type it. Each face can have its own value.
- **Position of a surface from a file:** the middle of the sheet at the start. Advanced mode can
  change it to "surface is the top" or "surface is the bottom". The 3D view shows the thickness.
- **Sheet joints:** edges and faces that touch in the CAD part are joined automatically although their
  middle surfaces do not touch. The calculation keeps the real distance. Each joint is in the work
  tree and can be switched off. An edge that only goes through another sheet, as the end of a wall does at the
  end of the plate below it, gets no joint of its own if the two are joined already.
- **Mesh:** high quality at the start (solids keep draft at the start). Draft is a choice, but not together
  with adaptive meshing: "Adaptive meshing needs high-quality shell elements. Turn adaptive meshing off first
  to use draft elements." With draft shells the estimated error says "with draft shell elements the real
  error can be 2 times as large or more".
- **Held edges of thin curved sheets** (owner decision 2026-12-23): the automatic mesh becomes finer
  there, because such a sheet bends in a narrow band; the run takes longer.

### 2. Beams
- **Drawn in the app:** points, typed or clicked, connected with lines.
- **From a CAD file:** the lines of a STEP or IGES file; each line becomes a beam.
- **Lines that touch** (owner decision 2026-12-23): where a line ends on the middle of another line,
  SimpleSim divides the other line there and **joins the beams stiffly**, and the import message says
  in how many places. Lines that only cross are not joined (braces often pass each other); the message
  gives their number. Of two lines on the same place one is kept, and the message says so.
  Joints on a line within 0.1 mm of each other are made one point, and lines shorter than that are left
  out, so that no tiny beam is left; the message says so. Ends that miss a line by up to 1 mm are not
  joined; the message gives their number and the largest gap.
- **Loose lines next to a solid** (owner decision 2026-12-23): they do not change the mesh of the solid.
- **Cross-sections:** round bar, round tube, rectangle, square and rectangular tube, I, channel (U),
  angle (L) and T, with typed sizes and a small picture.
- **Joints:** beams that share a point are joined stiffly. In Advanced mode a beam end can be changed
  to a hinge.

### 3. Together in one study
- **Beams with shells** and **shells with solids** work in one study. Stress close to a shell-to-solid
  joint is less exact, and the results say so.
- **Beams with solids:** refused with a clear message.

### 4. Accuracy limits (accuracy topic)
- **Below about 10 times** (size against thickness for a shell, length against section height for a
  beam): the run continues, with a warning that names the part and stays in the results and the
  report.
- **Below about 3 times:** the run stops and tells the user to use a solid.
- Both limits are checked against solid models before they are fixed. If the check gives other values,
  the owner decides.
- **Small tabs and stubs** (less than 10 % of a part or frame that is thin enough otherwise): one note
  and no stop, also below 3 (owner decision 2026-12-23).
- **Pressure on a curved sheet acts on the real surface** (owner decision 2026-12-24: "Pressure on a curved
  sheet should interact with the real surface"). The load is the pressure times the area of the side that
  it pushes on, the top or the bottom of the sheet with its thickness, wherever the surface is drawn. Where sheets
  meet at a fold, or two parts are joined edge to edge, their real sides end where they meet, so a closed tank stays
  in balance. Nothing pushes where another sheet of the part, or of a joined part, stands on the face: a lid that goes on
  beyond its wall has the load on what is open inside and beside the wall, the same as one part or as two. A force per area with a direction keeps that direction exactly: square to the sheet it counts like
  a pressure, along the sheet on the drawn surface, and in between evenly from one to the other. A force in N stays what was typed, and a flat sheet has the same load as before. When the load
  differs by more than 1 % from the pressure times the drawn area, a quiet note says so and names the faces; Simple mode
  does not show it, as the result is right. How much the edges of joined parts cover has one note of its own for each pressed
  part, with the sum of all joints; from 10 % of the pressure times the drawn area on Simple mode shows it too.
  *This replaces "Drawn middle", the decision of earlier the same day, by which the pressure acted on the area of
  the drawn surface: the stress of a tube of 10 times its wall was then 8 % too high with pressure inside and 9 %
  too low with pressure outside.*
- **Two shapes of folded sheet on a solid block move about 10 % too far, and a note says so** (owner decision
  2026-12-24): a foot thicker than its upright (measured +9.5 % for 5 and 3 mm) and an angle between the legs
  below 90° (measured +10.8 % for 60°). No better method for them in 0.9.6. Beyond that it is more, and
  the note says the larger figure: +13.7 % for 6 and 3 mm, +23.5 % for 8 and 3 mm, +21 % for 45°, +47 % for
  30°. Owner decision 2026-12-25 for these: "Just show a note". The run does not stop.
- **Twisted beams with an open section** (I, channel) held at an end get extra stress there (held
  warping). 0.9.6 does not calculate it. When it matters, the results and the report **warn with a
  number**: they name the beam and give an estimate of the extra stress ("about 10 MPa more at the held
  end"). The full calculation can come in a later release.
- **Inside corners of beam sections** (angle, channel, I, T, rectangular tube): the highest stress and the
  factor of safety **include the corner peak under twist and shear**, for a normal rounding (as large as
  the thinner wall). Bending stress does not change. A note says which rounding was used.
- **Both warnings about stress that is higher than shown** (held warping, and any corner effect that is not
  included) show **in Simple mode too when the missing stress is more than about 10 %** of the highest
  stress shown; below that only in Advanced mode. This differs from the rule above that accuracy warnings
  are for Advanced mode only.

### 5. Results
- **Shell stress:** the plot opens with the **higher value of the two sides** at each point. A list
  changes it to top, middle or bottom.
- **Beams:** drawn with their real cross-section and coloured by stress, movement or factor of safety,
  together with the shells and solids. **Graphs** along a selected beam: pull, shear, bending moment
  and torque, with the highest and lowest values.

### 6. Together with other features
- **Must work in 0.9.6:** bolts and pins through holes in shells (the area near the hole gets the "not
  reliable" mark), adaptive meshing on shells, and a design study (for example sheet thicknesses and
  tube sizes).

### 7. Simple and Advanced mode, examples
- **Simple mode:** make a shell from faces or a surface file, thickness, draw beams, basic sections,
  stress and movement plots. **Advanced mode** adds the top / middle / bottom list, the position of the
  thickness, beam end hinges, and the force and moment graphs.
- **Examples:** two new ones with a short tour: a sheet metal bracket as a shell, and a small tube frame
  drawn as beams.

**As built (#371; details chosen by Claude).**
- **Toolbar:** a new group with **Shell** and **Beams**, stacked, between New study and Material; in
  both modes, grey with "3D studies only" in a 2D study. Also: right-click a face → "Make a shell
  from this face"; right-click a Part row → "Calculate as a shell…", "Change the shell…",
  "Calculate as a solid again".
- **Shell editor:** one row per face (name, thickness box with the measured value in grey, ×),
  "All faces … Set all" for several faces, the reader's notes and what would lose faces below.
  While it is open the CAD shape is shown; after OK the sheet with its thickness. "Surface is the
  middle / top / bottom" (Advanced, surfaces from a file) is one choice for all picked faces.
- **CAD files:** a file with surfaces or lines opens the Import window: solids ticked at the start
  when there are any, one tick for all surfaces with one thickness for them (change single faces
  afterwards), one tick for all lines, and the reader's messages under the list. A file with solids
  only imports as before.
- **Beams editor:** clicks put points on a drawing plane (X–Y, X–Z or Y–Z at a typed height) with a
  grid; positions are rounded to 1 mm (0.1 in). "Join each new point to the one before" is on.
  A click on a beam picks it; its cross-section, turn and hinges are changed in the editor. A point
  typed on the middle of a line is named, with a button that divides the line there. OK is one
  undo step.
- **Cross-section editor:** kind, name (made from the sizes when left empty), sizes and a picture.
  "New cross-section…" in the Beams editor comes back to it.
- **Turning a section** and **end hinges** show in Advanced mode, and in Simple mode when already
  set.
- **Fixtures and loads on beams:** Fixed, Prescribed displacement, Force and Torque take clicked
  beams or points of one frame (a torque: points only); Force and Torque also edges of a shell.
- **Work tree:** a shell has a line "Shell, 2 mm" under the part; folders **Beams** (frames, their
  beams) and **Cross-sections**; **Joints** shows also for one shell with joints, or shells with
  beams. A frame's menu: Edit, Rename, Material, Replace with a newer STEP file, Remove from this
  study, Delete.
- **Mesh editor:** in a study with a shell, "Shells: Draft / High quality"; "Element" is then for
  the solids.
- **Design study:** "Setting to vary" also lists the thickness of each shell of the study (all
  faces; faces that share a thickness; single faces up to 12) and every size of each cross-section
  that its beams have. A row whose value changes which joints there are says so under the table
  ("Run 2: joint … is gone …").
- **Number boxes** of the shell, beam and cross-section editors are as wide as their number.
  Lengths are shown rounded (mm: 3 decimals, inch: 5, m: 6); the stored value stays exact
  while the box is not changed. A new cross-section in an inch project starts with round
  inch sizes.
- **An unfinished drawing of beams** is not lost by accident: "Beams" again keeps it, Ctrl+Z
  and Ctrl+Y take its last step back and forward, and another editor, New, Open or closing
  the window first ask "Keep the beams you are drawing?" (OK / Discard / Stay). Cancel does
  not ask. In a project without a study, OK makes one in the same undo step.
- New beams go into the study that is shown when OK is clicked, and the editor says which
  ("OK adds these beams to study 'x'", or that OK makes Study 1). Boxes of an open shell,
  cross-section or beams editor are rewritten when the units change. An editor panel ends
  above the Studies area and the status bar and scrolls.
- A box that holds no number ("1,5", "abc") says so and places or turns nothing. OK and
  Cancel of the Beams editor stay in sight; the list of points and lines scrolls by itself.
- **Deleting beams** (menu of the beams, also of the grey rows "(not in this study)") takes
  them out of their studies in one undo step; it is refused, naming the user, while a fixture,
  load, joint made by hand or design study uses them. Deleting the last line deletes the
  beams.
- On screen the things drawn are called **beams**, never "frame" (command and file names
  keep "frame"). A part and beams from one file are called "name surfaces" and "name lines",
  and joints on beams name both sides ("Beams 'x' point 2 – Part 'y' face 1").
- A study without solids offers no solid element choice and no "Draft (Tet4)".
- Pictures of these screens: `docs/screenshots/0.9.6-*.png`, made with
  `SIMPLESIM_THIN=shell-editor|shell|import|tree|beams|section|load|mesh|menu|question|design` (add `-dark`) and
  `simplesim --screenshot out.bmp`.

**As built (#372, result screens; details chosen by Claude).**
- **Side of the sheets:** the list "Side of the sheets:" at the top of the Results tab (Advanced):
  Highest of both sides, Top, Middle, Bottom. A view choice for the session, not saved, no command;
  Simple mode always shows the highest of both sides. The colour bar's title ends with "highest of
  both sides", "top side", "middle" or "bottom side" ("sheets: …" when the study has solids too).
  Plots of movement, mesh quality and error estimate have no sides.
- **Drawing:** both faces of a sheet show the chosen side. Beams have their real outline, ends
  closed. In the deformed shape every corner moves by its turn and movement. Mesh quality and error
  estimate draw what has no value grey. Iso / clip is refused, with a message, for studies with
  shells or beams. Mesh quality is worked out for solids only.
- **Graphs:** "Graphs along a beam…" in the Results tab (Advanced) opens a window "Forces along a
  beam": Pull, Shear (along y and z), Bending moment (about y and z), Torque, each with its highest
  and lowest value marked and written under it. A beam is chosen in the list or by clicking it.
  "Go on along the straight line" (on at the start) also takes the beams that go on in a straight
  line where exactly two meet, so that a load there shows as a step.
- **Warnings:** the plot's name and the line with the highest and lowest value come first.
  Under them the warnings for Simple mode, in both modes, under a header "N warnings" (open at
  the start) in a box of about 120 points that scrolls, so that they never push the result or
  the plot list out of sight. Under the box, when the display units changed after the run, the
  line that says in which units the warnings are. Advanced adds "All warnings and notes". Simple mode leaves the other shell and beam notes out of
  "Notes about this run" and of the parts' notes.
- **Report:** set-up and plot pictures draw sheets and beams; a report made in Advanced mode (and
  from the command line or an AI program) has graphs for up to 6 straight rows of beams, those with
  the highest stress. Plot pictures show the highest of both sides. "Model" says what the study
  is made of ("3D shells and beams"); a force says "on the point", "shared between the beams"
  and so on. The CSV export says that sheet stress is the higher of both sides.
- **Picked points:** a point on a sheet or a beam keeps what was clicked (the side of the
  sheet, the place on the cross-section). The table shows the clicked place on the surface and
  reads what the probe reads, also after a new run. Nothing is saved with the project.
- **Numbers that are only rounding** read 0: below a billionth of the plot's highest value (a
  stress of a beam: below a millionth of the highest stress of the beams); in the graphs below
  a millionth of the largest force or moment anywhere in the group of beams. The report of a study
  with shells or beams reads the same way, and so do the forces and moments of joints and
  connectors in the Results tab and in every report (below a billionth of the largest of their
  kind). A factor of safety
  is never rounded.
- **Joint along a beam:** the graphs go in vertical steps there, and a kept point on a step
  keeps its side of it.
- **Section view:** a study with shells or beams adds "Sheets and beams get no cut face, so a
  solid bar looks hollow."
- **Compare** shows the same values as the single view, with the side of the sheets chosen there,
  and its colour bar says which. Where a sheet meets a solid, every pane reads the body that was
  clicked. Compare always shows all parts. Beams that overlap at a corner are
  drawn a hair (at most 0.2 %) thinner one than the other, so that the picture does not speckle.
- Pictures: `docs/screenshots/0.9.6-results-*.png` and `0.9.6-graphs*.png`, made with
  `SIMPLESIM_THIN=results-sheet|results-sheet-side|results-beams|results-beams-advanced|results-shapes|graphs|graphs-cantilever`
  (add `-dark`) and `simplesim --screenshot out.bmp`.

## Section view
One cutting plane normal to X, Y or Z, moved with a slider or a typed position, with a flip
button. On results the cut face is filled with the result colours. (Owner decision 2026-12-18.)

The heads-up **Section** button opens a small panel at the top right of the 3D view:
- **Cut across** X / Y / Z: picks the axis; the plane starts in the middle of the part and
  faces the camera.
- **Position** slider over the part's extent along that axis, in mm; click the number to
  type an exact position.
- **Flip**: keeps the other side of the part.
- **Turn off**: closes the cut and the panel.

Section settings are per session (display settings, not saved with the project).
- A part without results is cut by the display; its cut face is a flat blue-grey and CAD
  edges behind the cut face are hidden.
- With results, the finite element mesh is cut: the cut face uses the colour bar, and
  clicking it with the probe shows the value at the exact point clicked (not the nearest
  node). Moving the slider only redraws the cut face, so it stays smooth on big models.
- Mesh style with results also draws the mesh lines on the cut face (where the plane cuts
  the element faces). Wireframe of a part with a section keeps the part see-through but
  still draws the flat blue-grey cut face.
- A Max/min pin or Hot spots pin whose node is on the cut-away side is hidden while the
  section is on and returns when it is off; the Results tab keeps the number.
- While the section is on, hovering or clicking the cut face of a part does not pick the
  far wall behind it; faces seen from behind cannot be picked.
- Checking it without a window: `SIMPLESIM_SECTION=z simplesim --screenshot out.bmp file`
  (screenshots draw the legend; add `SIMPLESIM_DEFORMED=1` to show the deformed shape and
  its "Shown N× larger" label, otherwise true size)
  (also `x=12.5`, `-y`; add `--run` to cut the results). The `--screenshot` option itself is
  described in docs/STATUS.md (PR #29); `SIMPLESIM_STYLE=wireframe|mesh|shaded|edges` sets
  the display style the same way.

**As built (#330; details chosen by Claude).** The editor is "Split line" (3D) or "Split
point" (2D), in Simple and Advanced mode, with a live preview and the names of items that
would need faces above OK. Entry points: the Part row's right-click menu and "Split this
face… / edge…" under the picks of a load or support editor (that editor comes back after OK or
Cancel, with every piece of the split face picked). The plane cut takes several faces; the
other ways take one. 2D points default to 50 % from the "Start" end; the view labels Start and
End. The folder is called "Split lines" in 2D studies too.

**As built (#332; details chosen by Claude).** In Advanced mode the 2D force, force per area
and prescribed-displacement editors have the "Coordinate system" drop-down of 0.9.2. The two
boxes then are the two axes of the system that lie in the plane of the shape, each labelled
with its angle from "right" on screen. A system tilted out of that plane is refused. The Plot
menu has "Component in a coordinate system" (it shows the Results tab's choice), and in
Advanced mode the Report window offers that choice as a picture; its name includes the system
and the unit.

## Gravity
Load ▾ → Gravity: straight down (−Z) at 1 g by default; ±X/±Y/±Z or "opposite to a picked
face's normal"; size as a multiple of g.

## Measure tool
Distance (with X/Y/Z deltas), angle, radius/diameter, area/perimeter, volume and mass.
The toolbar button opens a panel in place of the work tree (like an editor). Click faces, CAD
edges and corners in the view (click again to remove; Done closes). The panel lists every value
that applies to the picks, in the display units; click a value or a copy button to copy it.
Nothing picked: the whole part (volume, mass from the study's material, surface area, centre of
mass). Same numbers from `simplesim-cli measure`.

Angle conventions (same as SolidWorks, and the same in the app and the command line):
- **Two flat faces:** the angle inside the material, 0 to 180 degrees (a box's neighbouring
  faces: 90). Parallel faces are 0 whichever way they face (opposite faces of a block, or
  the two same-facing faces of a step).
- **Two straight edges or cylinder axes:** the sharper angle, 0 to 90.
- **Flat face and a straight edge or axis:** the angle between the line and the plane,
  0 to 90 (a line along the face is 0, one square to it is 90).
- **Flat face and a circle:** the sharper angle between the face and the circle's plane,
  0 to 90. Two circles: the same, between their planes.
Corner positions are the corners' exact coordinates. The part is read from the CAD file
once per measuring session; picking more things does not read it again.

## Results display
- Von Mises stress is shown when results open. Displacement and factor of safety (max von
  Mises criterion) are ticked in the plot cycle by default; the user ticks more as needed.
- **Export results:** the Export button in the quick-access row (after Save; greyed until
  there are results) offers VTU (ParaView), CSV (one row per node, in the project's
  display units) and PNG (the 3D view as it is on screen, with its legend). Exports do
  not change the project, so they are not undoable commands. Where the stress is zero the
  factor of safety has no limit: VTU files show it as 1e300, CSV files say "no limit". A File menu does not exist
  yet; the button moves into it when the menu is added.
- Plot list (Plot ▾ menu and the Results tab ticks): von Mises stress, displacement,
  principal stress P1 / P2 / P3, Tresca stress (max shear, P1 − P3), factor of safety. The
  principal and Tresca plots are not ticked by default, so the cycle stays short.
- Factor of safety: a **Safety criterion** choice in the Results tab, under the ticks —
  Max von Mises stress (default), Max shear stress (Tresca), Mohr-Coulomb (brittle), Max
  normal stress (brittle). A display choice for the session, not saved, no undo step. If
  the material lacks a strength the criterion needs, a plain message under the choice
  says which ("… needs a compressive strength for the material. Add it in the Materials
  tab, or choose another criterion.") and the factor of safety tick is greyed. The legend
  title names the criterion ("Factor of safety, Tresca").
- Materials editor: "Compressive strength (MPa), optional", typed as a positive number,
  for the brittle criteria.
- Strain plots (M6, no unit; shears are engineering shear strains γ = 2ε): equivalent strain, εx / εy / εz,
  γxy / γyz / γzx and principal strains E1 / E2 / E3 for 3D studies; for 2D studies equivalent and
  principal strain plus εu / εv (plane) or εr / εa / εθ (axisymmetric). Ticks in a folding group
  "Strain plots (no unit)" in the Results tab, and in Plot ▾. A value that is not zero is never written "0"
  (tiny strains read in scientific notation, "3e-4").
- Results tab sections (M6): **Notes about this run** (the mesher's notes), **Reactions** (a row per fixture,
  sum of reactions, applied loads, balance error; "Show moments"; click a row: its faces flash and a red
  arrow shows the reaction), **Hot spots** (5 rows, More ▾ up to 20; the lowest values for the factor of
  safety, P3 and E3; click a row: numbered pin and the view turns to it), **Picked points** (Keep this point
  after a probe; table with X Y Z, the shown plot's value and the displacement; Copy, Export CSV, Clear;
  values follow the shown plot and refresh after a run; a point the results do not reach reads "outside the
  part"). Screenshots: `SIMPLESIM_RESULTS_TAB=1|reaction=N|hot=N|more|keep=N|moments|scroll=N` (needs `--run`).
- Screenshots: `SIMPLESIM_PLOT=p1|p2|p3|tresca|fos|displacement`, the strain plots
  `strain|strain-x|strain-y|strain-z|shear-xy|shear-yz|shear-zx|e1|e2|e3|strain-u|strain-v|strain-radial|strain-axial|strain-hoop` and
  `SIMPLESIM_FOS=von-mises|tresca|mohr-coulomb|max-normal` pick the plot and criterion for
  `simplesim --screenshot out.bmp --run file.ssim`.
- Command line: `simplesim-cli solve file.ssim [--criterion tresca]` prints P1, P3, the
  Tresca stress and the factor of safety by the chosen criterion.
- **Colour-blind-safe** colour map by default (Viridis); a toggle switches to rainbow. Legend with units, at the bottom right of the 3D view.
- Deformed shape auto-scaled and labelled ("shown 250× larger"), one click for true scale.
- Max/min pins: two labelled pins, on/off (M2); hot-spot list, click to fly there (M6).
  Display style, symbols on/off and pins on/off are remembered as personal settings. Iso/clip
  by value.
- **Shear and moment diagrams** between two picked points: the part is cut into slices
  along the line; each slice's shear (3 directions), axial force, bending (2) and torque are
  plotted against position.
- **Compare** (owner decision 2026-12-18; mock-up `ui/m5-compare-mockup.png`): toolbar
  ⇔ Compare splits the 3D view into 2–4 panes, one per ticked study (a row of tick boxes,
  the Plot choice and the shared scale above them). One shared colour scale (from the
  lowest to the highest value over all panes), cameras move together, the probe reads the
  same point in every pane ("1: 152 MPa · 2: 149 MPa"). 2D and 3D studies can be compared
  (a 2D pane shows the flat result, or the spun view if switched on). A study without
  up-to-date results shows "Run to compare" with a Run button. **No difference plot.**
  Compare again or Esc leaves.

## New users
- Start page: recent projects, new from STEP, example project cards.
- Guided tour overlay on each example, pointing at each button in turn.
- Plain-English hover tooltips everywhere (can be turned off), with "learn more" links to
  offline help pages.

## Look
Light mode by default, dark mode switch (remembered). Functional, uncluttered.
Square corners everywhere (buttons, menus, popups, text boxes, tabs, windows, tooltips, panels and
the overlays drawn in the view; owner decision 2026-12-18).
