//! The Move part editor (0.9.4): typed values (how far the part is moved from its place in
//! the CAD file and how far it is turned about its own middle), or a picked face put
//! against a face of another part. OK applies `Command::SetPartPlacement`.

use std::sync::Arc;

use egui::{RichText, Ui};
use simplesim_core::{
    Command, FaceId, Part, PartId, Placement, Project, Quantity, Session, Study, Vec3,
};

use super::{Click, HelpArea, Verdict, face_label, header};
use crate::view3d::{PartDisplay, PartState};

/// The editor's entries.
pub struct MovePartEditor {
    /// The part to move.
    pub part: PartId,
    /// Move X, Y, Z from the CAD position, in display units.
    pub moved: [String; 3],
    /// Turns about X, then Y, then Z, in degrees.
    pub angles: [String; 3],
    /// The entries as the editor opened (unchanged entries change nothing).
    start: ([String; 3], [String; 3]),
    /// The face of this part to put against another.
    pub moving: Option<FaceId>,
    /// The face of another part to put it against.
    pub target: Option<(PartId, FaceId)>,
    /// Faces point the same way (flush) instead of against each other.
    pub same_way: bool,
    /// Distance left between the two faces, in display units.
    pub gap: String,
    /// Why the two faces cannot be put together.
    pub problem: Option<String>,
    /// The middle of the part (by face area) where the CAD file has it (mm).
    middle: Vec3,
    /// The part drawn at the typed place, before OK.
    preview: Option<(Placement, Arc<PartDisplay>)>,
}

fn number(v: f64) -> String {
    // Without float noise; `+ 0.0` turns -0 into 0.
    format!("{}", (v * 1e6).round() / 1e6 + 0.0)
}

fn middle_of(part: &Part) -> Vec3 {
    let faces = part.file_faces();
    let area: f64 = faces.iter().map(|f| f.area).sum();
    if area <= 0.0 {
        return Vec3::default();
    }
    let mean = |k: usize| {
        faces
            .iter()
            .map(|f| f.centroid.to_array()[k] * f.area)
            .sum::<f64>()
            / area
    };
    Vec3::new(mean(0), mean(1), mean(2))
}

impl MovePartEditor {
    /// A new editor on `part`, showing where it is now. `None` if the part is gone.
    pub fn new(project: &Project, part: PartId) -> Option<Self> {
        let p = project.part(part)?;
        let mut e = Self {
            part,
            moved: Default::default(),
            angles: Default::default(),
            start: Default::default(),
            moving: None,
            target: None,
            same_way: false,
            gap: "0".into(),
            problem: None,
            middle: middle_of(p),
            preview: None,
        };
        e.show_place(project, p.placement.unwrap_or_default());
        e.start = (e.moved.clone(), e.angles.clone());
        Some(e)
    }

    /// Writes a place into the boxes.
    fn show_place(&mut self, project: &Project, place: Placement) {
        let units = project.display_units;
        let by = place.point(self.middle).minus(self.middle);
        self.moved = by
            .to_array()
            .map(|v| number(units.to_display(Quantity::Length, v)));
        self.angles = place.angles_deg.map(number);
    }

    /// The place the boxes say, `None` for the CAD position.
    pub fn placement(&self, project: &Project) -> Result<Option<Placement>, String> {
        let units = project.display_units;
        let read = |text: &str| {
            super::value_of(text).ok_or_else(|| "Type a number in every box.".to_string())
        };
        let mut by = [0.0; 3];
        let mut angles = [0.0; 3];
        for k in 0..3 {
            by[k] = units.from_display(Quantity::Length, read(&self.moved[k])?);
            angles[k] = read(&self.angles[k])?;
        }
        let place = Placement::about(self.middle, angles, Vec3::new(by[0], by[1], by[2]));
        Ok((!place.is_identity()).then_some(place))
    }

    /// The command OK applies; `Ok(None)` when nothing was changed.
    pub fn verdict(&self, project: &Project) -> Verdict {
        if project.part(self.part).is_none() {
            return Err("The part is no longer in the project.".into());
        }
        if (&self.moved, &self.angles) == (&self.start.0, &self.start.1) {
            return Ok(None);
        }
        let command = Command::SetPartPlacement {
            part: self.part,
            placement: self.placement(project)?,
        };
        // The core says why a part cannot be moved (split lines, 2D shapes).
        Session::new(project.clone())
            .apply(command.clone())
            .map_err(|e| e.to_string())?;
        Ok(Some(command))
    }

    /// A click on a face in the view: one of this part's is the face to move, one of another
    /// part's the face to put it against. Both picked fills in the boxes.
    pub fn face_clicked(&mut self, project: &Project, part: PartId, face: FaceId) {
        if part == self.part {
            self.moving = (self.moving != Some(face)).then_some(face);
        } else {
            let pick = Some((part, face));
            self.target = if self.target == pick { None } else { pick };
        }
        self.put_together(project);
    }

    /// Fills the boxes with the place that puts the two picked faces together.
    pub fn put_together(&mut self, project: &Project) {
        self.problem = None;
        let (Some(moving), Some((other, fixed))) = (self.moving, self.target) else {
            return;
        };
        let Some(part) = project.part(self.part) else {
            return;
        };
        let found = part.find_face(moving).zip(
            project
                .part(other)
                .and_then(|o| o.find_face(fixed))
                .cloned(),
        );
        let Some((moving, fixed)) = found else {
            return;
        };
        let Some(gap) = super::value_of(&self.gap) else {
            self.problem = Some("Type a number for the gap.".into());
            return;
        };
        let gap = project.display_units.from_display(Quantity::Length, gap);
        // From where the part is now: the picked faces are stored there.
        match part
            .placement
            .unwrap_or_default()
            .put_face_on(moving, &fixed, self.same_way, gap)
        {
            Ok(place) => self.show_place(project, place),
            Err(why) => self.problem = Some(why),
        }
    }

    /// Keeps the drawing of the part at the typed place up to date.
    pub fn update_preview(&mut self, project: &Project, shown: Option<&PartState>) {
        let (Some(part), Some(PartState::Ready(display))) = (project.part(self.part), shown) else {
            return;
        };
        let now = part.placement.unwrap_or_default();
        let Ok(typed) = self.placement(project) else {
            return;
        };
        let typed = typed.unwrap_or_default();
        if (&self.moved, &self.angles) == (&self.start.0, &self.start.1) {
            self.preview = None;
        } else if self.preview.as_ref().is_none_or(|(at, _)| *at != typed) {
            let motion = now.inverse().then(&typed);
            let moved = motion.display(&display.mesh);
            self.preview = Some((typed, Arc::new(PartDisplay::new(Arc::new(moved)))));
        }
    }

    /// The drawing at the typed place, if the entries differ from where the part is.
    pub fn preview(&self) -> Option<&Arc<PartDisplay>> {
        self.preview.as_ref().map(|p| &p.1)
    }
}

/// Draws the editor.
pub fn draw(
    editor: &mut MovePartEditor,
    project: &Project,
    _study: Option<&Study>,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Move part", verdict, HelpArea::FaceGroup);
    let name = |id: PartId| project.part(id).map_or("", |p| p.name.as_str());
    ui.add_space(4.0);
    ui.label(RichText::new(name(editor.part)).strong());

    let unit = project.display_units.unit_label(Quantity::Length);
    ui.add_space(6.0);
    ui.label(RichText::new(format!("Move from the CAD position ({unit})")).strong());
    for (k, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(axis);
            ui.add(egui::TextEdit::singleline(&mut editor.moved[k]).desired_width(90.0));
        });
    }
    ui.add_space(4.0);
    ui.label(RichText::new("Turn about its middle (degrees)").strong());
    for (k, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(axis);
            ui.add(egui::TextEdit::singleline(&mut editor.angles[k]).desired_width(90.0));
        });
    }
    if ui
        .button("Back to the CAD position")
        .on_hover_text("Where the CAD file has the part")
        .clicked()
    {
        editor.show_place(project, Placement::default());
    }

    ui.add_space(8.0);
    ui.label(RichText::new("Or put a face against another").strong());
    let face = |part: PartId, id: FaceId| {
        let kind = project.part(part).and_then(|p| p.find_face(id));
        face_label(id, kind.map(|f| f.kind))
    };
    ui.label(match editor.moving {
        Some(f) => format!("This part: {}", face(editor.part, f)),
        None => "This part: click a face of it".to_string(),
    });
    ui.label(match editor.target {
        Some((p, f)) => format!("Against: {} of '{}'", face(p, f), name(p)),
        None => "Against: click a face of another part".to_string(),
    });
    let mut changed = ui
        .checkbox(&mut editor.same_way, "Faces point the same way (flush)")
        .changed();
    ui.horizontal(|ui| {
        ui.label(format!("Gap ({unit})"));
        changed |= ui
            .add(egui::TextEdit::singleline(&mut editor.gap).desired_width(70.0))
            .changed();
    });
    if changed {
        editor.put_together(project);
    }
    if let Some(why) = &editor.problem {
        ui.label(RichText::new(why).color(ui.visuals().warn_fg_color));
    }
    click
}
