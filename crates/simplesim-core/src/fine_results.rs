//! What a run of a fine model gives besides the fields every run has: what became of each
//! load and fixture of the full study in the area, the cut check, and the numbers of the
//! comparison table (docs/UI.md, "0.9.5 — owner decisions 2026-12-23", sections 2 to 4).
//!
//! In memory only, never in the project file. Units: mm, N, MPa. `simplesim_solver` fills
//! it in. "Full run" is the run of the whole part, "fine run" that of the fine model.

use crate::adaptive::{SharpCorner, beside_text};
use crate::fine_model::FineModel;
use crate::ids::{FaceId, FixtureId, LoadId};
use crate::run::Point;
use crate::stress::{FosCriterion, MissingStrength};

/// A side of the box of a fine model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BoxSide {
    /// The side at the lowest X.
    XLow,
    /// The side at the highest X.
    XHigh,
    /// The side at the lowest Y.
    YLow,
    /// The side at the highest Y.
    YHigh,
    /// The side at the lowest Z.
    ZLow,
    /// The side at the highest Z.
    ZHigh,
}

impl BoxSide {
    /// All six.
    pub const ALL: [Self; 6] = [
        Self::XLow,
        Self::XHigh,
        Self::YLow,
        Self::YHigh,
        Self::ZLow,
        Self::ZHigh,
    ];

    /// 0, 1 or 2: the side is square to X, Y or Z.
    pub fn axis(self) -> usize {
        match self {
            Self::XLow | Self::XHigh => 0,
            Self::YLow | Self::YHigh => 1,
            Self::ZLow | Self::ZHigh => 2,
        }
    }

    /// Whether it is the side at the higher coordinate.
    pub fn is_high(self) -> bool {
        matches!(self, Self::XHigh | Self::YHigh | Self::ZHigh)
    }

    /// For messages, for example "low X side".
    pub fn words(self) -> &'static str {
        match self {
            Self::XLow => "low X side",
            Self::XHigh => "high X side",
            Self::YLow => "low Y side",
            Self::YHigh => "high Y side",
            Self::ZLow => "low Z side",
            Self::ZHigh => "high Z side",
        }
    }
}

/// A load or fixture of the full study.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemId {
    /// A load.
    Load(LoadId),
    /// A fixture.
    Fixture(FixtureId),
}

/// What became of a load or fixture of the full study in the fine model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ItemInArea {
    /// It acts as in the full study: all of its faces or edges are in the area, or it acts
    /// on the whole body (gravity, spinning).
    Whole,
    /// Some of its faces or edges are outside the area, or cut. What is in the area has the
    /// same value per area (or the same movement) as in the full study; no number changed.
    PartInArea,
    /// A total force or torque whose value was made smaller so that the force per area
    /// stays the same: multiplied by this share (0 to 1).
    Scaled(f64),
    /// None of it is in the area. It acts through the movement of the cut faces only.
    Outside,
}

/// A load or fixture of the full study (switched-off ones are left out) and what became of
/// it.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaItem {
    /// Which.
    pub id: ItemId,
    /// Its name.
    pub name: String,
    /// What became of it.
    pub what: ItemInArea,
    /// The same in one plain sentence; `None` for [`ItemInArea::Whole`].
    pub note: Option<String>,
}

/// A value and its place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtPlace {
    /// The value.
    pub value: f64,
    /// Where (mm).
    pub position: Point,
    /// The node of the fine mesh there; `None` for a node of the full run's mesh.
    pub node: Option<usize>,
}

/// The cut check of one cut face.
#[derive(Debug, Clone, PartialEq)]
pub struct CutFaceCheck {
    /// The face in the fine mesh.
    pub face: FaceId,
    /// The side of the box it lies on.
    pub side: BoxSide,
    /// Its area (mm², of the mesh).
    pub area: f64,
    /// Its measured difference, as a fraction of [`CutCheck::reference_stress`]: 95 % of its
    /// area is within it. This is compared with [`FineModel::cut_limit`].
    pub difference: f64,
    /// The largest difference at a single point of it (same fraction), and where. For
    /// information: this is *not* compared with the limit.
    pub largest: AtPlace,
}

/// How much the stress on the cut faces differs between the full run and the fine run.
///
/// A pass is **no proof** that the fine model is right: a full run that is too coarse can be
/// wrong in the same way. The `cut_check` module of `simplesim_solver` has the method, the
/// measurements behind it and the cases it judges wrongly.
#[derive(Debug, Clone, PartialEq)]
pub struct CutCheck {
    /// The largest [`CutFaceCheck::difference`]: the measured difference to show.
    pub difference: f64,
    /// Every cut face.
    pub faces: Vec<CutFaceCheck>,
    /// The highest von Mises stress of the fine run (MPa), wherever it is.
    pub highest_stress: f64,
    /// The stress that the differences are fractions of (MPa): the highest von Mises stress of
    /// the fine run away from places where the exact stress has no limit (sharp inside
    /// corners, borders of fixtures; see `cut_check` in `simplesim_solver`). The same as
    /// `highest_stress` when that is not at such a place. Never above it, so the check is
    /// never easier to pass than with the plain highest stress.
    pub reference_stress: f64,
    /// Such a place when `highest_stress` is at (or close to) one: its `message` says why
    /// that stress is not reliable, with the position.
    pub sharp: Option<SharpCorner>,
    /// The whole area is close to such places, so `reference_stress` had to be the plain
    /// highest stress and the check can be too easy to pass.
    pub all_near_sharp: bool,
}

impl CutCheck {
    /// A `difference` of this check as a fraction of the plain [`Self::highest_stress`]
    /// instead of [`Self::reference_stress`]: the second number to show.
    pub fn of_highest(&self, difference: f64) -> f64 {
        if self.highest_stress > 0.0 {
            difference * self.reference_stress / self.highest_stress
        } else {
            difference
        }
    }

    /// A plain sentence when the reference is not the highest stress, or should not be.
    pub fn reference_note(&self) -> Option<String> {
        if self.all_near_sharp {
            return Some(
                "The whole area is close to sharp corners or borders of fixtures, where the \
                 stress rises each time the mesh becomes finer. The cut check compares with the \
                 highest stress there, so it can pass too easily. Make the area larger."
                    .into(),
            );
        }
        let sharp = self.sharp.as_ref()?;
        Some(format!(
            "The highest stress of the fine model is at or close to {}, where it is not reliable: \
             it rises each time the mesh becomes finer. The cut check compares with the highest \
             stress away from such places.",
            sharp.kind.text()
        ))
    }

    /// Whether every cut face is within the limit of `model`.
    pub fn passes(&self, model: &FineModel) -> bool {
        model.cut_check_passes(self.difference)
    }

    /// The cut faces above the limit of `model`, for colouring.
    pub fn failing<'a>(&'a self, model: &'a FineModel) -> impl Iterator<Item = &'a CutFaceCheck> {
        (self.faces.iter()).filter(|f| !model.cut_check_passes(f.difference))
    }

    /// A measured `difference` (a fraction) in % for showing beside the limit of `model`: a
    /// difference that fails never reads as within the limit, one that passes never as above it.
    /// Every place that shows the difference uses this.
    pub fn difference_text(difference: f64, model: &FineModel) -> String {
        let limit = limit_percent(model);
        let p = 100.0 * difference;
        // The verdict decides the side, also where the change to % rounds across the limit.
        let p = if model.cut_check_passes(difference) {
            p.min(limit)
        } else {
            p.max(limit * (1.0 + 4.0 * f64::EPSILON))
        };
        beside_text(p, limit)
    }

    /// The warning for a check that fails, with both possible causes; `None` when it passes.
    pub fn warning(&self, model: &FineModel) -> Option<String> {
        let worst = (self.failing(model)).max_by(|a, b| a.difference.total_cmp(&b.difference))?;
        Some(format!(
            "The stress on the cut face at the {} of the area differs by {} % between the full \
             study and the fine model (limit {} %). The cut is too close to a detail, or the \
             mesh of the full study is too coarse there. Make the area larger, or give the full \
             study a finer mesh.",
            worst.side.words(),
            Self::difference_text(worst.difference, model),
            limit_percent(model)
        ))
    }
}

/// The limit of `model` in %, without the noise of the last digits (7, not 7.000000000000001).
fn limit_percent(model: &FineModel) -> f64 {
    (1e11 * model.cut_limit).round() / 1e9
}

/// Where a place is, seen from the cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NearCut {
    /// On a cut face.
    OnCut,
    /// Closer to a cut face than the size of the full run's elements there: the stress is
    /// less exact.
    NextToCut,
    /// Further away.
    Away,
}

/// One row of the comparison table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Compared {
    /// The full run's value in the area; `None` when there is none.
    pub full: Option<AtPlace>,
    /// The fine run's value; `None` when there is none.
    pub fine: Option<AtPlace>,
}

impl Compared {
    /// The difference in % of the full run's value, (fine − full) / full: above zero when
    /// the fine run gives more. `None` when a value is missing or the full run's is zero.
    pub fn percent(&self) -> Option<f64> {
        let (full, fine) = (self.full?.value, self.fine?.value);
        let p = 100.0 * (fine - full) / full.abs();
        p.is_finite().then_some(p)
    }
}

/// The lowest factor of safety of both runs by one criterion.
#[derive(Debug, Clone, PartialEq)]
pub struct SafetyRow {
    /// The criterion.
    pub criterion: FosCriterion,
    /// The values, as the plots work them out (`f64::INFINITY` where the stress does not count
    /// towards failure), or why the material does not allow them.
    pub values: Result<Compared, MissingStrength>,
    /// Where the fine run's lowest value is, seen from the cut, as
    /// [`AreaNumbers::highest_stress_is`] for von Mises. [`NearCut::Away`] when there is no
    /// value or it has no limit (then it has no place).
    pub lowest_is: NearCut,
}

impl SafetyRow {
    /// A plain sentence when the fine run's lowest value by this criterion is on or next to
    /// the cut. For von Mises it says what [`AreaNumbers::near_cut_note`] says already.
    pub fn near_cut_note(&self) -> Option<String> {
        let place = match self.lowest_is {
            NearCut::OnCut => "on a cut face",
            NearCut::NextToCut => "next to a cut face",
            NearCut::Away => return None,
        };
        Some(format!(
            "The lowest factor of safety of the fine model ({}) is {place}, where it is less \
             exact. Make the area larger so that the place of interest is well inside it.",
            self.criterion.label()
        ))
    }
}

/// The numbers of the comparison table: both runs, in the area of the fine model only.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaNumbers {
    /// The highest von Mises stress (MPa).
    pub highest_stress: Compared,
    /// The lowest factor of safety by every criterion, in the order of [`FosCriterion::ALL`].
    /// Each has its own places.
    pub lowest_factor_of_safety: Vec<SafetyRow>,
    /// The largest displacement (mm).
    pub largest_displacement: Compared,
    /// Where the fine run's highest von Mises stress (and so its lowest factor of safety by
    /// von Mises) is, seen from the cut.
    pub highest_stress_is: NearCut,
    /// The fine run's highest von Mises stress among the places that are
    /// [`NearCut::Away`]; `None` when there are none.
    pub highest_stress_away_from_cut: Option<AtPlace>,
}

impl AreaNumbers {
    /// The lowest factors of safety by `criterion`, the one that the plots use.
    pub fn safety_by(&self, criterion: FosCriterion) -> Option<&SafetyRow> {
        (self.lowest_factor_of_safety.iter()).find(|r| r.criterion == criterion)
    }

    /// A plain sentence when the fine run's highest stress is on or next to the cut.
    pub fn near_cut_note(&self) -> Option<String> {
        let place = match self.highest_stress_is {
            NearCut::OnCut => "on a cut face",
            NearCut::NextToCut => "next to a cut face",
            NearCut::Away => return None,
        };
        Some(format!(
            "The highest stress of the fine model is {place}, where it is less exact. Make the \
             area larger so that the place of interest is well inside it."
        ))
    }
}

/// What a run of a fine model gives besides its fields.
#[derive(Debug, Clone, PartialEq)]
pub struct FineOutcome {
    /// Every load and fixture of the full study that is switched on, fixtures first.
    pub items: Vec<AreaItem>,
    /// The cut check.
    pub cut_check: CutCheck,
    /// The numbers of the comparison table.
    pub numbers: AreaNumbers,
    /// The force that the rest of the part puts on the fine model through the cut (N). A
    /// sensitive number (see `simplesim_solver`'s `submodel` module): for information.
    pub cut_force: Point,
    /// Its moment about the world origin (N·mm).
    pub cut_moment: Point,
    /// Where a fixture and the cut hold the same place, the fixture wins: the largest
    /// distance (mm) between them, and where. `None` when they do not meet.
    pub fixture_difference: Option<AtPlace>,
    /// Everything the user should know, in plain sentences.
    pub notes: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fine_model::{FineBox, FineMesh};
    use crate::ids::FineModelId;

    fn at(value: f64) -> AtPlace {
        AtPlace {
            value,
            position: [0.0; 3],
            node: None,
        }
    }

    fn face(id: u32, side: BoxSide, difference: f64) -> CutFaceCheck {
        CutFaceCheck {
            face: FaceId(id),
            side,
            area: 1.0,
            difference,
            largest: at(2.0 * difference),
        }
    }

    #[test]
    fn the_worst_face_is_named_and_the_limit_is_the_models() {
        let check = CutCheck {
            difference: 0.08,
            faces: vec![
                face(1, BoxSide::XLow, 0.02),
                face(2, BoxSide::ZHigh, 0.08),
                face(3, BoxSide::YLow, 0.06),
            ],
            highest_stress: 100.0,
            reference_stress: 80.0,
            sharp: None,
            all_near_sharp: false,
        };
        let mut model = FineModel {
            id: FineModelId(1),
            name: "Fine model 1".into(),
            area: FineBox::from_bounds([0.0; 3], [1.0; 3]),
            mesh: FineMesh::default(),
            cut_limit: 0.05,
        };
        assert!(!check.passes(&model));
        let failing: Vec<u32> = check.failing(&model).map(|f| f.face.0).collect();
        assert_eq!(failing, [2, 3]);
        let text = check.warning(&model).unwrap_or_default();
        assert!(
            text.contains("high Z side") && text.contains("8.0 %") && text.contains("(limit 5 %)"),
            "{text}"
        );
        model.cut_limit = 0.08;
        assert!(check.passes(&model));
        assert_eq!(check.warning(&model), None);
        assert!((check.of_highest(check.difference) - 0.064).abs() < 1e-12);
        assert_eq!(check.reference_note(), None);
    }

    /// The text and the verdict agree, however close to the limit.
    #[test]
    fn the_difference_reads_on_its_side_of_the_limit() {
        let mut model = FineModel {
            id: FineModelId(1),
            name: "Fine model 1".into(),
            area: FineBox::from_bounds([0.0; 3], [1.0; 3]),
            mesh: FineMesh::default(),
            cut_limit: 0.05,
        };
        for limit in [0.05, 0.07, 0.02, 0.125, 0.0496, 0.0500004] {
            model.cut_limit = limit;
            for by in [-1e-3, -1e-5, -1e-9, 0.0, 1e-9, 1e-5, 4e-4, 1e-3] {
                let d = limit + by;
                let text = CutCheck::difference_text(d, &model);
                let read: f64 = text.parse().unwrap_or(f64::NAN);
                assert_eq!(
                    read > limit_percent(&model),
                    !model.cut_check_passes(d),
                    "{text} of {d} against {limit}"
                );
            }
        }
        model.cut_limit = 0.05;
        assert_eq!(CutCheck::difference_text(0.050_04, &model), "5.004");
        assert_eq!(CutCheck::difference_text(0.049_96, &model), "5.0");
        let check = CutCheck {
            difference: 0.050_04,
            faces: vec![face(1, BoxSide::XLow, 0.050_04)],
            highest_stress: 100.0,
            reference_stress: 100.0,
            sharp: None,
            all_near_sharp: false,
        };
        let text = check.warning(&model).unwrap_or_default();
        assert!(
            text.contains("differs by 5.004 %") && text.contains("(limit 5 %)"),
            "{text}"
        );
    }

    #[test]
    fn the_difference_is_a_share_of_the_full_run() {
        let row = |full, fine| Compared { full, fine };
        assert_eq!(row(Some(at(100.0)), Some(at(120.0))).percent(), Some(20.0));
        assert_eq!(row(Some(at(100.0)), Some(at(75.0))).percent(), Some(-25.0));
        assert_eq!(row(Some(at(0.0)), Some(at(75.0))).percent(), None);
        assert_eq!(row(None, Some(at(75.0))).percent(), None);
    }
}
