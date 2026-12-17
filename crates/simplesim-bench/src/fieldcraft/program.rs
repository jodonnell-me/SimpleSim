//! FieldCraft's side of the comparison: `fieldcraft-cli run script.json --results` is
//! started as a separate program for each element size. Nothing of FieldCraft is linked
//! into SimpleSim.
//!
//! Time is read from the wall clock of three scripts per size, because the program is
//! started fresh each time: script 0 opens the STEP file; script 1 also meshes; script 2
//! also defines the model, solves and probes. Mesh time is script 1 minus script 0 and
//! solve time is script 2 minus script 1 (it includes the few milliseconds of defining
//! the model). The process start and the STEP import are in neither. Each script is run
//! [`REPEATS`] times at every size and its fastest time is used.

use super::mesh_file::shared_face_nodes;
use super::{RawRun, Runner};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

/// Which face (or edge) set a part of the set-up applies to, by the corner points of the
/// face, in mm.
pub type FacePredicate = Box<dyn Fn(&[[f64; 3]]) -> bool>;

/// A boundary condition of the FieldCraft model.
pub enum Support {
    /// Motion normal to the faces is held, motion along them is free (SimpleSim's Roller).
    Frictionless(FacePredicate),
    /// Displacements held at zero in the chosen directions (`true` = held): x, y, z.
    Held(FacePredicate, [bool; 3]),
    /// Like `Held`, on the edges where two faces of the first predicate meet.
    HeldOnEdgesBetween(FacePredicate, [bool; 3]),
}

/// A load of the FieldCraft model.
pub enum Load {
    /// Total force (N) over the faces.
    Force(FacePredicate, [f64; 3]),
    /// Pressure (MPa), positive pushing into the faces.
    Pressure(FacePredicate, f64),
}

/// Everything FieldCraft needs to run a model the way SimpleSim runs it.
pub struct FieldcraftModel {
    /// The STEP file (bytes).
    pub step: Vec<u8>,
    /// Young's modulus (MPa).
    pub youngs_modulus: f64,
    /// Poisson's ratio.
    pub poisson_ratio: f64,
    /// Density (t/mm^3).
    pub density: f64,
    /// Supports.
    pub supports: Vec<Support>,
    /// Loads.
    pub loads: Vec<Load>,
    /// Points (mm) where the displacement or stress is read; the values are averaged.
    /// They must be corners of the part, so that a mesh node is exactly there.
    pub probes: Vec<[f64; 3]>,
    /// What to read there: the index into the node's `displacement` (0 to 2) or into
    /// its `stress` (0 to 5).
    pub reading: Reading,
}

/// A value of a probed node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reading {
    /// Displacement component 0, 1 or 2 (x, y, z).
    Displacement(usize),
    /// Stress component 0 to 5 in FieldCraft's order: xx, yy, zz, xy, xz, yz.
    Stress(usize),
}

/// Splits a name such as `F1|F2|F3` at the bars that are not inside brackets.
pub fn split_names(name: &str) -> Vec<&str> {
    let (mut depth, mut start) = (0i32, 0);
    let mut out = Vec::new();
    for (i, c) in name.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '|' if depth == 0 => {
                out.push(&name[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&name[start..]);
    out
}

/// The geometry of a body as `geometry.bodies` lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyFacts {
    /// The body's name.
    pub name: String,
    /// Face names.
    pub faces: Vec<String>,
    /// Vertices: name (the faces that meet there) and point (mm).
    pub vertices: Vec<(String, [f64; 3])>,
    /// Edge names (the two faces that meet there).
    pub edges: Vec<String>,
}

impl BodyFacts {
    /// Reads the first body of a `geometry.bodies` reply.
    pub fn from_reply(reply: &Value) -> Result<BodyFacts, String> {
        let body = reply
            .get(0)
            .ok_or("FieldCraft listed no body for the STEP file")?;
        let names = |key: &str| -> Vec<String> {
            body.get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.get("name").and_then(Value::as_str).map(String::from))
                .collect()
        };
        let vertices = body
            .get("vertices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let name = v.get("name")?.as_str()?.to_string();
                let p = v.get("point")?.as_array()?;
                let c = |i: usize| p.get(i).and_then(Value::as_f64);
                Some((name, [c(0)?, c(1)?, c(2)?]))
            })
            .collect();
        Ok(BodyFacts {
            name: body
                .get("name")
                .and_then(Value::as_str)
                .ok_or("the body has no name")?
                .to_string(),
            faces: names("faces"),
            vertices,
            edges: names("edges"),
        })
    }

    /// The length of the diagonal of the box around the vertices (mm); 0 with no vertices.
    pub fn diagonal(&self) -> f64 {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for (_, p) in &self.vertices {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if self.vertices.is_empty() {
            return 0.0;
        }
        (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
    }

    /// The corner points of face `face`: the vertices whose name lists it.
    pub fn face_points(&self, face: &str) -> Vec<[f64; 3]> {
        self.vertices
            .iter()
            .filter(|(name, _)| split_names(name).contains(&face))
            .map(|(_, p)| *p)
            .collect()
    }

    /// The faces for which `pick` holds.
    pub fn pick_faces(&self, pick: &FacePredicate) -> Vec<String> {
        self.faces
            .iter()
            .filter(|f| pick(&self.face_points(f)))
            .cloned()
            .collect()
    }

    /// The edges whose two faces are both in `faces`.
    pub fn edges_between(&self, faces: &[String]) -> Vec<String> {
        self.edges
            .iter()
            .filter(|e| {
                let parts = split_names(e);
                parts.len() == 2 && parts.iter().all(|p| faces.iter().any(|f| f == p))
            })
            .cloned()
            .collect()
    }
}

/// The mesh nodes (label and point in mm) of each edge support, by the support's index in
/// [`FieldcraftModel::supports`]. FieldCraft's tet mesher does not tag B-rep edges, so an
/// edge cannot be named in a set after meshing; its nodes are listed by label instead.
pub type EdgeNodes = BTreeMap<usize, Vec<(u32, [f64; 3])>>;

/// The faces whose shared edges carry the edge support `s`, as pairs of face names.
fn edge_face_pairs(
    facts: &BodyFacts,
    pick: &FacePredicate,
) -> Result<Vec<(String, String)>, String> {
    let faces = facts.pick_faces(pick);
    let mut pairs = Vec::new();
    for e in facts
        .edges
        .iter()
        .filter(|e| split_names(e).iter().all(|p| faces.iter().any(|f| f == p)))
    {
        match split_names(e).as_slice() {
            [a, b] => pairs.push((a.to_string(), b.to_string())),
            _ => return Err(format!("the edge {e} does not lie between two faces")),
        }
    }
    if pairs.is_empty() {
        Err("no edge of the STEP file lies between the picked faces".into())
    } else {
        Ok(pairs)
    }
}

/// The nodes of the edges between the face pairs, from `shared` (the nodes two faces
/// share). A pair that shares no node is an error: the support would be missing there.
fn pair_nodes(
    pairs: &[(String, String)],
    shared: impl Fn(&str, &str) -> Result<Vec<(u32, [f64; 3])>, String>,
) -> Result<Vec<(u32, [f64; 3])>, String> {
    let mut nodes: BTreeMap<u32, [f64; 3]> = BTreeMap::new();
    for (a, b) in pairs {
        let found = shared(a, b)?;
        if found.is_empty() {
            return Err(format!("the faces {a} and {b} share no mesh node"));
        }
        nodes.extend(found);
    }
    Ok(nodes.into_iter().collect())
}

/// Builds the script that defines the model and solves it (the part after meshing).
/// `edges` has the nodes of every [`Support::HeldOnEdgesBetween`]. After the solve, each
/// edge support's nodes are probed by position and must be the same nodes (the mesh of the
/// run that found them was the same mesh), so a different mesh is an error, not a wrong
/// support.
pub fn definition_script(
    model: &FieldcraftModel,
    facts: &BodyFacts,
    edges: &EdgeNodes,
) -> Result<Vec<Value>, String> {
    let mut steps = vec![
        json!({"command": "model.material.create", "params": {
            "name": "Mat", "density": model.density,
            "elastic": {"type": "isotropic", "young": model.youngs_modulus, "poisson": model.poisson_ratio}}}),
        json!({"command": "model.set.create", "params": {"name": "all", "geometry": [{"body": facts.name}]}}),
        json!({"command": "model.section.create", "params": {
            "name": "solid", "set": "all", "material": "Mat", "kind": {"type": "solid"}}}),
    ];
    let mut conditions: Vec<String> = Vec::new();
    let mut loads: Vec<String> = Vec::new();
    let face_set = |steps: &mut Vec<Value>, name: &str, faces: &[String]| {
        let geometry: Vec<Value> = faces
            .iter()
            .map(|f| json!({"body": facts.name, "face": f}))
            .collect();
        steps.push(
            json!({"command": "model.set.create", "params": {"name": name, "geometry": geometry}}),
        );
    };
    let pick = |p: &FacePredicate, what: &str| -> Result<Vec<String>, String> {
        let faces = facts.pick_faces(p);
        if faces.is_empty() {
            Err(format!("no face of the STEP file matches the {what}"))
        } else {
            Ok(faces)
        }
    };
    for (i, s) in model.supports.iter().enumerate() {
        let name = format!("support{i}");
        let set = format!("support{i}-set");
        match s {
            Support::Frictionless(p) => {
                face_set(&mut steps, &set, &pick(p, "frictionless support")?);
                steps.push(
                    json!({"command": "model.boundary_condition.create", "params": {
                    "name": name, "type": "frictionless", "target": {"set": set}}}),
                );
            }
            Support::Held(p, held) => {
                face_set(&mut steps, &set, &pick(p, "held support")?);
                steps.push(held_condition(&name, &set, held));
            }
            Support::HeldOnEdgesBetween(_, held) => {
                let nodes = edges
                    .get(&i)
                    .filter(|n| !n.is_empty())
                    .ok_or("the edge support has no mesh nodes")?;
                let labels: Vec<u32> = nodes.iter().map(|n| n.0).collect();
                steps.push(json!({"command": "model.set.create", "params": {"name": set, "nodes": labels}}));
                steps.push(held_condition(&name, &set, held));
            }
        }
        conditions.push(name);
    }
    for (i, l) in model.loads.iter().enumerate() {
        let name = format!("load{i}");
        let set = format!("load{i}-set");
        match l {
            Load::Force(p, v) => {
                face_set(&mut steps, &set, &pick(p, "force")?);
                steps.push(json!({"command": "model.load.create", "params": {
                    "name": name, "type": "force", "target": {"set": set}, "vector": v}}));
            }
            Load::Pressure(p, magnitude) => {
                face_set(&mut steps, &set, &pick(p, "pressure")?);
                steps.push(json!({"command": "model.load.create", "params": {
                    "name": name, "type": "pressure", "set": set, "magnitude": magnitude}}));
            }
        }
        loads.push(name);
    }
    steps.push(json!({"command": "model.step.create", "params": {
        "name": "Load", "procedure": {"type": "static"},
        "boundary_conditions": conditions, "loads": loads}}));
    steps.push(json!({"command": "solve.static", "params": {}}));
    for nodes in edges.values() {
        let at: Vec<[f64; 3]> = nodes.iter().map(|n| n.1).collect();
        steps.push(json!({"command": "solve.probe", "params": {"step": "Load", "at": at}}));
    }
    steps.push(json!({"command": "solve.probe", "params": {"step": "Load", "at": model.probes}}));
    Ok(steps)
}

fn held_condition(name: &str, set: &str, held: &[bool; 3]) -> Value {
    let values: Vec<Value> = (0..6)
        .map(|i| {
            if i < 3 && held[i] {
                json!(0.0)
            } else {
                Value::Null
            }
        })
        .collect();
    json!({"command": "model.boundary_condition.create", "params": {
        "name": name, "type": "displacement", "target": {"set": set}, "values": values}})
}

/// The probed value: the mean of the readings at the probe points. Each probe is answered
/// at the node nearest the point; the run fails when that node is farther than
/// `max_distance` (mm), so that a reading from the wrong place is never used.
pub fn probed_value(
    reply: &Value,
    reading: Reading,
    count: usize,
    max_distance: f64,
) -> Result<f64, String> {
    let nodes = reply
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or("the probe reply has no nodes")?;
    if nodes.len() != count {
        return Err(format!(
            "the probe gave {} nodes for {count} points",
            nodes.len()
        ));
    }
    let (key, index) = match reading {
        Reading::Displacement(i) => ("displacement", i),
        Reading::Stress(i) => ("stress", i),
    };
    let mut sum = 0.0;
    for n in nodes {
        let distance = n
            .get("distance")
            .and_then(Value::as_f64)
            .ok_or("the probe reply does not say how far the node is from the point")?;
        if distance.is_nan() || distance > max_distance {
            return Err(format!(
                "the nearest FieldCraft node is {distance:.3e} mm from the probe point \
                 (more than {max_distance:.1e} mm), so the point is not a mesh node"
            ));
        }
        sum += n
            .get(key)
            .and_then(|v| v.get(index))
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("the probe reply has no {key}[{index}]"))?;
    }
    Ok(sum / count as f64)
}

/// Checks the replies of the position probes that follow the solve: each probed point must
/// be answered by the node that was expected there, at the point.
pub fn check_edge_nodes(
    replies: &[Value],
    edges: &EdgeNodes,
    max_distance: f64,
) -> Result<(), String> {
    for (reply, nodes) in replies.iter().zip(edges.values()) {
        let found = reply
            .get("nodes")
            .and_then(Value::as_array)
            .ok_or("the edge-support check has no nodes")?;
        if found.len() != nodes.len() {
            return Err("the edge-support check gave the wrong number of nodes".into());
        }
        for (f, (label, _)) in found.iter().zip(nodes) {
            let same = f.get("node").and_then(Value::as_u64) == Some(u64::from(*label));
            let near = f
                .get("distance")
                .and_then(Value::as_f64)
                .is_some_and(|d| d <= max_distance);
            if !same || !near {
                return Err(format!(
                    "node {label} of the edge support is not where the first mesh had it: \
                     the mesh is not the same from run to run"
                ));
            }
        }
    }
    Ok(())
}

/// How many times each script is run at each size; the fastest time is kept.
pub const REPEATS: usize = 2;

/// A probe point must be within this fraction of the part's diagonal of the node read.
pub const PROBE_TOLERANCE: f64 = 1e-6;

/// Runs `fieldcraft-cli` on one model.
pub struct FieldcraftRunner {
    cli: PathBuf,
    dir: PathBuf,
    model: FieldcraftModel,
    facts: BodyFacts,
    step_path: PathBuf,
}

impl FieldcraftRunner {
    /// Writes the STEP file into `dir` and asks FieldCraft for its faces and corners.
    pub fn new(cli: &Path, dir: &Path, name: &str, model: FieldcraftModel) -> Result<Self, String> {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("could not make {}: {e}", dir.display()))?;
        let step_path = dir.join(format!("{name}.step"));
        std::fs::write(&step_path, &model.step)
            .map_err(|e| format!("could not write {}: {e}", step_path.display()))?;
        let mut runner = FieldcraftRunner {
            cli: cli.to_path_buf(),
            dir: dir.to_path_buf(),
            model,
            facts: BodyFacts {
                name: String::new(),
                faces: Vec::new(),
                vertices: Vec::new(),
                edges: Vec::new(),
            },
            step_path,
        };
        let mut script = runner.preamble();
        script.push(json!({"command": "geometry.bodies", "params": {}}));
        let (results, _) = runner.execute("discover", &script)?;
        let reply = results.last().ok_or("FieldCraft gave no reply")?;
        runner.facts = BodyFacts::from_reply(reply)?;
        Ok(runner)
    }

    fn preamble(&self) -> Vec<Value> {
        vec![
            json!({"command": "model.units", "params": {"system": "mm-t-s-N-MPa"}}),
            json!({"command": "geometry.open", "params": {"path": self.step_path.to_string_lossy()}}),
        ]
    }

    /// Finds the mesh nodes of each edge support: runs the meshing script once more, saves
    /// the model, and takes the nodes the two faces of each edge share. Not timed.
    fn edge_nodes(&self, with_mesh: &[Value], size_mm: f64) -> Result<EdgeNodes, String> {
        let mut found = EdgeNodes::new();
        let picks: Vec<(usize, &FacePredicate)> = self
            .model
            .supports
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match s {
                Support::HeldOnEdgesBetween(p, _) => Some((i, p)),
                _ => None,
            })
            .collect();
        if picks.is_empty() {
            return Ok(found);
        }
        let saved = self.dir.join(format!("edges-{size_mm}.fieldcraft"));
        let mut script = with_mesh.to_vec();
        script.push(json!({"command": "file.save", "params": {
            "path": saved.to_string_lossy(), "results": false}}));
        self.execute("edges", &script)?;
        let zip = std::fs::read(&saved)
            .map_err(|e| format!("could not read {}: {e}", saved.display()))?;
        for (i, pick) in picks {
            let pairs = edge_face_pairs(&self.facts, pick)?;
            let nodes = pair_nodes(&pairs, |a, b| {
                shared_face_nodes(&zip, &self.facts.name, a, b)
            })?;
            found.insert(i, nodes);
        }
        Ok(found)
    }

    /// Runs a script [`REPEATS`] times; returns the last replies and the fastest wall time.
    fn execute_fastest(&self, tag: &str, script: &[Value]) -> Result<(Vec<Value>, f64), String> {
        let (mut replies, mut best) = self.execute(tag, script)?;
        for _ in 1..REPEATS {
            let (r, t) = self.execute(tag, script)?;
            replies = r;
            best = best.min(t);
        }
        Ok((replies, best))
    }

    /// Runs a script once; returns the step replies and the wall time (s).
    fn execute(&self, tag: &str, script: &[Value]) -> Result<(Vec<Value>, f64), String> {
        let path = self.dir.join(format!("script-{tag}.json"));
        let text = serde_json::to_string(script).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("could not write the script: {e}"))?;
        let start = Instant::now();
        let output = Command::new(&self.cli)
            .arg("run")
            .arg(&path)
            .arg("--results")
            .env("FIELDCRAFT_TELEMETRY", "0")
            .output()
            .map_err(|e| format!("could not start {}: {e}", self.cli.display()))?;
        let seconds = start.elapsed().as_secs_f64();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed = parse_results(&stdout);
        if !output.status.success() {
            let why = match &parsed {
                Ok(Parsed::Failed(e)) => e.clone(),
                _ => String::from_utf8_lossy(&output.stderr).trim().to_string(),
            };
            return Err(format!("FieldCraft stopped: {why}"));
        }
        match parsed? {
            Parsed::Replies(r) => Ok((r, seconds)),
            Parsed::Failed(e) => Err(format!("FieldCraft refused a step: {e}")),
        }
    }
}

enum Parsed {
    Replies(Vec<Value>),
    Failed(String),
}

fn parse_results(stdout: &str) -> Result<Parsed, String> {
    let start = stdout
        .char_indices()
        .find(|&(i, c)| (c == '[' || c == '{') && (i == 0 || stdout.as_bytes()[i - 1] == b'\n'))
        .map(|(i, _)| i)
        .ok_or("FieldCraft printed no results")?;
    let value: Value = serde_json::from_str(stdout[start..].trim())
        .map_err(|e| format!("could not read FieldCraft's results: {e}"))?;
    match value {
        Value::Array(r) => Ok(Parsed::Replies(r)),
        Value::Object(map) => match map.get("error") {
            Some(e) => Ok(Parsed::Failed(
                e.as_str().map_or_else(|| e.to_string(), String::from),
            )),
            None => Err("FieldCraft's results are not a list".into()),
        },
        _ => Err("FieldCraft's results are not a list".into()),
    }
}

impl Runner for FieldcraftRunner {
    fn run(&mut self, size_mm: f64) -> Result<RawRun, String> {
        let open = self.preamble();
        let body = self.facts.name.clone();
        let mesh = json!({"command": "mesh.tet.generate", "params": {
            "body": body, "size": size_mm, "order": "quadratic"}});
        let (_, t0) = self.execute_fastest("open", &open)?;
        let mut with_mesh = open.clone();
        with_mesh.push(mesh);
        let (mesh_replies, t1) = self.execute_fastest("mesh", &with_mesh)?;
        let edges = self.edge_nodes(&with_mesh, size_mm)?;
        let mut full = with_mesh;
        full.extend(definition_script(&self.model, &self.facts, &edges)?);
        let (replies, t2) = self.execute_fastest("full", &full)?;
        let probe = replies.last().ok_or("FieldCraft gave no reply")?;
        let max_distance = PROBE_TOLERANCE * self.facts.diagonal();
        let checks_end = replies.len() - 1;
        let checks = replies
            .get(checks_end.saturating_sub(edges.len())..checks_end)
            .ok_or("FieldCraft gave too few replies")?;
        check_edge_nodes(checks, &edges, max_distance)?;
        let value = probed_value(
            probe,
            self.model.reading,
            self.model.probes.len(),
            max_distance,
        )?;
        let nodes = mesh_replies
            .last()
            .and_then(|r| r.get("nodes"))
            .and_then(Value::as_u64)
            .ok_or("the mesh reply does not give the number of nodes")?
            as usize;
        Ok(RawRun {
            nodes,
            equations: 3 * nodes,
            mesh_seconds: (t1 - t0).max(0.0),
            solve_seconds: (t2 - t1).max(0.0),
            value,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn facts() -> BodyFacts {
        // A box 10 x 10 x 10: faces named by their side, vertices by the faces that meet.
        let corners = [
            ("L|F|B", [0.0, 0.0, 0.0]),
            ("L|F|T", [0.0, 0.0, 10.0]),
            ("L|K|B", [0.0, 10.0, 0.0]),
            ("L|K|T", [0.0, 10.0, 10.0]),
            ("R|F|B", [10.0, 0.0, 0.0]),
            ("R|F|T", [10.0, 0.0, 10.0]),
            ("R|K|B", [10.0, 10.0, 0.0]),
            ("R|K|T", [10.0, 10.0, 10.0]),
        ];
        BodyFacts {
            name: "Body1".into(),
            faces: ["L", "R", "F", "K", "B", "T"].map(String::from).to_vec(),
            vertices: corners.iter().map(|(n, p)| (n.to_string(), *p)).collect(),
            edges: vec!["L|F".into(), "L|B".into(), "F|B".into()],
        }
    }

    fn plane_x(x: f64) -> FacePredicate {
        Box::new(move |pts| pts.len() >= 3 && pts.iter().all(|p| (p[0] - x).abs() < 1e-6))
    }

    #[test]
    fn the_diagonal_is_that_of_the_box_round_the_vertices() {
        assert!((facts().diagonal() - 300.0_f64.sqrt()).abs() < 1e-12);
    }

    #[test]
    fn names_split_outside_brackets_only() {
        assert_eq!(split_names("F1|F2"), vec!["F1", "F2"]);
        assert_eq!(
            split_names("F3:blend(F2:a|F2:b)|F4"),
            vec!["F3:blend(F2:a|F2:b)", "F4"]
        );
        assert_eq!(split_names("F1"), vec!["F1"]);
    }

    #[test]
    fn faces_are_picked_from_their_corner_points() {
        let f = facts();
        assert_eq!(f.pick_faces(&plane_x(0.0)), vec!["L"]);
        assert_eq!(f.pick_faces(&plane_x(10.0)), vec!["R"]);
        assert!(f.pick_faces(&plane_x(5.0)).is_empty());
        assert_eq!(
            f.edges_between(&["L".to_string(), "F".to_string()]),
            vec!["L|F"]
        );
    }

    #[test]
    fn the_definition_script_holds_loads_and_the_probe() {
        let model = FieldcraftModel {
            step: Vec::new(),
            youngs_modulus: 200_000.0,
            poisson_ratio: 0.3,
            density: 7.85e-9,
            supports: vec![
                Support::Held(plane_x(0.0), [true, true, true]),
                Support::Frictionless(plane_x(10.0)),
            ],
            loads: vec![Load::Force(plane_x(10.0), [0.0, 0.0, -1000.0])],
            probes: vec![[10.0, 0.0, 10.0]],
            reading: Reading::Displacement(2),
        };
        let script = definition_script(&model, &facts(), &EdgeNodes::new()).unwrap();
        let text = serde_json::to_string(&script).unwrap();
        assert!(text.contains(r#""face":"L""#) && text.contains(r#""face":"R""#));
        assert!(text.contains(r#""vector":[0.0,0.0,-1000.0]"#), "{text}");
        assert!(text.contains(r#""type":"frictionless""#));
        let last = script.last().unwrap();
        assert_eq!(last["command"], "solve.probe");
        assert_eq!(last["params"]["at"], json!([[10.0, 0.0, 10.0]]));
        // A face that does not exist is a clear refusal, not a silent gap.
        let mut bad = model;
        bad.loads = vec![Load::Pressure(plane_x(3.0), 1.0)];
        assert!(
            definition_script(&bad, &facts(), &EdgeNodes::new())
                .unwrap_err()
                .contains("pressure")
        );
    }

    fn edge_model() -> FieldcraftModel {
        FieldcraftModel {
            step: Vec::new(),
            youngs_modulus: 200_000.0,
            poisson_ratio: 0.3,
            density: 7.85e-9,
            supports: vec![
                Support::Held(plane_x(0.0), [true, true, false]),
                Support::HeldOnEdgesBetween(plane_x(0.0), [false, false, true]),
            ],
            loads: Vec::new(),
            probes: vec![[10.0, 0.0, 10.0]],
            reading: Reading::Displacement(2),
        }
    }

    #[test]
    fn an_edge_support_is_a_node_list_never_an_edge_name() {
        // FieldCraft's tet mesh has no edge tags, so a set on `edge` is "not on the mesh".
        let mut edges = EdgeNodes::new();
        edges.insert(1, vec![(7, [0.0, 0.0, 0.0]), (9, [0.0, 5.0, 0.0])]);
        let script = definition_script(&edge_model(), &facts(), &edges).unwrap();
        let text = serde_json::to_string(&script).unwrap();
        assert!(!text.contains("\"edge\""), "{text}");
        let set = script
            .iter()
            .find(|s| s["params"]["name"] == "support1-set")
            .unwrap();
        assert_eq!(set["params"]["nodes"], json!([7, 9]));
        // Only uz is held, and the line is checked by position after the solve.
        let held = script
            .iter()
            .find(|s| s["params"]["name"] == "support1")
            .unwrap();
        assert_eq!(
            held["params"]["values"],
            json!([null, null, 0.0, null, null, null])
        );
        let n = script.len();
        assert_eq!(script[n - 2]["command"], "solve.probe");
        assert_eq!(
            script[n - 2]["params"]["at"],
            json!([[0.0, 0.0, 0.0], [0.0, 5.0, 0.0]])
        );
        assert_eq!(script[n - 1]["params"]["at"], json!([[10.0, 0.0, 10.0]]));
        // Without the nodes the script is refused rather than leaving the part free.
        assert!(definition_script(&edge_model(), &facts(), &EdgeNodes::new()).is_err());
    }

    #[test]
    fn the_edge_check_refuses_other_nodes() {
        let mut edges = EdgeNodes::new();
        edges.insert(1, vec![(7, [0.0, 0.0, 0.0])]);
        let good = json!({"nodes": [{"node": 7, "distance": 0.0}]});
        assert!(check_edge_nodes(&[good], &edges, 1e-4).is_ok());
        for bad in [
            json!({"nodes": [{"node": 8, "distance": 0.0}]}),
            json!({"nodes": [{"node": 7, "distance": 0.5}]}),
            json!({"nodes": [{"node": 7}]}),
            json!({"nodes": []}),
        ] {
            assert!(check_edge_nodes(&[bad], &edges, 1e-4).is_err());
        }
    }

    #[test]
    fn edges_come_from_the_picked_faces() {
        // One face picked: no edge lies between picked faces.
        assert!(edge_face_pairs(&facts(), &plane_x(0.0)).is_err());
        // The left and front faces are picked; they meet along the edge L|F.
        let two: FacePredicate =
            Box::new(|pts| pts.iter().all(|p| p[0].abs() < 1e-6 || p[1].abs() < 1e-6));
        assert_eq!(
            edge_face_pairs(&facts(), &two).unwrap(),
            vec![("L".to_string(), "F".to_string())]
        );
    }

    #[test]
    fn an_edge_between_other_than_two_faces_is_refused_by_name() {
        let mut f = facts();
        f.edges = vec!["L|F|B".into()];
        let both: FacePredicate = Box::new(|_| true);
        let why = edge_face_pairs(&f, &both).unwrap_err();
        assert!(why.contains("L|F|B"), "{why}");
    }

    #[test]
    fn a_face_pair_without_shared_nodes_is_refused_by_name() {
        let pairs = vec![("A".to_string(), "B".to_string())];
        let none = pair_nodes(&pairs, |_, _| Ok(Vec::new())).unwrap_err();
        assert!(none.contains("A and B"), "{none}");
        let some = pair_nodes(&pairs, |_, _| Ok(vec![(3, [0.0; 3])])).unwrap();
        assert_eq!(some, vec![(3, [0.0; 3])]);
    }

    #[test]
    fn probe_values_are_averaged_and_counted() {
        let reply = json!({"nodes": [
            {"distance": 0.0, "displacement": [0.0, 0.0, -1.0], "stress": [0.0, 4.0, 0.0, 0.0, 0.0, 0.0]},
            {"distance": 1e-9, "displacement": [0.0, 0.0, -3.0], "stress": [0.0, 6.0, 0.0, 0.0, 0.0, 0.0]}]});
        assert_eq!(
            probed_value(&reply, Reading::Displacement(2), 2, 1e-4).unwrap(),
            -2.0
        );
        assert_eq!(
            probed_value(&reply, Reading::Stress(1), 2, 1e-4).unwrap(),
            5.0
        );
        assert!(probed_value(&reply, Reading::Stress(1), 3, 1e-4).is_err());
        assert!(probed_value(&json!({}), Reading::Stress(1), 1, 1e-4).is_err());
        // A node away from the point is refused, and so is a reply without a distance.
        let far = json!({"nodes": [{"distance": 0.5, "stress": [0.0, 4.0, 0.0, 0.0, 0.0, 0.0]}]});
        let why = probed_value(&far, Reading::Stress(1), 1, 1e-4).unwrap_err();
        assert!(why.contains("not a mesh node"), "{why}");
        let none = json!({"nodes": [{"stress": [0.0, 4.0, 0.0, 0.0, 0.0, 0.0]}]});
        assert!(probed_value(&none, Reading::Stress(1), 1, 1e-4).is_err());
    }

    #[test]
    fn results_are_read_after_any_header_text() {
        match parse_results("Model: 3 nodes\n[{\"a\":1},{\"b\":2}]\n").unwrap() {
            Parsed::Replies(r) => assert_eq!(r.len(), 2),
            Parsed::Failed(_) => panic!("unexpected failure"),
        }
        match parse_results("{\"results\":[],\"error\":\"step 3 failed\"}").unwrap() {
            Parsed::Failed(e) => assert_eq!(e, "step 3 failed"),
            Parsed::Replies(_) => panic!("unexpected replies"),
        }
        assert!(parse_results("no json here").is_err());
    }
}
