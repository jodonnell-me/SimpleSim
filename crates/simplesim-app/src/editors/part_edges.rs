//! Picking edges of a 3D part for a support along a line (issue #227, `docs/UI.md`
//! "M8 — supports on edges"). The Fixed support and Prescribed displacement editors
//! pick faces **or** CAD edges: while one of them is open on a 3D part, the part's edges
//! are read on another thread (as in the Measure tool and the material direction editor)
//! and drawn over the part — only the solid's own edges (`simplesim_mesh::solid_topology`),
//! never loose sketch curves of the CAD file, which no support can hold; a click on an edge adds it, a second click removes it. Faces
//! are picked as before. One fixture holds faces or edges, not both.

use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{RichText, Ui};
use simplesim_core::{FaceGroupId, FaceId, PartEdgeId, PartId, Project, Target};
use simplesim_mesh::{CadTopology, Pick};

use super::{Editor, face_group};
use crate::app::SimpleSimApp;
use crate::measure::overlay::Overlay;
use crate::view3d::DrawnFrom;

/// The hint shown in the editors that can pick edges.
pub const HINT: &str = "Click faces or edges";

/// The reason OK is off while nothing is picked, in the editors that can pick edges.
pub const PICK_SOMETHING: &str = "Pick at least one face or edge in the 3D view.";

/// The reason OK is off when faces and edges are both picked.
pub const NOT_BOTH: &str = "Pick faces or edges, not both. Make a second fixture for the other.";

/// The target of a fixture that may hold faces, a face group or CAD edges of `part`: the
/// edges when some are picked, else what [`face_group::target_of`] gives. Refused (with
/// the reason) when nothing is picked, or when edges come with faces or a face group.
pub fn target_of(
    project: &Project,
    part: PartId,
    faces: &BTreeSet<FaceId>,
    group: Option<FaceGroupId>,
    edges: &BTreeSet<PartEdgeId>,
) -> Result<Target, String> {
    if edges.is_empty() {
        if group.is_none() && faces.is_empty() {
            return Err(PICK_SOMETHING.into());
        }
        return face_group::target_of(project, part, faces, group);
    }
    if group.is_some() || !faces.is_empty() {
        return Err(NOT_BOTH.into());
    }
    Ok(Target::PartEdges {
        part,
        edges: edges.iter().copied().collect(),
    })
}

/// The edges of a fixture target on CAD edges of the part, for an editor opened on it.
pub fn edges_of(target: &Target) -> BTreeSet<PartEdgeId> {
    match target {
        Target::PartEdges { edges, .. } => edges.iter().copied().collect(),
        _ => BTreeSet::new(),
    }
}

/// The note for a part from a format 4 project file, which stores no edge facts. Its
/// edges are still read from the stored STEP file for picking (see [`EdgeReader`]), and
/// supports on them work; only their symbols need the stored facts.
pub const OLD_FILE_NOTE: &str = "This part comes from an older project file, so supports on \
its edges show no symbols yet. Replace the part with its STEP file (right-click Part \u{2192} \
Replace with a newer STEP file\u{2026}) to show them.";

/// The line under an editor's edge list: the reader's note while the edges are read (or
/// why they cannot be), else [`OLD_FILE_NOTE`] when `part` has no stored edge facts.
pub fn edges_note(project: &Project, part: PartId, reader: &EdgeReader) -> Option<String> {
    reader.note().or_else(|| {
        project
            .part(part)
            .filter(|p| p.edges.is_empty())
            .map(|_| OLD_FILE_NOTE.to_owned())
    })
}

/// Draws the hint and the picked edges line under the faces choice, with `note` (the
/// edges are being read, or could not be read) when there is one.
pub fn draw_picked(ui: &mut Ui, edges: &mut BTreeSet<PartEdgeId>, note: Option<&str>) {
    draw_picked_titled(ui, edges, note, HINT);
}

/// [`draw_picked`] with its own heading above the picked edges line.
pub fn draw_picked_titled(
    ui: &mut Ui,
    edges: &mut BTreeSet<PartEdgeId>,
    note: Option<&str>,
    heading: &str,
) {
    ui.add_space(4.0);
    ui.label(RichText::new(heading).strong());
    let summary = match edges.len() {
        0 => "No edges picked.".to_owned(),
        1 => "1 edge picked.".to_owned(),
        n => format!("{n} edges picked."),
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(summary).weak());
        if !edges.is_empty() && ui.small_button("Clear edges").clicked() {
            edges.clear();
        }
    });
    if let Some(note) = note {
        ui.label(RichText::new(crate::glyphs::glyphs(note)).weak());
    }
}

/// The part's edges, read on another thread.
enum State {
    /// Not asked for.
    Idle,
    /// Being read.
    Loading(Receiver<Result<CadTopology, String>>),
    /// Ready: the drawing for picking.
    Ready(Overlay),
    /// Could not be read (plain English); faces can still be picked.
    Failed(String),
}

/// The CAD edges of the part being picked on, read once per part and kept while editors
/// that pick edges open and close. Not saved; not part of the project.
pub struct EdgeReader {
    /// The part, and the file and splits its edges were read from.
    part: Option<(PartId, DrawnFrom)>,
    state: State,
}

impl Default for EdgeReader {
    fn default() -> Self {
        Self {
            part: None,
            state: State::Idle,
        }
    }
}

impl EdgeReader {
    /// A plain-English note while the edges are being read or could not be read.
    pub fn note(&self) -> Option<String> {
        match &self.state {
            State::Loading(_) => Some("Reading the part's edges…".into()),
            State::Failed(message) => Some(format!("The edges cannot be picked: {message}")),
            State::Idle | State::Ready(_) => None,
        }
    }

    /// True while the edges are being read.
    pub fn is_loading(&self) -> bool {
        matches!(self.state, State::Loading(_))
    }

    /// Starts reading the edges of `part` (or keeps the edges already read for the same
    /// CAD file and splits), takes the answer when it is ready, and returns the overlay to draw.
    fn overlay(&mut self, project: &Project, part: PartId, radius: f32) -> Option<&Overlay> {
        let p = project.part(part)?;
        let held = |(id, from): &(PartId, DrawnFrom)| *id == part && from.fits(p);
        if !self.part.as_ref().is_some_and(held) {
            let copy = p.clone();
            let (tx, rx) = channel();
            let spawned = std::thread::Builder::new()
                .name("fixture-edges".into())
                .spawn(move || {
                    let _ =
                        tx.send(simplesim_mesh::solid_topology(&copy).map_err(|e| e.to_string()));
                });
            self.state = match spawned {
                Ok(_) => State::Loading(rx),
                Err(_) => State::Failed("Could not start reading the part's edges.".into()),
            };
            self.part = Some((part, DrawnFrom::of(p)));
        }
        if let State::Loading(rx) = &self.state {
            match rx.try_recv() {
                Ok(Ok(topology)) => {
                    self.state = State::Ready(Overlay::new(part, &topology, radius))
                }
                Ok(Err(message)) => self.state = State::Failed(message),
                Err(TryRecvError::Disconnected) => {
                    self.state =
                        State::Failed("Reading the part's edges stopped unexpectedly.".into());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        match &self.state {
            State::Ready(o) => Some(o),
            _ => None,
        }
    }
}

/// Each frame while an editor that picks edges is open on a 3D part: reads the part's
/// edges and hands the 3D view the overlay that draws them, with the picked faces and
/// edges marked. Clicks then come back as `ViewEvent::MeasureClick` (see
/// [`picked`]). Does nothing for other editors.
pub fn frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    let Some(editor) = app.setup.editor.as_ref() else {
        return;
    };
    if app.view.flat || editor.edge_picks().is_none() {
        return;
    }
    let Some(part) = editor.part() else {
        return;
    };
    let radius = match app.parts.get(part) {
        Some(crate::view3d::PartState::Ready(p)) => p.radius,
        _ => return,
    };
    let mut overlay = app
        .setup
        .part_edges
        .overlay(app.doc.project(), part, radius)
        .cloned()
        .unwrap_or_else(|| Overlay {
            part: Some(part),
            ..Overlay::default()
        });
    // Corners cannot be picked for a support.
    overlay.vertices.clear();
    if let Some(editor) = app.setup.editor.as_ref() {
        overlay.picked = editor
            .picks()
            .into_iter()
            .flatten()
            .map(|f| Pick::Face(*f))
            .chain(
                editor
                    .edge_picks()
                    .into_iter()
                    .flatten()
                    .map(|e| Pick::Edge(e.0)),
            )
            .collect();
    }
    app.view.measure = Some(overlay);
    let note = edges_note(app.doc.project(), part, &app.setup.part_edges);
    if let Some(editor) = app.setup.editor.as_mut() {
        editor.set_edges_note(note);
    }
    if app.setup.part_edges.is_loading() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

/// A click on the part while an editor that picks edges is open: an edge is added or
/// removed; a face likewise (as a plain face click would); corners do nothing. Returns
/// false when the open editor does not pick edges.
pub fn picked(editor: &mut Editor, pick: Pick) -> bool {
    if editor.edge_picks().is_none() {
        return false;
    }
    match pick {
        Pick::Edge(id) => {
            if let Some(edges) = editor.edge_picks_mut() {
                let id = PartEdgeId(id);
                if !edges.remove(&id) {
                    edges.insert(id);
                }
            }
        }
        Pick::Face(face) => {
            if let Some(faces) = editor.picks_mut() {
                super::toggle_pick(faces, face);
            }
        }
        Pick::Vertex(_) => {}
    }
    true
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::actions::Action;
    use crate::view3d::{SymbolKind, ViewEvent};
    use simplesim_core::{FixtureKind, PartEdge};
    use simplesim_mesh::{Solid, build_step, import_cad};

    fn gmsh() -> bool {
        if simplesim_mesh::is_available() {
            return true;
        }
        assert!(
            std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
            "Gmsh is required but could not be loaded"
        );
        eprintln!("SKIPPED: the Gmsh library is not available");
        false
    }

    /// An app with a 100 x 20 x 10 block imported for real (faces and CAD edges), shown.
    fn app_with_block() -> (SimpleSimApp, PartId, Vec<PartEdge>) {
        let bytes = build_step(&Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0])).unwrap();
        let imported = import_cad("block.step", &bytes).unwrap();
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        let part = crate::import::add_part_with_edges(
            &mut app.doc,
            "block.step",
            bytes,
            imported.faces,
            imported.edges.clone(),
        )
        .unwrap();
        app.parts.insert_ready(
            app.doc.project(),
            part,
            std::sync::Arc::new(imported.display),
        );
        (app, part, imported.edges)
    }

    /// Runs the editor frame until the part's edges are read and drawn (about 30 s at most).
    fn until_edges_shown(app: &mut SimpleSimApp, ctx: &egui::Context) {
        for _ in 0..600 {
            crate::editors::frame(app, ctx);
            if app
                .view
                .measure
                .as_ref()
                .is_some_and(|o| !o.edges.is_empty())
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the part's edges were never shown");
    }

    /// A click on an edge, through the same event the 3D view sends.
    fn click(app: &mut SimpleSimApp, ctx: &egui::Context, part: PartId, pick: Pick, hide: bool) {
        app.view.push_event(ViewEvent::MeasureClick {
            part,
            pick: Some(pick),
            hide,
        });
        crate::editors::frame(app, ctx);
    }

    /// The long edge along X at y = 0, z = 0.
    fn bottom_edge(edges: &[PartEdge]) -> PartEdgeId {
        edges
            .iter()
            .find(|e| {
                (e.length - 100.0).abs() < 1e-6
                    && [e.start, e.end]
                        .iter()
                        .all(|p| p.y.abs() < 1e-9 && p.z.abs() < 1e-9)
            })
            .unwrap()
            .id
    }

    #[test]
    fn the_fixed_editor_picks_an_edge_and_ok_holds_the_part_along_it() {
        if !gmsh() {
            return;
        }
        let _idle = crate::testing::WaitForGmsh;
        let (mut app, part, edges) = app_with_block();
        let ctx = egui::Context::default();
        assert!(crate::editors::handle_action(&mut app, Action::AddFixed));
        until_edges_shown(&mut app, &ctx);
        // Every CAD edge is drawn for picking; corners are not offered.
        let overlay = app.view.measure.as_ref().unwrap();
        assert_eq!(overlay.edges.len(), 12);
        assert!(overlay.vertices.is_empty());

        let edge = bottom_edge(&edges);
        click(&mut app, &ctx, part, Pick::Edge(edge.0), false);
        let editor = app.setup.editor.as_ref().unwrap();
        assert_eq!(
            editor
                .edge_picks()
                .unwrap()
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            vec![edge]
        );
        // The part has stored edge facts: no note under the edge list.
        let Editor::Fixture(f) = editor else {
            panic!("not the fixed editor");
        };
        assert_eq!(f.edges_note, None);
        // The picked edge is drawn as picked.
        assert!(
            app.view
                .measure
                .as_ref()
                .unwrap()
                .picked
                .contains(&Pick::Edge(edge.0))
        );
        // A face as well: refused in plain words; Alt-click hides a face instead.
        let face = app.doc.project().parts[0].faces[0].id;
        click(&mut app, &ctx, part, Pick::Face(face), false);
        let study = app.doc.active_study().unwrap().clone();
        let verdict = app
            .setup
            .editor
            .as_ref()
            .unwrap()
            .verdict(app.doc.project(), &study);
        assert_eq!(verdict, Err(NOT_BOTH.to_owned()));
        click(&mut app, &ctx, part, Pick::Face(face), false);
        let other = app.doc.project().parts[0].faces[1].id;
        click(&mut app, &ctx, part, Pick::Face(other), true);
        assert!(app.view.hidden_faces.contains(&other));
        assert!(
            app.setup
                .editor
                .as_ref()
                .unwrap()
                .picks()
                .unwrap()
                .is_empty()
        );

        // OK: one undo step, a Fixed support on that edge; the work tree says so.
        let commands = app
            .setup
            .editor
            .as_ref()
            .unwrap()
            .commands(app.doc.project(), Some(&study))
            .unwrap();
        assert_eq!(commands.len(), 1);
        app.doc.apply(commands.into_iter().next().unwrap()).unwrap();
        let fixture = app.doc.project().fixture_cells[0].fixtures[0].clone();
        assert_eq!(fixture.kind, FixtureKind::Fixed);
        assert_eq!(
            fixture.target,
            Target::PartEdges {
                part,
                edges: vec![edge]
            }
        );
        assert_eq!(
            crate::summary::fixture_summary(app.doc.project(), &fixture),
            "Fixed on 1 edge"
        );
        // Symbols stand along the edge: at its two ends and its middle.
        let display = match app.parts.get(part) {
            Some(crate::view3d::PartState::Ready(p)) => p.clone(),
            _ => panic!("no display"),
        };
        let symbols =
            crate::view3d::symbols::symbols_for(app.doc.project(), &study, part, &display);
        let cones: Vec<_> = symbols
            .iter()
            .filter(|s| s.kind == SymbolKind::Fixture)
            .collect();
        assert_eq!(cones.len(), 3);
        for s in &cones {
            assert!(
                s.anchor.y.abs() < 1e-4 && s.anchor.z.abs() < 1e-4,
                "{:?}",
                s.anchor
            );
        }

        // Editing it again opens on the same edge; clicking it again removes it.
        let mut edit =
            crate::editors::FixtureEditor::edit(app.doc.project(), &study, &fixture).unwrap();
        assert_eq!(edit.edges.iter().copied().collect::<Vec<_>>(), vec![edge]);
        let mut e = Editor::Fixture(edit.clone());
        assert!(picked(&mut e, Pick::Edge(edge.0)));
        assert!(e.edge_picks().unwrap().is_empty());
        edit.edges.clear();
        assert_eq!(
            edit.command(app.doc.project(), &study),
            Err(PICK_SOMETHING.to_owned())
        );
        app.doc.undo().unwrap();
        assert!(app.doc.project().fixture_cells[0].fixtures.is_empty());
    }

    #[test]
    fn a_part_without_stored_edges_still_picks_edges_and_says_so() {
        if !gmsh() {
            return;
        }
        let _idle = crate::testing::WaitForGmsh;
        // As a project from a format 4 file: the part has no stored edge facts.
        let bytes = build_step(&Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0])).unwrap();
        let imported = import_cad("block.step", &bytes).unwrap();
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        let part =
            crate::import::add_part(&mut app.doc, "block.step", bytes, imported.faces).unwrap();
        assert!(app.doc.project().parts[0].edges.is_empty());
        app.parts.insert_ready(
            app.doc.project(),
            part,
            std::sync::Arc::new(imported.display),
        );
        let ctx = egui::Context::default();
        assert!(crate::editors::handle_action(&mut app, Action::AddFixed));
        until_edges_shown(&mut app, &ctx);
        // The edges come from the stored STEP file, so they can be picked.
        assert_eq!(app.view.measure.as_ref().unwrap().edges.len(), 12);
        let edge = bottom_edge(&imported.edges);
        click(&mut app, &ctx, part, Pick::Edge(edge.0), false);
        let Some(Editor::Fixture(f)) = app.setup.editor.as_ref() else {
            panic!("not the fixed editor");
        };
        assert_eq!(f.edges_note.as_deref(), Some(OLD_FILE_NOTE));
        let study = app.doc.active_study().unwrap().clone();
        let command = f.command(app.doc.project(), &study).unwrap().unwrap();
        app.doc.apply(command).unwrap();
        assert!(matches!(
            &app.doc.project().fixture_cells[0].fixtures[0].target,
            Target::PartEdges { edges, .. } if *edges == vec![edge]
        ));
    }

    /// The twisted beam's STEP file also holds the 19 loft sections as loose lines (76
    /// curves that are not part of the solid). The editor offers only the solid's own 12
    /// edges, exactly the part's stored edges, so it never offers an edge a support
    /// cannot hold.
    #[test]
    fn loose_curves_of_the_cad_file_are_not_offered() {
        if !gmsh() {
            return;
        }
        let _idle = crate::testing::WaitForGmsh;
        let bytes = build_step(&Solid::twisted_bar(
            1200.0,
            110.0,
            32.0,
            std::f64::consts::FRAC_PI_2,
            18,
        ))
        .unwrap();
        let imported = import_cad("twisted.step", &bytes).unwrap();
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        let part = crate::import::add_part_with_edges(
            &mut app.doc,
            "twisted.step",
            bytes,
            imported.faces,
            imported.edges.clone(),
        )
        .unwrap();
        app.parts.insert_ready(
            app.doc.project(),
            part,
            std::sync::Arc::new(imported.display),
        );
        // The file really has loose curves: the Measure tool's list is longer.
        let all = simplesim_mesh::topology(&app.doc.project().parts[0]).unwrap();
        assert!(all.edges.len() > 12, "{}", all.edges.len());
        let ctx = egui::Context::default();
        assert!(crate::editors::handle_action(&mut app, Action::AddFixed));
        until_edges_shown(&mut app, &ctx);
        let offered: BTreeSet<u32> = app
            .view
            .measure
            .as_ref()
            .unwrap()
            .edges
            .iter()
            .map(|(id, _)| *id)
            .collect();
        let stored: BTreeSet<u32> = imported.edges.iter().map(|e| e.id.0).collect();
        assert_eq!(stored.len(), 12);
        assert_eq!(offered, stored);
    }

    #[test]
    fn a_set_movement_on_an_edge_and_a_roller_that_offers_no_edges() {
        if !gmsh() {
            return;
        }
        let _idle = crate::testing::WaitForGmsh;
        let (mut app, part, edges) = app_with_block();
        let ctx = egui::Context::default();
        assert!(crate::editors::handle_action(
            &mut app,
            Action::AddDisplacement
        ));
        until_edges_shown(&mut app, &ctx);
        let edge = bottom_edge(&edges);
        click(&mut app, &ctx, part, Pick::Edge(edge.0), false);
        let Some(Editor::FixtureKind(k)) = app.setup.editor.as_mut() else {
            panic!("not the displacement editor");
        };
        k.displacement.on[2] = true;
        k.displacement.text[2] = "0".into();
        let study = app.doc.active_study().unwrap().clone();
        let command = k.command(app.doc.project(), &study).unwrap().unwrap();
        app.doc.apply(command).unwrap();
        let fixture = &app.doc.project().fixture_cells[0].fixtures[0];
        assert_eq!(
            fixture.kind,
            FixtureKind::Displacement {
                x: None,
                y: None,
                z: Some(0.0),
                system: None
            }
        );
        assert!(matches!(&fixture.target, Target::PartEdges { edges: e, .. } if *e == vec![edge]));

        // A roller needs faces: the editor offers no edges and draws none.
        app.setup.editor = None;
        crate::measure::frame(&mut app, &ctx);
        assert!(crate::editors::handle_action(&mut app, Action::AddRoller));
        crate::measure::frame(&mut app, &ctx);
        crate::editors::frame(&mut app, &ctx);
        assert!(app.setup.editor.as_ref().unwrap().edge_picks().is_none());
        assert!(app.view.measure.is_none());
    }
}
