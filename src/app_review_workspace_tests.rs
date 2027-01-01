//! Functional regressions for HMS-UX-AUD-003 Rev02 (T01–T32).
use super::*;
#[path = "app_review_audit_tests.rs"]
mod audit_412;
#[path = "app_review_workflow_tests.rs"]
mod workflow_regression;
use app_review_workspace::{Action, Pane};
use std::sync::atomic::AtomicUsize;
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn rect() -> BoxN {
    BoxN {
        x: 0.2,
        y: 0.4,
        w: 0.3,
        h: 0.06,
    }
}
fn region(kind: Kind, text: &str) -> Region {
    Region {
        uid: new_region_id(),
        kind,
        text: text.into(),
        rect: rect(),
        manual: false,
        remove: false,
        numeric_only: false,
        number_bbox: None,
        confidence: Some(0.99),
        independently_confirmed: false,
        removal_requested: false,
        review_choice: None,
    }
}
fn qa() -> crate::experion_theme::QaGateReport {
    crate::experion_theme::run_qa_gate(
        &image::RgbImage::from_pixel(1, 1, image::Rgb([192; 3])),
        (1, 1),
        0,
    )
}
type AppFixture = (
    egui::Context,
    App,
    std::sync::mpsc::Receiver<(u64, Task)>,
    std::sync::mpsc::Sender<(u64, Message)>,
);
fn fixture(n: usize) -> AppFixture {
    let ctx = egui::Context::default();
    let (mut app, out, work) = regression::app(&ctx);
    let src = regression::source(&format!(
        "ux-rev02-{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    app.shell.demo_temp_paths.push(src.path().to_path_buf());
    app.project.pages = (0..n)
        .map(|i| {
            let mut p = Page::new(i, format!("Screen {}", i + 1), src.clone());
            p.selected = true;
            p.analyzed = true;
            p.analysis_recognition = Some(crate::ocr::recognition_identity());
            p.analysis_source_version = src.version().ok();
            p.analysis_crop = Some(p.crop);
            p.confirm_crop();
            p
        })
        .collect();
    app.selection.focus = Some(0);
    app.flow.step = 2;
    app.flow.reached = 2;
    app.flow.preparation.dirty = false;
    for i in 0..n {
        app.fixture_prepared(i, qa());
    }
    (ctx, app, work, out)
}
fn existing_draft(app: &mut App, page: usize, kind: Kind, text: &str) {
    let index = app.project.pages[page].regions.len();
    app.project.pages[page].regions.push(region(kind, text));
    app.open_region_draft(page, index);
}

#[test]
fn direct_and_deferred_review_panes_expand_and_drop_irrelevant_previews() {
    let (ctx, mut app, _work, _out) = fixture(1);
    for deferred in [false, true] {
        for pane in [Pane::Tags, Pane::Queue] {
            app.review.workspace.collapsed = true;
            if deferred {
                app.perform_review_action(Action::Pane(Pane::Rules), &ctx);
            } else {
                app.open_review_pane(Pane::Rules);
            }
            assert!(app.review.workspace.pane == Pane::Rules);
            assert!(!app.review.workspace.collapsed && app.review.workspace.adjustment.is_some());
            app.review.workspace.rule_preview = Some(("preview".into(), vec![]));
            app.review.workspace.collapsed = true;
            if deferred {
                app.perform_review_action(Action::Pane(pane), &ctx);
            } else {
                app.open_review_pane(pane);
            }
            assert!(app.review.workspace.pane == pane);
            assert!(!app.review.workspace.collapsed);
            assert!(
                app.review.workspace.adjustment.is_none()
                    && app.review.workspace.rule_preview.is_none()
            );
        }
    }
    app.open_review_pane(Pane::Adjustments);
    app.review.workspace.rule_preview = Some(("preview".into(), vec![]));
    app.review.workspace.collapsed = true;
    existing_draft(&mut app, 0, Kind::Value, "12");
    assert!(app.review.workspace.pane == Pane::Queue && !app.review.workspace.collapsed);
    assert!(
        app.review.workspace.adjustment.is_none() && app.review.workspace.rule_preview.is_none()
    );
}

#[test]
fn applying_a_broken_manual_association_keeps_the_pixel_decision_and_valid_slot() {
    use crate::review::{ReadoutLink, ReadoutRole};
    for missing_tag in [true, false] {
        let (_, mut app, _work, _out) = fixture(1);
        let mut value = region(Kind::Value, "12");
        value.manual = true;
        value.review_choice = Some(ReviewChoice::Keep);
        let tag = region(Kind::Tag, "PT-101");
        let unit = region(Kind::Unit, "bar");
        let old = ReadoutLink {
            role: ReadoutRole::Pv,
            value: value.rect,
            value_uid: Some(value.uid),
            tag: Some(tag.rect),
            unit: Some(unit.rect),
            tag_uid: Some(if missing_tag {
                new_region_id()
            } else {
                tag.uid
            }),
            unit_uid: Some(if missing_tag {
                unit.uid
            } else {
                new_region_id()
            }),
        };
        let resolved = (
            (!missing_tag).then_some(tag.uid),
            missing_tag.then_some(unit.uid),
        );
        app.project.pages[0].regions = vec![value.clone(), tag, unit];
        app.project.pages[0].readout_links.push(old.clone());
        app.open_region_draft(0, 0);
        let draft = app.review.workspace.draft.as_ref().unwrap();
        assert_eq!(draft.initial_link, Some((old.tag_uid, old.unit_uid)));
        assert_eq!((draft.tag, draft.unit), resolved);
        assert_eq!(draft.action_label(), "Aplicar vínculo");
        assert_eq!(app.project.pages[0].readout_links[0], old);
        assert!(app.apply_region_draft());
        assert_eq!(app.project.pages[0].regions[0], value);
        assert!(crate::review::unresolved_links(&app.project.pages[0]).is_empty());
        assert_eq!(app.project.pages[0].readout_links.len(), 1);
        let saved = &app.project.pages[0].readout_links[0];
        assert_eq!((saved.tag_uid, saved.unit_uid), resolved);
        assert_eq!(saved.role, ReadoutRole::Pv);
        assert_eq!(
            (saved.tag.is_none(), saved.unit.is_none()),
            (missing_tag, !missing_tag)
        );
        app.open_region_draft(0, 0);
        assert!(!app.review_draft_dirty());
    }
}

#[test]
fn optional_inventory_tools_preserve_the_review_draft_guard() {
    crate::localization::set_language(Language::Portuguese);
    let (ctx, mut app, _work, _out) = fixture(2);
    existing_draft(&mut app, 0, Kind::Value, "12.3");
    let mut repeated = region(Kind::Value, "12.3");
    repeated.uid = app.project.pages[0].regions[0].uid;
    app.project.pages[1].regions.push(repeated);
    let before: Vec<_> = app
        .project
        .pages
        .iter()
        .map(|p| p.regions.clone())
        .collect();
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = frame(&ctx, &mut app, vec![]);
    }
    assert!(regression::ux_text_centers(&shapes, "Função da leitura").is_empty());
    assert!(regression::ux_text_centers(&shapes, "Separar valor e unidade").is_empty());
    assert!(regression::ux_text_centers(&shapes, "Reconhecer texto nesta região").is_empty());
    let header = regression::ux_text_centers(&shapes, "Vínculos do inventário · opcional");
    assert_eq!(header.len(), 1);
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut app,
            regression::ux_pointer_events(header[0], pressed),
        );
    }
    for _ in 0..24 {
        shapes = frame(&ctx, &mut app, vec![]);
    }
    assert!(
        !app.review_draft_dirty(),
        "Opening optional tools must not edit data"
    );
    assert_eq!(regression::ux_text_centers(&shapes, "PV").len(), 1);
    app.close_review_editor();
    app.set_focus(1);
    app.open_region_draft(1, 0);
    for _ in 0..3 {
        shapes = frame(&ctx, &mut app, vec![]);
    }
    assert!(
        regression::ux_text_centers(&shapes, "PV").is_empty(),
        "An equal UID on another page must not inherit an open section"
    );
    let header = regression::ux_text_centers(&shapes, "Vínculos do inventário · opcional");
    assert_eq!(header.len(), 1);
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut app,
            regression::ux_pointer_events(header[0], pressed),
        );
    }
    for _ in 0..24 {
        shapes = frame(&ctx, &mut app, vec![]);
    }
    let pv = regression::ux_text_centers(&shapes, "PV");
    assert_eq!(pv.len(), 1, "Inventory associations remain reachable");
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut app,
            regression::ux_pointer_events(pv[0], pressed),
        );
    }
    assert!(app.review_draft_dirty());
    assert!(app.guard_review(Action::Advance));
    assert_eq!(app.flow.step, 2);
    assert_eq!(
        app.project
            .pages
            .iter()
            .map(|p| p.regions.clone())
            .collect::<Vec<_>>(),
        before,
        "A draft is not an implicit commit"
    );
    app.discard_review_drafts();
    assert_eq!(
        app.project
            .pages
            .iter()
            .map(|p| p.regions.clone())
            .collect::<Vec<_>>(),
        before
    );
}
fn frame(
    ctx: &egui::Context,
    app: &mut App,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(380., 740.))),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.review_controls(ui));
        },
    )
    .shapes
}

#[test]
fn failed_export_precedes_package_cards_and_does_not_claim_success() {
    let (ctx, mut app, _work, _out) = fixture(3);
    crate::localization::set_language(Language::Portuguese);
    app.flow.step = 3;
    app.flow.reached = 3;
    app.export.last_error = Some("Teste de falha".into());
    let draw = |app: &mut App| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(850., 480.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.export_page(ui));
            },
        )
        .shapes
    };
    let shapes = draw(&mut app);
    let title = regression::ux_text_centers(
        &shapes,
        "Falha ao exportar. Confira o erro e tente novamente.",
    );
    assert_eq!(title.len(), 1);
    assert!(title[0].y < 240.);
    assert!(regression::ux_text_centers(&shapes, "Pacote pronto para exportação").is_empty());
    assert!(app.workflow_instruction().starts_with("Falha ao exportar"));
    assert!(!regression::ux_text_centers(&draw(&mut app), "Teste de falha").is_empty());
}

#[test]
fn audit4111_confirmed_damage_precedes_advisories_and_cache_is_local() {
    let (_ctx, mut app, _work, _out) = fixture(2);
    let mut warning = qa();
    warning.passed = false;
    warning.reasons.push("Aviso".into());
    app.fixture_prepared(0, warning);
    let mut damaged = qa();
    damaged.passed = false;
    damaged.damaged_static_edge_pixels = 1;
    damaged
        .pixel_findings
        .push(crate::experion_theme::PixelFinding {
            component: None,
            reason: "pixels de contorno estático alterados".into(),
            rect: app.project.pages[1].crop,
            pixels: 1,
        });
    damaged
        .reasons
        .push("pixels de contorno estático alterados: 1".into());
    app.fixture_prepared(1, damaged);
    let problems = app.batch_problems();
    assert_eq!(problems.len(), 2);
    assert_eq!(app.removal_blocker().unwrap().page, 1);
    assert!(app.removal_blocker().unwrap().rect.is_some());
    assert_eq!(app.advance_label(), "Revisar bloqueio");
    assert_eq!(app.review_problems(false).len(), 1);
    assert_eq!(app.review_problems(false)[0].message, "Aviso");
    app.advance_workflow();
    assert_eq!(app.selection.focus, Some(1));
    assert_eq!(
        app.review_problems(false)[0].origin,
        app_review_problems::Origin::Integrity
    );
}

#[test]
fn audit4111_shared_source_queue_preserves_order_and_reuses_its_page_index() {
    for n in [1, 50, 500] {
        let (_ctx, mut app, _work, _out) = fixture(n);
        for id in 0..n {
            let mut quality = qa();
            quality.passed = false;
            quality.reasons = (0..5).map(|i| format!("Aviso {i}")).collect();
            app.fixture_prepared(id, quality);
        }
        app.begin_paint_checks();
        let start = std::time::Instant::now();
        let batch = app.batch_problems();
        let cold = start.elapsed();
        assert_eq!(batch.len(), 5 * n);
        let start = std::time::Instant::now();
        for id in [0, n / 2, n - 1] {
            app.selection.focus = Some(id);
            let local = app.review_problems(false);
            assert_eq!(local.len(), 5);
            for (i, p) in local.iter().enumerate() {
                assert_eq!(p.page, id);
                assert_eq!(p.message, format!("Aviso {i}"));
                assert_eq!(batch[id * 5 + i].message, p.message);
            }
        }
        assert!(std::sync::Arc::ptr_eq(&batch, &app.batch_problems()));
        eprintln!(
            "queue {n}: cold {cold:?}, three lookups {:?}",
            start.elapsed()
        );
        app.project.content_rev += 1;
        app.begin_paint_checks();
        assert!(!std::sync::Arc::ptr_eq(&batch, &app.batch_problems()));
    }
}

#[test]
fn reviewed_alarm_action_matches_render_policy_and_never_erases_limits() {
    for (text, expected) in [
        ("ALARM", "remove_status"),
        ("TRIP", "remove_status"),
        ("HH", "preserved"),
        ("MOS", "preserved"),
    ] {
        let (ctx, mut app, _work, _out) = fixture(1);
        existing_draft(&mut app, 0, Kind::Alarm, text);
        let expected_action = if expected == "preserved" {
            "Manter na imagem"
        } else {
            "Remover da imagem"
        };
        let shapes = frame(&ctx, &mut app, vec![]);
        let button = regression::ux_text_centers(&shapes, expected_action);
        assert!(app.apply_region_draft(), "{text}");
        let page = &app.project.pages[0];
        assert_eq!(
            crate::processing::removal_action(&page.regions[0], page, &app.project.settings),
            expected,
            "{text}"
        );
        assert_eq!(button.len(), 1, "{text}");
    }
}

fn proved_alarm(word: &str) -> Region {
    let mut alarm = region(Kind::ActiveAlarm, word);
    alarm.independently_confirmed = true;
    alarm.confidence = None; // A proved slot does not require a text-detector score.
    alarm.remove = true;
    alarm.removal_requested = true;
    alarm
}

#[test]
fn proved_active_alarm_editor_keeps_the_original_glyph_and_proof() {
    for word in ["L", "LL", "H", "HH"] {
        let (ctx, mut app, _work, _out) = fixture(1);
        app.project.pages[0].regions.push(proved_alarm(word));
        let uid = app.project.pages[0].regions[0].uid;
        app.open_region_draft(0, 0);
        let shapes = frame(&ctx, &mut app, vec![]);
        assert_eq!(
            regression::ux_text_centers(&shapes, "Manter na imagem").len(),
            1,
            "{word}"
        );
        assert!(app.apply_region_draft());
        let page = &app.project.pages[0];
        let alarm = &page.regions[0];
        assert_eq!(alarm.uid, uid);
        assert_eq!(alarm.kind, Kind::ActiveAlarm);
        assert!(alarm.manual && alarm.independently_confirmed);
        assert_eq!(alarm.review_choice, Some(ReviewChoice::Keep));
        assert!(crate::safety::preserved_alarm_limit(alarm));
        assert_eq!(
            crate::processing::removal_action(alarm, page, &app.project.settings),
            "preserved"
        );
        let session = page.source.path().with_extension("active-alarm.pivision");
        crate::session::write_session_file(&session, &app.project.pages, &app.project.settings)
            .unwrap();
        let reopened = crate::session::load_validated_session(&session).unwrap();
        assert!(crate::safety::preserved_alarm_limit(
            &reopened.pages[0].regions[0]
        ));
        std::fs::remove_file(session).unwrap();
    }
}

#[test]
fn kept_and_pending_alarm_letters_do_not_offer_removal() {
    for choice in [ReviewChoice::Keep, ReviewChoice::Pending] {
        let (_, mut app, _work, _out) = fixture(1);
        let mut alarm = proved_alarm("LL");
        alarm.choose(choice);
        alarm.apply_operational_policy();
        assert!(crate::safety::preserved_alarm_limit(&alarm));
        app.project.pages[0].regions.push(alarm);
        assert_eq!(
            crate::processing::removal_action(
                &app.project.pages[0].regions[0],
                &app.project.pages[0],
                &app.project.settings
            ),
            "preserved"
        );
        app.open_region_draft(0, 0);
        let draft = app.review.workspace.draft.as_ref().unwrap();
        assert!(!draft.requests_removal());
        assert!(!draft.can_restore_removal());
    }
}

#[test]
fn changed_alarm_text_kind_geometry_or_missing_proof_cannot_authorize_removal() {
    for scenario in 0..7 {
        let (_, mut app, _work, _out) = fixture(1);
        let mut alarm = proved_alarm("L");
        if scenario == 4 {
            alarm.independently_confirmed = false;
            alarm.choose(ReviewChoice::Pending);
        }
        app.project.pages[0].regions.push(alarm);
        if scenario == 5 {
            app.project.pages[0].analyzed = false;
        }
        app.open_region_draft(0, 0);
        let draft = app.review.workspace.draft.as_mut().unwrap();
        match scenario {
            0 => draft.value.text = "H".into(),
            1 => draft.value.kind = Kind::Alarm,
            2 => draft.value.kind = Kind::Unit,
            3 => draft.value.rect.x += 0.01,
            6 => draft.value.kind = Kind::Status,
            _ => {}
        }
        assert!(!draft.requests_removal(), "{scenario}");
        assert!(app.apply_region_draft());
        let page = &app.project.pages[0];
        let alarm = &page.regions[0];
        assert!(!alarm.remove, "{scenario}");
        assert_eq!(
            crate::processing::removal_action(alarm, page, &app.project.settings),
            "preserved",
            "{scenario}"
        );
        assert!(
            !alarm.independently_confirmed,
            "Changed or stale evidence was discarded: {scenario}"
        );
    }
}

#[test]
fn reviewed_alarm_preserves_its_native_glyph_a_limit_liter_and_pipe() {
    let (_, mut app, _work, _out) = fixture(1);
    let mut source = image::RgbImage::from_pixel(256, 128, image::Rgb([192; 3]));
    let glyph = |image: &mut image::RgbImage, x| {
        for j in 32..56 {
            for i in x..x + 14 {
                if i < x + 4 || j >= 52 {
                    image.put_pixel(i, j, image::Rgb([0; 3]));
                }
            }
        }
    };
    for x in [75, 160, 212] {
        glyph(&mut source, x);
    }
    for x in 12..244 {
        source.put_pixel(x, 96, image::Rgb([0; 3]));
    }
    source.save(app.project.pages[0].source.path()).unwrap();
    app.project.pages[0].analysis_source_version = app.project.pages[0].source.version().ok();
    app.project.pages[0].confirm_crop();
    let mut alarm = proved_alarm("L");
    let native = |x| BoxN {
        x: x as f32 / 256.,
        y: 32. / 128.,
        w: 14. / 256.,
        h: 24. / 128.,
    };
    alarm.rect = native(75);
    let mut limit = region(Kind::Alarm, "L");
    limit.rect = native(160);
    let mut liter = region(Kind::Unit, "L");
    liter.rect = native(212);
    let mut pipe = region(Kind::Protect, "");
    pipe.rect = BoxN {
        x: 12. / 256.,
        y: 95. / 128.,
        w: 232. / 256.,
        h: 3. / 128.,
    };
    app.project.pages[0].regions = vec![alarm, limit, liter, pipe];
    app.open_region_draft(0, 0);
    assert!(app.apply_region_draft());
    let settings = Settings {
        remove_colored_borders: false,
        trim_system_chrome: false,
        clean_experion_controls: false,
        contrast: false,
        deskew: false,
        ..app.project.settings.clone()
    };
    let image = image::DynamicImage::ImageRgb8(source.clone());
    // Exercise the production finishing passes and a legacy removal request.
    let (reviewed, _) =
        crate::processing::clean_with_trace(&image, &app.project.pages[0], &settings, |_, _| {});
    assert_eq!(reviewed, source);
    app.project.pages[0].regions[0].choose(ReviewChoice::Remove);
    let (kept, _) =
        crate::processing::clean_with_trace(&image, &app.project.pages[0], &settings, |_, _| {});
    assert_eq!(kept, source);
}

#[test]
fn guided_review_empty_state_has_no_disabled_navigation_or_duplicate_filter() {
    let (ctx, mut app, _, _out) = fixture(1);
    let shapes = frame(&ctx, &mut app, vec![]);
    assert_eq!(
        regression::ux_text_centers(&shapes, "Pendências desta tela").len(),
        1
    );
    for absent in [
        "Anterior",
        "Próxima",
        "Pendência anterior",
        "Próxima pendência",
        "Pendências",
        "Todas as regiões",
    ] {
        assert!(
            regression::ux_text_centers(&shapes, absent).is_empty(),
            "Unexpected {absent}"
        );
    }
    assert_eq!(
        regression::ux_text_centers(&shapes, "Ver elementos detectados").len(),
        1
    );
    assert_eq!(
        app.workflow_instruction(),
        "Confira a imagem normalizada e continue para exportação."
    );
    app.flow.review_validation = Some(worker::ValidatedReview {
        pages: app.selected(),
        issues: vec![],
        configuration: export::review_configuration(&app.selected(), &app.project.settings),
    });
    assert_eq!(app.advance_label(), "Continuar para exportação");
}

#[test]
fn advisory_qa_pending_region_does_not_show_a_clean_header_or_prevent_continuing() {
    let (ctx, mut app, _work, _out) = fixture(1);
    let mut label = region(Kind::Label, "ASUO");
    label.review_choice = Some(ReviewChoice::Pending);
    app.project.pages[0].regions.push(label);
    app.fixture_prepared(0, qa());
    let shapes = frame(&ctx, &mut app, vec![]);
    assert!(
        !regression::ux_text_centers(&shapes, "Verificação de qualidade com avisos").is_empty()
    );
    assert!(regression::ux_text_centers(&shapes, "Sem avisos automáticos nesta tela").is_empty());
    assert_eq!(app.advance_label(), "Continuar com avisos");
}

#[test]
fn advisory_qa_advances_with_visible_warnings_and_preserves_the_session_stamp() {
    let (ctx, mut app, work, _out) = fixture(2);
    let mut report = qa();
    report.passed = false;
    report.reasons = vec!["auditoria de limpeza atingiu o limite de amostragem".into()];
    app.fixture_prepared(0, report);
    let mut r = region(Kind::Label, "ASUO");
    r.review_choice = Some(ReviewChoice::Pending);
    app.project.pages[1].regions.push(r);
    app.fixture_prepared(1, qa());
    assert_eq!(app.review_problems(true).len(), 2);
    app.advance_workflow();
    let (pages, settings, revision, cached) = work
        .try_iter()
        .find_map(|(_, task)| match task {
            Task::ValidateReview(p, s, r, c) => Some((p, s, r, c)),
            _ => None,
        })
        .expect("QA must allow validation of the prepared batch");
    let checked =
        worker::validate_review(pages, &settings, &Default::default(), cached, |_, _, _| {})
            .unwrap();
    assert_eq!(checked.issues.len(), 2);
    app.receive_validation(revision, Ok(checked));
    assert_eq!(app.flow.step, 3);
    assert_eq!(app.checked_workflow_limit(), 3);
    let stamp = app.workflow().approval.unwrap();
    assert_eq!(
        stamp,
        export::review_configuration(&app.selected(), &app.project.settings)
    );
    let shapes = ctx
        .run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1120., 850.))),
                ..Default::default()
            },
            |ctx| {
                app.footer(ctx);
                egui::CentralPanel::default().show(ctx, |ui| app.export_page(ui));
            },
        )
        .shapes;
    assert_eq!(
        regression::ux_text_centers(&shapes, "Exportar ZIP").len(),
        1
    );
    assert!(
        !regression::ux_text_centers(&shapes, "Exportação disponível com avisos de QA").is_empty()
    );
    assert!(!regression::ux_text_centers(
        &shapes,
        "Telas com pendências no lote: 2. Todas serão incluídas no ZIP."
    )
    .is_empty());
    assert!(regression::ux_text_centers(&shapes, "Revisão aprovada para exportação").is_empty());
    assert!(app.begin_export_to("example.zip".into()));
    assert!(work
        .try_iter()
        .any(|(_, t)| matches!(t,Task::Export(p,_,_,ref s) if p.len()==2 && s==&stamp)));
}

#[test]
fn guided_review_navigation_follows_the_heading_and_preserves_the_new_draft() {
    let (ctx, mut app, work, _out) = fixture(1);
    for text in ["12,5 bar", "44,0 bar"] {
        let mut r = region(Kind::Value, text);
        r.review_choice = Some(ReviewChoice::Pending);
        app.project.pages[0].regions.push(r);
    }
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = frame(&ctx, &mut app, vec![]);
    }
    let heading = regression::ux_text_centers(&shapes, "Pendências desta tela")[0];
    let next = regression::ux_text_centers(&shapes, "Próxima")[0];
    assert!(heading.y < next.y);
    assert_eq!(app.advance_label(), "Continuar com avisos");
    app.review.workspace.collapsed = true;
    let pending = app.review_problems(true).remove(0);
    app.focus_problem(&pending);
    assert!(!app.review.workspace.collapsed);
    assert!(
        work.try_iter()
            .all(|(_, task)| !matches!(task, Task::PreparePage(_) | Task::ValidateReview(..))),
        "A known pending item must open directly"
    );
    let first = app.review.workspace.draft.as_ref().unwrap().base.uid;
    for _ in 0..2 {
        shapes = frame(&ctx, &mut app, vec![]);
    }
    let next = regression::ux_text_centers(&shapes, "Próxima")[0];
    for pressed in [true, false] {
        frame(&ctx, &mut app, regression::ux_pointer_events(next, pressed));
    }
    let second = app.review.workspace.draft.as_ref().unwrap().base.uid;
    assert_ne!(
        first, second,
        "Rendering the previous editor must not replace the newly selected draft"
    );
    for _ in 0..2 {
        shapes = frame(&ctx, &mut app, vec![]);
    }
    let previous = regression::ux_text_centers(&shapes, "Anterior")[0];
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut app,
            regression::ux_pointer_events(previous, pressed),
        );
    }
    assert_eq!(app.review.workspace.draft.as_ref().unwrap().base.uid, first);
}

#[test]
fn t10_t11_t26_only_applied_edits_reach_session_and_inventory() {
    let (_, mut app, _, _out) = fixture(1);
    existing_draft(&mut app, 0, Kind::Tag, "OLD-TAG");
    let uid = app.project.pages[0].regions[0].uid;
    app.review.workspace.draft.as_mut().unwrap().value.text = "IGNORED".into();
    app.discard_review_drafts();
    assert_eq!(app.project.pages[0].regions[0].text, "OLD-TAG");
    app.open_region_draft(0, 0);
    app.review.workspace.draft.as_mut().unwrap().value.text = "TAG-000".into();
    assert!(app.apply_region_draft());
    let serialized = serde_json::to_vec(&crate::session::Session {
        version: crate::versions::SESSION_SCHEMA,
        pages: app.project.pages.clone(),
        settings: app.project.settings.clone(),
        workflow: Some(app.workflow()),
        session_path: None,
    })
    .unwrap();
    let saved: crate::session::Session = serde_json::from_slice(&serialized).unwrap();
    assert_eq!(saved.pages[0].regions.len(), 1);
    assert_eq!(saved.pages[0].regions[0].uid, uid);
    assert_eq!(export::tags(&saved.pages[0])[0].tag, "TAG-000");
    assert_eq!(app.history.undo.len(), 1);
}

#[test]
fn t12_t13_t27_shared_split_preserves_uid_links_unit_and_one_undo() {
    for text in ["12,5 bar", "75%", "120 L/h", "28.5 Deg C M"] {
        let (_, mut app, _, _out) = fixture(1);
        let mut r = region(Kind::Value, text);
        r.number_bbox = Some(BoxN {
            w: r.rect.w * 0.4,
            ..r.rect
        });
        r.numeric_only = true;
        r.removal_requested = true;
        let parsed = crate::numeric::parse_numeric_reading(text).unwrap();
        let unit_text = parsed.unit_suffix.clone().unwrap();
        let (number_box, unit_box) =
            crate::processing::reading_geometry(None, &r, &parsed.numeric_text, &unit_text)
                .unwrap();
        let mut tag = region(Kind::Tag, "PT-101");
        tag.rect.y -= 0.08;
        let mut unit = region(Kind::Unit, &unit_text);
        unit.rect = unit_box;
        let uid = r.uid;
        let unit_uid = unit.uid;
        let tag_uid = tag.uid;
        app.project.pages[0].regions = vec![r.clone(), tag, unit];
        let tag_rect = app.project.pages[0].regions[1].rect;
        app.project.pages[0]
            .readout_links
            .push(crate::review::ReadoutLink {
                role: crate::review::ReadoutRole::Sp,
                value: r.rect,
                value_uid: Some(uid),
                tag: Some(tag_rect),
                tag_uid: Some(tag_uid),
                unit: Some(unit_box),
                unit_uid: Some(unit_uid),
            });
        let before = app.project.pages[0].regions.clone();
        app.open_region_draft(0, 0);
        assert!(app.split_draft());
        assert_eq!(
            app.review.workspace.draft.as_ref().unwrap().action_label(),
            "Remover da imagem"
        );
        assert_eq!(
            app.project.pages[0].regions, before,
            "Preview mutated confirmed data"
        );
        assert!(app.apply_region_draft());
        assert_eq!(app.project.pages[0].regions.len(), 3);
        assert_eq!(app.project.pages[0].regions[0].uid, uid);
        assert_eq!(app.project.pages[0].regions[0].rect, number_box);
        assert_eq!(app.project.pages[0].regions[2].uid, unit_uid);
        assert!(!app.project.pages[0].regions[2].remove);
        let link = &app.project.pages[0].readout_links[0];
        assert_eq!(link.role, crate::review::ReadoutRole::Sp);
        assert_eq!(
            (link.tag_uid, link.unit_uid),
            (Some(tag_uid), Some(unit_uid))
        );
        assert_eq!(app.history.undo.len(), 1);
        app.undo();
        assert_eq!(app.project.pages[0].regions, before);
    }
}

#[test]
fn t13_t28_unproved_or_static_split_has_no_effect() {
    for kind in [Kind::Value, Kind::Label, Kind::Protect] {
        let (_, mut app, _, _out) = fixture(1);
        let mut r = region(kind, "12 bar");
        r.manual = kind == Kind::Protect;
        let before = r.clone();
        app.project.pages[0].regions.push(r);
        app.open_region_draft(0, 0);
        assert!(!app.split_draft());
        assert_eq!(app.project.pages[0].regions[0], before);
        assert!(app.history.undo.is_empty());
        assert!(app.review.workspace.draft.as_ref().unwrap().split.is_none());
    }
    let (_, mut app, _, _out) = fixture(1);
    app.project.pages[0]
        .regions
        .push(region(Kind::Label, "12 bar"));
    app.open_region_draft(0, 0);
    app.review.workspace.draft.as_mut().unwrap().value.kind = Kind::Value;
    assert!(
        !app.split_draft(),
        "Classification must be a separate confirmation"
    );
}

#[test]
fn t14_association_only_does_not_confirm_numeric_ink() {
    let (_, mut app, _, _out) = fixture(1);
    let mut value = region(Kind::Value, "12");
    value.review_choice = Some(ReviewChoice::Pending);
    let tag = region(Kind::Tag, "PT-101");
    let tag_uid = tag.uid;
    app.project.pages[0].regions = vec![value.clone(), tag];
    app.open_region_draft(0, 0);
    let d = app.review.workspace.draft.as_mut().unwrap();
    d.tag = None;
    d.unit = None;
    d.association_changed = true;
    assert_eq!(d.action_label(), "Aplicar vínculo");
    assert!(app.apply_region_draft());
    assert_eq!(app.project.pages[0].regions[0], value);
    assert_eq!(app.project.pages[0].readout_links[0].tag_uid, None);
    app.open_region_draft(0, 0);
    let d = app.review.workspace.draft.as_mut().unwrap();
    d.tag = Some(tag_uid);
    d.role = crate::review::ReadoutRole::Pv;
    d.association_changed = true;
    assert_eq!(d.action_label(), "Aplicar vínculo");
    assert!(app.apply_region_draft());
    assert_eq!(app.project.pages[0].regions[0], value);
    assert_eq!(
        app.project.pages[0].readout_links[0].role,
        crate::review::ReadoutRole::Pv
    );
    assert_eq!(app.project.pages[0].readout_links[0].tag_uid, Some(tag_uid));
}

#[test]
fn review_button_distinguishes_classification_and_pending_compounds_from_removal() {
    crate::localization::set_language(Language::Portuguese);
    for (base, label) in [
        (Kind::Value, "Manter na imagem"),
        (Kind::Label, "Confirmar classificação"),
    ] {
        let (ctx, mut app, _work, _out) = fixture(1);
        existing_draft(&mut app, 0, base, "12 bar");
        app.review.workspace.draft.as_mut().unwrap().value.kind = Kind::Value;
        let shapes = frame(&ctx, &mut app, vec![]);
        assert_eq!(regression::ux_text_centers(&shapes, label).len(), 1);
        assert!(regression::ux_text_centers(&shapes, "Remover da imagem").is_empty());
        assert!(app.apply_region_draft());
        let row = &app.project.pages[0].regions[0];
        assert_eq!(row.review_choice, Some(ReviewChoice::Pending));
        assert!(!row.remove && row.removal_requested);
        assert!(export::validate_for_export(&app.selected(), &app.project.settings).is_empty());
        assert_eq!(
            worker::regional_issues(&app.project.pages[0], &app.project.settings).len(),
            1
        );
        app.undo();
        assert_eq!(app.project.pages[0].regions[0].kind, base);
        assert_eq!(app.project.pages[0].regions[0].review_choice, None);
    }
}

#[test]
fn review_result_matches_the_committed_region_and_leaves_the_original_unchanged() {
    use app_review_workspace::Treatment;
    for (kind, text, outcome) in [
        (Kind::Label, "DISCHARGE", Treatment::Keep),
        (Kind::Unit, "barg", Treatment::Keep),
        (Kind::Tag, "TI-1001", Treatment::Keep),
        (Kind::Interlock, "PSD", Treatment::Keep),
        (Kind::Protect, "", Treatment::Keep),
        (Kind::Alarm, "HH", Treatment::Keep),
        (Kind::ActiveAlarm, "L", Treatment::Keep),
        (Kind::Status, "MOS", Treatment::Keep),
        (Kind::Value, "12.5", Treatment::Remove),
        (Kind::Alarm, "TRIP", Treatment::Remove),
        (Kind::Status, "ALARM", Treatment::Remove),
        (Kind::Value, "", Treatment::Invalid),
        (Kind::Value, "barg", Treatment::Invalid),
        (Kind::Status, "NOT A STATE", Treatment::Invalid),
    ] {
        let (_ctx, mut app, _work, _out) = fixture(1);
        existing_draft(&mut app, 0, kind, text);
        let original = app.project.pages[0].regions[0].clone();
        let draft = app.review.workspace.draft.as_ref().unwrap();
        assert_eq!(draft.treatment(), outcome, "{kind:?} {text}");
        assert_eq!(
            draft.action_label() == "Remover da imagem",
            outcome == Treatment::Remove
        );
        assert!(!draft.outcome().is_empty());
        assert!(app.history.undo.is_empty());
        if outcome == Treatment::Invalid {
            assert!(!app.apply_region_draft());
            assert!(app.history.undo.is_empty());
            assert_eq!(app.project.pages[0].regions[0], original);
            continue;
        }
        assert!(app.apply_region_draft());
        let page = &app.project.pages[0];
        let actual =
            crate::processing::removal_action(&page.regions[0], page, &app.project.settings);
        assert_eq!(
            actual == "preserved",
            outcome == Treatment::Keep,
            "{kind:?} {text}"
        );
        assert_eq!(page.regions[0].uid, original.uid);
        assert_eq!(page.regions[0].text, original.text);
        assert_eq!(page.regions[0].rect, original.rect);
        assert_eq!(app.history.undo.len(), 1);
        app.undo();
        assert_eq!(app.project.pages[0].regions[0], original);
    }
}

#[test]
fn manual_decision_is_not_applied_a_second_time_on_close() {
    let (_ctx, mut app, _work, _out) = fixture(1);
    let mut prior = region(Kind::Value, "1.2");
    prior.refresh_numeric_confirmation();
    prior.choose(ReviewChoice::Keep);
    app.project.pages[0].regions = vec![prior.clone()];
    app.open_region_draft(0, 0);
    assert_eq!(
        app.review.workspace.draft.as_ref().unwrap().action_label(),
        "Fechar revisão"
    );
    assert!(app.apply_region_draft());
    assert!(app.review.workspace.draft.is_none());
    assert!(app.history.undo.is_empty());
    assert_eq!(app.project.pages[0].regions[0], prior);
}

#[test]
fn proved_status_outside_manual_vocabulary_is_inspectable_without_authorizing_a_new_read() {
    use app_review_workspace::Treatment;
    for text in ["100%", "N RUN", "N AVAILABLE", "OPH"] {
        let (_ctx, mut app, _work, _out) = fixture(1);
        let mut prior = region(Kind::Status, text);
        prior.independently_confirmed = true;
        prior.remove = true;
        app.project.pages[0].regions = vec![prior.clone()];
        app.open_region_draft(0, 0);
        let draft = app.review.workspace.draft.as_ref().unwrap();
        assert_eq!(draft.treatment(), Treatment::Unchanged);
        assert_eq!(draft.outcome().contains("porcentagem"), text.ends_with('%'));
        assert!(app.apply_region_draft());
        assert!(app.history.undo.is_empty());
        assert_eq!(app.project.pages[0].regions[0], prior);
        app.open_region_draft(0, 0);
        let draft = app.review.workspace.draft.as_mut().unwrap();
        draft.value.text = "90%".into();
        assert_eq!(draft.treatment(), Treatment::Invalid);
        assert!(!app.apply_region_draft());
        assert_eq!(app.project.pages[0].regions[0], prior);
        app.close_review_editor();
        app.project.pages[0].regions[0].independently_confirmed = false;
        app.open_region_draft(0, 0);
        assert_eq!(
            app.review.workspace.draft.as_ref().unwrap().treatment(),
            Treatment::Invalid
        );
        assert!(!app.apply_region_draft());
        assert!(app.history.undo.is_empty());
    }
}

#[test]
fn discard_missing_link_is_scoped_to_the_selected_lost_value_and_undoable() {
    use app_review_problems::Origin;
    crate::localization::set_language(Language::Portuguese);
    let (ctx, mut app, _work, _out) = fixture(1);
    let reading = region(Kind::Value, "12");
    let other = region(Kind::Value, "8");
    let tag = region(Kind::Tag, "PT-101");
    let link = |uid| crate::review::ReadoutLink {
        value: rect(),
        value_uid: Some(uid),
        tag_uid: Some(tag.uid),
        tag: Some(tag.rect),
        unit_uid: None,
        unit: None,
        role: crate::review::ReadoutRole::Sp,
    };
    let missing = new_region_id();
    let mut lost_tag = link(other.uid);
    lost_tag.tag_uid = Some(new_region_id());
    let links = vec![
        link(reading.uid),
        link(missing),
        link(new_region_id()),
        lost_tag,
    ];
    let regions = vec![reading, other, tag];
    app.project.pages[0].regions = regions.clone();
    app.project.pages[0].readout_links = links.clone();
    let prior_settings = app.project.settings.clone();
    let problems = app.review_problems(false);
    assert_eq!(problems.len(), 3);
    let lost = problems
        .iter()
        .find(|p| matches!(p.origin, Origin::MissingValue { uid, .. } if uid == missing))
        .unwrap();
    let button = "Descartar vínculo sem leitura";
    assert!(regression::ux_text_centers(&frame(&ctx, &mut app, vec![]), button).is_empty());
    assert!(!app.can_discard_missing_link(lost));
    app.focus_problem(lost);
    assert!(app.can_discard_missing_link(lost));
    assert_eq!(
        regression::ux_text_centers(&frame(&ctx, &mut app, vec![]), button).len(),
        1
    );
    for other in &problems {
        if other.message != lost.message {
            assert!(!app.can_discard_missing_link(other));
        }
    }
    let mut stale = lost.clone();
    stale.epoch = stale.epoch.wrapping_add(1);
    app.discard_missing_link(&stale);
    app.project.pages[0].regions.push(Region {
        uid: missing,
        ..region(Kind::Value, "12")
    });
    app.discard_missing_link(lost);
    app.project.pages[0].regions.pop();
    assert_eq!(app.project.pages[0].readout_links, links);
    assert!(app.history.undo.is_empty());
    app.discard_missing_link(lost);
    let mut expected = links.clone();
    expected.remove(1);
    assert_eq!(app.project.pages[0].readout_links, expected);
    assert_eq!(app.project.pages[0].regions, regions);
    assert_eq!(app.project.settings, prior_settings);
    assert_eq!(app.history.undo.len(), 1);
    assert_eq!(
        worker::regional_issues(&app.project.pages[0], &app.project.settings).len(),
        2
    );
    app.discard_missing_link(lost);
    assert_eq!(app.project.pages[0].readout_links, expected);
    app.undo();
    assert_eq!(app.project.pages[0].readout_links, links);
    assert_eq!(app.project.pages[0].regions, regions);
    app.redo();
    assert_eq!(app.project.pages[0].readout_links, expected);
    assert_eq!(app.project.settings, prior_settings);
}

#[test]
fn t15_t16_t30_twenty_color_moves_do_not_prepare_or_change_confirmed_data() {
    let (ctx, mut app, work, _out) = fixture(3);
    let before = app.project.settings.clone();
    let revision = app.project.content_rev;
    let epochs: Vec<_> = app.project.pages.iter().map(|p| p.review_epoch).collect();
    app.open_adjustment();
    for i in 0..20 {
        app.review
            .workspace
            .adjustment
            .as_mut()
            .unwrap()
            .value
            .background = Some([100 + i; 3]);
        app.preview_only();
        app.draft_changed();
        app.preview.due = Some(Instant::now());
        app.receive(&ctx);
    }
    assert_eq!(app.project.settings, before);
    assert_eq!(app.project.content_rev, revision);
    assert_eq!(
        app.project
            .pages
            .iter()
            .map(|p| p.review_epoch)
            .collect::<Vec<_>>(),
        epochs
    );
    assert!(work
        .try_iter()
        .all(|(_, t)| !matches!(t, Task::PreparePage(_))));
    app.discard_review_drafts();
    assert_eq!(app.project.settings, before);
    app.open_adjustment();
    let d = app.review.workspace.adjustment.as_mut().unwrap();
    d.value.background = Some([160; 3]);
    d.value.contrast = false;
    assert!(app.apply_adjustment());
    assert_eq!(app.history.undo.len(), 1);
    assert_eq!(app.project.content_rev, revision + 1);
    assert!(!app.preparation_ready(0));
    app.undo();
    assert_eq!(app.project.settings, before);
}

#[test]
fn t16_restoring_appearance_preserves_rules_crops_and_regions() {
    let (_, mut app, _, _out) = fixture(1);
    app.project.settings.background = Some([18; 3]);
    app.project.settings.interactive_controls = vec!["SHOW *".into()];
    app.project.pages[0]
        .regions
        .push(region(Kind::Tag, "PT-101"));
    let pages = app.project.pages.clone();
    let before = app.project.settings.clone();
    app.open_adjustment();
    app.review
        .workspace
        .adjustment
        .as_mut()
        .unwrap()
        .value
        .reset_image_adjustments();
    assert!(app.apply_adjustment());
    assert_eq!(
        app.project.settings.interactive_controls,
        before.interactive_controls
    );
    assert_eq!(app.project.pages[0].regions, pages[0].regions);
    assert_eq!(app.project.pages[0].crop, pages[0].crop);
    app.undo();
    assert_eq!(app.project.settings, before);
}

#[test]
fn t09_t29_global_quality_never_uses_first_region_as_a_destination() {
    let (_, mut app, _, _out) = fixture(1);
    let a = region(Kind::Value, "12");
    let b = region(Kind::Status, "ASUO");
    app.project.pages[0].regions = vec![a.clone(), b.clone()];
    let mut report = qa();
    report.passed = false;
    report.reasons = vec![
        "leituras numéricas com tinta residual: 1".into(),
        "status com tinta residual: 1".into(),
        "auditoria de limpeza atingiu o limite de amostragem".into(),
    ];
    report.review_regions = vec![0, 1];
    report.findings = vec![
        crate::experion_theme::QualityFinding {
            reason: "status com tinta residual".into(),
            region_uid: Some(b.uid),
        },
        crate::experion_theme::QualityFinding {
            reason: "leituras numéricas com tinta residual".into(),
            region_uid: Some(a.uid),
        },
    ];
    let expected = worker::quality_issues(&app.project.pages[0], &report);
    report.reasons.reverse();
    report.findings.reverse();
    let inverted = worker::quality_issues(&app.project.pages[0], &report);
    assert!(expected.iter().all(|i| inverted.contains(i)));
    assert_eq!(expected.len(), 3);
    app.fixture_prepared(0, report);
    app.focus_region(0, 0);
    let p = app
        .review_problems(false)
        .into_iter()
        .find(|p| p.message.contains("amostragem"))
        .unwrap();
    assert!(p.uid.is_none());
    app.focus_problem(&p);
    assert!(app.views.comparison);
    assert!(
        app.review.selected_region.is_none()
            && app.review.highlighted_bbox.is_none()
            && app.review.workspace.draft.is_none()
    );
    let mut report = qa();
    report.numeric_labels_for_review = 12;
    assert!(report.passed && worker::quality_issues(&app.project.pages[0], &report).is_empty());
}

#[test]
fn t18_local_next_and_explicit_batch_return_keep_context() {
    let (_, mut app, _, _out) = fixture(2);
    let mut value = region(Kind::Value, "12");
    value.review_choice = Some(ReviewChoice::Pending);
    app.project.pages[1].regions.push(value);
    let scale = Some(1.7);
    app.views.original.scale = scale;
    app.next_review_problem(true);
    assert_eq!(app.selection.focus, Some(0));
    app.remember_review_context();
    app.next_review_problem(true);
    assert_eq!(
        app.selection.focus,
        Some(0),
        "The pending queue never expands to the batch"
    );
    let other = app
        .review_problems(true)
        .into_iter()
        .find(|p| p.page == 1)
        .unwrap();
    app.focus_problem(&other);
    assert_eq!(app.selection.focus, Some(1));
    assert!(app.review.workspace.draft.is_some());
    app.return_to_review_context();
    assert_eq!(app.selection.focus, Some(0));
    assert_eq!(app.views.original.scale, scale);
    assert!(app.review.workspace.draft.is_none());
}

#[test]
fn t19_t25_dirty_draft_rejects_late_validation_and_preserves_edit() {
    let (_, mut app, _, _out) = fixture(8);
    let pages = app.selected();
    let approved = export::review_configuration(&pages, &app.project.settings);
    let revision = app.project.content_rev;
    app.flow.validation_request = Some(revision);
    app.review.workspace.validation_job = Some(revision);
    app.worker.busy = true;
    existing_draft(&mut app, 0, Kind::Tag, "OLD-TAG");
    app.review.workspace.draft.as_mut().unwrap().value.text = "PT-101".into();
    app.draft_changed();
    assert!(app.guard_review(Action::Focus(1)));
    assert_eq!(app.selection.focus, Some(0));
    app.receive_validation(
        revision,
        Ok(worker::ValidatedReview {
            pages,
            issues: Vec::new(),
            configuration: approved,
        }),
    );
    assert!(!app.worker.busy);
    assert_eq!(app.flow.step, 2);
    assert!(app.flow.review_validation.is_none());
    assert_eq!(
        app.review.workspace.draft.as_ref().unwrap().value.text,
        "PT-101"
    );
    assert!(app.workflow_limit() < 3);
}

#[test]
fn t25_draft_ocr_cannot_replace_typed_text_or_another_occurrence() {
    let (_, mut app, work, _out) = fixture(1);
    existing_draft(&mut app, 0, Kind::Value, "");
    app.recognize_draft();
    let (request, uid, bounds) = work
        .try_iter()
        .find_map(|(_, t)| {
            if let Task::RecognizeDraft {
                request: r,
                region_uid,
                rect,
                ..
            } = t
            {
                Some((r, region_uid, rect))
            } else {
                None
            }
        })
        .unwrap();
    let version = app.project.pages[0].source.version().ok();
    app.review.workspace.draft.as_mut().unwrap().value.text = "99".into();
    app.draft_changed();
    app.receive_draft_ocr(
        request,
        0,
        uid,
        bounds,
        version,
        Ok(Some(("12".into(), bounds, None))),
    );
    assert_eq!(
        app.review.workspace.draft.as_ref().unwrap().value.text,
        "99"
    );
    assert_eq!(app.project.pages[0].regions.last().unwrap().text, "");
    app.discard_review_drafts();
    existing_draft(&mut app, 0, Kind::Value, "");
    app.receive_draft_ocr(
        request,
        0,
        uid,
        bounds,
        version,
        Ok(Some(("12".into(), bounds, None))),
    );
    assert!(app
        .review
        .workspace
        .draft
        .as_ref()
        .unwrap()
        .value
        .text
        .is_empty());
}

#[test]
fn t25_discarding_during_local_ocr_releases_busy_on_completion() {
    let (_, mut app, work, _out) = fixture(1);
    existing_draft(&mut app, 0, Kind::Value, "");
    app.recognize_draft();
    let (request, uid, bounds) = work
        .try_iter()
        .find_map(|(_, t)| {
            if let Task::RecognizeDraft {
                request: r,
                region_uid,
                rect,
                ..
            } = t
            {
                Some((r, region_uid, rect))
            } else {
                None
            }
        })
        .unwrap();
    let version = app.project.pages[0].source.version().ok();
    app.discard_review_drafts();
    assert!(app.worker.busy);
    app.receive_draft_ocr(request, 0, uid, bounds, version, Ok(None));
    assert!(!app.worker.busy);
    assert!(app.review.workspace.draft.is_none());
    assert_eq!(app.project.pages[0].regions[0].text, "");
}

#[test]
fn a_current_local_ocr_result_also_opens_the_two_panels_without_applying_the_draft() {
    let (_, mut app, work, _out) = fixture(1);
    existing_draft(&mut app, 0, Kind::Value, "");
    app.views.comparison = true;
    app.views.expanded = Some(true);
    app.recognize_draft();
    let (request, uid, bounds) = work
        .try_iter()
        .find_map(|(_, task)| match task {
            Task::RecognizeDraft {
                request,
                region_uid,
                rect,
                ..
            } => Some((request, region_uid, rect)),
            _ => None,
        })
        .unwrap();
    let version = app.project.pages[0].source.version().ok();
    app.receive_draft_ocr(
        request,
        0,
        uid,
        bounds,
        version,
        Ok(Some(("12".into(), bounds, None))),
    );
    assert!(!app.views.comparison && app.views.expanded.is_none());
    assert_eq!(
        app.review.workspace.draft.as_ref().unwrap().value.text,
        "12"
    );
    assert_eq!(app.project.pages[0].regions[0].text, "");
}

#[test]
fn t31_rule_limits_reject_the_entire_list() {
    let validate = crate::experion_theme::validate_control_rules;
    assert!(validate("*").is_err());
    assert!(validate("SH*OW").is_err());
    assert!(validate("SHOW *\nLOCAL").is_ok());
    assert_eq!(
        validate(
            &(0..64)
                .map(|n| format!("RULE {n}"))
                .collect::<Vec<_>>()
                .join("\n")
        )
        .unwrap()
        .len(),
        64
    );
    assert!(validate(
        &(0..65)
            .map(|n| format!("RULE {n}"))
            .collect::<Vec<_>>()
            .join("\n")
    )
    .is_err());
    assert!(validate(&"A".repeat(4096)).is_ok());
    assert!(validate(&"A".repeat(4097)).is_err());
    let (_, mut app, _, _out) = fixture(1);
    let before = app.project.settings.clone();
    app.open_adjustment();
    app.review.workspace.adjustment.as_mut().unwrap().rules_text = "*".into();
    assert!(!app.apply_adjustment());
    assert_eq!(app.project.settings, before);
    assert!(app.history.undo.is_empty() && app.review.workspace.adjustment.is_some());
}

#[test]
fn t32_queue_uses_export_intersection_and_tags_use_output_geometry() {
    let (_, mut app, _, _out) = fixture(1);
    app.project.pages[0].crop = BoxN {
        x: 0.2,
        y: 0.2,
        w: 0.5,
        h: 0.5,
    };
    let mut value = region(Kind::Value, "12");
    value.rect = BoxN {
        x: 0.1,
        y: 0.3,
        w: 0.12,
        h: 0.04,
    };
    value.review_choice = Some(ReviewChoice::Pending);
    assert!(!app.project.pages[0].crop.contains_center(value.rect));
    let mut literal = region(Kind::Tag, "tag literal");
    literal.rect = BoxN {
        x: 0.25,
        y: 0.3,
        ..rect()
    };
    let mut outside = region(Kind::Tag, "PT-999");
    outside.rect = BoxN {
        x: 0.8,
        y: 0.3,
        w: 0.1,
        h: 0.04,
    };
    app.project.pages[0].regions = vec![value.clone(), literal, outside];
    assert!(export::validate_for_export(&app.selected(), &app.project.settings).is_empty());
    assert_eq!(
        worker::regional_issues(&app.project.pages[0], &app.project.settings).len(),
        1
    );
    assert!(app
        .review_problems(false)
        .iter()
        .any(|p| p.uid == Some(value.uid)));
    assert_eq!(app.tag_count(0), 1);
    let geometry = crate::processing::ImageGeometry::new(
        (100, 100),
        (20, 20, 50, 50),
        0.,
        app.project.settings.size(),
    );
    let rows = export::output_tags(&app.project.pages[0], &geometry);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tag, "tag literal");
    app.set_preview_geometry(Some(geometry));
    let visible = app.tag_rows(0);
    assert_eq!(visible.len(), rows.len());
    assert_eq!(visible[0].tag_uid, rows[0].tag_uid);
    assert_eq!((visible[0].x, visible[0].y), (rows[0].x, rows[0].y));
    app.set_preview_geometry(None);
    assert!(app.tag_rows(0).is_empty());
}

#[test]
fn t04_t22_t23_queue_and_editor_fit_all_eighteen_logical_layouts() {
    for language in [Language::Portuguese, Language::English] {
        for theme in [Theme::Light, Theme::Dark] {
            for size in [Vec2::new(1120., 740.), Vec2::new(1360., 900.)] {
                for width in [280., 316., 380.] {
                    for scale in [1., 1.25, 1.5] {
                        let (ctx, mut app, _, _out) = fixture(1);
                        app.shell.preferences.language = language;
                        app.shell.preferences.theme = theme;
                        app.shell.preferences.apply(&ctx);
                        ctx.set_pixels_per_point(scale);
                        let mut r = region(Kind::Value, "12,5 bar");
                        r.review_choice = Some(ReviewChoice::Pending);
                        app.project.pages[0].regions.push(r);
                        for state in 0..3 {
                            if state == 1 {
                                app.open_region_draft(0, 0);
                            } else if state == 2 {
                                app.review.workspace.draft = None;
                                app.review.workspace.pane = Pane::Adjustments;
                                app.open_adjustment();
                            }
                            for _ in 0..2 {
                                let mut actual = None;
                                let mut allowed = None;
                                let _ = ctx.run(
                                    egui::RawInput {
                                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                                        ..Default::default()
                                    },
                                    |ctx| {
                                        app.top(ctx);
                                        app.footer(ctx);
                                        egui::SidePanel::left("matrix")
                                            .exact_width(width)
                                            .frame(egui::Frame::new().inner_margin(16.))
                                            .show(ctx, |ui| {
                                                allowed = Some(ui.available_rect_before_wrap());
                                                app.review_controls(ui);
                                                actual = Some(ui.min_rect());
                                            });
                                        egui::CentralPanel::default().show(ctx, |_ui| {});
                                    },
                                );
                                let actual = actual.unwrap();
                                let allowed = allowed.unwrap();
                                assert!(actual.right()<=allowed.right()+1.&&actual.bottom()<=allowed.bottom()+1.,"{language:?}/{theme:?} {size:?}/{width}/{scale} state {state}: {actual:?} outside {allowed:?}");
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn t04_queue_click_opens_editor_without_expanding_sections() {
    let (ctx, mut app, _, _out) = fixture(1);
    let mut r = region(Kind::Value, "12,5 bar");
    r.review_choice = Some(ReviewChoice::Pending);
    let uid = r.uid;
    app.project.pages[0].regions.push(r);
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = frame(&ctx, &mut app, vec![]);
    }
    let label = crate::review::issue(&app.project.pages[0], 0).unwrap();
    let point = regression::ux_text_centers(&shapes, &format!("Valor · 12,5 bar\n{label}"))[0];
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut app,
            regression::ux_pointer_events(point, pressed),
        );
    }
    assert_eq!(app.review.workspace.draft.as_ref().unwrap().value.uid, uid);
    assert_eq!(app.review.highlighted_bbox, Some(rect()));
    let shapes = frame(&ctx, &mut app, vec![]);
    assert_eq!(
        regression::ux_text_centers(&shapes, "Texto reconhecido").len(),
        1
    );
}

fn original_frame(
    ctx: &egui::Context,
    app: &mut App,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(500., 350.))),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = Rect::from_min_size(Pos2::new(20., 100.), Vec2::new(400., 200.));
                let response = ui.interact(
                    rect,
                    egui::Id::new("test-original"),
                    egui::Sense::click_and_drag(),
                );
                app.original_interaction(
                    ui,
                    &crate::viewer::ImageView {
                        rect,
                        clip: rect,
                        response,
                        expand: false,
                        panning: false,
                        changed: false,
                    },
                    true,
                );
            });
        },
    )
    .shapes
}

#[test]
fn t01_t03_t25_header_distinguishes_screen_quality_and_partial_batch() {
    let (ctx, mut app, _work, _out) = fixture(8);
    app.selection.focus = Some(2);
    let mut r = region(Kind::Value, "12");
    r.review_choice = Some(ReviewChoice::Pending);
    app.project.pages[5].regions = vec![
        r.clone(),
        Region {
            uid: new_region_id(),
            ..r
        },
    ];
    for id in 5..8 {
        app.fixture_pending(id, None);
    }
    let shapes = frame(&ctx, &mut app, vec![]);
    for label in [
        "Tela 3 de 8",
        "Imagem preparada",
        "Sem avisos automáticos nesta tela",
        "Lote · 5 de 8 preparadas",
        "1 outra tela com avisos",
    ] {
        assert!(
            !regression::ux_text_centers(&shapes, label).is_empty(),
            "Missing {label}"
        );
    }
    existing_draft(&mut app, 2, Kind::Tag, "OLD-TAG");
    app.review.workspace.draft.as_mut().unwrap().value.text = "PT-101".into();
    let shapes = frame(&ctx, &mut app, vec![]);
    assert!(!regression::ux_text_centers(
        &shapes,
        "Prévia em edição · qualidade ainda não validada"
    )
    .is_empty());
    assert!(regression::ux_text_centers(&shapes, "Sem avisos automáticos nesta tela").is_empty());
}

#[test]
fn t22_review_text_and_selection_contrast_meet_design_targets() {
    fn luminance(color: Color32) -> f64 {
        let linear = |c: u8| {
            let x = f64::from(c) / 255.;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
    }
    fn contrast(a: Color32, b: Color32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    let ctx = egui::Context::default();
    for theme in [Theme::Light, Theme::Dark] {
        Preferences {
            theme,
            ..Default::default()
        }
        .apply(&ctx);
        let p = palette();
        for bg in [p.panel, p.input_bg, p.hover, p.active, p.subtle] {
            assert!(contrast(p.text, bg) >= 4.5, "{theme:?} text on {bg:?}");
            assert!(contrast(p.accent, bg) >= 3., "{theme:?} focus on {bg:?}");
        }
    }
}

#[test]
fn t31_candidates_use_the_renderers_area_type_and_protection_guards() {
    let (_, mut app, _work, _out) = fixture(1);
    let mut r = region(Kind::Label, "SHOW FQI");
    r.rect = BoxN {
        x: 0.8,
        y: 0.1,
        w: 0.12,
        h: 0.04,
    };
    let label_uid = r.uid;
    let tag = Region {
        uid: new_region_id(),
        kind: Kind::Tag,
        rect: BoxN { y: 0.16, ..r.rect },
        ..r.clone()
    };
    let protected = Region {
        uid: new_region_id(),
        kind: Kind::Protect,
        rect: BoxN { y: 0.22, ..r.rect },
        ..r.clone()
    };
    let misplaced = Region {
        uid: new_region_id(),
        rect: BoxN { x: 0.1, ..r.rect },
        ..r.clone()
    };
    let preserved = Region {
        uid: new_region_id(),
        manual: true,
        rect: BoxN { y: 0.26, ..r.rect },
        ..r.clone()
    };
    app.project.pages[0].regions = vec![r, tag, protected, misplaced, preserved];
    let image = image::RgbImage::from_pixel(320, 200, image::Rgb([192; 3]));
    for rules in [vec!["SHOW FQI".into()], vec!["SHOW *".into()]] {
        let candidates = crate::experion_theme::station_control_candidates(
            &image,
            &app.project.pages[0],
            &rules,
        );
        assert_eq!(
            candidates
                .iter()
                .map(|(i, _)| app.project.pages[0].regions[*i].uid)
                .collect::<Vec<_>>(),
            vec![label_uid]
        );
        let mut settings = app.project.settings.clone();
        settings.interactive_controls = rules;
        let rendered = crate::processing::render_final(
            &image::DynamicImage::ImageRgb8(image.clone()),
            &app.project.pages[0],
            &settings,
        );
        assert_eq!(rendered.qa.station_candidates, vec![label_uid]);
    }
}

#[test]
fn t27_ink_projection_keeps_a_spaced_unit_separate_from_a_mode_badge() {
    let mut image = image::RgbImage::from_pixel(260, 40, image::Rgb([220; 3]));
    for start in [30, 42, 54, 66, 100, 112, 124, 140, 190] {
        for x in start..start + 6 {
            for y in 10..30 {
                image.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
    }
    let mut reading = region(Kind::Value, "28.5 Deg C M");
    reading.rect = BoxN {
        x: 25. / 260.,
        y: 5. / 40.,
        w: 180. / 260.,
        h: 30. / 40.,
    };
    let parsed = crate::numeric::parse_numeric_reading(&reading.text).unwrap();
    let unit = parsed.unit_suffix.unwrap();
    let raw = crate::cv::ink::split_number_unit_by_ink_projection(
        &image,
        reading.rect,
        parsed.numeric_text.chars().count(),
        unit.chars().count(),
    );
    let shared =
        crate::processing::reading_geometry(Some(&image), &reading, &parsed.numeric_text, &unit);
    eprintln!("T27 raw-character route: {raw:?}; shared ink-count route: {shared:?}");
    let (number, engineering) =
        shared.expect("Number/unit gap must not be mistaken for a trailing badge");
    assert!(number.x + number.w < 100. / 260.);
    assert!(
        engineering.x <= 100. / 260.
            && engineering.x + engineering.w > 145. / 260.
            && engineering.x + engineering.w < 190. / 260.
    );
}

fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn t24_editor_returns_focus_to_the_queue_and_enter_reopens_the_same_region() {
    let (ctx, mut app, _work, _out) = fixture(2);
    app.review.elements.all = true;
    let tag = region(Kind::Tag, "PT-101");
    let uid = tag.uid;
    app.project.pages[0].regions.push(tag);
    app.project.pages[1].regions.push(region(Kind::Value, "12"));
    app.open_region_draft(0, 0);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(
        ctx.memory(|m| m.focused()),
        Some(egui::Id::new(("region-draft-text", 0usize, uid)))
    );
    frame(
        &ctx,
        &mut app,
        vec![key_event(egui::Key::Tab, egui::Modifiers::NONE)],
    );
    assert!(!app.review_draft_dirty());
    assert_eq!(app.project.pages[0].regions[0].text, "PT-101");
    app.close_review_editor();
    for _ in 0..2 {
        frame(&ctx, &mut app, vec![]);
    }
    let queue_focus = app
        .review
        .workspace
        .queue_focus
        .expect("Closing the editor restores keyboard focus");
    assert_eq!(ctx.memory(|m| m.focused()), Some(queue_focus));
    frame(
        &ctx,
        &mut app,
        vec![key_event(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(app.review.workspace.draft.as_ref().unwrap().value.uid, uid);
    app.close_review_editor();
    for _ in 0..2 {
        frame(&ctx, &mut app, vec![]);
    }
    frame(
        &ctx,
        &mut app,
        vec![key_event(egui::Key::Tab, egui::Modifiers::NONE)],
    );
    assert_ne!(
        ctx.memory(|m| m.focused()),
        app.review.workspace.queue_focus
    );
    frame(
        &ctx,
        &mut app,
        vec![key_event(egui::Key::ArrowDown, egui::Modifiers::ALT)],
    );
    app.element_shortcuts(&ctx);
    assert_eq!(
        app.selection.focus,
        Some(0),
        "Queue shortcuts must not act from a different control"
    );
    assert!(app.review.workspace.draft.is_none());
}

#[test]
fn t19_t25_discarding_a_draft_reuses_the_unchanged_validated_review() {
    let (_, mut app, _work, _out) = fixture(1);
    app.project.pages[0]
        .regions
        .push(region(Kind::Tag, "OLD-TAG"));
    let pages = app.selected();
    app.flow.review_validation = Some(worker::ValidatedReview {
        configuration: export::review_configuration(&pages, &app.project.settings),
        pages,
        issues: Vec::new(),
    });
    assert_eq!(app.checked_workflow_limit(), 3);
    let revision = app.project.content_rev;
    app.open_region_draft(0, 0);
    app.review.workspace.draft.as_mut().unwrap().value.text = "PT-101".into();
    app.draft_changed();
    assert_eq!(app.checked_workflow_limit(), 2);
    assert!(
        app.flow.review_validation.is_some(),
        "A draft should not destroy proof for unchanged confirmed data"
    );
    app.discard_review_drafts();
    assert_eq!(app.project.content_rev, revision);
    assert_eq!(app.checked_workflow_limit(), 3);
    assert_eq!(app.project.pages[0].regions[0].text, "OLD-TAG");
}

#[test]
fn t07_escape_cancels_a_partial_gesture_without_interrupting_ocr() {
    let (_, mut app, _work, _out) = fixture(1);
    app.crop.drag = Some(Pos2::new(20., 30.));
    app.worker.busy = true;
    assert!(app.cancel_crop_gesture());
    assert!(app.crop.drag.is_none() && app.review.workspace.draft.is_none());
    assert!(app.project.pages[0].regions.is_empty());
    assert!(
        app.worker.busy,
        "Local cancellation must not cancel the active OCR job"
    );
    assert!(!app.cancel_crop_gesture());
}

#[test]
fn located_quality_navigation_is_bidirectional_local_and_removes_pixels_by_explicit_decision() {
    for reason in [
        "pixels vermelhos residuais",
        "pixels verdes residuais",
        "pixels azuis residuais",
    ] {
        let (ctx, mut app, _, _) = fixture(2);
        let mut qa = qa();
        qa.passed = false;
        qa.red_pixels = if reason == "pixels vermelhos residuais" {
            40
        } else {
            0
        };
        qa.reasons = vec![format!("{reason}: 40")];
        let first = BoxN {
            x: 0.2,
            y: 0.3,
            w: 0.02,
            h: 0.03,
        };
        let second = BoxN {
            x: 0.6,
            y: 0.7,
            ..first
        };
        qa.pixel_findings = vec![
            crate::experion_theme::PixelFinding {
                component: Some([42; 32]),
                reason: reason.into(),
                rect: first,
                pixels: 20,
            },
            crate::experion_theme::PixelFinding {
                component: Some([42; 32]),
                reason: reason.into(),
                rect: second,
                pixels: 20,
            },
        ];
        app.fixture_prepared(0, qa.clone());
        app.fixture_prepared(1, qa.clone());
        let before = export::review_configuration(&app.selected(), &app.project.settings);
        app.next_review_problem(true);
        assert_eq!(app.review.highlighted_bbox, Some(first));
        app.next_review_problem(true);
        assert_eq!(app.review.highlighted_bbox, Some(second));
        app.next_review_problem(false);
        assert_eq!(app.review.highlighted_bbox, Some(first));
        assert_eq!(app.selection.focus, Some(0));
        assert!(!app.views.comparison);
        assert!(app.project.pages[0].regions.is_empty());
        // Queue buttons are focusable widgets too. egui's generic
        // wants_keyboard_input() is true here and must not swallow their shortcuts.
        for (key, expected) in [(egui::Key::ArrowDown, second), (egui::Key::ArrowUp, first)] {
            app.review.workspace.focus_queue = true;
            frame(&ctx, &mut app, vec![]);
            assert_eq!(
                ctx.memory(|m| m.focused()),
                app.review.workspace.queue_focus
            );
            assert!(ctx.wants_keyboard_input());
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(380., 740.))),
                    events: vec![key_event(key, egui::Modifiers::ALT)],
                    ..Default::default()
                },
                |ctx| {
                    app.element_shortcuts(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| app.review_controls(ui));
                },
            );
            assert_eq!(app.review.highlighted_bbox, Some(expected));
            assert_eq!(app.selection.focus, Some(0));
        }
        app.remove_pixel_problem();
        assert_eq!(app.project.pages[0].pixel_cleanups.len(), 1);
        assert!(
            app.project.pages[0].regions.is_empty()
                && app.project.pages[1].pixel_cleanups.is_empty()
        );
        assert_eq!(app.history.undo.len(), 1);
        assert_ne!(
            before,
            export::review_configuration(&app.selected(), &app.project.settings)
        );
        assert_eq!(
            app.checked_workflow_limit(),
            2,
            "A decision cannot waive image QA"
        );
        app.fixture_prepared(0, qa);
        let local = app.local_review();
        app.focus_problem(&local.decisions[0]);
        app.resolve_pixel_problem(true);
        assert_eq!(app.project.pages[0].pixel_cleanups.len(), 1);
        assert!(app.project.pages[0].pixel_cleanups[0].keep);
        app.undo();
        assert_eq!(app.project.pages[0].pixel_cleanups.len(), 1);
        assert!(!app.project.pages[0].pixel_cleanups[0].keep);
    }
}

#[test]
fn review_source_is_read_only_after_tool_removal_and_only_the_pending_box_is_highlighted() {
    let (ctx, mut app, _, _) = fixture(1);
    app.project.pages[0]
        .regions
        .push(region(Kind::Tag, "PT-101"));
    let before = serde_json::to_vec(&app.project.pages).unwrap();
    let point = Pos2::new(160., 186.);
    for pressed in [true, false] {
        original_frame(
            &ctx,
            &mut app,
            regression::ux_pointer_events(point, pressed),
        );
    }
    assert!(app.review.workspace.draft.is_none() && app.review.highlighted_bbox.is_none());
    app.focus_region(0, 0);
    let shapes = original_frame(&ctx, &mut app, vec![]);
    assert!(!shapes.is_empty());
    assert_eq!(
        before,
        serde_json::to_vec(&app.project.pages).unwrap(),
        "UI highlight is not image or analysis data"
    );
}

#[test]
fn t21_pipeline_upgrade_revalidates_legacy_analysis_and_keeps_manual_regions() {
    let (_, mut app, _work, _out) = fixture(1);
    let mut tag = region(Kind::Tag, "PT-101");
    tag.manual = true;
    let mut protection = region(Kind::Protect, "");
    protection.manual = true;
    let expected = vec![tag, protection];
    let page = &mut app.project.pages[0];
    page.regions = expected.clone();
    page.pipeline_version = 17;
    let crop = page.crop;
    page.normalize_loaded_session();
    assert!(!page.analyzed && page.needs_ocr());
    assert_eq!(page.crop, crop);
    assert_eq!(page.regions, expected);
}

#[test]
fn validation_after_external_source_change_cannot_advance_or_override_the_review() {
    let (_, mut app, _, _out) = fixture(1);
    let pages = app.selected();
    let configuration = export::review_configuration(&pages, &app.project.settings);
    let revision = app.project.content_rev;
    app.flow.validation_request = Some(revision);
    app.review.workspace.validation_job = Some(revision);
    app.worker.busy = true;
    std::fs::write(app.project.pages[0].source.path(), b"replacement file").unwrap();
    app.receive_validation(
        revision,
        Ok(worker::ValidatedReview {
            pages,
            issues: Vec::new(),
            configuration,
        }),
    );
    assert!(!app.worker.busy && app.flow.validation_request.is_none());
    assert!(app.flow.review_validation.is_none());
    assert_eq!(app.flow.step, 2);
    assert!(app.workflow_limit() < 3);
}

// Real pointer events exercise both choices and the validation boundary.
fn click_review(ctx: &egui::Context, app: &mut App, text: &str) {
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = frame(ctx, app, vec![]);
    }
    let targets = regression::ux_text_centers(&shapes, text);
    assert_eq!(targets.len(), 1, "expected one control for {text}");
    for pressed in [true, false] {
        frame(ctx, app, regression::ux_pointer_events(targets[0], pressed));
    }
}

#[test]
fn review_clicks_preserve_identity_and_require_current_validation() {
    crate::localization::set_language(Language::Portuguese);
    for keep in [true, false] {
        let (ctx, mut app, _work, _out) = fixture(1);
        let mut r = region(Kind::Value, "12.5");
        r.review_choice = Some(ReviewChoice::Pending);
        r.removal_requested = true;
        let mut unit = region(Kind::Unit, "barg");
        unit.rect.x = 0.51;
        let uid = r.uid;
        let original = vec![r, unit.clone()];
        app.project.pages[0].regions = original.clone();
        app.fixture_prepared(0, qa());
        let mut old = worker::PreparedValidation {
            page_id: 0,
            configuration: export::review_configuration(&app.selected(), &app.project.settings),
            qa: qa(),
        };
        let first = app.review_problems(false).remove(0);
        app.focus_problem(&first);
        click_review(
            &ctx,
            &mut app,
            if keep {
                "Manter na imagem"
            } else {
                "Remover da imagem"
            },
        );
        assert!(app.review.workspace.draft.is_none());
        assert!(app.flow.review_validation.is_none());
        let page = &app.project.pages[0];
        let value = &page.regions[0];
        assert_eq!(value.uid, uid);
        assert_eq!(value.remove, !keep);
        assert_eq!(
            value.review_choice,
            Some(if keep {
                ReviewChoice::Keep
            } else {
                ReviewChoice::Remove
            })
        );
        assert_eq!(page.regions[1], unit);
        assert!(worker::regional_issues(page, &app.project.settings).is_empty());
        let validate = |cache| {
            worker::validate_review(
                app.selected(),
                &app.project.settings,
                &Default::default(),
                vec![cache],
                |_, _, _| {},
            )
        };
        assert!(validate(old.clone()).is_err(), "stale proof must not pass");
        old.configuration = export::review_configuration(&app.selected(), &app.project.settings);
        assert!(validate(old).unwrap().issues.is_empty());
        app.undo();
        assert_eq!(app.project.pages[0].regions, original);
    }
}

#[test]
fn review_blocker_navigates_to_unsafe_removal_and_keep_needs_no_fake_ocr() {
    crate::localization::set_language(Language::Portuguese);
    let (ctx, mut app, work, _out) = fixture(2);
    let mut r = region(Kind::Value, "12 barg");
    r.remove = true;
    r.removal_requested = true;
    r.review_choice = Some(ReviewChoice::Remove);
    r.numeric_only = false;
    let uid = r.uid;
    app.project.pages[1].regions = vec![r];
    app.fixture_prepared(1, qa());
    assert!(!export::validate_for_export(&app.selected(), &app.project.settings).is_empty());
    assert_eq!(app.advance_label(), "Revisar bloqueio");
    app.advance_workflow();
    assert_eq!(app.flow.step, 2);
    assert_eq!(app.selection.focus, Some(1));
    assert_eq!(app.review.workspace.draft.as_ref().unwrap().base.uid, uid);
    assert!(!app.commit_review_choice(Some(ReviewChoice::Remove)));
    assert!(work
        .try_iter()
        .all(|(_, task)| !matches!(task, Task::ValidateReview(..) | Task::Export(..))));
    click_review(&ctx, &mut app, "Manter na imagem");
    let saved = &app.project.pages[1].regions[0];
    assert_eq!(saved.text, "12 barg");
    assert_eq!(saved.review_choice, Some(ReviewChoice::Keep));
    assert!(!saved.numeric_only && !saved.remove && !saved.removal_requested);
    assert!(app.project.pages[1].readout_links.is_empty());
    assert!(app.removal_blocker().is_none());
    assert!(export::validate_for_export(&app.selected(), &app.project.settings).is_empty());
    app.undo();
    assert!(!export::validate_for_export(&app.selected(), &app.project.settings).is_empty());
}

#[test]
fn recent_source_stamps_cannot_authorize_a_persistent_workflow_memo() {
    let (_, app, _, _) = fixture(1);
    assert!(
        app.workflow_key().is_none(),
        "Freshly written metadata is not a stable cache identity"
    );
    std::fs::remove_file(app.project.pages[0].source.path()).unwrap();
    assert!(
        app.workflow_key().is_none(),
        "Unavailable sources never yield a cache identity"
    );
}
