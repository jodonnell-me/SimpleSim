//! Tooltips, "F1: learn more" and the button anchors.
//!
//! One table ([`TABLE`]) holds, for every button the window draws, a short plain-English
//! tooltip and the help page that explains it. One helper, [`meta`], is called at each
//! button. It
//!
//! 1. shows the tooltip (when Settings > "Show tooltips" is on), with "F1: learn more" under
//!    it when the button has a help page,
//! 2. remembers where the button is on screen, for the guided tours ([`anchor`]), and
//! 3. remembers which button the pointer is over, so that F1 opens that button's page
//!    ([`hovered_help_page`]; F1 over nothing opens Getting started).
//!
//! ## For the tours
//! * [`UiId`] is a `&'static str`. The ids that are not commands are the constants in [`ids`];
//!   a toolbar or menu command has the id [`action_id`] gives (a plot has its [`plot_id`]).
//! * [`anchor`] returns the rectangle a button was drawn at **in the current frame**, or
//!   `None` when it was not drawn (a hidden button, an item inside a closed menu). The window
//!   clears the anchors at the start of each frame ([`set_tooltips`]), so ask after the
//!   toolbar and panels were drawn.
//! * [`register`] gives an area (a panel, a row) an anchor in the same way.

use egui::{Context, Id, Rect, Response, Ui};

use crate::actions::Action;
use crate::results::Plot;

/// The id of a button or area. Compare with the constants in [`ids`] or with [`action_id`].
pub type UiId = &'static str;

/// What the table knows about one button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiInfo {
    /// The button's id.
    pub id: UiId,
    /// One or two short sentences, plain English, true to what the button does.
    pub tooltip: &'static str,
    /// The help page that explains it (an id from `help::PAGES`), if there is one.
    pub help_page: Option<&'static str>,
}

/// Text added under a tooltip whose button has a help page.
pub const LEARN_MORE: &str = "F1: learn more";

/// The ids of everything that is not a toolbar command (those come from [`action_id`]).
pub mod ids {
    use super::UiId;

    // The toolbar's menus and the Run arrow.
    /// New study menu.
    pub const MENU_NEW_STUDY: UiId = "menu.new-study";
    /// Fixture menu.
    pub const MENU_FIXTURE: UiId = "menu.fixture";
    /// Load menu.
    pub const MENU_LOAD: UiId = "menu.load";
    /// Plot menu.
    pub const MENU_PLOT: UiId = "menu.plot";
    /// Diagram menu.
    pub const MENU_DIAGRAM: UiId = "menu.diagram";
    /// The arrow next to Run.
    pub const RUN_MENU: UiId = "run.menu";
    /// "Run active study" in the Run menu.
    pub const RUN_ACTIVE: UiId = "run.menu.active";
    /// "Re-run automatically" switch in the Run menu.
    pub const RUN_AUTO: UiId = "run.auto-rerun";

    // The quick-access row.
    /// Home.
    pub const QA_HOME: UiId = "qa.home";
    /// New project.
    pub const QA_NEW: UiId = "qa.new";
    /// Open project.
    pub const QA_OPEN: UiId = "qa.open";
    /// Save.
    pub const QA_SAVE: UiId = "qa.save";
    /// Export results.
    pub const QA_EXPORT: UiId = "qa.export";
    /// The PDF report.
    pub const QA_REPORT: UiId = "qa.report";
    /// Undo.
    pub const QA_UNDO: UiId = "qa.undo";
    /// Redo.
    pub const QA_REDO: UiId = "qa.redo";
    /// Settings.
    pub const QA_SETTINGS: UiId = "qa.settings";
    /// Help.
    pub const QA_HELP: UiId = "qa.help";
    /// Search box.
    pub const QA_SEARCH: UiId = "qa.search";
    /// Dark switch.
    pub const QA_DARK: UiId = "qa.dark";
    /// Simple mode.
    pub const QA_SIMPLE: UiId = "qa.simple";
    /// Advanced mode.
    pub const QA_ADVANCED: UiId = "qa.advanced";

    // The heads-up buttons over the 3D view.
    /// Symbols.
    pub const HU_SYMBOLS: UiId = "heads.symbols";
    /// Deformed shape.
    pub const HU_DEFORMED: UiId = "heads.deformed";
    /// Animate.
    pub const HU_ANIMATE: UiId = "heads.animate";
    /// Spin into 3D.
    pub const HU_SPIN: UiId = "heads.spin";
    /// Show thickness.
    pub const HU_THICKNESS: UiId = "heads.thickness";
    /// Fit.
    pub const HU_FIT: UiId = "heads.fit";
    /// Max/min pins.
    pub const HU_MAXMIN: UiId = "heads.max-min";
    /// Iso / clip.
    pub const HU_ISO: UiId = "heads.iso";
    /// Isometric view.
    pub const HU_ISOMETRIC: UiId = "heads.isometric";
    /// Scale (later).
    pub const HU_SCALE: UiId = "heads.scale";
    /// Section.
    pub const HU_SECTION: UiId = "heads.section";
    /// Style.
    pub const HU_STYLE: UiId = "heads.style";
    /// View cube.
    pub const HU_VIEW_CUBE: UiId = "heads.view-cube";
    /// Transparency (later).
    pub const HU_TRANSPARENCY: UiId = "heads.transparency";

    // The right panel's tabs.
    /// Results tab.
    pub const TAB_RESULTS: UiId = "tab.results";
    /// Agent tab.
    pub const TAB_AGENT: UiId = "tab.agent";
    /// Properties tab.
    pub const TAB_PROPERTIES: UiId = "tab.properties";
    /// Materials tab.
    pub const TAB_MATERIALS: UiId = "tab.materials";

    // The work tree rows.
    /// Part row.
    pub const TREE_PART: UiId = "tree.part";
    /// Material row.
    pub const TREE_MATERIAL: UiId = "tree.material";
    /// Fixtures row.
    pub const TREE_FIXTURES: UiId = "tree.fixtures";
    /// External loads row.
    pub const TREE_LOADS: UiId = "tree.loads";
    /// Mesh row.
    pub const TREE_MESH: UiId = "tree.mesh";
    /// Joints folder.
    pub const TREE_JOINTS: UiId = "tree.joints";
    /// Connectors folder.
    pub const TREE_CONNECTORS: UiId = "tree.connectors";
    /// Results row.
    pub const TREE_RESULTS: UiId = "tree.results";
    /// Face groups row.
    pub const TREE_FACE_GROUPS: UiId = "tree.face-groups";
    /// Edge groups row (2D studies).
    pub const TREE_EDGE_GROUPS: UiId = "tree.edge-groups";
    /// Diagrams and probes row.
    pub const TREE_DIAGRAMS: UiId = "tree.diagrams";
    /// 2D shape row.
    pub const TREE_SHAPE_2D: UiId = "tree.shape-2d";
    /// Coordinate systems row (Advanced mode).
    pub const TREE_COORD_SYSTEMS: UiId = "tree.coordinate-systems";
    /// Split lines row (only when there is a split).
    pub const TREE_SPLITS: UiId = "tree.split-lines";
    /// Work tree: the Fine models folder.
    pub const TREE_FINE_MODELS: UiId = "tree.fine-models";

    // Areas.
    /// The study manager at the bottom of the window.
    pub const STUDY_MANAGER: UiId = "study-manager";
    /// The name of the shown plot at the top of the Results tab.
    pub const RESULTS_PLOT_NAME: UiId = "results.plot-name";
    /// The 2D shape panel (where the tabs usually are).
    pub const SECTION_PANEL: UiId = "section2d.panel";
    /// "Largest values" choice above the hot-spot list.
    pub const HOT_LARGEST: UiId = "results.hot-largest";
    /// "Most negative values" choice above the hot-spot list.
    pub const HOT_NEGATIVE: UiId = "results.hot-negative";
    /// The status line at the top of the Agent tab ("Claude connected").
    pub const AGENT_STATUS: UiId = "agent.status";
}

use ids::*;

pub mod more;

const fn e(id: UiId, tooltip: &'static str, help_page: Option<&'static str>) -> UiInfo {
    UiInfo {
        id,
        tooltip,
        help_page,
    }
}

/// Every button and area: tooltip and help page. A test checks that each toolbar action has
/// an entry, that no text is empty and that every help page exists.
pub const TABLE: &[UiInfo] = &[
    // Toolbar commands.
    e(
        "action.import-part",
        "Import part: read a STEP or IGES file to work on.",
        Some("import-part"),
    ),
    e(
        MENU_NEW_STUDY,
        "New study: start another study of the shown part, in 3D or 2D.",
        Some("new-study"),
    ),
    e(
        "action.new-study-3d",
        "A 3D study of the part.",
        Some("new-study"),
    ),
    e(
        "action.new-study-plane-stress",
        "A 2D study of a thin plate: it can stretch through its thickness.",
        Some("two-d"),
    ),
    e(
        "action.new-study-plane-strain",
        "A 2D study of a long body: every slice along its length is the same.",
        Some("two-d"),
    ),
    e(
        "action.new-study-axisymmetric",
        "A 2D study of a round body: it is the same all the way around its axis.",
        Some("two-d"),
    ),
    e(
        "action.material",
        "Material: choose what the part is made of.",
        Some("material"),
    ),
    e(
        "action.face-group",
        "Face group: name a set of faces (edges in a 2D study) to use again in fixtures and loads.",
        Some("face-groups"),
    ),
    e(
        MENU_FIXTURE,
        "Fixture: add a support that holds the part.",
        Some("supports"),
    ),
    e(
        "action.add-fixed",
        "Fixed support: the faces cannot move at all.",
        Some("supports"),
    ),
    e(
        "action.add-roller",
        "Roller: the faces slide along themselves but cannot move into or away from the part.",
        Some("supports"),
    ),
    e(
        "action.add-hinge",
        "Hinge: the faces can only turn about their own axis. Round faces, 3D only.",
        Some("supports"),
    ),
    e(
        "action.add-displacement",
        "Prescribed displacement: the faces move by an amount you set.",
        Some("supports"),
    ),
    e(
        "action.add-elastic",
        "Elastic support: a spring. The faces push back the further they move.",
        Some("supports"),
    ),
    e(
        MENU_LOAD,
        "Load: add a force, pressure or other load.",
        Some("loads"),
    ),
    e(
        "action.add-force",
        "Force: a push or pull on the faces.",
        Some("loads"),
    ),
    e(
        "action.add-pressure",
        "Pressure: a force spread over the faces.",
        Some("loads"),
    ),
    e(
        "action.add-force-per-area",
        "Force per area: a force spread over the faces. It can change with position, for example 0.1 + 0.02*z.",
        Some("loads"),
    ),
    e(
        "action.add-centrifugal",
        "Centrifugal load: the whole part spinning about an axis. Give the speed in rpm.",
        Some("loads"),
    ),
    e(
        "action.add-cylindrical",
        "Cylindrical fixture: hold a round face in or along its radial, round and axial directions. 3D only.",
        Some("supports"),
    ),
    e(
        "action.add-gravity",
        "Gravity: the weight of the whole part.",
        Some("loads"),
    ),
    e(
        "action.add-torque",
        "Torque: a twist about an axis. 3D only.",
        Some("loads"),
    ),
    e(
        "action.add-bearing",
        "Bearing: the push of a pin in a hole. 3D only.",
        Some("loads"),
    ),
    e(
        "action.add-remote",
        "Remote load: a force and moment at a point away from the part. 3D only.",
        Some("loads"),
    ),
    e(
        "action.shell",
        "Shell: calculate a thin part as a surface with a thickness. Pick its faces on one side. 3D only.",
        Some("shells"),
    ),
    e(
        "action.beams",
        "Beams: draw points and the lines between them, each with a cross-section. 3D only.",
        Some("beams"),
    ),
    e(
        "action.mesh",
        "Mesh: cut the part into small elements so it can be solved.",
        Some("mesh"),
    ),
    e(
        "action.run",
        "Run: solve the active study (F5).",
        Some("run"),
    ),
    e(
        "action.stop",
        "Stop: end the run. The old results are kept.",
        Some("run"),
    ),
    e(
        RUN_MENU,
        "Run menu: run every study that needs it, re-run by itself, and what to do when the part is not held.",
        Some("run"),
    ),
    e(RUN_ACTIVE, "Run the active study (F5).", Some("run")),
    e(
        "action.run-all-stale",
        "Run every study whose results are out of date, one after another.",
        Some("run"),
    ),
    e(
        RUN_AUTO,
        "When on, the active study runs again by itself after a change, if its last run took 10 seconds or less.",
        Some("run"),
    ),
    e(
        MENU_PLOT,
        "Plot: choose which result colours the part.",
        Some("plots"),
    ),
    e(
        MENU_DIAGRAM,
        "Diagram: draw a graph from the results.",
        Some("diagrams"),
    ),
    e(
        "action.diagram-shear-moment",
        "Shear force and bending moment between two points you click.",
        Some("diagrams"),
    ),
    e(
        "action.diagram-path",
        "A result along a path you draw on the part.",
        Some("diagrams"),
    ),
    e(
        "action.measure",
        "Measure: read distances, angles, areas, volume and mass off the part.",
        Some("measure"),
    ),
    e(
        "action.compare",
        "Compare: show two to four studies side by side.",
        Some("compare"),
    ),
    e(
        "action.design-study",
        "Design study: run one setting over a range of values and compare the results (Advanced mode).",
        None,
    ),
    e(
        "action.toggle-section",
        "Section: cut the part with a flat plane to see inside.",
        Some("section-view"),
    ),
    // Plots.
    e(
        "plot.von-mises",
        "Von Mises stress: one number for the stress at each point. Compare it with the yield strength.",
        Some("plots"),
    ),
    e(
        "plot.displacement",
        "Displacement: how far each point of the part moves.",
        Some("plots"),
    ),
    e(
        "plot.displacement-x",
        "Displacement in X: how far each point moves along X (negative means towards -X).",
        Some("plots"),
    ),
    e(
        "plot.displacement-y",
        "Displacement in Y: how far each point moves along Y (negative means towards -Y).",
        Some("plots"),
    ),
    e(
        "plot.displacement-z",
        "Displacement in Z: how far each point moves along Z (negative means down).",
        Some("plots"),
    ),
    e(
        "plot.stress-x",
        "Stress in X: the pull (positive) or push (negative) along X.",
        Some("plots"),
    ),
    e(
        "plot.stress-y",
        "Stress in Y: the pull (positive) or push (negative) along Y.",
        Some("plots"),
    ),
    e(
        "plot.stress-z",
        "Stress in Z: the pull (positive) or push (negative) along Z.",
        Some("plots"),
    ),
    e(
        "plot.stress-xy",
        "Shear stress XY: the sliding stress between the X and Y directions.",
        Some("plots"),
    ),
    e(
        "plot.stress-yz",
        "Shear stress YZ: the sliding stress between the Y and Z directions.",
        Some("plots"),
    ),
    e(
        "plot.stress-zx",
        "Shear stress ZX: the sliding stress between the Z and X directions.",
        Some("plots"),
    ),
    e(
        "plot.principal-p1",
        "Principal stress P1: the largest stress at each point. The largest pull.",
        Some("plots"),
    ),
    e(
        "plot.principal-p2",
        "Principal stress P2: the middle one of the three principal stresses.",
        Some("plots"),
    ),
    e(
        "plot.principal-p3",
        "Principal stress P3: the smallest stress at each point. The largest push.",
        Some("plots"),
    ),
    e(
        "plot.tresca",
        "Tresca stress: twice the largest shear stress.",
        Some("plots"),
    ),
    e(
        "plot.hoop-stress",
        "Hoop stress: the stress around the axis of a round body.",
        Some("plots"),
    ),
    e(
        "plot.radial-stress",
        "Radial stress: the stress towards or away from the axis.",
        Some("plots"),
    ),
    e(
        "plot.axial-stress",
        "Axial stress: the stress along the axis.",
        Some("plots"),
    ),
    e(
        "plot.stress-u",
        "Stress in the u direction of the 2D shape.",
        Some("plots"),
    ),
    e(
        "plot.stress-v",
        "Stress in the v direction of the 2D shape.",
        Some("plots"),
    ),
    e(
        "plot.equivalent-strain",
        "Equivalent strain: one number for the strain at each point. Strain has no unit.",
        Some("plots"),
    ),
    e(
        "plot.strain-x",
        "Strain in X: how much the part stretches along X.",
        Some("plots"),
    ),
    e(
        "plot.strain-y",
        "Strain in Y: how much the part stretches along Y.",
        Some("plots"),
    ),
    e(
        "plot.strain-z",
        "Strain in Z: how much the part stretches along Z.",
        Some("plots"),
    ),
    e(
        "plot.shear-xy",
        "Shear strain XY: how much the X and Y directions tilt towards each other.",
        Some("plots"),
    ),
    e(
        "plot.shear-yz",
        "Shear strain YZ: how much the Y and Z directions tilt towards each other.",
        Some("plots"),
    ),
    e(
        "plot.shear-zx",
        "Shear strain ZX: how much the Z and X directions tilt towards each other.",
        Some("plots"),
    ),
    e(
        "plot.principal-e1",
        "Principal strain E1: the largest strain at each point.",
        Some("plots"),
    ),
    e(
        "plot.principal-e2",
        "Principal strain E2: the middle principal strain.",
        Some("plots"),
    ),
    e(
        "plot.principal-e3",
        "Principal strain E3: the smallest principal strain.",
        Some("plots"),
    ),
    e(
        "plot.strain-u",
        "Strain in the u direction of the 2D shape.",
        Some("plots"),
    ),
    e(
        "plot.strain-v",
        "Strain in the v direction of the 2D shape.",
        Some("plots"),
    ),
    e(
        "plot.strain-radial",
        "Radial strain: the strain towards or away from the axis.",
        Some("plots"),
    ),
    e(
        "plot.strain-axial",
        "Axial strain: the strain along the axis.",
        Some("plots"),
    ),
    e(
        "plot.strain-hoop",
        "Hoop strain: the strain around the axis.",
        Some("plots"),
    ),
    e(
        "plot.factor-of-safety",
        "Factor of safety: the strength of the material divided by the stress. Below 1, the stress is above the limit.",
        Some("plots"),
    ),
    e(
        "plot.mesh-quality",
        "Mesh quality: the aspect ratio of each element. Above 10 to 1 counts as poor.",
        Some("plots"),
    ),
    e(
        "plot.error-estimate",
        "Error estimate: where the mesh may be too coarse, in percent. This is a guide; it changes no result.",
        Some("plots"),
    ),
    e(
        "plot.component",
        "Component in a coordinate system: a displacement or stress along your own axes, or radial, hoop and axial.",
        Some("plots"),
    ),
    // Quick-access row.
    e(
        QA_HOME,
        "Home: go back to the Start page.",
        Some("getting-started"),
    ),
    e(QA_NEW, "New project (Ctrl+N).", Some("getting-started")),
    e(QA_OPEN, "Open a saved project (Ctrl+O).", None),
    e(QA_SAVE, "Save the project (Ctrl+S).", None),
    e(
        QA_EXPORT,
        "Export results as VTU, CSV or PNG files.",
        Some("results"),
    ),
    e(
        QA_REPORT,
        "Report: write a PDF report with the set-up, mesh, results, checks and your notes.",
        Some("report"),
    ),
    e(QA_UNDO, "Undo the last change (Ctrl+Z).", None),
    e(QA_REDO, "Redo the change you undid (Ctrl+Y).", None),
    e(
        QA_SETTINGS,
        "Settings: choices that are kept for you, such as tooltips.",
        None,
    ),
    e(QA_HELP, "Help: open the help pages (F1).", None),
    e(
        QA_SEARCH,
        "Search: find a command by its name.",
        Some("keys-and-mouse"),
    ),
    e(
        QA_DARK,
        "Dark: switch between light and dark colours.",
        None,
    ),
    e(
        QA_SIMPLE,
        "Simple: hide the advanced supports, loads and plots.",
        Some("getting-started"),
    ),
    e(
        QA_ADVANCED,
        "Advanced: show every command, support, load and plot.",
        Some("getting-started"),
    ),
    // Heads-up buttons.
    e(
        HU_SYMBOLS,
        "Symbols: show or hide the fixture and load symbols. The project does not change.",
        Some("supports"),
    ),
    e(
        HU_DEFORMED,
        "Deformed shape: show the part as it bends.",
        Some("results"),
    ),
    e(
        HU_ANIMATE,
        "Animate: move the part between rest and the deformed shape.",
        Some("results"),
    ),
    e(
        HU_SPIN,
        "Spin into 3D: turn a 2D result into a 3D picture. View only.",
        Some("two-d"),
    ),
    e(
        HU_THICKNESS,
        "Show thickness: draw a 2D plate as a slab of its thickness. View only.",
        Some("two-d"),
    ),
    e(
        HU_FIT,
        "Fit: zoom to the whole part (F).",
        Some("keys-and-mouse"),
    ),
    e(
        HU_MAXMIN,
        "Max/min: show pins on the highest and lowest value.",
        Some("results"),
    ),
    e(
        HU_ISO,
        "Iso / clip: show only where the value is above or below a level, or draw the surface or lines at the level.",
        Some("iso-clip"),
    ),
    e(
        HU_ISOMETRIC,
        "Isometric view (Ctrl+7).",
        Some("keys-and-mouse"),
    ),
    e(
        HU_SCALE,
        "Scale: a ruler in the view.",
        Some("keys-and-mouse"),
    ),
    e(
        HU_SECTION,
        "Section: cut the part with a flat plane to see inside.",
        Some("section-view"),
    ),
    e(
        HU_STYLE,
        "Style: shaded, with edges, wireframe or with the mesh.",
        Some("keys-and-mouse"),
    ),
    e(
        HU_VIEW_CUBE,
        "View cube: pick a face, edge or corner to look at (Space).",
        Some("keys-and-mouse"),
    ),
    e(
        HU_TRANSPARENCY,
        "Transparency: see through the part.",
        Some("keys-and-mouse"),
    ),
    // Right panel tabs.
    e(
        TAB_RESULTS,
        "Results: the plots, the numbers and the reactions of the last run.",
        Some("results"),
    ),
    e(
        TAB_AGENT,
        "Agent: connect an AI program, and see its suggestions and your questions.",
        Some("ai-assistant"),
    ),
    e(
        TAB_PROPERTIES,
        "Properties: details of the selected item.",
        None,
    ),
    e(
        TAB_MATERIALS,
        "Materials: the material library and your own materials.",
        Some("material"),
    ),
    // Work tree rows (the row's own summary replaces the text when it has one).
    e(
        TREE_PART,
        "Part: the CAD shape of this study.",
        Some("import-part"),
    ),
    e(
        TREE_JOINTS,
        "Joints: where parts of this study hold each other. Right-click to add one.",
        Some("joints"),
    ),
    e(
        TREE_CONNECTORS,
        "Connectors: bolts, pins, springs and rigid links. Right-click to add one.",
        Some("connectors"),
    ),
    e(
        TREE_MATERIAL,
        "Material: what the part is made of.",
        Some("material"),
    ),
    e(
        TREE_FIXTURES,
        "Fixtures: the supports that hold the part.",
        Some("supports"),
    ),
    e(
        TREE_LOADS,
        "External loads: the forces on the part.",
        Some("loads"),
    ),
    e(
        TREE_MESH,
        "Mesh: the small elements the solver works on.",
        Some("mesh"),
    ),
    e(
        TREE_RESULTS,
        "Results: what the last run found.",
        Some("results"),
    ),
    e(
        TREE_FACE_GROUPS,
        "Face groups: sets of faces you named.",
        Some("face-groups"),
    ),
    e(
        TREE_EDGE_GROUPS,
        "Edge groups: sets of edges you named.",
        Some("face-groups"),
    ),
    e(
        TREE_DIAGRAMS,
        "Diagrams and probes: graphs and points you kept.",
        Some("diagrams"),
    ),
    e(
        TREE_SHAPE_2D,
        "2D shape: the flat shape of this 2D study.",
        Some("two-d"),
    ),
    e(
        TREE_COORD_SYSTEMS,
        "Coordinate systems: your own X, Y and Z axes for loads, supports and results.",
        None,
    ),
    e(
        TREE_SPLITS,
        "Split lines: faces or edges divided so that a load or fixture can act on a piece.",
        None,
    ),
    e(
        TREE_FINE_MODELS,
        "Fine models: small areas of the part with a much finer mesh.",
        Some("fine-models"),
    ),
    // Areas.
    e(
        STUDY_MANAGER,
        "Studies: one column for each study. Click a column to make it active.",
        Some("studies"),
    ),
    e(
        RESULTS_PLOT_NAME,
        "The plot you see now. Right-click to ask an AI about it.",
        Some("plots"),
    ),
    e(
        HOT_LARGEST,
        "List the places with the largest values of this plot, for example the most tension.",
        Some("results"),
    ),
    e(
        HOT_NEGATIVE,
        "List the places with the most negative values of this plot, for example the most compression.",
        Some("results"),
    ),
    e(
        SECTION_PANEL,
        "The 2D shape: the flat outline of this study.",
        Some("two-d"),
    ),
    e(
        AGENT_STATUS,
        "Whether an AI program is connected.",
        Some("ai-assistant"),
    ),
];

/// The table entry of `id`.
pub fn info(id: &str) -> Option<&'static UiInfo> {
    all().find(|i| i.id == id)
}

/// Every entry: [`TABLE`] and the M9 entries in [`more::TABLE`].
pub fn all() -> impl Iterator<Item = &'static UiInfo> {
    TABLE.iter().chain(more::TABLE.iter())
}

/// The id of a plot (the same id its toolbar entry has).
pub fn plot_id(plot: Plot) -> UiId {
    match plot {
        Plot::VonMises => "plot.von-mises",
        Plot::Displacement => "plot.displacement",
        Plot::DisplacementX => "plot.displacement-x",
        Plot::DisplacementY => "plot.displacement-y",
        Plot::DisplacementZ => "plot.displacement-z",
        Plot::StressX => "plot.stress-x",
        Plot::StressY => "plot.stress-y",
        Plot::StressZ => "plot.stress-z",
        Plot::StressXY => "plot.stress-xy",
        Plot::StressYZ => "plot.stress-yz",
        Plot::StressZX => "plot.stress-zx",
        Plot::PrincipalP1 => "plot.principal-p1",
        Plot::PrincipalP2 => "plot.principal-p2",
        Plot::PrincipalP3 => "plot.principal-p3",
        Plot::Tresca => "plot.tresca",
        Plot::HoopStress => "plot.hoop-stress",
        Plot::RadialStress => "plot.radial-stress",
        Plot::AxialStress => "plot.axial-stress",
        Plot::StressU => "plot.stress-u",
        Plot::StressV => "plot.stress-v",
        Plot::EquivalentStrain => "plot.equivalent-strain",
        Plot::StrainX => "plot.strain-x",
        Plot::StrainY => "plot.strain-y",
        Plot::StrainZ => "plot.strain-z",
        Plot::ShearXY => "plot.shear-xy",
        Plot::ShearYZ => "plot.shear-yz",
        Plot::ShearZX => "plot.shear-zx",
        Plot::PrincipalE1 => "plot.principal-e1",
        Plot::PrincipalE2 => "plot.principal-e2",
        Plot::PrincipalE3 => "plot.principal-e3",
        Plot::StrainU => "plot.strain-u",
        Plot::StrainV => "plot.strain-v",
        Plot::StrainRadial => "plot.strain-radial",
        Plot::StrainAxial => "plot.strain-axial",
        Plot::StrainHoop => "plot.strain-hoop",
        Plot::FactorOfSafety => "plot.factor-of-safety",
        Plot::MeshQuality => "plot.mesh-quality",
        Plot::ErrorEstimate => "plot.error-estimate",
        Plot::Component => "plot.component",
    }
}

/// The id of a toolbar command (menu item or button). A plot action has its [`plot_id`].
pub fn action_id(action: Action) -> UiId {
    if let Some(plot) = action.plot() {
        return plot_id(plot);
    }
    match action {
        Action::ImportPart => "action.import-part",
        Action::Material => "action.material",
        Action::AddFixed => "action.add-fixed",
        Action::AddRoller => "action.add-roller",
        Action::AddHinge => "action.add-hinge",
        Action::AddDisplacement => "action.add-displacement",
        Action::AddElastic => "action.add-elastic",
        Action::AddForce => "action.add-force",
        Action::AddPressure => "action.add-pressure",
        Action::AddForcePerArea => "action.add-force-per-area",
        Action::AddCentrifugal => "action.add-centrifugal",
        Action::AddCylindrical => "action.add-cylindrical",
        Action::AddGravity => "action.add-gravity",
        Action::AddTorque => "action.add-torque",
        Action::AddBearing => "action.add-bearing",
        Action::AddRemote => "action.add-remote",
        Action::Shell => "action.shell",
        Action::Beams => "action.beams",
        Action::Mesh => "action.mesh",
        Action::FaceGroup => "action.face-group",
        Action::NewStudy3d => "action.new-study-3d",
        Action::NewStudyPlaneStress => "action.new-study-plane-stress",
        Action::NewStudyPlaneStrain => "action.new-study-plane-strain",
        Action::NewStudyAxisymmetric => "action.new-study-axisymmetric",
        Action::Measure => "action.measure",
        Action::Run => "action.run",
        Action::Stop => "action.stop",
        Action::RunAllStale => "action.run-all-stale",
        Action::ToggleSection => "action.toggle-section",
        Action::DiagramShearMoment => "action.diagram-shear-moment",
        Action::DiagramPath => "action.diagram-path",
        Action::Compare => "action.compare",
        Action::DesignStudy => "action.design-study",
        // Plots were handled above.
        Action::PlotVonMises
        | Action::PlotDisplacement
        | Action::PlotFactorOfSafety
        | Action::PlotMeshQuality
        | Action::PlotPrincipalP1
        | Action::PlotPrincipalP2
        | Action::PlotPrincipalP3
        | Action::PlotTresca
        | Action::Plot2d(_) => "plot.von-mises",
    }
}

/// The id of the work tree row called `title` (the titles `status::tree_rows` makes).
pub fn tree_row_id(title: &str) -> Option<UiId> {
    Some(match title {
        "Part" => TREE_PART,
        "Joints" => TREE_JOINTS,
        "Connectors" => TREE_CONNECTORS,
        "Material" => TREE_MATERIAL,
        "Fixtures" => TREE_FIXTURES,
        "External loads" => TREE_LOADS,
        "Mesh" => TREE_MESH,
        "Results" => TREE_RESULTS,
        "Face groups" => TREE_FACE_GROUPS,
        "Edge groups" => TREE_EDGE_GROUPS,
        "Diagrams and probes" => TREE_DIAGRAMS,
        "2D shape" => TREE_SHAPE_2D,
        "Coordinate systems" => TREE_COORD_SYSTEMS,
        "Split lines" => TREE_SPLITS,
        _ => return None,
    })
}

/// The text of a tooltip: `text` (or the table's) with [`LEARN_MORE`] under it when the
/// button has a help page. `None` when tooltips are off or the id is unknown.
pub fn tooltip_text(id: &str, text: Option<&str>, tooltips_on: bool) -> Option<String> {
    if !tooltips_on {
        return None;
    }
    let entry = info(id)?;
    let body = text.unwrap_or(entry.tooltip);
    Some(match entry.help_page {
        Some(_) => format!("{body}\n{LEARN_MORE}"),
        None => body.to_owned(),
    })
}

/// What [`meta`] remembers during one egui pass.
#[derive(Debug, Clone, Default)]
struct Registry {
    /// The pass the anchors and `hovered_now` belong to.
    pass: u64,
    anchors: Vec<(UiId, Rect)>,
    /// The button the pointer is over in this pass.
    hovered_now: Option<UiId>,
    /// The same, one pass earlier.
    hovered_before: Option<UiId>,
    /// Settings > "Show tooltips" (see [`set_tooltips`]); off until set means on.
    tooltips_off: bool,
    /// The current key bindings (see [`set_bindings`]); `None` means the defaults.
    bindings: Option<crate::keys::Bindings>,
}

fn registry_id() -> Id {
    Id::unique("ui_help_registry")
}

fn with_registry<R>(ctx: &Context, f: impl FnOnce(&mut Registry) -> R) -> R {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let reg = d.get_temp_mut_or_default::<Registry>(registry_id());
        if reg.pass != pass {
            reg.pass = pass;
            reg.anchors.clear();
            reg.hovered_before = reg.hovered_now.take();
        }
        f(reg)
    })
}

/// Tells the helper whether tooltips are on (Settings > "Show tooltips"). The window calls
/// it first thing in each frame, which also clears the anchors of the frame before. F1 and
/// the anchors work either way.
pub fn set_tooltips(ctx: &Context, on: bool) {
    with_registry(ctx, |r| r.tooltips_off = !on);
}

/// Tells the helper the current key bindings, so that tooltips name the current keys
/// (see [`with_current_key`]). The window calls it once per frame.
pub fn set_bindings(ctx: &Context, bindings: &crate::keys::Bindings) {
    with_registry(ctx, |r| {
        if r.bindings.as_ref() != Some(bindings) {
            r.bindings = Some(bindings.clone());
        }
    });
}

/// The binding table action whose key a button's tooltip names: the toolbar commands and
/// plots, and the quick-access and heads-up buttons that have a key.
pub fn key_action(id: &str) -> Option<crate::keys::ActionId> {
    use crate::keys::ActionId;
    Some(match id {
        QA_NEW => ActionId::New,
        QA_OPEN => ActionId::Open,
        QA_SAVE => ActionId::Save,
        QA_UNDO => ActionId::Undo,
        QA_REDO => ActionId::Redo,
        QA_HELP => ActionId::Help,
        HU_FIT | more::ids::COMPARE_FIT => ActionId::Fit,
        HU_ISOMETRIC => ActionId::View(crate::view3d::StandardView::Isometric),
        HU_VIEW_CUBE => ActionId::ViewCube,
        RUN_ACTIVE => ActionId::Tool(Action::Run),
        other => return ActionId::from_name(other),
    })
}

/// `text` naming the current key instead of the default one: "(Ctrl+Z)" becomes
/// "(Ctrl+U)" when Undo was moved to Ctrl+U, and goes away when Undo has no key. A text
/// that names no key gets the current one added before its last full stop.
pub fn with_current_key(text: &str, default: Option<&str>, current: Option<&str>) -> String {
    if let Some(default) = default {
        let old = format!(" ({default})");
        if text.contains(&old) {
            return match current {
                Some(c) => text.replace(&old, &format!(" ({c})")),
                None => text.replace(&old, ""),
            };
        }
    }
    let Some(current) = current else {
        return text.to_owned();
    };
    let new = format!(" ({current})");
    if text.contains(&new) {
        return text.to_owned();
    }
    match text.strip_suffix('.') {
        Some(body) => format!("{body}{new}."),
        None => format!("{text}{new}"),
    }
}

/// The tooltip text of `id` with the keys of `bindings` (see [`with_current_key`]).
fn text_with_keys(id: &str, text: &str, bindings: Option<&crate::keys::Bindings>) -> String {
    let Some(action) = key_action(id) else {
        return text.to_owned();
    };
    let defaults = crate::keys::Bindings::default();
    let current = bindings.unwrap_or(&defaults).label_for(action);
    with_current_key(
        text,
        defaults.label_for(action).as_deref(),
        current.as_deref(),
    )
}

/// Remembers that `id` is drawn at `rect` in this pass, for areas that are not one button
/// (the study manager, a panel). Buttons use [`meta`].
pub fn register(ctx: &Context, id: UiId, rect: Rect) {
    with_registry(ctx, |r| {
        r.anchors.retain(|(i, _)| *i != id);
        r.anchors.push((id, rect));
    });
}

/// The wish of a tour: the button or row `.0` should be scrolled into view, `.1` more times.
fn wish_id() -> egui::Id {
    egui::Id::NULL.with("tour wants in view")
}

/// Asks for `id` to be scrolled into view the next times it is drawn (a row of the work tree
/// can be below the edge of a small window). `None` takes the wish back. The tours use this.
pub fn want_in_view(ctx: &Context, id: Option<UiId>) {
    // More than once: the first passes of a newly opened project still change sizes.
    ctx.data_mut(|d| d.insert_temp(wish_id(), id.map(|id| (id, 3_u8))));
}

/// Scrolls `response` into view when it is `id` and a tour asked for it.
pub fn scroll_if_wanted(ctx: &Context, response: &Response, id: UiId) {
    let wanted = ctx.data_mut(|d| {
        let wish = d
            .get_temp::<Option<(UiId, u8)>>(wish_id())
            .flatten()
            .filter(|(wanted, _)| *wanted == id);
        if let Some((_, left)) = wish {
            d.insert_temp(wish_id(), (left > 1).then(|| (id, left - 1)));
        }
        wish.is_some()
    });
    if wanted {
        response.scroll_to_me(None);
        ctx.request_repaint();
    }
}

/// Where `id` was drawn in the current pass, or `None` when it was not drawn (hidden in
/// Simple mode, inside a closed menu, on another tab). The tours point at this rectangle.
pub fn anchor(ctx: &Context, id: UiId) -> Option<Rect> {
    ctx.data(|d| {
        d.get_temp::<Registry>(registry_id()).and_then(|r| {
            r.anchors
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, rect)| *rect)
        })
    })
}

/// The help page of the button the pointer was over when the last pass was drawn. F1 opens
/// it; `None` means F1 opens Getting started.
pub fn hovered_help_page(ctx: &Context) -> Option<&'static str> {
    let pass = ctx.cumulative_pass_nr();
    let id = ctx.data(|d| {
        d.get_temp::<Registry>(registry_id()).and_then(|r| {
            if r.pass == pass {
                r.hovered_before
            } else {
                r.hovered_now
            }
        })
    })?;
    info(id)?.help_page
}

/// Call at every button: shows its tooltip, remembers its place and what the pointer is
/// over. Returns the response, so calls can be chained.
pub fn meta(ui: &Ui, response: Response, id: UiId) -> Response {
    meta_text(ui, response, id, None)
}

/// Like [`meta`], with a text of its own instead of the table's one (a tooltip that depends
/// on the state, such as "Undo: Add force"). [`LEARN_MORE`] is still added.
pub fn meta_text(ui: &Ui, response: Response, id: UiId, text: Option<&str>) -> Response {
    let ctx = ui.ctx();
    scroll_if_wanted(ctx, &response, id);
    let hovered = response.contains_pointer();
    let (tooltips_on, bindings) = with_registry(ctx, |r| {
        r.anchors.retain(|(i, _)| *i != id);
        r.anchors.push((id, response.rect));
        if hovered {
            r.hovered_now = Some(id);
        }
        // Only a hovered button needs the keys for its tooltip.
        (!r.tooltips_off, r.bindings.clone().filter(|_| hovered))
    });
    // A disabled button keeps the hint its caller gave it (why it is disabled).
    if !response.enabled() {
        return response;
    }
    let keyed = hovered.then(|| {
        let base = text
            .or_else(|| info(id).map(|e| e.tooltip))
            .unwrap_or_default();
        text_with_keys(id, base, bindings.as_ref())
    });
    match tooltip_text(id, keyed.as_deref().or(text), tooltips_on) {
        Some(shown) => response.on_hover_text(shown),
        None => response,
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tooltip_tests;
