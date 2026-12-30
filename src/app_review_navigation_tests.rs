//! The review list is local, while the audit keeps every recorded cause.
use super::*;

fn fixture(n: usize) -> (egui::Context, App) {
    crate::localization::set_language(Language::Portuguese);
    let ctx = egui::Context::default();
    let (mut app, _out, _work) = regression::app(&ctx);
    let source = regression::source(&format!("review-navigation-{n}"));
    app.shell.demo_temp_paths.push(source.path().to_path_buf());
    let mut page = Page::new(0, "Screen".into(), source);
    page.selected = true;
    page.analyzed = true;
    page.analysis_recognition = Some(crate::ocr::recognition_identity());
    page.analysis_source_version = page.source.version().ok();
    page.analysis_crop = Some(page.crop);
    page.confirm_crop();
    for i in 0..n {
        page.regions.push(Region {
            uid: new_region_id(),
            kind: Kind::Label,
            text: format!("TEST-{i}"),
            rect: BoxN {
                x: 0.1 + i as f32 * 0.25,
                y: 0.2,
                w: 0.2,
                h: 0.04,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: Some(ReviewChoice::Pending),
        });
    }
    app.project.pages = vec![page];
    app.selection.focus = Some(0);
    app.flow.step = 2;
    app.flow.reached = 2;
    app.flow.preparation.dirty = false;
    let mut qa = crate::experion_theme::run_qa_gate(
        &image::RgbImage::from_pixel(1, 1, image::Rgb([192; 3])),
        (1, 1),
        0,
    );
    qa.passed = false;
    qa.reasons = vec!["leituras numéricas sem confirmação: 2".into()];
    app.fixture_prepared(0, qa);
    (ctx, app)
}

fn draw(ctx: &egui::Context, app: &mut App) -> Vec<egui::epaint::ClippedShape> {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(300., 950.))),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.review_controls(ui));
        },
    )
    .shapes
}

#[test]
fn global_warning_is_visible_but_never_opens_a_decision() {
    let (ctx, mut app) = fixture(0);
    let shapes = draw(&ctx, &mut app);
    for text in ["1 aviso técnico", "leituras numéricas sem confirmação: 2"] {
        assert_eq!(regression::ux_text_centers(&shapes, text).len(), 1);
    }
    for text in [
        "Anterior",
        "Próxima",
        "Corrigir análise",
        "Remover da imagem",
        "Manter na imagem",
    ] {
        assert!(regression::ux_text_centers(&shapes, text).is_empty());
    }
    assert!(!app.queue_contains_rows());
    app.next_review_problem(true);
    assert!(app.review.workspace.problem.is_none());
    assert!(app.review.workspace.draft.is_none());
}

#[test]
fn single_decision_and_unrelated_warning_have_no_navigation() {
    let (ctx, mut app) = fixture(1);
    let local = app.local_review();
    assert_eq!((local.decisions.len(), local.notices.len()), (1, 1));
    let shapes = draw(&ctx, &mut app);
    for text in ["1 decisão", "1 aviso técnico", "Avisos técnicos"] {
        assert_eq!(regression::ux_text_centers(&shapes, text).len(), 1);
    }
    for text in ["Anterior", "Próxima"] {
        assert!(regression::ux_text_centers(&shapes, text).is_empty());
    }
}

#[test]
fn local_decisions_stop_at_both_ends_and_leave_technical_notices_alone() {
    let (ctx, mut app) = fixture(2);
    let local = app.local_review();
    assert_eq!((local.decisions.len(), local.notices.len()), (2, 1));
    let shapes = draw(&ctx, &mut app);
    let count = regression::ux_text_centers(&shapes, "2 decisões")[0];
    let next = regression::ux_text_centers(&shapes, "Próxima")[0];
    assert!(count.y < next.y);
    assert!(regression::ux_text_centers(&shapes, "Anterior").is_empty());
    app.next_review_problem(true);
    app.next_review_problem(false);
    assert_eq!(app.review_problem_position(&local.decisions), Some(0));
    app.next_review_problem(true);
    app.next_review_problem(true);
    assert_eq!(app.review_problem_position(&local.decisions), Some(1));
    let shapes = draw(&ctx, &mut app);
    assert!(regression::ux_text_centers(&shapes, "Próxima").is_empty());
    assert_eq!(regression::ux_text_centers(&shapes, "Anterior").len(), 1);
    app.close_review_editor();
    app.switch_review_list(true);
    app.next_review_problem(true);
    assert!(app.review.workspace.draft.is_none());
    let shapes = draw(&ctx, &mut app);
    assert_eq!(
        regression::ux_text_centers(&shapes, "Voltar às pendências").len(),
        1
    );
    assert!(regression::ux_text_centers(&shapes, "1 aviso técnico").is_empty());
}
