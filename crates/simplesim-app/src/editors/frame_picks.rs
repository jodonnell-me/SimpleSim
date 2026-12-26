//! Beams and points of a frame picked in the 3D view by a load or fixture editor (0.9.6).

use std::collections::BTreeSet;

use egui::{RichText, Ui};
use simplesim_core::{BeamId, BeamPointId, FaceId, FrameId, Project, Study, Target};

use crate::view3d::thin::face_point;

/// Why a second frame, or beams together with points, are not taken.
pub const ONE_KIND: &str =
    "Pick beams or points of one set of beams, not both. Make a second one for the other.";

/// The reason OK is off when beams or points are picked together with faces or edges.
pub const NOT_WITH_FACES: &str =
    "Pick faces, edges, beams or points, not several of them. Make a second one for the other.";

/// What an editor can put on beams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnBeams {
    /// Whole beams or points.
    BeamsOrPoints,
    /// Points only.
    Points,
    /// Nothing: it needs faces.
    Nothing,
}

/// Why OK is off when an editor has no part to pick on: in a study with beams only, what to
/// click instead, or that this cannot go on beams.
pub fn without_part(project: &Project, study: &Study, takes: OnBeams) -> String {
    let beams_only =
        study.parts().is_empty() && study.frames().iter().any(|f| project.frame(*f).is_some());
    match takes {
        _ if !beams_only => "Import a part first.",
        OnBeams::BeamsOrPoints => "Click a beam or one of its points in the 3D view.",
        OnBeams::Points => "Click a point of a beam in the 3D view.",
        OnBeams::Nothing => super::NOT_ON_BEAMS,
    }
    .to_owned()
}

/// The picked beams or points.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FramePicks {
    /// The frame they belong to.
    pub frame: Option<FrameId>,
    /// Whole beams.
    pub beams: BTreeSet<BeamId>,
    /// Points.
    pub points: BTreeSet<BeamPointId>,
}

impl FramePicks {
    /// The picks of a load or fixture that is on beams or points (empty otherwise).
    pub fn of(target: &Target) -> Self {
        match target {
            Target::Beams { frame, beams } => Self {
                frame: Some(*frame),
                beams: beams.iter().copied().collect(),
                points: BTreeSet::new(),
            },
            Target::BeamPoints { frame, points } => Self {
                frame: Some(*frame),
                beams: BTreeSet::new(),
                points: points.iter().copied().collect(),
            },
            _ => Self::default(),
        }
    }

    /// True when nothing is picked.
    pub fn is_empty(&self) -> bool {
        self.beams.is_empty() && self.points.is_empty()
    }

    /// A click in the drawing of a frame: adds the beam or point, or removes it.
    pub fn click(&mut self, frame: FrameId, face: FaceId) -> Result<(), String> {
        if !self.is_empty() && self.frame != Some(frame) {
            return Err(ONE_KIND.into());
        }
        self.frame = Some(frame);
        match face_point(face) {
            Some(point) if self.beams.is_empty() => {
                if !self.points.remove(&point) {
                    self.points.insert(point);
                }
            }
            None if self.points.is_empty() => {
                let beam = BeamId(face.0);
                if !self.beams.remove(&beam) {
                    self.beams.insert(beam);
                }
            }
            _ => return Err(ONE_KIND.into()),
        }
        Ok(())
    }

    /// What the picks stand for; `None` when nothing is picked.
    pub fn target(&self) -> Option<Target> {
        let frame = self.frame?;
        if !self.beams.is_empty() {
            Some(Target::Beams {
                frame,
                beams: self.beams.iter().copied().collect(),
            })
        } else if !self.points.is_empty() {
            Some(Target::BeamPoints {
                frame,
                points: self.points.iter().copied().collect(),
            })
        } else {
            None
        }
    }

    /// The picked beams and points with a button to clear them. Nothing when empty.
    pub fn draw(&mut self, project: &Project, ui: &mut Ui) {
        let Some(frame) = self.frame.filter(|_| !self.is_empty()) else {
            return;
        };
        let name = project.frame(frame).map_or("", |f| f.name.as_str());
        let count = |n: usize, one: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {one}s"),
        };
        let what = if self.beams.is_empty() {
            count(self.points.len(), "point")
        } else {
            count(self.beams.len(), "beam")
        };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(format!("{what} of '{name}' picked."));
            if ui.small_button("Clear").clicked() {
                *self = Self::default();
            }
        });
    }
}

/// The line under an editor's faces box in a project with beams.
pub fn hint(project: &Project, ui: &mut Ui) {
    if !project.frames.is_empty() {
        ui.label(RichText::new("On beams: click a beam or one of its points.").weak());
    }
}
