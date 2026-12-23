//! The joint editor and the gap limit of a study (0.9.4). A joint glues the faces of one
//! part to those of another; the automatic ones can be renamed, changed or switched off,
//! and joints can be added by picking faces on two parts.

use egui::{RichText, Ui};
use simplesim_core::assembly::{Joint, JointKind};
use simplesim_core::{Command, JointId, Project, Quantity, Study, StudyId};

use super::picks::{self, Picks};
use super::{Click, HelpArea, Verdict, header, value_of};
use crate::settings::UiMode;

/// The editor of one joint.
pub struct JointEditor {
    /// The joint being changed; `None` for a new one.
    pub id: Option<JointId>,
    /// The study.
    pub study: StudyId,
    /// Its name.
    pub name: String,
    /// Bonded, Sliding or Not joined.
    pub kind: JointKind,
    /// The faces: the first side first.
    pub picks: Picks,
    /// The gap that counts as touching for this joint, in display units; empty: the
    /// study's.
    pub gap: String,
    /// The joint as it was, when editing.
    old: Option<Joint>,
}

fn gap_text(project: &Project, gap: Option<f64>) -> String {
    gap.map_or_else(String::new, |g| {
        super::input_text(project.display_units.to_display(Quantity::Length, g))
    })
}

/// The typed gap in mm; `Ok(None)` for an empty box.
fn read_gap(project: &Project, text: &str) -> Result<Option<f64>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let value = value_of(text).filter(|v| *v > 0.0);
    value
        .map(|v| Some(project.display_units.from_display(Quantity::Length, v)))
        .ok_or_else(|| "The gap must be a number above zero, or empty.".into())
}

impl JointEditor {
    /// An editor for a new joint of `study`.
    pub fn new(study: &Study) -> Self {
        Self {
            id: None,
            study: study.id,
            name: String::new(),
            kind: JointKind::Bonded,
            picks: Vec::new(),
            gap: String::new(),
            old: None,
        }
    }

    /// An editor on an existing joint.
    pub fn edit(project: &Project, id: JointId) -> Option<Self> {
        let (study, joint) = project.joint(id)?;
        let picks = [&joint.a, &joint.b]
            .into_iter()
            .filter_map(|t| picks::of_target(project, t))
            .filter(|(_, faces)| !faces.is_empty())
            .collect();
        Some(Self {
            id: Some(id),
            study: study.id,
            name: joint.name.clone(),
            kind: joint.kind,
            picks,
            gap: gap_text(project, joint.gap_limit),
            old: Some(joint.clone()),
        })
    }

    /// A click on a face of a part of the study.
    pub fn face_clicked(
        &mut self,
        part: simplesim_core::PartId,
        face: simplesim_core::FaceId,
    ) -> Result<(), String> {
        picks::click(&mut self.picks, part, face, 2)
    }

    /// The commands OK applies (none when nothing changed), or why OK is off.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        let gap_limit = read_gap(project, &self.gap)?;
        let [a, b] = [0, 1].map(|i| self.picks.get(i));
        let (Some(a), Some(b)) = (a, b) else {
            return Err("Pick faces on two parts.".into());
        };
        let old = self.old.as_ref();
        let a = picks::target_of(project, a, old.map(|j| &j.a));
        let b = picks::target_of(project, b, old.map(|j| &j.b));
        let command = match old {
            None => Command::AddJoint {
                study: self.study,
                name: self.name.clone(),
                a,
                b,
                kind: self.kind,
                gap_limit,
            },
            Some(j) => {
                if (j.name.as_str(), j.kind, j.gap_limit)
                    == (self.name.trim(), self.kind, gap_limit)
                    && j.a == a
                    && j.b == b
                {
                    return Ok(Vec::new());
                }
                Command::UpdateJoint {
                    id: j.id,
                    name: self.name.clone(),
                    a,
                    b,
                    kind: self.kind,
                    gap_limit,
                }
            }
        };
        picks::plan(project, |g| g.apply(command).map(drop))
    }

    /// The name of the undo step.
    pub fn description(&self) -> String {
        match &self.old {
            None => "Add joint".to_string(),
            Some(j) => format!("Change joint '{}'", j.name),
        }
    }

    /// OK's state.
    pub fn verdict(&self, project: &Project) -> Verdict {
        self.commands(project).map(|c| c.into_iter().next())
    }
}

/// Draws the editor.
pub fn draw(
    editor: &mut JointEditor,
    project: &Project,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Joint", verdict, HelpArea::FaceGroup);
    ui.add_space(4.0);
    ui.label(RichText::new("Name").strong());
    ui.add(
        egui::TextEdit::singleline(&mut editor.name)
            .hint_text("Named after the parts")
            .desired_width(200.0),
    );
    ui.add_space(4.0);
    ui.label(RichText::new("The faces").strong());
    // A joint that is already Sliding is shown as it is, in Simple mode too.
    let sliding = mode == UiMode::Advanced
        || editor
            .old
            .as_ref()
            .is_some_and(|j| j.kind == JointKind::Sliding);
    for kind in [JointKind::Bonded, JointKind::Sliding, JointKind::NotJoined] {
        if kind == JointKind::Sliding && !sliding {
            continue;
        }
        let what = match kind {
            JointKind::Bonded => "are glued and move as one",
            JointKind::Sliding => "can slide, but not separate",
            JointKind::NotJoined => "do not hold each other",
        };
        ui.radio_value(&mut editor.kind, kind, format!("{}: {what}", kind.label()));
    }
    for (i, title) in ["First part's faces", "Second part's faces"]
        .iter()
        .enumerate()
    {
        let side = editor.picks.get_mut(i);
        picks::side_box(project, ui, title, "Click a face of a part", side);
    }
    editor.picks.retain(|(_, faces)| !faces.is_empty());
    if mode == UiMode::Advanced {
        ui.add_space(6.0);
        let unit = project.display_units.unit_label(Quantity::Length);
        ui.label(RichText::new(format!("Gap that counts as touching ({unit})")).strong());
        ui.add(
            egui::TextEdit::singleline(&mut editor.gap)
                .hint_text("The study's")
                .desired_width(90.0),
        );
    }
    if let Some(facts) = editor.old.as_ref().and_then(|j| j.facts) {
        ui.add_space(4.0);
        let units = project.display_units;
        ui.label(
            RichText::new(format!(
                "Joined area {}, largest gap {}",
                units.value_text(Quantity::Area, facts.area),
                units.value_text(Quantity::Length, facts.gap),
            ))
            .weak(),
        );
    }
    click
}

/// The gap that counts as touching for a whole study.
pub struct GapEditor {
    /// The study.
    pub study: StudyId,
    /// Display units; empty: the default.
    pub gap: String,
    start: Option<f64>,
}

impl GapEditor {
    /// The editor for `study`.
    pub fn new(project: &Project, study: &Study) -> Self {
        let start = study.assembly.gap_limit;
        Self {
            study: study.id,
            gap: gap_text(project, start),
            start,
        }
    }

    /// The commands OK applies.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        let gap_limit = read_gap(project, &self.gap)?;
        if gap_limit == self.start {
            return Ok(Vec::new());
        }
        picks::plan(project, |g| {
            g.apply(Command::SetGapLimit {
                study: self.study,
                gap_limit,
            })
            .map(drop)
        })
    }

    /// OK's state.
    pub fn verdict(&self, project: &Project) -> Verdict {
        self.commands(project).map(|c| c.into_iter().next())
    }
}

/// Draws the gap editor.
pub fn draw_gap(
    editor: &mut GapEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(
        ui,
        "Gap that counts as touching",
        verdict,
        HelpArea::FaceGroup,
    );
    ui.add_space(4.0);
    let units = project.display_units;
    let unit = units.unit_label(Quantity::Length);
    ui.label(format!("Gap ({unit})"));
    ui.add(
        egui::TextEdit::singleline(&mut editor.gap)
            .hint_text("Default")
            .desired_width(90.0),
    );
    ui.label(
        RichText::new(
            "Faces closer than this are joined. Empty: 0.01 mm or 0.01 % of the assembly \
             size, whichever is larger.",
        )
        .weak(),
    );
    click
}
