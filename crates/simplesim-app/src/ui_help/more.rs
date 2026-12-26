//! The tooltip entries of the set-up editors, Measure, the Compare bar, the Materials tab,
//! the Diagram window and the small buttons inside the Results tab (M9 #242). Same rules as
//! [`super::TABLE`]: one short plain-English text, and the help page F1 opens (an id from
//! `help::PAGES`). [`super::info`] looks here as well.

use super::{UiId, UiInfo};

/// The ids of the entries in [`TABLE`].
pub mod ids {
    use super::UiId;
    /// `editor.ok.supports`.
    pub const EDITOR_OK_SUPPORTS: UiId = "editor.ok.supports";
    /// `editor.ok.loads`.
    pub const EDITOR_OK_LOADS: UiId = "editor.ok.loads";
    /// `editor.ok.mesh`.
    pub const EDITOR_OK_MESH: UiId = "editor.ok.mesh";
    /// `editor.ok.face-group`.
    pub const EDITOR_OK_FACE_GROUP: UiId = "editor.ok.face-group";
    /// `editor.ok.material`.
    pub const EDITOR_OK_MATERIAL: UiId = "editor.ok.material";
    /// `editor.ok.two-d`.
    pub const EDITOR_OK_TWO_D: UiId = "editor.ok.two-d";
    /// `editor.ok.move-part`.
    pub const EDITOR_OK_PART: UiId = "editor.ok.move-part";
    /// `editor.ok.shell`.
    pub const EDITOR_OK_SHELLS: UiId = "editor.ok.shell";
    /// `editor.ok.joint`.
    pub const EDITOR_OK_JOINT: UiId = "editor.ok.joint";
    /// `editor.ok.connector`.
    pub const EDITOR_OK_CONNECTOR: UiId = "editor.ok.connector";
    /// `editor.ok.fine-model`.
    pub const EDITOR_OK_FINE_MODEL: UiId = "editor.ok.fine-model";
    /// `fine.look-closer`.
    pub const FINE_LOOK_CLOSER: UiId = "fine.look-closer";
    /// `fine.area`.
    pub const FINE_AREA: UiId = "fine.area";
    /// `fine.cut-limit`.
    pub const FINE_CUT_LIMIT: UiId = "fine.cut-limit";
    /// `editor.cancel`.
    pub const EDITOR_CANCEL: UiId = "editor.cancel";
    /// `editor.formula`.
    pub const EDITOR_FORMULA: UiId = "editor.formula";
    /// `editor.formula-system`.
    pub const EDITOR_FORMULA_SYSTEM: UiId = "editor.formula-system";
    /// `editor.force-per-area`.
    pub const EDITOR_FORCE_PER_AREA: UiId = "editor.force-per-area";
    /// `editor.rpm`.
    pub const EDITOR_RPM: UiId = "editor.rpm";
    /// `editor.spin-axis`.
    pub const EDITOR_SPIN_AXIS: UiId = "editor.spin-axis";
    /// `editor.angular-acceleration`.
    pub const EDITOR_ANGULAR_ACCEL: UiId = "editor.angular-acceleration";
    /// `editor.cylindrical.radial`.
    pub const EDITOR_CYL_RADIAL: UiId = "editor.cylindrical.radial";
    /// `editor.cylindrical.round`.
    pub const EDITOR_CYL_ROUND: UiId = "editor.cylindrical.round";
    /// `editor.cylindrical.axial`.
    pub const EDITOR_CYL_AXIAL: UiId = "editor.cylindrical.axial";
    /// `editor.remove-face`.
    pub const EDITOR_REMOVE_FACE: UiId = "editor.remove-face";
    /// `editor.remove-edge`.
    pub const EDITOR_REMOVE_EDGE: UiId = "editor.remove-edge";
    /// `editor.split-this`.
    pub const EDITOR_SPLIT_THIS: UiId = "editor.split-this";
    /// `tree.split-part`.
    pub const TREE_SPLIT_PART: UiId = "tree.split-part";
    /// `editor.section.through-axis`.
    pub const EDITOR_THROUGH_AXIS: UiId = "editor.section.through-axis";
    /// `editor.section.position`.
    pub const EDITOR_SECTION_POSITION: UiId = "editor.section.position";
    /// `editor.section.flip`.
    pub const EDITOR_SECTION_FLIP: UiId = "editor.section.flip";
    /// `editor.mesh.draft`.
    pub const EDITOR_MESH_DRAFT: UiId = "editor.mesh.draft";
    /// `editor.mesh.quality`.
    pub const EDITOR_MESH_QUALITY: UiId = "editor.mesh.quality";
    /// `editor.mesh.adaptive`.
    pub const EDITOR_MESH_ADAPTIVE: UiId = "editor.mesh.adaptive";
    /// `editor.mesh.target`.
    pub const EDITOR_MESH_TARGET: UiId = "editor.mesh.target";
    /// `editor.mesh.passes`.
    pub const EDITOR_MESH_PASSES: UiId = "editor.mesh.passes";
    /// `editor.mesh.nodes`.
    pub const EDITOR_MESH_NODES: UiId = "editor.mesh.nodes";
    /// `face-menu.hide`.
    pub const FACE_HIDE: UiId = "face-menu.hide";
    /// `face-menu.add-fixture`.
    pub const FACE_ADD_FIXTURE: UiId = "face-menu.add-fixture";
    /// `face-menu.add-load`.
    pub const FACE_ADD_LOAD: UiId = "face-menu.add-load";
    /// `face-menu.measure`.
    pub const FACE_MEASURE: UiId = "face-menu.measure";
    /// `face-menu.new-group`.
    pub const FACE_NEW_GROUP: UiId = "face-menu.new-group";
    /// `measure.done`.
    pub const MEASURE_DONE: UiId = "measure.done";
    /// `measure.clear`.
    pub const MEASURE_CLEAR: UiId = "measure.clear";
    /// `measure.remove-pick`.
    pub const MEASURE_REMOVE: UiId = "measure.remove-pick";
    /// `measure.copy-section`.
    pub const MEASURE_COPY_SECTION: UiId = "measure.copy-section";
    /// `measure.copy-value`.
    pub const MEASURE_COPY_VALUE: UiId = "measure.copy-value";
    /// `measure.copy-all`.
    pub const MEASURE_COPY_ALL: UiId = "measure.copy-all";
    /// `compare.plot`.
    pub const COMPARE_PLOT: UiId = "compare.plot";
    /// `compare.scale`.
    pub const COMPARE_SCALE: UiId = "compare.scale";
    /// `compare.leave`.
    pub const COMPARE_LEAVE: UiId = "compare.leave";
    /// `compare.deformed`.
    pub const COMPARE_DEFORMED: UiId = "compare.deformed";
    /// `compare.fit`.
    pub const COMPARE_FIT: UiId = "compare.fit";
    /// `compare.run`.
    pub const COMPARE_RUN: UiId = "compare.run";
    /// `diagram.pick-on-part`.
    pub const DIAGRAM_PICK: UiId = "diagram.pick-on-part";
    /// `materials.new-isotropic`.
    pub const MATERIALS_ISOTROPIC: UiId = "materials.new-isotropic";
    /// `materials.new-orthotropic`.
    pub const MATERIALS_ORTHOTROPIC: UiId = "materials.new-orthotropic";
    /// `materials.set-direction`.
    pub const MATERIALS_DIRECTION: UiId = "materials.set-direction";
    /// `materials.compressive-strength`.
    pub const MATERIALS_COMPRESSIVE: UiId = "materials.compressive-strength";
    /// `results.previous-plot`.
    pub const RESULTS_PREVIOUS: UiId = "results.previous-plot";
    /// `results.next-plot`.
    pub const RESULTS_NEXT: UiId = "results.next-plot";
    /// `results.true-scale`.
    pub const RESULTS_TRUE_SCALE: UiId = "results.true-scale";
    /// `results.rerun-high-quality`.
    pub const RESULTS_RERUN_HQ: UiId = "results.rerun-high-quality";
    /// `results.criterion`.
    pub const RESULTS_CRITERION: UiId = "results.criterion";
    /// `results.fixture-row`.
    pub const RESULTS_FIXTURE_ROW: UiId = "results.fixture-row";
    /// `results.balance`.
    pub const RESULTS_BALANCE: UiId = "results.balance";
    /// `results.round-off`.
    pub const RESULTS_ROUND_OFF: UiId = "results.round-off";
    /// `results.more-hot-spots`.
    pub const RESULTS_MORE_SPOTS: UiId = "results.more-hot-spots";
    /// `results.keep-point`.
    pub const RESULTS_KEEP_POINT: UiId = "results.keep-point";
    /// `results.copy-points`.
    pub const RESULTS_COPY_POINTS: UiId = "results.copy-points";
}

use ids::*;

const fn e(id: UiId, tooltip: &'static str, help_page: Option<&'static str>) -> UiInfo {
    UiInfo {
        id,
        tooltip,
        help_page,
    }
}

/// The entries.
pub const TABLE: &[UiInfo] = &[
    e(
        EDITOR_FORMULA,
        "A number, or a formula of x, y, z and r in mm. Example: 0.1 + 0.02*z gets stronger higher up.",
        Some("formulas"),
    ),
    e(
        EDITOR_FORMULA_SYSTEM,
        "The axes the formula's x, y, z and r use: the global axes, or a coordinate system. r is the distance from its Z axis.",
        Some("formulas"),
    ),
    e(
        EDITOR_FORCE_PER_AREA,
        "Force per area: a force spread over the faces that can change with position, along the face or a direction you give.",
        Some("loads"),
    ),
    e(
        EDITOR_RPM,
        "Revolutions per minute. The same speed in rad/s is shown beside it. A negative speed turns the other way.",
        Some("loads"),
    ),
    e(
        EDITOR_SPIN_AXIS,
        "The axis the part spins about: the axis of a round face or edge you click, or the global X, Y or Z.",
        Some("loads"),
    ),
    e(
        EDITOR_ANGULAR_ACCEL,
        "How fast the speed changes, in rad/s². Positive speeds up, negative slows down. Empty means a steady speed.",
        Some("loads"),
    ),
    e(
        EDITOR_CYL_RADIAL,
        "Radial: away from the axis, into or out of the hole. Free, Fixed, or move by a set amount.",
        Some("supports"),
    ),
    e(
        EDITOR_CYL_ROUND,
        "Round the axis: turning about the axis. Free, Fixed, or turn by a set angle in degrees.",
        Some("supports"),
    ),
    e(
        EDITOR_CYL_AXIAL,
        "Along the axis: sliding in or out of the hole. Free, Fixed, or move by a set amount.",
        Some("supports"),
    ),
    e(
        EDITOR_OK_SUPPORTS,
        "Keep these settings and close the editor. Undo takes them back.",
        Some("supports"),
    ),
    e(
        EDITOR_OK_LOADS,
        "Keep these settings and close the editor. Undo takes them back.",
        Some("loads"),
    ),
    e(
        EDITOR_OK_MESH,
        "Keep these mesh settings and close the editor. Undo takes them back.",
        Some("mesh"),
    ),
    e(
        EDITOR_OK_FACE_GROUP,
        "Keep this group and close the editor. Undo takes it back.",
        Some("face-groups"),
    ),
    e(
        EDITOR_OK_MATERIAL,
        "Keep this direction and close the editor. Undo takes it back.",
        Some("material"),
    ),
    e(
        EDITOR_OK_TWO_D,
        "Keep this shape and close the editor. Undo takes it back.",
        Some("two-d"),
    ),
    e(
        EDITOR_OK_PART,
        "Move the part there and close the editor. Undo takes it back.",
        Some("parts"),
    ),
    e(
        EDITOR_OK_SHELLS,
        "Keep these shell, beam or cross-section settings and close the editor. Undo takes it back.",
        Some("shells-and-beams"),
    ),
    e(
        EDITOR_OK_JOINT,
        "Keep this joint and close the editor. Undo takes it back.",
        Some("joints"),
    ),
    e(
        EDITOR_OK_CONNECTOR,
        "Keep this connector and close the editor. Undo takes it back.",
        Some("connectors"),
    ),
    e(
        FINE_LOOK_CLOSER,
        "Make a fine model here: a small area with a much finer mesh, moved by the full study.",
        Some("fine-models"),
    ),
    e(
        FINE_AREA,
        "The box round the small area that gets a much finer mesh. Drag its sides in the 3D view.",
        Some("fine-models"),
    ),
    e(
        FINE_CUT_LIMIT,
        "How much the stress on the cut faces may differ between the full study and the fine model.",
        Some("fine-models"),
    ),
    e(
        EDITOR_OK_FINE_MODEL,
        "Keep this fine model and close the editor. Undo takes it back.",
        Some("fine-models"),
    ),
    e(EDITOR_CANCEL, "Close without changing anything.", None),
    e(EDITOR_REMOVE_FACE, "Take this face out of the list.", None),
    e(EDITOR_REMOVE_EDGE, "Take this edge out of the list.", None),
    e(
        EDITOR_SPLIT_THIS,
        "Divide it first. What you have typed here is kept.",
        Some("split-lines"),
    ),
    e(
        TREE_SPLIT_PART,
        "Divide a face or edge, so that a load or fixture can act on a piece.",
        Some("split-lines"),
    ),
    e(
        EDITOR_THROUGH_AXIS,
        "The plane that holds the axis.",
        Some("two-d"),
    ),
    e(
        EDITOR_SECTION_POSITION,
        "Drag, or click the number and type a position.",
        Some("two-d"),
    ),
    e(
        EDITOR_SECTION_FLIP,
        "Use the other side of the plane.",
        Some("two-d"),
    ),
    e(
        EDITOR_MESH_DRAFT,
        "Tet4 elements: quick to make and solve, approximate results.",
        Some("mesh"),
    ),
    e(
        EDITOR_MESH_QUALITY,
        "Tet10 elements: slower, more accurate results.",
        Some("mesh"),
    ),
    e(
        EDITOR_MESH_ADAPTIVE,
        "Runs the study, makes the mesh finer where the estimated error is large, and runs \
         again until the target is reached.",
        Some("adaptive"),
    ),
    e(
        EDITOR_MESH_TARGET,
        "Stop when the estimated error of the whole model is at most this.",
        Some("adaptive"),
    ),
    e(
        EDITOR_MESH_PASSES,
        "The most runs. The first run counts as a pass.",
        Some("adaptive"),
    ),
    e(
        EDITOR_MESH_NODES,
        "The finest mesh allowed. 300 000 nodes need about 9 GB of memory.",
        Some("adaptive"),
    ),
    e(
        FACE_HIDE,
        "Hide this face while you pick. Hidden faces come back when the editor closes.",
        Some("face-groups"),
    ),
    e(
        FACE_ADD_FIXTURE,
        "Open the fixed support with this face picked.",
        Some("supports"),
    ),
    e(
        FACE_ADD_LOAD,
        "Open the force editor with this face picked.",
        Some("loads"),
    ),
    e(
        FACE_MEASURE,
        "Open the Measure tool and click faces, edges or corners.",
        Some("measure"),
    ),
    e(
        FACE_NEW_GROUP,
        "Open the face group editor with this face picked.",
        Some("face-groups"),
    ),
    e(MEASURE_DONE, "Close the Measure tool.", Some("measure")),
    e(MEASURE_CLEAR, "Un-pick everything.", Some("measure")),
    e(MEASURE_REMOVE, "Remove this pick.", Some("measure")),
    e(MEASURE_COPY_SECTION, "Copy these values.", Some("measure")),
    e(
        MEASURE_COPY_VALUE,
        "Click to copy this value.",
        Some("measure"),
    ),
    e(
        MEASURE_COPY_ALL,
        "Copy everything shown here.",
        Some("measure"),
    ),
    e(
        COMPARE_PLOT,
        "The plots that every ticked study can show.",
        Some("compare"),
    ),
    e(
        COMPARE_SCALE,
        "Every pane uses this one colour scale.",
        Some("compare"),
    ),
    e(
        COMPARE_LEAVE,
        "Back to the single view (Esc, or Compare again).",
        Some("compare"),
    ),
    e(
        COMPARE_DEFORMED,
        "Show every part as it bends, at one scale.",
        Some("compare"),
    ),
    e(
        COMPARE_FIT,
        "Zoom every pane to its whole part (F).",
        Some("compare"),
    ),
    e(COMPARE_RUN, "Run this study.", Some("compare")),
    e(
        DIAGRAM_PICK,
        "Then click the part in the 3D view.",
        Some("diagrams"),
    ),
    e(
        MATERIALS_ISOTROPIC,
        "The same stiffness in every direction (steel, aluminium).",
        Some("material"),
    ),
    e(
        MATERIALS_ORTHOTROPIC,
        "A different stiffness in each of three directions (wood, 3D-printed parts).",
        Some("material"),
    ),
    e(
        MATERIALS_DIRECTION,
        "Choose which way directions 1, 2 and 3 point on the part.",
        Some("material"),
    ),
    e(
        MATERIALS_COMPRESSIVE,
        "For brittle materials such as cast iron. The Mohr-Coulomb and max normal stress safety factors use it. Type a positive number.",
        Some("material"),
    ),
    e(
        RESULTS_PREVIOUS,
        "Previous plot (Left arrow).",
        Some("plots"),
    ),
    e(RESULTS_NEXT, "Next plot (Right arrow).", Some("plots")),
    e(
        RESULTS_TRUE_SCALE,
        "Show the deformed shape at its real size.",
        Some("results"),
    ),
    e(
        RESULTS_RERUN_HQ,
        "Switch the mesh to Tet10 (high quality) and run again.",
        Some("mesh"),
    ),
    e(
        RESULTS_CRITERION,
        "How the factor of safety is worked out from the stress.",
        Some("results"),
    ),
    e(
        RESULTS_FIXTURE_ROW,
        "Click: the fixture's faces flash and a red arrow shows its reaction.",
        Some("results"),
    ),
    e(
        RESULTS_BALANCE,
        "Applied loads plus reactions; zero when the run is in balance.",
        Some("results"),
    ),
    e(
        RESULTS_ROUND_OFF,
        "A tiny value next to the others in this row: round-off in the solver, zero for practical purposes.",
        Some("results"),
    ),
    e(
        RESULTS_MORE_SPOTS,
        "Show 5 more, up to 20.",
        Some("results"),
    ),
    e(
        RESULTS_KEEP_POINT,
        "Keep the point you clicked, so its values stay in the table.",
        Some("results"),
    ),
    e(
        RESULTS_COPY_POINTS,
        "Copy the table for a spreadsheet.",
        Some("results"),
    ),
];
