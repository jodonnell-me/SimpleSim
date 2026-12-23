//! The material direction editor (`docs/UI.md`, "M6"): which way the directions 1, 2 and 3
//! of an orthotropic material point in the study's Material cell. Three ways to choose:
//!
//! - **Along the part's X, Y or Z**, with "layers stacked in" an axis (3D printing);
//! - **From a picked straight edge** (direction 1 along the edge);
//! - **From a picked flat face** (its normal is direction 1 or direction 3).
//!
//! While the editor is open the view shows arrows 1 (red), 2 (green) and 3 (blue) on the
//! part ([`arrows`]). OK is one undo step (`SetMaterialOrientation`). Edges and faces are
//! picked in the 3D view; the part's edges are read on another thread (like the Measure
//! tool), and until they arrive faces can still be picked.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{RichText, Ui};
use glam::Vec3 as GVec3;
use simplesim_core::orthotropic::{describe_orientation_on, resolve_orientation};
use simplesim_core::{
    Command, FaceId, MaterialCellId, NormalIs, OrientationSource, PartAxis, PartId, Project, Study,
    Vec3,
};
use simplesim_mesh::{CadTopology, EdgeKind, Pick};

use super::{Click, HelpArea, Verdict, header};
use crate::measure::overlay::Overlay;
use crate::view3d::{Symbol, SymbolKind};

/// Colours of the arrows 1, 2 and 3.
pub const ARROW_COLORS: [[f32; 3]; 3] =
    [[0.85, 0.14, 0.14], [0.10, 0.62, 0.25], [0.12, 0.42, 0.85]];

/// How the directions are chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Along the part's X, Y or Z.
    Axes,
    /// From a picked straight edge.
    Edge,
    /// From a picked flat face.
    Face,
}

/// A straight edge of the part that can be picked.
#[derive(Debug, Clone, PartialEq)]
pub struct StraightEdge {
    /// The edge number (as in the Measure tool).
    pub id: u32,
    /// From the first end to the last end in the part's own axes (mm, not unit length).
    pub direction: Vec3,
    /// Length (mm).
    pub length: f64,
}

/// The part's edges, read on another thread.
enum Edges {
    /// Not asked for yet.
    NotStarted,
    /// Being read.
    Loading(Receiver<Result<CadTopology, String>>),
    /// Ready.
    Ready,
    /// Could not be read (plain English); faces and axes still work.
    Failed(String),
}

/// The state of the material direction editor.
pub struct DirectionEditor {
    /// The material cell whose directions are set.
    pub cell: MaterialCellId,
    /// The part whose edges and faces are picked.
    pub part: Option<PartId>,
    /// How the directions are chosen.
    pub way: Way,
    /// Direction 1 along this axis (for [`Way::Axes`]).
    pub direction1: PartAxis,
    /// The layers are stacked along this axis (direction 3 is made square to direction 1).
    pub stacked: PartAxis,
    /// The picked straight edge.
    pub edge: Option<StraightEdge>,
    /// The picked flat face.
    pub face: Option<FaceId>,
    /// What the face normal gives.
    pub normal_is: NormalIs,
    /// The straight edges of the part, once read.
    pub straight: Vec<StraightEdge>,
    /// The drawing of the part's edges for picking.
    overlay: Option<Overlay>,
    edges: Edges,
    /// What the cell had when the editor opened, to tell whether OK changes anything.
    start: OrientationSource,
}

impl DirectionEditor {
    /// An editor for the active study's Material cell, starting from what it has now.
    pub fn new(project: &Project, study: &Study) -> Self {
        let start = project
            .material_cell(study.material_cell)
            .map(|c| c.orientation.source.clone())
            .unwrap_or(OrientationSource::PartAxes {
                direction1: PartAxis::X,
                stacked: PartAxis::Z,
            });
        let mut e = Self {
            cell: study.material_cell,
            part: study.part,
            way: Way::Axes,
            direction1: PartAxis::X,
            stacked: PartAxis::Z,
            edge: None,
            face: None,
            normal_is: NormalIs::Direction3,
            straight: Vec::new(),
            overlay: None,
            edges: Edges::NotStarted,
            start: start.clone(),
        };
        match start {
            OrientationSource::PartAxes {
                direction1,
                stacked,
            } => {
                e.direction1 = direction1;
                e.stacked = stacked;
            }
            OrientationSource::Edge { direction, stacked } => {
                e.way = Way::Edge;
                e.stacked = stacked;
                e.edge = Some(StraightEdge {
                    id: 0,
                    direction,
                    length: 0.0,
                });
            }
            OrientationSource::Face {
                part,
                face,
                normal_is,
                other,
            } => {
                e.way = Way::Face;
                // The face stays on its part, also in a study with several.
                e.part = Some(part);
                e.face = face;
                e.normal_is = normal_is;
                e.stacked = other;
                e.direction1 = if other == PartAxis::X {
                    PartAxis::Y
                } else {
                    PartAxis::X
                };
            }
        }
        e
    }

    /// The source the current entries describe, or `None` while an edge or face is not
    /// picked yet.
    pub fn source(&self) -> Option<OrientationSource> {
        match self.way {
            Way::Axes => Some(OrientationSource::PartAxes {
                direction1: self.direction1,
                stacked: self.stacked,
            }),
            Way::Edge => self.edge.as_ref().map(|e| OrientationSource::Edge {
                direction: e.direction,
                stacked: self.stacked,
            }),
            Way::Face => Some(OrientationSource::Face {
                part: self.part?,
                face: self.face,
                normal_is: self.normal_is,
                other: self.stacked,
            }),
        }
    }

    /// The command OK applies, `Ok(None)` when nothing changed, or the plain reason it
    /// cannot be used yet.
    pub fn command(&self, project: &Project, _study: &Study) -> Verdict {
        let source = self.source().ok_or_else(|| {
            "Pick a straight edge of the part in the 3D view, or choose another way.".to_owned()
        })?;
        resolve_orientation(project, &source)?;
        if source == self.start {
            return Ok(None);
        }
        Ok(Some(Command::SetMaterialOrientation {
            cell: self.cell,
            orientation: source,
        }))
    }

    /// Picks on `part` from now on; what was picked on another part is forgotten.
    pub fn switch_part(&mut self, part: PartId) {
        self.part = Some(part);
        self.face = None;
        self.edge = None;
        self.straight.clear();
        self.overlay = None;
        self.edges = Edges::NotStarted;
    }

    /// A click on a face or edge in the 3D view.
    pub fn picked(&mut self, pick: Pick) {
        match (self.way, pick) {
            (Way::Edge, Pick::Edge(id)) => {
                if let Some(e) = self.straight.iter().find(|e| e.id == id) {
                    self.edge = Some(e.clone());
                }
            }
            (Way::Face, Pick::Face(face)) => self.face = Some(face),
            _ => {}
        }
    }

    /// Starts reading the part's edges when the editor needs them, takes the answer when
    /// it is ready, and returns the overlay the 3D view draws for picking (`None` for
    /// "along the part's axes").
    pub fn frame(&mut self, project: &Project, radius: f32) -> Option<Overlay> {
        let part_id = self.part?;
        if self.way == Way::Axes {
            return None;
        }
        if matches!(self.edges, Edges::NotStarted) {
            let part = project.part(part_id)?.clone();
            let (tx, rx) = channel();
            let spawned = std::thread::Builder::new()
                .name("direction-edges".into())
                .spawn(move || {
                    let _ = tx.send(simplesim_mesh::topology(&part).map_err(|e| e.to_string()));
                });
            self.edges = match spawned {
                Ok(_) => Edges::Loading(rx),
                Err(_) => Edges::Failed("Could not start reading the part's edges.".into()),
            };
        }
        if let Edges::Loading(rx) = &self.edges {
            match rx.try_recv() {
                Ok(Ok(topology)) => {
                    // The edges are where the part stands; its material directions are in
                    // its own axes.
                    let stands = project.part(part_id);
                    self.straight = topology
                        .edges
                        .iter()
                        .filter(|e| e.kind == EdgeKind::Line && e.points.len() >= 2)
                        .map(|e| {
                            let a = e.points[0];
                            let b = e.points[e.points.len() - 1];
                            let d = Vec3::new(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
                            StraightEdge {
                                id: e.id,
                                direction: stands.map_or(d, |p| p.own_direction(d)),
                                length: e.length,
                            }
                        })
                        .collect();
                    self.overlay = Some(Overlay::new(part_id, &topology, radius));
                    self.edges = Edges::Ready;
                }
                Ok(Err(message)) => self.edges = Edges::Failed(message),
                Err(TryRecvError::Disconnected) => {
                    self.edges =
                        Edges::Failed("Reading the part's edges stopped unexpectedly.".into());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let mut overlay = match (&self.edges, &self.overlay) {
            (Edges::Ready, Some(o)) => o.clone(),
            _ => Overlay {
                part: Some(part_id),
                ..Overlay::default()
            },
        };
        if self.way == Way::Face {
            // Faces only: no edges to hit.
            overlay.edges.clear();
            overlay.vertices.clear();
        }
        overlay.picked = match self.way {
            Way::Edge => self.edge.iter().map(|e| Pick::Edge(e.id)).collect(),
            _ => self.face.iter().map(|f| Pick::Face(*f)).collect(),
        };
        Some(overlay)
    }

    /// True while the part's edges are being read.
    pub fn is_loading(&self) -> bool {
        matches!(self.edges, Edges::Loading(_))
    }
}

/// The three arrows (1, 2, 3) for the current entries, from the middle of the part. Empty
/// while the entries give no directions.
pub fn arrows(editor: &DirectionEditor, project: &Project, center: GVec3) -> Vec<Symbol> {
    let Some(source) = editor.source() else {
        return Vec::new();
    };
    let Ok(own) = resolve_orientation(project, &source) else {
        return Vec::new();
    };
    // As they point now: they turn with the part.
    let part = editor.part.and_then(|id| project.part(id));
    let o = part.map_or_else(|| own.clone(), |p| own.on(p));
    [o.direction1, o.direction2, o.direction3]
        .into_iter()
        .zip(ARROW_COLORS)
        .zip(["1", "2", "3"])
        .map(|((d, color), label)| {
            let direction = GVec3::new(d.x as f32, d.y as f32, d.z as f32);
            Symbol {
                color: Some(color),
                label: Some(label.to_owned()),
                ..Symbol::new(SymbolKind::MaterialDirection, center, direction, direction)
            }
        })
        .collect()
}

/// Draws the editor: OK / Cancel, the three ways, the axis choices and a plain summary.
pub fn draw(
    editor: &mut DirectionEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Material direction", verdict, HelpArea::Material);
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Which way direction 1 (along the grain or print path), 2 and 3 (through the \
             layers) point on the part. The arrows 1, 2 and 3 show them in the 3D view.",
        )
        .weak(),
    );
    ui.add_space(4.0);
    ui.radio_value(&mut editor.way, Way::Axes, "Along the part's X, Y or Z");
    if editor.way == Way::Axes {
        ui.horizontal(|ui| {
            ui.label("Direction 1 along");
            axis_buttons(ui, &mut editor.direction1);
        });
        ui.horizontal(|ui| {
            ui.label("Layers stacked in");
            axis_buttons(ui, &mut editor.stacked);
        });
    }
    ui.radio_value(&mut editor.way, Way::Edge, "From a straight edge");
    if editor.way == Way::Edge {
        ui.label(RichText::new("Click a straight edge of the part in the 3D view.").weak());
        match &editor.edges {
            Edges::Loading(_) => {
                ui.label(RichText::new("Reading the part's edges…").weak());
            }
            Edges::Failed(message) => {
                ui.label(
                    RichText::new(format!("Edges cannot be picked: {message}"))
                        .color(ui.visuals().warn_fg_color),
                );
            }
            _ => {}
        }
        match &editor.edge {
            Some(e) if e.id != 0 => {
                ui.label(format!("Edge {} picked.", e.id));
            }
            Some(_) => {
                ui.label("The edge already set. Click an edge to change it.");
            }
            None => {
                ui.label("No edge picked yet.");
            }
        }
        ui.horizontal(|ui| {
            ui.label("Layers stacked in");
            axis_buttons(ui, &mut editor.stacked);
        });
    }
    ui.radio_value(&mut editor.way, Way::Face, "From a flat face");
    if editor.way == Way::Face {
        ui.label(RichText::new("Click a flat face of the part in the 3D view.").weak());
        match editor.face {
            Some(f) => ui.label(format!("Face {} picked.", f.0)),
            None => ui.label("No face picked yet."),
        };
        ui.radio_value(
            &mut editor.normal_is,
            NormalIs::Direction3,
            "The face is a layer (direction 3 points out of it)",
        );
        ui.radio_value(
            &mut editor.normal_is,
            NormalIs::Direction1,
            "The face is the end of the grain (direction 1 points out of it)",
        );
        ui.horizontal(|ui| {
            ui.label(if editor.normal_is == NormalIs::Direction3 {
                "Direction 1 near"
            } else {
                "Direction 3 near"
            });
            axis_buttons(ui, &mut editor.stacked);
        });
    }
    ui.add_space(6.0);
    if let Some(source) = editor.source()
        && let Ok(o) = resolve_orientation(project, &source)
    {
        let part = editor.part.and_then(|id| project.part(id));
        ui.label(RichText::new(describe_orientation_on(&o, part)).strong());
    }
    click
}

fn axis_buttons(ui: &mut Ui, value: &mut PartAxis) {
    for axis in [PartAxis::X, PartAxis::Y, PartAxis::Z] {
        ui.selectable_value(value, axis, axis.label());
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{Face, FaceKind};

    fn face(id: u32, normal: Vec3) -> Face {
        Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 100.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: Some(normal),
            axis: None,
            radius: None,
            fingerprint: format!("face {id}"),
        }
    }

    fn doc() -> Document {
        let mut doc = Document::new();
        crate::import::add_part(
            &mut doc,
            "b.step",
            b"x".to_vec(),
            vec![
                face(1, Vec3::new(0.0, 0.0, 1.0)),
                face(2, Vec3::new(1.0, 0.0, 0.0)),
            ],
        )
        .unwrap();
        doc
    }

    fn editor(doc: &Document) -> DirectionEditor {
        DirectionEditor::new(doc.project(), doc.active_study().unwrap())
    }

    #[test]
    fn it_opens_on_the_default_and_ok_changes_nothing_until_something_changes() {
        let doc = doc();
        let study = doc.active_study().unwrap();
        let mut e = editor(&doc);
        assert_eq!(e.command(doc.project(), study), Ok(None));
        e.direction1 = PartAxis::Y;
        assert!(matches!(
            e.command(doc.project(), study),
            Ok(Some(Command::SetMaterialOrientation { .. }))
        ));
    }

    #[test]
    fn the_same_axis_twice_is_refused_in_plain_english() {
        let doc = doc();
        let study = doc.active_study().unwrap();
        let mut e = editor(&doc);
        e.direction1 = PartAxis::Z;
        let reason = e.command(doc.project(), study).unwrap_err();
        assert!(reason.contains("two different axes"), "{reason}");
    }

    #[test]
    fn a_face_gives_direction_3_and_is_one_undo_step() {
        let mut doc = doc();
        let before = doc.project().clone();
        let mut e = editor(&doc);
        e.way = Way::Face;
        e.stacked = PartAxis::X; // direction 1 near X
        let study = doc.active_study().unwrap().clone();
        assert!(e.command(doc.project(), &study).is_err()); // no face yet
        e.picked(Pick::Face(FaceId(2)));
        // Face 2's normal is X, so "direction 1 near X" cannot work.
        assert!(e.command(doc.project(), &study).is_err());
        e.picked(Pick::Face(FaceId(1)));
        let command = e.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
        let cell = doc.project().material_cell(study.material_cell).unwrap();
        assert_eq!(cell.orientation.direction3, Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(cell.orientation.direction1, Vec3::new(1.0, 0.0, 0.0));
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn an_edge_gives_direction_1_and_the_arrows_follow() {
        let doc = doc();
        let study = doc.active_study().unwrap();
        let mut e = editor(&doc);
        e.way = Way::Edge;
        assert!(e.command(doc.project(), study).is_err()); // nothing picked
        e.straight = vec![StraightEdge {
            id: 7,
            direction: Vec3::new(0.0, 3.0, 0.0),
            length: 3.0,
        }];
        e.picked(Pick::Edge(7));
        assert!(e.command(doc.project(), study).unwrap().is_some());
        let symbols = arrows(&e, doc.project(), GVec3::ZERO);
        assert_eq!(symbols.len(), 3);
        assert!((symbols[0].direction - GVec3::Y).length() < 1e-6);
        assert!((symbols[2].direction - GVec3::Z).length() < 1e-6);
        assert_eq!(symbols[1].label.as_deref(), Some("2"));
        // On a turned part the arrows point where the directions point now.
        let mut doc = doc;
        let part = doc.project().parts[0].id;
        let placement = Some(simplesim_core::Placement {
            offset: Vec3::default(),
            angles_deg: [90.0, 0.0, 0.0],
        });
        doc.apply(Command::SetPartPlacement { part, placement })
            .unwrap();
        let symbols = arrows(&e, doc.project(), GVec3::ZERO);
        assert!((symbols[0].direction - GVec3::Z).length() < 1e-6);
        assert!((symbols[2].direction + GVec3::Y).length() < 1e-6);
    }
}
