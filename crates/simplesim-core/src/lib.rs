//! SimpleSim core: the project data model, units (mm, N, MPa internally), undoable commands and the `.ssim` file format.
//!
//! See `docs/ROADMAP.md` for what this crate will contain and when.

pub mod adaptive;
pub mod assembly;
pub mod assembly_edit;
pub mod assembly_results;
pub mod assistant;
pub mod assistant_ask;
pub mod assistant_summary;
mod assistant_thin;
pub mod axis_support;
pub mod beam_runs;
pub mod beams;
pub mod bodies;
pub mod bolt_holes;
pub mod cells;
pub mod command;
pub mod coords;
pub mod cross_section;
pub mod deflate;
pub mod design;
pub mod design_table;
pub mod error_estimate;
pub mod examples;
pub mod export;
pub mod expr;
pub mod fasteners;
pub mod file;
pub mod fine_model;
pub mod fine_piece;
pub mod fine_results;
pub mod geom;
pub mod hot_spots;
pub mod ids;
pub mod iso;
pub mod links;
pub mod materials;
pub mod mesh_controls;
pub mod model;
pub mod noise;
pub mod orthotropic;
pub mod patches;
pub mod placement;
pub mod reimport;
pub mod report;
pub mod result_components;
pub mod results_sampling;
pub mod run;
mod run_units;
pub mod section_forces;
pub mod session;
pub mod sheet_holes;
pub mod shell;
pub mod split;
pub mod strain;
pub mod stress;
#[cfg(test)]
mod test_png;
pub mod thin_results;
pub mod timing;
pub mod units;
pub mod validate;

pub use assembly::{
    Assembly, Bolt, BoltEnd, BoltSize, BoltStrength, Connector, ConnectorKind, FoundJoint,
    FoundJoints, FoundSheetJoint, Joint, JointFacts, JointKind, JointSearch, PartOverlap, Pin,
    RigidLink, Spring, StudyItem, Tightening,
};
pub use assistant::{
    Applied, Assistant, LogEntry, LogKind, Question, QuestionId, SuggestedChange, Suggestion,
    SuggestionId, ago_text,
};
pub use assistant_ask::{AskDetails, AskSubject, Spot, ask_details, question_text};
pub use beams::{Beam, BeamFrame, BeamPoint, FrameSource, NewFrameFile};
pub use bodies::{BodyReplacement, NewBody};
pub use command::{CellKind, Command, CommandError, Outcome, SectionEdges};
pub use coords::{CoordinateSystem, CsDefinition};
pub use cross_section::{CrossSection, SectionOutline, SectionShape};
pub use design::{
    DesignParameter, DesignRow, DesignStudy, DesignValue, DesignValues, FixtureField, LoadField,
    RowState,
};
pub use fasteners::StrengthClass;
pub use fine_model::{FineBox, FineMesh, FineModel};
pub use geom::{Axis, STANDARD_GRAVITY, UP, Vec3};
pub use ids::*;
pub use links::CellLink;
pub use mesh_controls::mesh_control_problems;
pub use model::*;
pub use placement::Placement;
pub use report::{ReportPlot, ReportSettings, ResultComponent};
pub use session::{Group, Session};
pub use shell::{Shell, ShellFace, ShellSource, SurfacePosition};
pub use split::{
    DividedPart, DividedSection, EdgeEnd, EdgePieces, FacePiece, FacePieces, PartDivision,
    SectionDivision, SectionEdgePieces, SplitAt, SplitLine, SplitLineKind, SplitPlane, SplitPoint,
    SplitPointPlace,
};
pub use units::{DisplayUnits, Quantity};
pub use validate::Problem;

/// Crate version, from Cargo.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
