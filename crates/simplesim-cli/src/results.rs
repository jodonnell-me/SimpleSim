//! `simplesim-cli results`: meshes and solves a study, then prints results at points,
//! along a path, the section forces between two points or the hot spots (issue #156).
//! Views only: the project file is not changed. Units: mm, N, N·mm, MPa.

use simplesim_core::hot_spots::{Extreme, hot_spots};
use simplesim_core::model::Dimension;
use simplesim_core::results_sampling::{
    PathSpec, PointValue, ResultField, sample_path, sample_points,
};
use simplesim_core::run::{Point, RunResults};
use simplesim_core::section_forces::section_forces;
use std::fmt::Write as _;

/// One query of the `results` command.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Query {
    /// `point:X,Y,Z`.
    Point(Point),
    /// `path:X,Y,Z:X,Y,Z[:X,Y,Z ...]`: a line, or a chain of straight pieces.
    Path(Vec<Point>),
    /// `section:X,Y,Z:X,Y,Z`.
    Section(Point, Point),
    /// `hot-spots`.
    HotSpots,
}

fn parse_point(text: &str) -> Result<Point, String> {
    let parts: Vec<&str> = text.split(',').collect();
    let bad = || format!("'{text}' is not a point. Write it as X,Y,Z in mm, e.g. 100,10,5.");
    let [x, y, z] = parts.as_slice() else {
        return Err(bad());
    };
    let n = |s: &str| {
        s.trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(bad)
    };
    Ok([n(x)?, n(y)?, n(z)?])
}

impl Query {
    /// Reads one query word.
    pub(crate) fn parse(word: &str) -> Result<Self, String> {
        if word == "hot-spots" {
            return Ok(Self::HotSpots);
        }
        let (kind, rest) = word.split_once(':').ok_or_else(|| {
            format!(
                "Unknown query '{word}'. Use point:X,Y,Z, path:X,Y,Z:X,Y,Z, \
                 section:X,Y,Z:X,Y,Z or hot-spots."
            )
        })?;
        let points = rest
            .split(':')
            .map(parse_point)
            .collect::<Result<Vec<_>, _>>()?;
        match (kind, points.as_slice()) {
            ("point", [p]) => Ok(Self::Point(*p)),
            ("path", pts) if pts.len() >= 2 => Ok(Self::Path(pts.to_vec())),
            ("section", [a, b]) => Ok(Self::Section(*a, *b)),
            ("point", _) => Err("point: needs one point, e.g. point:100,10,5".into()),
            ("path", _) => Err("path: needs at least two points, e.g. path:0,10,5:100,10,5".into()),
            ("section", _) => Err("section: needs two points, e.g. section:0,10,5:100,10,5".into()),
            _ => Err(format!(
                "Unknown query '{kind}'. Use point, path, section or hot-spots."
            )),
        }
    }
}

fn value_text(field: ResultField, v: f64) -> String {
    let unit = match field.quantity() {
        Some(simplesim_core::Quantity::Length) => " mm",
        Some(_) => " MPa",
        None => "",
    };
    if v.is_infinite() {
        "no limit (no stress here)".into()
    } else {
        format!("{v:.6e}{unit}")
    }
}

/// A sampled value, "outside the part", or the value with "(just outside the part, value
/// taken from the nearest element)".
fn sampled_text(field: ResultField, v: Option<PointValue>) -> String {
    match v {
        None => "outside the part".into(),
        Some(v) if v.inside => value_text(field, v.value),
        Some(v) => format!(
            "{} (just outside the part, value taken from the nearest element)",
            value_text(field, v.value)
        ),
    }
}

fn point_text(p: Point) -> String {
    format!("({:.4}, {:.4}, {:.4}) mm", p[0], p[1], p[2])
}

/// The text the `results` command prints for one query.
pub(crate) fn query_text(
    results: &RunResults,
    field: ResultField,
    count: Option<usize>,
    query: &Query,
) -> Result<String, String> {
    let mut text = String::new();
    match query {
        Query::Point(p) => {
            let v = sample_points(results, field, &[*p])?;
            let shown = sampled_text(field, v[0]);
            let _ = writeln!(text, "{} at {}: {shown}", field.label(), point_text(*p));
        }
        Query::Path(points) => {
            let count = count.unwrap_or(50);
            let spec = if points.len() == 2 {
                PathSpec::Line {
                    a: points[0],
                    b: points[1],
                    count,
                }
            } else {
                PathSpec::Polyline {
                    points: points.clone(),
                    count,
                }
            };
            let samples = sample_path(results, field, &spec)?;
            let _ = writeln!(
                text,
                "{} along the path ({} points)",
                field.label(),
                samples.len()
            );
            let _ = writeln!(text, "distance (mm)\tx (mm)\ty (mm)\tz (mm)\tvalue");
            for s in samples {
                let v = sampled_text(field, s.value);
                let _ = writeln!(
                    text,
                    "{:.4}\t{:.4}\t{:.4}\t{:.4}\t{v}",
                    s.distance, s.point[0], s.point[1], s.point[2]
                );
            }
        }
        Query::Section(a, b) => {
            let stations = section_forces(results, *a, *b, count.unwrap_or(11))?;
            let per_mm = matches!(results.dimension, Dimension::PlaneStrain);
            let _ = writeln!(
                text,
                "Section forces from {} to {}{}",
                point_text(*a),
                point_text(*b),
                if per_mm {
                    " (per 1 mm of thickness)"
                } else {
                    ""
                }
            );
            if let Some(f) = stations.iter().find_map(|s| s.forces) {
                let axis = |v: Point| format!("({:.4}, {:.4}, {:.4})", v[0], v[1], v[2]);
                let _ = writeln!(
                    text,
                    "Axes: along {}, axis 1 {}, axis 2 {}",
                    axis(f.normal),
                    axis(f.axis_1),
                    axis(f.axis_2)
                );
            }
            let _ = writeln!(
                text,
                "distance (mm)\taxial (N)\tshear 1 (N)\tshear 2 (N)\ttorque (N·mm)\tbending 1 (N·mm)\tbending 2 (N·mm)"
            );
            let opt = |v: Option<f64>| v.map_or("-".to_string(), |v| format!("{v:.6e}"));
            for s in stations {
                match s.forces {
                    Some(f) => {
                        let _ = writeln!(
                            text,
                            "{:.4}\t{:.6e}\t{:.6e}\t{}\t{}\t{}\t{:.6e}",
                            s.distance,
                            f.axial,
                            f.shear_1,
                            opt(f.shear_2),
                            opt(f.torque),
                            opt(f.bending_1),
                            f.bending_2
                        );
                    }
                    None => {
                        let _ =
                            writeln!(text, "{:.4}\tthe cut does not cross the part", s.distance);
                    }
                }
            }
        }
        Query::HotSpots => {
            let values = field.values(results)?;
            let extreme = if field == ResultField::FactorOfSafety {
                Extreme::Smallest
            } else {
                Extreme::Largest
            };
            let spots = hot_spots(&results.mesh, &values, count.unwrap_or(5), None, extreme)?;
            let _ = writeln!(
                text,
                "Hot spots of {} ({} first, at least 5 % of the part size apart)",
                field.label(),
                if extreme == Extreme::Smallest {
                    "lowest"
                } else {
                    "highest"
                }
            );
            for (k, h) in spots.iter().enumerate() {
                let near = match (h.face, h.edge) {
                    (Some(f), _) => format!("face {}", f.0),
                    (_, Some(e)) => format!("edge {}", e.0),
                    _ => "no face".into(),
                };
                let _ = writeln!(
                    text,
                    "{}. {} at {}, near {near} ({:.4} mm away)",
                    k + 1,
                    value_text(field, h.value),
                    point_text(h.point),
                    h.distance_to_boundary
                );
            }
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn queries_parse_and_bad_ones_say_why() {
        assert_eq!(
            Query::parse("point:1,2,3").unwrap(),
            Query::Point([1.0, 2.0, 3.0])
        );
        assert_eq!(
            Query::parse("section:0,0,0:10,0,0").unwrap(),
            Query::Section([0.0; 3], [10.0, 0.0, 0.0])
        );
        assert_eq!(
            Query::parse("path:0,0,0:1,0,0:1,1,0").unwrap(),
            Query::Path(vec![[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]])
        );
        assert_eq!(Query::parse("hot-spots").unwrap(), Query::HotSpots);
        assert!(Query::parse("point:1,2").unwrap_err().contains("X,Y,Z"));
        assert!(
            Query::parse("section:1,2,3")
                .unwrap_err()
                .contains("two points")
        );
        assert!(
            Query::parse("cut:1,2,3")
                .unwrap_err()
                .contains("Unknown query")
        );
        assert!(Query::parse("bogus").unwrap_err().contains("Unknown query"));
    }
}
