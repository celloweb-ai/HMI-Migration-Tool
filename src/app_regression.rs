use super::*;
use std::sync::mpsc::{channel, Receiver, Sender};

type Harness = (App, Sender<(u64, Message)>, Receiver<(u64, Task)>);

#[test]
fn automatic_mos_and_alarm_policy_is_persisted_with_units_and_identifiers_preserved() {
    let ctx = egui::Context::default();
    let (mut a, _, _) = app(&ctx);
    let src = source("optional-indicators");
    let mut p = Page::new(0, "selection".into(), src.clone());
    for (i, (kind, text)) in [
        (Kind::Status, "MOS"),
        (Kind::Alarm, "L"),
        (Kind::Alarm, "LL"),
        (Kind::Alarm, "H"),
        (Kind::Alarm, "HH"),
        (Kind::Unit, "L"),
        (Kind::Interlock, "PSD"),
    ]
    .into_iter()
    .enumerate()
    {
        p.regions.push(Region {
            uid: new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: 0.02 + i as f32 * 0.13,
                y: 0.4,
                w: 0.08,
                h: 0.04,
            },
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
    }
    a.project.pages = vec![p];
    a.selection.focus = Some(0);
    for region in &mut a.project.pages[0].regions[..5] {
        region.choose(ReviewChoice::Keep);
    }
    a.project.settings.remove_dynamic_status = false;
    let states = a.element_states();
    assert_eq!(states[0], ReviewChoice::Keep);
    assert!(states[1..5]
        .iter()
        .all(|state| *state == ReviewChoice::Keep));
    assert_eq!(states[5], ReviewChoice::Keep);
    assert_eq!(states[6], ReviewChoice::Keep);
    let path = session("automatic-indicators");
    crate::session::write_session_file(&path, &a.project.pages, &a.project.settings).unwrap();
    let saved = crate::session::load_validated_session(&path).unwrap();
    assert!(saved.settings.remove_dynamic_status && !saved.settings.remove_units);
    assert!(!saved.pages[0].regions[0].remove);
    assert_eq!(
        saved.pages[0].regions[0].review_choice,
        Some(ReviewChoice::Keep)
    );
    for region in &saved.pages[0].regions[1..5] {
        assert_eq!(region.review_choice, Some(ReviewChoice::Keep));
        assert!(!region.remove);
    }
    assert!(!saved.pages[0].regions[5].remove);
    assert!(!saved.pages[0].regions[6].remove);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(src.path()).unwrap();
}

#[test]
fn a04_selection_does_not_move_to_an_equal_bounds_protection_after_deletion() {
    let ctx = egui::Context::default();
    let (mut a, _, _) = app(&ctx);
    let src = source("stable-region-id");
    let mut p = Page::new(0, "selection".into(), src.clone());
    for kind in [Kind::Value, Kind::Protect] {
        p.regions.push(Region {
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            text: format!("{kind:?}"),
            rect: BoxN::default(),
            kind,
        });
    }
    a.project.pages = vec![p];
    a.set_focus(0);
    a.select_element(0, 0);
    a.element_states();
    a.project.pages[0].regions.remove(0);
    a.invalidate();
    a.element_states();
    assert!(a.review.elements.selected_uid.is_none());
    assert!(a.review.selected_region.is_none());
    std::fs::remove_file(src.path()).unwrap();
}
pub(super) fn app(ctx: &egui::Context) -> Harness {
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

pub(super) fn ux_text_centers(shapes: &[egui::epaint::ClippedShape], label: &str) -> Vec<Pos2> {
    fn collect(shape: &egui::epaint::Shape, label: &str, centers: &mut Vec<Pos2>) {
        match shape {
            egui::epaint::Shape::Text(text) if text.galley.job.text == label => {
                centers.push(Rect::from_min_size(text.pos, text.galley.size()).center());
            }
            egui::epaint::Shape::Vec(children) => {
                for child in children {
                    collect(child, label, centers);
                }
            }
            _ => {}
        }
    }
    let mut centers = Vec::new();
    for clipped in shapes {
        collect(&clipped.shape, label, &mut centers);
    }
    centers.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    centers
}

pub(super) fn ux_pointer_events(position: Pos2, pressed: bool) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(position),
        egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

#[test]
fn language_buttons_translate_the_open_interface_and_persist_both_directions() {
    let path =
        crate::preferences::unique_temp_path(&std::env::temp_dir().join("hmi-language.json"));
    let ctx = egui::Context::default();
    let (mut a, _out, _work) = app(&ctx);
    a.shell.preferences.apply(&ctx);
    a.shell.preferences_path = Some(path.clone());
    let frame = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 800.))),
                events,
                ..Default::default()
            },
            |ctx| app.top(ctx),
        )
        .shapes
    };
    let click = |app: &mut App, label: &str| {
        for _ in 0..3 {
            frame(app, vec![]);
        }
        let shapes = frame(app, vec![]);
        let centers = ux_text_centers(&shapes, label);
        assert_eq!(centers.len(), 1, "menu target {label}");
        let p = centers[0];
        frame(app, vec![egui::Event::PointerMoved(p)]);
        frame(app, ux_pointer_events(p, true));
        frame(app, ux_pointer_events(p, false));
    };
    for (menu, button, language, help, step) in [
        (
            "Preferências",
            "English (US)",
            Language::English,
            "Help",
            "Step 1 of 4",
        ),
        (
            "Preferences",
            "Português (Brasil)",
            Language::Portuguese,
            "Ajuda",
            "Etapa 1 de 4",
        ),
    ] {
        click(&mut a, menu);
        click(&mut a, button);
        assert_eq!(a.shell.preferences.language, language);
        assert_eq!(crate::localization::language(), language);
        assert_eq!(Preferences::load(&path).unwrap(), a.shell.preferences);
        let updated = frame(&mut a, vec![]);
        assert!(!ux_text_centers(&updated, help).is_empty(), "{help}");
        assert!(!ux_text_centers(&updated, step).is_empty(), "{step}");
        assert_eq!(a.flow.step, 0);
        egui::Popup::close_all(&ctx);
    }
    std::fs::remove_file(path).unwrap();
}

pub(super) fn canvas_ux_fixture(ctx: &egui::Context) -> App {
    let _ = ctx.run(
        egui::RawInput {
            max_texture_side: Some(4096),
            ..Default::default()
        },
        |_| {},
    );
    crate::localization::set_language(Language::Portuguese);
    let (mut app, _, _) = app(ctx);
    let mut page = Page::new(0, "zoom".into(), Source::Image("unused.png".into()));
    page.selected = true;
    page.analyzed = true;
    let geometry = crate::processing::ImageGeometry::new(
        (2400, 1800),
        (200, 300, 2000, 1000),
        0.,
        (3072, 1806),
    );
    page.crop = geometry.source_crop();
    app.project.pages = vec![page];
    app.selection.focus = Some(0);
    app.flow.step = 2;
    app.views.comparison = false;
    app.preview.geometry = Some(geometry);
    app.preview.original = Some(ctx.load_texture(
        "canvas-ux-original",
        egui::ColorImage::filled([2400, 1800], Color32::GRAY),
        Default::default(),
    ));
    app.preview.cleaned = Some(ctx.load_texture(
        "canvas-ux-normalized",
        egui::ColorImage::filled([3072, 1806], Color32::LIGHT_GRAY),
        Default::default(),
    ));
    app.views.original.scale = Some(0.8);
    app.views.normalized.scale = Some(0.3);
    app
}

pub(super) fn canvas_ux_frame(
    ctx: &egui::Context,
    app: &mut App,
    size: Vec2,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.canvas(ui, true));
        },
    )
    .shapes
}

fn canvas_ux_settle(
    ctx: &egui::Context,
    app: &mut App,
    size: Vec2,
) -> Vec<egui::epaint::ClippedShape> {
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = canvas_ux_frame(ctx, app, size, vec![]);
    }
    shapes
}

fn canvas_ux_click(ctx: &egui::Context, app: &mut App, size: Vec2, position: Pos2) {
    let _ = canvas_ux_frame(ctx, app, size, ux_pointer_events(position, true));
    let _ = canvas_ux_frame(ctx, app, size, ux_pointer_events(position, false));
}

fn canvas_ux_image_scale(shapes: &[egui::epaint::ClippedShape], texture: &TextureHandle) -> f32 {
    fn collect(shape: &egui::epaint::Shape, id: egui::TextureId, bounds: &mut Vec<Rect>) {
        match shape {
            egui::epaint::Shape::Mesh(mesh) if mesh.texture_id == id => {
                let mut rect = Rect::NOTHING;
                for vertex in &mesh.vertices {
                    rect = rect.union(Rect::from_min_max(vertex.pos, vertex.pos));
                }
                bounds.push(rect);
            }
            egui::epaint::Shape::Vec(children) => {
                for child in children {
                    collect(child, id, bounds);
                }
            }
            _ => {}
        }
    }
    let mut bounds = Vec::new();
    for shape in shapes {
        collect(&shape.shape, texture.id(), &mut bounds);
    }
    assert_eq!(
        bounds.len(),
        1,
        "Expected one painted image, got {bounds:?}"
    );
    assert!(bounds[0].is_finite() && bounds[0].is_positive());
    bounds[0].width() / texture.size_vec2().x
}

fn canvas_ux_assert_synced(app: &App, shapes: &[egui::epaint::ClippedShape]) {
    let original = canvas_ux_image_scale(shapes, app.preview.original.as_ref().unwrap());
    let normalized = canvas_ux_image_scale(shapes, app.preview.cleaned.as_ref().unwrap());
    let geometry = app.preview.geometry.unwrap();
    let factor = geometry.fitted.2 as f32 / geometry.rotated_size.0 as f32;
    assert!(
        (normalized - (original / factor).clamp(0.01, 8.)).abs() < 0.0001,
        "Painted scales diverged: original={original}, normalized={normalized}, factor={factor}"
    );
}

#[test]
fn canvas_right_fit_survives_idle_and_resynchronizes_after_resize() {
    let ctx = egui::Context::default();
    let mut app = canvas_ux_fixture(&ctx);
    let large = Vec2::new(1360., 900.);
    let small = Vec2::new(1040., 620.);
    let shapes = canvas_ux_settle(&ctx, &mut app, large);
    let fit = ux_text_centers(&shapes, "Ajustar");
    assert_eq!(fit.len(), 2);
    canvas_ux_click(&ctx, &mut app, large, fit[1]);
    assert!(
        app.views.normalized.scale.is_none(),
        "The right Fit button was not activated"
    );
    let shapes = canvas_ux_settle(&ctx, &mut app, large);
    assert!(
        app.views.normalized.scale.is_none(),
        "Idle must not replace right Fit with a fixed scale"
    );
    canvas_ux_assert_synced(&app, &shapes);
    let before = canvas_ux_image_scale(&shapes, app.preview.original.as_ref().unwrap());
    let shapes = canvas_ux_settle(&ctx, &mut app, small);
    assert!(app.views.normalized.scale.is_none());
    assert!(
        (canvas_ux_image_scale(&shapes, app.preview.original.as_ref().unwrap()) - before).abs()
            > 0.01
    );
    canvas_ux_assert_synced(&app, &shapes);
}

#[test]
fn canvas_left_fit_resynchronizes_after_resize_without_clamping_bounce() {
    let ctx = egui::Context::default();
    let mut app = canvas_ux_fixture(&ctx);
    let large = Vec2::new(1360., 900.);
    let small = Vec2::new(1040., 620.);
    let shapes = canvas_ux_settle(&ctx, &mut app, large);
    let fit = ux_text_centers(&shapes, "Ajustar");
    assert_eq!(fit.len(), 2);
    canvas_ux_click(&ctx, &mut app, large, fit[0]);
    assert!(
        app.views.original.scale.is_none(),
        "The left Fit button was not activated"
    );
    let shapes = canvas_ux_settle(&ctx, &mut app, large);
    canvas_ux_assert_synced(&app, &shapes);
    let before = app.views.normalized.scale.unwrap();
    let shapes = canvas_ux_settle(&ctx, &mut app, small);
    assert!(
        app.views.original.scale.is_none(),
        "Follower clamping must not replace source Fit"
    );
    assert!((app.views.normalized.scale.unwrap() - before).abs() > 0.01);
    canvas_ux_assert_synced(&app, &shapes);
}

#[test]
fn canvas_sync_checkbox_aligns_existing_views_and_does_not_bounce_at_the_zoom_limit() {
    for source_scale in [0.6, 0.01] {
        let ctx = egui::Context::default();
        let mut app = canvas_ux_fixture(&ctx);
        app.views.synced = false;
        app.views.original.scale = Some(source_scale);
        app.views.normalized.scale = Some(0.8);
        let size = Vec2::new(1360., 900.);
        let shapes = canvas_ux_settle(&ctx, &mut app, size);
        let toggle = ux_text_centers(&shapes, "Sincronizar zoom");
        assert_eq!(toggle.len(), 1);
        canvas_ux_click(&ctx, &mut app, size, toggle[0]);
        assert!(
            app.views.synced,
            "The synchronization checkbox was not activated"
        );
        let shapes = canvas_ux_settle(&ctx, &mut app, size);
        assert_eq!(app.views.original.scale, Some(source_scale));
        canvas_ux_assert_synced(&app, &shapes);
    }
}

pub(super) fn source(name: &str) -> Source {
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
    app.project.pages = vec![page.clone()];
    app.selection.focus = Some(0);
    app.flow.step = 2;
    app.preview.revision = 7;
    let mut analyzed = page;
    analyzed.analyzed = true;
    out.send((
        app.worker.project_generation,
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
            }
            .into_ui()),
        ),
    ))
    .unwrap();
    app.receive(&ctx);
    assert!(app.project.pages[0].analyzed && app.project.dirty);
    std::fs::remove_file(src.path()).unwrap();
}

#[test]
fn preview_diagnostics_expire_with_the_decision_and_real_errors_remain_visible() {
    let ctx = egui::Context::default();
    let (mut app, out, _work) = app(&ctx);
    let src = source("preview-diagnostic");
    app.project.pages = vec![Page::new(0, "screen".into(), src.clone())];
    app.selection.focus = Some(0);
    app.flow.step = 2;
    let note = "Selo PSD: cor neutralizada";
    let failure = "Preview failed";
    let render = |app: &mut App, diagnostics| {
        ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if diagnostics {
                    app.review_diagnostics(ui)
                } else {
                    app.canvas(ui, true)
                }
            });
        })
    };
    let reply = |app: &mut App, result| {
        out.send((
            app.worker.project_generation,
            Message::Preview(app.preview.revision, result),
        ))
        .unwrap();
        app.receive(&ctx);
    };
    reply(&mut app, Err(failure.into()));
    assert_eq!(
        ux_text_centers(&render(&mut app, false).shapes, failure).len(),
        1
    );
    reply(
        &mut app,
        Ok(worker::PreviewImages {
            geometry: None,
            analyzed_page: None,
            original: Arc::new(crate::ingest::load_native(&src).unwrap()),
            source_version: src.version().ok(),
            normalized: Some(crate::ingest::load_native(&src).unwrap()),
            comparison_original: None,
            warning: note.into(),
            qa_gate: None,
            filters_applied: vec![],
        }
        .into_ui()),
    );
    assert!(app.preview.error.is_empty());
    assert_eq!(
        ux_text_centers(&render(&mut app, true).shapes, note).len(),
        1
    );
    app.review_committed(Some(0));
    assert!(app.preview.cleaned.is_none() && app.preview.original.is_some());
    for diagnostics in [false, true] {
        assert!(ux_text_centers(&render(&mut app, diagnostics).shapes, note).is_empty());
    }
    reply(&mut app, Err(failure.into()));
    assert_eq!(
        ux_text_centers(&render(&mut app, false).shapes, failure).len(),
        1
    );
    std::fs::remove_file(src.path()).unwrap();
}

fn identity_fixture_region() -> Region {
    Region {
        uid: new_region_id(),
        text: String::new(),
        kind: Kind::Value,
        rect: BoxN {
            x: 0.1,
            y: 0.1,
            w: 0.1,
            h: 0.05,
        },
        manual: true,
        remove: true,
        numeric_only: false,
        number_bbox: None,
        confidence: None,
        independently_confirmed: false,
        removal_requested: true,
        review_choice: Some(ReviewChoice::Pending),
    }
}
#[test]
fn a19_background_page_completion_reuses_focused_associations_but_focused_edits_invalidate_them() {
    let ctx = egui::Context::default();
    let (mut app, _out, _work) = app(&ctx);
    let src = source("focused-review-cache");
    app.project.pages = (0..2)
        .map(|id| Page::new(id, format!("page{id}"), src.clone()))
        .collect();
    let mut r = identity_fixture_region();
    r.text = "12.5".into();
    r.numeric_only = true;
    r.number_bbox = Some(r.rect);
    r.choose(ReviewChoice::Remove);
    app.project.pages[0].regions = vec![r];
    app.selection.focus = Some(0);
    let states = app.element_states();
    app.project.pages[1].apply_ocr_result(vec![], 0., src.version().unwrap());
    app.bump_content();
    assert!(Arc::ptr_eq(&states, &app.element_states()));
    app.project.pages[0].regions[0].choose(ReviewChoice::Keep);
    app.invalidate();
    let changed = app.element_states();
    assert!(!Arc::ptr_eq(&states, &changed));
    assert_eq!(changed[0], ReviewChoice::Keep);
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
    app.worker.busy = true;
    app.worker.pending_import = Some((true, None));
    out.send((
        app.worker.project_generation,
        Message::Imported(vec![Page::new(0, "OLD IMPORT".into(), src.clone())], vec![]),
    ))
    .unwrap();
    app.configure_start(None, Some(file.clone()));
    app.receive(&ctx);
    assert_eq!(app.project.pages.len(), 1);
    assert_eq!(app.project.pages[0].label, "SESSION");
    assert!(!app.project.dirty);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_file(src.path()).unwrap();
}
#[test]
fn a_failed_replacement_import_keeps_the_project_and_its_save_state() {
    let ctx = egui::Context::default();
    let (mut app, out, _work) = app(&ctx);
    let src = source("import");
    let previous = session("import");
    app.project.pages = vec![Page::new(0, "CURRENT".into(), src.clone())];
    app.project.session_path = Some(previous.clone());
    app.import(vec!["missing-document.pdf".into()]);
    assert_eq!(app.project.pages[0].label, "CURRENT");
    out.send((
        app.worker.project_generation,
        Message::Imported(vec![], vec!["Invalid document".into()]),
    ))
    .unwrap();
    app.receive(&ctx);
    assert_eq!(app.project.pages[0].label, "CURRENT");
    assert_eq!(app.project.session_path, Some(previous));
    assert!(!app.project.dirty);
    assert!(app.history.undo.is_empty());
    std::fs::remove_file(src.path()).unwrap();
}
#[test]
fn reopening_current_session_after_save_reads_the_new_revision() {
    use app_session::ReplaceDecision;
    let ctx = egui::Context::default();
    let (mut app, _out, _work) = app(&ctx);
    let src = source("reopen-after-save");
    let path = session("reopen-after-save");
    app.project.pages = vec![Page::new(0, "A".into(), src.clone())];
    app.project.session_path = Some(path.clone());
    crate::session::write_session_file(&path, &app.project.pages, &app.project.settings).unwrap();
    app.project.pages[0].label = "A edited".into();
    app.project.dirty = true;

    assert!(app
        .open_session(path.clone(), ReplaceDecision::Save)
        .unwrap());
    assert_eq!(app.project.pages[0].label, "A edited");
    assert_eq!(app.project.session_path.as_ref(), Some(&path));
    assert!(!app.project.dirty);

    // A second save must never restore the original, stale revision.
    app.save();
    assert_eq!(
        crate::session::load_validated_session(&path).unwrap().pages[0].label,
        "A edited"
    );
    std::fs::remove_file(path).unwrap();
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
    app.project.pages = vec![Page::new(0, "A".into(), src.clone())];
    app.project.session_path = Some(a.clone());
    crate::session::write_session_file(&a, &app.project.pages, &app.project.settings).unwrap();
    crate::session::write_session_file(
        &b,
        &[Page::new(0, "B".into(), src.clone())],
        &app.project.settings,
    )
    .unwrap();
    app.project.pages[0].label = "A edited".into();
    app.project.dirty = true;
    assert!(!app
        .open_session(b.clone(), ReplaceDecision::Cancel)
        .unwrap());
    assert!(app.project.dirty);
    assert_eq!(app.project.pages[0].label, "A edited");
    assert!(app.open_session(b.clone(), ReplaceDecision::Save).unwrap());
    assert!(!app.project.dirty);
    assert_eq!(app.project.pages[0].label, "B");
    assert_eq!(
        crate::session::load_validated_session(&a).unwrap().pages[0].label,
        "A edited"
    );
    app.project.pages[0].label = "B edited".into();
    app.project.dirty = true;
    assert!(app
        .open_session(a.clone(), ReplaceDecision::Discard)
        .unwrap());
    assert_eq!(app.project.pages[0].label, "A edited");
    assert_eq!(
        crate::session::load_validated_session(&b).unwrap().pages[0].label,
        "B"
    );
    for p in [a, b, src.path().clone()] {
        std::fs::remove_file(p).unwrap();
    }
}
#[test]
fn completed_export_survives_navigation_and_edits_as_a_historical_result() {
    let ctx = egui::Context::default();
    let (mut app, _out, _work) = app(&ctx);
    app.export.report = Some(ExportReport {
        qa_warning_screens: 0,
        occurrences: 0,
        path: "previous.zip".into(),
        format: OutputFormat::Png,
        dimensions: (3072, 1806),
        configuration: "previous".into(),
        requested: 1,
        exported: 1,
        failed: 0,
        tags: 0,
        warnings: vec![],
        filters_applied: vec![],
        bytes: 10,
    });
    app.go(1);
    assert!(app.export.report.is_some());
    assert!(!app.project.dirty);
    app.invalidate();
    assert!(app.export.report.is_some());
    assert!(app.project.dirty);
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
        uid: crate::model::new_region_id(),
        removal_requested: false,
        review_choice: None,
    });
    app.project.pages.push(page);
    app.set_focus(0);
    app.preview.geometry = Some(crate::processing::ImageGeometry::new(
        (2000, 400),
        (0, 0, 2000, 400),
        0.,
        (3072, 1806),
    ));
    app.focus_region(0, 0);
    let center = app.views.normalized.requested_center().unwrap();
    assert!((center.y - (596. + 0.125 * 614.) / 1806.).abs() < 0.00001);
    assert_eq!(app.views.comparison_view.requested_center(), Some(center));
    assert_eq!(app.tag_count(0), 1);
    assert!(app.cache.tag_rows.is_none());
    let first = app.tag_rows(0);
    let second = app.tag_rows(0);
    assert!(Arc::ptr_eq(&first, &second));
    let geometry = app.preview.geometry;
    assert_eq!(first[0].tag, "PT-100");
    assert!((first[0].y + first[0].h / 2. - center.y).abs() < 0.00001);
    app.project.pages[0].regions[0].text = "PT-200".into();
    app.invalidate();
    assert!(
        app.tag_rows(0).is_empty(),
        "Stale geometry must not leak source coordinates"
    );
    app.set_preview_geometry(geometry);
    let changed = app.tag_rows(0);
    assert!(!Arc::ptr_eq(&first, &changed));
    assert_eq!(changed[0].tag, "PT-200");
}

#[test]
fn rejected_and_unchanged_inventory_imports_preserve_state_and_a_valid_edit_has_one_undo() {
    let ctx = egui::Context::default();
    let (mut app, out, _work) = app(&ctx);
    let src = source("inventory-state");
    let mut page = Page::new(0, "CURRENT".into(), src.clone());
    page.analyzed = true;
    page.regions.push(Region {
        text: "10".into(),
        rect: BoxN {
            x: 0.2,
            y: 0.3,
            w: 0.1,
            h: 0.05,
        },
        kind: Kind::Value,
        manual: true,
        remove: true,
        numeric_only: true,
        number_bbox: None,
        confidence: Some(1.),
        independently_confirmed: true,
        uid: crate::model::new_region_id(),
        removal_requested: false,
        review_choice: None,
    });
    app.project.pages = vec![page.clone()];
    app.project.session_path = Some("saved.pivision".into());
    app.project.dirty = false;
    app.export.report = Some(ExportReport {
        qa_warning_screens: 0,
        occurrences: 0,
        path: "previous.zip".into(),
        format: OutputFormat::Png,
        dimensions: (3072, 1806),
        configuration: "previous".into(),
        requested: 1,
        exported: 1,
        failed: 0,
        tags: 0,
        warnings: vec![],
        filters_applied: vec![],
        bytes: 123,
    });
    for result in [Err("Rejected inventory".into()), Ok(vec![])] {
        app.dispatch(Task::ImportInventory(
            app.selected(),
            "inventory.csv".into(),
        ));
        out.send((
            app.worker.project_generation,
            Message::InventoryImported(result),
        ))
        .unwrap();
        app.receive(&ctx);
        assert_eq!(app.project.pages[0].regions, page.regions);
        assert_eq!(
            app.project.session_path,
            Some(PathBuf::from("saved.pivision"))
        );
        assert!(!app.project.dirty && app.history.undo.is_empty() && !app.worker.busy);
        assert_eq!(app.export.report.as_ref().unwrap().bytes, 123);
    }
    let mut changed = page.clone();
    changed.regions[0].text = "12.5".into();
    out.send((
        app.worker.project_generation,
        Message::InventoryImported(Ok(vec![crate::inventory::Edit {
            before: page.clone(),
            regions: changed.regions,
            readout_links: changed.readout_links,
        }])),
    ))
    .unwrap();
    app.receive(&ctx);
    assert!(app.project.dirty);
    assert_eq!(app.history.undo.len(), 1);
    assert_eq!(app.project.pages[0].regions[0].text, "12.5");
    app.undo();
    assert_eq!(app.project.pages[0].regions, page.regions);
    std::fs::remove_file(src.path()).unwrap();
}

#[test]
fn inventory_import_keeps_another_pages_completed_preparation_and_checks_all_edits() {
    let ctx = egui::Context::default();
    let (mut app, out, _work) = app(&ctx);
    let src = source("concurrent-inventory");
    let mut page = Page::new(0, "A".into(), src.clone());
    page.analyzed = true;
    page.selected = true;
    page.regions.push(
        serde_json::from_value(serde_json::json!({
            "text":"PT-100","kind":"Tag","manual":false,"remove":false,
            "rect":{"x":0.25,"y":0.25,"w":0.25,"h":0.25}
        }))
        .unwrap(),
    );
    let mut pending = Page::new(1, "B".into(), src.clone());
    pending.selected = true;
    app.project.pages = vec![page.clone(), pending];
    let cancel = AtomicBool::new(false);
    let mut rows = crate::inventory::collect(
        std::slice::from_ref(&page),
        &app.project.settings,
        &cancel,
        |_, _, _| {},
    )
    .unwrap();
    rows[0].text = "PT-200".into();
    let edits = crate::inventory::import_edits(&rows, app.selected(), &cancel).unwrap();
    assert_eq!(edits.len(), 1);
    app.project.pages[1].apply_ocr_result(page.regions.clone(), 0., src.version().unwrap());
    let finished = app.project.pages[1].regions.clone();
    out.send((
        app.worker.project_generation,
        Message::InventoryImported(Ok(edits)),
    ))
    .unwrap();
    app.receive(&ctx);
    assert_eq!(app.project.pages[0].regions[0].text, "PT-200");
    assert!(app.project.pages[1].analyzed);
    assert_eq!(app.project.pages[1].regions, finished);
    app.undo();
    assert_eq!(app.project.pages[0].regions, page.regions);
    assert_eq!(app.project.pages[1].regions, finished);

    // A conflict on the last edited page must not partially update the first.
    let mut rows = crate::inventory::collect(
        &app.project.pages,
        &app.project.settings,
        &cancel,
        |_, _, _| {},
    )
    .unwrap();
    for row in &mut rows {
        row.text = "PT-300".into();
    }
    let edits = crate::inventory::import_edits(&rows, app.selected(), &cancel).unwrap();
    assert_eq!(edits.len(), 2);
    app.project.pages[1].regions[0].text = "PT-400".into();
    out.send((
        app.worker.project_generation,
        Message::InventoryImported(Ok(edits)),
    ))
    .unwrap();
    app.receive(&ctx);
    assert_eq!(app.project.pages[0].regions, page.regions);
    assert_eq!(app.project.pages[1].regions[0].text, "PT-400");
    assert!(app.history.undo.is_empty());
    std::fs::remove_file(src.path()).unwrap();
}

#[test]
fn failed_crop_confirmation_preserves_the_entire_batch() {
    let ctx = egui::Context::default();
    let (mut app, _out, _work) = app(&ctx);
    let src = source("crop-transaction");
    let missing = Source::Image(src.path().with_extension("missing"));
    app.project.pages = vec![
        Page::new(0, "A".into(), src.clone()),
        Page::new(1, "B".into(), src.clone()),
        Page::new(2, "C".into(), missing),
    ];
    for p in &mut app.project.pages {
        p.selected = true;
    }
    assert!(app.project.pages[0].confirm_crop());
    app.flow.step = 1;
    app.flow.reached = 1;
    app.mark_saved();
    app.advance_workflow();
    assert_eq!(app.flow.step, 1);
    assert_eq!(app.selection.focus, Some(2));
    assert!(app.project.pages[0].crop_confirmed());
    assert!(app.project.pages[1].crop_approval.is_none());
    assert!(app.project.pages[2].crop_approval.is_none());
    assert!(!app.project.dirty);
    std::fs::remove_file(src.path()).unwrap();
}

#[test]
fn workflow_gates_future_steps_keeps_approvals_and_handles_stale_and_failed_validation() {
    let ctx = egui::Context::default();
    // This test delivers a full-size 3072 x 1806 preview after undo. The
    // headless context has no GPU to report the supported texture size.
    let _ = ctx.run(
        egui::RawInput {
            max_texture_side: Some(4096),
            ..Default::default()
        },
        |_| {},
    );
    let (mut app, out, work) = app(&ctx);
    let source = source("workflow");
    let mut page = Page::new(0, "P-102".into(), source.clone());
    page.selected = true;
    page.analyzed = true;
    app.project.pages = vec![page];
    app.go(3);
    assert_eq!(app.flow.step, 0);
    app.advance_workflow();
    assert_eq!(app.flow.step, 1);
    assert!(app.history.undo.is_empty());
    app.go(3);
    assert_eq!(app.flow.step, 1);
    assert_eq!(
        app.workflow_limit(),
        1,
        "The visible step bar primes eligibility before confirmation"
    );
    app.advance_workflow();
    assert_eq!(app.flow.step, 2);
    assert!(app.project.pages[0].crop_confirmed());
    let pending: Vec<_> = work
        .try_iter()
        .filter_map(|(_, task)| {
            if let Task::PreparePage(job) = task {
                Some(*job)
            } else {
                None
            }
        })
        .collect();
    for job in pending {
        let (ticket, id, key) = (job.ticket, job.page.id, job.input.clone());
        let prepared = worker::prepare_for_review(job, &mut None, &mut None).unwrap();
        app.receive_prepared(&ctx, ticket, id, key, Ok(Box::new(prepared)));
    }
    let regions = app.project.pages[0].regions.clone();
    let history = app.history.undo.len();
    app.go(1);
    app.go(2);
    assert_eq!(app.project.pages[0].regions, regions);
    assert_eq!(app.history.undo.len(), history);
    app.advance_workflow();
    let revision = app.flow.validation_request.unwrap();
    app.advance_workflow(); // duplicate dispatch is ignored
    let tasks: Vec<_> = work
        .try_iter()
        .filter(|(_, t)| matches!(t, Task::ValidateReview(..)))
        .collect();
    assert_eq!(tasks.len(), 1);
    out.send((
        app.worker.project_generation,
        Message::ReviewValidated(revision, Err("fixture failure".into())),
    ))
    .unwrap();
    app.receive(&ctx);
    assert!(!app.worker.busy);
    assert_eq!(app.flow.step, 2);
    app.advance_workflow();
    let revision = app.flow.validation_request.unwrap();
    let pages = app.selected();
    let configuration = export::review_configuration(&pages, &app.project.settings);
    out.send((
        app.worker.project_generation,
        Message::ReviewValidated(
            revision,
            Ok(worker::ValidatedReview {
                pages,
                issues: vec![],
                configuration,
            }),
        ),
    ))
    .unwrap();
    app.receive(&ctx);
    assert!(!app.worker.busy);
    assert_eq!(app.flow.step, 3);
    assert!(!work.try_iter().any(|(_, t)| matches!(t, Task::Export(..))));
    app.project.settings.output_format = OutputFormat::Jpeg;
    assert_eq!(
        app.workflow_limit(),
        3,
        "Encoding does not invalidate image review"
    );
    app.go(1);
    app.snapshot();
    app.project.pages[0].set_crop(BoxN {
        x: 0.1,
        y: 0.1,
        w: 0.8,
        h: 0.7,
    });
    assert_eq!(app.workflow_limit(), 1);
    app.undo();
    assert!(app.project.pages[0].crop_confirmed());
    assert_eq!(app.workflow_limit(), 3);
    app.go(2);
    app.flow.review_validation = None;
    app.flow.preparation.dirty = true;
    app.advance_workflow();
    // Undo invalidates stale previews. Wait for the real restored page before
    // taking the validation snapshot, exactly as the background worker does.
    assert!(app.validation_waiting());
    if app.flow.validation_request.is_none() {
        let pending: Vec<_> = work
            .try_iter()
            .filter_map(|(_, task)| match task {
                Task::PreparePage(job) => Some(*job),
                _ => None,
            })
            .collect();
        assert_eq!(pending.len(), 1);
        for job in pending {
            let (ticket, id, key) = (job.ticket, job.page.id, job.input.clone());
            let prepared = worker::prepare_for_review(job, &mut None, &mut None).unwrap();
            app.receive_prepared(&ctx, ticket, id, key, Ok(Box::new(prepared)));
        }
        app.finish_prepared_validation();
    }
    let revision = app.flow.validation_request.unwrap();
    app.invalidate(); // edits made after the task snapshot
    out.send((
        app.worker.project_generation,
        Message::ReviewValidated(revision, Err("stale failure".into())),
    ))
    .unwrap();
    app.receive(&ctx);
    assert!(!app.worker.busy);
    assert_eq!(app.flow.step, 2);
    std::fs::remove_file(source.path()).unwrap();
}

#[test]
fn export_snapshot_always_reports_bundle_and_rejects_duplicate_dispatches() {
    let ctx = egui::Context::default();
    let (mut app, out, work) = app(&ctx);
    let source = source("export-snapshot");
    let mut page = Page::new(0, "P-102".into(), source.clone());
    page.selected = true;
    page.analyzed = true;
    page.confirm_crop();
    app.project.pages = vec![page];
    app.flow.step = 3;
    app.flow.reached = 3;
    app.flow.review_validation = Some(worker::ValidatedReview {
        pages: app.selected(),
        issues: vec![],
        configuration: export::review_configuration(&app.selected(), &app.project.settings),
    });
    for (index, format) in [(0, OutputFormat::Png), (1, OutputFormat::Jpeg)] {
        app.project.settings.output_format = format;
        app.bump_content();
        let destination = std::env::temp_dir().join(format!(
            "hmi-export-snapshot-{}-{index}.zip",
            std::process::id()
        ));
        assert!(app.begin_export_to(destination.clone()));
        assert!(!app.begin_export_to(destination.clone()));
        let tasks: Vec<_> = work
            .try_iter()
            .filter_map(|(_, task)| {
                if let Task::Export(p, s, path, _) = task {
                    Some((p, s, path))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(tasks.len(), 1);
        let (pages, settings, path) = tasks.into_iter().next().unwrap();
        assert_eq!(settings.output_format, format);
        if index == 0 {
            app.project.settings.output_format = OutputFormat::Jpeg;
        } // perturb live UI state after dispatch
        let report = export::export(
            pages,
            settings,
            &path,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {},
        )
        .unwrap();
        assert_eq!(report.format, OutputFormat::Both);
        assert_eq!(report.dimensions, (3072, 1806));
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut entry = zip.by_index(0).unwrap();
        assert!(entry.name().unwrap().ends_with(".jpg"));
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
        let image = image::load_from_memory(&bytes).unwrap();
        assert_eq!((image.width(), image.height()), report.dimensions);
        drop(entry);
        drop(zip);
        out.send((app.worker.project_generation, Message::Exported(Ok(report))))
            .unwrap();
        app.receive(&ctx);
        assert!(!app.worker.busy);
        assert_eq!(
            app.export.report.as_ref().unwrap().format,
            OutputFormat::Both
        );
        out.send((
            app.worker.project_generation,
            Message::Exported(Err("fixture write failure".into())),
        ))
        .unwrap();
        app.receive(&ctx);
        assert_eq!(app.export.report.as_ref().unwrap().path, path);
        assert_eq!(
            app.export.last_error.as_deref(),
            Some("fixture write failure")
        );
        assert!(app.workflow_instruction().starts_with("Falha ao exportar"));
        std::fs::remove_file(destination).unwrap();
    }
    std::fs::remove_file(source.path()).unwrap();
}

#[test]
fn image_adjustments_and_crop_approvals_survive_save_resume_undo_and_redo() {
    let ctx = egui::Context::default();
    let (mut app, _out, _work) = app(&ctx);
    let source = source("resume-approvals");
    let mut page = Page::new(0, "P-103".into(), source.clone());
    page.selected = true;
    page.confirm_crop();
    app.project.pages = vec![page];
    app.flow.reached = 2;
    app.flow.step = 2;
    let original = app.project.settings.clone();
    app.snapshot_settings_discrete(&original);
    app.project.settings.denoise = true;
    app.invalidate();
    assert_eq!(app.history.undo.len(), 1);
    app.undo();
    assert!(!app.project.settings.denoise);
    assert!(app.project.pages[0].crop_confirmed());
    app.redo();
    assert!(app.project.settings.denoise);
    assert!(app.project.pages[0].crop_confirmed());
    let path = session("resume-approvals");
    crate::session::write_session_with_workflow(
        &path,
        &app.project.pages,
        &app.project.settings,
        Some(app.workflow()),
    )
    .unwrap();
    let loaded = crate::session::load_validated_session(&path).unwrap();
    assert!(loaded.settings.denoise);
    assert!(loaded.settings.remove_values); // mandatory operational policy
    assert!(loaded.pages[0].crop_confirmed());
    app.configure_start(None, Some(path.clone()));
    assert_eq!(app.flow.step, 2);
    assert!(app.project.pages[0].crop_confirmed());
    let legacy = session("legacy-needs-crop");
    crate::session::write_session_file(&legacy, &app.project.pages, &app.project.settings).unwrap();
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&legacy).unwrap()).unwrap();
    json["pages"][0]
        .as_object_mut()
        .unwrap()
        .remove("crop_approval");
    std::fs::write(&legacy, serde_json::to_vec(&json).unwrap()).unwrap();
    app.configure_start(Some(3), Some(legacy.clone()));
    assert_eq!(
        app.flow.step, 1,
        "Legacy resume must require crop confirmation instead of jumping to export"
    );
    std::fs::remove_file(source.path()).unwrap();
    app.flow.limit_cache.set(None);
    assert_eq!(app.checked_workflow_limit(), 1);
    for file in [path, legacy] {
        std::fs::remove_file(file).unwrap();
    }
}

#[test]
fn restoring_image_adjustments_is_one_reversible_edit_and_keeps_region_decisions() {
    let ctx = egui::Context::default();
    let (mut app, _out, _work) = app(&ctx);
    app.project.settings.background_snap = true;
    app.project.settings.dark_boost = 35;
    app.project.settings.sharpness = true;
    app.project.settings.experion_monochrome = true;
    app.project.settings.safety_seals = crate::safety::SealPolicy::Neutralize;
    let before = app.project.settings.clone();
    app.project.settings.reset_image_adjustments();
    app.snapshot_settings_discrete(&before);
    app.invalidate();
    assert!(app.project.settings.legacy_effects().is_empty());
    assert_eq!(app.project.settings.background, None);
    assert_eq!(app.history.undo.len(), 1);
    app.undo();
    assert_eq!(app.project.settings, before);
    app.redo();
    assert!(app.project.settings.legacy_effects().is_empty());
}

#[test]
fn an_analysis_exception_requires_a_valid_explicit_confirmation_and_keeps_units() {
    fn frame(
        ctx: &egui::Context,
        app: &mut App,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1120., 740.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.review_region_editor(ui));
            },
        )
        .shapes
    }
    let ctx = egui::Context::default();
    let (mut app, _, _) = app(&ctx);
    let mut page = Page::new(0, "Exception".into(), Source::Image("unused.png".into()));
    let value = Region {
        uid: new_region_id(),
        kind: Kind::Value,
        text: String::new(),
        rect: BoxN {
            x: 0.1,
            y: 0.2,
            w: 0.05,
            h: 0.04,
        },
        manual: true,
        remove: false,
        numeric_only: false,
        number_bbox: None,
        confidence: None,
        independently_confirmed: false,
        removal_requested: true,
        review_choice: Some(ReviewChoice::Pending),
    };
    let mut unit = value.clone();
    unit.uid = new_region_id();
    unit.kind = Kind::Unit;
    unit.text = "bar".into();
    unit.rect.x = 0.17;
    unit.choose(ReviewChoice::Keep);
    page.regions = vec![value, unit];
    app.project.pages = vec![page];
    app.selection.focus = Some(0);
    app.review.selected_region = Some(0);
    app.open_region_draft(0, 0);
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    assert_eq!(
        app.project.pages[0].regions[0].review_choice,
        Some(ReviewChoice::Pending)
    );
    assert!(app.history.undo.is_empty());
    app.review.workspace.draft.as_mut().unwrap().value.text = "12.5".into();
    app.draft_changed();
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = frame(&ctx, &mut app, vec![]);
    }
    let position = ux_text_centers(&shapes, "Remover da imagem")[0];
    frame(&ctx, &mut app, ux_pointer_events(position, true));
    frame(&ctx, &mut app, ux_pointer_events(position, false));
    assert_eq!(
        app.project.pages[0].regions[0].review_choice,
        Some(ReviewChoice::Remove)
    );
    assert!(app.project.pages[0].regions[0].numeric_only);
    assert_eq!(
        app.project.pages[0].regions[1].review_choice,
        Some(ReviewChoice::Keep)
    );
    assert_eq!(app.history.undo.len(), 1);
    app.undo();
    assert_eq!(
        app.project.pages[0].regions[0].review_choice,
        Some(ReviewChoice::Pending)
    );
    assert!(!app.project.pages[0].regions[1].remove);
}

#[test]
fn ocr_progress_shows_completed_work_without_a_circle_or_spinner() {
    fn circular(shape: &egui::Shape) -> bool {
        match shape {
            egui::Shape::Circle(_) => true,
            egui::Shape::Vec(shapes) => shapes.iter().any(circular),
            _ => false,
        }
    }
    crate::localization::set_language(Language::Portuguese);
    let ctx = egui::Context::default();
    for completed in [0, 3, 8] {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 160.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui_kit::ocr_activity(
                        ui,
                        "Screen",
                        0,
                        1,
                        crate::ocr::progress::Progress {
                            batch: 1,
                            stage: "Blocos de texto",
                            completed,
                            total: 8,
                        },
                    )
                });
            },
        );
        assert!(output.shapes.iter().all(|s| !circular(&s.shape)));
        let stage = format!("Blocos de texto · {completed} / 8");
        assert_eq!(ux_text_centers(&output.shapes, &stage).len(), 1);
        assert_eq!(
            ux_text_centers(&output.shapes, "0 de 1 tela pronta").len(),
            1
        );
        let fill = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == crate::preferences::palette().danger => Some(r),
                _ => None,
            })
            .expect("OCR progress fill");
        assert_eq!(fill.rect.width(), 460. * completed as f32 / 8.);
        assert_eq!(fill.corner_radius, egui::CornerRadius::ZERO);
        for s in &output.shapes {
            if let egui::Shape::Text(label) = &s.shape {
                assert!(label.visual_bounding_rect().bottom() <= fill.rect.top());
            }
        }
    }
}

#[test]
fn workflow_chrome_leaves_room_for_content_and_the_export_action() {
    for language in [Language::Portuguese, Language::English] {
        for theme in [
            crate::preferences::Theme::Light,
            crate::preferences::Theme::Dark,
        ] {
            for size in [Vec2::new(1120., 740.), Vec2::new(3440., 1440.)] {
                for step in 0..4 {
                    let ctx = egui::Context::default();
                    let (mut app, _, _) = app(&ctx);
                    app.shell.preferences.language = language;
                    app.shell.preferences.theme = theme;
                    app.shell.preferences.apply(&ctx);
                    app.flow.step = step;
                    let mut bounds = Rect::NOTHING;
                    let mut output = None;
                    for _ in 0..3 {
                        output = Some(ctx.run(
                            egui::RawInput {
                                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                                ..Default::default()
                            },
                            |ctx| {
                                app.top(ctx);
                                app.footer(ctx);
                                bounds = ctx.available_rect();
                                egui::CentralPanel::default().show(ctx, |ui| {
                                    ui.label("Workflow content remains visible");
                                    if step == 3 {
                                        app.export_page(ui);
                                    }
                                });
                            },
                        ));
                    }
                    assert!(
                        bounds.height() > size.y * 0.55 && bounds.top() < 240.,
                        "{language:?}/{theme:?}/step{step}/{size:?}: chrome consumed {bounds:?}"
                    );
                    let shapes = output.unwrap().shapes;
                    let help = if language == Language::English {
                        "Help"
                    } else {
                        "Ajuda"
                    };
                    assert_eq!(ux_text_centers(&shapes, help).len(), 1);
                    let markers = ux_text_centers(&shapes, "Workflow content remains visible");
                    assert_eq!(markers.len(), 1);
                    assert!(bounds.contains(markers[0]));
                    if step == 3 {
                        let actions = ux_text_centers(&shapes, &tr("Exportar ZIP"));
                        assert_eq!(actions.len(), 1);
                        assert!(Rect::from_min_size(Pos2::ZERO, size).contains(actions[0]));
                    }
                }
            }
        }
    }
    crate::localization::set_language(Language::Portuguese);
}

#[test]
fn export_summary_centers_content_stacks_on_narrow_windows_and_has_one_zip_action() {
    crate::localization::set_language(Language::Portuguese);
    for size in [
        Vec2::new(460., 740.),
        Vec2::new(960., 740.),
        Vec2::new(1920., 1080.),
        Vec2::new(3440., 1440.),
    ] {
        let ctx = egui::Context::default();
        let (mut app, _, _) = app(&ctx);
        let src = source(&format!("export-layout-{}", new_region_id()));
        app.shell.demo_temp_paths.push(src.path().to_path_buf());
        let mut page = Page::new(0, "Selected screen".into(), src);
        page.selected = true;
        app.project.pages = vec![page];
        app.flow.step = 3;
        let mut shapes = Vec::new();
        for _ in 0..3 {
            shapes = ctx
                .run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        app.footer(ctx);
                        egui::CentralPanel::default().show(ctx, |ui| {
                            app.export_page(ui);
                        });
                    },
                )
                .shapes;
        }
        assert_eq!(
            ux_text_centers(&shapes, "Exportar ZIP").len(),
            1,
            "{size:?}"
        );
        let png = ux_text_centers(&shapes, "PNG")[0];
        let jpg = ux_text_centers(&shapes, "JPG")[0];
        let xlsx = ux_text_centers(&shapes, "XLSX")[0];
        if size.x < 780. {
            assert!(png.y < jpg.y && jpg.y < xlsx.y);
        } else {
            assert!((png.y - jpg.y).abs() < 1. && (jpg.y - xlsx.y).abs() < 1.);
        }
        if size.x > 1200. {
            assert!(
                png.x > (size.x - 1120.) * 0.4,
                "Content must not stretch across an ultrawide window"
            );
        }
    }
}

#[test]
fn undo_and_redo_recover_the_saved_project_after_an_intermediate_save() {
    let (mut a, _, _work) = app(&egui::Context::default());
    let src = source("undo-saved");
    a.project.pages = vec![Page::new(0, "original".into(), src.clone())];
    a.snapshot();
    a.project.pages[0].label = "saved".into();
    a.mark_saved();
    a.snapshot();
    a.project.pages[0].label = "changed".into();
    a.undo();
    assert_eq!(a.project.pages[0].label, "saved");
    assert!(!a.project.dirty);
    a.undo();
    assert!(a.project.dirty);
    a.redo();
    assert!(!a.project.dirty);
    a.redo();
    assert!(a.project.dirty);
    std::fs::remove_file(src.path()).unwrap();
}

#[test]
fn replaced_source_rejects_old_zoom_and_visible_thumbnail_even_with_same_page_id() {
    let ctx = egui::Context::default();
    let (mut a, out, work) = app(&ctx);
    let src = source("stale-thumb");
    a.project
        .pages
        .push(Page::new(0, "revision".into(), src.clone()));
    let revision = worker::image_revision(&src);
    a.begin_paint_checks();
    assert_eq!(a.paint_image_revision(0), revision);
    a.thumbnails.visible.push(0);
    a.thumbnails.zoom = Some(0);
    a.thumbnails.zoom_loading = Some(0);
    std::fs::write(src.path(), b"different length").unwrap();
    let image = image::DynamicImage::new_rgb8(10, 10);
    out.send((
        a.worker.project_generation,
        Message::Thumbnail(
            0,
            src.clone(),
            revision.clone(),
            Ok(worker::color_image(&image)),
        ),
    ))
    .unwrap();
    out.send((
        a.worker.project_generation,
        Message::ZoomLoaded(0, src.clone(), revision, Ok(worker::color_image(&image))),
    ))
    .unwrap();
    a.receive(&ctx);
    assert_eq!(a.paint_image_revision(0), worker::image_revision(&src));
    assert!(a.thumbnails.images.is_empty() && a.thumbnails.zoom_texture.is_none());
    assert!(work
        .try_iter()
        .any(|(_, t)| matches!(t, Task::LoadZoom(0, _))));
    std::fs::remove_file(src.path()).unwrap();
}

#[test]
fn explorer_needs_absolute_root_and_existing_directory() {
    let dir = std::env::temp_dir();
    assert!(explorer_command("relative".as_ref(), &dir).is_none());
    let missing = crate::preferences::unique_temp_path(&dir.join("test-dir"));
    assert!(explorer_command(&dir, &missing).is_none());
    let command = explorer_command(&dir, &dir).unwrap();
    assert_eq!(command.get_program(), dir.join("explorer.exe"));
    assert_eq!(command.get_args().count(), 1);
}

#[test]
fn repeated_worker_disconnect_stops_automatic_retries_and_drop_cancels() {
    let ctx = egui::Context::default();
    let (mut a, _, _) = app(&ctx);
    let token = a.worker.cancel.clone();
    a.recover_worker(&ctx);
    assert!(a.preview.due.is_some());
    a.recover_worker(&ctx);
    assert!(a.preview.due.is_none() && a.preparation_paused());
    assert!(!a.worker.busy && !a.preview.inflight);
    drop(a);
    assert!(token.load(Ordering::Relaxed));
}

#[test]
fn stale_review_focus_cannot_index_a_removed_page() {
    let (mut a, _, _) = app(&egui::Context::default());
    a.selection.focus = Some(7);
    assert!(a.element_states().is_empty());
    assert!(!a.split_draft());
}

#[test]
fn demo_uses_private_temp_files_and_does_not_replace_an_existing_path() {
    let (mut a, _, _) = app(&egui::Context::default());
    a.load_demo();
    a.load_demo();
    assert_eq!(a.shell.demo_temp_paths.len(), 2);
    assert_ne!(a.shell.demo_temp_paths[0], a.shell.demo_temp_paths[1]);
    let paths = a.shell.demo_temp_paths.clone();
    drop(a);
    assert!(paths.iter().all(|p| !p.exists()));
}

#[test]
fn review_intent_cannot_follow_selection_or_a_late_validation_to_another_step() {
    let ctx = egui::Context::default();
    let (mut a, _out, work) = app(&ctx);
    // A request without a selection must return to step one immediately.
    a.flow.step = 2;
    a.validate_preparation();
    assert!(!a.validation_waiting());
    assert_eq!(a.flow.step, 0);
    let src = source("review-pending");
    a.shell.demo_temp_paths.push(src.path().to_path_buf());
    let mut p = Page::new(0, "pending".into(), src);
    p.selected = true;
    p.confirm_crop();
    a.project.pages = vec![p];
    a.selection.focus = Some(0);
    a.bump_content();
    a.flow.step = 2;
    a.validate_preparation();
    assert!(a.validation_waiting());
    a.go(0);
    assert!(!a.validation_waiting());
    a.flow.validation_request = Some(a.project.content_rev);
    a.review.workspace.validation_job = a.flow.validation_request;
    a.worker.busy = true;
    a.receive_validation(a.project.content_rev, Err("stale".into()));
    assert!(!a.worker.busy && !a.validation_waiting() && a.feedback.errors.is_empty());
    assert_eq!(a.flow.step, 0);
    a.flow.step = 2;
    a.validate_preparation();
    assert!(a.validation_waiting());
    a.flow.step = 0;
    a.bump_content();
    assert!(!a.validation_waiting());
    assert!(work
        .try_iter()
        .all(|(_, t)| !matches!(t, Task::ValidateReview(..))));
}

#[test]
fn crop_suggestion_is_primary_and_only_targets_the_focused_screen() {
    for (language, suggest, batch, copy) in [
        (
            Language::Portuguese,
            "Sugerir recorte",
            "Detectar molduras do lote",
            "Copiar recorte para selecionadas",
        ),
        (
            Language::English,
            "Suggest crop",
            "Detect display borders in batch",
            "Copy crop to selected screens",
        ),
    ] {
        let ctx = egui::Context::default();
        let (mut a, _out, work) = app(&ctx);
        crate::localization::set_language(language);
        a.project.pages = (0..2)
            .map(|id| {
                let mut p = Page::new(
                    id,
                    "drawing".into(),
                    Source::Pdf {
                        path: "drawing.pdf".into(),
                        page: id as _,
                    },
                );
                p.selected = true;
                p
            })
            .collect();
        a.flow.step = 1;
        a.selection.focus = Some(1);
        a.project.pages[1].crop.w = 0.8;
        let frame = |a: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(304., 900.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| a.crop_controls(ui));
                },
            )
            .shapes
        };
        let click = |a: &mut App, p: Pos2| {
            frame(a, vec![egui::Event::PointerMoved(p)]);
            frame(a, ux_pointer_events(p, true));
            frame(a, ux_pointer_events(p, false));
        };
        for _ in 0..3 {
            frame(&mut a, vec![]);
        }
        let layout = frame(&mut a, vec![]);
        let primary = ux_text_centers(&layout, suggest);
        let secondary = ux_text_centers(&layout, batch);
        assert_eq!(primary.len(), 1, "{suggest}");
        assert_eq!(secondary.len(), 1, "{batch}");
        assert_eq!(ux_text_centers(&layout, copy).len(), 1, "{copy}");
        assert!(primary[0].y < secondary[0].y);
        assert!(work.try_recv().is_err());
        click(&mut a, primary[0]);
        assert!(
            matches!(work.try_recv(),Ok((_,Task::SuggestFigure(1,src,rect)))
           if src == a.project.pages[1].source && rect == a.project.pages[1].crop)
        );
        click(&mut a, secondary[0]);
        assert!(
            work.try_recv().is_err(),
            "No concurrent batch while suggesting"
        );
        a.worker.busy = false;
        click(&mut a, secondary[0]);
        assert!(matches!(work.try_recv(),Ok((_,Task::AutoCrop(pages))) if pages.len()==2));
        a.worker.busy = false;
        a.project.pages[0].selected = false;
        let single = frame(&mut a, vec![]);
        assert_eq!(ux_text_centers(&single, suggest).len(), 1);
        assert!(ux_text_centers(&single, batch).is_empty());
        assert!(ux_text_centers(&single, copy).is_empty());
        assert_eq!(ux_text_centers(&single, &tr("Detectar moldura")).len(), 1);
        a.project.pages[1].source = Source::Image("drawing.png".into());
        let image = frame(&mut a, vec![]);
        assert!(ux_text_centers(&image, &tr("Detectar moldura")).is_empty());
        click(&mut a, ux_text_centers(&image, suggest)[0]);
        assert!(matches!(
            work.try_recv(),
            Ok((_, Task::SuggestFigure(1, Source::Image(_), _)))
        ));
    }
    crate::localization::set_language(Language::Portuguese);
}

#[test]
fn crop_suggestion_keeps_existing_crop_on_ambiguity_and_ignores_late_replies() {
    let ctx = egui::Context::default();
    let (mut a, out, _work) = app(&ctx);
    let src = source("suggestion-guard");
    a.project.pages = vec![Page::new(0, "sample".into(), src.clone())];
    a.project.pages[0].selected = true;
    a.flow.step = 1;
    a.selection.focus = Some(0);
    let old = BoxN {
        w: 0.9,
        ..Default::default()
    };
    let suggested = BoxN {
        w: 0.65,
        ..Default::default()
    };
    a.project.pages[0].set_crop(old);
    let reply = |a: &mut App, previous, rect| {
        out.send((
            a.worker.project_generation,
            Message::FigureSuggested(0, src.clone(), previous, Ok((src.version().unwrap(), rect))),
        ))
        .unwrap();
        a.receive(&ctx);
    };
    reply(&mut a, old, None);
    reply(&mut a, BoxN::default(), Some(suggested));
    assert_eq!(a.project.pages[0].crop, old);
    assert!(a.history.undo.is_empty());
    reply(&mut a, old, Some(suggested));
    assert_eq!(a.project.pages[0].crop, suggested);
    assert_eq!(a.flow.step, 1);
    assert!(!a.project.pages[0].crop_confirmed());
    assert_eq!(a.history.undo.len(), 1);
    a.undo();
    assert_eq!(a.project.pages[0].crop, old);
}

#[test]
fn crop_resize_is_rolled_back_before_page_or_step_changes() {
    let (mut a, _out, _work) = app(&egui::Context::default());
    a.project.pages = (0..2)
        .map(|i| Page::new(i, "sample".into(), Source::Image("sample.bmp".into())))
        .collect();
    a.flow.step = 1;
    a.selection.focus = Some(0);
    let before = a.project.pages[0].crop;
    a.crop.resize = Some((CropHandle::N, before));
    a.project.pages[0].crop.w = 0.5;
    a.set_focus(1);
    assert_eq!(a.project.pages[0].crop, before);
    a.crop.resize = Some((CropHandle::E, before));
    a.project.pages[1].crop.w = 0.4;
    a.go(0);
    assert_eq!(a.project.pages[1].crop, before);
    assert!(a.crop.resize.is_none() && a.history.undo.is_empty());
}

#[test]
fn autocrop_snapshots_first_real_change_once_and_rescans_offscreen_pages() {
    let ctx = egui::Context::default();
    let (mut a, out, _work) = app(&ctx);
    a.project.pages = (0..2)
        .map(|i| Page::new(i, "screen".into(), source("batch-merge")))
        .collect();
    a.shell
        .demo_temp_paths
        .push(a.project.pages[0].source.path().clone());
    a.flow.step = 1;
    a.selection.focus = Some(0);
    a.project.pages[1].crop.w = 0.9;
    a.dispatch(Task::AutoCrop(a.project.pages.clone()));
    let send = |a: &mut App, page: Page| {
        out.send((
            a.worker.project_generation,
            Message::Updated(
                page.id,
                page.source.clone(),
                a.project.pages[page.id].crop,
                Ok((page.source.version().unwrap(), Some(page.crop))),
            ),
        ))
        .unwrap();
        a.receive(&ctx);
    };
    let original = a.project.pages[1].clone();
    a.project.pages[1].analyzed = true;
    a.project.pages[1].warnings.push("OCR".into());
    send(&mut a, original.clone());
    assert!(a.project.pages[1].analyzed);
    assert_eq!(a.project.pages[1].warnings, ["OCR"]);
    assert!(a.history.undo.is_empty());
    let mut changed = original.clone();
    changed.crop.w = 0.75;
    a.flow.preparation.dirty = false;
    send(&mut a, changed);
    assert_eq!(a.project.pages[1].warnings, ["OCR"]);
    assert!(!a.project.pages[1].analyzed);
    assert!(a.project.dirty);
    assert_eq!(a.history.undo.len(), 1);
    send(&mut a, original);
    assert_eq!(a.history.undo.len(), 1);
}

#[test]
fn dirty_cross_page_navigation_preserves_the_requested_region_uid() {
    let (mut a, _out, _work) = app(&egui::Context::default());
    a.flow.step = 2;
    a.selection.focus = Some(0);
    a.project.pages.push(Page::new(
        0,
        "one".into(),
        Source::Image("sample.bmp".into()),
    ));
    let mut page = Page::new(1, "two".into(), Source::Image("sample.bmp".into()));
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
        uid: crate::model::new_region_id(),
        removal_requested: false,
        review_choice: None,
    });

    let uid = page.regions[0].uid;
    a.project.pages.push(page);
    a.open_adjustment();
    let d = a.review.workspace.adjustment.as_mut().unwrap();
    d.value.png_only = !d.value.png_only;
    a.focus_region(1, 0);
    assert_eq!(a.selection.focus, Some(0));
    assert!(
        matches!(a.review.workspace.pending,Some(app_review_workspace::Action::Region(1,id)) if id==uid)
    );
}

#[test]
fn paint_checks_reuse_metadata_but_navigation_rechecks_the_file() {
    let ctx = egui::Context::default();
    let (mut a, _, _) = app(&ctx);
    let src = source("passive-revision");
    // This scenario proves reuse of stable metadata, not recent-write policy.
    // Let the OS change stamp pass the same 3s settling window as source hashes.
    std::thread::sleep(Duration::from_millis(3100));
    let mut page = Page::new(0, "Display".into(), src.clone());
    page.selected = true;
    assert!(page.confirm_crop());
    a.project.pages.push(page);
    a.flow.step = 1;
    a.flow.reached = 2;
    a.begin_paint_checks();
    let key = a.workflow_key().unwrap();
    let preview = a.rule_preview_key(&a.project.settings);
    assert!(a.paint_rule_preview_matches(&a.project.settings, &preview));
    let image = a.paint_image_revision(0);
    assert_eq!(a.confirmed_count(), 1);
    assert_eq!(a.workflow_limit(), 2);
    std::fs::remove_file(src.path()).unwrap();
    assert_eq!(a.workflow_key(), Some(key));
    assert!(a.paint_rule_preview_matches(&a.project.settings, &preview));
    assert_ne!(a.rule_preview_key(&a.project.settings), preview);
    assert_eq!(a.paint_image_revision(0), image);
    assert_eq!(a.confirmed_count(), 1);
    assert_eq!(a.checked_workflow_limit(), 1);
    a.go(2);
    assert_eq!(a.flow.step, 1);
    assert_eq!(a.confirmed_count(), 0);
    assert_eq!(a.workflow_key(), None);
    assert_ne!(a.paint_image_revision(0), image);
}

#[test]
fn crop_shortcuts_never_commit_a_resize_in_progress() {
    let (mut a, _out, _work) = app(&egui::Context::default());
    let src = source("shortcut-resize");
    let mut p = Page::new(0, "Display".into(), src.clone());
    p.selected = true;
    let original = p.crop;
    a.project.pages.push(p);
    a.selection.focus = Some(0);
    a.flow.step = 1;
    a.flow.reached = 1;
    let resize = |a: &mut App| {
        a.crop.resize = Some((CropHandle::E, original));
        a.project.pages[0].crop.w = 0.5;
    };
    let saved = session("shortcut-resize");
    a.project.session_path = Some(saved.clone());
    resize(&mut a);
    a.save();
    assert_eq!(
        crate::session::load_validated_session(&saved)
            .unwrap()
            .pages[0]
            .crop,
        original
    );
    a.snapshot();
    resize(&mut a);
    a.undo();
    a.redo();
    assert_eq!(a.project.pages[0].crop, original);
    resize(&mut a);
    a.advance_workflow();
    assert_eq!(a.project.pages[0].crop, original);
    assert!(a.project.pages[0].crop_confirmed());
    assert_eq!(a.flow.step, 2);
    std::fs::remove_file(src.path()).unwrap();
    std::fs::remove_file(saved).unwrap();
}

#[test]
fn uncertain_or_stale_batch_response_preserves_confirmed_crop_and_never_reports_success() {
    let ctx = egui::Context::default();
    let (mut a, out, _work) = app(&ctx);
    let src = source("batch-failure");
    a.shell.demo_temp_paths.push(src.path().clone());
    let mut page = Page::new(0, "screen".into(), src.clone());
    page.crop.w = 0.7;
    page.angle = 1.6;
    page.manual_angle = true;
    page.analyzed = true;
    assert!(page.confirm_crop());
    let old = page.crop;
    let rev = src.version().unwrap();
    a.project.pages = vec![page];
    a.flow.step = 1;
    for result in [
        Ok((rev, None)),
        Err("error".into()),
        Ok((rev, Some(BoxN { w: 0.6, ..old }))),
    ] {
        if matches!(result, Ok((_, Some(_)))) {
            std::fs::write(src.path(), b"changed source").unwrap();
        }
        let inconclusive = matches!(result, Ok((_, None)));
        a.dispatch(Task::AutoCrop(a.project.pages.clone()));
        out.send((
            a.worker.project_generation,
            Message::Updated(0, src.clone(), old, result),
        ))
        .unwrap();
        out.send((a.worker.project_generation, Message::Finished))
            .unwrap();
        a.receive(&ctx);
        let p = &a.project.pages[0];
        assert_eq!(p.crop, old);
        assert_eq!(p.angle, 1.6);
        assert!(p.crop_approval.is_some() && p.analyzed);
        assert_eq!(a.feedback.notice_kind, NoticeKind::Warning);
        assert!(a.feedback.notice.contains("screen"));
        let problem = if inconclusive {
            "Sem sugestão"
        } else {
            "Falhas"
        };
        assert!(a.feedback.notice.contains(&format!("{} 1", tr(problem))));
        if !inconclusive {
            assert!(a.feedback.errors.contains(&a.feedback.notice));
        }
        assert!(a.history.undo.is_empty());
    }
}
