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
    /// Add a force per area load (a force spread over the faces; may change with position).
    AddForcePerArea,
    /// Add a centrifugal load: the whole part spinning about an axis.
    AddCentrifugal,
    /// Add a cylindrical fixture: a round face held radially, round and along its axis (3D).
    AddCylindrical,
    /// Add gravity on the whole part.
    AddGravity,
    /// Add a torque (3D).
    AddTorque,
    /// Add a bearing load (3D).
    AddBearing,
    /// Add a remote load / mass (3D).
    AddRemote,
    /// Make or change a shell from faces of a thin part (3D).
    Shell,
    /// Draw beams (3D).
    Beams,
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
    /// Open or close the Design study window (Advanced mode). Not a command itself.
    DesignStudy,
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
            Self::AddForcePerArea => "Force per area",
            Self::AddCentrifugal => "Centrifugal load",
            Self::AddCylindrical => "Cylindrical fixture",
            Self::AddGravity => "Gravity",
            Self::Shell => "Shell",
            Self::Beams => "Beams",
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
            Self::DesignStudy => "Design study",
        }
    }

    /// The plot this action shows, for the plot actions.
    pub fn plot(self) -> Option<crate::results::Plot> {
        use crate::results::Plot;
        match self {
            Self::PlotVonMises => Some(Plot::VonMises),
            Self::PlotDisplacement => Some(Plot::Displacement),
            Self::PlotFactorOfSafety => Some(Plot::FactorOfSafety),
            Self::PlotMeshQuality => Some(Plot::MeshQuality),
            Self::PlotPrincipalP1 => Some(Plot::PrincipalP1),
            Self::PlotPrincipalP2 => Some(Plot::PrincipalP2),
            Self::PlotPrincipalP3 => Some(Plot::PrincipalP3),
            Self::PlotTresca => Some(Plot::Tresca),
            Self::Plot2d(plot) => Some(plot),
            _ => None,
        }
    }

    /// True for the actions that Simple mode hides: hinge, prescribed displacement, elastic
    /// support, cylindrical fixture, torque, bearing, remote load, and the advanced plots (see
    /// [`Plot::is_advanced`](crate::results::Plot::is_advanced)). Advanced mode shows
    /// everything. Every menu (toolbar, shortcut box, command search) asks this one
    /// function, so a new entry cannot be forgotten in one place.
    pub fn is_advanced(self) -> bool {
        match self.plot() {
            Some(plot) => plot.is_advanced(),
            None => matches!(
                self,
                Self::AddHinge
                    | Self::AddDisplacement
                    | Self::AddElastic
                    | Self::AddCylindrical
                    | Self::AddTorque
                    | Self::AddBearing
                    | Self::AddRemote
                    | Self::DesignStudy
            ),
        }
    }

    /// Whether the action is shown in `mode`: everything in Advanced, all but the advanced
    /// ones in Simple.
    pub fn shown_in(self, mode: crate::settings::UiMode) -> bool {
        mode == crate::settings::UiMode::Advanced || !self.is_advanced()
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
    fn simple_mode_hides_exactly_the_advanced_supports_loads_and_plots() {
        use crate::results::Plot;
        let hidden = [
            Action::AddHinge,
            Action::AddDisplacement,
            Action::AddElastic,
            Action::AddCylindrical,
            Action::AddTorque,
            Action::AddBearing,
            Action::AddRemote,
            Action::PlotPrincipalP1,
            Action::PlotPrincipalP2,
            Action::PlotPrincipalP3,
            Action::PlotTresca,
            Action::DesignStudy,
        ];
        let kept = [
            Action::ImportPart,
            Action::Material,
            Action::AddFixed,
            Action::AddRoller,
            Action::AddForce,
            Action::AddPressure,
            Action::AddForcePerArea,
            Action::AddCentrifugal,
            Action::AddGravity,
            Action::Mesh,
            Action::FaceGroup,
            Action::NewStudy3d,
            Action::NewStudyPlaneStress,
            Action::NewStudyPlaneStrain,
            Action::NewStudyAxisymmetric,
            Action::Measure,
            Action::Run,
            Action::Stop,
            Action::RunAllStale,
            Action::PlotVonMises,
            Action::PlotDisplacement,
            Action::PlotFactorOfSafety,
            Action::PlotMeshQuality,
            Action::ToggleSection,
            Action::DiagramShearMoment,
            Action::DiagramPath,
            Action::Compare,
        ];
        for a in hidden {
            assert!(a.is_advanced(), "{a:?} should be advanced");
        }
        for a in kept {
            assert!(!a.is_advanced(), "{a:?} should stay in Simple mode");
        }
        // Plots: exactly the principal stresses, Tresca, the stress components and every strain plot.
        let advanced: Vec<Plot> = Plot::ALL.into_iter().filter(|p| p.is_advanced()).collect();
        for p in Plot::ALL {
            let expect = matches!(
                p,
                Plot::PrincipalP1
                    | Plot::PrincipalP2
                    | Plot::PrincipalP3
                    | Plot::Tresca
                    | Plot::StressX
                    | Plot::StressY
                    | Plot::StressZ
                    | Plot::StressXY
                    | Plot::StressYZ
                    | Plot::StressZX
                    | Plot::EquivalentStrain
                    | Plot::StrainX
                    | Plot::StrainY
                    | Plot::StrainZ
                    | Plot::ShearXY
                    | Plot::ShearYZ
                    | Plot::ShearZX
                    | Plot::PrincipalE1
                    | Plot::PrincipalE2
                    | Plot::PrincipalE3
                    | Plot::StrainU
                    | Plot::StrainV
                    | Plot::StrainRadial
                    | Plot::StrainAxial
                    | Plot::StrainHoop
                    | Plot::ErrorEstimate
                    | Plot::Component
            );
            assert_eq!(p.is_advanced(), expect, "{p:?}");
            assert_eq!(Action::Plot2d(p).is_advanced(), expect, "{p:?}");
        }
        assert_eq!(advanced.len(), 27);
        // Kept plots.
        for p in [
            Plot::VonMises,
            Plot::Displacement,
            Plot::DisplacementX,
            Plot::DisplacementY,
            Plot::DisplacementZ,
            Plot::FactorOfSafety,
            Plot::HoopStress,
            Plot::RadialStress,
            Plot::AxialStress,
            Plot::StressU,
            Plot::StressV,
        ] {
            assert!(!p.is_advanced(), "{p:?}");
        }
    }

    #[test]
    fn shown_in_follows_the_mode() {
        use crate::settings::UiMode;
        assert!(Action::AddHinge.shown_in(UiMode::Advanced));
        assert!(!Action::AddHinge.shown_in(UiMode::Simple));
        assert!(Action::AddFixed.shown_in(UiMode::Simple));
    }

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
