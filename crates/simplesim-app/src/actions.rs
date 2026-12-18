//! The actions that toolbar buttons start. In this issue they only set
//! `SimpleSimApp::pending_action`; later issues handle each one.

/// A toolbar action that is wired to a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Import a STEP or IGES part.
    ImportPart,
    /// Choose the material of the study.
    Material,
    /// Add a fixed support.
    AddFixed,
    /// Add a roller support.
    AddRoller,
    /// Add a hinge (round faces only, 3D).
    AddHinge,
    /// Add a prescribed displacement.
    AddDisplacement,
    /// Add an elastic (spring) support.
    AddElastic,
    /// Add a force load.
    AddForce,
    /// Add a pressure load.
    AddPressure,
    /// Add gravity on the whole part.
    AddGravity,
    /// Add a torque (3D).
    AddTorque,
    /// Add a bearing load (3D).
    AddBearing,
    /// Add a remote load / mass (3D).
    AddRemote,
    /// Create the mesh.
    Mesh,
    /// Make or change a face group.
    FaceGroup,
    /// Start a 3D study on the shown part.
    NewStudy3d,
    /// Start a 2D plane-stress study (thin plate).
    NewStudyPlaneStress,
    /// Start a 2D plane-strain study (long body).
    NewStudyPlaneStrain,
    /// Start a 2D axisymmetric study (round body).
    NewStudyAxisymmetric,
    /// Open the Measure tool.
    Measure,
    /// Run the study.
    Run,
    /// Stop the run.
    Stop,
    /// Run ▾: run every study that needs a re-run, one after another.
    RunAllStale,
    /// Show a von Mises stress plot.
    PlotVonMises,
    /// Show a displacement plot.
    PlotDisplacement,
    /// Show a factor of safety plot.
    PlotFactorOfSafety,
    /// Show the mesh quality plot (aspect ratio of each element).
    PlotMeshQuality,
    /// Show the largest principal stress P1.
    PlotPrincipalP1,
    /// Show the middle principal stress P2.
    PlotPrincipalP2,
    /// Show the smallest principal stress P3.
    PlotPrincipalP3,
    /// Show the Tresca stress (max shear).
    PlotTresca,
    /// Show one of the 2D stress plots: hoop, radial or axial stress (axisymmetric), or the
    /// stress in the section's u or v direction (plane stress and plane strain).
    Plot2d(crate::results::Plot),
    /// Switch the section view (the cut through the part) on or off.
    ToggleSection,
    /// Open the Diagram window: shear and moment between two points.
    DiagramShearMoment,
    /// Open the Diagram window: a result along a path.
    DiagramPath,
    /// Open or leave Compare (studies side by side). A view mode, not a command.
    Compare,
}

impl Action {
    /// Plain-English name, used in messages.
    pub fn label(self) -> &'static str {
        match self {
            Self::ImportPart => "Import part",
            Self::Material => "Material",
            Self::AddFixed => "Fixed support",
            Self::AddRoller => "Roller support",
            Self::AddHinge => "Hinge",
            Self::AddDisplacement => "Prescribed displacement",
            Self::AddElastic => "Elastic support",
            Self::AddTorque => "Torque",
            Self::AddBearing => "Bearing load",
            Self::AddRemote => "Remote load / mass",
            Self::AddForce => "Force",
            Self::AddPressure => "Pressure",
            Self::AddGravity => "Gravity",
            Self::Mesh => "Mesh",
            Self::FaceGroup => "Face group",
            Self::NewStudy3d => "New 3D study",
            Self::NewStudyPlaneStress => "New 2D study (plane stress)",
            Self::NewStudyPlaneStrain => "New 2D study (plane strain)",
            Self::NewStudyAxisymmetric => "New 2D study (axisymmetric)",
            Self::Measure => "Measure",
            Self::Run => "Run",
            Self::Stop => "Stop",
            Self::RunAllStale => "Run all studies that need a re-run",
            Self::PlotVonMises => "Von Mises stress plot",
            Self::PlotDisplacement => "Displacement plot",
            Self::PlotFactorOfSafety => "Factor of safety plot",
            Self::PlotMeshQuality => "Mesh quality plot",
            Self::PlotPrincipalP1 => "Principal stress P1 plot",
            Self::PlotPrincipalP2 => "Principal stress P2 plot",
            Self::PlotPrincipalP3 => "Principal stress P3 plot",
            Self::PlotTresca => "Tresca stress plot",
            Self::Plot2d(plot) => plot.label(),
            Self::ToggleSection => "Section view",
            Self::DiagramShearMoment => "Shear and moment between two points",
            Self::DiagramPath => "Graph along a path",
            Self::Compare => "Compare",
        }
    }

    /// The note shown in the status strip until the action is connected.
    pub fn not_connected_note(self) -> String {
        format!("{} is not connected yet", self.label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_names_the_action_in_plain_english() {
        assert_eq!(
            Action::ImportPart.not_connected_note(),
            "Import part is not connected yet"
        );
        assert_eq!(
            Action::AddPressure.not_connected_note(),
            "Pressure is not connected yet"
        );
    }
}
