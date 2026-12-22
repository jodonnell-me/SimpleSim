//! "A study with one part gives exactly the same results as in 0.9.3" (owner decision
//! 2026-12-22, `docs/UI.md`, 0.9.4 section 0).
//!
//! `data/baseline_0_9_3.json` was written once by the 0.9.3 code (before any 0.9.4 change)
//! with `SIMPLESIM_WRITE_BASELINE=<path> cargo test -p simplesim-bench --test
//! baseline_0_9_3`. **Never regenerate or edit it.** It holds:
//! - the inputs fingerprint (`study_inputs_hash`) of every study of the shipped examples and
//!   of the frozen file-format samples, compared exactly on every machine;
//! - solved numbers of the bracket and the plate with a hole (Tet4 and Tet10), and of one
//!   flat (plane stress) and one axisymmetric study: mesh counts, the maximum displacement
//!   and stress, the reaction, the error estimate, and displacement and stress at six nodes,
//!   each as the bit pattern of the f64.
//!
//! What is compared:
//! - always: the mesh and every number, to 1e-9 of the largest value of the same kind
//!   ([`SAME`]). That is round-off: the linear solver adds in an order that depends on the
//!   processor (vector width) and the number of threads, so the last bits may differ from
//!   one computer to the next with the same program;
//! - with `SIMPLESIM_BASELINE_BITS=1`: every bit of every node, displacement and stress
//!   (their SHA-256). Use it on the kind of computer that wrote the file (Linux, x86-64) to
//!   prove that a change of the solver did not change one operation of a one-part run.
//! - when Gmsh makes another mesh (another build of it, for example on Windows; seen as
//!   other node counts or positions), point values cannot be compared. Then the test says so
//!   and compares the reaction (statics, 1e-6) and the maximum displacement (2 %, mesh
//!   change only).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use simplesim_core::run::{RunControl, RunResults, study_inputs_hash};
use simplesim_core::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Largest difference that counts as the same number, relative to the largest value of its
/// kind in the run.
const SAME: f64 = 1e-9;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Baseline {
    /// "file: study" → fingerprint.
    hashes: BTreeMap<String, String>,
    runs: Vec<Run>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Run {
    name: String,
    nodes: usize,
    elements: usize,
    /// SHA-256 of the bits of all nodes and of the elements.
    mesh_bits: String,
    /// SHA-256 of the bits of all displacements, stresses and strains.
    field_bits: String,
    max_displacement: Num,
    max_von_mises: Num,
    max_p1: Num,
    reaction_total: [Num; 3],
    error_percent: Num,
    /// Node number, position (mm), displacement (mm), stress (MPa).
    #[allow(clippy::type_complexity)]
    probes: Vec<(usize, [Num; 3], [Num; 3], [Num; 6])>,
}

/// An f64 as its bits in hex (exact), with the number itself to read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Num(String, String);

impl From<f64> for Num {
    fn from(v: f64) -> Self {
        Num(format!("{:016x}", v.to_bits()), format!("{v:.9e}"))
    }
}

impl Num {
    fn get(&self) -> f64 {
        f64::from_bits(u64::from_str_radix(&self.0, 16).unwrap())
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn baseline_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/baseline_0_9_3.json")
}

fn stored() -> Option<Baseline> {
    if std::env::var_os("SIMPLESIM_WRITE_BASELINE").is_some() {
        return None;
    }
    Some(serde_json::from_slice(&std::fs::read(baseline_path()).unwrap()).unwrap())
}

const EXAMPLES: [&str; 8] = [
    "bracket",
    "plate-with-hole",
    "shaft-torsion",
    "pressure-tube",
    "two-study-compare",
    "nafems-le10",
    "plate-2d",
    "vessel-axisymmetric",
];

fn example(name: &str) -> Project {
    file::open(&root().join(format!("examples/{name}.ssim"))).unwrap()
}

fn hashes() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut add = |file: &str, p: &Project| {
        for s in &p.studies {
            let hash = study_inputs_hash(p, s.id).unwrap();
            out.insert(format!("{file}: {} ({})", s.name, s.id), hash);
        }
    };
    for name in EXAMPLES {
        add(name, &example(name));
    }
    for v in 1..=8 {
        let path = format!("crates/simplesim-core/tests/data/format_v{v}_sample.ssim");
        add(
            &format!("format {v}"),
            &file::open(&root().join(path)).unwrap(),
        );
    }
    out
}

fn sha(values: impl Iterator<Item = u64>) -> String {
    let mut h = Sha256::new();
    for v in values {
        h.update(v.to_le_bytes());
    }
    format!("{:x}", h.finalize())
}

fn run(name: &str, element: ElementOrder) -> Run {
    let project = example(name);
    let study = project.studies[0].id;
    let mut settings = project
        .mesh_cell(project.studies[0].mesh_cell)
        .unwrap()
        .settings
        .clone();
    settings.element = element;
    let mut session = Session::new(project);
    session
        .apply(Command::SetMeshSettings { study, settings })
        .unwrap();
    let r = simplesim_solver::adaptive::run(
        session.project(),
        study,
        &simplesim_mesh::GmshMesher,
        &RunControl::new(),
    )
    .unwrap();
    record(&format!("{name} {element:?}"), &r)
}

fn largest(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(f64::NEG_INFINITY, f64::max)
}

fn length(v: &[f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn record(name: &str, r: &RunResults) -> Run {
    let m = &r.mesh;
    let bits = |v: &f64| v.to_bits();
    let n = m.nodes.len();
    Run {
        name: name.into(),
        nodes: n,
        elements: m.element_count(),
        mesh_bits: sha(m
            .nodes
            .iter()
            .flatten()
            .map(bits)
            .chain(m.tets.iter().flatten().map(|i| *i as u64))
            .chain(m.mid.iter().flatten().map(|i| *i as u64))
            .chain(m.tris.iter().flatten().map(|i| *i as u64))),
        field_bits: sha(r
            .displacement
            .iter()
            .flatten()
            .chain(r.stress.iter().flatten())
            .chain(r.strain.iter().flatten())
            .map(bits)),
        max_displacement: largest(r.displacement.iter().map(length)).into(),
        max_von_mises: largest(r.von_mises.iter().copied()).into(),
        max_p1: largest(
            r.stress
                .iter()
                .map(|s| simplesim_core::stress::principal_stresses(s)[0]),
        )
        .into(),
        reaction_total: r.reaction_total.map(Num::from),
        error_percent: r.error_estimate.as_ref().unwrap().overall_percent.into(),
        probes: (0..6)
            .map(|k| {
                let i = (2 * k + 1) * n / 12;
                (
                    i,
                    m.nodes[i].map(Num::from),
                    r.displacement[i].map(Num::from),
                    r.stress[i].map(Num::from),
                )
            })
            .collect(),
    }
}

/// Fails with the name of the number when it is not the same (see the module text).
fn same(run: &str, what: &str, now: &Num, then: &Num, size: f64, tolerance: f64) {
    let (a, b) = (now.get(), then.get());
    assert!(
        (a - b).abs() <= tolerance * size,
        "{run}: {what} is {a:e}, it was {b:e} in 0.9.3"
    );
}

fn compare(now: &Run, then: &Run) {
    let name = &then.name;
    let same_mesh =
        now.nodes == then.nodes
            && now.elements == then.elements
            && now.probes.iter().zip(&then.probes).all(|(a, b)| {
                a.0 == b.0 && (0..3).all(|k| (a.1[k].get() - b.1[k].get()).abs() < 1e-6)
            });
    let force = largest(then.reaction_total.iter().map(|v| v.get().abs()));
    if !same_mesh {
        assert!(
            std::env::consts::OS != "linux",
            "{name}: Gmsh makes another mesh than in 0.9.3 ({} nodes, was {})",
            now.nodes,
            then.nodes
        );
        eprintln!("{name}: this Gmsh makes another mesh; only totals are compared.");
        for k in 0..3 {
            let (a, b) = (&now.reaction_total[k], &then.reaction_total[k]);
            same(name, "the reaction", a, b, force, 1e-6);
        }
        let then_u = then.max_displacement.get();
        same(
            name,
            "the maximum displacement",
            &now.max_displacement,
            &then.max_displacement,
            then_u,
            0.02,
        );
        return;
    }
    let u = then.max_displacement.get();
    let s = then.max_von_mises.get();
    let check = |what: &str, a: &Num, b: &Num, size: f64| same(name, what, a, b, size, SAME);
    check(
        "the maximum displacement",
        &now.max_displacement,
        &then.max_displacement,
        u,
    );
    check(
        "the maximum von Mises stress",
        &now.max_von_mises,
        &then.max_von_mises,
        s,
    );
    check("the maximum of P1", &now.max_p1, &then.max_p1, s);
    check(
        "the error estimate",
        &now.error_percent,
        &then.error_percent,
        then.error_percent.get(),
    );
    for k in 0..3 {
        check(
            "the reaction",
            &now.reaction_total[k],
            &then.reaction_total[k],
            force,
        );
    }
    for (a, b) in now.probes.iter().zip(&then.probes) {
        for k in 0..3 {
            check(
                &format!("displacement {k} of node {}", b.0),
                &a.2[k],
                &b.2[k],
                u,
            );
        }
        for k in 0..6 {
            check(&format!("stress {k} of node {}", b.0), &a.3[k], &b.3[k], s);
        }
    }
    if std::env::var("SIMPLESIM_BASELINE_BITS").is_ok_and(|v| v == "1") {
        assert_eq!(
            now.mesh_bits, then.mesh_bits,
            "{name}: the mesh, bit by bit"
        );
        assert_eq!(
            now.field_bits, then.field_bits,
            "{name}: displacement, stress and strain, bit by bit"
        );
    } else if now.field_bits != then.field_bits {
        eprintln!("{name}: the same to {SAME:e}, not to the last bit (see the module text).");
    }
}

fn gmsh() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(
        !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
        "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
    );
    eprintln!("Gmsh not available: test skipped");
    false
}

fn runs() -> Vec<Run> {
    use ElementOrder::{Linear, Quadratic};
    vec![
        run("bracket", Linear),
        run("bracket", Quadratic),
        run("plate-with-hole", Linear),
        run("plate-with-hole", Quadratic),
        run("plate-2d", Quadratic),
        run("vessel-axisymmetric", Quadratic),
    ]
}

#[test]
fn one_part_studies_keep_their_0_9_3_fingerprints() {
    let Some(then) = stored() else { return };
    assert_eq!(hashes(), then.hashes);
}

#[test]
fn one_part_studies_give_the_0_9_3_numbers() {
    if !gmsh() {
        return;
    }
    let now = runs();
    let Some(then) = stored() else {
        let path = std::env::var("SIMPLESIM_WRITE_BASELINE").unwrap();
        let all = Baseline {
            hashes: hashes(),
            runs: now,
        };
        let mut text = serde_json::to_string_pretty(&all).unwrap();
        text.push('\n');
        std::fs::write(path, text).unwrap();
        return;
    };
    assert_eq!(now.len(), then.runs.len());
    for (a, b) in now.iter().zip(&then.runs) {
        assert_eq!(a.name, b.name);
        compare(a, b);
    }
}
