use super::*;
use std::sync::mpsc::{channel, Receiver, Sender};

type Harness = (App, Sender<(u64, Message)>, Receiver<(u64, Task)>);
fn app(ctx: &egui::Context) -> Harness {
    let (tx, work) = channel();
    let (out, rx) = channel();
    (
        App::with_worker(
            ctx,
            Preferences::default(),
            None,
            tx,
            rx,
            Arc::new(AtomicBool::new(false)),
        ),
        out,
        work,
    )
}
fn source(name: &str) -> Source {
    let path = std::env::temp_dir().join(format!(
        "hmi-app-regression-{}-{name}.bmp",
        std::process::id()
    ));
    image::RgbImage::from_pixel(8, 8, image::Rgb([192; 3]))
        .save(&path)
        .unwrap();
    Source::Image(path)
}
fn session(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "hmi-app-regression-{}-{name}.pivision",
        std::process::id()
    ))
}

#[test]
fn automatic_analysis_marks_the_loaded_project_as_unsaved() {
    let ctx = egui::Context::default();
    let (mut app, out, _work) = app(&ctx);
    let src = source("automatic");
    let page = Page::new(0, "saved".into(), src.clone());
    app.pages = vec![page.clone()];
    app.focus = Some(0);
    app.step = 2;
    app.rev = 7;
    let mut analyzed = page;
    analyzed.analyzed = true;
    out.send((
        app.project_generation,
        Message::Preview(
            7,
            Ok(worker::PreviewImages {
                geometry: None,
                analyzed_page: Some(Box::new(analyzed)),
                original: Arc::new(crate::ingest::load_native(&src).unwrap()),
                source_version: src.version().ok(),
                normalized: None,
                comparison_original: None,
                warning: String::new(),
                qa_gate: None,
                filters_applied: vec![],
            }),
        ),
    ))
    .unwrap();
    app.receive(&ctx);
    assert!(app.pages[0].analyzed && app.dirty);
    std::fs::remove_file(src.path()).unwrap();
}
#[test]
fn a_previous_project_cannot_receive_imported_pages_after_loading_a_session() {
    let ctx = egui::Context::default();
    let (mut app, out, _work) = app(&ctx);
    let src = source("generation");
    let file = session("generation");
    crate::session::write_session_file(
        &file,
        &[Page::new(0, "SESSION".into(), src.clone())],
        &Settings::default(),
    )
    .unwrap();
    app.busy = true;
    app.pending_import = Some(true);
    out.send((
        app.project_generation,
        Message::Imported(vec![Page::new(0, "OLD IMPORT".into(), src.clone())], vec![]),
    ))
    .unwrap();
    app.configure_start(None, Some(file.clone()));
    app.receive(&ctx);
    assert_eq!(app.pages.len(), 1);
    assert_eq!(app.pages[0].label, "SESSION");
    assert!(!app.dirty);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_file(src.path()).unwrap();
}
#[test]
fn a_failed_replacement_import_keeps_the_project_and_its_save_state() {
    let ctx = egui::Context::default();
    let (mut app, out, _work) = app(&ctx);
    let src = source("import");
    let previous = session("import");
    app.pages = vec![Page::new(0, "CURRENT".into(), src.clone())];
    app.session_path = Some(previous.clone());
    app.import(vec!["missing-document.pdf".into()]);
    assert_eq!(app.pages[0].label, "CURRENT");
    out.send((
        app.project_generation,
        Message::Imported(vec![], vec!["Invalid document".into()]),
    ))
    .unwrap();
    app.receive(&ctx);
    assert_eq!(app.pages[0].label, "CURRENT");
    assert_eq!(app.session_path, Some(previous));
    assert!(!app.dirty);
    assert!(app.history.is_empty());
    std::fs::remove_file(src.path()).unwrap();
}
#[test]
fn session_replacement_honors_cancel_save_and_discard() {
    use app_session::ReplaceDecision;
    let ctx = egui::Context::default();
    let (mut app, _out, _work) = app(&ctx);
    let src = source("replace");
    let a = session("replace-a");
    let b = session("replace-b");
    app.pages = vec![Page::new(0, "A".into(), src.clone())];
    app.session_path = Some(a.clone());
    crate::session::write_session_file(&a, &app.pages, &app.settings).unwrap();
    crate::session::write_session_file(&b, &[Page::new(0, "B".into(), src.clone())], &app.settings)
        .unwrap();
    app.pages[0].label = "A edited".into();
    app.dirty = true;
    assert!(!app
        .open_session(b.clone(), ReplaceDecision::Cancel)
        .unwrap());
    assert!(app.dirty);
    assert_eq!(app.pages[0].label, "A edited");
    assert!(app.open_session(b.clone(), ReplaceDecision::Save).unwrap());
    assert!(!app.dirty);
    assert_eq!(app.pages[0].label, "B");
    assert_eq!(
        crate::session::load_validated_session(&a).unwrap().pages[0].label,
        "A edited"
    );
    app.pages[0].label = "B edited".into();
    app.dirty = true;
    assert!(app
        .open_session(a.clone(), ReplaceDecision::Discard)
        .unwrap());
    assert_eq!(app.pages[0].label, "A edited");
    assert_eq!(
        crate::session::load_validated_session(&b).unwrap().pages[0].label,
        "B"
    );
    for p in [a, b, src.path().clone()] {
        std::fs::remove_file(p).unwrap();
    }
}
#[test]
fn export_status_survives_navigation_but_is_invalidated_by_an_edit() {
    let ctx = egui::Context::default();
    let (mut app, _out, _work) = app(&ctx);
    app.report = Some(ExportReport {
        path: "previous.zip".into(),
        requested: 1,
        exported: 1,
        failed: 0,
        tags: 0,
        warnings: vec![],
        filters_applied: vec![],
        bytes: 10,
    });
    app.go(1);
    assert!(app.report.is_some());
    assert!(!app.dirty);
    app.invalidate();
    assert!(app.report.is_none());
    assert!(app.dirty);
}

#[test]
fn tag_navigation_uses_final_letterbox_coordinates_and_associations_are_cached() {
    let ctx = egui::Context::default();
    let (mut app, _out, _work) = app(&ctx);
    let mut page = Page::new(0, "wide".into(), Source::Image("unused.png".into()));
    page.regions.push(Region {
        text: "PT-100".into(),
        kind: Kind::Tag,
        rect: BoxN {
            x: 0.1,
            y: 0.1,
            w: 0.05,
            h: 0.05,
        },
        manual: false,
        remove: false,
        numeric_only: false,
        number_bbox: None,
        confidence: Some(0.99),
        independently_confirmed: false,
    });
    app.pages.push(page);
    app.preview_geometry = Some(crate::processing::ImageGeometry::new(
        (2000, 400),
        (0, 0, 2000, 400),
        0.,
        (3072, 1806),
    ));
    app.focus_region(0, 0);
    let center = app.normalized_view.requested_center().unwrap();
    assert!((center.y - (596. + 0.125 * 614.) / 1806.).abs() < 0.00001);
    assert_eq!(app.comparison_view.requested_center(), Some(center));
    assert_eq!(app.tag_count(0), 1);
    assert!(app.cached_tag_rows.is_none());
    let first = app.tag_rows(0);
    let second = app.tag_rows(0);
    assert!(Arc::ptr_eq(&first, &second));
    app.pages[0].regions[0].text = "PT-200".into();
    app.invalidate();
    let changed = app.tag_rows(0);
    assert!(!Arc::ptr_eq(&first, &changed));
    assert_eq!(changed[0].tag, "PT-200");
}
