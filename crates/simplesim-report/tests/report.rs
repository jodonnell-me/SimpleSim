//! The PDF report (issue #307): a report for the bracket example is written without a
//! window, is a valid PDF, has the expected pages and the expected texts.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use simplesim_core::design::{
    DesignParameter, DesignRow, DesignStudy, DesignValue, DesignValues, LoadField, RowState,
};
use simplesim_core::report::ReportPlot;
use simplesim_core::stress::FosCriterion;
use simplesim_core::{DesignStudyId, DisplayUnits, MeshSize, Project};
use simplesim_report::layout::{Page, layout};
use simplesim_report::model::Picture;
use simplesim_report::{Pictures, ReportInput, build, headless, pdf};

fn bracket() -> Project {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
    simplesim_core::file::open(&path).unwrap()
}

fn all_text(pages: &[Page]) -> String {
    pages.iter().map(Page::text).collect::<Vec<_>>().join("\n")
}

/// A grey test picture standing in for a drawing of the 3D view.
fn picture() -> Arc<Picture> {
    let (width, height) = (64u32, 40u32);
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[(x * 4) as u8, (y * 6) as u8, 120, 255]);
        }
    }
    Arc::new(Picture {
        width,
        height,
        rgba,
    })
}

/// The number of page objects of a PDF written by krilla.
fn page_objects(pdf: &[u8]) -> usize {
    // krilla writes "/Type/Page/Resources..." for a page and "/Type/Pages/..." for the tree.
    let text = String::from_utf8_lossy(pdf);
    text.matches("/Type/Page").count() - text.matches("/Type/Pages").count()
}

#[test]
fn a_report_for_the_bracket_is_a_valid_pdf_with_the_expected_pages_and_text() {
    if !simplesim_mesh::is_available() {
        if std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1") {
            panic!("Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded");
        }
        eprintln!("SKIPPED: the Gmsh library is not available");
        return;
    }
    let mut project = bracket();
    project.report.title = "Bracket check".into();
    project.report.author = "A. Engineer".into();
    project.report.company = "Example Ltd".into();
    project.report.notes = "Held at the base.\nLoad is the worst case.".into();
    project.report.plots.push(ReportPlot::Tresca);
    let study = project.studies[0].id;
    let results = headless::solve(&project, study).unwrap();
    let mut pictures = Pictures {
        part: Some(picture()),
        mesh: Some(picture()),
        ..Pictures::default()
    };
    pictures.plots = project
        .report
        .plots
        .iter()
        .map(|p| (*p, picture()))
        .collect();
    let document = build(&ReportInput {
        project: &project,
        study,
        results: Some(&results),
        pictures,
        logo: None,
        date: "2026-12-20".into(),
        criterion: FosCriterion::default(),
        results_stale: false,
        advanced: false,
    })
    .unwrap();
    let pages = layout(&document);
    let text = all_text(&pages);

    // The title page.
    let first = pages[0].text();
    for want in ["Bracket check", "A. Engineer", "Example Ltd", "2026-12-20"] {
        assert!(first.contains(want), "title page lacks {want}: {first}");
    }
    // The sections and their content.
    for want in [
        "Set-up",
        "Material",
        "Fixtures",
        "Loads",
        "Mesh",
        "Element type",
        "Results",
        "Von Mises stress (MPa)",
        "Displacement (mm)",
        "Factor of safety",
        "Tresca stress (MPa)",
        "Solve checks",
        "Pass",
        "Notes",
        "Load is the worst case.",
    ] {
        assert!(text.contains(want), "the report lacks '{want}':\n{text}");
    }
    // Footer: page numbers on every page after the first.
    assert!(text.contains(&format!("Page 2 of {}", pages.len())));

    let bytes = pdf::write_pages(&document, &pages).unwrap();
    if let Some(dump) = std::env::var_os("SIMPLESIM_DUMP_PDF") {
        std::fs::write(dump, &bytes).unwrap();
    }
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.ends_with(b"%%EOF\n") || bytes.ends_with(b"%%EOF"));
    assert_eq!(page_objects(&bytes), pages.len());
    // Title page, set-up, mesh (with its picture), results with four plot pictures (two
    // pages) and the checks with the notes.
    assert_eq!(pages.len(), 6, "page count");
    // The title is in the document information (XMP) as plain text.
    assert!(
        String::from_utf8_lossy(&bytes).contains("Bracket check"),
        "the title is not in the PDF's metadata"
    );

    // If poppler's pdftotext is installed, the text is really in the file.
    if let Ok(dir) = tempfile::tempdir() {
        let file: PathBuf = dir.path().join("r.pdf");
        std::fs::write(&file, &bytes).unwrap();
        if let Ok(out) = std::process::Command::new("pdftotext")
            .arg(&file)
            .arg("-")
            .output()
            && out.status.success()
        {
            let extracted = String::from_utf8_lossy(&out.stdout);
            assert!(extracted.contains("Bracket check"), "{extracted}");
            assert!(extracted.contains("Solve checks"), "{extracted}");
        }
    }
}

#[test]
fn the_report_without_results_or_pictures_still_has_the_set_up() {
    let project = bracket();
    let study = project.studies[0].id;
    let document = build(&ReportInput {
        project: &project,
        study,
        results: None,
        pictures: Pictures::default(),
        logo: None,
        date: "2026-12-20".into(),
        criterion: FosCriterion::default(),
        results_stale: false,
        advanced: false,
    })
    .unwrap();
    let pages = layout(&document);
    let text = all_text(&pages);
    assert!(text.contains("Set-up") && text.contains("Fixtures"));
    assert!(text.contains("This study has no results yet"));
    assert!(!text.contains("Solve checks"));
    let bytes = pdf::write_pdf(&document).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    // No title typed: the project's name is used.
    assert!(text.contains(&format!("{} report", project.name)));
}

#[test]
fn a_design_study_table_and_graph_are_in_the_report() {
    let mut project = bracket();
    let study = project.studies[0].id;
    let load = project.load_cells[0].loads[0].id;
    let hash = simplesim_core::run::study_inputs_hash(&project, study);
    let table: Vec<DesignRow> = [100.0, 200.0, 300.0]
        .iter()
        .map(|v| DesignRow {
            value: DesignValue::Number { value: *v },
            state: RowState::Done,
            max_von_mises: Some(v * 0.5),
            max_displacement: Some(v * 0.001),
            min_factor_of_safety: Some(500.0 / v),
            pass: Some(*v < 250.0),
            stress_unreliable: false,
            note: None,
            inputs_hash: hash.clone(),
        })
        .collect();
    project.design_studies.push(DesignStudy {
        id: DesignStudyId(900),
        name: "Load sweep".into(),
        study,
        parameter: DesignParameter::Load {
            load,
            field: LoadField::Size,
        },
        values: DesignValues::List {
            values: vec![100.0, 200.0, 300.0],
        },
        table,
        adaptive_in_each_run: true,
    });
    let document = build(&ReportInput {
        project: &project,
        study,
        results: None,
        pictures: Pictures::default(),
        logo: None,
        date: String::new(),
        criterion: FosCriterion::default(),
        results_stale: false,
        advanced: false,
    })
    .unwrap();
    let pages = layout(&document);
    let text = all_text(&pages);
    assert!(text.contains("Design study") && text.contains("Load sweep"));
    assert!(text.contains("fail") && text.contains("pass"));
    assert!(
        text.contains("Largest von Mises stress"),
        "the graph's title"
    );
    pdf::write_pdf(&document).unwrap();
}

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    if std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1") {
        panic!("Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded");
    }
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

fn text_of(
    project: &Project,
    results: Option<&simplesim_core::run::RunResults>,
    criterion: FosCriterion,
    stale: bool,
) -> String {
    let document = build(&ReportInput {
        project,
        study: project.studies[0].id,
        results,
        pictures: Pictures::default(),
        logo: None,
        date: String::new(),
        criterion,
        results_stale: stale,
        advanced: false,
    })
    .unwrap();
    all_text(&layout(&document))
}

#[test]
fn the_factor_of_safety_names_and_uses_the_criterion_of_the_plots() {
    if !gmsh_ready() {
        return;
    }
    let project = bracket();
    let results = headless::solve(&project, project.studies[0].id).unwrap();
    let vm = text_of(&project, Some(&results), FosCriterion::VonMises, false);
    let tresca = text_of(&project, Some(&results), FosCriterion::Tresca, false);
    assert!(vm.contains("Factor of safety (von Mises)"), "{vm}");
    assert!(tresca.contains("Factor of safety (Tresca)"), "{tresca}");
    assert!(!tresca.contains("Factor of safety (von Mises)"));
    // Tresca is the more cautious criterion: its smallest value differs.
    let by = |c| {
        simplesim_report::plot_stats(&project, &results, &ReportPlot::FactorOfSafety, c)
            .unwrap()
            .min
    };
    assert_ne!(by(FosCriterion::VonMises), by(FosCriterion::Tresca));
}

#[test]
fn a_non_si_project_is_reported_in_its_display_units() {
    let mut project = bracket();
    project.display_units = DisplayUnits::Ips;
    project.mesh_cells[0].settings.size = MeshSize::Value { size: 25.4 };
    let study = project.studies[0].id;
    let load = project.load_cells[0].loads[0].id;
    project.design_studies.push(DesignStudy {
        id: DesignStudyId(901),
        name: "Sweep".into(),
        study,
        parameter: DesignParameter::Load {
            load,
            field: LoadField::Size,
        },
        values: DesignValues::List {
            values: vec![4448.2215],
        },
        table: vec![DesignRow {
            value: DesignValue::Number { value: 4448.2215 },
            state: RowState::Done,
            max_von_mises: Some(6.894757),
            max_displacement: Some(2.54),
            min_factor_of_safety: Some(2.0),
            pass: Some(true),
            stress_unreliable: false,
            note: None,
            inputs_hash: None,
        }],
        adaptive_in_each_run: true,
    });
    // The design table needs no results: 4448.2215 N is 1000 lbf.
    let text = text_of(&project, None, FosCriterion::default(), false);
    assert!(text.contains("Value (lbf)"), "{text}");
    assert!(text.contains("1000"), "{text}");
    assert!(!text.contains("4448"), "{text}");
    assert!(text.contains("(psi)") && text.contains("(in)"));
    assert!(!text.contains("200000") && text.contains("psi"), "{text}");
    if !gmsh_ready() {
        return;
    }
    let results = headless::solve(&project, study).unwrap();
    let text = text_of(&project, Some(&results), FosCriterion::default(), false);
    // 25.4 mm is 1 in; results are in in and psi.
    assert!(
        text.contains("Element size") && text.contains("1 in"),
        "{text}"
    );
    assert!(text.contains("Displacement (in)") && text.contains("Von Mises stress (psi)"));
    assert!(!text.contains("(MPa)") && !text.contains("(mm)"), "{text}");
}

#[test]
fn a_design_table_from_before_a_change_is_marked_out_of_date() {
    let mut project = bracket();
    let study = project.studies[0].id;
    let load = project.load_cells[0].loads[0].id;
    let hash = simplesim_core::run::study_inputs_hash(&project, study);
    let row = |inputs_hash| DesignRow {
        value: DesignValue::Number { value: 100.0 },
        state: RowState::Done,
        max_von_mises: Some(50.0),
        max_displacement: Some(0.1),
        min_factor_of_safety: Some(5.0),
        pass: Some(true),
        stress_unreliable: false,
        note: None,
        inputs_hash,
    };
    let make = |inputs_hash| DesignStudy {
        id: DesignStudyId(902),
        name: "Sweep".into(),
        study,
        parameter: DesignParameter::Load {
            load,
            field: LoadField::Size,
        },
        values: DesignValues::List {
            values: vec![100.0],
        },
        table: vec![row(inputs_hash)],
        adaptive_in_each_run: true,
    };
    // A row whose stress is at a sharp corner is starred and explained.
    let mut marked = make(hash.clone());
    marked.table[0].stress_unreliable = true;
    project.design_studies.push(marked);
    let text = text_of(&project, None, FosCriterion::default(), false);
    assert!(text.contains("pass *"), "{text}");
    assert!(text.contains("sharp corner"), "{text}");
    project.design_studies.clear();
    // Current: no mark.
    project.design_studies.push(make(hash));
    let text = text_of(&project, None, FosCriterion::default(), false);
    assert!(!text.contains("from before a change"), "{text}");
    assert!(text.contains("(von Mises)"), "{text}");
    // No fingerprint (an older file) or another one: marked.
    for stale in [None, Some("other".to_string())] {
        project.design_studies[0] = make(stale);
        let text = text_of(&project, None, FosCriterion::default(), false);
        assert!(
            text.contains("These results are from before a change"),
            "{text}"
        );
        assert!(text.contains("out of date"), "{text}");
    }
}

#[test]
fn out_of_date_results_say_so() {
    let project = bracket();
    let text = text_of(&project, None, FosCriterion::default(), true);
    assert!(text.contains("Results are out of date"), "{text}");
    assert!(!text.contains("no results yet"));
}

/// With several parts the fixtures and loads say which part their faces are on.
#[test]
fn faces_are_named_with_their_part_when_there_are_several() {
    let mut project = bracket();
    let study = project.studies[0].id;
    let mut cover = project.parts[0].clone();
    cover.id = simplesim_core::PartId(999);
    cover.name = "Cover".into();
    project.parts.push(cover);
    project.studies[0]
        .assembly
        .more_parts
        .push(simplesim_core::PartId(999));
    let text = |project: &Project| {
        let document = build(&ReportInput {
            project,
            study,
            results: None,
            pictures: Pictures::default(),
            logo: None,
            date: "2026-12-20".into(),
            criterion: FosCriterion::default(),
            results_stale: false,
            advanced: false,
        })
        .unwrap();
        all_text(&layout(&document))
    };
    let first = project.parts[0].name.clone();
    let several = text(&project);
    assert!(several.contains(&format!("on {first}")), "{several}");
    project.studies[0].assembly.more_parts.clear();
    assert!(!text(&project).contains(&format!("on {first}")));
}
