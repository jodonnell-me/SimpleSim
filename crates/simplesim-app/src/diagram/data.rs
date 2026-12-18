//! What the diagrams are made of: the numbers (computed from a run with the functions of
//! `simplesim_core`), the series to draw, and the CSV text. No drawing is done here, so the
//! numbers can be tested.
//!
//! Values are shown in the project's display units (CLAUDE.md rule 4: converted only at
//! the edge). Gaps stay gaps: a point outside the part has no value and is never drawn or
//! written as 0. A point just outside the part (the nearest element's value) keeps its
//! "near the boundary" flag.

use simplesim_core::results_sampling::{
    PathSample, PathSpec, ResultField, edge_chain, sample_path,
};
use simplesim_core::run::{Point, RunResults};
use simplesim_core::section_forces::{SectionStation, section_forces};
use simplesim_core::{DisplayUnits, EdgeId, Quantity};

/// The number of stations of a shear and moment diagram.
pub const STATIONS: usize = 50;
/// The number of points of a path graph (owner decision for #162).
pub const PATH_POINTS: usize = 100;

/// A shear and moment diagram: the stations between A and B.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionOutput {
    /// The stations, from A to B.
    pub stations: Vec<SectionStation>,
    /// A 2D study: only the axial force, the in-plane shear and bending moment exist.
    pub two_d: bool,
    /// Plane strain: forces are per mm of thickness.
    pub per_mm: bool,
}

/// A graph along a path: the field and the samples.
#[derive(Debug, Clone, PartialEq)]
pub struct PathOutput {
    /// The field graphed.
    pub field: ResultField,
    /// The samples, from the start of the path.
    pub samples: Vec<PathSample>,
}

/// Shear forces, bending moments, axial force and torque between A and B (mm).
pub fn section_output(results: &RunResults, a: Point, b: Point) -> Result<SectionOutput, String> {
    let stations = section_forces(results, a, b, STATIONS)?;
    Ok(SectionOutput {
        stations,
        two_d: results.mesh.is_2d(),
        per_mm: matches!(results.dimension, simplesim_core::Dimension::PlaneStrain),
    })
}

/// A field along a straight line from A to B (mm).
pub fn line_output(
    results: &RunResults,
    field: ResultField,
    a: Point,
    b: Point,
) -> Result<PathOutput, String> {
    let spec = PathSpec::Line {
        a,
        b,
        count: PATH_POINTS,
    };
    Ok(PathOutput {
        field,
        samples: sample_path(results, field, &spec)?,
    })
}

/// A field along a chain of edges of a 2D study.
pub fn edges_output(
    results: &RunResults,
    field: ResultField,
    edges: &[EdgeId],
) -> Result<PathOutput, String> {
    let points = edge_chain(&results.mesh, edges)?;
    let spec = PathSpec::Polyline {
        points,
        count: PATH_POINTS,
    };
    Ok(PathOutput {
        field,
        samples: sample_path(results, field, &spec)?,
    })
}

/// Reads "3, 4, 7" as edge numbers; the plain reason when it is not a list of numbers.
pub fn parse_edges(text: &str) -> Result<Vec<EdgeId>, String> {
    let mut out = Vec::new();
    for word in text.split([',', ' ', ';']).filter(|w| !w.trim().is_empty()) {
        let n = word
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("'{}' is not an edge number.", word.trim()))?;
        out.push(EdgeId(n));
    }
    if out.is_empty() {
        return Err("Type the edge numbers of the path, for example 3, 4.".into());
    }
    Ok(out)
}

/// What a graph shows (the window sizes and annotates graphs by this, not by their title).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphKind {
    /// Shear forces.
    Shear,
    /// Bending moments.
    Moment,
    /// Axial force.
    Axial,
    /// Torque.
    Torque,
    /// A result along a path.
    Path,
}

/// One line of a graph. `None` is a gap.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    /// The name in the legend.
    pub name: String,
    /// Colour (r, g, b).
    pub color: [u8; 3],
    /// The x of every sample (also where there is no value, so a gap has a place).
    pub xs: Vec<f64>,
    /// (x, y) per sample; `None` where there is no value.
    pub points: Vec<Option<[f64; 2]>>,
    /// True for a sample that is just outside the part (the nearest element's value).
    pub near_boundary: Vec<bool>,
}

/// One graph: a title, axis labels and its series.
#[derive(Debug, Clone, PartialEq)]
pub struct Graph {
    /// What it shows.
    pub kind: GraphKind,
    /// Heading.
    pub title: String,
    /// What the horizontal axis is, with its unit.
    pub x_label: String,
    /// What the vertical axis is, with its unit.
    pub y_label: String,
    /// The lines.
    pub series: Vec<Series>,
    /// A short note shown under the heading (hover text on the heading).
    pub note: Option<String>,
}

const BLUE: [u8; 3] = [40, 100, 200];
const ORANGE: [u8; 3] = [220, 120, 30];

fn length_label(units: DisplayUnits) -> String {
    format!("Distance from A ({})", units.unit_label(Quantity::Length))
}

/// The four graphs of a shear and moment diagram: shear, moment, axial force, torque (the
/// torque is left out in 2D). Distances and forces are in `units`.
pub fn section_graphs(out: &SectionOutput, units: DisplayUnits) -> Vec<Graph> {
    let x = |s: &SectionStation| units.to_display(Quantity::Length, s.distance);
    let f = |v: f64| units.to_display(Quantity::Force, v);
    let m = |v: f64| units.to_display(Quantity::Moment, v);
    let force_unit = units.unit_label(Quantity::Force);
    let moment_unit = units.unit_label(Quantity::Moment);
    let per = if out.per_mm { " per mm" } else { "" };
    let series = |name: &str, color: [u8; 3], pick: &dyn Fn(&SectionStation) -> Option<f64>| {
        let points: Vec<Option<[f64; 2]>> = out
            .stations
            .iter()
            .map(|s| pick(s).map(|v| [x(s), v]))
            .collect();
        Series {
            name: name.into(),
            color,
            xs: out.stations.iter().map(x).collect(),
            near_boundary: vec![false; points.len()],
            points,
        }
    };
    let mut graphs = Vec::new();
    let mut shear = vec![series("V1", BLUE, &|s| s.forces.map(|k| f(k.shear_1)))];
    if !out.two_d {
        shear.push(series("V2", ORANGE, &|s| {
            s.forces.and_then(|k| k.shear_2).map(f)
        }));
    }
    graphs.push(Graph {
        kind: GraphKind::Shear,
        title: "Shear force".into(),
        x_label: length_label(units),
        y_label: format!("Shear ({force_unit}{per})"),
        series: shear,
        note: Some(
            "V1 and V2 are the shear forces that act along the first and second cross direction \
             of the cut."
                .into(),
        ),
    });
    let mut moment = Vec::new();
    if out.two_d {
        moment.push(series("M", BLUE, &|s| s.forces.map(|k| m(k.bending_2))));
    } else {
        moment.push(series("M1", BLUE, &|s| {
            s.forces.and_then(|k| k.bending_1).map(m)
        }));
        moment.push(series("M2", ORANGE, &|s| s.forces.map(|k| m(k.bending_2))));
    }
    graphs.push(Graph {
        kind: GraphKind::Moment,
        title: "Bending moment".into(),
        x_label: length_label(units),
        y_label: format!("Moment ({moment_unit}{per})"),
        series: moment,
        note: Some(
            "M1 turns about the first cross direction, M2 about the second. A shear along the \
             second direction gives a moment about the first. Moments are taken about the \
             centre of each cut."
                .into(),
        ),
    });
    graphs.push(Graph {
        kind: GraphKind::Axial,
        title: "Axial force".into(),
        x_label: length_label(units),
        y_label: format!("Axial ({force_unit}{per}, + is tension)"),
        series: vec![series("N", BLUE, &|s| s.forces.map(|k| f(k.axial)))],
        note: Some(
            "The forces come from the averaged nodal stress, which is not in exact balance. \
             A small axial force on a cut that statics says has none is this recovery error; \
             it gets smaller as the mesh gets finer."
                .into(),
        ),
    });
    if !out.two_d {
        graphs.push(Graph {
            kind: GraphKind::Torque,
            title: "Torque".into(),
            x_label: length_label(units),
            y_label: format!("Torque ({moment_unit})"),
            series: vec![series("T", BLUE, &|s| {
                s.forces.and_then(|k| k.torque).map(m)
            })],
            note: None,
        });
    }
    graphs
}

/// The unit of a field in `units` (for the label), or an empty text for a plain number.
fn field_unit(field: ResultField, units: DisplayUnits) -> String {
    field
        .quantity()
        .map(|q| units.unit_label(q).to_owned())
        .unwrap_or_default()
}

fn field_value(field: ResultField, units: DisplayUnits, v: f64) -> f64 {
    field.quantity().map_or(v, |q| units.to_display(q, v))
}

/// The graph of a field along a path.
pub fn path_graph(out: &PathOutput, units: DisplayUnits) -> Graph {
    let unit = field_unit(out.field, units);
    let y_label = if unit.is_empty() {
        out.field.label().to_owned()
    } else {
        format!("{} ({unit})", out.field.label())
    };
    let points: Vec<Option<[f64; 2]>> = out
        .samples
        .iter()
        .map(|s| {
            s.value.map(|v| {
                [
                    units.to_display(Quantity::Length, s.distance),
                    field_value(out.field, units, v.value),
                ]
            })
        })
        .collect();
    let near_boundary = out
        .samples
        .iter()
        .map(|s| s.value.is_some_and(|v| !v.inside))
        .collect();
    Graph {
        kind: GraphKind::Path,
        title: out.field.label().to_owned(),
        x_label: format!(
            "Distance along the path ({})",
            units.unit_label(Quantity::Length)
        ),
        y_label,
        series: vec![Series {
            name: out.field.label().to_owned(),
            color: BLUE,
            xs: out
                .samples
                .iter()
                .map(|s| units.to_display(Quantity::Length, s.distance))
                .collect(),
            points,
            near_boundary,
        }],
        note: Some(
            "A gap means the path is outside the part there. A ring marks a point just outside \
             the part, where the value of the nearest element is shown."
                .into(),
        ),
    }
}

/// CSV text: a header row, then one row per station. A missing value is an empty cell
/// (never 0). Comma separated, `.` for decimals.
pub fn section_csv(out: &SectionOutput, units: DisplayUnits) -> String {
    let l = units.unit_label(Quantity::Length);
    let fu = units.unit_label(Quantity::Force);
    let mu = units.unit_label(Quantity::Moment);
    let mut text = format!(
        "distance_{l},x_{l},y_{l},z_{l},axial_{fu},shear_1_{fu},shear_2_{fu},torque_{mu},\
         bending_1_{mu},bending_2_{mu}\n"
    );
    let cell = |v: Option<f64>| v.map_or(String::new(), |v| format!("{v}"));
    for s in &out.stations {
        let k = s.forces;
        let row = [
            Some(units.to_display(Quantity::Length, s.distance)),
            Some(units.to_display(Quantity::Length, s.point[0])),
            Some(units.to_display(Quantity::Length, s.point[1])),
            Some(units.to_display(Quantity::Length, s.point[2])),
            k.map(|k| units.to_display(Quantity::Force, k.axial)),
            k.map(|k| units.to_display(Quantity::Force, k.shear_1)),
            k.and_then(|k| k.shear_2)
                .map(|v| units.to_display(Quantity::Force, v)),
            k.and_then(|k| k.torque)
                .map(|v| units.to_display(Quantity::Moment, v)),
            k.and_then(|k| k.bending_1)
                .map(|v| units.to_display(Quantity::Moment, v)),
            k.map(|k| units.to_display(Quantity::Moment, k.bending_2)),
        ];
        let line: Vec<String> = row.into_iter().map(cell).collect();
        text.push_str(&line.join(","));
        text.push('\n');
    }
    text
}

/// CSV text of a path graph: distance, the point, the value, and whether the point is just
/// outside the part. A gap is an empty value cell.
pub fn path_csv(out: &PathOutput, units: DisplayUnits) -> String {
    let l = units.unit_label(Quantity::Length);
    let unit = field_unit(out.field, units);
    let name = out.field.key();
    let head = if unit.is_empty() {
        name.to_owned()
    } else {
        format!("{name}_{unit}")
    };
    let mut text = format!("distance_{l},x_{l},y_{l},z_{l},{head},near_boundary\n");
    for s in &out.samples {
        let len = |v: f64| format!("{}", units.to_display(Quantity::Length, v));
        let (value, near) = match s.value {
            Some(v) => (
                format!("{}", field_value(out.field, units, v.value)),
                (!v.inside).to_string(),
            ),
            None => (String::new(), String::new()),
        };
        text.push_str(&format!(
            "{},{},{},{},{value},{near}\n",
            len(s.distance),
            len(s.point[0]),
            len(s.point[1]),
            len(s.point[2]),
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::results_sampling::PointValue;
    use simplesim_core::section_forces::SectionForces;

    fn forces(axial: f64, shear: f64, moment: f64) -> SectionForces {
        SectionForces {
            area: 1.0,
            centroid: [0.0; 3],
            normal: [1.0, 0.0, 0.0],
            axis_1: [0.0, 1.0, 0.0],
            axis_2: [0.0, 0.0, 1.0],
            axial,
            shear_1: 0.0,
            shear_2: Some(shear),
            torque: Some(0.0),
            bending_1: Some(moment),
            bending_2: 0.0,
        }
    }

    fn output() -> SectionOutput {
        let station = |d: f64, f: Option<SectionForces>| SectionStation {
            distance: d,
            point: [d, 0.0, 0.0],
            forces: f,
        };
        SectionOutput {
            stations: vec![
                station(0.0, Some(forces(1.0, 1000.0, 200_000.0))),
                station(100.0, None),
                station(200.0, Some(forces(2.0, 1000.0, 0.0))),
            ],
            two_d: false,
            per_mm: false,
        }
    }

    #[test]
    fn edge_lists_are_read_in_plain_english() {
        assert_eq!(
            parse_edges("3, 4 ;7").unwrap(),
            vec![EdgeId(3), EdgeId(4), EdgeId(7)]
        );
        assert!(parse_edges("3, x").unwrap_err().contains("'x'"));
        assert!(parse_edges("  ").unwrap_err().contains("edge numbers"));
    }

    #[test]
    fn a_station_without_a_cut_is_a_gap_never_zero() {
        let graphs = section_graphs(&output(), DisplayUnits::MmNMpa);
        assert_eq!(graphs.len(), 4);
        let shear = &graphs[0];
        assert_eq!(shear.series.len(), 2);
        let v2 = &shear.series[1];
        assert_eq!(v2.points[0], Some([0.0, 1000.0]));
        assert_eq!(v2.points[1], None);
        assert_eq!(v2.points[2], Some([200.0, 1000.0]));
        let csv = section_csv(&output(), DisplayUnits::MmNMpa);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 4);
        // The station with no cut has empty cells after its position.
        assert_eq!(lines[2], "100,100,0,0,,,,,,");
        assert!(lines[1].starts_with("0,0,0,0,1,0,1000,0,200000,0"));
    }

    #[test]
    fn values_are_shown_in_display_units() {
        let g = section_graphs(&output(), DisplayUnits::Si);
        // 200 mm = 0.2 m; 200 000 N·mm = 200 N·m.
        assert_eq!(g[1].series[0].points[0], Some([0.0, 200.0]));
        assert_eq!(g[1].series[0].points[2], Some([0.2, 0.0]));
        assert!(g[1].y_label.contains("N·m"));
        assert!(section_csv(&output(), DisplayUnits::Si).starts_with("distance_m,"));
    }

    #[test]
    fn a_2d_diagram_has_no_torque_graph() {
        let mut out = output();
        out.two_d = true;
        out.per_mm = true;
        let g = section_graphs(&out, DisplayUnits::MmNMpa);
        assert_eq!(g.len(), 3);
        assert!(g[0].y_label.contains("per mm"));
    }

    #[test]
    fn a_path_keeps_gaps_and_marks_points_just_outside() {
        let sample = |d: f64, v: Option<(f64, bool)>| PathSample {
            distance: d,
            point: [d, 0.0, 0.0],
            value: v.map(|(value, inside)| PointValue { value, inside }),
        };
        let out = PathOutput {
            field: ResultField::VonMises,
            samples: vec![
                sample(0.0, Some((100.0, true))),
                sample(5.0, Some((90.0, false))),
                sample(10.0, None),
            ],
        };
        let g = path_graph(&out, DisplayUnits::MmNMpa);
        let s = &g.series[0];
        assert_eq!(s.points[2], None);
        assert_eq!(s.near_boundary, vec![false, true, false]);
        assert!(g.y_label.contains("MPa"));
        let csv = path_csv(&out, DisplayUnits::MmNMpa);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[1], "0,0,0,0,100,false");
        assert_eq!(lines[2], "5,5,0,0,90,true");
        assert_eq!(lines[3], "10,10,0,0,,");
    }
}
