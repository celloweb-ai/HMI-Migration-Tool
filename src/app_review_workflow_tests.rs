//! Regressions for the review flow, including the real egui layout and key dispatch.
use super::*;

#[test]
fn review_shows_the_target_and_both_effects_before_any_decision() {
    let (ctx, mut app, _work, _out) = fixture(1);
    let mut item = region(Kind::Value, "140.00");
    item.review_choice = Some(ReviewChoice::Pending);
    item.removal_requested = true;
    app.project.pages[0].regions.push(item);
    app.fixture_prepared(0, qa());
    app.open_region_draft(0, 0);
    let shapes = frame(&ctx, &mut app, vec![]);
    let mut last = 0.;
    for text in [
        "O que fazer com o destaque?",
        "“140.00”",
        "Manter na imagem",
        "O conteúdo inteiro fica visível.",
        "Remover da imagem",
        "Sai só o número. A unidade fica.",
        "A original não muda. Ctrl+Z desfaz.",
    ] {
        let positions = regression::ux_text_centers(&shapes, text);
        assert_eq!(positions.len(), 1, "{text}");
        assert!(positions[0].y > last, "{text}");
        last = positions[0].y;
    }
    assert!(app.history.undo.is_empty());
}

#[test]
fn leaving_an_edit_makes_the_image_change_explicit() {
    for (kind, text, action) in [
        (Kind::Value, "10", "Remover e prosseguir"),
        (Kind::Value, "10 barg", "Salvar como pendente e prosseguir"),
        (Kind::Label, "VALVE", "Manter e prosseguir"),
    ] {
        let (ctx, mut app, _work, _out) = fixture(1);
        existing_draft(&mut app, 0, kind, "11");
        app.review.workspace.draft.as_mut().unwrap().value.text = text.into();
        app.draft_changed();
        assert!(app.guard_review(Action::CloseEditor));
        let mut show = || {
            ctx.run(Default::default(), |ctx| app.review_draft_modal(ctx))
                .shapes
        };
        show();
        let shapes = show();
        assert_eq!(regression::ux_text_centers(&shapes, action).len(), 1);
        assert!(regression::ux_text_centers(&shapes, "Aplicar e prosseguir").is_empty());
        assert!(app.review_draft_dirty());
    }
}

#[test]
fn audit4111_settled_choice_offers_only_the_opposite_action() {
    for (remove, result, action, redundant) in [
        (
            true,
            "Remoção automática aplicada.",
            "Manter na imagem",
            "Remover da imagem",
        ),
        (
            false,
            "Preservação confirmada na revisão.",
            "Remover da imagem",
            "Manter na imagem",
        ),
    ] {
        let (ctx, mut app, _work, _out) = fixture(1);
        let mut reading = region(Kind::Value, "68.2");
        reading.numeric_only = true;
        reading.remove = remove;
        reading.manual = !remove;
        reading.removal_requested = remove;
        reading.review_choice = Some(if remove {
            ReviewChoice::Remove
        } else {
            ReviewChoice::Keep
        });
        app.project.pages[0].regions = vec![reading];
        app.fixture_prepared(0, qa());
        app.open_region_draft(0, 0);
        let shapes = frame(&ctx, &mut app, vec![]);
        for title in [result, action] {
            assert_eq!(
                regression::ux_text_centers(&shapes, title).len(),
                1,
                "{title}"
            );
        }
        assert!(regression::ux_text_centers(&shapes, redundant).is_empty());
        assert_eq!(
            app.workflow_instruction(),
            "Confira o elemento destacado na imagem original."
        );
        assert!(app.history.undo.is_empty());
    }
}

#[test]
fn audit4111_station_candidate_does_not_commit_or_discard_rule() {
    let (_ctx, mut app, _work, _out) = fixture(2);
    for page in &mut app.project.pages {
        page.regions.push(region(Kind::Label, "SHOW DETAIL"));
    }
    let old = app.project.settings.clone();
    for apply in [false, true] {
        app.open_review_pane(Pane::Rules);
        let d = app.review.workspace.adjustment.as_mut().unwrap();
        d.rules_text = "SHOW *".into();
        d.value.interactive_controls =
            crate::experion_theme::validate_control_rules(&d.rules_text).unwrap();
        let settings = d.value.clone();
        let key = app.rule_preview_key(&settings);
        app.review.workspace.rule_preview = Some((
            key,
            app.project
                .pages
                .iter()
                .map(|p| (p.id, vec![p.regions[0].uid]))
                .collect(),
        ));
        for page in [1, 0] {
            app.inspect_rule_candidate(page, 0);
            assert_eq!(app.selection.focus, Some(page));
            assert_eq!(app.review.highlighted_bbox, Some(rect()));
            assert!(app.review.workspace.pending.is_none());
            assert!(app.review_draft_dirty() && app.review.workspace.pane == Pane::Rules);
            assert_eq!(app.project.settings, old);
            assert!(app.history.undo.is_empty());
        }
        if apply {
            assert!(app.apply_adjustment());
            assert_eq!(app.project.settings, settings);
            assert_eq!(app.history.undo.len(), 1);
        } else {
            app.discard_review_drafts();
            assert_eq!(app.project.settings, old);
        }
        assert!(!app.review_draft_dirty() && app.review.highlighted_bbox.is_none());
    }
}

#[test]
fn audit4111_history_dialog_does_not_offer_to_overwrite_the_redo_stack() {
    for redo in [false, true] {
        let (ctx, mut app, _work, _out) = fixture(1);
        app.snapshot();
        app.project.settings.background = Some([160; 3]);
        if redo {
            app.undo();
        }
        existing_draft(&mut app, 0, Kind::Label, "STATIC");
        app.review.workspace.draft.as_mut().unwrap().value.text = "EDIT".into();
        app.draft_changed();
        if redo {
            app.redo();
        } else {
            app.undo();
        }
        assert!(app.review.workspace.pending.is_some());
        let mut show = || {
            ctx.run(Default::default(), |ctx| app.review_draft_modal(ctx))
                .shapes
        };
        show();
        let shapes = show();
        let choice = if redo {
            "Descartar edição e refazer"
        } else {
            "Descartar edição e desfazer"
        };
        for title in [choice, "Continuar editando"] {
            assert_eq!(
                regression::ux_text_centers(&shapes, title).len(),
                1,
                "{title}"
            );
        }
        assert!(regression::ux_text_centers(&shapes, "Aplicar e prosseguir").is_empty());
        assert!(app.review_draft_dirty());
    }
}

#[test]
fn audit4111_resume_focus() {
    let (ctx, mut app, _work, _out) = fixture(4);
    crate::localization::set_language(Language::Portuguese);
    for (i, p) in app.project.pages.iter_mut().enumerate() {
        p.selected = matches!(i, 1 | 3);
    }
    let path = crate::preferences::unique_temp_path(
        &app.project.pages[0]
            .source
            .path()
            .with_extension("pivision"),
    );
    app.shell.demo_temp_paths.push(path.clone());
    crate::session::write_session_with_workflow(
        &path,
        &app.project.pages,
        &app.project.settings,
        Some(app.workflow()),
    )
    .unwrap();
    assert!(app
        .open_session(path.clone(), app_session::ReplaceDecision::Discard)
        .unwrap());
    assert_eq!(app.flow.step, 2);
    assert_eq!(app.selection.focus, Some(1));
    assert_eq!(app.selected_page_ids(), [1, 3]);
    let shapes = frame(&ctx, &mut app, vec![]);
    assert!(regression::ux_text_centers(&shapes, "Selecione uma tela para revisar.").is_empty());
    app.configure_start(None, Some(path));
    assert_eq!(app.selection.focus, Some(1));
    assert_eq!(app.flow.step, 2);
}

#[test]
fn audit4111_paused_advance() {
    for count in [1, 3] {
        let (ctx, mut app, work, _out) = fixture(count);
        app.reset_review_presentation();
        app.fixture_pending(0, Some(worker::AnalysisPhase::Recognizing));
        app.cancel_analysis();
        assert!(app.preparation_paused() && app.review.workspace.collapsed);
        assert_eq!(app.advance_label(), "Retomar preparação");
        assert!(!app.workflow_instruction().contains("Aguarde"));
        app.advance_workflow();
        for _ in 0..3 {
            app.receive(&ctx);
        }
        let resumed: Vec<_> = work
            .try_iter()
            .filter_map(|(_, task)| match task {
                Task::PreparePage(job) => Some(job.page.id),
                Task::ValidateReview(..) => {
                    panic!("No validation until the paused screen is ready")
                }
                _ => None,
            })
            .collect();
        assert_eq!(resumed, [0]);
        assert!(!app.preparation_paused() && !app.validation_waiting());
        assert_eq!(app.advance_label(), "Validar após a preparação");
        assert_eq!(app.flow.step, 2);
    }
}

#[test]
fn audit4111_invalid_rule_during_validation() {
    let (ctx, mut app, work, out) = fixture(1);
    app.advance_workflow();
    let (pages, settings, rev, cached) = work
        .try_iter()
        .find_map(|(_, t)| match t {
            Task::ValidateReview(p, s, r, c) => Some((p, s, r, c)),
            _ => None,
        })
        .unwrap();
    app.open_review_pane(Pane::Rules);
    app.review.workspace.adjustment.as_mut().unwrap().rules_text = "*".into();
    assert!(app.review_draft_dirty());
    let validation = worker::validate_review(
        pages,
        &settings,
        &AtomicBool::new(false),
        cached,
        |_, _, _| {},
    )
    .unwrap();
    out.send((
        app.worker.project_generation,
        Message::ReviewValidated(rev, Ok(validation)),
    ))
    .unwrap();
    app.receive(&ctx);
    assert!(app.flow.review_validation.is_none());
    assert!(!app.worker.busy && !app.validation_waiting());
    assert!(app.review.workspace.validation_job.is_none());
    click_review(&ctx, &mut app, "Descartar prévia");
    assert!(!app.review_draft_dirty());
    app.advance_workflow();
    assert!(work
        .try_iter()
        .any(|(_, t)| matches!(t, Task::ValidateReview(..))));
    // An unrelated response cannot consume the newer request.
    app.receive_validation(rev.wrapping_add(1), Err("stale".into()));
    assert!(app.worker.busy && app.validation_waiting());
    assert_eq!(app.flow.validation_request, Some(rev));
}

fn missing_link(app: &mut App) {
    app.project.pages[0]
        .readout_links
        .push(crate::review::ReadoutLink {
            value: rect(),
            value_uid: Some(new_region_id()),
            tag_uid: None,
            tag: None,
            unit_uid: None,
            unit: None,
            role: crate::review::ReadoutRole::Sp,
        });
}

fn pending_label(name: &str) -> Region {
    let mut label = region(Kind::Label, name);
    label.review_choice = Some(ReviewChoice::Pending);
    label
}

#[test]
fn audit4111_missing_link_after_edit() {
    let (ctx, mut app, _work, _out) = fixture(1);
    app.project.pages[0].regions.push(pending_label("test"));
    missing_link(&mut app);
    assert_eq!(app.local_review().decisions.len(), 2);
    app.next_review_problem(true);
    app.review.workspace.draft.as_mut().unwrap().value.text = "label".into();
    app.draft_changed();
    app.next_review_problem(true);
    let action = app.review.workspace.pending.clone().unwrap();
    assert!(matches!(action, Action::Problem(_)));
    assert!(app.apply_region_draft() && app.apply_adjustment());
    app.review.workspace.pending = None;
    app.perform_review_action(action, &ctx);
    let rows = app.local_review().decisions.clone();
    assert_eq!(rows.len(), 1);
    assert!(app.can_discard_missing_link(&rows[0]));
    assert_eq!(app.review_problem_position(&rows), Some(0));
}

#[test]
fn audit4111_wrong_list_hides_action() {
    for (pane, all) in [(Pane::Queue, true), (Pane::Tags, false)] {
        let (ctx, mut app, _work, _out) = fixture(1);
        missing_link(&mut app);
        app.review.elements.all = all;
        app.open_review_pane(pane);
        let p = app.review_problems(true).remove(0);
        app.remember_review_context();
        app.focus_problem(&p);
        assert!(app.can_discard_missing_link(&p));
        let shapes = frame(&ctx, &mut app, vec![]);
        assert_eq!(
            regression::ux_text_centers(&shapes, "Descartar vínculo sem leitura").len(),
            1
        );
        app.return_to_review_context();
        assert_eq!(app.review.elements.all, all);
        assert!(app.review.workspace.pane == pane);
    }
}

fn alt_key(ctx: &egui::Context, app: &mut App, key: egui::Key) {
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(380., 740.))),
            events: vec![key_event(key, egui::Modifiers::ALT)],
            modifiers: egui::Modifiers::ALT,
            ..Default::default()
        },
        |ctx| {
            app.element_shortcuts(ctx);
            egui::CentralPanel::default().show(ctx, |ui| app.review_controls(ui));
        },
    );
}

#[test]
fn audit4111_alt_down_editor() {
    let (ctx, mut app, _work, _out) = fixture(1);
    app.project.pages[0].regions = vec![pending_label("A-1234"), pending_label("B-2345")];
    app.next_review_problem(true);
    frame(&ctx, &mut app, vec![]);
    let rows = app.local_review().decisions.clone();
    assert_eq!(app.review_problem_position(&rows), Some(0));
    alt_key(&ctx, &mut app, egui::Key::ArrowDown);
    assert_eq!(app.review_problem_position(&rows), Some(1));
    alt_key(&ctx, &mut app, egui::Key::ArrowUp);
    assert_eq!(app.review_problem_position(&rows), Some(0));
    app.review.workspace.draft.as_mut().unwrap().value.text = "EDIT".into();
    app.draft_changed();
    alt_key(&ctx, &mut app, egui::Key::ArrowDown);
    assert_eq!(app.review_problem_position(&rows), Some(0));
    assert!(app.review.workspace.pending.is_some() && app.review_draft_dirty());
}

#[test]
fn audit4111_inventory_virtualization() {
    for count in [50, 500] {
        for scale in [1., 1.25, 1.5] {
            let (ctx, mut app, _work, _out) = fixture(1);
            ctx.set_pixels_per_point(scale);
            app.project.pages[0].regions = (0..count)
                .map(|n| region(Kind::Label, &format!("ROW-{n}")))
                .collect();
            app.review.elements.all = true;
            let center = |shapes: &[egui::epaint::ClippedShape], n| {
                regression::ux_text_centers(
                    shapes,
                    &format!("{} · ROW-{n}", tr(Kind::Label.name())),
                )[0]
            };
            let shapes = frame(&ctx, &mut app, vec![]);
            let stride = center(&shapes, 1).y - center(&shapes, 0).y;
            let expected = 68. + ctx.style().spacing.item_spacing.y;
            assert!(
                (stride - expected).abs() < 1.0,
                "rendered {stride} virtual {expected} at {scale}"
            );
            for row in [count - 1, 0] {
                app.open_region_draft(0, row);
                app.close_review_editor();
                let shapes = frame(&ctx, &mut app, vec![]);
                let y = center(&shapes, row).y;
                assert!((0.0..740.).contains(&y), "row {row} hidden at {y}");
            }
        }
    }
}
