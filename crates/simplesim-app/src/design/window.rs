//! The Design study window: set-up, Run / Cancel, the table, the graph.

use egui::{Button, ComboBox, Context, Grid, RichText, ScrollArea, Sense, Ui, Window, vec2};
use simplesim_core::DesignStudyId;
use simplesim_core::design::{self, DesignParameter, DesignValues, RowState};
use simplesim_core::design_table::{
    self, DesignColumn, PASS_HEADING, kind_unit, number_text, param_kind_of, parameter_label,
    pass_text, short_text, state_text, to_display, value_text,
};

use super::form::{self, Form, ValueMode};
use super::graph;
use crate::app::SimpleSimApp;

/// The line under a table that has a starred row.
pub fn unreliable_footnote() -> String {
    format!("* {}.", simplesim_core::design_table::STRESS_UNRELIABLE)
}

/// Name of the window.
pub const TITLE: &str = "Design study";
/// The label of the adaptive meshing switch.
pub const SWITCH: &str = "Adaptive meshing in each run";
/// The rule for Pass, shown in the window.
pub const PASS_RULE: &str = "Pass means the smallest von Mises factor of safety \
    (yield strength divided by von Mises stress) is at least 1.";

/// Draws the window while it is open.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    if !app.design.open {
        return;
    }
    let mut open = true;
    Window::new(TITLE)
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(vec2(760.0, 620.0))
        .show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| contents(app, ui));
        });
    if !open {
        app.design.open = false;
    }
}

/// The window's contents (also drawn by the screenshot hook).
pub fn contents(app: &mut SimpleSimApp, ui: &mut Ui) {
    header(app, ui);
    ui.separator();
    if app.design.form.is_some() {
        form_ui(app, ui);
        return;
    }
    let Some(id) = app.design.selected else {
        ui.label("This project has no design study yet. Press New to make one.");
        return;
    };
    if app.doc.project().design_study(id).is_none() {
        app.design.selected = None;
        return;
    }
    summary(app, id, ui);
    adaptive_switch(app, id, ui);
    run_row(app, id, ui);
    table(app, id, ui);
    graph_ui(app, id, ui);
}

fn header(app: &mut SimpleSimApp, ui: &mut Ui) {
    let busy = app.design.is_running();
    ui.horizontal(|ui| {
        ui.label("Design study");
        let current = app
            .design
            .selected
            .and_then(|id| app.doc.project().design_study(id))
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "(none)".into());
        let mut chosen = None;
        ComboBox::from_id_salt("design_pick")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for d in &app.doc.project().design_studies {
                    if ui
                        .selectable_label(app.design.selected == Some(d.id), &d.name)
                        .clicked()
                    {
                        chosen = Some(d.id);
                    }
                }
            });
        if let Some(id) = chosen
            && !busy
        {
            app.design.selected = Some(id);
            app.design.chosen.clear();
            app.design.note = None;
        }
        if ui.add_enabled(!busy, Button::new("New")).clicked() {
            let project = app.doc.project();
            let active = app.doc.active_study().map(|s| s.id);
            app.design.form = Some(Form::new_for(project, active));
            app.design.form_error = None;
        }
        let has = app.design.selected.is_some();
        if ui
            .add_enabled(has && !busy, Button::new("Edit set-up"))
            .clicked()
            && let Some(ds) = app
                .design
                .selected
                .and_then(|id| app.doc.project().design_study(id))
        {
            app.design.form = Some(Form::from_design(app.doc.project(), ds));
            app.design.form_error = None;
        }
        if ui
            .add_enabled(has && !busy, Button::new("Delete"))
            .clicked()
        {
            app.design.confirm_delete = true;
        }
    });
    if app.design.confirm_delete {
        ui.horizontal(|ui| {
            ui.label("Delete this design study and its table?");
            if ui.button("Delete").clicked() {
                if let Some(id) = app.design.selected {
                    match app.doc.apply(simplesim_core::Command::Delete { id: id.0 }) {
                        Ok(_) => {
                            app.design.forget_design(id);
                            app.design.selected =
                                app.doc.project().design_studies.first().map(|d| d.id);
                        }
                        Err(e) => app.design.note = Some(e.to_string()),
                    }
                }
                app.design.confirm_delete = false;
            }
            if ui.button("Keep").clicked() {
                app.design.confirm_delete = false;
            }
        });
    }
}

fn form_ui(app: &mut SimpleSimApp, ui: &mut Ui) {
    let project = app.doc.project().clone();
    let mut save = false;
    let mut cancel = false;
    let Some(form) = app.design.form.as_mut() else {
        return;
    };
    ui.heading(if form.id.is_some() {
        "Change the set-up"
    } else {
        "New design study"
    });
    ui.label(
        "A design study runs one study again and again with one setting changed, \
         and lists the results. Your own study is never changed.",
    );
    Grid::new("design_form").num_columns(2).show(ui, |ui| {
        ui.label("Name");
        ui.text_edit_singleline(&mut form.name);
        ui.end_row();

        ui.label("Study to vary");
        let study_name = form
            .study
            .and_then(|s| project.study(s))
            .map_or("(pick one)".to_string(), |s| s.name.clone());
        let before = form.study;
        ComboBox::from_id_salt("design_study_pick")
            .selected_text(study_name)
            .show_ui(ui, |ui| {
                for s in &project.studies {
                    ui.selectable_value(&mut form.study, Some(s.id), &s.name);
                }
            });
        if form.study != before {
            form.parameter = form
                .study
                .and_then(|s| form::settings_for(&project, s).into_iter().next())
                .map(|(_, p)| p);
        }
        ui.end_row();

        ui.label("Setting to vary");
        let options = form
            .study
            .map(|s| form::settings_for(&project, s))
            .unwrap_or_default();
        // A setting from the command line or MCP need not be in the list (other faces).
        let shown = options
            .iter()
            .find(|(_, p)| Some(p) == form.parameter.as_ref())
            .map(|(l, _)| l.clone())
            .or_else(|| {
                let id = form.id.and_then(|id| project.design_study(id))?;
                (Some(&id.parameter) == form.parameter.as_ref())
                    .then(|| parameter_label(&project, id, project.display_units))
            })
            .unwrap_or_else(|| "(pick one)".to_string());
        ComboBox::from_id_salt("design_setting_pick")
            .selected_text(shown)
            .width(300.0)
            .show_ui(ui, |ui| {
                for (label, p) in &options {
                    ui.selectable_value(&mut form.parameter, Some(p.clone()), label);
                }
            });
        ui.end_row();
    });
    ui.add_space(4.0);
    if matches!(form.parameter, Some(DesignParameter::Material)) {
        ui.label("Materials to run (one run each, in the order ticked):");
        for m in &project.materials {
            let mut on = form.materials.contains(&m.id);
            if ui.checkbox(&mut on, &m.name).changed() {
                if on {
                    form.materials.push(m.id);
                } else {
                    form.materials.retain(|x| *x != m.id);
                }
            }
        }
    } else {
        let unit = match (&form.parameter, form.study) {
            (Some(p), Some(study)) => {
                kind_unit(project.display_units, param_kind_of(&project, study, p))
            }
            _ => String::new(),
        };
        ui.horizontal(|ui| {
            ui.selectable_value(&mut form.mode, ValueMode::Range, "From / to / steps");
            ui.selectable_value(&mut form.mode, ValueMode::List, "A list of values");
            if !unit.is_empty() {
                ui.weak(format!("(values in {unit})"));
            }
        });
        match form.mode {
            ValueMode::Range => {
                ui.horizontal(|ui| {
                    ui.label("From");
                    ui.add(egui::TextEdit::singleline(&mut form.from).desired_width(80.0));
                    ui.label("to");
                    ui.add(egui::TextEdit::singleline(&mut form.to).desired_width(80.0));
                    ui.label("number of runs");
                    ui.add(egui::TextEdit::singleline(&mut form.steps).desired_width(40.0));
                });
            }
            ValueMode::List => {
                ui.horizontal(|ui| {
                    ui.label("Values");
                    ui.add(
                        egui::TextEdit::singleline(&mut form.list)
                            .hint_text("100, 200, 450")
                            .desired_width(320.0),
                    );
                });
            }
        }
    }
    if let Some(error) = &app.design.form_error {
        ui.colored_label(crate::layout::attention_color(app.settings.dark), error);
    }
    ui.horizontal(|ui| {
        save = ui.button("Save set-up").clicked();
        cancel = ui.button("Cancel").clicked();
    });
    if form.id.is_some() {
        ui.weak("Saving a new set-up clears the table: the runs are made again.");
    }
    if cancel {
        app.design.form = None;
        app.design.form_error = None;
    }
    if save {
        app.save_design_form();
    }
}

fn summary(app: &mut SimpleSimApp, id: DesignStudyId, ui: &mut Ui) {
    let project = app.doc.project();
    let Some(ds) = project.design_study(id) else {
        return;
    };
    let study = project
        .study(ds.study)
        .map_or("(gone)".to_string(), |s| s.name.clone());
    let units = project.display_units;
    let kind = param_kind_of(project, ds.study, &ds.parameter);
    let shown = |v: f64| number_text(to_display(units, kind, v));
    let values = match &ds.values {
        DesignValues::Range { from, to, steps } => {
            format!("{} to {} in {steps} runs", shown(*from), shown(*to))
        }
        DesignValues::List { values } => values
            .iter()
            .map(|v| shown(*v))
            .collect::<Vec<_>>()
            .join(", "),
        DesignValues::Materials { materials } => materials
            .iter()
            .filter_map(|m| project.material(*m).map(|m| m.name.clone()))
            .collect::<Vec<_>>()
            .join(", "),
    };
    ui.label(format!(
        "Study '{study}': {} - {values}",
        parameter_label(project, ds, units)
    ));
    let warnings = design::warnings(project, ds);
    let attention = crate::layout::attention_color(app.settings.dark);
    for w in warnings {
        ui.colored_label(attention, w);
    }
    if design_table::is_out_of_date(project, ds) {
        ui.colored_label(attention, RichText::new(design_table::OUT_OF_DATE).strong());
    }
    ui.weak(PASS_RULE);
}

/// "Adaptive meshing in each run", only for a study that uses adaptive meshing.
fn adaptive_switch(app: &mut SimpleSimApp, id: DesignStudyId, ui: &mut Ui) {
    let project = app.doc.project();
    let Some(ds) = project.design_study(id) else {
        return;
    };
    let adaptive = project
        .study(ds.study)
        .and_then(|s| project.mesh_cell(s.mesh_cell))
        .is_some_and(|m| m.settings.adaptive.is_some());
    if !adaptive {
        return;
    }
    let mut on = ds.adaptive_in_each_run;
    let busy = app.design.is_running();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!busy, egui::Checkbox::new(&mut on, SWITCH))
            .changed()
            && let Err(e) = app
                .doc
                .apply(simplesim_core::Command::SetDesignStudyAdaptive { id, on })
        {
            app.design.note = Some(e.to_string());
        }
        ui.weak("On takes longer: each run makes several passes. A change empties the table.");
    });
    if let Some(note) = app
        .doc
        .project()
        .design_study(id)
        .and_then(|ds| design_table::adaptive_off_note(app.doc.project(), ds))
    {
        ui.label(note);
    }
}

fn run_row(app: &mut SimpleSimApp, id: DesignStudyId, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if app.design.is_running() {
            if ui.button("Cancel").clicked() {
                app.stop_design_run();
            }
            if let Some(text) = app.design.progress_text() {
                ui.label(RichText::new(text).strong());
            }
            if let Some(w) = &app.design.worker {
                let p = w.progress();
                ui.label(p.stage.label());
                ui.add(
                    egui::ProgressBar::new(p.fraction as f32)
                        .desired_width(160.0)
                        .show_percentage(),
                );
                ui.label(format!("Elapsed {} s", w.elapsed_secs()));
            }
        } else {
            let can = !app.run.is_running();
            if ui.add_enabled(can, Button::new("Run")).clicked() {
                app.start_design_run(id);
            }
            if !can {
                ui.weak("A study run is going.");
            }
        }
    });
}

fn table(app: &mut SimpleSimApp, id: DesignStudyId, ui: &mut Ui) {
    let project = app.doc.project().clone();
    let Some(ds) = project.design_study(id) else {
        return;
    };
    let busy = app.design.is_running();
    let units = project.display_units;
    // Rows from before a change are greyed and cannot be shown or compared.
    let stale = design_table::is_out_of_date(&project, ds);
    let mut show_row = None;
    ui.add_space(4.0);
    Grid::new("design_table")
        .striped(true)
        .num_columns(7)
        .spacing([14.0, 3.0])
        .show(ui, |ui| {
            for h in [
                "Compare",
                "Run",
                &parameter_label(&project, ds, units),
                &DesignColumn::MaxVonMises.label(units),
                &DesignColumn::MaxDisplacement.label(units),
                &DesignColumn::MinFactorOfSafety.label(units),
                PASS_HEADING,
            ] {
                ui.label(RichText::new(h).strong());
            }
            ui.end_row();
            for (i, row) in ds.table.iter().enumerate() {
                let done = row.state == RowState::Done;
                let mut on = app.design.chosen.contains(&i);
                if ui
                    .add_enabled(
                        done && !busy && !stale,
                        egui::Checkbox::without_text(&mut on),
                    )
                    .changed()
                {
                    if on {
                        app.design.chosen.insert(i);
                    } else {
                        app.design.chosen.remove(&i);
                    }
                }
                let viewing = app.design.viewing == Some((id, i));
                let label = ui.add_enabled(
                    !busy && !stale,
                    egui::Button::selectable(viewing, format!("{}", i + 1)).sense(Sense::click()),
                );
                if label.clicked() {
                    show_row = Some(i);
                }
                // A row from before a change is shown greyed (weak text).
                let text = |ui: &mut Ui, t: String| {
                    if stale && done {
                        ui.weak(t);
                    } else {
                        ui.label(t);
                    }
                };
                text(ui, value_text(&project, ds, &row.value, units));
                let cell =
                    |c: DesignColumn| c.display(row, units).map_or("-".to_string(), short_text);
                // A star marks a stress (and what follows from it) that is not reliable.
                let star = |t: String| {
                    if row.stress_unreliable {
                        format!("{t} *")
                    } else {
                        t
                    }
                };
                text(ui, star(cell(DesignColumn::MaxVonMises)));
                text(ui, cell(DesignColumn::MaxDisplacement));
                text(ui, star(cell(DesignColumn::MinFactorOfSafety)));
                match &row.state {
                    RowState::Done => {
                        let t = pass_text(row);
                        let t = star((if t.is_empty() { "-" } else { t }).to_owned());
                        if stale {
                            ui.weak(t);
                        } else {
                            let colour = if row.pass == Some(false) {
                                egui::Color32::from_rgb(200, 50, 50)
                            } else {
                                ui.visuals().text_color()
                            };
                            ui.label(RichText::new(t).color(colour));
                        }
                    }
                    RowState::NotRun => {
                        ui.weak("not run");
                    }
                    _ => {
                        ui.colored_label(
                            crate::layout::attention_color(app.settings.dark),
                            state_text(row),
                        )
                        .on_hover_text(state_text(row));
                    }
                }
                ui.end_row();
            }
        });
    // What a value did to the joints is never hidden: every row with a note says it here.
    for (i, row) in ds.table.iter().enumerate() {
        if let Some(note) = &row.note {
            ui.colored_label(
                crate::layout::attention_color(app.settings.dark),
                crate::glyphs::glyphs(&format!("Run {}: {note}.", i + 1)),
            );
        }
    }
    if ds.table.iter().any(|r| r.stress_unreliable) {
        ui.colored_label(
            crate::layout::attention_color(app.settings.dark),
            unreliable_footnote(),
        );
    }
    if let Some(i) = show_row {
        app.show_design_row(id, i);
    }
    ui.horizontal(|ui| {
        let n = app.design.chosen.len();
        if ui
            .add_enabled(n >= 2 && !busy && !stale, Button::new("Open in Compare"))
            .on_hover_text("Tick two to four finished runs, then open them side by side.")
            .clicked()
        {
            app.compare_design_rows(id);
        }
        if ui.button("Export CSV").clicked() {
            app.export_design_csv(id);
        }
        if app.design.viewing.is_some() && ui.button("Show the study's own results").clicked() {
            app.stop_viewing_design_run();
        }
    });
    if app.design.viewing.is_some_and(|(d, _)| d == id) {
        ui.weak("The 3D view shows the run you clicked, not the study's own results.");
    }
    ui.weak(format!(
        "Click a run number to see it in the 3D view. Only the set-up and this table are saved; \
         results stay in memory ({} of at most {}) and are run again when needed.",
        app.design.kept(),
        super::MAX_KEPT,
    ));
    if let Some(note) = &app.design.note {
        ui.colored_label(crate::layout::attention_color(app.settings.dark), note);
    }
}

fn graph_ui(app: &mut SimpleSimApp, id: DesignStudyId, ui: &mut Ui) {
    let project = app.doc.project().clone();
    let Some(ds) = project.design_study(id) else {
        return;
    };
    let units = project.display_units;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Graph").strong());
        ComboBox::from_id_salt("design_graph_column")
            .selected_text(app.design.column.label(units))
            .show_ui(ui, |ui| {
                for c in DesignColumn::ALL {
                    ui.selectable_value(&mut app.design.column, c, c.label(units));
                }
            });
    });
    let width = ui.available_width().clamp(300.0, 900.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 220.0), Sense::click());
    let pts = graph::points(&project, ds, app.design.column, units);
    let hovered = graph::draw(
        ui,
        rect,
        &pts,
        &graph::title(ds, app.design.column, units),
        &graph::x_label(&project, ds, units),
        &graph::pass_flags(ds),
        design_table::is_out_of_date(&project, ds),
        response.hover_pos(),
    );
    if let Some(row) = hovered {
        if response.clicked() && !app.design.is_running() {
            app.show_design_row(id, row);
        }
        response.on_hover_text(format!("Run {}", row + 1));
    }
}
