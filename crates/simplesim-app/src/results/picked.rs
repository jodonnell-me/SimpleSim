//! Picked points: the user clicks the model to probe a value, presses "Keep this point",
//! and the point joins a table (number, X Y Z, the shown plot's value, displacement) that
//! can be copied, exported as CSV or cleared.
//!
//! The point's place is kept, and for shells and beams what was clicked (see
//! [`super::picked_thin`]). The values are read from the shown results each time, so after
//! a re-run the table holds the new numbers at the same places. A point the new
//! mesh does not reach reads "outside the part"; a point just outside (on a curved face)
//! reads its nearest element's value and says so. Nothing is saved with the project.

use simplesim_core::results_sampling::Locator;
use simplesim_core::run::{Point, RunResults};
use simplesim_core::stress::FosCriterion;
use simplesim_core::units::{DisplayUnits, Quantity};

use super::component::ComponentPlot;
use super::picked_thin::{self, On};
use super::plots::{self, Plot};
use super::thin_draw::{Drawn, NOISE};

/// What the table is read for.
pub struct Shown<'a> {
    /// The shown plot.
    pub plot: Plot,
    /// The criterion of the factor of safety.
    pub criterion: FosCriterion,
    /// The component of the component plot.
    pub component: Option<&'a ComponentPlot>,
    /// For a run with shells or beams: the drawing of the whole study.
    pub drawn: Option<&'a Drawn>,
}

/// The kept points of this session (a view setting, not saved).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PickedPoints {
    points: Vec<Point>,
    on: Vec<On>,
}

impl PickedPoints {
    /// Keeps a point (mm). The same place twice is kept once. Returns its number (from 1).
    pub fn keep(&mut self, point: Point) -> usize {
        self.keep_on(point, On::Solid)
    }

    /// Keeps a point (mm) and what it is on.
    pub fn keep_on(&mut self, point: Point, on: On) -> usize {
        let kept = self.points.iter().zip(&self.on);
        if let Some(i) = kept.into_iter().position(|(p, o)| (*p, *o) == (point, on)) {
            return i + 1;
        }
        self.points.push(point);
        self.on.push(on);
        self.points.len()
    }

    /// Forgets every point.
    pub fn clear(&mut self) {
        self.points.clear();
        self.on.clear();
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
    /// The shown plot's value there, or `None` when the plot has no value to give (the
    /// mesh quality plot is per element, or a strain plot on a run without strain).
    pub value: Option<f64>,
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
    /// True when the results are those of a fine model: they reach only its area.
    pub fine_area: bool,
}

impl Row {
    /// What the results do not reach past, in words.
    fn outside(&self) -> &'static str {
        if self.fine_area {
            "outside the fine area"
        } else {
            "outside the part"
        }
    }

    /// The note of the row.
    fn note(&self) -> &'static str {
        match &self.reading {
            None => NOT_REACHED,
            Some(r) if r.inside && self.fine_area => FROM_FINE,
            Some(r) if r.inside => "",
            Some(_) if self.fine_area => JUST_OUTSIDE_FINE,
            Some(_) => JUST_OUTSIDE,
        }
    }
}

/// The cell text for a plot with no value at a point.
pub const NO_VALUE: &str = "no value for this plot";
/// The note of a point just outside the part.
pub const JUST_OUTSIDE: &str = "just outside the part: value from the nearest element";
/// The note of a point just outside the area of a fine model.
pub const JUST_OUTSIDE_FINE: &str =
    "just outside the fine area: value of the fine model's nearest element";
/// The note of a point read in the results of a fine model.
pub const FROM_FINE: &str = "from the fine model";
/// The note of a point the results do not reach.
pub const NOT_REACHED: &str = "The results do not reach this point.";

/// Reads every point in the shown results. Every kept point has a row: a plot that has no
/// value (mesh quality, strain on a run without strain) still lists the point and its
/// displacement, with the value cell saying so.
pub fn rows(
    points: &PickedPoints,
    results: &RunResults,
    shown: &Shown<'_>,
    fine_area: bool,
) -> Vec<Row> {
    let plot = shown.plot;
    let data = plots::plot_data_with(results, plot, shown.criterion, shown.component);
    let displacement = results.displacement_magnitude();
    let locator = Locator::new(&results.mesh, &results.dimension);
    // Mesh quality and error are one value per element; a nodal one is not a value at a point.
    let per_element = plot == Plot::MeshQuality || plot == Plot::ErrorEstimate;
    // As on the screen: what is left of the arithmetic reads 0.
    let largest = (shown.drawn).map_or(0.0, |d| d.data.min.abs().max(d.data.max.abs()));
    let tidy = |v: f64| {
        if plot != Plot::FactorOfSafety && v.abs() <= NOISE * largest {
            0.0
        } else {
            v
        }
    };
    (points.points.iter().zip(&points.on))
        .enumerate()
        .map(|(i, (&point, &on))| {
            let mut point = point;
            let reading = if on == On::Solid {
                locator.locate(point).map(|loc| Reading {
                    value: match &data {
                        Some(d) if !per_element => Some(tidy(loc.value(&d.values))),
                        _ => None,
                    },
                    displacement: loc.value(&displacement),
                    inside: loc.inside,
                })
            } else {
                let found = (shown.drawn).and_then(|d| picked_thin::read(results, d, on));
                found.map(|f| {
                    point = f.point;
                    Reading {
                        value: (!per_element && f.value.is_finite()).then_some(f.value),
                        displacement: f.displacement,
                        inside: f.inside,
                    }
                })
            };
            Row {
                number: i + 1,
                point,
                fine_area,
                reading,
            }
        })
        .collect()
}

/// A number with three significant figures, trailing zeros dropped, the same rule for
/// every row: 0.0154 reads "0.0154", 12.3456 reads "12.3", 1234.5 reads "1230" (never
/// rounded to zero: below 1e-4 or from 1e6 it is written in scientific notation).
pub fn sig3(value: f64) -> String {
    if !value.is_finite() {
        return "-".into();
    }
    if value == 0.0 {
        return "0".into();
    }
    let a = value.abs();
    if !(1.0e-4..1.0e6).contains(&a) {
        let text = format!("{value:.2e}");
        return match text.split_once('e') {
            Some((m, e)) => format!("{}e{e}", trim_zeros(m)),
            None => text,
        };
    }
    let magnitude = a.log10().floor() as i32;
    let decimals = (2 - magnitude).max(0) as usize;
    let rounded = format!("{value:.decimals$}");
    if decimals == 0 {
        // 1234.5 to three figures is 1230 (round the digits, keep the size).
        let scale = 10f64.powi(magnitude - 2);
        return format!("{}", (value / scale).round() * scale);
    }
    trim_zeros(&rounded)
}

/// Removes trailing zeros after a decimal point ("1.50" gives "1.5", "2.00" gives "2").
fn trim_zeros(text: &str) -> String {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text.to_string()
    }
}

/// The cell texts of a row in display units: number, X, Y, Z, value, displacement, note.
/// Numbers use [`sig3`], so a value that is not zero never reads "0".
pub fn cells(row: &Row, plot: Plot, units: DisplayUnits) -> [String; 7] {
    let length = |v: f64| sig3(units.to_display(Quantity::Length, v));
    let [x, y, z] = row.point.map(length);
    let unit = units.unit_label(Quantity::Length);
    match &row.reading {
        Some(r) => [
            row.number.to_string(),
            x,
            y,
            z,
            match r.value {
                Some(v) => plots::value_text(plot, v),
                None => NO_VALUE.to_string(),
            },
            format!("{} {unit}", length(r.displacement)),
            row.note().to_string(),
        ],
        None => [
            row.number.to_string(),
            x,
            y,
            z,
            row.outside().to_string(),
            row.outside().to_string(),
            row.note().to_string(),
        ],
    }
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
        format!("{}{unit}", plot.label()),
        format!("Displacement ({len})"),
        "Note".into(),
    ]
}

/// The table as CSV text: titles, then a row per point with full-precision numbers (the
/// shortest text that reads back as the same number), so nothing is rounded away. The last
/// two columns say whether the point is inside the part and repeat the note.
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
    head.push("Note".into());
    text.push_str(&head.join(","));
    text.push('\n');
    let len = |v: f64| units.to_display(Quantity::Length, v);
    for row in rows {
        let [x, y, z] = row.point.map(len);
        let (value, disp, inside, note) = match &row.reading {
            Some(r) => (
                r.value.map(|v| format!("{v:e}")).unwrap_or_default(),
                format!("{:e}", len(r.displacement)),
                match (r.inside, row.fine_area) {
                    (true, _) => "yes",
                    // Just outside the fine area: it can well be inside the part.
                    (false, true) => "",
                    (false, false) => "no",
                },
                if r.value.is_none() {
                    NO_VALUE
                } else {
                    row.note()
                },
            ),
            // For a fine model the point can well be inside the part.
            None if row.fine_area => (String::new(), String::new(), "", row.outside()),
            None => (String::new(), String::new(), "outside", NOT_REACHED),
        };
        text.push_str(&format!(
            "{},{x:e},{y:e},{z:e},{value},{disp},{inside},{}\n",
            row.number,
            quote(note)
        ));
    }
    text
}

/// The table as tab-separated text for pasting into a spreadsheet, with the note column.
pub fn copy_text(rows: &[Row], plot: Plot, units: DisplayUnits) -> String {
    let mut lines = vec![titles(plot, units).join("\t")];
    for row in rows {
        lines.push(cells(row, plot, units).join("\t"));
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
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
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

    fn rows(
        points: &PickedPoints,
        results: &RunResults,
        plot: Plot,
        criterion: FosCriterion,
        fine_area: bool,
    ) -> Vec<Row> {
        let shown = Shown {
            plot,
            criterion,
            component: None,
            drawn: None,
        };
        super::rows(points, results, &shown, fine_area)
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
        let rows = rows(&kept, &r, Plot::VonMises, FosCriterion::VonMises, false);
        let reading = rows[0].reading.as_ref().unwrap();
        // Von Mises = 1 * x + 2 * y + 3 * z (corner values 0, 10, 20, 30 at 10 mm):
        // 2 + 6 + 3 = 11 MPa; displacement = x/10 + 2 y/10 + 3 z/10 = 1.1 mm.
        let value = reading.value.unwrap();
        assert!((value - 11.0).abs() < 1e-9, "{value}");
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
        let first = rows(&kept, &r, Plot::VonMises, FosCriterion::VonMises, false);
        r.von_mises = vec![0.0, 20.0, 40.0, 60.0];
        let second = rows(&kept, &r, Plot::VonMises, FosCriterion::VonMises, false);
        let v = |rows: &[Row]| rows[0].reading.as_ref().unwrap().value.unwrap();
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
        let rows = rows(&kept, &r, Plot::VonMises, FosCriterion::VonMises, false);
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
            "#,X (mm),Y (mm),Z (mm),Von Mises stress (MPa),Displacement (mm),Inside the part,Note"
        );
        assert_eq!(lines.next().unwrap(), "1,2.54e1,0e0,0e0,1e-4,2e-5,yes,");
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
        let rows = rows(&kept, &r, Plot::StrainX, FosCriterion::VonMises, false);
        let text = copy_text(&rows, Plot::StrainX, DisplayUnits::MmNMpa);
        let second = text.lines().nth(1).unwrap();
        assert_eq!(second.split('\t').nth(4), Some("3e-4"));
        assert_eq!(text.lines().count(), 2);
        assert_eq!(
            text.lines().next().unwrap().split('\t').count(),
            7,
            "the note column"
        );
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

    #[test]
    fn a_plot_with_no_value_still_lists_the_points_and_their_displacement() {
        let mut kept = PickedPoints::default();
        kept.keep([2.0, 3.0, 1.0]);
        let r = tet_results();
        // Mesh quality is per element; a run without strain has no strain plots.
        for plot in [Plot::MeshQuality, Plot::StrainX] {
            let mut run = r.clone();
            run.strain.clear();
            let rows = rows(&kept, &run, plot, FosCriterion::VonMises, false);
            assert_eq!(rows.len(), 1, "{plot:?}");
            let reading = rows[0].reading.as_ref().unwrap();
            assert_eq!(reading.value, None);
            let c = cells(&rows[0], plot, DisplayUnits::MmNMpa);
            assert_eq!(c[4], NO_VALUE);
            assert_eq!(c[5], "1.1 mm", "the displacement is still read");
            let text = copy_text(&rows, plot, DisplayUnits::MmNMpa);
            assert!(text.contains(NO_VALUE), "{text}");
            let file = csv(&rows, plot, DisplayUnits::MmNMpa);
            assert!(
                file.lines()
                    .nth(1)
                    .unwrap()
                    .ends_with(&format!("yes,{NO_VALUE}")),
                "{file}"
            );
        }
    }

    #[test]
    fn a_point_just_outside_says_so_in_the_row_the_copy_and_the_file() {
        let row = Row {
            number: 1,
            point: [1.0, 2.0, 3.0],
            reading: Some(Reading {
                value: Some(5.0),
                displacement: 0.0154,
                inside: false,
            }),
            fine_area: false,
        };
        let c = cells(&row, Plot::VonMises, DisplayUnits::MmNMpa);
        assert_eq!(c[6], JUST_OUTSIDE);
        assert!(
            copy_text(
                std::slice::from_ref(&row),
                Plot::VonMises,
                DisplayUnits::MmNMpa
            )
            .contains(JUST_OUTSIDE)
        );
        assert!(csv(&[row], Plot::VonMises, DisplayUnits::MmNMpa).contains(JUST_OUTSIDE));
    }

    #[test]
    fn a_fine_model_never_says_that_a_point_is_outside_the_part() {
        let mut kept = PickedPoints::default();
        kept.keep([1.0, 1.0, 1.0]);
        kept.keep([500.0, 0.0, 0.0]);
        let plot = Plot::VonMises;
        let rows = rows(&kept, &tet_results(), plot, FosCriterion::VonMises, true);
        let units = DisplayUnits::MmNMpa;
        for text in [copy_text(&rows, plot, units), csv(&rows, plot, units)] {
            assert!(text.contains(FROM_FINE), "{text}");
            assert!(text.contains("outside the fine area"), "{text}");
            assert!(!text.contains("outside the part"), "{text}");
        }
    }

    #[test]
    fn numbers_have_three_significant_figures_in_every_row() {
        for (value, text) in [
            (0.0154, "0.0154"),
            (0.0154321, "0.0154"),
            (0.02, "0.02"),
            (12.3456, "12.3"),
            (1.5, "1.5"),
            (123.456, "123"),
            (1234.5, "1230"),
            (0.0, "0"),
            (2.0e-5, "2e-5"),
            (1.236e-7, "1.24e-7"),
            (-0.0154, "-0.0154"),
        ] {
            assert_eq!(sig3(value), text, "{value}");
        }
        // Never zero for a value that is not zero.
        for v in [1e-30, -3e-12, 4.9e-5, 0.00011] {
            assert_ne!(sig3(v), "0", "{v}");
        }
    }
}
