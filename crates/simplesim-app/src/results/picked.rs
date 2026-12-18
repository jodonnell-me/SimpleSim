//! Picked points: the user clicks the model to probe a value, presses "Keep this point",
//! and the point joins a table (number, X Y Z, the shown plot's value, displacement) that
//! can be copied, exported as CSV or cleared.
//!
//! Only the point's place is kept. The values are read from the shown results each time,
//! so after a re-run the table holds the new numbers at the same places. A point the new
//! mesh does not reach reads "outside the part"; a point just outside (on a curved face)
//! reads its nearest element's value and says so. Nothing is saved with the project.

use simplesim_core::results_sampling::Locator;
use simplesim_core::run::{Point, RunResults};
use simplesim_core::stress::FosCriterion;
use simplesim_core::units::{DisplayUnits, Quantity};

use super::plots::{self, Plot};

/// The kept points of this session (a view setting, not saved).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PickedPoints {
    points: Vec<Point>,
}

impl PickedPoints {
    /// Keeps a point (mm). The same place twice is kept once. Returns its number (from 1).
    pub fn keep(&mut self, point: Point) -> usize {
        if let Some(i) = self.points.iter().position(|p| *p == point) {
            return i + 1;
        }
        self.points.push(point);
        self.points.len()
    }

    /// Forgets every point.
    pub fn clear(&mut self) {
        self.points.clear();
    }

    /// The kept points.
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// True when no point is kept.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}

/// What a kept point reads in the shown results.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// The shown plot's value there.
    pub value: f64,
    /// Total displacement there (mm).
    pub displacement: f64,
    /// False when the point is just outside the part and the nearest element was read.
    pub inside: bool,
}

/// One row of the table.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Number from 1.
    pub number: usize,
    /// Where (mm).
    pub point: Point,
    /// The reading, or `None` when the results do not reach the point.
    pub reading: Option<Reading>,
}

/// Reads every point in the shown results. `None` when the plot is not available.
pub fn rows(
    points: &PickedPoints,
    results: &RunResults,
    plot: Plot,
    criterion: FosCriterion,
) -> Option<Vec<Row>> {
    let data = plots::plot_data(results, plot, criterion)?;
    let displacement = results.displacement_magnitude();
    let locator = Locator::new(&results.mesh, &results.dimension);
    Some(
        points
            .points()
            .iter()
            .enumerate()
            .map(|(i, &point)| Row {
                number: i + 1,
                point,
                reading: locator.locate(point).map(|loc| Reading {
                    value: loc.value(&data.values),
                    displacement: loc.value(&displacement),
                    inside: loc.inside,
                }),
            })
            .collect(),
    )
}

/// The cell texts of a row in display units: number, X, Y, Z, value, displacement, note.
/// A value that is not zero never reads "0" (see [`plots::format_value`]).
pub fn cells(row: &Row, plot: Plot, units: DisplayUnits) -> [String; 7] {
    let length = |v: f64| plots::format_value(units.to_display(Quantity::Length, v));
    let [x, y, z] = row.point.map(length);
    match &row.reading {
        Some(r) => [
            row.number.to_string(),
            x,
            y,
            z,
            plots::value_text(plot, r.value),
            format!(
                "{} {}",
                length(r.displacement),
                units.unit_label(Quantity::Length)
            ),
            if r.inside {
                String::new()
            } else {
                "just outside the part: nearest element".to_string()
            },
        ],
        None => [
            row.number.to_string(),
            x,
            y,
            z,
            "outside the part".to_string(),
            "outside the part".to_string(),
            "The results do not reach this point.".to_string(),
        ],
    }
}

/// The value column's title: the plot's name with its unit ("Von Mises stress (MPa)"); a
/// strain has no unit, so it reads "Strain in X (εx)".
fn plot_title(plot: Plot, unit: &str) -> String {
    format!("{}{unit}", plot.label())
}

/// The column titles, with the plot and the display length unit.
pub fn titles(plot: Plot, units: DisplayUnits) -> [String; 7] {
    let len = units.unit_label(Quantity::Length);
    let unit = if plot.unit().is_empty() {
        String::new()
    } else {
        format!(" ({})", plot.unit())
    };
    [
        "#".into(),
        format!("X ({len})"),
        format!("Y ({len})"),
        format!("Z ({len})"),
        // The legend title already carries the unit, for example "Von Mises stress (MPa)".
        plot_title(plot, &unit),
        format!("Displacement ({len})"),
        "Note".into(),
    ]
}

/// The table as CSV text: titles, then a row per point with full-precision numbers (the
/// shortest text that reads back as the same number), so nothing is rounded away.
pub fn csv(rows: &[Row], plot: Plot, units: DisplayUnits) -> String {
    let quote = |s: &str| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let mut text = String::new();
    let t = titles(plot, units);
    let mut head: Vec<String> = t[..6].iter().map(|s| quote(s)).collect();
    head.push("Inside the part".into());
    text.push_str(&head.join(","));
    text.push('\n');
    let len = |v: f64| units.to_display(Quantity::Length, v);
    for row in rows {
        let [x, y, z] = row.point.map(len);
        let (value, disp, inside) = match &row.reading {
            Some(r) => (
                format!("{:e}", r.value),
                format!("{:e}", len(r.displacement)),
                if r.inside { "yes" } else { "no" },
            ),
            None => (String::new(), String::new(), "outside"),
        };
        text.push_str(&format!(
            "{},{x:e},{y:e},{z:e},{value},{disp},{inside}\n",
            row.number
        ));
    }
    text
}

/// The table as tab-separated text for pasting into a spreadsheet.
pub fn copy_text(rows: &[Row], plot: Plot, units: DisplayUnits) -> String {
    let mut lines = vec![titles(plot, units)[..6].join("\t")];
    for row in rows {
        lines.push(cells(row, plot, units)[..6].join("\t"));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::Dimension;
    use simplesim_core::run::{FeMesh, SolveChecks};
    use std::sync::Arc;

    /// One tet with corners at the origin and 10 mm along each axis. Von Mises is
    /// 0, 10, 20, 30 MPa at the corners (linear: 1 MPa per mm along each axis), and the
    /// displacement is 0, 1, 2, 3 mm along X at those corners.
    fn tet_results() -> RunResults {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [0.0, 10.0, 0.0],
            [0.0, 0.0, 10.0],
        ];
        RunResults {
            study: simplesim_core::StudyId(1),
            dimension: Dimension::Solid3d,
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh {
                nodes,
                tets: vec![[0, 1, 2, 3]],
                ..Default::default()
            }),
            displacement: vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]],
            stress: vec![[0.0; 6]; 4],
            strain: vec![[0.0; 6]; 4],
            reactions: vec![],
            von_mises: vec![0.0, 10.0, 20.0, 30.0],
            yield_strength: Some(250.0),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    #[test]
    fn a_kept_point_reads_the_linear_field_at_its_place() {
        let mut kept = PickedPoints::default();
        assert_eq!(kept.keep([2.0, 3.0, 1.0]), 1);
        assert_eq!(
            kept.keep([2.0, 3.0, 1.0]),
            1,
            "the same place twice is kept once"
        );
        let r = tet_results();
        let rows = rows(&kept, &r, Plot::VonMises, FosCriterion::VonMises).unwrap();
        let reading = rows[0].reading.as_ref().unwrap();
        // Von Mises = 1 * x + 2 * y + 3 * z (corner values 0, 10, 20, 30 at 10 mm):
        // 2 + 6 + 3 = 11 MPa; displacement = x/10 + 2 y/10 + 3 z/10 = 1.1 mm.
        assert!((reading.value - 11.0).abs() < 1e-9, "{}", reading.value);
        assert!(
            (reading.displacement - 1.1).abs() < 1e-9,
            "{}",
            reading.displacement
        );
        assert!(reading.inside);
    }

    #[test]
    fn values_refresh_after_a_re_run_and_a_point_outside_says_so() {
        let mut kept = PickedPoints::default();
        kept.keep([2.0, 3.0, 1.0]);
        kept.keep([500.0, 0.0, 0.0]);
        let mut r = tet_results();
        let first = rows(&kept, &r, Plot::VonMises, FosCriterion::VonMises).unwrap();
        r.von_mises = vec![0.0, 20.0, 40.0, 60.0];
        let second = rows(&kept, &r, Plot::VonMises, FosCriterion::VonMises).unwrap();
        let v = |rows: &[Row]| rows[0].reading.as_ref().unwrap().value;
        assert!(
            (v(&second) - 2.0 * v(&first)).abs() < 1e-9,
            "doubled stress, doubled value"
        );
        assert_eq!(second[1].reading, None, "500 mm away is outside the part");
        let c = cells(&second[1], Plot::VonMises, DisplayUnits::MmNMpa);
        assert_eq!(c[4], "outside the part");
    }

    #[test]
    fn cells_and_csv_use_display_units_and_never_round_a_value_to_zero() {
        let mut kept = PickedPoints::default();
        kept.keep([25.4, 0.0, 0.0]);
        let mut r = tet_results();
        r.von_mises = vec![1.0e-4; 4];
        r.displacement = vec![[2.0e-5, 0.0, 0.0]; 4];
        r.mesh = Arc::new(FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [60.0, 0.0, 0.0],
                [0.0, 60.0, 0.0],
                [0.0, 0.0, 60.0],
            ],
            tets: vec![[0, 1, 2, 3]],
            ..Default::default()
        });
        let rows = rows(&kept, &r, Plot::VonMises, FosCriterion::VonMises).unwrap();
        let ips = cells(&rows[0], Plot::VonMises, DisplayUnits::Ips);
        assert_eq!(
            &ips[..4],
            ["1", "1", "0", "0"].map(String::from),
            "25.4 mm is 1 in"
        );
        assert_eq!(ips[4], "1e-4 MPa", "a tiny stress is not written 0");
        let text = csv(&rows, Plot::VonMises, DisplayUnits::MmNMpa);
        let mut lines = text.lines();
        assert_eq!(
            lines.next().unwrap(),
            "#,X (mm),Y (mm),Z (mm),Von Mises stress (MPa),Displacement (mm),Inside the part"
        );
        assert_eq!(lines.next().unwrap(), "1,2.54e1,0e0,0e0,1e-4,2e-5,yes");
        assert!(lines.next().is_none());
    }

    #[test]
    fn strain_has_no_unit_in_the_titles_and_copy_text_is_tab_separated() {
        let t = titles(Plot::StrainX, DisplayUnits::MmNMpa);
        assert_eq!(t[4], "Strain in X (εx)");
        let mut kept = PickedPoints::default();
        kept.keep([1.0, 1.0, 1.0]);
        let mut r = tet_results();
        r.strain = vec![[3.0e-4, 0.0, 0.0, 0.0, 0.0, 0.0]; 4];
        let rows = rows(&kept, &r, Plot::StrainX, FosCriterion::VonMises).unwrap();
        let text = copy_text(&rows, Plot::StrainX, DisplayUnits::MmNMpa);
        let second = text.lines().nth(1).unwrap();
        assert_eq!(second.split('\t').nth(4), Some("3e-4"));
        assert_eq!(text.lines().count(), 2);
    }

    #[test]
    fn clear_forgets_every_point() {
        let mut kept = PickedPoints::default();
        kept.keep([1.0, 2.0, 3.0]);
        kept.keep([4.0, 5.0, 6.0]);
        assert_eq!(kept.points().len(), 2);
        kept.clear();
        assert!(kept.is_empty());
    }
}
