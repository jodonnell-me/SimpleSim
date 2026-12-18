//! How the part is drawn: shaded, shaded with edges, wireframe or mesh. A personal
//! setting (remembered between runs), never part of the project.

use serde::{Deserialize, Serialize};

/// The display style of the 3D view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DisplayStyle {
    /// Solid surfaces only.
    Shaded,
    /// Solid surfaces and the CAD edges (the default).
    #[default]
    ShadedWithEdges,
    /// The CAD edges only. Faces that are selected or under the cursor stay filled so
    /// picking can still be seen.
    Wireframe,
    /// Solid surfaces and the edges of the finite element mesh (once there is a mesh).
    Mesh,
}

impl DisplayStyle {
    /// All styles, in the order of the menu.
    pub const ALL: [DisplayStyle; 4] = [
        DisplayStyle::Shaded,
        DisplayStyle::ShadedWithEdges,
        DisplayStyle::Wireframe,
        DisplayStyle::Mesh,
    ];

    /// Plain-English name for the menu.
    pub fn name(self) -> &'static str {
        match self {
            DisplayStyle::Shaded => "Shaded",
            DisplayStyle::ShadedWithEdges => "Shaded with edges",
            DisplayStyle::Wireframe => "Wireframe",
            DisplayStyle::Mesh => "Mesh",
        }
    }

    /// One line saying what the style shows.
    pub fn hint(self) -> &'static str {
        match self {
            DisplayStyle::Shaded => "Solid surfaces, no lines",
            DisplayStyle::ShadedWithEdges => "Solid surfaces with the CAD edges",
            DisplayStyle::Wireframe => "Only the CAD edges, so you can see through the part",
            DisplayStyle::Mesh => "Solid surfaces with the finite element mesh",
        }
    }

    /// The style `name` says (any case, spaces or dashes), for the screenshot command.
    /// Returns `None` for text that is not a style.
    pub fn from_text(text: &str) -> Option<Self> {
        let key: String = text
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        match key.as_str() {
            "shaded" => Some(DisplayStyle::Shaded),
            "shadedwithedges" | "edges" | "shadededges" => Some(DisplayStyle::ShadedWithEdges),
            "wireframe" | "wire" => Some(DisplayStyle::Wireframe),
            "mesh" => Some(DisplayStyle::Mesh),
            _ => None,
        }
    }
}

/// What to draw this frame, worked out from the style and what exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StylePlan {
    /// Draw the solid triangles (all of them, or only the selected and hovered faces and
    /// the symbols when `fill_only_marked`).
    pub surface: bool,
    /// Only triangles with an overlay colour are drawn (wireframe of a plain part).
    pub fill_only_marked: bool,
    /// Draw the CAD edges.
    pub cad_edges: bool,
    /// Draw the finite element mesh edges.
    pub mesh_edges: bool,
}

/// A note shown over the view when a style cannot be shown as asked.
pub type StyleNote = Option<&'static str>;

impl DisplayStyle {
    /// What to draw for this style. `has_mesh` is true while a result plot (which carries
    /// the mesh) is shown; `results` is the same thing, kept apart for clarity.
    ///
    /// * Wireframe has no CAD edges for a result plot, so the plot stays shaded (with a
    ///   note); the contours are never hidden.
    /// * Mesh without a mesh stays shaded with edges and says what to do.
    pub fn plan(self, results: bool) -> (StylePlan, StyleNote) {
        let shaded = |edges: bool| StylePlan {
            surface: true,
            fill_only_marked: false,
            cad_edges: edges,
            mesh_edges: false,
        };
        match self {
            DisplayStyle::Shaded => (shaded(false), None),
            DisplayStyle::ShadedWithEdges => (shaded(true), None),
            DisplayStyle::Wireframe if results => (
                shaded(false),
                Some("Wireframe shows the part only. The plot stays shaded."),
            ),
            DisplayStyle::Wireframe => (
                StylePlan {
                    surface: true,
                    fill_only_marked: true,
                    cad_edges: true,
                    mesh_edges: false,
                },
                None,
            ),
            DisplayStyle::Mesh if results => (
                StylePlan {
                    mesh_edges: true,
                    ..shaded(false)
                },
                None,
            ),
            DisplayStyle::Mesh => (shaded(true), Some("No mesh yet \u{2014} Run first")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_shaded_with_edges() {
        assert_eq!(DisplayStyle::default(), DisplayStyle::ShadedWithEdges);
    }

    #[test]
    fn style_names_are_read_in_plain_forms() {
        assert_eq!(
            DisplayStyle::from_text("Shaded with edges"),
            Some(DisplayStyle::ShadedWithEdges)
        );
        assert_eq!(
            DisplayStyle::from_text("wireframe"),
            Some(DisplayStyle::Wireframe)
        );
        assert_eq!(DisplayStyle::from_text(" MESH "), Some(DisplayStyle::Mesh));
        assert_eq!(DisplayStyle::from_text("glass"), None);
        for s in DisplayStyle::ALL {
            assert_eq!(DisplayStyle::from_text(s.name()), Some(s));
        }
    }

    #[test]
    fn mesh_without_a_mesh_says_so_and_stays_shaded() {
        let (plan, note) = DisplayStyle::Mesh.plan(false);
        assert_eq!(note, Some("No mesh yet \u{2014} Run first"));
        assert!(plan.surface && !plan.mesh_edges);
        let (plan, note) = DisplayStyle::Mesh.plan(true);
        assert!(note.is_none() && plan.surface && plan.mesh_edges && !plan.cad_edges);
    }

    #[test]
    fn wireframe_draws_only_edges_for_a_part_and_keeps_a_plot_shaded() {
        let (plan, _) = DisplayStyle::Wireframe.plan(false);
        assert!(plan.cad_edges && plan.fill_only_marked);
        let (plan, note) = DisplayStyle::Wireframe.plan(true);
        assert!(plan.surface && !plan.fill_only_marked && note.is_some());
    }

    #[test]
    fn styles_with_and_without_edges() {
        assert!(!DisplayStyle::Shaded.plan(false).0.cad_edges);
        assert!(DisplayStyle::ShadedWithEdges.plan(true).0.surface);
        assert!(!DisplayStyle::ShadedWithEdges.plan(true).0.mesh_edges);
    }
}
