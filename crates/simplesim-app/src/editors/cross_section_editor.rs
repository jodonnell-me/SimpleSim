//! The cross-section editor (0.9.6): a kind, typed sizes and a small picture.

use egui::{Align2, Color32, FontId, Mesh, Pos2, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use simplesim_core::cross_section::SectionShape;
use simplesim_core::{Command, CrossSectionId, DisplayUnits, Project, Quantity};

use super::number_box::{self, Kept};
use super::{Click, HelpArea, Verdict, header, picks};

/// The kinds of section, as offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A solid round bar.
    RoundBar,
    /// A round tube.
    RoundTube,
    /// A solid rectangle.
    Rectangle,
    /// A square tube.
    SquareTube,
    /// A rectangular tube.
    RectangularTube,
    /// An I.
    I,
    /// A channel (U).
    Channel,
    /// An angle (L).
    Angle,
    /// A T.
    T,
}

impl Kind {
    /// All kinds.
    pub const ALL: [Kind; 9] = [
        Kind::RoundBar,
        Kind::RoundTube,
        Kind::Rectangle,
        Kind::SquareTube,
        Kind::RectangularTube,
        Kind::I,
        Kind::Channel,
        Kind::Angle,
        Kind::T,
    ];

    /// Its name.
    pub fn label(self) -> &'static str {
        match self {
            Self::RoundBar => "Round bar",
            Self::RoundTube => "Round tube",
            Self::Rectangle => "Rectangle",
            Self::SquareTube => "Square tube",
            Self::RectangularTube => "Rectangular tube",
            Self::I => "I section",
            Self::Channel => "Channel (U)",
            Self::Angle => "Angle (L)",
            Self::T => "T section",
        }
    }

    /// The names of its sizes.
    pub fn sizes(self) -> &'static [&'static str] {
        match self {
            Self::RoundBar => &["Diameter"],
            Self::RoundTube => &["Outside diameter", "Wall"],
            Self::Rectangle => &["Height", "Width"],
            Self::SquareTube => &["Side", "Wall"],
            Self::RectangularTube => &["Height", "Width", "Wall"],
            Self::I | Self::Channel | Self::T => &["Height", "Width", "Web", "Flange"],
            Self::Angle => &["Height", "Width", "Thickness"],
        }
    }

    /// Sizes to start with (mm): round ones in the project's units.
    fn start(self, units: DisplayUnits) -> [f64; 4] {
        if units == DisplayUnits::Ips {
            return self
                .start_inches()
                .map(|v| units.from_display(Quantity::Length, v));
        }
        match self {
            Self::RoundBar => [20.0, 0.0, 0.0, 0.0],
            Self::RoundTube => [40.0, 3.0, 0.0, 0.0],
            Self::Rectangle => [30.0, 20.0, 0.0, 0.0],
            Self::SquareTube => [40.0, 3.0, 0.0, 0.0],
            Self::RectangularTube => [60.0, 40.0, 3.0, 0.0],
            Self::I => [100.0, 55.0, 4.5, 6.0],
            Self::Channel => [100.0, 50.0, 6.0, 8.5],
            Self::Angle => [50.0, 50.0, 5.0, 0.0],
            Self::T => [50.0, 50.0, 6.0, 6.0],
        }
    }

    fn start_inches(self) -> [f64; 4] {
        match self {
            Self::RoundBar => [0.75, 0.0, 0.0, 0.0],
            Self::RoundTube | Self::SquareTube => [1.5, 0.12, 0.0, 0.0],
            Self::Rectangle => [1.25, 0.75, 0.0, 0.0],
            Self::RectangularTube => [2.5, 1.5, 0.12, 0.0],
            Self::I => [4.0, 2.25, 0.18, 0.25],
            Self::Channel => [4.0, 2.0, 0.25, 0.35],
            Self::Angle => [2.0, 2.0, 0.25, 0.0],
            Self::T => [2.0, 2.0, 0.25, 0.25],
        }
    }

    fn shape(self, s: [f64; 4]) -> SectionShape {
        match self {
            Self::RoundBar => SectionShape::RoundBar { diameter: s[0] },
            Self::RoundTube => SectionShape::RoundTube {
                diameter: s[0],
                wall: s[1],
            },
            Self::Rectangle => SectionShape::Rectangle {
                height: s[0],
                width: s[1],
            },
            Self::SquareTube => SectionShape::RectangularTube {
                height: s[0],
                width: s[0],
                wall: s[1],
            },
            Self::RectangularTube => SectionShape::RectangularTube {
                height: s[0],
                width: s[1],
                wall: s[2],
            },
            Self::I => SectionShape::ISection {
                height: s[0],
                width: s[1],
                web: s[2],
                flange: s[3],
            },
            Self::Channel => SectionShape::Channel {
                height: s[0],
                width: s[1],
                web: s[2],
                flange: s[3],
            },
            Self::Angle => SectionShape::Angle {
                height: s[0],
                width: s[1],
                thickness: s[2],
            },
            Self::T => SectionShape::TSection {
                height: s[0],
                width: s[1],
                web: s[2],
                flange: s[3],
            },
        }
    }

    /// The kind and sizes of a shape.
    pub fn of(shape: &SectionShape) -> (Kind, [f64; 4]) {
        match *shape {
            SectionShape::RoundBar { diameter } => (Self::RoundBar, [diameter, 0.0, 0.0, 0.0]),
            SectionShape::RoundTube { diameter, wall } => {
                (Self::RoundTube, [diameter, wall, 0.0, 0.0])
            }
            SectionShape::Rectangle { height, width } => {
                (Self::Rectangle, [height, width, 0.0, 0.0])
            }
            SectionShape::RectangularTube {
                height,
                width,
                wall,
            } if height == width => (Self::SquareTube, [height, wall, 0.0, 0.0]),
            SectionShape::RectangularTube {
                height,
                width,
                wall,
            } => (Self::RectangularTube, [height, width, wall, 0.0]),
            SectionShape::ISection {
                height,
                width,
                web,
                flange,
            } => (Self::I, [height, width, web, flange]),
            SectionShape::Channel {
                height,
                width,
                web,
                flange,
            } => (Self::Channel, [height, width, web, flange]),
            SectionShape::Angle {
                height,
                width,
                thickness,
            } => (Self::Angle, [height, width, thickness, 0.0]),
            SectionShape::TSection {
                height,
                width,
                web,
                flange,
            } => (Self::T, [height, width, web, flange]),
        }
    }
}

/// The editor of one cross-section.
pub struct CrossSectionEditor {
    /// The section being changed; `None` for a new one.
    pub id: Option<CrossSectionId>,
    /// Its name; empty: made from the kind and sizes.
    pub name: String,
    /// Its kind.
    pub kind: Kind,
    /// The sizes as typed, in display units.
    pub sizes: [String; 4],
    /// The stored sizes as put in the boxes.
    kept: [Option<Kept>; 4],
    /// The units the boxes are in.
    units: DisplayUnits,
}

fn texts(units: DisplayUnits, sizes: [f64; 4]) -> [String; 4] {
    sizes.map(|v| {
        if v > 0.0 {
            number_box::length_text(units, v)
        } else {
            String::new()
        }
    })
}

impl CrossSectionEditor {
    /// An editor for a new section.
    pub fn new(project: &Project) -> Self {
        let kind = Kind::RoundTube;
        Self {
            id: None,
            name: String::new(),
            kind,
            sizes: texts(project.display_units, kind.start(project.display_units)),
            kept: Default::default(),
            units: project.display_units,
        }
    }

    /// An editor on an existing section.
    pub fn edit(project: &Project, id: CrossSectionId) -> Option<Self> {
        let section = project.cross_section(id)?;
        let (kind, sizes) = Kind::of(&section.shape);
        let units = project.display_units;
        let kept = sizes.map(|mm| (mm > 0.0).then(|| Kept::new(units, mm)));
        Some(Self {
            id: Some(id),
            name: section.name.clone(),
            kind,
            sizes: texts(units, sizes),
            kept,
            units,
        })
    }

    /// Another kind, with its starting sizes.
    pub fn set_kind(&mut self, units: DisplayUnits, kind: Kind) {
        if kind != self.kind {
            self.kind = kind;
            self.sizes = texts(units, kind.start(units));
            self.kept = Default::default();
        }
    }

    /// The project's units changed: the boxes keep their lengths.
    pub fn set_units(&mut self, units: DisplayUnits) {
        if units == self.units {
            return;
        }
        for (text, kept) in self.sizes.iter_mut().zip(&mut self.kept) {
            *kept = number_box::follow_units(text, kept.take(), self.units, units);
        }
        self.units = units;
    }

    /// The typed shape in mm, or why there is none.
    pub fn shape(&self, units: DisplayUnits) -> Result<SectionShape, String> {
        let mut mm = [0.0; 4];
        for (i, label) in self.kind.sizes().iter().enumerate() {
            mm[i] = number_box::length_of(units, &self.sizes[i], self.kept[i].as_ref())
                .filter(|v| *v > 0.0)
                .ok_or_else(|| {
                    format!(
                        "Type the {} in {}, a number above zero.",
                        label.to_lowercase(),
                        units.unit_label(Quantity::Length)
                    )
                })?;
        }
        let shape = self.kind.shape(mm);
        match shape.problem() {
            Some(why) => Err(sentence(why)),
            None => Ok(shape),
        }
    }

    /// The name OK gives: the typed one, or one made from the kind and sizes.
    pub fn final_name(&self, project: &Project) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_owned();
        }
        let n = self.kind.sizes().len();
        let sizes: Vec<&str> = self.sizes[..n].iter().map(|s| s.trim()).collect();
        let base = format!("{} {}", self.kind.label(), sizes.join(" × "));
        let taken = |name: &str| {
            (project.cross_sections.iter()).any(|c| c.name == name && Some(c.id) != self.id)
        };
        let mut name = base.clone();
        let mut k = 2;
        while taken(&name) {
            name = format!("{base} ({k})");
            k += 1;
        }
        name
    }

    /// The commands OK applies (none when nothing changed), or why OK is off.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        let shape = self.shape(project.display_units)?;
        let name = self.final_name(project);
        let Some(id) = self.id else {
            return Ok(vec![Command::AddCrossSection { name, shape }]);
        };
        let old = project.cross_section(id);
        let mut out = Vec::new();
        if old.is_some_and(|o| o.shape != shape) {
            out.push(Command::UpdateCrossSection { id, shape });
        }
        if old.is_some_and(|o| o.name != name) {
            out.push(Command::Rename { id: id.0, name });
        }
        picks::plan(project, |g| {
            for c in out {
                g.apply(c)?;
            }
            Ok(())
        })
    }

    /// OK's state.
    pub fn verdict(&self, project: &Project) -> Verdict {
        self.commands(project).map(|c| c.into_iter().next())
    }

    /// The name of the undo step.
    pub fn description(&self) -> String {
        match self.id {
            None => "Add cross-section".to_owned(),
            Some(_) => "Change cross-section".to_owned(),
        }
    }
}

/// "the wall …" as a sentence.
fn sentence(why: &str) -> String {
    let mut chars = why.chars();
    let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
    format!("{}{}.", first.unwrap_or_default(), chars.as_str())
}

/// Draws the editor.
pub fn draw(
    editor: &mut CrossSectionEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Cross-section", verdict, HelpArea::Shells);
    let units = project.display_units;
    let unit = units.unit_label(Quantity::Length);
    ui.add_space(4.0);
    let mut kind = editor.kind;
    egui::ComboBox::from_id_salt("section_kind")
        .selected_text(kind.label())
        .width(160.0)
        .show_ui(ui, |ui| {
            for k in Kind::ALL {
                ui.selectable_value(&mut kind, k, k.label());
            }
        });
    editor.set_kind(units, kind);
    ui.horizontal(|ui| {
        ui.label("Name");
        let hint = editor.final_name(project);
        ui.add(
            egui::TextEdit::singleline(&mut editor.name)
                .hint_text(hint)
                .desired_width(170.0),
        );
    });
    egui::Grid::new("section_sizes").show(ui, |ui| {
        for (i, label) in editor.kind.sizes().iter().enumerate() {
            ui.label(format!("{label} ({unit})"));
            number_box::show(ui, &mut editor.sizes[i], "", 70.0);
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    match editor.shape(units) {
        Ok(shape) => picture(ui, &shape),
        Err(why) => {
            ui.label(RichText::new(why).color(ui.visuals().warn_fg_color));
        }
    }
    ui.label(
        RichText::new(
            "The beam's line goes through the centre of the area. y is up, z to the side.",
        )
        .weak(),
    );
    click
}

/// The small picture of a section: its outline with the axes y and z.
pub fn picture(ui: &mut Ui, shape: &SectionShape) {
    let (rect, _) = ui.allocate_exact_size(vec2(200.0, 170.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let outline = shape.outline(48);
    let reach = shape.reach().max(1e-9);
    let k = (rect.height() * 0.5 - 16.0) / reach as f32;
    let centre = rect.center();
    let at = |p: [f64; 2]| pos2(centre.x + p[1] as f32 * k, centre.y - p[0] as f32 * k);
    let fill = if ui.visuals().dark_mode {
        Color32::from_rgb(110, 140, 185)
    } else {
        Color32::from_rgb(150, 175, 210)
    };
    let line = Stroke::new(1.5, ui.visuals().text_color());
    let outer: Vec<Pos2> = outline.outer.iter().map(|p| at(*p)).collect();
    let inner: Option<Vec<Pos2>> =
        (outline.inner.as_ref()).map(|l| l.iter().map(|p| at(*p)).collect());
    let mut mesh = Mesh::default();
    let tri = |mesh: &mut Mesh, a: Pos2, b: Pos2, c: Pos2| {
        let n = mesh.vertices.len() as u32;
        for p in [a, b, c] {
            mesh.colored_vertex(p, fill);
        }
        mesh.add_triangle(n, n + 1, n + 2);
    };
    match &inner {
        None => {
            for t in crate::view3d::thin::ears(&outline.outer) {
                let [a, b, c] = t.map(|i| outer[i]);
                tri(&mut mesh, a, b, c);
            }
        }
        Some(hole) => {
            let n = outer.len().min(hole.len());
            let h = |i: usize| hole[(n - 1 - i % n) % n];
            for i in 0..n {
                let (p, q) = (outer[i], outer[(i + 1) % n]);
                tri(&mut mesh, p, q, h(i + 1));
                tri(&mut mesh, p, h(i + 1), h(i));
            }
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::closed_line(outer, line));
    if let Some(hole) = inner {
        painter.add(Shape::closed_line(hole, line));
    }
    let axis = Stroke::new(1.0, ui.visuals().weak_text_color());
    let far = reach as f32 * k + 8.0;
    painter.line_segment([centre, centre - vec2(0.0, far)], axis);
    painter.line_segment([centre, centre + vec2(far, 0.0)], axis);
    let font = FontId::proportional(12.0);
    let colour = ui.visuals().text_color();
    painter.text(
        centre - vec2(-3.0, far),
        Align2::LEFT_TOP,
        "y",
        font.clone(),
        colour,
    );
    painter.text(
        centre + vec2(far, -2.0),
        Align2::RIGHT_BOTTOM,
        "z",
        font,
        colour,
    );
}
