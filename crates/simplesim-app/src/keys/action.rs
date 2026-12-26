//! Everything a key or mouse button can be bound to, in the fixed order the Settings tab
//! lists them, with their names, labels and SimpleSim default bindings.

use std::sync::OnceLock;

use egui::Key;

use super::{Combo, KeyCombo, MouseButton, MouseCombo};
use crate::actions::Action;
use crate::results::Plot;
use crate::settings::UiMode;
use crate::view3d::StandardView;

/// Something a key or a mouse button can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionId {
    /// Turn the 3D view (mouse drag).
    Rotate,
    /// Move the 3D view sideways (mouse drag).
    Pan,
    /// Zoom the 3D view (mouse drag up and down).
    ZoomDrag,
    /// Add a face to the selection instead of replacing it (mouse click).
    SelectAdd,
    /// New project.
    New,
    /// Open a saved project.
    Open,
    /// Save the project.
    Save,
    /// Undo the last change.
    Undo,
    /// Redo the change undone.
    Redo,
    /// Open the help page of the button under the pointer (or Getting started).
    Help,
    /// Zoom to the whole part (every pane in Compare).
    Fit,
    /// Turn the view to a standard view.
    View(StandardView),
    /// Open or close the view cube at the pointer.
    ViewCube,
    /// Open or close the shortcut box at the pointer.
    ShortcutBox,
    /// Show the next ticked plot.
    NextPlot,
    /// Show the previous ticked plot.
    PreviousPlot,
    /// Fold or unfold the work tree.
    FoldWorkTree,
    /// Fold or unfold the study manager.
    FoldStudyManager,
    /// A toolbar command (never a plot action: those are [`ActionId::Plot`]).
    Tool(Action),
    /// Show a result plot.
    Plot(Plot),
}

/// How an action is triggered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionKind {
    /// A key press.
    Key,
    /// A mouse drag in the 3D view.
    Drag,
    /// A mouse click in the 3D view.
    Click,
}

/// The controls that are always the same and cannot be changed, as (control, what it
/// does), for the Settings tab to list greyed.
pub const FIXED_CONTROLS: &[(&str, &str)] = &[
    ("Esc", "Close or cancel"),
    ("Enter", "Confirm"),
    ("Tab", "Go to the next box"),
    ("Mouse wheel", "Zoom the view"),
    ("Click", "Pick a face"),
    ("Right-click", "Face menu"),
    (
        "Alt+click",
        "Hide a face while picking, or pick the face behind",
    ),
];

/// The toolbar commands that are not plots, in toolbar order.
const TOOLS: [Action; 33] = [
    Action::ImportPart,
    Action::NewStudy3d,
    Action::NewStudyPlaneStress,
    Action::NewStudyPlaneStrain,
    Action::NewStudyAxisymmetric,
    Action::Material,
    Action::AddFixed,
    Action::AddRoller,
    Action::AddHinge,
    Action::AddDisplacement,
    Action::AddElastic,
    Action::AddCylindrical,
    Action::AddForce,
    Action::AddPressure,
    Action::AddForcePerArea,
    Action::AddCentrifugal,
    Action::AddGravity,
    Action::AddTorque,
    Action::AddBearing,
    Action::AddRemote,
    Action::FaceGroup,
    Action::Shell,
    Action::Beams,
    Action::Mesh,
    Action::Run,
    Action::Stop,
    Action::RunAllStale,
    Action::Measure,
    Action::ToggleSection,
    Action::DiagramShearMoment,
    Action::DiagramPath,
    Action::Compare,
    Action::DesignStudy,
];

/// The most-used actions, mouse first, then keyboard. The rest follow in toolbar order.
const MOST_USED: [ActionId; 25] = [
    ActionId::Rotate,
    ActionId::Pan,
    ActionId::ZoomDrag,
    ActionId::SelectAdd,
    ActionId::Undo,
    ActionId::Redo,
    ActionId::Save,
    ActionId::Fit,
    ActionId::ViewCube,
    ActionId::ShortcutBox,
    ActionId::Tool(Action::Run),
    ActionId::Tool(Action::Measure),
    ActionId::Tool(Action::AddFixed),
    ActionId::Tool(Action::AddForce),
    ActionId::Tool(Action::Mesh),
    ActionId::NextPlot,
    ActionId::PreviousPlot,
    ActionId::FoldWorkTree,
    ActionId::FoldStudyManager,
    ActionId::Open,
    ActionId::New,
    ActionId::Help,
    ActionId::View(StandardView::Isometric),
    ActionId::View(StandardView::Front),
    ActionId::View(StandardView::Top),
];

impl ActionId {
    /// Every action in the fixed order of the Settings tab: most used first (mouse, then
    /// keyboard), then the other views, toolbar commands and plots.
    pub fn ordered() -> &'static [ActionId] {
        static LIST: OnceLock<Vec<ActionId>> = OnceLock::new();
        LIST.get_or_init(|| {
            let mut out = MOST_USED.to_vec();
            let rest = StandardView::SHORTCUT_ORDER
                .into_iter()
                .map(ActionId::View)
                .chain(TOOLS.into_iter().map(ActionId::Tool))
                .chain(Plot::ALL.into_iter().map(ActionId::Plot));
            for a in rest {
                if !out.contains(&a) {
                    out.push(a);
                }
            }
            out
        })
    }

    /// The action of a toolbar command; plot actions become [`ActionId::Plot`].
    pub fn from_action(action: Action) -> Self {
        match action.plot() {
            Some(plot) => Self::Plot(plot),
            None => Self::Tool(action),
        }
    }

    /// The toolbar action this runs, for toolbar commands and plots.
    pub fn toolbar_action(self) -> Option<Action> {
        match self {
            Self::Tool(a) => Some(a),
            Self::Plot(p) => Some(plot_action(p)),
            _ => None,
        }
    }

    /// Key, drag or click.
    pub fn kind(self) -> ActionKind {
        match self {
            Self::Rotate | Self::Pan | Self::ZoomDrag => ActionKind::Drag,
            Self::SelectAdd => ActionKind::Click,
            _ => ActionKind::Key,
        }
    }

    /// The stable name stored in the settings file. Toolbar commands and plots use their
    /// tooltip id (`ui_help::action_id`), so the two never drift apart.
    pub fn name(self) -> &'static str {
        match self {
            Self::Rotate => "mouse.rotate",
            Self::Pan => "mouse.pan",
            Self::ZoomDrag => "mouse.zoom",
            Self::SelectAdd => "mouse.select-add",
            Self::New => "app.new",
            Self::Open => "app.open",
            Self::Save => "app.save",
            Self::Undo => "app.undo",
            Self::Redo => "app.redo",
            Self::Help => "app.help",
            Self::Fit => "view.fit",
            Self::View(v) => match v {
                StandardView::Front => "view.front",
                StandardView::Back => "view.back",
                StandardView::Left => "view.left",
                StandardView::Right => "view.right",
                StandardView::Top => "view.top",
                StandardView::Bottom => "view.bottom",
                StandardView::Isometric => "view.isometric",
            },
            Self::ViewCube => "view.cube",
            Self::ShortcutBox => "app.shortcut-box",
            Self::NextPlot => "plot.next",
            Self::PreviousPlot => "plot.previous",
            Self::FoldWorkTree => "app.fold-work-tree",
            Self::FoldStudyManager => "app.fold-study-manager",
            Self::Tool(a) => crate::ui_help::action_id(a),
            Self::Plot(p) => crate::ui_help::plot_id(p),
        }
    }

    /// The action stored under `name`, if there is one.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ordered().iter().copied().find(|a| a.name() == name)
    }

    /// The plain-English name shown in the Settings tab and in conflict messages.
    pub fn label(self) -> String {
        match self {
            Self::Rotate => "Rotate the view".into(),
            Self::Pan => "Pan the view".into(),
            Self::ZoomDrag => "Zoom the view (drag)".into(),
            Self::SelectAdd => "Add a face to the selection".into(),
            Self::New => "New project".into(),
            Self::Open => "Open project".into(),
            Self::Save => "Save".into(),
            Self::Undo => "Undo".into(),
            Self::Redo => "Redo".into(),
            Self::Help => "Help".into(),
            Self::Fit => "Zoom to fit".into(),
            Self::View(v) => format!("{} view", v.label()),
            Self::ViewCube => "View cube".into(),
            Self::ShortcutBox => "Shortcut box".into(),
            Self::NextPlot => "Next plot".into(),
            Self::PreviousPlot => "Previous plot".into(),
            Self::FoldWorkTree => "Fold or unfold the work tree".into(),
            Self::FoldStudyManager => "Fold or unfold the study manager".into(),
            Self::Tool(a) => a.label().into(),
            Self::Plot(p) => plot_action(p).label().into(),
        }
    }

    /// True for the actions only Advanced mode has: their keys do nothing in Simple mode.
    pub fn is_advanced(self) -> bool {
        self.toolbar_action().is_some_and(Action::is_advanced)
    }

    /// Whether the action's key works in `mode`.
    pub fn works_in(self, mode: UiMode) -> bool {
        mode == UiMode::Advanced || !self.is_advanced()
    }

    /// The actions whose Ctrl or F-key binding also works while a text box has the
    /// keyboard (as Ctrl+Z, Ctrl+S, F1 and F5 always have). A plain letter never does.
    pub fn works_while_typing(self) -> bool {
        matches!(
            self,
            Self::New
                | Self::Open
                | Self::Save
                | Self::Undo
                | Self::Redo
                | Self::Help
                | Self::Tool(Action::Run)
        )
    }

    /// The SimpleSim default bindings (main, second). See the "Default keys" table in
    /// `docs/UI.md`.
    pub fn default_slots(self) -> [Option<Combo>; 2] {
        use Key as K;
        let key = |k: KeyCombo| [Some(Combo::Key(k)), None];
        let none = [None, None];
        match self {
            Self::Rotate => [
                Some(Combo::Mouse(MouseCombo::plain(MouseButton::Right))),
                Some(Combo::Mouse(MouseCombo::plain(MouseButton::Middle))),
            ],
            Self::Pan => [
                Some(Combo::Mouse(MouseCombo::ctrl(MouseButton::Middle))),
                None,
            ],
            Self::ZoomDrag => none,
            Self::SelectAdd => [
                Some(Combo::Mouse(MouseCombo::ctrl(MouseButton::Left))),
                None,
            ],
            Self::New => key(KeyCombo::ctrl(K::N)),
            Self::Open => key(KeyCombo::ctrl(K::O)),
            Self::Save => key(KeyCombo::ctrl(K::S)),
            Self::Undo => key(KeyCombo::ctrl(K::Z)),
            Self::Redo => key(KeyCombo::ctrl(K::Y)),
            Self::Help => key(KeyCombo::plain(K::F1)),
            Self::Fit => key(KeyCombo::plain(K::F)),
            Self::View(v) => {
                let digit = match v {
                    StandardView::Front => K::Num1,
                    StandardView::Back => K::Num2,
                    StandardView::Left => K::Num3,
                    StandardView::Right => K::Num4,
                    StandardView::Top => K::Num5,
                    StandardView::Bottom => K::Num6,
                    StandardView::Isometric => K::Num7,
                };
                key(KeyCombo::ctrl(digit))
            }
            Self::ViewCube => key(KeyCombo::plain(K::Space)),
            // Shift+S as well: before 0.9.1 the S box ignored Shift.
            Self::ShortcutBox => [
                Some(Combo::Key(KeyCombo::plain(K::S))),
                Some(Combo::Key(KeyCombo::shift(K::S))),
            ],
            Self::NextPlot => key(KeyCombo::plain(K::ArrowRight)),
            Self::PreviousPlot => key(KeyCombo::plain(K::ArrowLeft)),
            Self::FoldWorkTree => key(KeyCombo::plain(K::T)),
            Self::FoldStudyManager => key(KeyCombo::plain(K::M)),
            Self::Tool(Action::Run) => key(KeyCombo::plain(K::F5)),
            Self::Tool(Action::Measure) => key(KeyCombo::ctrl(K::M)),
            Self::Tool(Action::AddFixed) => key(KeyCombo::ctrl_shift(K::F)),
            Self::Tool(Action::AddForce) => key(KeyCombo::ctrl_shift(K::L)),
            Self::Tool(Action::Mesh) => key(KeyCombo::ctrl_shift(K::M)),
            Self::Tool(_) | Self::Plot(_) => none,
        }
    }
}

/// The toolbar action that shows `plot` (the named plot actions where there is one).
fn plot_action(plot: Plot) -> Action {
    match plot {
        Plot::VonMises => Action::PlotVonMises,
        Plot::Displacement => Action::PlotDisplacement,
        Plot::FactorOfSafety => Action::PlotFactorOfSafety,
        Plot::MeshQuality => Action::PlotMeshQuality,
        Plot::PrincipalP1 => Action::PlotPrincipalP1,
        Plot::PrincipalP2 => Action::PlotPrincipalP2,
        Plot::PrincipalP3 => Action::PlotPrincipalP3,
        Plot::Tresca => Action::PlotTresca,
        other => Action::Plot2d(other),
    }
}
