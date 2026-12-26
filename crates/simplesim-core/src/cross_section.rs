//! Cross-sections of beams: a project list shared by the frames (file format version 12;
//! owner decisions 2026-12-23, `docs/UI.md`, 0.9.6).
//!
//! A beam has the local axes x (along it), y (the section's first axis, up in the small
//! picture) and z = x × y (its second axis; to the right when you look along the beam with y
//! up). Heights are along y, widths along z.
//!
//! The corners are sharp: the roundings of rolled and welded sections are left out.
//! Stiffness values (areas, area moments, torsion) are the solver's, not here.

use crate::ids::CrossSectionId;
use serde::{Deserialize, Serialize};

/// A named cross-section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrossSection {
    /// Id.
    pub id: CrossSectionId,
    /// Name.
    pub name: String,
    /// Its kind and sizes.
    pub shape: SectionShape,
}

/// The kind and sizes (mm) of a cross-section.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SectionShape {
    /// A solid round bar.
    RoundBar {
        /// Outside diameter.
        diameter: f64,
    },
    /// A round tube.
    RoundTube {
        /// Outside diameter.
        diameter: f64,
        /// Wall thickness.
        wall: f64,
    },
    /// A solid rectangle.
    Rectangle {
        /// Size along y.
        height: f64,
        /// Size along z.
        width: f64,
    },
    /// A rectangular tube; square when both sides are equal.
    RectangularTube {
        /// Outside size along y.
        height: f64,
        /// Outside size along z.
        width: f64,
        /// Wall thickness.
        wall: f64,
    },
    /// An I: two equal flanges along z, joined by a web along y.
    ISection {
        /// Total height.
        height: f64,
        /// Width of the flanges.
        width: f64,
        /// Thickness of the web.
        web: f64,
        /// Thickness of each flange.
        flange: f64,
    },
    /// A channel (U): a web along y, and two equal flanges from it towards +z.
    Channel {
        /// Total height.
        height: f64,
        /// Width of the flanges, the web included.
        width: f64,
        /// Thickness of the web.
        web: f64,
        /// Thickness of each flange.
        flange: f64,
    },
    /// An angle (L): one leg along y, and one from its lower end towards +z.
    Angle {
        /// Length of the leg along y, the other leg's thickness included.
        height: f64,
        /// Length of the leg along z, the other leg's thickness included.
        width: f64,
        /// Thickness of both legs.
        thickness: f64,
    },
    /// A T: a flange along z at the top (+y), and a web down from its middle.
    TSection {
        /// Total height, the flange included.
        height: f64,
        /// Width of the flange.
        width: f64,
        /// Thickness of the web.
        web: f64,
        /// Thickness of the flange.
        flange: f64,
    },
}

/// The outline of a cross-section as closed loops of (y, z) points in mm (the last point is
/// not the first one again). The beam's line goes through (0, 0), the centre of the area.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionOutline {
    /// The outside, counter-clockwise from y to z.
    pub outer: Vec<[f64; 2]>,
    /// The hole of a tube, the other way round; `None` for the others.
    pub inner: Option<Vec<[f64; 2]>>,
}

fn rectangle(height: f64, width: f64) -> Vec<[f64; 2]> {
    let (h, w) = (height / 2.0, width / 2.0);
    vec![[-h, -w], [h, -w], [h, w], [-h, w]]
}

fn circle(diameter: f64, points: usize) -> Vec<[f64; 2]> {
    let n = points.max(3);
    (0..n)
        .map(|i| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
            [diameter / 2.0 * c, diameter / 2.0 * s]
        })
        .collect()
}

/// Moves a loop so that the centre of its area is at (0, 0), with the shoelace formula
/// (Green's theorem on a polygon): with c = y₁z₂ − y₂z₁ for each side, the area is Σc/2 and
/// the centre Σ(p₁ + p₂)c / (3 Σc). The tests check it against sums of rectangles.
fn centred(mut loop_: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    let (mut twice_area, mut sum) = (0.0, [0.0; 2]);
    for (i, p) in loop_.iter().enumerate() {
        let q = loop_[(i + 1) % loop_.len()];
        let c = p[0] * q[1] - q[0] * p[1];
        twice_area += c;
        sum = [sum[0] + (p[0] + q[0]) * c, sum[1] + (p[1] + q[1]) * c];
    }
    for p in &mut loop_ {
        *p = [
            p[0] - sum[0] / (3.0 * twice_area),
            p[1] - sum[1] / (3.0 * twice_area),
        ];
    }
    loop_
}

/// One of the typed sizes of a [`SectionShape`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SectionSize {
    /// The outside diameter of a round bar or tube.
    Diameter,
    /// The total size along y.
    Height,
    /// The total size along z.
    Width,
    /// Height and width together, of a shape that has the same of both.
    Side,
    /// The wall of a tube.
    Wall,
    /// The thickness of the web.
    Web,
    /// The thickness of the flanges.
    Flange,
    /// The thickness of the legs of an angle.
    Thickness,
}

impl SectionSize {
    /// All of them.
    pub const ALL: [Self; 8] = [
        Self::Diameter,
        Self::Height,
        Self::Width,
        Self::Side,
        Self::Wall,
        Self::Web,
        Self::Flange,
        Self::Thickness,
    ];

    /// Its name in a sentence: "diameter", "height and width", ...
    pub fn label(self) -> &'static str {
        match self {
            Self::Diameter => "diameter",
            Self::Height => "height",
            Self::Width => "width",
            Self::Side => "height and width",
            Self::Wall => "wall thickness",
            Self::Web => "web thickness",
            Self::Flange => "flange thickness",
            Self::Thickness => "leg thickness",
        }
    }

    /// Its name in files, for the command line and MCP: "diameter", "side", ...
    pub fn key(self) -> &'static str {
        match self {
            Self::Diameter => "diameter",
            Self::Height => "height",
            Self::Width => "width",
            Self::Side => "side",
            Self::Wall => "wall",
            Self::Web => "web",
            Self::Flange => "flange",
            Self::Thickness => "thickness",
        }
    }
}

impl SectionShape {
    /// The places of a size in this shape, which can differ for [`SectionSize::Side`]; empty when it
    /// has no such size.
    fn places(&mut self, size: SectionSize) -> Vec<&mut f64> {
        use SectionSize as S;
        match (self, size) {
            (Self::RoundBar { diameter } | Self::RoundTube { diameter, .. }, S::Diameter) => {
                vec![diameter]
            }
            (Self::RoundTube { wall, .. } | Self::RectangularTube { wall, .. }, S::Wall) => {
                vec![wall]
            }
            (
                Self::Rectangle { height, width } | Self::RectangularTube { height, width, .. },
                S::Side,
            ) => vec![height, width],
            (
                Self::Rectangle { height, .. }
                | Self::RectangularTube { height, .. }
                | Self::ISection { height, .. }
                | Self::Channel { height, .. }
                | Self::Angle { height, .. }
                | Self::TSection { height, .. },
                S::Height,
            ) => vec![height],
            (
                Self::Rectangle { width, .. }
                | Self::RectangularTube { width, .. }
                | Self::ISection { width, .. }
                | Self::Channel { width, .. }
                | Self::Angle { width, .. }
                | Self::TSection { width, .. },
                S::Width,
            ) => vec![width],
            (
                Self::ISection { web, .. } | Self::Channel { web, .. } | Self::TSection { web, .. },
                S::Web,
            ) => vec![web],
            (
                Self::ISection { flange, .. }
                | Self::Channel { flange, .. }
                | Self::TSection { flange, .. },
                S::Flange,
            ) => vec![flange],
            (Self::Angle { thickness, .. }, S::Thickness) => vec![thickness],
            _ => Vec::new(),
        }
    }

    /// A size (mm); `None` when the shape has no such size. [`SectionSize::Side`] is there while
    /// height and width are the same.
    pub fn size(&self, size: SectionSize) -> Option<f64> {
        let mut copy = *self;
        let places = copy.places(size);
        let first = **places.first()?;
        places.iter().all(|x| **x == first).then_some(first)
    }

    /// The shape with another size (mm), which can be one that makes no section
    /// ([`SectionShape::problem`]); `None` when it has no such size.
    pub fn with_size(&self, size: SectionSize, value: f64) -> Option<Self> {
        self.size(size)?;
        let mut out = *self;
        out.places(size).into_iter().for_each(|x| *x = value);
        Some(out)
    }

    /// The sizes this shape has.
    pub fn sizes(&self) -> Vec<SectionSize> {
        (SectionSize::ALL.into_iter())
            .filter(|s| self.size(*s).is_some())
            .collect()
    }

    /// "Round bar", "I section", ...
    pub fn label(&self) -> &'static str {
        match self {
            Self::RoundBar { .. } => "Round bar",
            Self::RoundTube { .. } => "Round tube",
            Self::Rectangle { .. } => "Rectangle",
            Self::RectangularTube { height, width, .. } if height == width => "Square tube",
            Self::RectangularTube { .. } => "Rectangular tube",
            Self::ISection { .. } => "I section",
            Self::Channel { .. } => "Channel",
            Self::Angle { .. } => "Angle",
            Self::TSection { .. } => "T section",
        }
    }

    /// Why the sizes do not make a section, in plain English without a full stop.
    pub fn problem(&self) -> Option<&'static str> {
        let sizes: Vec<f64> = match *self {
            Self::RoundBar { diameter } => vec![diameter],
            Self::RoundTube { diameter, wall } => vec![diameter, wall],
            Self::Rectangle { height, width } => vec![height, width],
            Self::RectangularTube {
                height,
                width,
                wall,
            } => vec![height, width, wall],
            Self::Angle {
                height,
                width,
                thickness,
            } => vec![height, width, thickness],
            Self::ISection {
                height,
                width,
                web,
                flange,
            }
            | Self::Channel {
                height,
                width,
                web,
                flange,
            }
            | Self::TSection {
                height,
                width,
                web,
                flange,
            } => vec![height, width, web, flange],
        };
        if !sizes.iter().all(|x| x.is_finite() && *x > 0.0) {
            return Some("every size must be a number above zero");
        }
        match *self {
            Self::RoundTube { diameter, wall } if 2.0 * wall >= diameter => {
                Some("the wall must be thinner than half the diameter")
            }
            Self::RectangularTube {
                height,
                width,
                wall,
            } if 2.0 * wall >= height.min(width) => {
                Some("the wall must be thinner than half the shorter side")
            }
            Self::ISection { height, flange, .. } | Self::Channel { height, flange, .. }
                if 2.0 * flange >= height =>
            {
                Some("the two flanges together must be thinner than the height")
            }
            Self::TSection { height, flange, .. } if flange >= height => {
                Some("the flange must be thinner than the height")
            }
            Self::ISection { width, web, .. }
            | Self::Channel { width, web, .. }
            | Self::TSection { width, web, .. }
                if web >= width =>
            {
                Some("the web must be thinner than the width")
            }
            Self::Angle {
                height,
                width,
                thickness,
            } if thickness >= height.min(width) => {
                Some("the legs must be longer than their thickness")
            }
            _ => None,
        }
    }

    /// The distance of its farthest place from the centre of its area (mm).
    pub fn reach(&self) -> f64 {
        let outline = self.outline(24).outer;
        (outline.iter().map(|p| p[0].hypot(p[1]))).fold(0.0, f64::max)
    }

    /// The outline, for pictures and for the points where stress is worked out. Circles get
    /// `round_points` points (at least 3) that lie on the circle, the first at +y.
    pub fn outline(&self, round_points: usize) -> SectionOutline {
        let solid = |outer| SectionOutline { outer, inner: None };
        let tube = |outer, mut inner: Vec<[f64; 2]>| {
            inner.reverse();
            SectionOutline {
                outer,
                inner: Some(inner),
            }
        };
        match *self {
            Self::RoundBar { diameter } => solid(circle(diameter, round_points)),
            Self::RoundTube { diameter, wall } => tube(
                circle(diameter, round_points),
                circle(diameter - 2.0 * wall, round_points),
            ),
            Self::Rectangle { height, width } => solid(rectangle(height, width)),
            Self::RectangularTube {
                height,
                width,
                wall,
            } => tube(
                rectangle(height, width),
                rectangle(height - 2.0 * wall, width - 2.0 * wall),
            ),
            Self::ISection {
                height,
                width,
                web,
                flange,
            } => {
                let (h, w, t) = (height / 2.0, width / 2.0, web / 2.0);
                let i = h - flange; // inside of the flanges
                solid(vec![
                    [-h, -w],
                    [-i, -w],
                    [-i, -t],
                    [i, -t],
                    [i, -w],
                    [h, -w],
                    [h, w],
                    [i, w],
                    [i, t],
                    [-i, t],
                    [-i, w],
                    [-h, w],
                ])
            }
            Self::Channel {
                height,
                width,
                web,
                flange,
            } => {
                let (h, i) = (height / 2.0, height / 2.0 - flange);
                solid(centred(vec![
                    [-h, 0.0],
                    [h, 0.0],
                    [h, width],
                    [i, width],
                    [i, web],
                    [-i, web],
                    [-i, width],
                    [-h, width],
                ]))
            }
            Self::Angle {
                height,
                width,
                thickness,
            } => solid(centred(vec![
                [0.0, 0.0],
                [height, 0.0],
                [height, thickness],
                [thickness, thickness],
                [thickness, width],
                [0.0, width],
            ])),
            Self::TSection {
                height,
                width,
                web,
                flange,
            } => {
                let (w, t, i) = (width / 2.0, web / 2.0, height - flange);
                solid(centred(vec![
                    [0.0, -t],
                    [i, -t],
                    [i, -w],
                    [height, -w],
                    [height, w],
                    [i, w],
                    [i, t],
                    [0.0, t],
                ]))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every size of every shape can be read and changed, and changes nothing else.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn sizes_by_name() {
        let count = ALL.map(|s| s.sizes().len());
        // The square tube is the fifth: height, width, both, wall.
        assert_eq!(count, [1, 2, 2, 3, 4, 4, 4, 3, 4]);
        for shape in ALL {
            for size in SectionSize::ALL {
                let Some(old) = shape.size(size) else {
                    assert_eq!(shape.with_size(size, 1.0), None);
                    continue;
                };
                let new = shape.with_size(size, old + 1.25).unwrap();
                assert_eq!(new.size(size), Some(old + 1.25));
                assert_eq!(new.with_size(size, old), Some(shape));
                for other in SectionSize::ALL.into_iter().filter(|o| *o != size) {
                    let sides = [size, other].iter().all(|s| {
                        matches!(
                            s,
                            SectionSize::Side | SectionSize::Height | SectionSize::Width
                        )
                    });
                    assert!(sides || new.size(other) == shape.size(other));
                }
                let json = serde_json::to_string(&size).unwrap();
                assert_eq!(json, format!("\"{}\"", size.key()));
            }
        }
    }

    const ALL: [SectionShape; 9] = [
        SectionShape::RoundBar { diameter: 20.0 },
        SectionShape::RoundTube {
            diameter: 40.0,
            wall: 3.0,
        },
        SectionShape::Rectangle {
            height: 30.0,
            width: 10.0,
        },
        SectionShape::RectangularTube {
            height: 60.0,
            width: 40.0,
            wall: 4.0,
        },
        SectionShape::RectangularTube {
            height: 40.0,
            width: 40.0,
            wall: 4.0,
        },
        SectionShape::ISection {
            height: 100.0,
            width: 60.0,
            web: 5.0,
            flange: 8.0,
        },
        SectionShape::Channel {
            height: 100.0,
            width: 50.0,
            web: 6.0,
            flange: 8.0,
        },
        SectionShape::Angle {
            height: 60.0,
            width: 40.0,
            thickness: 5.0,
        },
        SectionShape::TSection {
            height: 80.0,
            width: 60.0,
            web: 6.0,
            flange: 10.0,
        },
    ];

    /// Area and first moments of rectangles added up, independent of the shoelace formula.
    fn sums(rects: &[[f64; 4]]) -> (f64, [f64; 2]) {
        let (mut a, mut m) = (0.0, [0.0; 2]);
        for [y0, y1, z0, z1] in rects {
            let da = (y1 - y0) * (z1 - z0);
            a += da;
            m = [m[0] + da * (y0 + y1) / 2.0, m[1] + da * (z0 + z1) / 2.0];
        }
        (a, m)
    }

    fn area(l: &[[f64; 2]]) -> f64 {
        (0..l.len())
            .map(|i| {
                let (p, q) = (l[i], l[(i + 1) % l.len()]);
                (p[0] * q[1] - q[0] * p[1]) / 2.0
            })
            .sum()
    }

    fn range(l: &[[f64; 2]], k: usize) -> (f64, f64) {
        l.iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p[k]), hi.max(p[k]))
            })
    }

    #[test]
    fn outlines_have_the_typed_sizes_and_turn_the_right_way() {
        for s in ALL {
            assert_eq!(s.problem(), None, "{s:?}");
            let o = s.outline(64);
            assert!(area(&o.outer) > 0.0, "{s:?}");
            if let Some(i) = &o.inner {
                assert!(area(i) < 0.0 && area(i) > -area(&o.outer));
            }
            let (h, w) = match s {
                SectionShape::RoundBar { diameter } | SectionShape::RoundTube { diameter, .. } => {
                    (diameter, diameter)
                }
                SectionShape::Rectangle { height, width }
                | SectionShape::RectangularTube { height, width, .. }
                | SectionShape::ISection { height, width, .. }
                | SectionShape::Channel { height, width, .. }
                | SectionShape::Angle { height, width, .. }
                | SectionShape::TSection { height, width, .. } => (height, width),
            };
            for (k, size) in [(0, h), (1, w)] {
                let (lo, hi) = range(&o.outer, k);
                assert!((hi - lo - size).abs() < 1e-9, "{s:?} along {k}");
            }
        }
    }

    #[test]
    fn the_line_of_a_beam_goes_through_the_centre_of_the_area() {
        // Each as rectangles [y0, y1, z0, z1] measured from its lower left corner.
        let cases: [(SectionShape, Vec<[f64; 4]>); 3] = [
            (
                ALL[6],
                vec![
                    [0.0, 8.0, 0.0, 50.0],
                    [8.0, 92.0, 0.0, 6.0],
                    [92.0, 100.0, 0.0, 50.0],
                ],
            ),
            (ALL[7], vec![[0.0, 5.0, 0.0, 40.0], [5.0, 60.0, 0.0, 5.0]]),
            (
                ALL[8],
                vec![[0.0, 70.0, 27.0, 33.0], [70.0, 80.0, 0.0, 60.0]],
            ),
        ];
        for (shape, rects) in cases {
            let (a, m) = sums(&rects);
            let o = shape.outline(8).outer;
            assert!((area(&o) - a).abs() < 1e-9 * a, "{shape:?}");
            for (k, moment) in m.into_iter().enumerate() {
                let lowest = range(&o, k).0;
                assert!((lowest + moment / a).abs() < 1e-9, "{shape:?} along {k}");
            }
        }
    }

    #[test]
    fn an_i_section_is_two_flanges_and_a_web() {
        let o = ALL[5].outline(8).outer;
        assert!((area(&o) - (2.0 * 60.0 * 8.0 + 84.0 * 5.0)).abs() < 1e-9);
    }

    #[test]
    fn sizes_that_make_no_section_are_refused() {
        use SectionShape::*;
        let bad = [
            (RoundBar { diameter: 0.0 }, "above zero"),
            (RoundBar { diameter: f64::NAN }, "above zero"),
            (
                RoundTube {
                    diameter: 10.0,
                    wall: 5.0,
                },
                "half the diameter",
            ),
            (
                Rectangle {
                    height: 10.0,
                    width: -1.0,
                },
                "above zero",
            ),
            (
                RectangularTube {
                    height: 50.0,
                    width: 10.0,
                    wall: 5.0,
                },
                "half the shorter side",
            ),
            (
                ISection {
                    height: 20.0,
                    width: 20.0,
                    web: 3.0,
                    flange: 10.0,
                },
                "two flanges",
            ),
            (
                Channel {
                    height: 20.0,
                    width: 5.0,
                    web: 5.0,
                    flange: 2.0,
                },
                "web must be thinner",
            ),
            (
                Angle {
                    height: 20.0,
                    width: 5.0,
                    thickness: 5.0,
                },
                "legs",
            ),
            (
                TSection {
                    height: 20.0,
                    width: 30.0,
                    web: 5.0,
                    flange: 20.0,
                },
                "flange must be thinner",
            ),
        ];
        for (shape, words) in bad {
            assert!(
                shape.problem().is_some_and(|x| x.contains(words)),
                "{shape:?}: {:?}",
                shape.problem()
            );
        }
    }
}
