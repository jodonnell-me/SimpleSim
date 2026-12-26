//! Fine models (submodelling): a small area of a part that gets its own fine mesh, its cut
//! faces moving as the run of the full study moved them (file format version 11; owner
//! decisions 2026-12-23, `docs/UI.md`, 0.9.5). This module has the data, the checks, the
//! inputs fingerprint and the suggested boxes; the solver does the run.
//!
//! # Rules
//! - A fine model belongs to its study ([`crate::Study::fine_models`]), as joints do:
//!   duplicating the study copies them (new ids), deleting it deletes them, linking cells
//!   does not share them.
//! - Only 3D studies with one solid part and no connectors can have them ([`refusal`]): not
//!   those with shells or frames of beams. A change
//!   that would make a study with fine models something else is refused by
//!   `Project::validate`, whichever command makes it: nothing is deleted silently.
//! - The box is in global coordinates, like every typed place. It stays where it is when the
//!   part's CAD file is replaced, the part is moved or the study gets another part. Each of
//!   those changes the full study's fingerprint, so the fine model is out of date.
//! - A design study varies the full study only: it does not run fine models, and they do not
//!   make its table out of date.
//!
//! # Out of date
//! `run::study_inputs_hash` of the full study does not see its fine models.
//! [`fine_model_inputs_hash`] covers that fingerprint, the box and the mesh, so a change to
//! the full study marks both out of date and a change to a fine model only that one. The
//! name and [`FineModel::cut_limit`] are not inputs: the measured difference stays valid and
//! is judged again with [`FineModel::cut_check_passes`].

use crate::command::{CommandError, Effects};
use crate::geom::Vec3;
use crate::ids::{FineModelId, StudyId};
use crate::model::{ElementOrder, MeshSettings, MeshSize, Project, Study};
use crate::run::{Point, RunResults, study_inputs_hash};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The limit of the cut check at the start: 5 % (owner decision 2026-12-23).
pub const DEFAULT_CUT_LIMIT: f64 = 0.05;
/// The largest limit of the cut check that can be asked for: 50 %.
pub const MAX_CUT_LIMIT: f64 = 0.5;

/// Suggested box round a point: from the point to each side, as a share of the part's size
/// (the diagonal of the box round it). See [`suggest_box_around_point`].
pub const POINT_MARGIN_SHARE: f64 = 0.10;
/// Suggested box round faces: the room left round them, as a share of the faces' own size.
pub const FACES_MARGIN_SHARE: f64 = 0.5;
/// That room is at least and at most these shares of the part's size.
pub const FACES_MARGIN_RANGE: (f64, f64) = (0.05, 0.20);
/// A suggested side this close to the outside of the part (share of its size), or past it,
/// goes this far outside the part instead.
pub const CLEARANCE_SHARE: f64 = 0.02;

/// A box with its sides along global X, Y and Z.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FineBox {
    /// Its middle (mm).
    pub centre: Vec3,
    /// Its full lengths along X, Y and Z (mm).
    pub size: Vec3,
}

impl FineBox {
    /// The box between two opposite corners.
    pub fn from_bounds(lo: Point, hi: Point) -> Self {
        let mid = |k: usize| lo[k] + (hi[k] - lo[k]) / 2.0;
        Self {
            centre: Vec3::new(mid(0), mid(1), mid(2)),
            size: Vec3::new(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]),
        }
    }

    /// Its lowest and highest corner (mm).
    pub fn bounds(&self) -> (Point, Point) {
        let (c, s) = (self.centre.to_array(), self.size.to_array());
        let at = |sign: f64| std::array::from_fn(|k| c[k] + sign * s[k] / 2.0);
        (at(-1.0), at(1.0))
    }

    /// True when everything between `bounds` is inside the box. A box that covers the
    /// whole part cuts nothing: the fine model would be the full part again.
    pub fn covers(&self, bounds: (Point, Point)) -> bool {
        let (lo, hi) = self.bounds();
        (0..3).all(|k| lo[k] <= bounds.0[k] && bounds.1[k] <= hi[k])
    }

    /// What is wrong with it, or `None`.
    fn problem(&self) -> Option<&'static str> {
        let finite = |v: Vec3| v.to_array().iter().all(|x| x.is_finite());
        if !finite(self.centre) {
            return Some("the centre of its box must be three numbers");
        }
        if !finite(self.size) || self.size.to_array().iter().any(|x| *x <= 0.0) {
            return Some("the lengths of its box must be above zero");
        }
        // Far away, or too small there to have two different sides in f64.
        let (lo, hi) = self.bounds();
        let sound = |k: usize| lo[k].is_finite() && hi[k].is_finite() && lo[k] < hi[k];
        (!(0..3).all(sound)).then_some("its box is too far away or too small to work with")
    }
}

/// The mesh of a fine model.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FineMesh {
    /// Element quality; high at the start (owner decision 2026-12-23).
    pub element: ElementOrder,
    /// Element size: automatic for the box, or typed.
    pub size: MeshSize,
}

impl Default for FineMesh {
    fn default() -> Self {
        Self {
            element: ElementOrder::Quadratic,
            size: MeshSize::Auto,
        }
    }
}

impl FineMesh {
    /// As general mesh settings: no typed smallest size, curvature, local controls or
    /// adaptive meshing.
    pub fn settings(&self) -> MeshSettings {
        MeshSettings {
            element: self.element,
            size: self.size,
            ..MeshSettings::default()
        }
    }
}

/// A fine model of a study.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FineModel {
    /// Id.
    pub id: FineModelId,
    /// Name.
    pub name: String,
    /// The area it covers.
    pub area: FineBox,
    /// Its mesh.
    pub mesh: FineMesh,
    /// Limit of the cut check: the largest accepted difference between the stress on the
    /// cut faces in the full run and in the fine model, as a fraction of the highest stress
    /// in the fine model (0.05 = 5 %); places where that stress has no limit do not count
    /// (`fine_results::CutCheck::reference_stress`).
    pub cut_limit: f64,
}

impl FineModel {
    /// Whether a measured difference (a fraction, as [`FineModel::cut_limit`]) is within
    /// the limit. A value that is not a number is not.
    pub fn cut_check_passes(&self, measured: f64) -> bool {
        measured <= self.cut_limit
    }

    /// What is wrong with its values, in plain English (one entry each); empty = fine.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        out.extend(self.area.problem().map(str::to_string));
        if let MeshSize::Value { size } = self.mesh.size
            && !(size.is_finite() && size > 0.0)
        {
            out.push("its element size must be above zero".into());
        }
        if !(self.cut_limit > 0.0 && self.cut_limit <= MAX_CUT_LIMIT) {
            out.push(format!(
                "the limit of the cut check must be above 0 % and at most {} %",
                MAX_CUT_LIMIT * 100.0
            ));
        }
        out
    }
}

/// The cut check limit at the start, for data that leaves it out.
pub(crate) fn default_cut_limit() -> f64 {
    DEFAULT_CUT_LIMIT
}

// ---------------------------------------------------------------------------------
// Reading a study.

impl Study {
    /// Finds a fine model by id.
    pub fn fine_model(&self, id: FineModelId) -> Option<&FineModel> {
        self.fine_models.iter().find(|f| f.id == id)
    }
}

impl Project {
    /// The study and fine model with this id.
    pub fn fine_model(&self, id: FineModelId) -> Option<(&Study, &FineModel)> {
        self.studies
            .iter()
            .find_map(|s| s.fine_model(id).map(|f| (s, f)))
    }
}

/// Why this study is of a type that cannot have fine models, in plain English; `None` when
/// it can. For greying a button; the commands check it too.
pub fn refusal(p: &Project, s: &Study) -> Option<String> {
    let why = if s.dimension.is_2d() {
        "is 2D"
    } else if s.is_assembly() {
        "has several parts"
    } else if !s.assembly.connectors.is_empty() {
        "has connectors"
    } else if s.part.is_some_and(|part| p.is_shell(part)) {
        "has a part that is calculated as a shell"
    } else if !s.frames().is_empty() {
        "has a frame of beams"
    } else {
        return None;
    };
    Some(format!(
        "Study '{}' {why}. Fine models only work in 3D studies with one part and no connectors, \
         and not with shells or beams.",
        s.name
    ))
}

/// The checks of `Project::validate` for fine models.
pub(crate) fn check(p: &Project, out: &mut Vec<String>) {
    for s in p.studies.iter().filter(|s| !s.fine_models.is_empty()) {
        if let Some(why) = refusal(p, s) {
            let names: Vec<String> = s
                .fine_models
                .iter()
                .map(|f| format!("'{}'", f.name))
                .collect();
            let what = if names.len() == 1 {
                "fine model"
            } else {
                "fine models"
            };
            out.push(format!(
                "{why} Delete the {what} {} first.",
                crate::command::join_and(&names)
            ));
        }
        for f in &s.fine_models {
            if f.name.trim().is_empty() {
                out.push("Give the fine model a name.".into());
            }
            let problems = f.problems();
            out.extend(
                problems
                    .into_iter()
                    .map(|why| format!("Fine model '{}': {why}.", f.name)),
            );
        }
    }
}

/// Everything a run of a fine model depends on, hashed (SHA-256, hex): the full study's
/// inputs (`run::study_inputs_hash`), the box and the mesh. Not the name or the limit of
/// the cut check. `None` if the fine model does not exist.
pub fn fine_model_inputs_hash(p: &Project, id: FineModelId) -> Option<String> {
    #[derive(Serialize)]
    struct Inputs<'a> {
        full: String,
        area: &'a FineBox,
        mesh: &'a FineMesh,
    }
    let (s, f) = p.fine_model(id)?;
    let inputs = Inputs {
        full: study_inputs_hash(p, s.id)?,
        area: &f.area,
        mesh: &f.mesh,
    };
    let json = serde_json::to_vec(&inputs).ok()?;
    Some(format!("{:x}", Sha256::digest(&json)))
}

/// Whether these results are those of the fine model `id` as it is now. `inputs_hash` of a fine
/// model's results is [`fine_model_inputs_hash`], so they never pass for results of the full
/// study, whose fingerprint is `run::study_inputs_hash`.
pub fn results_are_current(p: &Project, id: FineModelId, results: &RunResults) -> bool {
    let study = p.fine_model(id).map(|(s, _)| s.id);
    study == Some(results.study)
        && fine_model_inputs_hash(p, id).as_ref() == Some(&results.inputs_hash)
}

/// Whether the full study is set to draft elements.
pub fn full_study_is_draft(p: &Project, study: StudyId) -> bool {
    let cell = p.study(study).and_then(|s| p.mesh_cell(s.mesh_cell));
    cell.is_some_and(|c| c.settings.element == ElementOrder::Linear)
}

/// A copy of the project in which `study` has high-quality elements and every other setting is
/// the same: for a high-quality run that a fine model asks for. The user's project is not
/// changed. The copy's `run::study_inputs_hash` is that of such a run; it differs from the
/// project's own, so its results never count as current results of the draft study, but they
/// do when the user sets the study itself to high quality. `None` if the study is missing.
pub fn at_high_quality(p: &Project, study: StudyId) -> Option<Project> {
    let cell = p.study(study)?.mesh_cell;
    let mut copy = p.clone();
    let own = copy.mesh_cells.iter_mut().find(|c| c.id == cell)?;
    own.settings.element = ElementOrder::Quadratic;
    Some(copy)
}

// ---------------------------------------------------------------------------------
// Commands.

/// `Command::AddFineModel`.
pub(crate) fn add(
    p: &mut Project,
    study: StudyId,
    name: &str,
    (area, mesh, cut_limit): (FineBox, FineMesh, f64),
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let missing = CommandError::NotFound {
        kind: "study",
        id: study.0,
    };
    let Some(s) = p.study(study) else {
        return Err(missing);
    };
    if let Some(why) = refusal(p, s) {
        return Err(CommandError::Rejected(why));
    }
    if s.part.is_none() {
        return Err(CommandError::Rejected(format!(
            "Study '{}' has no part yet. Choose its part first.",
            s.name
        )));
    }
    let name = match name.trim() {
        "" => free_name(s),
        typed => typed.to_string(),
    };
    let id = FineModelId(p.allocate_id());
    let s = p.study_mut(study).ok_or(missing)?;
    s.fine_models.push(FineModel {
        id,
        name,
        area,
        mesh,
        cut_limit,
    });
    // The full study's results do not depend on it: `fx.touched` stays empty.
    fx.created.push(id.0);
    Ok(())
}

/// "Fine model 1", or the next number no fine model of the study is called.
fn free_name(s: &Study) -> String {
    let mut n = 1;
    loop {
        let name = format!("Fine model {n}");
        if s.fine_models.iter().all(|f| f.name != name) {
            return name;
        }
        n += 1;
    }
}

/// `Command::UpdateFineModel`.
pub(crate) fn update(
    p: &mut Project,
    id: FineModelId,
    name: &str,
    (area, mesh, cut_limit): (FineBox, FineMesh, f64),
) -> Result<(), CommandError> {
    let f = p
        .studies
        .iter_mut()
        .flat_map(|s| &mut s.fine_models)
        .find(|f| f.id == id)
        .ok_or(CommandError::NotFound {
            kind: "fine model",
            id: id.0,
        })?;
    *f = FineModel {
        id,
        name: name.trim().to_string(),
        area,
        mesh,
        cut_limit,
    };
    Ok(())
}

// ---------------------------------------------------------------------------------
// Suggested boxes.

/// A box to start from round a point of the part, for example a hot spot. `part` is the
/// lowest and highest corner of the part (`run::bounds_of` of its mesh nodes), mm.
///
/// Each side is [`POINT_MARGIN_SHARE`] of the part's size from the point (a point outside
/// the part counts from the nearest place on its bounds). A side near or past the outside
/// of the part goes a little outside it ([`CLEARANCE_SHARE`]): it then cuts nothing, where
/// a side just inside would cut off a thin slice along the surface.
///
/// The shares are Claude's choice, a **starting suggestion and no promise of accuracy**:
/// whether the cut is far enough from the detail is judged by the cut check after the run.
/// `None` when a number is not finite or the part has no size.
pub fn suggest_box_around_point(point: Point, part: (Point, Point)) -> Option<FineBox> {
    let half = POINT_MARGIN_SHARE * part_size(part)?;
    if !point.iter().all(|x| x.is_finite()) {
        return None;
    }
    grown((point, point), half, part)
}

/// A box to start from round picked faces. `faces` has the lowest and highest corner of
/// each face and `part` those of the part (mm).
///
/// The room round the faces is [`FACES_MARGIN_SHARE`] of their size (the diagonal of the box
/// round all of them), but within [`FACES_MARGIN_RANGE`] of the part's size. Sides near the
/// outside of the part, and what the numbers are worth, are as in
/// [`suggest_box_around_point`]. Large faces can give a box that [`FineBox::covers`] the
/// whole part; the front end should say so. `None` also when there are no faces.
pub fn suggest_box_around_faces(faces: &[(Point, Point)], part: (Point, Point)) -> Option<FineBox> {
    let whole = part_size(part)?;
    let corners: Vec<Point> = faces.iter().flat_map(|(lo, hi)| [*lo, *hi]).collect();
    if !corners.iter().flatten().all(|x| x.is_finite()) {
        return None;
    }
    let around = crate::run::bounds_of(&corners)?;
    let (least, most) = FACES_MARGIN_RANGE;
    let room = (FACES_MARGIN_SHARE * diagonal(around)).clamp(least * whole, most * whole);
    grown(around, room, part)
}

fn diagonal((lo, hi): (Point, Point)) -> f64 {
    let v = |p: Point| Vec3::new(p[0], p[1], p[2]);
    v(hi).minus(v(lo)).length()
}

/// The diagonal of the part's bounds, when they are the right way round and not a point.
fn part_size(part: (Point, Point)) -> Option<f64> {
    let d = diagonal(part);
    ((0..3).all(|k| part.0[k] <= part.1[k]) && d.is_finite() && d > 0.0).then_some(d)
}

/// `inner` (held to the part) with `room` on every side, the sides near the outside of the
/// part moved outside it.
fn grown(inner: (Point, Point), room: f64, part: (Point, Point)) -> Option<FineBox> {
    let clear = CLEARANCE_SHARE * part_size(part)?;
    let (mut lo, mut hi) = inner;
    for k in 0..3 {
        let (out_lo, out_hi) = (part.0[k], part.1[k]);
        lo[k] = lo[k].clamp(out_lo, out_hi) - room;
        hi[k] = hi[k].clamp(out_lo, out_hi) + room;
        if lo[k] < out_lo + clear {
            lo[k] = out_lo - clear;
        }
        if hi[k] > out_hi - clear {
            hi[k] = out_hi + clear;
        }
    }
    let area = FineBox::from_bounds(lo, hi);
    area.problem().is_none().then_some(area)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn near(a: Point, b: Point) {
        for k in 0..3 {
            assert!((a[k] - b[k]).abs() < 1e-12, "{a:?} is not {b:?}");
        }
    }

    /// 30 × 40 × 120 has a diagonal of exactly 130 (a Pythagorean quadruple).
    const PART: (Point, Point) = ([0.0; 3], [30.0, 40.0, 120.0]);

    #[test]
    fn a_box_round_a_point_in_the_middle_is_a_cube() {
        // 10 % of 130 = 13 to each side; the clearance is 2.6.
        let b = suggest_box_around_point([15.0, 20.0, 60.0], PART).unwrap();
        near(b.bounds().0, [15.0 - 13.0 - 4.6, 7.0, 47.0]);
        near(b.bounds().1, [30.0 + 2.6, 33.0, 73.0]);
        assert!(!b.covers(PART));
    }

    #[test]
    fn a_box_round_a_point_at_a_corner_reaches_outside_the_part() {
        let b = suggest_box_around_point([0.0, 40.0, 0.0], PART).unwrap();
        near(b.bounds().0, [-2.6, 27.0, -2.6]);
        near(b.bounds().1, [13.0, 42.6, 13.0]);
        // A point outside the part counts from the nearest place on its bounds.
        let far = suggest_box_around_point([-50.0, 90.0, -1.0], PART).unwrap();
        assert_eq!(far, b);
    }

    #[test]
    fn a_thin_plate_is_covered_through_its_thickness() {
        let plate = ([0.0; 3], [200.0, 100.0, 1.0]);
        let b = suggest_box_around_point([100.0, 50.0, 1.0], plate).unwrap();
        let (lo, hi) = b.bounds();
        assert!(lo[2] < 0.0 && hi[2] > 1.0);
        assert!(lo[0] > 0.0 && hi[0] < 200.0 && lo[1] > 0.0 && hi[1] < 100.0);
    }

    #[test]
    fn the_room_round_faces_follows_their_size_within_limits() {
        // Two faces, together 6 × 8 × 24: diagonal 26, half of it is 13.
        let faces = [
            ([12.0, 16.0, 48.0], [18.0, 20.0, 50.0]),
            ([13.0, 18.0, 49.0], [17.0, 24.0, 72.0]),
        ];
        let b = suggest_box_around_faces(&faces, PART).unwrap();
        near(b.bounds().0, [-2.6, 3.0, 35.0]);
        near(b.bounds().1, [32.6, 37.0, 85.0]);
        // A tiny face: at least 5 % of 130 = 6.5.
        let tiny = [([15.0, 20.0, 60.0], [15.0, 20.0, 60.0])];
        let b = suggest_box_around_faces(&tiny, PART).unwrap();
        near(b.bounds().0, [8.5, 13.5, 53.5]);
        near(b.bounds().1, [21.5, 26.5, 66.5]);
        // A long face: at most 20 % of 130 = 26, and here that is the whole part.
        let long = [([0.0; 3], [0.0, 40.0, 120.0])];
        let b = suggest_box_around_faces(&long, PART).unwrap();
        near(b.bounds().1, [26.0, 42.6, 122.6]);
        assert!(!b.covers(PART));
        assert!(
            suggest_box_around_faces(&[PART], PART)
                .unwrap()
                .covers(PART)
        );
    }

    #[test]
    fn no_box_is_suggested_from_numbers_that_make_no_sense() {
        let nan = [f64::NAN, 0.0, 0.0];
        assert_eq!(suggest_box_around_point(nan, PART), None);
        assert_eq!(suggest_box_around_point([0.0; 3], (nan, PART.1)), None);
        assert_eq!(suggest_box_around_point([0.0; 3], (PART.1, PART.0)), None);
        assert_eq!(
            suggest_box_around_point([0.0; 3], ([0.0; 3], [0.0; 3])),
            None
        );
        assert_eq!(suggest_box_around_faces(&[], PART), None);
        assert_eq!(suggest_box_around_faces(&[(nan, PART.1)], PART), None);
    }

    #[test]
    fn a_box_goes_to_its_corners_and_back() {
        let b = FineBox::from_bounds([1.0, -2.0, 3.0], [2.0, 6.0, 7.0]);
        assert_eq!(b.centre, Vec3::new(1.5, 2.0, 5.0));
        assert_eq!(b.size, Vec3::new(1.0, 8.0, 4.0));
        assert_eq!(b.bounds(), ([1.0, -2.0, 3.0], [2.0, 6.0, 7.0]));
    }

    #[test]
    fn the_mesh_starts_automatic_and_of_high_quality() {
        let m = FineMesh::default();
        let s = m.settings();
        assert_eq!(
            (s.element, s.size),
            (ElementOrder::Quadratic, MeshSize::Auto)
        );
        assert!(s.controls.is_empty() && s.adaptive.is_none());
    }
}
