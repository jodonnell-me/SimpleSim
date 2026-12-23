//! CAD files with several solid bodies, moved parts and changed files (issue #338).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;

use simplesim_core::coords::CsDefinition;
use simplesim_core::run::RunControl;
use simplesim_core::*;
use simplesim_mesh::split::import_part;
use simplesim_mesh::{
    Pick, Solid, build_step, build_step_bodies, import_cad, is_available, measure, mesh_part,
    new_bodies, read_bodies, replace_file, solid_topology,
};

fn gmsh() -> bool {
    if is_available() {
        return true;
    }
    assert!(
        std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
        "Gmsh is required but was not found"
    );
    eprintln!("skipped: Gmsh is not available");
    false
}

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn near(a: Vec3, b: Vec3, tolerance: f64) -> bool {
    a.minus(b).length() <= tolerance
}

/// A plate 40 × 40 × 10 with a hole of 10 mm across, a pin in the hole, and a block that
/// stands on the plate.
fn three() -> [Solid; 3] {
    let plate = Solid::cuboid([0.0; 3], [40.0, 40.0, 10.0]);
    let hole = Solid::cylinder([20.0, 20.0, -1.0], [0.0, 0.0, 12.0], 5.0);
    [
        plate.cut(hole),
        Solid::cylinder([20.0, 20.0, 0.0], [0.0, 0.0, 30.0], 5.0),
        Solid::cuboid([0.0, 0.0, 10.0], [10.0, 40.0, 20.0]),
    ]
}

/// The names Gmsh writes are all made up; this gives the bodies names of our own.
fn named(bytes: Vec<u8>, names: &[&str]) -> Vec<u8> {
    let mut text = String::from_utf8(bytes).unwrap();
    // 'Open CASCADE STEP translator 7.7 1' is the whole file, '… 7.7 1.2' its second body.
    let start = text.find("'Open CASCADE STEP translator").unwrap() + 1;
    let whole = text[start..].split('\'').next().unwrap().to_string();
    for (i, name) in names.iter().enumerate() {
        let old = format!("'{whole}.{}'", i + 1);
        assert!(text.contains(&old), "{old}");
        text = text.replace(&old, &format!("'{name}'"));
    }
    text.into_bytes()
}

fn study(s: &mut Session) -> StudyId {
    let new = Command::NewStudy {
        name: "Static".into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    };
    StudyId(s.apply(new).unwrap().created[0])
}

fn add(s: &mut Session, study: StudyId, name: &str, bytes: &[u8], ticked: &[u32]) -> Vec<PartId> {
    let all = read_bodies(name, bytes).unwrap();
    let bodies = new_bodies(s.project(), name, &all, ticked);
    let step = StepFile::new(name, bytes.to_vec());
    let out = s.apply(Command::AddBodies {
        step,
        bodies,
        studies: vec![study],
    });
    out.unwrap().created.into_iter().map(PartId).collect()
}

fn part(s: &Session, id: PartId) -> &Part {
    s.project().part(id).unwrap()
}

#[test]
fn a_file_with_three_bodies_gives_three_right_parts() {
    if !gmsh() {
        return;
    }
    let bytes = named(
        build_step_bodies(&three()).unwrap(),
        &["Plate", "Pin", "Pin"],
    );
    let bodies = read_bodies("machine.step", &bytes).unwrap();
    let names: Vec<String> = bodies.iter().map(|b| b.label()).collect();
    assert_eq!(names, ["Plate", "Pin", "Pin"]);
    // Exact volumes and boxes.
    let round = 25.0 * PI;
    let volumes = [16000.0 - 10.0 * round, 30.0 * round, 8000.0];
    let sizes = [[40.0, 40.0, 10.0], [10.0, 10.0, 30.0], [10.0, 40.0, 20.0]];
    for (b, (volume, size)) in bodies.iter().zip(volumes.into_iter().zip(sizes)) {
        assert!((b.volume - volume).abs() < 1e-6 * volume, "{}", b.volume);
        for k in 0..3 {
            assert!((b.size[k] - size[k]).abs() < 1e-5, "{:?}", b.size);
        }
        assert!(!b.part.display.triangles.is_empty());
    }
    let mut s = Session::new(Project::new("t"));
    let st = study(&mut s);
    let ids = add(&mut s, st, "machine.step", &bytes, &[0, 1, 2]);
    let names: Vec<&str> = s.project().parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Plate", "Pin", "Pin 2"]);
    // Each body has the faces and edges it has in a file of its own.
    for (id, solid) in ids.iter().zip(three()) {
        let p = part(&s, *id);
        let alone = import_cad("one.step", &build_step(&solid).unwrap()).unwrap();
        assert_eq!(p.faces.len(), alone.faces.len(), "{}", p.name);
        assert_eq!(p.edges.len(), alone.edges.len());
        for f in p.faces.iter() {
            let same = |x: &&Face| {
                x.kind == f.kind
                    && (x.area - f.area).abs() < 1e-6 * f.area
                    && near(x.centroid, f.centroid, 1e-6)
                    && match (x.normal, f.normal) {
                        (Some(a), Some(b)) => near(a, b, 1e-9),
                        (a, b) => a.is_none() && b.is_none(),
                    }
            };
            assert_eq!(alone.faces.iter().filter(same).count(), 1, "{f:?}");
        }
        // Reading the part again gives the same faces and a drawing of all of them.
        let read = import_part(p).unwrap();
        assert_eq!(read.faces, **p.faces);
        for f in p.faces.iter() {
            assert!(read.display.triangle_faces.contains(&f.id));
        }
        // Edges for picking have the numbers of the part's edges.
        let edges = solid_topology(p).unwrap().edges;
        assert_eq!(edges.len(), p.edges.len());
        for e in p.edges.iter() {
            let t = edges.iter().find(|x| x.id == e.id.0).unwrap();
            assert!((t.length - e.length).abs() < 1e-9);
        }
    }
    // Only two ticked: two parts.
    let mut s = Session::new(Project::new("t"));
    let st = study(&mut s);
    let ids = add(&mut s, st, "machine.step", &bytes, &[0, 2]);
    assert_eq!(ids.len(), 2);
    assert_eq!(part(&s, ids[1]).body.as_ref().unwrap().index, 2);
}

#[test]
fn a_file_with_one_body_is_imported_as_before() {
    if !gmsh() {
        return;
    }
    let bytes = build_step(&three()[0]).unwrap();
    let bodies = read_bodies("plate.step", &bytes).unwrap();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0].part, import_cad("plate.step", &bytes).unwrap());
    let new = new_bodies(&Project::new("t"), "plate.step", &bodies, &[0]);
    assert_eq!((new[0].name.as_str(), &new[0].body), ("plate", &None));
}

/// Exact facts of every face and edge of a part, compared with a CAD file in which the solid
/// was made at that place.
fn assert_same_facts(p: &Part, want: &simplesim_mesh::ImportedPart) {
    assert_eq!(p.faces.len(), want.faces.len());
    for f in p.faces.iter() {
        let hit = want.faces.iter().find(|x| {
            x.kind == f.kind
                && (x.area - f.area).abs() < 1e-6 * f.area
                && near(x.centroid, f.centroid, 1e-6)
        });
        let hit = hit.unwrap_or_else(|| panic!("{f:?}"));
        match (f.normal, hit.normal) {
            (Some(a), Some(b)) => assert!(near(a, b, 1e-9), "{a:?} {b:?}"),
            (a, b) => assert!(a.is_none() && b.is_none()),
        }
        if let (Some(a), Some(b)) = (f.axis, hit.axis) {
            assert!(a.direction.cross(b.direction).length() < 1e-9);
            let off = a.origin.minus(b.origin).cross(b.direction).length();
            assert!(off < 1e-6, "{off}");
        }
    }
    assert_eq!(p.edges.len(), want.edges.len());
    for e in p.edges.iter() {
        let fits = |x: &&PartEdge| {
            // Where a full circle starts is up to the CAD kernel.
            if let (Some(a), Some(b), true) = (x.circle, e.circle, near(e.start, e.end, 1e-9)) {
                return near(a.centre, b.centre, 1e-6) && (a.radius - b.radius).abs() < 1e-6;
            }
            // The straight edge is the seam of the pin; the kernel chooses its place too.
            (x.length - e.length).abs() < 1e-6 * e.length
                && x.kind == e.kind
                && x.end.minus(x.start).cross(e.end.minus(e.start)).length() < 1e-6
        };
        assert!(want.edges.iter().any(|x| fits(&x)), "{e:?}");
    }
}

#[test]
fn a_moved_part_is_read_at_its_place_everywhere() {
    if !gmsh() {
        return;
    }
    let angle = 30.0_f64;
    let (sin, cos) = angle.to_radians().sin_cos();
    // The pin body of the file: base (20, 20, 0), axis (0, 0, 30), radius 5. Turned by 30°
    // about X and moved by (3, 4, 5): (x, y, z) → (x, y cos − z sin, y sin + z cos).
    let turn = |x: f64, y: f64, z: f64| [x, y * cos - z * sin, y * sin + z * cos];
    let base = turn(20.0, 20.0, 0.0);
    let moved = Solid::cylinder(
        [base[0] + 3.0, base[1] + 4.0, base[2] + 5.0],
        turn(0.0, 0.0, 30.0),
        5.0,
    );
    let want = import_cad("moved.step", &build_step(&moved).unwrap()).unwrap();
    let placement = Some(Placement {
        offset: v(3.0, 4.0, 5.0),
        angles_deg: [angle, 0.0, 0.0],
    });
    // The corners of the block of the file, moved the same way.
    let bytes = build_step_bodies(&three()).unwrap();
    let mut s = Session::new(Project::new("t"));
    let st = study(&mut s);
    let id = add(&mut s, st, "all.step", &bytes, &[2])[0];
    s.apply(Command::SetPartPlacement {
        part: id,
        placement,
    })
    .unwrap();
    let mut corners = Vec::new();
    for (x, y, z) in [0.0, 10.0].into_iter().flat_map(|x| {
        [(0.0, 10.0), (0.0, 30.0), (40.0, 10.0), (40.0, 30.0)].map(|(y, z)| (x, y, z))
    }) {
        let c = turn(x, y, z);
        corners.push(v(c[0] + 3.0, c[1] + 4.0, c[2] + 5.0));
    }
    let on_corner = |p: Vec3| corners.iter().any(|c| near(*c, p, 1e-9));
    let block = part(&s, id);
    assert_eq!(block.edges.len(), 12);
    assert!((block.edges.iter()).all(|e| on_corner(e.start) && on_corner(e.end)));
    let read = solid_topology(block).unwrap();
    assert_eq!(read.vertices.len(), 8);
    for p in read.vertices.iter().map(|x| x.position) {
        assert!(on_corner(v(p[0], p[1], p[2])), "{p:?}");
    }
    // The pin as one body of a file, and as a file of its own.
    let whole = build_step_bodies(&three()).unwrap();
    let alone = build_step(&three()[1]).unwrap();
    for (bytes, ticked) in [(whole, 1), (alone, 0)] {
        let mut s = Session::new(Project::new("t"));
        let st = study(&mut s);
        let id = add(&mut s, st, "pin.step", &bytes, &[ticked])[0];
        let before = part(&s, id).clone();
        s.apply(Command::SetPartPlacement {
            part: id,
            placement,
        })
        .unwrap();
        let p = part(&s, id);
        assert_same_facts(p, &want);

        // Drawing and picking.
        let read = import_part(p).unwrap();
        let (lo, hi) = read.display.bounds().unwrap();
        let (wlo, whi) = want.display.bounds().unwrap();
        for k in 0..3 {
            assert!((lo[k] - wlo[k]).abs() < 0.1 && (hi[k] - whi[k]).abs() < 0.1);
        }
        for e in solid_topology(p).unwrap().edges {
            let stored = p.edge(PartEdgeId(e.id)).unwrap();
            assert!((stored.length - e.length).abs() < 1e-9);
            let start = e.points[0];
            assert!(near(stored.start, v(start[0], start[1], start[2]), 1e-9));
        }
        // Measuring: the round face's axis is where the placement puts it.
        let round = p.faces.iter().find(|f| f.radius.is_some()).unwrap();
        let m = measure(p, &[Pick::Face(round.id)], None).unwrap();
        assert!((m.items[0].area.unwrap() - 300.0 * PI).abs() < 1e-6);
        let (at, _) = m.items[0].position.unwrap();
        assert!(near(v(at[0], at[1], at[2]), round.centroid, 1e-6), "{at:?}");
        // The mesh: every node of a face lies on the moved face, the volume is right.
        let mesh = mesh_part(p, &MeshSettings::default(), &RunControl::new()).unwrap();
        for f in p.faces.iter().filter(|f| f.normal.is_some()) {
            let n = f.normal.unwrap();
            for node in mesh.face_tris[&f.id].iter().flatten() {
                let x = mesh.nodes[*node];
                let off = v(x[0], x[1], x[2]).minus(f.centroid).dot(n);
                assert!(off.abs() < 1e-8, "{off}");
            }
        }
        // Back to the file's place: exactly as imported.
        s.apply(Command::SetPartPlacement {
            part: id,
            placement: None,
        })
        .unwrap();
        assert_eq!(part(&s, id), &before);
    }
}

#[test]
fn a_part_is_put_face_on_face() {
    if !gmsh() {
        return;
    }
    let mut s = Session::new(Project::new("t"));
    let st = study(&mut s);
    let base = build_step(&Solid::cuboid([0.0; 3], [40.0, 40.0, 10.0])).unwrap();
    let block = build_step(&Solid::cuboid([100.0, 0.0, 0.0], [10.0, 20.0, 30.0])).unwrap();
    let a = add(&mut s, st, "base.step", &base, &[0])[0];
    let b = add(&mut s, st, "block.step", &block, &[0])[0];
    let face = |s: &Session, id: PartId, n: Vec3| {
        let faces = &part(s, id).faces;
        let hit = faces.iter().find(|f| near(f.normal.unwrap(), n, 1e-9));
        hit.unwrap().clone()
    };
    // The +X side of the block (20 × 30) goes down on top of the base, 0.5 mm above it.
    let moving = face(&s, b, v(1.0, 0.0, 0.0));
    let top = face(&s, a, v(0.0, 0.0, 1.0));
    let placement = Placement::default()
        .put_face_on(&moving, &top, false, 0.5)
        .unwrap();
    s.apply(Command::SetPartPlacement {
        part: b,
        placement: Some(placement),
    })
    .unwrap();
    let after = (part(&s, b).faces.iter())
        .find(|f| f.id == moving.id)
        .unwrap();
    assert!(near(after.normal.unwrap(), v(0.0, 0.0, -1.0), 1e-12));
    assert!(near(after.centroid, v(20.0, 20.0, 10.5), 1e-9));
    assert_eq!(after.area, moving.area);
    let display = import_part(part(&s, b)).unwrap().display;
    let (lo, hi) = display.bounds().unwrap();
    assert!((lo[2] - 10.5).abs() < 1e-9 && (hi[2] - 20.5).abs() < 1e-9);
}

#[test]
fn a_body_can_have_split_lines_and_a_2d_shape() {
    if !gmsh() {
        return;
    }
    let bytes = build_step_bodies(&three()).unwrap();
    let mut s = Session::new(Project::new("t"));
    let st = study(&mut s);
    let id = add(&mut s, st, "machine.step", &bytes, &[2])[0];
    let p = part(&s, id).clone();
    let top = p
        .faces
        .iter()
        .find(|f| near(f.centroid, v(5.0, 20.0, 30.0), 1e-9));
    let top = top.unwrap().id;
    let kind = SplitLineKind::Plane {
        faces: vec![top],
        plane: SplitPlane::Axis {
            axis: PartAxis::Y,
            position: 15.0,
        },
    };
    let split = simplesim_mesh::split::add_line(s.project(), id, "Cut", kind).unwrap();
    s.apply(split).unwrap();
    let areas: Vec<f64> = (part(&s, id).faces.iter())
        .filter(|f| (f.centroid.z - 30.0).abs() < 1e-9)
        .map(|f| f.area)
        .collect();
    assert_eq!(areas.len(), 2);
    assert!((areas.iter().sum::<f64>() - 400.0).abs() < 1e-6);
    let mesh = mesh_part(part(&s, id), &MeshSettings::default(), &RunControl::new()).unwrap();
    assert!(mesh.element_count() > 0);
    s.undo().unwrap();
    // A cut through the block, 10 × 20.
    let source = SectionSource::Plane {
        origin: v(5.0, 20.0, 20.0),
        normal: v(0.0, 1.0, 0.0),
    };
    let axes = simplesim_mesh::suggest_axes(part(&s, id), &source, None).unwrap();
    let shape = simplesim_mesh::section_shape(part(&s, id), &source, &axes, None).unwrap();
    let around: f64 = shape.edges.iter().map(|e| e.length).sum();
    assert!((around - 60.0).abs() < 1e-6, "{around}");
}

/// A coordinate system on a face: something that needs the face to be found again.
fn system_on(s: &mut Session, p: PartId, at: Vec3) -> CsId {
    let p = part(s, p);
    let face = p.faces.iter().find(|f| near(f.centroid, at, 1e-6)).unwrap();
    let edge = (p.edges.iter())
        .find(|e| {
            let d = e.end.minus(e.start);
            e.kind == EdgeKind::Line && d.dot(face.normal.unwrap()).abs() < 1e-9
        })
        .unwrap();
    let definition = CsDefinition::FaceEdge {
        part: p.id,
        face: face.id,
        edge: edge.id,
    };
    let add = Command::AddCoordinateSystem {
        name: "Local".into(),
        definition,
    };
    CsId(s.apply(add).unwrap().created[0])
}

#[test]
fn a_changed_assembly_file_is_matched_body_by_body() {
    if !gmsh() {
        return;
    }
    let [plate, pin, block] = three();
    let foot = Solid::cuboid([60.0, 0.0, 0.0], [5.0, 5.0, 5.0]);
    let v1 = named(
        build_step_bodies(&[plate, pin.clone(), block, foot.clone()]).unwrap(),
        &["Plate", "Pin", "Block", "Foot"],
    );
    let mut s = Session::new(Project::new("t"));
    let st = study(&mut s);
    // The foot is not ticked.
    let ids = add(&mut s, st, "v1.step", &v1, &[0, 1, 2]);
    let (plate_id, pin_id, block_id) = (ids[0], ids[1], ids[2]);
    let fix = |s: &mut Session, name: &str, part: PartId, face: FaceId| {
        s.apply(Command::AddFixture {
            study: st,
            name: name.into(),
            target: Target::Faces {
                part,
                faces: vec![face],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap();
    };
    let at = |s: &Session, p: PartId, c: Vec3| {
        let faces = &part(s, p).faces;
        faces.iter().find(|f| near(f.centroid, c, 1e-6)).unwrap().id
    };
    let bottom = at(&s, plate_id, v(20.0, 20.0, 0.0));
    let top = at(&s, block_id, v(5.0, 20.0, 30.0));
    fix(&mut s, "Bottom", plate_id, bottom);
    fix(&mut s, "Top", block_id, top);
    system_on(&mut s, plate_id, v(20.0, 0.0, 5.0));
    s.apply(Command::SetPartPlacement {
        part: pin_id,
        placement: Some(Placement::moved(v(0.0, 0.0, 2.0))),
    })
    .unwrap();

    // The new file: other order, a longer plate without a hole under a new name, the pin,
    // no block, the foot, and a new lid.
    let long = Solid::cuboid([0.0; 3], [42.0, 40.0, 10.0]);
    let lid = Solid::cuboid([0.0, 0.0, 50.0], [40.0, 40.0, 2.0]);
    let v2 = named(
        build_step_bodies(&[lid, pin, foot, long]).unwrap(),
        &["Lid", "Pin", "Foot", "Plate long"],
    );
    let update = replace_file(s.project(), pin_id, "v2.step", &v2).unwrap();
    let report = update.report(s.project()).unwrap();
    assert_eq!(report.added, ["Lid"]);
    assert_eq!(update.left_out, ["Foot"]);
    assert_eq!(report.missing.len(), 1);
    assert_eq!(report.missing[0].name, "Block");
    assert_eq!(report.missing[0].items, ["Fixture 'Top'"]);
    let matched: Vec<PartId> = report.matched.iter().map(|m| m.0).collect();
    assert_eq!(matched, [plate_id, pin_id]);

    let before = s.project().clone();
    let out = s.apply(update.command(vec![st])).unwrap();
    let lid_id = PartId(out.created[0]);
    let p = s.project();
    assert_eq!(p.study(st).unwrap().parts(), [plate_id, pin_id, lid_id]);
    let plate = p.part(plate_id).unwrap();
    assert_eq!(plate.name, "Plate");
    assert_eq!(plate.body.as_ref().unwrap().index, 3);
    // The fixture is on the bottom of the longer plate, and the fixture of the block is kept
    // without faces.
    let fixtures = &p.fixture_cells[0].fixtures;
    let faces = p.target_faces(&fixtures[0].target);
    assert!(near(faces[0].centroid, v(21.0, 20.0, 0.0), 1e-6));
    assert!(p.target_faces(&fixtures[1].target).is_empty());
    // The pin stays moved, also when it is read again.
    let pin = p.part(pin_id).unwrap();
    let (lo, _) = import_part(pin).unwrap().display.bounds().unwrap();
    assert!((lo[2] - 2.0).abs() < 1e-9);
    solid_topology(pin).unwrap();
    s.undo().unwrap();
    assert_eq!(s.project(), &before);

    // The same file again changes no faces.
    let same = replace_file(s.project(), pin_id, "v1.step", &v1).unwrap();
    assert!(same.added.is_empty());
    s.apply(same.command(vec![st])).unwrap();
    for id in ids {
        assert_eq!(part(&s, id), before.part(id).unwrap());
    }
}

#[test]
fn a_part_can_change_between_one_body_and_several() {
    if !gmsh() {
        return;
    }
    let [plate, pin, _] = three();
    let one = build_step(&plate).unwrap();
    let two = build_step_bodies(&[pin, plate]).unwrap();
    let mut s = Session::new(Project::new("t"));
    let st = study(&mut s);
    let id = add(&mut s, st, "one.step", &one, &[0])[0];
    let update = replace_file(s.project(), id, "two.step", &two).unwrap();
    s.apply(update.command(vec![st])).unwrap();
    assert_eq!(part(&s, id).body.as_ref().unwrap().index, 1);
    assert_eq!(s.project().parts.len(), 2);
    let update = replace_file(s.project(), id, "one.step", &one).unwrap();
    let report = update.report(s.project()).unwrap();
    assert_eq!(report.missing[0].name, "Body 1");
    s.apply(update.command(vec![st])).unwrap();
    assert_eq!(part(&s, id).body, None);
    solid_topology(part(&s, id)).unwrap();
}

#[test]
fn a_part_that_does_not_fit_its_file_is_refused() {
    if !gmsh() {
        return;
    }
    let bytes = build_step_bodies(&three()).unwrap();
    let mut s = Session::new(Project::new("t"));
    let st = study(&mut s);
    let id = add(&mut s, st, "machine.step", &bytes, &[0])[0];
    let mut p = part(&s, id).clone();
    p.body.as_mut().unwrap().index = 2;
    let e = solid_topology(&p).unwrap_err().to_string();
    assert!(e.contains("do not match its CAD file"), "{e}");
    p.body.as_mut().unwrap().index = 7;
    let e = solid_topology(&p).unwrap_err().to_string();
    assert!(e.contains("is not in its CAD file"), "{e}");
}
