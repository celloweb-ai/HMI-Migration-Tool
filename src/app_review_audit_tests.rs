//! End-to-end regressions for the review findings after 4.1.12.
use super::*;

fn pending(text: &str) -> Region {
    let mut r = region(Kind::Value, text);
    r.review_choice = Some(ReviewChoice::Pending);
    r.removal_requested = true;
    r
}

#[test]
fn a_text_correction_cannot_turn_a_compound_reading_into_full_box_removal() {
    for original in ["12 barg", "12.1%", "140.00 A"] {
        let (_, mut app, _work, _out) = fixture(1);
        let r = pending(original);
        app.project.pages[0].regions.push(r.clone());
        app.fixture_prepared(0, qa());
        app.open_region_draft(0, 0);
        let draft = app.review.workspace.draft.as_mut().unwrap();
        draft.value.text = "12".into();
        draft.value.numeric_only = false;
        draft.value.number_bbox = None;
        app.draft_changed();
        for action in [Some(ReviewChoice::Remove), None, Some(ReviewChoice::Keep)] {
            assert!(!app.commit_review_choice(action), "{original} / {action:?}");
            assert_eq!(app.project.pages[0].regions[0], r);
            assert!(app.history.undo.is_empty());
        }
    }
}

#[test]
fn compound_kept_can_be_split_again_and_preserved_unit_needs_no_reconfirmation() {
    crate::localization::set_language(Language::Portuguese);
    let (ctx, mut app, _work, _out) = fixture(1);
    app.project.pages[0].regions.push(pending("12 barg"));
    app.fixture_prepared(0, qa());
    app.open_region_draft(0, 0);
    click_review(&ctx, &mut app, "Manter na imagem");
    app.fixture_prepared(0, qa());
    app.open_region_draft(0, 0);
    let shapes = frame(&ctx, &mut app, vec![]);
    assert_eq!(
        regression::ux_text_centers(&shapes, "Separar valor e unidade").len(),
        1
    );
    let (ctx, mut app, _work, _out) = fixture(1);
    app.project.pages[0]
        .regions
        .push(region(Kind::Unit, "barg"));
    app.fixture_prepared(0, qa());
    app.open_region_draft(0, 0);
    let shapes = frame(&ctx, &mut app, vec![]);
    assert_eq!(
        regression::ux_text_centers(&shapes, "Elemento preservado automaticamente.").len(),
        1
    );
    assert!(regression::ux_text_centers(&shapes, "Manter na imagem").is_empty());
    assert!(app.history.undo.is_empty());
}

#[test]
fn return_does_not_resurrect_a_deselected_screen() {
    let (_, mut app, _work, _out) = fixture(2);
    app.remember_review_context();
    app.set_focus(1);
    app.project.pages[0].selected = false;
    app.return_to_review_context();
    assert_eq!(app.selection.focus, Some(1));
    assert!(app.review.workspace.returning.is_none());
}

#[test]
fn all_confirmed_damages_are_reachable_and_cannot_be_dismissed_as_pixels() {
    crate::localization::set_language(Language::Portuguese);
    let (ctx, mut app, _work, _out) = fixture(1);
    let mut damaged = qa();
    damaged.passed = false;
    damaged.damaged_static_edge_pixels = 2;
    damaged
        .reasons
        .push("pixels de contorno estático alterados: 2".into());
    let boxes = [rect(), BoxN { x: 0.65, ..rect() }];
    for rect in boxes {
        damaged
            .pixel_findings
            .push(crate::experion_theme::PixelFinding {
                component: None,
                reason: "pixels de contorno estático alterados".into(),
                rect,
                pixels: 1,
            });
    }
    app.fixture_prepared(0, damaged);
    let local = app.local_review();
    assert_eq!(local.decisions.len(), 2);
    for rect in boxes {
        app.next_review_problem(true);
        assert_eq!(app.review.highlighted_bbox, Some(rect));
        assert!(app.review.workspace.pixel_problem.is_none());
        let shapes = frame(&ctx, &mut app, vec![]);
        assert_eq!(
            regression::ux_text_centers(&shapes, "Bloqueio de integridade").len(),
            1
        );
        for action in ["Manter na imagem", "Remover da imagem"] {
            assert!(regression::ux_text_centers(&shapes, action).is_empty());
        }
    }
    click_review(&ctx, &mut app, "Conferir recorte");
    assert_eq!(app.flow.step, 1);
    assert!(app.history.undo.is_empty());
}

#[test]
fn queue_focus_allows_application_undo_after_deciding() {
    crate::localization::set_language(Language::Portuguese);
    let (ctx, mut app, _work, _out) = fixture(1);
    app.project.pages[0].regions.push(pending("12 barg"));
    app.fixture_prepared(0, qa());
    app.open_region_draft(0, 0);
    click_review(&ctx, &mut app, "Manter na imagem");
    app.fixture_prepared(0, qa());
    for _ in 0..2 {
        frame(&ctx, &mut app, vec![]);
    }
    assert!(ctx.wants_keyboard_input());
    assert_eq!(
        ctx.memory(|m| m.focused()),
        app.review.workspace.queue_focus
    );
    assert_eq!(app.history.undo.len(), 1);
    let mut test_frame = eframe::Frame::_new_kittest();
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1366., 820.))),
            events: vec![key_event(egui::Key::Z, egui::Modifiers::CTRL)],
            modifiers: egui::Modifiers::CTRL,
            ..Default::default()
        },
        |ctx| eframe::App::update(&mut app, ctx, &mut test_frame),
    );
    assert!(app.history.undo.is_empty());
    assert!(!app.project.pages[0].regions[0].manual);
}

#[test]
fn accesskit_exposes_queue_item_and_both_explicit_decisions() {
    use egui::accesskit::{Action, Role};
    crate::localization::set_language(Language::Portuguese);
    let (ctx, mut app, _work, _out) = fixture(1);
    ctx.enable_accesskit();
    app.project.pages[0].regions.push(pending("12.5"));
    app.fixture_prepared(0, qa());
    let tree = |app: &mut App| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(380., 740.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.review_controls(ui));
            },
        )
        .platform_output
        .accesskit_update
        .unwrap()
        .nodes
    };
    let queue = tree(&mut app);
    assert!(queue.iter().any(
        |(_, node)| node.label().is_some_and(|label| label.contains("12.5"))
            && node.supports_action(Action::Click)
    ));
    app.open_region_draft(0, 0);
    let editor = tree(&mut app);
    for action in ["Manter na imagem", "Remover da imagem"] {
        let node = &editor
            .iter()
            .find(|(_, n)| n.label() == Some(action))
            .expect("named decision in accessibility tree")
            .1;
        assert_eq!(node.role(), Role::Button);
        assert!(node.supports_action(Action::Click));
        assert!(!node.labelled_by().is_empty());
    }
}

#[test]
fn compact_editor_scrolls_without_pushing_actions_outside_the_panel() {
    for language in [Language::Portuguese, Language::English] {
        let (ctx, mut app, _work, _out) = fixture(1);
        app.shell.preferences.language = language;
        app.shell.preferences.apply(&ctx);
        app.project.pages[0].regions = vec![pending("12,5 bar"), pending("44,0 bar")];
        let problem = app.review_problems(true).remove(0);
        app.focus_problem(&problem);
        app.review.workspace.draft.as_mut().unwrap().value.text = "14,5 bar".into();
        app.draft_changed();
        for h in [450., 475., 520.] {
            for _ in 0..3 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(266., h))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let bounds = ui.available_rect_before_wrap();
                            app.review_controls(ui);
                            assert!(
                                ui.min_rect().bottom() <= bounds.bottom() + 1.,
                                "{:?} exceeds {:?}",
                                ui.min_rect(),
                                bounds
                            );
                        });
                    },
                );
            }
        }
    }
}

#[test]
fn queue_reuses_local_index_and_lays_out_only_visible_items() {
    let (ctx, mut app, _work, _out) = fixture(1);
    app.project.pages[0].regions = (0..500).map(|i| pending(&i.to_string())).collect();
    app.fixture_prepared(0, qa());
    app.begin_paint_checks();
    let local = app.local_review();
    assert_eq!(local.decisions.len(), 500);
    frame(&ctx, &mut app, vec![]);
    let index = Arc::clone(&app.review.elements.index);
    let shapes = frame(&ctx, &mut app, vec![]);
    assert!(Arc::ptr_eq(&local, &app.local_review()));
    assert!(Arc::ptr_eq(&index, &app.review.elements.index));
    assert!(
        shapes.len() < 500,
        "{} shapes for a small viewport",
        shapes.len()
    );
    assert_eq!(index.visible.len(), 500);
}
