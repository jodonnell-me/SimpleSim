//! File format version 9 (issue #326): split lines, split points and adaptive meshing.
//! The geometry here is written by hand; `simplesim-mesh` tests the real CAD cuts.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::coords::CsDefinition;
use simplesim_core::design::{DesignParameter, DesignValues};
use simplesim_core::run::study_inputs_hash;
use simplesim_core::split::plan;
use simplesim_core::*;
use std::path::Path;

// ---------------------------------------------------------------- the frozen v8 file

fn sample_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v8_sample.ssim")
}

fn hash(p: &Project, name: &str) -> String {
    let id = p.studies.iter().find(|s| s.name == name).unwrap().id;
    study_inputs_hash(p, id).unwrap()
}

/// Fingerprints written down when the sample was made, by the version 8 code.
const STATIC_HASH: &str = "08345a6ec50f78395b7513a837b188c1662121dfbbf1695db6167ab9f7dcb636";
const FLAT_HASH: &str = "e5f5c31d371de5f0614b38b24cc984463a7522473048b9d0903a41f586531c73";

#[test]
fn format_v8_sample_opens_and_keeps_every_value() {
    let bytes = std::fs::read(sample_path()).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut raw: serde_json::Value =
        serde_json::from_reader(zip.by_name("project.json").unwrap()).unwrap();
    assert_eq!(raw["format_version"], 8);
    let p = file::open(&sample_path()).unwrap();
    assert_eq!(p.format_version, FORMAT_VERSION);
    // Written out again, only the version number differs: nothing was added or lost.
    raw["format_version"] = FORMAT_VERSION.into();
    assert_eq!(serde_json::to_value(&p).unwrap(), raw);
    // What the new parts of the format mean for an old file.
    assert!(p.parts.iter().all(|x| x.split_lines.is_empty()));
    assert!(p.parts.iter().all(|x| x.division.is_none()));
    assert!(p.sections.iter().all(|x| x.split_points.is_empty()));
    assert!(p.mesh_cells.iter().all(|c| c.settings.adaptive.is_none()));
    assert!(p.design_studies.iter().all(|d| d.adaptive_in_each_run));
    // Saved and opened again, it is the same.
    let back = file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap();
    assert_eq!(back, p);
}

#[test]
fn format_v8_study_fingerprints_do_not_change() {
    let p = file::open(&sample_path()).unwrap();
    assert_eq!(hash(&p, "Static"), STATIC_HASH);
    assert_eq!(hash(&p, "Flat"), FLAT_HASH);
    let ds = &p.design_studies[0];
    assert!(!simplesim_core::design_table::is_out_of_date(&p, ds));
}

// ---------------------------------------------------------------- a hand-made part

fn face(id: u32, area: f64, centroid: Vec3, normal: Vec3) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area,
        centroid,
        normal: Some(normal),
        axis: None,
        radius: None,
        fingerprint: format!("face {area} {centroid:?}"),
    }
}

fn edge(id: u32, a: Vec3, b: Vec3) -> PartEdge {
    PartEdge {
        id: PartEdgeId(id),
        kind: EdgeKind::Line,
        length: b.minus(a).length(),
        start: a,
        end: b,
        midpoint: Vec3::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0, (a.z + b.z) / 2.0),
        fingerprint: format!("edge {a:?} {b:?}"),
        circle: None,
    }
}

const UP_Z: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 1.0,
};

/// Part of a 10 × 10 × 10 block: face 1 (top) and face 2 (side y = 0), edge 1 (their
/// common edge) and edge 2 (an upright one).
fn block_faces() -> Vec<Face> {
    vec![
        face(1, 100.0, Vec3::new(5.0, 5.0, 10.0), UP_Z),
        face(
            2,
            100.0,
            Vec3::new(5.0, 0.0, 5.0),
            Vec3::new(0.0, -1.0, 0.0),
        ),
    ]
}

fn block_edges() -> Vec<PartEdge> {
    vec![
        edge(1, Vec3::new(0.0, 0.0, 10.0), Vec3::new(10.0, 0.0, 10.0)),
        edge(2, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 10.0)),
    ]
}

/// The top cut at x = `at`: pieces `ids` (left, right), with edge 1 cut in two and a new
/// edge along the cut.
fn cut_top(at: f64, ids: [u32; 2], edges: [u32; 3]) -> DividedPart {
    let mut faces = block_faces();
    faces.remove(0);
    faces.push(face(
        ids[0],
        10.0 * at,
        Vec3::new(at / 2.0, 5.0, 10.0),
        UP_Z,
    ));
    faces.push(face(
        ids[1],
        10.0 * (10.0 - at),
        Vec3::new((10.0 + at) / 2.0, 5.0, 10.0),
        UP_Z,
    ));
    let border = |w: f64| 2.0 * (10.0 + w);
    DividedPart {
        faces,
        edges: vec![
            block_edges().remove(1),
            edge(
                edges[0],
                Vec3::new(0.0, 0.0, 10.0),
                Vec3::new(at, 0.0, 10.0),
            ),
            edge(
                edges[1],
                Vec3::new(at, 0.0, 10.0),
                Vec3::new(10.0, 0.0, 10.0),
            ),
            edge(
                edges[2],
                Vec3::new(at, 0.0, 10.0),
                Vec3::new(at, 10.0, 10.0),
            ),
        ],
        whole_edges: Vec::new(),
        face_pieces: vec![FacePieces {
            face: FaceId(1),
            pieces: vec![
                FacePiece {
                    id: FaceId(ids[0]),
                    border: border(at),
                },
                FacePiece {
                    id: FaceId(ids[1]),
                    border: border(10.0 - at),
                },
            ],
        }],
        edge_pieces: vec![EdgePieces {
            edge: PartEdgeId(1),
            pieces: vec![PartEdgeId(edges[0]), PartEdgeId(edges[1])],
        }],
        face_overlaps: vec![(FaceId(1), FaceId(ids[0])), (FaceId(1), FaceId(ids[1]))],
        edge_overlaps: vec![
            (PartEdgeId(1), PartEdgeId(edges[0])),
            (PartEdgeId(1), PartEdgeId(edges[1])),
        ],
    }
}

/// The first cut: x = 4, pieces 3 and 4, edges 3, 4 and 5.
fn first_cut() -> DividedPart {
    cut_top(4.0, [3, 4], [3, 4, 5])
}

/// The cut moved to x = 6 after [`first_cut`]: pieces 5 and 6, edges 6, 7 and 8.
fn moved_cut() -> DividedPart {
    let mut d = cut_top(6.0, [5, 6], [6, 7, 8]);
    d.face_overlaps = vec![
        (FaceId(3), FaceId(5)),
        (FaceId(4), FaceId(5)),
        (FaceId(4), FaceId(6)),
    ];
    d.edge_overlaps = vec![
        (PartEdgeId(3), PartEdgeId(6)),
        (PartEdgeId(4), PartEdgeId(6)),
        (PartEdgeId(4), PartEdgeId(7)),
    ];
    d
}

/// Back to the whole block after [`first_cut`].
fn no_cut() -> DividedPart {
    DividedPart {
        faces: block_faces(),
        edges: block_edges(),
        whole_edges: Vec::new(),
        face_pieces: Vec::new(),
        edge_pieces: Vec::new(),
        face_overlaps: vec![(FaceId(3), FaceId(1)), (FaceId(4), FaceId(1))],
        edge_overlaps: vec![
            (PartEdgeId(3), PartEdgeId(1)),
            (PartEdgeId(4), PartEdgeId(1)),
        ],
    }
}

fn at_x(position: f64) -> SplitLineKind {
    SplitLineKind::Plane {
        faces: vec![FaceId(1)],
        plane: SplitPlane::Axis {
            axis: PartAxis::X,
            position,
        },
    }
}

struct World {
    s: Session,
    part: PartId,
    section: SectionId,
    solid: StudyId,
    flat: StudyId,
}

fn section_edge(id: u32, a: Vec3, b: Vec3) -> SectionEdge {
    SectionEdge {
        id: EdgeId(id),
        kind: EdgeKind::Line,
        length: b.minus(a).length(),
        start: a,
        end: b,
        midpoint: Vec3::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0, (a.z + b.z) / 2.0),
        fingerprint: format!("se {a:?} {b:?}"),
    }
}

/// The square 10 × 10 at z = 5, edges 1 to 4 round it.
fn square() -> Vec<SectionEdge> {
    let c = [
        Vec3::new(0.0, 0.0, 5.0),
        Vec3::new(10.0, 0.0, 5.0),
        Vec3::new(10.0, 10.0, 5.0),
        Vec3::new(0.0, 10.0, 5.0),
    ];
    (0..4)
        .map(|i| section_edge(i as u32 + 1, c[i], c[(i + 1) % 4]))
        .collect()
}

/// Edge 1 of the square cut at x = `at`, into edges `ids`.
fn cut_edge(at: f64, ids: [u32; 2]) -> DividedSection {
    let mut edges = square();
    let e = edges.remove(0);
    let m = Vec3::new(at, 0.0, 5.0);
    edges.push(section_edge(ids[0], e.start, m));
    edges.push(section_edge(ids[1], m, e.end));
    DividedSection {
        edges,
        edge_pieces: vec![SectionEdgePieces {
            edge: EdgeId(1),
            pieces: vec![EdgeId(ids[0]), EdgeId(ids[1])],
        }],
        edge_overlaps: vec![(EdgeId(1), EdgeId(ids[0])), (EdgeId(1), EdgeId(ids[1]))],
    }
}

fn point(percent: f64) -> SplitPointPlace {
    SplitPointPlace {
        edge: EdgeId(1),
        from: EdgeEnd::Start,
        at: SplitAt::Percent { percent },
    }
}

fn step(text: &str) -> StepFile {
    StepFile::new("block.step", text.as_bytes().to_vec())
}

fn world() -> World {
    let mut s = Session::new(Project::new("Splits"));
    let part = PartId(
        s.apply(Command::AddPart {
            name: "Block".into(),
            step: step("one"),
            faces: block_faces(),
            edges: block_edges(),
        })
        .unwrap()
        .created[0],
    );
    let section = SectionId(
        s.apply(Command::AddSection {
            name: "Cut".into(),
            part,
            source: SectionSource::Plane {
                origin: Vec3::new(0.0, 0.0, 5.0),
                normal: UP_Z,
            },
            axes: InPlaneAxes {
                u: Vec3::new(1.0, 0.0, 0.0),
                v: Vec3::new(0.0, 1.0, 0.0),
            },
            axis: None,
            edges: square(),
        })
        .unwrap()
        .created[0],
    );
    let mut study = |name: &str, dimension, section| {
        StudyId(
            s.apply(Command::NewStudy {
                name: name.into(),
                dimension,
                part: Some(part),
                section,
            })
            .unwrap()
            .created[0],
        )
    };
    let solid = study("Solid", Dimension::Solid3d, None);
    let flat = study(
        "Flat",
        Dimension::PlaneStress { thickness: 2.0 },
        Some(section),
    );
    World {
        s,
        part,
        section,
        solid,
        flat,
    }
}

impl World {
    fn p(&self) -> &Project {
        self.s.project()
    }

    fn part(&self) -> &Part {
        self.p().part(self.part).unwrap()
    }

    fn sec(&self) -> &Section {
        self.p().section(self.section).unwrap()
    }

    fn on(&self, faces: &[u32]) -> Target {
        Target::Faces {
            part: self.part,
            faces: faces.iter().map(|f| FaceId(*f)).collect(),
        }
    }

    fn pressure(&mut self, name: &str, target: Target) {
        let study = match target {
            Target::Edges { .. } | Target::EdgeGroup { .. } => self.flat,
            _ => self.solid,
        };
        self.s
            .apply(Command::AddLoad {
                study,
                name: name.into(),
                target,
                kind: LoadKind::Pressure { value: 1.0.into() },
            })
            .unwrap();
    }

    fn fix(&mut self, name: &str, target: Target) {
        let study = match target {
            Target::Edges { .. } | Target::EdgeGroup { .. } => self.flat,
            _ => self.solid,
        };
        self.s
            .apply(Command::AddFixture {
                study,
                name: name.into(),
                target,
                kind: FixtureKind::Fixed,
            })
            .unwrap();
    }

    fn load(&self, name: &str) -> &Load {
        let mut all = self.p().load_cells.iter().flat_map(|c| &c.loads);
        all.find(|l| l.name == name).unwrap()
    }

    fn fixture(&self, name: &str) -> &Fixture {
        let mut all = self.p().fixture_cells.iter().flat_map(|c| &c.fixtures);
        all.find(|l| l.name == name).unwrap()
    }

    fn faces_of(&self, load: &str) -> Vec<u32> {
        match &self.load(load).target {
            Target::Faces { faces, .. } => faces.iter().map(|f| f.0).collect(),
            other => panic!("{other:?}"),
        }
    }

    fn split(&mut self) -> SplitId {
        let out = self
            .s
            .apply(Command::AddSplitLine {
                part: self.part,
                name: "Cut line".into(),
                kind: at_x(4.0),
                divided: first_cut(),
            })
            .unwrap();
        assert_eq!(out.description, "Add split line 'Cut line'");
        SplitId(out.created[0])
    }

    fn split_edge(&mut self) -> SplitId {
        let out = self
            .s
            .apply(Command::AddSplitPoint {
                section: self.section,
                name: "Mark".into(),
                place: point(40.0),
                divided: cut_edge(4.0, [5, 6]),
            })
            .unwrap();
        SplitId(out.created[0])
    }

    fn refused(&mut self, c: Command) -> String {
        let before = self.p().clone();
        let steps = self.s.undo_len();
        let e = self.s.apply(c).unwrap_err().to_string();
        assert_eq!(self.p(), &before, "a refused command changes nothing");
        assert_eq!(self.s.undo_len(), steps);
        e
    }

    /// Undo and redo give exactly the projects before and after the last command, in one
    /// step; the project also survives being saved.
    fn undo_redo(&mut self, before: &Project) {
        let after = self.p().clone();
        self.s.undo().unwrap();
        assert_eq!(self.p(), before, "undo");
        self.s.redo().unwrap();
        assert_eq!(self.p(), &after, "redo");
        let back = file::from_bytes(&file::to_bytes(&after).unwrap()).unwrap();
        assert_eq!(back, after, "saved and opened");
    }

    fn done(&mut self) {
        // Pretend both studies were run.
        let mut p = self.p().clone();
        for s in &mut p.studies {
            s.status = StudyStatus::UpToDate;
        }
        self.s = Session::new(p);
    }

    fn needs_run(&self, id: StudyId) -> bool {
        self.p().study(id).unwrap().status == StudyStatus::NeedsReRun
    }

    fn warnings(&self) -> Vec<String> {
        self.p().warnings().into_iter().map(|w| w.message).collect()
    }
}

// ---------------------------------------------------------------- split lines

#[test]
fn a_split_keeps_items_on_all_the_pieces_and_undo_restores_them() {
    let mut w = world();
    w.pressure("Top", w.on(&[1]));
    w.pressure("Both", w.on(&[2, 1]));
    w.fix(
        "Line",
        Target::PartEdges {
            part: w.part,
            edges: vec![PartEdgeId(1), PartEdgeId(2)],
        },
    );
    w.s.apply(Command::AddFaceGroup {
        name: "Group".into(),
        part: w.part,
        faces: vec![FaceId(1)],
    })
    .unwrap();
    w.s.apply(Command::SetMeshSettings {
        study: w.solid,
        settings: MeshSettings {
            controls: vec![MeshControl {
                region: MeshRegion::Target { target: w.on(&[1]) },
                size: 1.0,
                growth: 1.3,
            }],
            ..MeshSettings::default()
        },
    })
    .unwrap();
    w.done();
    let before = w.p().clone();
    let id = w.split();
    assert_eq!(w.p().name_of(id.0), Some("Cut line"));
    assert_eq!(w.faces_of("Top"), [3, 4]);
    assert_eq!(w.faces_of("Both"), [2, 3, 4]);
    assert_eq!(w.p().face_groups[0].faces, [FaceId(3), FaceId(4)]);
    let Target::PartEdges { edges, .. } = &w.fixture("Line").target else {
        panic!()
    };
    assert_eq!(edges, &[PartEdgeId(3), PartEdgeId(4), PartEdgeId(2)]);
    let control = &w.p().mesh_cells[0].settings.controls[0].region;
    assert_eq!(
        control,
        &MeshRegion::Target {
            target: w.on(&[3, 4])
        }
    );
    // The part knows both views.
    let part = w.part();
    assert_eq!(part.whole_faces(), block_faces());
    assert_eq!(part.whole_edges(), block_edges());
    assert_eq!(part.pieces_of(FaceId(1)), Some(vec![FaceId(3), FaceId(4)]));
    assert_eq!(part.pieces_of(FaceId(2)), None);
    assert_eq!(part.whole_face_of(FaceId(4)), Some(FaceId(1)));
    assert_eq!(part.whole_face_of(FaceId(2)), Some(FaceId(2)));
    assert_eq!(part.whole_face_of(FaceId(9)), None);
    assert_eq!(part.whole_edge_of(PartEdgeId(4)), Some(PartEdgeId(1)));
    assert_eq!(part.whole_edge_of(PartEdgeId(5)), None, "made by the split");
    assert!(part.find_face(FaceId(1)).is_some());
    // Only the study of the 3D part is out of date: the 2D shape has no pieces of it.
    assert!(w.needs_run(w.solid) && !w.needs_run(w.flat));
    assert!(w.warnings().is_empty());
    w.undo_redo(&before);
}

#[test]
fn deleting_a_split_gives_the_whole_face_back_or_needs_faces() {
    let mut w = world();
    let id = w.split();
    w.pressure("All", w.on(&[3, 4]));
    w.pressure("Left", w.on(&[3]));
    w.pressure("Side and right", w.on(&[2, 4]));
    w.pressure("Side", w.on(&[2]));
    let fixed = |edges: &[u32]| Target::PartEdges {
        part: w.part,
        edges: edges.iter().map(|e| PartEdgeId(*e)).collect(),
    };
    let (seam, half, whole) = (fixed(&[5]), fixed(&[3]), fixed(&[4, 3]));
    w.fix("Seam", seam);
    w.fix("Half", half);
    w.fix("Whole", whole);
    let before = w.p().clone();
    let delete = Command::DeleteSplitLine {
        id,
        divided: no_cut(),
    };
    let lines = plan(w.p(), &delete).unwrap().lines;
    assert_eq!(w.p(), &before, "a plan changes nothing");
    let who: Vec<&str> = lines
        .iter()
        .map(|l| l.split('\'').nth(1).unwrap())
        .collect();
    assert_eq!(who, ["Left", "Side and right", "Seam", "Half"], "{lines:?}");
    assert!(lines[0].contains("needs faces") && lines[2].contains("needs edges"));
    let general = plan(w.p(), &Command::Delete { id: id.0 }).unwrap();
    assert_eq!(general.lines, lines, "the general delete says the same");

    let out = w.s.apply(delete).unwrap();
    assert_eq!(out.description, "Delete split line 'Cut line'");
    assert_eq!(w.faces_of("All"), [1]);
    assert_eq!(w.faces_of("Left"), [0u32; 0]);
    assert_eq!(w.faces_of("Side and right"), [0u32; 0]);
    assert_eq!(w.faces_of("Side"), [2]);
    let warnings = w.warnings();
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    let part = w.part();
    assert!(part.division.is_none() && part.split_lines.is_empty());
    assert_eq!(part.faces.as_slice(), block_faces());
    let after = w.p().clone();
    w.undo_redo(&before);

    // `Delete` does exactly the same for the last split.
    w.s.undo().unwrap();
    w.s.apply(Command::Delete { id: id.0 }).unwrap();
    assert_eq!(w.p(), &after);
    w.undo_redo(&before);
}

#[test]
fn moving_a_split_follows_the_same_rule() {
    let mut w = world();
    let id = w.split();
    w.pressure("All", w.on(&[4, 3]));
    w.pressure("Left", w.on(&[3]));
    let before = w.p().clone();
    let change = Command::UpdateSplitLine {
        id,
        kind: at_x(6.0),
        divided: moved_cut(),
    };
    let lines = plan(w.p(), &change).unwrap().lines;
    assert_eq!(lines.len(), 1);
    assert!(lines[0].starts_with("Load 'Left'"), "{lines:?}");
    w.s.apply(change).unwrap();
    assert_eq!(w.faces_of("All"), [5, 6]);
    assert_eq!(w.faces_of("Left"), [0u32; 0]);
    assert_eq!(w.part().split_line(id).unwrap().kind, at_x(6.0));
    w.undo_redo(&before);
    // Rename is one undo step too, and does not need a new run.
    w.done();
    let before = w.p().clone();
    w.s.apply(Command::Rename {
        id: id.0,
        name: "Pad edge".into(),
    })
    .unwrap();
    assert_eq!(w.p().name_of(id.0), Some("Pad edge"));
    assert!(!w.needs_run(w.solid));
    w.undo_redo(&before);
}

#[test]
fn a_whole_face_may_be_named_and_means_all_its_pieces() {
    let mut w = world();
    w.split();
    w.pressure("Whole", w.on(&[1, 2]));
    assert_eq!(w.faces_of("Whole"), [3, 4, 2]);
    // A 2D shape on a piece is cut on the whole face.
    let id = SectionId(
        w.s.apply(Command::AddSection {
            name: "On top".into(),
            part: w.part,
            source: SectionSource::FlatFace { face: FaceId(4) },
            axes: InPlaneAxes {
                u: Vec3::new(1.0, 0.0, 0.0),
                v: Vec3::new(0.0, 1.0, 0.0),
            },
            axis: None,
            edges: Vec::new(),
        })
        .unwrap()
        .created[0],
    );
    assert_eq!(
        w.p().section(id).unwrap().source,
        SectionSource::FlatFace { face: FaceId(1) }
    );
    // A split named on a piece is a split of the whole face.
    let kind = SplitLineKind::Circle {
        face: FaceId(3),
        centre: Vec3::new(2.0, 5.0, 10.0),
        diameter: 1.0,
    };
    let on = kind.on_whole_faces(w.part());
    assert_eq!(on.faces(), [FaceId(1)]);
}

#[test]
fn a_coordinate_system_and_a_material_direction_keep_their_axes() {
    let mut w = world();
    let id = w.split();
    let system = |w: &mut World, name: &str, face: u32, edge: u32| {
        let definition = CsDefinition::FaceEdge {
            part: w.part,
            face: FaceId(face),
            edge: PartEdgeId(edge),
        };
        CsId(
            w.s.apply(Command::AddCoordinateSystem {
                name: name.into(),
                definition,
            })
            .unwrap()
            .created[0],
        )
    };
    let piece = system(&mut w, "Piece", 3, 3);
    let seam = system(&mut w, "Seam", 4, 5);
    let cell = w.p().study(w.solid).unwrap().material_cell;
    w.s.apply(Command::SetMaterialOrientation {
        cell,
        orientation: OrientationSource::Face {
            part: w.part,
            face: Some(FaceId(4)),
            normal_is: NormalIs::Direction3,
            other: PartAxis::X,
        },
    })
    .unwrap();
    let frame = |w: &World, id| w.p().coordinate_system(id).unwrap().clone();
    let (piece_before, seam_before) = (frame(&w, piece), frame(&w, seam));
    let delete = Command::Delete { id: id.0 };
    let lines = plan(w.p(), &delete).unwrap().lines;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("Coordinate system 'Seam'"));
    let before = w.p().clone();
    w.s.apply(delete).unwrap();
    // The piece's edge starts where the whole edge does: the same axes from the whole.
    let c = frame(&w, piece);
    assert_eq!(c.frame, piece_before.frame);
    assert_eq!(
        c.definition,
        CsDefinition::FaceEdge {
            part: w.part,
            face: FaceId(1),
            edge: PartEdgeId(1)
        }
    );
    let c = frame(&w, seam);
    assert_eq!(c.frame, seam_before.frame);
    assert!(matches!(c.definition, CsDefinition::ThreePoints { .. }));
    let o = &w.p().material_cell(cell).unwrap().orientation;
    assert!(matches!(
        o.source,
        OrientationSource::Face {
            face: Some(FaceId(1)),
            ..
        }
    ));
    w.undo_redo(&before);
}

#[test]
fn wrong_split_values_are_refused_in_plain_english() {
    let mut w = world();
    let mut add = |kind: SplitLineKind| {
        let c = Command::AddSplitLine {
            part: w.part,
            name: "S".into(),
            kind,
            divided: first_cut(),
        };
        w.refused(c)
    };
    let circle = |diameter, face| SplitLineKind::Circle {
        face: FaceId(face),
        centre: Vec3::new(5.0, 5.0, 10.0),
        diameter,
    };
    assert_eq!(
        add(circle(0.0, 1)),
        "Split line 'S': the diameter of the circle must be above zero."
    );
    assert!(add(circle(f64::NAN, 1)).contains("above zero"));
    assert!(add(circle(2.0, 8)).contains("face 8 is not on part 'Block'"));
    let p0 = Vec3::new(1.0, 1.0, 10.0);
    let line = SplitLineKind::Line {
        face: FaceId(1),
        from: p0,
        to: p0,
    };
    assert!(add(line).contains("must be different"));
    let offset = |distance, edge| SplitLineKind::Offset {
        face: FaceId(1),
        edge: PartEdgeId(edge),
        distance,
    };
    assert!(add(offset(-1.0, 1)).contains("distance from the edge must be above zero"));
    assert!(add(offset(1.0, 77)).contains("edge 77 is not on part"));
    let plane = |faces: Vec<FaceId>, plane| SplitLineKind::Plane { faces, plane };
    let axis = |position| SplitPlane::Axis {
        axis: PartAxis::X,
        position,
    };
    assert!(add(plane(vec![], axis(1.0))).contains("at least one face"));
    assert!(add(plane(vec![FaceId(1)], axis(f64::INFINITY))).contains("must be a number"));
    let far = SplitPlane::Parallel {
        to: FaceId(50),
        distance: 1.0,
    };
    assert!(add(plane(vec![FaceId(1)], far)).contains("face 50"));
}

#[test]
fn pieces_that_do_not_fit_the_part_are_refused() {
    let mut w = world();
    let mut add = |f: &dyn Fn(&mut DividedPart)| {
        let mut divided = first_cut();
        f(&mut divided);
        let c = Command::AddSplitLine {
            part: w.part,
            name: "S".into(),
            kind: at_x(4.0),
            divided,
        };
        w.refused(c)
    };
    // Areas that do not add up.
    assert!(add(&|d| d.faces[1].area = 41.0).contains("do not add up"));
    // A face that is not split changed.
    assert!(add(&|d| d.faces[0].area = 99.0).contains("not split has changed"));
    // A piece with the number of the whole face.
    let e = add(&|d| {
        d.faces[1].id = FaceId(1);
        d.face_pieces[0].pieces[0].id = FaceId(1);
    });
    assert!(e.contains("number of another face"), "{e}");
    // Where a piece came from is missing.
    let e = add(&|d| {
        d.face_overlaps.pop();
    });
    assert!(e.contains("not known where a piece came from"), "{e}");
    // Edges: lengths, and an edge that is not cut changed.
    assert!(add(&|d| d.edges[1].length = 4.5).contains("edge pieces do not add up"));
    assert!(add(&|d| d.edges[0].length = 11.0).contains("not cut has changed"));
    // No pieces at all: the split divides nothing.
    let e = add(&|d| {
        *d = DividedPart {
            face_overlaps: Vec::new(),
            edge_overlaps: Vec::new(),
            ..no_cut()
        }
    });
    assert!(e.contains("pieces of its faces are missing"), "{e}");
    // A name is needed.
    let e = w.refused(Command::AddSplitLine {
        part: w.part,
        name: " ".into(),
        kind: at_x(4.0),
        divided: first_cut(),
    });
    assert_eq!(e, "Give the split a name.");
}

#[test]
fn a_part_from_an_old_file_learns_its_edges_with_its_first_split() {
    let mut w = world();
    let mut p = w.p().clone();
    p.parts[0].edges = Default::default();
    w.s = Session::new(p);
    let before = w.p().clone();
    let mut divided = first_cut();
    divided.whole_edges = block_edges();
    w.s.apply(Command::AddSplitLine {
        part: w.part,
        name: "S".into(),
        kind: at_x(4.0),
        divided,
    })
    .unwrap();
    assert_eq!(w.part().whole_edges(), block_edges());
    w.undo_redo(&before);
}

// ---------------------------------------------------------------- split points (2D)

#[test]
fn a_split_point_keeps_items_and_goes_back() {
    let mut w = world();
    let on = |edges: &[u32]| Target::Edges {
        section: w.section,
        edges: edges.iter().map(|e| EdgeId(*e)).collect(),
    };
    let (first, both, half) = (on(&[1]), on(&[3, 1]), on(&[5]));
    w.pressure("First", first);
    w.fix("Both", both);
    w.s.apply(Command::AddEdgeGroup {
        name: "G".into(),
        section: w.section,
        edges: vec![EdgeId(1)],
    })
    .unwrap();
    w.done();
    let before = w.p().clone();
    let id = w.split_edge();
    let edges_of = |t: &Target| match t {
        Target::Edges { edges, .. } => edges.iter().map(|e| e.0).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(edges_of(&w.load("First").target), [5, 6]);
    assert_eq!(edges_of(&w.fixture("Both").target), [3, 5, 6]);
    assert_eq!(w.p().edge_groups[0].edges, [EdgeId(5), EdgeId(6)]);
    assert!(w.needs_run(w.flat) && !w.needs_run(w.solid));
    assert_eq!(w.sec().whole_edges(), square());
    assert_eq!(w.sec().whole_edge_of(EdgeId(6)), Some(EdgeId(1)));
    w.undo_redo(&before);

    // Moved: an item on one half needs edges.
    w.pressure("Half", half);
    let before = w.p().clone();
    let mut divided = cut_edge(7.0, [7, 8]);
    divided.edge_overlaps = vec![
        (EdgeId(5), EdgeId(7)),
        (EdgeId(6), EdgeId(7)),
        (EdgeId(6), EdgeId(8)),
    ];
    let change = Command::UpdateSplitPoint {
        id,
        place: SplitPointPlace {
            edge: EdgeId(1),
            from: EdgeEnd::End,
            at: SplitAt::Distance { distance: 3.0 },
        },
        divided,
    };
    assert_eq!(plan(w.p(), &change).unwrap().lines.len(), 1);
    w.s.apply(change).unwrap();
    assert_eq!(edges_of(&w.load("First").target), [7, 8]);
    assert_eq!(edges_of(&w.load("Half").target), [0u32; 0]);
    assert!(w.warnings()[0].contains("Load 'Half' needs edges"));
    w.undo_redo(&before);

    // Deleted: back to the whole edge.
    let before = w.p().clone();
    let divided = DividedSection {
        edges: square(),
        edge_pieces: Vec::new(),
        edge_overlaps: vec![(EdgeId(7), EdgeId(1)), (EdgeId(8), EdgeId(1))],
    };
    let out =
        w.s.apply(Command::DeleteSplitPoint { id, divided })
            .unwrap();
    assert_eq!(out.description, "Delete split point 'Mark'");
    assert_eq!(edges_of(&w.load("First").target), [1]);
    assert!(w.sec().division.is_none());
    let after = w.p().clone();
    w.undo_redo(&before);
    w.s.undo().unwrap();
    w.s.apply(Command::Delete { id: id.0 }).unwrap();
    assert_eq!(w.p(), &after);
}

#[test]
fn wrong_split_points_are_refused_in_plain_english() {
    let mut w = world();
    let mut add = |at: SplitAt, edge: u32| {
        let c = Command::AddSplitPoint {
            section: w.section,
            name: "P".into(),
            place: SplitPointPlace {
                edge: EdgeId(edge),
                from: EdgeEnd::Start,
                at,
            },
            divided: cut_edge(4.0, [5, 6]),
        };
        w.refused(c)
    };
    let distance = |distance| SplitAt::Distance { distance };
    let percent = |percent| SplitAt::Percent { percent };
    assert_eq!(
        add(distance(0.0), 1),
        "Split point 'P': the distance along the edge must be above zero."
    );
    assert!(add(distance(10.0), 1).contains("less than the length of the edge"));
    assert!(add(percent(0.0), 1).contains("above 0 and below 100"));
    assert!(add(percent(100.0), 1).contains("above 0 and below 100"));
    assert!(add(percent(50.0), 9).contains("edge 9 is not on section 'Cut'"));
}

#[test]
fn a_changed_section_keeps_its_split_points_or_is_refused() {
    let mut w = world();
    w.split_edge();
    let target = Target::Edges {
        section: w.section,
        edges: vec![EdgeId(6)],
    };
    w.pressure("Half", target);
    let update = |w: &World, edges: Vec<SectionEdge>| Command::UpdateSection {
        id: w.section,
        source: w.sec().source.clone(),
        axes: w.sec().axes,
        axis: None,
        edges,
    };
    // The same shape, whole, as the CAD library gives it: nothing changes.
    let shape = w.sec().clone();
    let c = update(&w, square());
    w.s.apply(c).unwrap();
    assert_eq!(w.sec(), &shape);
    // Renumbered, and with another edge changed: the point and its pieces follow.
    let mut other = square();
    other[2] = section_edge(3, Vec3::new(10.0, 12.0, 5.0), Vec3::new(0.0, 12.0, 5.0));
    for e in &mut other {
        e.id = EdgeId(e.id.0 + 10);
    }
    let before = w.p().clone();
    let c = update(&w, other.clone());
    w.s.apply(c).unwrap();
    assert_eq!(w.sec().split_points[0].place.edge, EdgeId(11));
    let pieces = w.sec().pieces_of(EdgeId(11)).unwrap();
    let Target::Edges { edges, .. } = &w.load("Half").target else {
        panic!()
    };
    assert_eq!(edges, &[pieces[1]]);
    assert_eq!(w.sec().edge(pieces[1]).unwrap().length, 6.0);
    w.undo_redo(&before);
    // The split edge is gone, or the edges are not known: refused, naming the split.
    other.remove(0);
    let c = update(&w, other);
    assert!(w.refused(c).contains("Split point 'Mark'"));
    let c = update(&w, Vec::new());
    assert!(w.refused(c).contains("has split points"));
}

// ---------------------------------------------------------------- a new CAD file

#[test]
fn a_changed_cad_file_removes_the_splits_in_one_undo_step() {
    let mut w = world();
    w.split();
    w.split_edge();
    w.pressure("All", w.on(&[3, 4]));
    w.pressure("Left", w.on(&[3]));
    let half = Target::Edges {
        section: w.section,
        edges: vec![EdgeId(5)],
    };
    w.pressure("Half", half);
    let before = w.p().clone();
    let steps = w.s.undo_len();
    let replace = |w: &World, text: &str| Command::ReplacePartGeometry {
        part: w.part,
        step: step(text),
        faces: block_faces(),
        edges: block_edges(),
        sections: Vec::new(),
    };
    let plan = |w: &World, text: &str| {
        reimport::plan(
            w.p(),
            w.part,
            &step(text),
            &block_faces(),
            &block_edges(),
            &[],
        )
        .unwrap()
    };

    // The identical file changes nothing.
    let same = plan(&w, "one");
    assert!(same.nothing_lost(), "{:?}", same.lines());
    let c = replace(&w, "one");
    w.s.apply(c).unwrap();
    assert_eq!(w.p(), &before);
    w.s.undo().unwrap();

    // A changed file: the report says what happens, and then it does.
    let report = plan(&w, "two");
    assert!(!report.nothing_lost());
    assert_eq!(report.splits_removed, ["Cut line", "Mark"]);
    let lines = report.lines().join("\n");
    assert!(
        lines.contains("the splits 'Cut line', 'Mark' will be removed"),
        "{lines}"
    );
    assert!(lines.contains("Load 'Left'") && lines.contains("needs faces"));
    assert!(lines.contains("Load 'Half'") && lines.contains("needs edges"));
    assert!(!lines.contains("Load 'All'"), "{lines}");
    let c = replace(&w, "two");
    w.s.apply(c).unwrap();
    assert_eq!(w.s.undo_len(), steps + 1);
    assert!(w.part().split_lines.is_empty() && w.part().division.is_none());
    assert!(w.sec().split_points.is_empty() && w.sec().division.is_none());
    assert_eq!(w.faces_of("All"), [1]);
    assert_eq!(w.faces_of("Left"), [0u32; 0]);
    assert_eq!(w.warnings().len(), 2, "{:?}", w.warnings());
    w.undo_redo(&before);
}

// ---------------------------------------------------------------- fingerprints

#[test]
fn splits_and_adaptive_settings_change_the_fingerprint_of_the_right_study() {
    let mut w = world();
    let (solid, flat) = (hash(w.p(), "Solid"), hash(w.p(), "Flat"));
    let line = w.split();
    let split = hash(w.p(), "Solid");
    assert_ne!(split, solid);
    assert_eq!(hash(w.p(), "Flat"), flat, "a 2D shape has no 3D pieces");
    w.s.apply(Command::UpdateSplitLine {
        id: line,
        kind: at_x(6.0),
        divided: moved_cut(),
    })
    .unwrap();
    assert_ne!(hash(w.p(), "Solid"), split);
    w.s.undo().unwrap();
    let mark = w.split_edge();
    let marked = hash(w.p(), "Flat");
    assert_ne!(marked, flat);
    for (id, name) in [(line, "x"), (mark, "y")] {
        w.s.apply(Command::Rename {
            id: id.0,
            name: name.into(),
        })
        .unwrap();
    }
    assert_eq!(hash(w.p(), "Solid"), split, "names do not count");
    assert_eq!(hash(w.p(), "Flat"), marked);
    // Without splits everything is as before.
    for id in [line, mark] {
        w.s.apply(Command::Delete { id: id.0 }).unwrap();
    }
    assert_eq!(hash(w.p(), "Solid"), solid);
    assert_eq!(hash(w.p(), "Flat"), flat);

    let set = |adaptive| Command::SetAdaptiveMeshing {
        study: w.solid,
        adaptive,
    };
    let (on, finer, off) = (
        set(Some(AdaptiveSettings::default())),
        set(Some(AdaptiveSettings {
            target_percent: 3.0,
            ..AdaptiveSettings::default()
        })),
        set(None),
    );
    w.s.apply(on).unwrap();
    let a = hash(w.p(), "Solid");
    w.s.apply(finer).unwrap();
    assert_ne!(hash(w.p(), "Solid"), a);
    w.s.apply(off).unwrap();
    let last = hash(w.p(), "Solid");
    assert!(last != a && last != solid, "the elements stay high quality");
}

// ---------------------------------------------------------------- adaptive meshing

fn mesh_of(p: &Project, study: StudyId) -> &MeshSettings {
    let cell = p.study(study).unwrap().mesh_cell;
    &p.mesh_cell(cell).unwrap().settings
}

#[test]
fn turning_adaptive_meshing_on_also_sets_high_quality_elements() {
    let mut w = world();
    w.done();
    let before = w.p().clone();
    assert_eq!(mesh_of(w.p(), w.solid).element, ElementOrder::Linear);
    let set = |adaptive| Command::SetAdaptiveMeshing {
        study: w.solid,
        adaptive,
    };
    let limits = AdaptiveSettings::default();
    assert_eq!(limits.target_percent, 5.0);
    assert_eq!(limits.max_passes, 5);
    assert_eq!(limits.max_nodes, 300_000);
    let (on, change, off) = (
        set(Some(limits)),
        set(Some(AdaptiveSettings {
            max_passes: 3,
            ..limits
        })),
        set(None),
    );
    w.s.apply(on).unwrap();
    let m = mesh_of(w.p(), w.solid);
    assert_eq!(m.element, ElementOrder::Quadratic);
    assert_eq!(m.adaptive, Some(limits));
    assert!(w.needs_run(w.solid) && !w.needs_run(w.flat));
    w.undo_redo(&before);
    // Draft can be chosen afterwards, and a change of the limits keeps it.
    let mut settings = mesh_of(w.p(), w.solid).clone();
    settings.element = ElementOrder::Linear;
    w.s.apply(Command::SetMeshSettings {
        study: w.solid,
        settings,
    })
    .unwrap();
    let before = w.p().clone();
    w.s.apply(change).unwrap();
    let m = mesh_of(w.p(), w.solid);
    assert_eq!(m.element, ElementOrder::Linear);
    assert_eq!(m.adaptive.unwrap().max_passes, 3);
    w.undo_redo(&before);
    let before = w.p().clone();
    w.s.apply(off).unwrap();
    assert_eq!(mesh_of(w.p(), w.solid).adaptive, None);
    w.undo_redo(&before);
}

#[test]
fn adaptive_limits_out_of_range_are_refused() {
    let mut w = world();
    let ok = AdaptiveSettings::default();
    let mut set = |a: AdaptiveSettings| {
        let c = Command::SetAdaptiveMeshing {
            study: w.solid,
            adaptive: Some(a),
        };
        w.refused(c)
    };
    for target_percent in [0.0, -1.0, 50.1, f64::NAN] {
        let e = set(AdaptiveSettings {
            target_percent,
            ..ok
        });
        assert!(e.contains("target error"), "{e}");
    }
    for max_passes in [0, 21] {
        let e = set(AdaptiveSettings { max_passes, ..ok });
        assert!(e.contains("from 1 to 20"), "{e}");
    }
    for max_nodes in [999, 10_000_001] {
        let e = set(AdaptiveSettings { max_nodes, ..ok });
        assert!(e.contains("from 1000 to 10000000"), "{e}");
    }
}

#[test]
fn a_design_study_can_turn_adaptive_meshing_off_in_its_runs() {
    let mut w = world();
    let set_up = |w: &World| (w.solid, DesignParameter::MeshSize);
    let values = DesignValues::List {
        values: vec![2.0, 1.0],
    };
    let (study, parameter) = set_up(&w);
    let id = DesignStudyId(
        w.s.apply(Command::AddDesignStudy {
            name: "Sweep".into(),
            study,
            parameter: parameter.clone(),
            values: values.clone(),
        })
        .unwrap()
        .created[0],
    );
    let get = |w: &World| w.p().design_study(id).unwrap().clone();
    assert!(get(&w).adaptive_in_each_run, "on at the start");
    let record = |w: &mut World| {
        let mut row = get(w).table[0].clone();
        row.state = design::RowState::Done;
        w.s.apply(Command::RecordDesignRow { id, index: 0, row })
            .unwrap();
    };
    let set = |on| Command::SetDesignStudyAdaptive { id, on };
    // A study without adaptive meshing: the table keeps its rows.
    record(&mut w);
    let before = w.p().clone();
    w.s.apply(set(false)).unwrap();
    assert!(!get(&w).adaptive_in_each_run);
    assert_eq!(get(&w).table[0].state, design::RowState::Done);
    w.undo_redo(&before);
    // With it, the numbers belong to the other setting.
    w.s.apply(Command::SetAdaptiveMeshing {
        study,
        adaptive: Some(AdaptiveSettings::default()),
    })
    .unwrap();
    let mut run = w.p().clone();
    design::apply(&mut run, &get(&w), &get(&w).table[0].value).unwrap();
    assert_eq!(mesh_of(&run, study).adaptive, None, "off in the runs");
    assert_eq!(mesh_of(&run, study).element, ElementOrder::Quadratic);
    let before = w.p().clone();
    w.s.apply(set(true)).unwrap();
    assert_eq!(get(&w).table[0].state, design::RowState::NotRun);
    w.undo_redo(&before);
    let mut run = w.p().clone();
    design::apply(&mut run, &get(&w), &get(&w).table[0].value).unwrap();
    assert!(mesh_of(&run, study).adaptive.is_some());
    // A new set-up keeps the switch.
    w.s.apply(set(false)).unwrap();
    w.s.apply(Command::UpdateDesignStudy {
        id,
        study,
        parameter,
        values,
    })
    .unwrap();
    assert!(!get(&w).adaptive_in_each_run);
}

/// The mark on a row with an unreliable stress is saved, and is left out while not set.
#[test]
fn an_unreliable_design_row_is_saved_and_an_unmarked_one_reads_as_reliable() {
    let mut row = design::DesignRow::not_run(design::DesignValue::Number { value: 2.0 });
    row.state = design::RowState::Done;
    let text = serde_json::to_string(&row).unwrap();
    assert!(!text.contains("stress_unreliable"), "{text}");
    assert_eq!(
        serde_json::from_str::<design::DesignRow>(&text).unwrap(),
        row
    );
    let mut w = world();
    let id = DesignStudyId(
        w.s.apply(Command::AddDesignStudy {
            name: "Sweep".into(),
            study: w.solid,
            parameter: DesignParameter::MeshSize,
            values: DesignValues::List { values: vec![2.0] },
        })
        .unwrap()
        .created[0],
    );
    row.stress_unreliable = true;
    w.s.apply(Command::RecordDesignRow { id, index: 0, row })
        .unwrap();
    let back = file::from_bytes(&file::to_bytes(w.p()).unwrap()).unwrap();
    assert!(back.design_study(id).unwrap().table[0].stress_unreliable);
}

#[test]
fn split_commands_can_be_written_as_json_and_read_back() {
    let w = world();
    let c = Command::AddSplitLine {
        part: w.part,
        name: "S".into(),
        kind: at_x(4.0),
        divided: first_cut(),
    };
    let text = serde_json::to_string(&c).unwrap();
    assert!(
        text.starts_with("{\"command\":\"add_split_line\""),
        "{text}"
    );
    assert_eq!(serde_json::from_str::<Command>(&text).unwrap(), c);
}
