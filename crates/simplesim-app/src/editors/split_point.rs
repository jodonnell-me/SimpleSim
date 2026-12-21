//! The split point editor (`docs/UI.md`, "0.9.3 — owner decisions", part 3): in a 2D study
//! an edge of the shape is divided at a point, given as a distance from one end of the edge
//! or as a % of its length. The face-on view marks the two ends ("Start" and "End") and the
//! point.
//!
//! As in [`super::split_line`], the pieces come from a preview worked out on another thread
//! ([`simplesim_mesh::split::preview_point`]), and OK applies `AddSplitPoint` (or
//! `UpdateSplitPoint` and `Rename`) built from it.

use std::collections::BTreeSet;

use egui::{Align2, Color32, FontId, Painter, Rect, RichText, Stroke, TextEdit, Ui, vec2};
use simplesim_core::split::{EdgeEnd, SplitAt, SplitPoint, SplitPointPlace, plan};
use simplesim_core::{
    Command, EdgeId, Project, Quantity, Section, SectionEdge, SectionId, SplitId, Vec3,
};
use simplesim_mesh::split::{PointPreview, preview_point};

use super::fixture_kinds::tidy;
use super::split_line::{notes, sentence};
use super::splits::{Preview, part_name_taken};
use super::{Click, HelpArea, Verdict, edges, header, value_of};
use crate::view3d::Camera;

/// What the preview was asked for: the place and the section's other points.
type Key = (SplitPointPlace, Vec<SplitPoint>);

/// The state of the split point editor.
pub struct SplitPointEditor {
    /// The split point being changed, or `None` for a new one.
    pub edit: Option<SplitId>,
    /// The section (the 2D shape).
    pub section: SectionId,
    /// The name, for example "Split point 1".
    pub name: String,
    /// The edge to split (whole).
    pub edge: Option<EdgeId>,
    /// The amount is a % of the length, not a distance.
    pub percent: bool,
    /// The distance (display length units) or the %.
    pub amount: String,
    /// The end the amount is measured from.
    pub from: EdgeEnd,
    /// The preview.
    pub(crate) preview: Preview<Key, PointPreview>,
    /// What OK would make need edges again.
    pub notes: Vec<String>,
    /// The name and place when the editor opened.
    start: Option<(String, SplitPointPlace)>,
}

/// The next free name "Split point N" over all sections.
pub fn next_point_name(project: &Project) -> String {
    let taken = project.sections.iter().flat_map(|s| &s.split_points);
    super::next_name("Split point", taken.map(|p| p.name.as_str()))
}

impl SplitPointEditor {
    /// A new point on `section`; `edge` (a piece counts as its whole edge) already picked.
    pub fn new(project: &Project, section: SectionId, edge: Option<EdgeId>) -> Self {
        let mut e = Self {
            edit: None,
            section,
            name: next_point_name(project),
            edge: None,
            percent: true,
            amount: "50".into(),
            from: EdgeEnd::Start,
            preview: Preview::default(),
            notes: Vec::new(),
            start: None,
        };
        if let Some(edge) = edge {
            e.edge_clicked(edge, project);
        }
        e
    }

    /// The editor for an existing split point.
    pub fn edit(project: &Project, id: SplitId) -> Option<Self> {
        let (section, point) = project.split_point(id)?;
        let units = project.display_units;
        let mut e = Self::new(project, section.id, Some(point.place.edge));
        e.edit = Some(id);
        e.name = point.name.clone();
        e.from = point.place.from;
        match point.place.at {
            SplitAt::Distance { distance } => {
                e.percent = false;
                e.amount = tidy(units.to_display(Quantity::Length, distance));
            }
            SplitAt::Percent { percent } => {
                e.percent = true;
                e.amount = tidy(percent);
            }
        }
        e.start = e.place(project).ok().map(|p| (point.name.clone(), p));
        Some(e)
    }

    /// A click on an edge (or a piece of one) in the face-on view.
    pub fn edge_clicked(&mut self, edge: EdgeId, project: &Project) {
        let whole = project
            .section(self.section)
            .and_then(|s| s.whole_edge_of(edge));
        self.edge = Some(whole.unwrap_or(edge));
    }

    fn whole<'a>(&self, section: &'a Section) -> Option<&'a SectionEdge> {
        let edge = self.edge?;
        section.whole_edges().iter().find(|e| e.id == edge)
    }

    /// The place the entries give, or the plain reason they give none.
    pub fn place(&self, project: &Project) -> Result<SplitPointPlace, String> {
        let units = project.display_units;
        let edge = self.edge.ok_or("Click the edge to split in the 2D view.")?;
        let text = self.amount.trim();
        if text.is_empty() {
            return Err("Type where the point is on the edge.".into());
        }
        let v = value_of(text).ok_or_else(|| format!("'{text}' is not a number."))?;
        let at = if self.percent {
            SplitAt::Percent { percent: v }
        } else {
            SplitAt::Distance {
                distance: units.from_display(Quantity::Length, v),
            }
        };
        Ok(SplitPointPlace {
            edge,
            from: self.from,
            at,
        })
    }

    fn unchanged(&self, place: &SplitPointPlace) -> bool {
        self.start.as_ref().is_some_and(|(_, p)| p == place)
    }

    fn wanted(&self, project: &Project) -> Option<Key> {
        let section = project.section(self.section)?;
        let place = self.place(project).ok()?;
        place
            .problem(section)
            .is_none()
            .then(|| (place, section.split_points.clone()))
    }

    /// Starts or collects the preview. True while it is running.
    pub fn sync(&mut self, project: &Project) -> bool {
        let wanted = self.wanted(project);
        let (name, replacing) = (self.name.clone(), self.edit);
        let section = project.section(self.section);
        let part = section.and_then(|s| project.part(s.part));
        let busy = self.preview.sync(wanted.clone(), |key| {
            let both = part.cloned().zip(section.cloned());
            let place = key.0;
            move || match both {
                Some((part, section)) => preview_point(&part, &section, &name, &place, replacing)
                    .map_err(|e| e.to_string()),
                None => Err("The 2D shape is not in the project.".into()),
            }
        });
        self.notes = match (&wanted, self.command(project)) {
            (Some(_), Ok(Some(c))) => plan(project, &c).map(|p| p.lines).unwrap_or_default(),
            _ => Vec::new(),
        };
        busy
    }

    /// True while the preview is being worked out.
    pub fn is_loading(&self) -> bool {
        self.preview.is_busy()
    }

    fn command(&self, project: &Project) -> Result<Option<Command>, String> {
        let section = project
            .section(self.section)
            .ok_or_else(|| "The 2D shape is no longer in the project.".to_owned())?;
        let place = self.place(project)?;
        if self.edit.is_some() && self.unchanged(&place) {
            return Ok(None);
        }
        if let Some(problem) = place.problem(section) {
            return Err(sentence(&problem));
        }
        let key = (place, section.split_points.clone());
        let preview = match self.preview.get(&key) {
            None => return Err("Working out the split…".into()),
            Some(Err(message)) => return Err(message.clone()),
            Some(Ok(p)) => p,
        };
        let divided = preview.divided.clone();
        let place = place.on_whole_edge(section);
        Ok(Some(match self.edit {
            Some(id) => Command::UpdateSplitPoint { id, place, divided },
            None => Command::AddSplitPoint {
                section: self.section,
                name: self.name.trim().to_owned(),
                place,
                divided,
            },
        }))
    }

    /// Every command OK applies, in order.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the split point a name.".into());
        }
        if part_name_taken(project, self.edit, name) {
            return Err(format!("Another split is already called '{name}'."));
        }
        let mut out: Vec<Command> = self.command(project)?.into_iter().collect();
        if let (Some(id), Some((old, _))) = (self.edit, &self.start)
            && old != name
        {
            out.push(Command::Rename {
                id: id.0,
                name: name.to_owned(),
            });
        }
        Ok(out)
    }

    /// What OK would do, or why it cannot yet.
    pub fn verdict(&self, project: &Project) -> Verdict {
        Ok(self.commands(project)?.into_iter().next())
    }

    /// The name of the undo step when OK makes more than one command.
    pub fn description(&self) -> String {
        format!("Change split point '{}'", self.name.trim())
    }

    /// The edges to draw as selected: every piece of the picked whole edge.
    pub fn shown_edges(&self, project: &Project) -> BTreeSet<EdgeId> {
        let Some(edge) = self.edge else {
            return BTreeSet::new();
        };
        project
            .section(self.section)
            .and_then(|s| s.pieces_of(edge))
            .map_or_else(|| BTreeSet::from([edge]), |p| p.into_iter().collect())
    }

    /// Draws the ends of the picked edge ("Start" and "End", the one measured from
    /// filled) and the split point over the face-on view.
    pub fn draw_marks(
        &self,
        painter: &Painter,
        camera: &Camera,
        rect: Rect,
        project: &Project,
        dark: bool,
    ) {
        let at = |p: Vec3| {
            crate::view3d::section2d::project_point(
                camera,
                rect,
                glam::Vec3::new(p.x as f32, p.y as f32, p.z as f32),
            )
        };
        let Some(edge) = project.section(self.section).and_then(|s| self.whole(s)) else {
            return;
        };
        let text = if dark { Color32::WHITE } else { Color32::BLACK };
        for (end, point, label) in [
            (EdgeEnd::Start, edge.start, "Start"),
            (EdgeEnd::End, edge.end, "End"),
        ] {
            let Some(s) = at(point) else {
                continue;
            };
            if self.from == end {
                painter.circle_filled(s, 6.0, text);
            } else {
                painter.circle_stroke(s, 6.0, Stroke::new(2.0, text));
            }
            painter.text(
                s + vec2(10.0, -10.0),
                Align2::LEFT_BOTTOM,
                label,
                FontId::proportional(14.0),
                text,
            );
        }
        if let Some(key) = self.wanted(project)
            && let Some(Ok(p)) = self.preview.get(&key)
            && let Some(s) = at(Vec3::new(p.at[0], p.at[1], p.at[2]))
        {
            painter.circle_filled(s, 6.0, Color32::from_rgb(220, 40, 40));
            painter.circle_stroke(s, 6.0, Stroke::new(1.5, Color32::WHITE));
        }
    }
}

/// Draws the editor.
pub fn draw(
    editor: &mut SplitPointEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Split point", verdict, HelpArea::Loads);
    let units = project.display_units;
    let unit = units.unit_label(Quantity::Length);
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Divides an edge of the 2D shape so that a load or fixture can act on a piece of \
             it. The shape does not change.",
        )
        .weak(),
    );
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    ui.add_space(4.0);
    ui.label(RichText::new("Edge").strong());
    match editor.edge {
        Some(e) => {
            ui.label(edges::edge_label(project, Some(editor.section), e));
        }
        None => {
            ui.label(RichText::new("Click an edge in the 2D view.").weak());
        }
    }
    ui.add_space(4.0);
    ui.label("Measured from");
    let whole = project
        .section(editor.section)
        .and_then(|s| editor.whole(s));
    for (end, label) in [(EdgeEnd::Start, "Start"), (EdgeEnd::End, "End")] {
        let place = whole.map(|e| {
            let p = if end == EdgeEnd::Start {
                e.start
            } else {
                e.end
            };
            let show = |v: f64| tidy(units.to_display(Quantity::Length, v));
            format!(" at ({}, {}, {}) {unit}", show(p.x), show(p.y), show(p.z))
        });
        ui.radio_value(
            &mut editor.from,
            end,
            format!("{label}{}", place.unwrap_or_default()),
        );
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.radio_value(&mut editor.percent, true, "% of length");
        ui.radio_value(&mut editor.percent, false, format!("Distance ({unit})"));
    });
    ui.horizontal(|ui| {
        ui.label(if editor.percent { "%" } else { unit });
        ui.add(TextEdit::singleline(&mut editor.amount).desired_width(70.0));
    });
    notes(ui, &editor.notes);
    click
}
