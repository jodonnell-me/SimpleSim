//! The PDF report from the app side (issue #307): draws the pictures with the off-screen
//! renderer of `--screenshot` (the same code as the window) and hands them, with the
//! project and the results, to `simplesim-report`, which lays out and writes the file.
//!
//! One picture of the part, one per fixture and per load (only that item's symbols), one
//! of the mesh, and one per ticked plot. The plots are drawn from the camera the caller
//! gives (the window's current view); without one, the default isometric view is used,
//! fitted to the part. A study without a graphics card still gets its report, without the
//! pictures (the notes say so).

use std::path::Path;
use std::sync::Arc;

use simplesim_core::report::ReportPlot;
use simplesim_core::run::RunResults;
use simplesim_core::stress::FosCriterion;
use simplesim_core::{Dimension, FixtureId, LoadId, PartId, Project, StudyId};
use simplesim_report::model::Picture;
use simplesim_report::{Logo, Pictures, ReportInput};

use crate::results::component::ComponentPlot;
use crate::results::plots::{self, Plot};
use crate::screenshot::{self, HEIGHT, Image, WIDTH};
use crate::view3d::symbols::symbols_for_only;
use crate::view3d::widget::ViewInput;
use crate::view3d::{
    AssemblyScene, Camera, ColorMap, DisplayStyle, PartDisplay, ScenePart, ViewState, shown_part,
};

/// The plot the 3D view draws for a report plot. A component plot also needs its
/// [`ComponentPlot`] (see [`component_of`]).
pub fn view_plot(plot: &ReportPlot) -> Plot {
    match plot {
        ReportPlot::VonMises => Plot::VonMises,
        ReportPlot::Displacement => Plot::Displacement,
        ReportPlot::FactorOfSafety => Plot::FactorOfSafety,
        ReportPlot::Tresca => Plot::Tresca,
        ReportPlot::Principal1 => Plot::PrincipalP1,
        ReportPlot::Principal2 => Plot::PrincipalP2,
        ReportPlot::Principal3 => Plot::PrincipalP3,
        ReportPlot::EquivalentStrain => Plot::EquivalentStrain,
        ReportPlot::ErrorEstimate => Plot::ErrorEstimate,
        ReportPlot::Component { .. } => Plot::Component,
    }
}

/// The component and system a component plot of the report shows. `None` for the other
/// plots, or when it cannot be shown (the report's table then says why).
pub fn component_of(project: &Project, plot: &ReportPlot) -> Option<ComponentPlot> {
    match plot {
        ReportPlot::Component { component } => ComponentPlot::new(project, *component).ok(),
        _ => None,
    }
}

fn picture(image: Image) -> Arc<Picture> {
    Arc::new(Picture {
        width: image.width,
        height: image.height,
        rgba: image.rgba,
    })
}

/// What the report is made from, besides the project.
pub struct Request<'a> {
    /// The project.
    pub project: &'a Project,
    /// The study the report is about.
    pub study: StudyId,
    /// The study's results, if it has been run.
    pub results: Option<Arc<RunResults>>,
    /// The camera of the window (the plots are drawn from it); `None` = isometric.
    pub camera: Option<Camera>,
    /// The company logo file (PNG or JPEG), if one is set.
    pub logo: Option<&'a Path>,
    /// The factor-of-safety criterion of the plots.
    pub criterion: FosCriterion,
    /// The study has results, but they no longer match it (they are not in `results`).
    pub results_stale: bool,
    /// Advanced mode: the report has the graphs of the forces along beams.
    pub advanced: bool,
}

/// A finished report and the notes to show the person (pictures left out and why).
pub struct Written {
    /// The PDF file's bytes.
    pub pdf: Vec<u8>,
    /// Plain-English notes; empty when everything is in.
    pub notes: Vec<String>,
}

/// A three-quarter view from the side that `symbols` face, so a support or a load on the
/// underside or the back of the part is seen: (towards the viewer, screen up). `None` when
/// they have no direction (gravity).
fn facing_view(symbols: &[crate::view3d::Symbol]) -> Option<(glam::Vec3, glam::Vec3)> {
    let sum = symbols.iter().fold(glam::Vec3::ZERO, |a, s| a + s.normal);
    let n = sum.try_normalize()?;
    let iso = glam::Vec3::new(1.0, -1.0, 0.8).normalize();
    let back = (n + iso * 0.45).try_normalize().unwrap_or(n);
    let up = if back.z.abs() > 0.95 {
        glam::Vec3::Y
    } else {
        glam::Vec3::Z
    };
    Some((back, up))
}

fn new_view(camera: Option<Camera>) -> ViewState {
    let mut view = ViewState::new();
    if let Some(camera) = camera {
        view.camera = camera;
        view.fit_done();
    }
    view
}

/// Draws all pictures. Anything that fails is left out and a note says so.
fn draw_pictures(req: &Request<'_>, notes: &mut Vec<String>) -> Pictures {
    let mut pictures = Pictures::default();
    let project = req.project;
    let Some(study) = project.study(req.study) else {
        return pictures;
    };
    let (device, queue) = match screenshot::headless_device() {
        Ok(d) => d,
        Err(why) => {
            notes.push(format!("The pictures were left out. {why}"));
            return pictures;
        }
    };
    let mut skipped = false;
    // The part (or all parts of an assembly) and its fixtures and loads (3D studies; a 2D
    // study draws its results only).
    let part_ids: Vec<PartId> = if study.dimension.is_2d() {
        Vec::new()
    } else if study.is_assembly() {
        study.parts()
    } else {
        shown_part(project, Some(study)).into_iter().collect()
    };
    let thin = simplesim_core::assembly::has_shells_or_beams(project, study);
    let mut parts: Vec<(PartId, Arc<PartDisplay>)> = (part_ids.iter())
        .filter_map(|id| {
            let drawn = simplesim_mesh::split::import_part(project.part(*id)?).ok()?;
            Some((*id, Arc::new(PartDisplay::new(Arc::new(drawn.display)))))
        })
        .collect();
    if thin {
        parts = crate::report_thin::parts(project, study);
    }
    // Several parts are drawn together.
    let scene = thin.then(|| crate::report_thin::scene(&parts));
    let scene = scene.or_else(|| {
        study.is_assembly().then(|| AssemblyScene {
            parts: (parts.iter())
                .map(|(id, display)| ScenePart {
                    id: *id,
                    display: Arc::clone(display),
                    offset: glam::Vec3::ZERO,
                    see_through: false,
                })
                .collect(),
            all: part_ids.clone(),
        })
    });
    if let Some((first, display)) = parts.first() {
        let symbols_of = |fixture: &dyn Fn(FixtureId) -> bool, load: &dyn Fn(LoadId) -> bool| {
            if let Some(s) = scene.as_ref().filter(|_| thin) {
                return crate::report_thin::symbols(project, study, s, fixture, load);
            }
            (parts.iter())
                .flat_map(|(id, d)| symbols_for_only(project, study, *id, d, fixture, load))
                .collect::<Vec<_>>()
        };
        let shot = |symbols: &[crate::view3d::Symbol], facing: bool, skipped: &mut bool| {
            let input = ViewInput {
                part: Some((*first, display.as_ref())),
                symbols,
                dark: false,
                message: None,
            };
            let looking = if facing { facing_view(symbols) } else { None };
            let mut view = new_view(if looking.is_some() { None } else { req.camera });
            view.assembly = scene.clone();
            if let Some((back, up)) = looking {
                view.request_view(back, up);
            }
            match screenshot::render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT]) {
                Ok(image) => Some(picture(image)),
                Err(_) => {
                    *skipped = true;
                    None
                }
            }
        };
        pictures.part = shot(&[], false, &mut skipped);
        if let Some(cell) = project.fixture_cell(study.fixture_cell) {
            for f in cell.fixtures.iter().filter(|f| !f.suppressed) {
                let symbols = symbols_of(&|x| x == f.id, &|_| false);
                if let Some(p) = shot(&symbols, true, &mut skipped) {
                    pictures.fixtures.push((f.id, p));
                }
            }
        }
        if let Some(cell) = project.load_cell(study.load_cell) {
            for l in cell.loads.iter().filter(|l| !l.suppressed) {
                let symbols = symbols_of(&|_| false, &|x| x == l.id);
                if let Some(p) = shot(&symbols, true, &mut skipped) {
                    pictures.loads.push((l.id, p));
                }
            }
        }
    }

    // The results: the mesh and the plots.
    if let Some(results) = &req.results {
        let input = ViewInput {
            part: None,
            symbols: &[],
            dark: false,
            message: None,
        };
        let shape = screenshot::shape_from_env(results.dimension, None, None).ok();
        let plot_picture = |plot: Plot,
                            component: Option<&ComponentPlot>,
                            style: DisplayStyle|
         -> Option<Arc<Picture>> {
            let mut view = new_view(req.camera);
            if results.dimension != Dimension::Solid3d
                && let Some(shape) = shape
            {
                crate::results::plane2d::aim_camera(results, shape, &mut view);
            }
            view.style = style;
            // Shells and beams: with the project for the strains, and beams grey where a
            // plot has no value for them.
            let drawn = crate::results::thin_draw::draw(
                results,
                &crate::results::thin_draw::Materials::of(project, results),
                plot,
                req.criterion,
                ColorMap::Viridis,
                component,
                Default::default(),
                &crate::results::thin_draw::Shown::all(),
            );
            if let Some(d) = drawn.as_ref().filter(|d| d.view.element_values.is_some()) {
                view.plain_faces.clone_from(&d.plain_faces);
            }
            let built = match &drawn {
                Some(d) => d.view.clone(),
                None => plots::build_view_with(
                    results,
                    plot,
                    req.criterion,
                    ColorMap::Viridis,
                    component,
                )?,
            };
            let built = match shape {
                Some(shape) if results.dimension != Dimension::Solid3d => {
                    crate::results::plane2d::shaped_view(built, shape).view
                }
                _ => built,
            };
            view.set_results(Some(built));
            let spec = match component {
                Some(c) => screenshot::LegendSpec {
                    plot,
                    title: c.legend_title(),
                    range: plots::plot_data_with(results, plot, req.criterion, Some(c))?.range,
                    deform: None,
                },
                None => screenshot::legend_for_results(
                    project,
                    results,
                    &mut view,
                    false,
                    plot,
                    req.criterion,
                )?,
            };
            let mut spec = spec;
            if let Some(d) = &drawn {
                spec.range = d.view.range;
                let sheets = results.thin.as_ref().is_some_and(|t| !t.shells.is_empty());
                // Component plots have no words for the sides yet; the others do.
                if sheets
                    && crate::results::thin_draw::has_sides(plot)
                    && !spec.title.ends_with("highest of both sides")
                {
                    spec.title = format!("{}, highest of both sides", spec.title);
                }
            }
            let mut image =
                screenshot::render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT])
                    .ok()?;
            screenshot::draw_legend(&mut image, &device, &queue, &spec).ok()?;
            Some(picture(image))
        };
        pictures.mesh = plot_picture(Plot::MeshQuality, None, DisplayStyle::Mesh);
        // Sheets and beams have no mesh quality to draw.
        if pictures.mesh.is_none() && crate::results::has_quality(&results.mesh) {
            skipped = true;
        }
        for report_plot in &project.report.plots {
            let component = component_of(project, report_plot);
            if matches!(report_plot, ReportPlot::Component { .. }) && component.is_none() {
                skipped = true;
                continue;
            }
            match plot_picture(
                view_plot(report_plot),
                component.as_ref(),
                DisplayStyle::Shaded,
            ) {
                Some(p) => pictures.plots.push((*report_plot, p)),
                None => skipped = true,
            }
        }
    }
    if skipped {
        notes.push("Some pictures could not be drawn and were left out.".into());
    }
    pictures
}

/// Writes the report of one study as PDF bytes.
pub fn write(req: &Request<'_>) -> Result<Written, String> {
    let mut notes = Vec::new();
    let logo = match req.logo {
        Some(path) => match std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(Logo::from_bytes)
        {
            Ok(logo) => Some(logo),
            Err(why) => {
                notes.push(format!("The logo was left out. {why}"));
                None
            }
        },
        None => None,
    };
    let pictures = draw_pictures(req, &mut notes);
    let input = ReportInput {
        project: req.project,
        study: req.study,
        results: req.results.as_deref(),
        pictures,
        logo,
        date: simplesim_report::text::today(),
        criterion: req.criterion,
        results_stale: req.results_stale,
        advanced: req.advanced,
    };
    let document = simplesim_report::build(&input)?;
    let pdf = simplesim_report::write_pdf(&document)?;
    Ok(Written { pdf, notes })
}

/// `simplesim --report out.pdf file.ssim [--study name]`: opens the project, solves the
/// study (the first one without `--study`), draws the pictures from the default
/// isometric view and writes the report (`--logo` names a PNG or JPEG for the title page). Nothing is saved in the project.
pub fn run(
    out: &Path,
    input: &Path,
    study_name: Option<&str>,
    logo: Option<&Path>,
) -> Result<Vec<String>, String> {
    let doc = crate::document::Document::open(input).map_err(|e| {
        let name = input
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!("Could not open '{name}'. {e}")
    })?;
    let project = doc.project();
    let study = match study_name {
        Some(name) => project
            .studies
            .iter()
            .find(|s| s.name == name)
            .ok_or_else(|| format!("This project has no study called '{name}'."))?,
        None => project
            .studies
            .first()
            .ok_or("This project has no study to report on.")?,
    };
    let control = simplesim_core::run::RunControl::new();
    let results =
        crate::run::solve_study(project, study.id, &control).map_err(|e| e.to_string())?;
    let written = write(&Request {
        project,
        study: study.id,
        results: Some(Arc::new(results)),
        camera: None,
        logo,
        criterion: FosCriterion::default(),
        results_stale: false,
        advanced: true,
    })?;
    std::fs::write(out, &written.pdf)
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))?;
    Ok(written.notes)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The bracket with a coordinate system "Bore", its hoop stress ticked for the report.
    fn with_local_component() -> crate::document::Document {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
        let mut doc = crate::document::Document::open(&path).unwrap();
        crate::screenshot_editor::add_example_system(&mut doc).unwrap();
        let project = doc.project();
        let component = crate::results::component::default_choice(project);
        let mut settings = project.report.clone();
        settings.plots.push(ReportPlot::Component { component });
        doc.apply(simplesim_core::Command::SetReportSettings { settings })
            .unwrap();
        doc
    }

    #[test]
    fn a_component_plot_is_named_with_its_system_and_units() {
        let doc = with_local_component();
        let project = doc.project();
        let plot = *project.report.plots.last().unwrap();
        assert_eq!(view_plot(&plot), Plot::Component);
        assert_eq!(
            simplesim_report::plot_title(project, &plot),
            "Hoop stress (in 'Bore')"
        );
        let c = component_of(project, &plot).unwrap();
        assert_eq!(c.legend_title(), "Hoop stress (in 'Bore') (MPa)");
        assert_eq!(component_of(project, &ReportPlot::VonMises), None);
    }

    /// The whole path on the bracket example: solve, draw the pictures with the off-screen
    /// renderer (a software one is enough), write the PDF. Skipped without Gmsh or a
    /// renderer.
    #[test]
    fn the_bracket_report_has_its_pictures() {
        if !crate::testing::gmsh() {
            return;
        }
        if screenshot::headless_device().is_err() {
            eprintln!("skipped: no renderer");
            return;
        }
        let doc = with_local_component();
        let project = doc.project();
        let study = project.studies[0].id;
        let results =
            crate::run::solve_study(project, study, &simplesim_core::run::RunControl::new())
                .unwrap();
        let local = *project.report.plots.last().unwrap();
        let stat = simplesim_report::plot_stats(project, &results, &local, FosCriterion::default())
            .unwrap();
        assert_eq!(stat.title, "Hoop stress (in 'Bore') (MPa)");
        if let Some(dir) = std::env::var_os("SIMPLESIM_SCREENSHOT_DIR") {
            simplesim_core::file::save(project, &std::path::Path::new(&dir).join("component.ssim"))
                .unwrap();
        }
        let written = write(&Request {
            project,
            study,
            results: Some(Arc::new(results)),
            camera: None,
            logo: None,
            criterion: FosCriterion::default(),
            results_stale: false,
            advanced: false,
        })
        .unwrap();
        assert!(written.notes.is_empty(), "{:?}", written.notes);
        assert!(written.pdf.starts_with(b"%PDF-"));
        // Part, fixture, load, mesh, the three default plots and the component: 8 pictures. Each is a
        // 1280 x 800 image (compressed), so the file is far bigger than the text alone.
        let images = String::from_utf8_lossy(&written.pdf)
            .matches("/Subtype/Image")
            .count();
        assert!(images >= 8, "{images} images");
        if let Some(dir) = std::env::var_os("SIMPLESIM_SCREENSHOT_DIR") {
            std::fs::write(
                std::path::Path::new(&dir).join("bracket-report.pdf"),
                &written.pdf,
            )
            .unwrap();
        }
    }
}
