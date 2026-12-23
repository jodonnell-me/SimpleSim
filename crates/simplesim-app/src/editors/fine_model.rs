//! The fine model editor (0.9.5): the name and the box; in Advanced mode also the typed
//! centre and size, the element size, the quality and the limit of the cut check. The box
//! is drawn in the 3D view, where its sides can be dragged ([`crate::fine::box_view`]).
//! OK applies `AddFineModel` or `UpdateFineModel` (one undo step).

use egui::{RichText, TextEdit, Ui};
use simplesim_core::fine_model::{self, DEFAULT_CUT_LIMIT};
use simplesim_core::fine_results::BoxSide;
use simplesim_core::run::Point;
use simplesim_core::{
    Command, DisplayUnits, ElementOrder, FineBox, FineMesh, FineModel, FineModelId, MeshSize,
    Project, Quantity, StudyId, Vec3,
};

use super::{Click, HelpArea, Verdict, header, value_of};
use crate::settings::UiMode;
use crate::summary::fmt_number;

/// Shown when the box holds the whole part.
pub const COVERS_WHOLE: &str = "The box covers the whole part, so a fine model of it would be \
     the full study again. Make the box smaller.";

/// The state of the editor.
pub struct FineModelEditor {
    /// The study.
    pub study: StudyId,
    /// The fine model being changed; `None` for a new one.
    pub edit: Option<FineModelId>,
    /// The name typed.
    pub name: String,
    /// The box as it is now (mm): what OK keeps and what is drawn.
    pub area: FineBox,
    /// Centre X, Y, Z as typed (display units).
    pub centre: [String; 3],
    /// Lengths along X, Y, Z as typed (display units).
    pub size: [String; 3],
    /// Element quality.
    pub element: ElementOrder,
    /// Automatic element size.
    pub auto_size: bool,
    /// The typed element size (display units).
    pub size_text: String,
    /// The typed limit of the cut check, in %.
    pub limit_text: String,
    /// The stored element size and limit, kept exactly while the text is not edited.
    kept: (MeshSize, f64),
    size_edited: bool,
    limit_edited: bool,
    /// The part's lowest and highest corner (mm), for the line about a box that covers it.
    pub part_bounds: Option<(Point, Point)>,
    units: DisplayUnits,
}

/// A length in display units as the boxes show it: to 0.01 mm, or finer in larger units.
/// The exact number is kept while the text is not edited.
fn shown(units: DisplayUnits, mm: f64) -> String {
    let v = units.to_display(Quantity::Length, mm);
    let per_mm = units.to_display(Quantity::Length, 1.0);
    let by = if per_mm < 0.5 { 1e4 } else { 1e2 };
    format!("{}", (v * by).round() / by + 0.0)
}

impl FineModelEditor {
    fn with(
        study: StudyId,
        edit: Option<FineModelId>,
        name: String,
        (area, mesh, limit): (FineBox, FineMesh, f64),
        part_bounds: Option<(Point, Point)>,
        units: DisplayUnits,
    ) -> Self {
        let (auto_size, size_text) = match mesh.size {
            MeshSize::Auto => (true, String::new()),
            MeshSize::Value { size } => (false, shown(units, size)),
        };
        let mut e = Self {
            study,
            edit,
            name,
            area,
            centre: Default::default(),
            size: Default::default(),
            element: mesh.element,
            auto_size,
            size_text,
            limit_text: fmt_number(limit * 100.0),
            kept: (mesh.size, limit),
            size_edited: false,
            limit_edited: false,
            part_bounds,
            units,
        };
        e.write_box();
        e
    }

    /// A new fine model of `study` with the suggested box. `None` if the study is gone.
    pub fn new(
        project: &Project,
        study: StudyId,
        area: FineBox,
        part_bounds: Option<(Point, Point)>,
    ) -> Option<Self> {
        let s = project.study(study)?;
        let name = super::next_name("Fine model", s.fine_models.iter().map(|f| f.name.as_str()));
        Some(Self::with(
            study,
            None,
            name,
            (area, FineMesh::default(), DEFAULT_CUT_LIMIT),
            part_bounds,
            project.display_units,
        ))
    }

    /// The editor of an existing fine model.
    pub fn edit(
        project: &Project,
        id: FineModelId,
        part_bounds: Option<(Point, Point)>,
    ) -> Option<Self> {
        let (s, f) = project.fine_model(id)?;
        Some(Self::with(
            s.id,
            Some(id),
            f.name.clone(),
            (f.area, f.mesh, f.cut_limit),
            part_bounds,
            project.display_units,
        ))
    }

    /// Writes the box into the boxes of the editor.
    fn write_box(&mut self) {
        let units = self.units;
        self.centre = self.area.centre.to_array().map(|v| shown(units, v));
        self.size = self.area.size.to_array().map(|v| shown(units, v));
    }

    /// Puts another box in, as "Make the area larger" does.
    pub fn set_area(&mut self, area: FineBox) {
        self.area = area;
        self.write_box();
    }

    /// Reads the typed centre and size into the box; unreadable entries keep the old box.
    fn read_box(&mut self) {
        if let Ok(area) = self.typed_box() {
            self.area = area;
        }
    }

    /// The box the typed values say. An entry that still reads as the box is shown keeps
    /// the exact number.
    fn typed_box(&self) -> Result<FineBox, String> {
        let units = self.units;
        let read = |text: &str, now: f64| {
            if text == shown(units, now) {
                return Ok(now);
            }
            value_of(text)
                .map(|v| units.from_display(Quantity::Length, v))
                .ok_or_else(|| "Type a number in every box.".to_string())
        };
        let (c, s) = (self.area.centre.to_array(), self.area.size.to_array());
        let mut centre = [0.0; 3];
        let mut size = [0.0; 3];
        for k in 0..3 {
            centre[k] = read(&self.centre[k], c[k])?;
            size[k] = read(&self.size[k], s[k])?;
        }
        if size.iter().any(|v| *v <= 0.0) {
            return Err("The sizes of the box must be above zero.".into());
        }
        Ok(FineBox {
            centre: Vec3::new(centre[0], centre[1], centre[2]),
            size: Vec3::new(size[0], size[1], size[2]),
        })
    }

    /// Moves one side of the box by `by` mm (a drag in the 3D view). The side lands on a
    /// round number of `step` mm and stays at least `step` from the opposite side.
    pub fn drag_side(&mut self, side: BoxSide, by: f64, step: f64) {
        if !(by.is_finite() && step > 0.0) {
            return;
        }
        let (mut lo, mut hi) = self.area.bounds();
        let k = side.axis();
        if side.is_high() {
            hi[k] = (hi[k] + by).max(lo[k] + step);
        } else {
            lo[k] = (lo[k] + by).min(hi[k] - step);
        }
        self.area = FineBox::from_bounds(lo, hi);
        self.write_box();
    }

    /// The mesh OK keeps.
    fn mesh(&self) -> Result<FineMesh, String> {
        let size = if self.auto_size {
            MeshSize::Auto
        } else if !self.size_edited && matches!(self.kept.0, MeshSize::Value { .. }) {
            self.kept.0
        } else {
            let v = value_of(&self.size_text).ok_or("Type a number for the element size.")?;
            MeshSize::Value {
                size: self.units.from_display(Quantity::Length, v),
            }
        };
        Ok(FineMesh {
            element: self.element,
            size,
        })
    }

    /// The limit of the cut check OK keeps (a fraction).
    fn limit(&self) -> Result<f64, String> {
        if !self.limit_edited {
            return Ok(self.kept.1);
        }
        value_of(&self.limit_text)
            .map(|v| v / 100.0)
            .ok_or_else(|| "Type a number for the limit of the cut check.".to_string())
    }

    /// Whether the box and the mesh are those of the stored fine model (results of that
    /// model then still say what is in the area).
    pub fn unchanged_area(&self, project: &Project) -> bool {
        let stored = self.edit.and_then(|id| project.fine_model(id));
        stored.is_some_and(|(_, f)| f.area == self.area && self.mesh() == Ok(f.mesh))
    }

    /// Whether the box covers the whole part.
    pub fn covers_part(&self) -> bool {
        self.part_bounds.is_some_and(|b| self.area.covers(b))
    }

    /// The command OK applies; `Ok(None)` when nothing was changed.
    pub fn verdict(&self, project: &Project) -> Verdict {
        let Some(study) = project.study(self.study) else {
            return Err("The study is no longer in the project.".into());
        };
        if let Some(why) = fine_model::refusal(project, study) {
            return Err(why);
        }
        if self.name.trim().is_empty() {
            return Err("Give the fine model a name.".into());
        }
        let area = self.typed_box()?;
        let mesh = self.mesh()?;
        let cut_limit = self.limit()?;
        let name = self.name.trim().to_string();
        let model = FineModel {
            id: self.edit.unwrap_or(FineModelId(0)),
            name: name.clone(),
            area,
            mesh,
            cut_limit,
        };
        if let Some(problem) = model.problems().into_iter().next() {
            let mut first = problem.chars();
            let head: String = first
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .collect();
            return Err(format!("{head}{}.", first.as_str()));
        }
        Ok(match self.edit {
            None => Some(Command::AddFineModel {
                study: self.study,
                name,
                area,
                mesh,
                cut_limit,
            }),
            Some(id) => match project.fine_model(id) {
                None => return Err("The fine model is no longer in the project.".into()),
                Some((_, old)) if *old == model => None,
                Some(_) => Some(Command::UpdateFineModel {
                    id,
                    name,
                    area,
                    mesh,
                    cut_limit,
                }),
            },
        })
    }
}

/// Draws the editor. `items` draws the list of loads and fixtures in the area.
pub fn draw(
    editor: &mut FineModelEditor,
    project: &Project,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Fine model", verdict, HelpArea::FineModel);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(150.0));
    });

    ui.add_space(4.0);
    let heading = ui.label(RichText::new("Area (box)").strong());
    crate::ui_help::meta(ui, heading, crate::ui_help::more::ids::FINE_AREA);
    ui.label(RichText::new("Drag its square handles to move the sides.").weak());
    let unit = editor.units.unit_label(Quantity::Length);
    if mode == UiMode::Advanced {
        let mut changed = false;
        egui::Grid::new("fine_box_grid")
            .num_columns(3)
            .show(ui, |ui| {
                ui.label("");
                ui.label(format!("Centre ({unit})"));
                ui.label(format!("Size ({unit})"));
                ui.end_row();
                for (k, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
                    ui.label(axis);
                    for text in [&mut editor.centre[k], &mut editor.size[k]] {
                        changed |= ui
                            .add(TextEdit::singleline(text).desired_width(70.0))
                            .changed();
                    }
                    ui.end_row();
                }
            });
        if changed {
            editor.read_box();
        }
    } else {
        let [x, y, z] = editor.size.clone();
        ui.label(format!("Size: {x} \u{d7} {y} \u{d7} {z} {unit}"));
    }
    if editor.covers_part() {
        ui.label(
            RichText::new(COVERS_WHOLE)
                .color(crate::layout::attention_color(ui.visuals().dark_mode)),
        );
    }

    if mode == UiMode::Advanced {
        ui.add_space(4.0);
        ui.label(RichText::new("Fine mesh").strong());
        ui.horizontal(|ui| {
            ui.radio_value(&mut editor.element, ElementOrder::Quadratic, "High quality");
            ui.radio_value(&mut editor.element, ElementOrder::Linear, "Draft (fast)");
        });
        ui.checkbox(&mut editor.auto_size, "Automatic element size");
        if !editor.auto_size {
            ui.horizontal(|ui| {
                ui.label("Element size");
                let r = ui.add(TextEdit::singleline(&mut editor.size_text).desired_width(60.0));
                editor.size_edited |= r.changed();
                ui.label(unit);
            });
        }
        ui.horizontal(|ui| {
            ui.label("Cut check: warn above");
            let r = ui.add(TextEdit::singleline(&mut editor.limit_text).desired_width(36.0));
            editor.limit_edited |= r.changed();
            let percent = ui.label("%");
            crate::ui_help::meta(ui, percent, crate::ui_help::more::ids::FINE_CUT_LIMIT);
        });
    }
    if fine_model::full_study_is_draft(project, editor.study) {
        ui.add_space(4.0);
        ui.label(RichText::new(crate::fine::DRAFT_NOTE).weak());
    }
    click
}
