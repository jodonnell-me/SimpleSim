//! The mesher the app, the command line, MCP, the report and the design study all give to
//! `simplesim_solver::run`.

use simplesim_core::adaptive::{AssemblyToMesh, SizeField, StudyMesher, StudyToMesh};
use simplesim_core::run::{FeMesh, RunControl};
use simplesim_core::{MeshSettings, Part, Section};

/// Gmsh as the mesher of a run: [`crate::mesh_part_sized`] for 3D studies,
/// [`crate::mesh_section_sized`] for 2D ones, [`crate::mesh_assembly`] for studies with
/// several solids and [`crate::mesh_study`] for those with shells or beams.
#[derive(Debug, Clone, Copy, Default)]
pub struct GmshMesher;

impl StudyMesher for GmshMesher {
    fn mesh_part(
        &self,
        part: &Part,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        // Never the solid of a part that is to be calculated as a shell.
        match part.shell {
            Some(_) => crate::mesh_shell(part, settings, sizes, control),
            None => crate::mesh_part_sized(part, settings, sizes, control),
        }
        .map_err(|e| e.to_string())
    }

    fn mesh_section(
        &self,
        part: &Part,
        section: &Section,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        crate::mesh_section_sized(part, section, settings, sizes, control)
            .map_err(|e| e.to_string())
    }

    fn mesh_assembly(
        &self,
        assembly: &AssemblyToMesh,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        crate::mesh_assembly(assembly, settings, sizes, control).map_err(|e| e.to_string())
    }

    fn mesh_study(
        &self,
        study: &StudyToMesh,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        crate::mesh_study(study, settings, sizes, control).map_err(|e| e.to_string())
    }
}
