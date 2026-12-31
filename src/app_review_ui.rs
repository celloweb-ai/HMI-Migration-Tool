//! Fixed header, one queue/editor body, and temporary contextual views.
use super::*;
use app_review_workspace::{Action, Pane};

#[cfg(test)]
#[path = "app_review_navigation_tests.rs"]
mod navigation_tests;

impl App {
    pub(super) fn review_preparing(&self) -> bool {
        // Stale QA or an edited region does not mean that a task is running.
        !self.preparation_paused()
            && self
                .project
                .pages
                .iter()
                .any(|p| p.selected && self.preparation_pending(p.id))
    }
    pub(super) fn review_footer_status(&mut self) -> String {
        if self.review_draft_dirty() {
            return tr("Edição em rascunho. Aplique ou descarte antes de prosseguir.");
        }
        if self.review.workspace.validation_job.is_some() {
            return tr("Validando a revisão vigente do lote.");
        }
        if self.preparation_paused() {
            return tr("As telas prontas serão reaproveitadas.");
        }
        if self.validation_waiting() {
            return tr("Aguardando a preparação para validar o lote.");
        }
        let problems = self.batch_problems();
        if problems.iter().any(|p| {
            matches!(
                p.origin,
                app_review_problems::Origin::Preparation | app_review_problems::Origin::Source
            )
        }) {
            return tr("Confira a origem e a preparação da tela indicada.");
        }
        if problems
            .iter()
            .any(|p| p.origin == app_review_problems::Origin::Integrity)
        {
            return tr("Confira a unidade ou o contorno afetado antes de exportar.");
        }
        if problems
            .iter()
            .any(|p| p.origin == app_review_problems::Origin::UnsafeRemoval)
        {
            return tr("Mantenha o elemento ou separe o valor da unidade para removê-lo.");
        }
        if self.review_preparing() {
            return tr("Você pode solicitar a validação agora ou aguardar o fim da preparação.");
        }
        if !problems.is_empty() {
            return tr("Há avisos na fila. Você pode exportar após a preparação.");
        }
        if self.workflow_limit() == 3 {
            tr("Revisão do lote aprovada.")
        } else {
            tr("Imagens preparadas. Confira o sinótico e valide o lote.")
        }
    }
    pub(super) fn queue_contains_rows(&mut self) -> bool {
        let Some(id) = self
            .selection
            .focus
            .filter(|&id| self.project.pages.get(id).is_some_and(|p| p.selected))
        else {
            return false;
        };
        if self.review.elements.all {
            let page = &self.project.pages[id];
            return page
                .regions
                .iter()
                .any(|r| r.rect.clipped_local(page.crop).is_some());
        }
        !self.local_review().decisions.is_empty() || self.recent_treatment(id).is_some()
    }
    fn recent_treatment(&self, id: usize) -> Option<usize> {
        let (_, uid) = self
            .review
            .workspace
            .last_treatment
            .filter(|(page, _)| *page == id)?;
        let page = self.project.pages.get(id)?;
        page.regions.iter().position(|r| {
            r.uid == uid
                && r.manual
                && r.rect.clipped_local(page.crop).is_some()
                && r.review_choice != Some(ReviewChoice::Pending)
        })
    }
    fn switch_review_list(&mut self, all: bool) {
        self.close_review_editor();
        self.review.elements.all = all;
        self.review.workspace.queue_position = 0;
        self.review.workspace.queue_anchor = None;
        self.review.workspace.list_scroll = 0.;
        self.review.workspace.restore_scroll = true;
    }
    pub(super) fn review_controls(&mut self, ui: &mut egui::Ui) {
        ui.visuals_mut().hyperlink_color = palette().accent;
        let Some(id) = self
            .selection
            .focus
            .filter(|&id| self.project.pages.get(id).is_some_and(|p| p.selected))
        else {
            ui.label(tr("Selecione uma tela para revisar."));
            return;
        };
        self.element_states();
        self.review_header(ui);
        if self.selection.focus != Some(id) {
            return;
        }
        ui.separator();
        if self.review.workspace.pane != Pane::Queue {
            self.review_temporary_pane(ui);
            return;
        }
        let local = self.local_review();
        let current = self.review_problem_position(&local.decisions);
        let editing = self.review.workspace.draft.is_some();
        if self.review.elements.all {
            if editing {
                self.review_region_editor(ui);
                return;
            }
            ui.label(RichText::new(tr("Elementos detectados")).strong());
            if ui.link(tr("Voltar às pendências")).clicked() {
                self.switch_review_list(false);
                return;
            }
            ui.label(tr("Selecione uma região para conferir sua análise."));
            self.review_queue(ui, local);
            return;
        }
        // A direct selection in the image may have no pending decision.
        if editing && current.is_none() {
            self.review_region_editor(ui);
            return;
        }
        let n = local.decisions.len();
        let warnings = local.notices.len();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Pendências desta tela")).strong());
            if n > 0 {
                let count = match (current, n) {
                    (Some(i), 2..) => tr(format!("Decisão {} de {}", i + 1, n)),
                    (_, 1) => tr("1 decisão"),
                    _ => tr(format!("{} decisões", n)),
                };
                ui.label(RichText::new(count).strong().color(palette().accent));
            }
            if warnings > 0 && !editing {
                let count = if warnings == 1 {
                    tr("1 aviso técnico")
                } else {
                    tr(format!("{} avisos técnicos", warnings))
                };
                ui.label(RichText::new(count).color(palette().warning));
            }
        });
        self.review_problem_navigation(ui, n, current);
        // Navigation can swap the draft or open an item without an editor.
        if self.review.workspace.draft.is_some() {
            self.review_region_editor(ui);
            return;
        }
        let selected = self
            .review_problem_position(&local.decisions)
            .and_then(|i| local.decisions.get(i));
        if let Some(blocker) =
            selected.filter(|p| p.origin == app_review_problems::Origin::Integrity)
        {
            ui.label(RichText::new(tr("Bloqueio de integridade")).strong());
            ui.label(tr(&blocker.message));
            ui.label(tr(
                "Confira o recorte e a imagem original. Volte à revisão para validar novamente.",
            ));
            if ui.soft_button(tr("Conferir recorte")).clicked() {
                self.go(1);
                return;
            }
        } else if let Some(problem) = selected.filter(|p| self.can_discard_missing_link(p)) {
            ui.label(tr("Confira o vínculo destacado na imagem original."));
            let discard = ui.soft_button(tr("Descartar vínculo sem leitura")).help_on_hover(tr(
                "Descarta apenas o vínculo selecionado cujo valor não foi reencontrado. Mantém as regiões e os outros vínculos. Ctrl+Z desfaz.",
            ));
            if discard.clicked() {
                self.discard_missing_link(problem);
                return;
            }
        } else if selected.is_some_and(|p| {
            self.review
                .workspace
                .pixel_problem
                .as_ref()
                .is_some_and(|active| {
                    p.page == active.page
                        && p.epoch == active.epoch
                        && p.rect == active.rect
                        && p.component.is_some()
                        && p.component == active.component
                        && p.message == active.message
                })
        }) {
            ui.label(tr("O resíduo selecionado pisca na imagem original."));
            let choice = app_review_editor::image_choice(
                ui,
                true,
                true,
                Some("O símbolo fixo fica visível."),
                Some("Limpa só o resíduo destacado."),
            );
            if choice == Some(ReviewChoice::Remove) {
                self.remove_pixel_problem();
                return;
            }
            if choice == Some(ReviewChoice::Keep) {
                self.resolve_pixel_problem(true);
                return;
            }
            ui.label(
                RichText::new(tr("A original não muda. Ctrl+Z desfaz."))
                    .small()
                    .color(palette().muted),
            );
        } else if n > 0 {
            ui.label(tr(
                "Selecione um item para conferir o destaque na imagem original.",
            ));
        } else if warnings > 0 {
            ui.label(tr(
                "Confira os avisos abaixo. Eles não exigem uma decisão sobre a imagem.",
            ));
        } else if self.recent_treatment(id).is_none() && self.preparation_ready(id) {
            ui.label(tr("Nenhuma decisão pendente."));
        }
        if ui.link(tr("Ver elementos detectados")).clicked() {
            self.switch_review_list(true);
            return;
        }
        self.review_queue(ui, local);
    }
    fn review_problem_navigation(
        &mut self,
        ui: &mut egui::Ui,
        count: usize,
        current: Option<usize>,
    ) {
        if count < 2 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if current.is_some_and(|index| index > 0)
                && ui
                    .soft_small_button(tr("Anterior"))
                    .help_on_hover(tr(
                        "Mostra a pendência anterior desta tela. Atalho: Alt+seta para cima.",
                    ))
                    .clicked()
            {
                self.next_review_problem(false);
            }
            if current.is_none_or(|index| index + 1 < count)
                && ui
                    .soft_small_button(tr("Próxima"))
                    .help_on_hover(tr(
                        "Mostra a próxima pendência desta tela. Atalho: Alt+seta para baixo.",
                    ))
                    .clicked()
            {
                self.next_review_problem(true);
            }
        });
    }
    fn review_header(&mut self, ui: &mut egui::Ui) {
        let ids: Vec<_> = self
            .project
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.selected)
            .map(|(i, _)| i)
            .collect();
        let Some(id) = self
            .selection
            .focus
            .filter(|i| *i < self.project.pages.len())
        else {
            ui.label(tr("Selecione uma tela para revisar."));
            return;
        };
        let Some(index) = ids.iter().position(|&i| i == id) else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            if index > 0 && ui.soft_small_button("‹").help_on_hover(tr(
                "Tela selecionada anterior. Page Up também navega quando nenhum campo está em edição.",
            )).clicked() {
                self.set_focus(ids[index - 1]);
            }
            ui.label(RichText::new(tr(format!("Tela {} de {}", index + 1, ids.len()))).strong());
            if index + 1 < ids.len() && ui.soft_small_button("›").help_on_hover(tr(
                "Próxima tela selecionada. Page Down também navega quando nenhum campo está em edição.",
            )).clicked() {
                self.set_focus(ids[index + 1]);
            }
            if ui.link(tr("Recolher revisão")).help_on_hover(tr(
                "Amplia a área das imagens. Mostrar revisão reabre este painel sem perder a posição ou as decisões.",
            )).clicked() {
                self.review.workspace.collapsed = true;
            }
        });
        if self.selection.focus != Some(id) {
            return;
        }
        let page_label = tr(&self.project.pages[id].label);
        ui.add(egui::Label::new(RichText::new(&page_label).strong()).truncate())
            .help_on_hover(page_label);
        if ids.len() > 1 || !self.preparation_ready(id) {
            ui.label(
                RichText::new(self.preparation_label(id))
                    .small()
                    .color(palette().muted),
            );
        }
        let editing = self.review_draft_dirty();
        let problems = self.batch_problems();
        let qa = self.prepared_quality(id);
        let no_warnings =
            !editing && qa.is_some_and(|q| q.passed) && !problems.iter().any(|p| p.page == id);
        let quality = if editing {
            "Prévia em edição · qualidade ainda não validada"
        } else if problems
            .iter()
            .any(|p| p.page == id && p.origin == app_review_problems::Origin::Integrity)
        {
            "Dano à imagem · exportação bloqueada"
        } else if problems
            .iter()
            .any(|p| p.page == id && p.origin == app_review_problems::Origin::UnsafeRemoval)
        {
            "Remoção bloqueada"
        } else if no_warnings {
            "Sem avisos automáticos nesta tela"
        } else if qa.is_some() {
            "Verificação de qualidade com avisos"
        } else if self.preparation_pending(id) {
            "Verificação de qualidade pendente"
        } else {
            "Qualidade desatualizada ou ainda não calculada"
        };
        ui.label(RichText::new(tr(quality)).color(if no_warnings {
            palette().emerald
        } else if qa.is_some() {
            palette().warning
        } else {
            palette().muted
        }));
        if ids.len() > 1
            && self.review.workspace.pane == Pane::Queue
            && self.review.workspace.draft.is_none()
        {
            let ready = self
                .review
                .workspace
                .problem_cache
                .as_ref()
                .map_or(0, |c| c.ready);
            ui.label(
                RichText::new(tr(format!("Lote · {} de {} preparadas", ready, ids.len())))
                    .small()
                    .color(palette().muted),
            );
            if ready < ids.len() {
                ui.add(egui::ProgressBar::new(ready as f32 / ids.len() as f32).desired_height(4.));
            }
            let external: std::collections::BTreeSet<_> = problems
                .iter()
                .filter(|p| p.page != id)
                .map(|p| p.page)
                .collect();
            if !external.is_empty() {
                ui.label(
                    RichText::new(tr(if external.len() == 1 {
                        "1 outra tela com avisos".to_owned()
                    } else {
                        format!("{} outras telas com avisos", external.len())
                    }))
                    .small()
                    .color(palette().warning),
                )
                .help_on_hover(tr(
                    "Use as setas de telas para conferir os outros sinóticos.",
                ));
            }
        }
        if self.review.workspace.returning.is_some()
            && ui
                .soft_small_button(tr("Retornar ao ponto anterior"))
                .clicked()
        {
            self.return_to_review_context();
        }
        if self.validation_waiting() && !self.preparation_paused() {
            ui.label(
                RichText::new(tr(
                    "Validação do lote solicitada · aguardando a revisão vigente",
                ))
                .strong(),
            );
        }
        if self.preparation_pending(id) && ui.soft_small_button(tr("Cancelar preparação")).clicked()
        {
            self.cancel_analysis();
        }
        if self.review.workspace.pane == Pane::Queue && self.review.workspace.draft.is_none() {
            ui.horizontal_wrapped(|ui| {
                if ui.link(tr("Ver tags")).clicked() {
                    self.open_review_pane(Pane::Tags);
                }
                if ui.link(tr("Ajustes do lote")).clicked() {
                    self.open_review_pane(Pane::Adjustments);
                }
            });
            if !self.project.settings.legacy_effects().is_empty() {
                ui.label(
                    RichText::new(tr("Ajustes legados ativos · consulte Ajustes do lote")).strong(),
                );
            }
        }
    }
    fn review_queue(&mut self, ui: &mut egui::Ui, local: Arc<app_review_problems::LocalReview>) {
        let Some(id) = self.selection.focus else {
            return;
        };
        let all = self.review.elements.all;
        let states = self.element_states();
        let page = &self.project.pages[id];
        let index = Arc::clone(&self.review.elements.index);
        let last = self.recent_treatment(id).filter(|&i| {
            !all && !local
                .decisions
                .iter()
                .any(|p| p.uid == Some(page.regions[i].uid))
        });
        let count = if all {
            index.visible.len()
        } else {
            local.decisions.len() + usize::from(last.is_some())
        };
        let current = self.review_problem_position(&local.decisions);
        let anchor = self
            .review
            .workspace
            .queue_anchor
            .and_then(|(page_id, uid)| {
                if page_id != id || !self.review.workspace.focus_queue {
                    return None;
                }
                if all {
                    index.visible.binary_search(index.uid.get(&uid)?).ok()
                } else {
                    local
                        .decisions
                        .iter()
                        .position(|p| p.uid == Some(uid))
                        .or_else(|| {
                            last.filter(|&i| page.regions[i].uid == uid)
                                .map(|_| local.decisions.len())
                        })
                }
            });
        let focus_row = anchor.unwrap_or(
            self.review
                .workspace
                .queue_position
                .min(count.saturating_sub(1)),
        );
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("review-queue-body", id, all))
            .auto_shrink([false, false]);
        if self.review.workspace.restore_scroll {
            scroll = scroll.vertical_scroll_offset(self.review.workspace.list_scroll);
            self.review.workspace.restore_scroll = false;
        }
        // Three wrapped lines, measured in the current font and scale. The
        // full cause is also available on hover and in the selected item.
        let font = egui::TextStyle::Button.resolve(ui.style());
        let height = (ui.text_style_height(&egui::TextStyle::Button) * 3.
            + 2. * ui.spacing().button_padding.y)
            .max(68.);
        if self.review.workspace.focus_queue {
            let stride = height + ui.spacing().item_spacing.y;
            let start = focus_row as f32 * stride;
            if start < self.review.workspace.list_scroll
                || start + stride > self.review.workspace.list_scroll + ui.available_height()
            {
                scroll = scroll.vertical_scroll_offset(start);
            }
        }
        let path = page.source.path().display().to_string();
        let lookup = index;
        let mut draw_row = |ui: &mut egui::Ui, row: usize| {
            let (index, problem) = if all {
                (Some(lookup.visible[row]), None)
            } else if let Some(problem) = local.decisions.get(row) {
                (
                    problem.uid.and_then(|uid| lookup.uid.get(&uid).copied()),
                    Some(problem),
                )
            } else {
                (last, None)
            };
            let region = index.map(|i| &self.project.pages[id].regions[i]);
            let uid = region.map(|r| r.uid);
            let selected = index.is_some_and(|i| Some(i) == self.review.selected_region)
                || !all && current == Some(row);
            let treated = problem.is_none()
                && region.is_some_and(|r| r.manual && !self.project.pages[id].ocr_reclassified(r))
                && index
                    .is_some_and(|i| states.get(i).is_some_and(|s| *s != ReviewChoice::Pending));
            let title = if let Some(r) = region {
                let tag = index
                    .filter(|_| !all)
                    .and_then(|i| lookup.tag_for[i])
                    .and_then(|i| self.project.pages[id].regions.get(i))
                    .map(|t| format!("{} ", t.text))
                    .unwrap_or_default();
                let label = format!("{} · {tag}{}", tr(r.kind.name()), r.text);
                if let Some(problem) = problem {
                    format!("{label}\n{}", tr(&problem.message))
                } else if self.project.pages[id].ocr_reclassified(r) {
                    format!("{}\n{label}", tr("Reclassificado pelo OCR"))
                } else if treated {
                    let outcome = tr(if r.remove {
                        "Retirada solicitada"
                    } else {
                        "Preservação confirmada"
                    });
                    format!("{} · {outcome}\n{label}", tr("Tratado"))
                } else {
                    label
                }
            } else if let Some(p) = problem {
                tr(&p.message)
            } else {
                return false;
            };
            let target = egui::Id::new(("review-row", id, uid, problem.map(|p| &p.message)));
            let color = if treated {
                palette().accent
            } else {
                palette().text
            };
            let mut label = egui::text::LayoutJob::simple(
                title.clone(),
                font.clone(),
                color,
                (ui.available_width() - 2. * ui.spacing().button_padding.x).max(1.),
            );
            label.wrap.max_rows = 3;
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(label));
            let button = egui::Button::new(galley)
                .selected(selected)
                .corner_radius(8.)
                .fill(if selected {
                    palette().active
                } else {
                    palette().panel
                })
                .stroke(Stroke::new(
                    if selected { 1.0_f32 } else { 0.7_f32 },
                    if selected {
                        palette().accent
                    } else {
                        palette().border
                    },
                ));
            let response = ui
                .push_id(target, |ui| {
                    ui.soft_add_sized([ui.available_width(), height], button)
                })
                .inner;
            if row == 0 && problem.is_some() && current.is_none() {
                ui_kit::prompt_action(ui, &response);
            }
            let help = if uid.is_some() {
                "Ver região na imagem original"
            } else if problem.is_some_and(|p| {
                matches!(p.origin, app_review_problems::Origin::MissingValue { .. })
            }) {
                "Confira o vínculo destacado na imagem original."
            } else {
                "Mostra o resíduo localizado pela qualidade, com destaque piscante na imagem original."
            };
            response
                .clone()
                .help_on_hover(format!("{title}\n{}", tr(help)));
            if self.review.workspace.focus_queue && row == focus_row {
                response.request_focus();
                response.scroll_to_me(None);
                self.review.workspace.queue_focus = Some(response.id);
                self.review.workspace.focus_queue = false;
            }
            if response.has_focus() {
                self.review.workspace.queue_focus = Some(response.id);
                self.review.elements.keyboard = true;
            }
            if response.clicked()
                || response.has_focus()
                    && ui.input(|i| i.modifiers.is_none() && i.key_pressed(egui::Key::Enter))
            {
                self.review.workspace.queue_position = row;
                if let Some(problem) = problem {
                    self.focus_problem(problem);
                } else if let Some(i) = index {
                    self.select_element(id, i);
                    self.views.comparison = false;
                }
                self.review.elements.keyboard = true;
            }
            self.review.workspace.draft.is_some()
        };
        let mut retry = false;
        let area = scroll.show_viewport(ui, |ui, viewport| {
            let stride = height + ui.spacing().item_spacing.y;
            let start = ((viewport.min.y / stride).floor() as usize).min(count);
            let end = ((viewport.max.y / stride).ceil() as usize + 1).min(count);
            ui.add_space(start as f32 * stride);
            ui.skip_ahead_auto_ids(start);
            for row in start..end {
                if draw_row(ui, row) {
                    return;
                }
            }
            ui.add_space(count.saturating_sub(end) as f32 * stride);
            if all {
                return;
            }
            if count > 0 && !local.notices.is_empty() {
                ui.separator();
                ui.label(RichText::new(tr("Avisos técnicos")).strong());
            }
            for notice in &local.notices {
                ui.label(tr(&notice.message));
                match notice.origin {
                    app_review_problems::Origin::Preparation => {
                        retry |= ui.soft_small_button(tr("Tentar novamente")).clicked();
                    }
                    app_review_problems::Origin::Source => {
                        ui.add(egui::Label::new(&path).truncate())
                            .help_on_hover(&path);
                    }
                    _ => {}
                }
            }
        });
        self.review.workspace.list_scroll = area.state.offset.y;
        if retry {
            self.retry_preparation(id);
        }
    }
    pub(super) fn open_review_pane(&mut self, pane: Pane) {
        if self.guard_review(Action::Pane(pane)) {
            return;
        }
        self.clear_candidate_focus();
        if pane != Pane::Queue && self.review.workspace.draft.is_some() {
            self.close_review_editor();
        }
        self.review.workspace.enter_pane(pane);
        if matches!(pane, Pane::Adjustments | Pane::Rules) {
            self.open_adjustment();
        }
    }
    fn review_temporary_pane(&mut self, ui: &mut egui::Ui) {
        if ui.soft_button(tr("Voltar à revisão")).clicked() {
            self.open_review_pane(Pane::Queue);
        }
        let pane = self.review.workspace.pane;
        let adjustment = matches!(pane, Pane::Adjustments | Pane::Rules);
        if adjustment {
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                self.review_adjustment_actions(ui);
                if self.review.workspace.pane == pane {
                    let size = ui.available_size();
                    ui.allocate_ui_with_layout(
                        size,
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| self.review_context_body(ui, pane),
                    );
                }
            });
        } else {
            self.review_context_body(ui, pane);
        }
    }
    fn review_context_body(&mut self, ui: &mut egui::Ui, pane: Pane) {
        egui::ScrollArea::vertical()
            .id_salt("review-context-body")
            .max_height(ui.available_height().max(0.))
            .auto_shrink([false, false])
            .show(ui, |ui| match pane {
                Pane::Adjustments => self.review_appearance(ui),
                Pane::Rules => self.review_rules(ui),
                Pane::Tags => self.review_tags(ui),
                Pane::Queue => {}
            });
    }
    fn review_adjustment_actions(&mut self, ui: &mut egui::Ui) {
        // Separate measured rows keep the actions inside a narrow sidebar,
        // including in a bottom-up layout and at higher UI scaling.
        if ui.soft_button(tr("Descartar prévia")).clicked() {
            self.clear_candidate_focus();
            self.review.workspace.enter_pane(Pane::Queue);
            self.preview_only();
        }
        let can_apply = !self.worker.busy && self.station_rules_ready();
        let apply = ui.soft_add_enabled(
            can_apply,
            egui::Button::new(tr(format!("Aplicar ao lote ({})", self.count()))),
        );
        if can_apply && self.review_draft_dirty() {
            ui_kit::prompt_action(ui, &apply);
        }
        if apply.clicked() {
            self.apply_adjustment();
        }
        ui.label(tr(
            "Prévia desta tela · alterações ainda não aplicadas ao lote",
        ));
        ui.separator();
    }
    fn review_appearance(&mut self, ui: &mut egui::Ui) {
        self.open_adjustment();
        let Some(d) = self.review.workspace.adjustment.as_mut() else {
            return;
        };
        let before = d.value.clone();
        ui.heading(tr("Ajustes do lote"));
        ui.soft_checkbox(&mut d.value.png_only, tr("Omitir a cópia JPG com perdas"));
        ui.label(tr("Resolução do fundo · mantém proporções"));
        let (width, height) = d.value.size();
        let canvas_name = |w, h| match (w, h) {
            (1908, 1032) => tr("1908 × 1032 px · Área de exibição"),
            (1920, 1200) => tr("1920 × 1200 px · Monitor"),
            _ => format!("{w} × {h} px"),
        };
        egui::ComboBox::from_id_salt("output-canvas")
            .selected_text(canvas_name(width, height))
            .show_ui(ui, |ui| {
                for resolution in crate::model::OutputResolution::ALL {
                    let (w, h) = resolution.size();
                    let choice = (resolution != Default::default()).then_some(resolution);
                    ui.selectable_value(&mut d.value.output_canvas, choice, canvas_name(w, h));
                }
            });
        ui.label(tr(
            "Experimente nesta tela. Somente Aplicar ao lote altera as telas selecionadas.",
        ));
        let mut custom = d.value.background.is_some();
        if ui
            .soft_checkbox(&mut custom, tr("Personalizar tom do fundo"))
            .changed()
        {
            d.value.background = custom.then_some([192; 3]);
            d.value.contrast = Settings::default().contrast;
        }
        if let Some(color) = &mut d.value.background {
            let mut gray = crate::pixel_ops::luma(*color);
            ui.add(egui::Slider::new(&mut gray,0..=255).text(tr("Tom de cinza"))).help_on_hover(tr(
                "A saída aceita apenas branco, preto e tons de cinza. Confira textos e contornos na prévia antes de aplicar ao lote.",
            ));
            *color = [gray; 3];
            ui.label(format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2]));
        } else {
            ui.label(tr("Tom do fundo: original em cinza"));
        }
        ui.separator();
        ui.label(tr("Restaurar aparência afeta filtros e fundo. Preserva regras da estação, recortes, OCR e correções manuais."));
        if ui.soft_button(tr("Restaurar aparência")).clicked() {
            d.value.reset_image_adjustments();
        }
        for effect in d.baseline.legacy_effects() {
            ui.label(tr(effect));
        }
        if before != d.value {
            self.preview_only();
            self.draft_changed();
        }
    }
    pub(super) fn clear_candidate_focus(&mut self) {
        if self.review.workspace.pane == Pane::Rules {
            self.review.highlighted_bbox = None;
            self.review.elements.pending_bounds = None;
        }
    }
    // Candidate clicks inspect the original, without opening the region
    // editor or forcing the operator to commit the rule being evaluated.
    pub(super) fn inspect_rule_candidate(&mut self, page: usize, index: usize) {
        if self.review.workspace.pane != Pane::Rules || self.review.workspace.draft.is_some() {
            return;
        }
        let Some(rect) = self
            .project
            .pages
            .get(page)
            .filter(|p| p.selected)
            .and_then(|p| p.regions.get(index))
            .map(|r| r.rect)
        else {
            return;
        };
        self.change_page(page);
        self.review.selected_region = None;
        self.review.elements.selected_uid = None;
        self.review.elements.pending_focus = None;
        self.review.highlighted_bbox = Some(rect);
        self.views.comparison = false;
        self.align_region_views(rect);
        self.review.elements.pending_bounds =
            self.preview.geometry.is_none().then_some((page, rect));
    }
    fn station_rules_ready(&self) -> bool {
        let Some(d) = self.review.workspace.adjustment.as_ref() else {
            return false;
        };
        crate::experion_theme::validate_control_rules(&d.rules_text).is_ok()
            && (d.value.interactive_controls == d.baseline.interactive_controls
                || self
                    .review
                    .workspace
                    .rule_preview
                    .as_ref()
                    .is_some_and(|(key, _)| self.paint_rule_preview_matches(&d.value, key)))
    }
    fn review_rules(&mut self, ui: &mut egui::Ui) {
        self.open_adjustment();
        ui.heading(tr("Regras da estação"));
        ui.label(tr("Configuração deste projeto. Uma regra por linha: texto exato ou prefixo com asterisco final. Máximo de 64 regras e 4.096 caracteres."));
        let Some(d) = self.review.workspace.adjustment.as_mut() else {
            return;
        };
        let changed=ui.soft_input_enabled(true,egui::TextEdit::multiline(&mut d.rules_text).desired_rows(5).desired_width(f32::INFINITY)).help_on_hover(tr("As regras só alcançam controles elegíveis na área da estação. Tags, áreas protegidas e marcações manuais preservadas ficam excluídas. Nenhuma lista é truncada silenciosamente.")).changed();
        let parsed = crate::experion_theme::validate_control_rules(&d.rules_text);
        let valid = parsed.is_ok();
        if let Err(e) = &parsed {
            ui.label(RichText::new(tr(e)).strong());
        }
        if changed {
            d.value.interactive_controls =
                parsed.unwrap_or_else(|_| d.baseline.interactive_controls.clone());
            self.review.workspace.rule_preview = None;
            self.clear_candidate_focus();
            self.preview_only();
            self.draft_changed();
        }
        ui.label(tr("Confira os candidatos reais antes de aplicar. Um identificador classificado como rótulo pode exigir correção da classificação."));
        let verify = ui.soft_add_enabled(
            valid && !self.worker.busy,
            egui::Button::new(tr("Verificar candidatos no lote")),
        );
        if valid && !self.worker.busy && !self.station_rules_ready() {
            ui_kit::prompt_action(ui, &verify);
        }
        if verify.clicked() {
            let Some(d) = self.review.workspace.adjustment.as_ref() else {
                return;
            };
            let settings = d.value.clone();
            let pages = self.selected();
            let key = self.rule_preview_key(&settings);
            self.dispatch(Task::ControlCandidates(pages, settings, key));
        }
        if let Some((key, rows)) = self.review.workspace.rule_preview.clone() {
            let Some(d) = self.review.workspace.adjustment.as_ref() else {
                return;
            };
            if self.paint_rule_preview_matches(&d.value, &key) {
                for (page, uids) in rows {
                    if page >= self.project.pages.len() {
                        continue;
                    }
                    ui.label(tr(format!(
                        "{} · {} candidatos",
                        self.project.pages[page].label,
                        uids.len()
                    )));
                    for uid in uids {
                        if let Some((i, r)) = self.project.pages[page]
                            .regions
                            .iter()
                            .enumerate()
                            .find(|(_, r)| r.uid == uid)
                        {
                            let label = r.text.clone();
                            if ui.soft_button(label).help_on_hover(tr("Confira este candidato na original. Descarte ou aplique o rascunho de regras antes de editar sua classificação.")).clicked(){self.inspect_rule_candidate(page,i);}
                        }
                    }
                }
            }
        }
        if ui.soft_button(tr("Restaurar regras da estação")).clicked() {
            let Some(d) = self.review.workspace.adjustment.as_mut() else {
                return;
            };
            d.rules_text = Settings::default().interactive_controls.join("\n");
            d.value.interactive_controls = Settings::default().interactive_controls;
            self.review.workspace.rule_preview = None;
            self.clear_candidate_focus();
            self.preview_only();
            self.draft_changed();
        }
    }
    fn review_tags(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.selection.focus else {
            return;
        };
        let recognized = self.tag_count(id);
        let rows = self.tag_rows(id);
        ui.heading(tr("Tags desta tela"));
        ui.label(tr(format!(
            "{} identificadores reconhecidos pela normalização",
            recognized
        )));
        if self.preview.geometry.is_some() {
            ui.label(tr(format!(
                "{} linhas de tags na geometria de saída atual",
                rows.len()
            )));
            ui.label(tr("Coordenadas X e Y na imagem normalizada, de 0 a 1."));
        } else {
            ui.label(tr(
                "Quantidade de linhas de saída pendente da geometria final.",
            ));
        }
        ui.label(tr("Tags literais podem aparecer na planilha mesmo sem corresponder ao padrão de normalização."));
        for row in rows.iter() {
            if ui.soft_button(&row.tag).clicked() {
                self.select_element(id, row.region_id);
                self.review.workspace.enter_pane(Pane::Queue);
            }
            ui.label(format!(
                "{} · {} · {:.3}, {:.3}",
                row.value, row.unit, row.x, row.y
            ));
        }
        ui.label(tr("O ZIP inclui Tags.xlsx automaticamente. Inventários CSV, XLSX e JSON ficam em Arquivo → Inventário."));
    }
    pub(super) fn review_diagnostics(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Diagnóstico"));
        if !self.preview.error.is_empty() {
            ui.label(tr(&self.preview.error));
        }
        if !self.preview.diagnostics.is_empty() {
            ui.label(tr(&self.preview.diagnostics));
        }
        ui.label(format!(
            "RAM {:.0} MiB",
            crate::metrics::memory() as f64 / 1048576.
        ));
        for filter in &self.preview.filters {
            // Legacy projects may still apply this filter to the rendered preview.
            ui.label(if filter.starts_with("Denoise Bilateral (") {
                tr("Filtro bilateral aplicado")
            } else {
                tr(filter)
            });
        }
        if let Some(qa) = self.preview.qa.as_ref() {
            ui.label(tr(format!(
                "Pixels residuais · vermelho {} · amarelo {} · ciano {} · magenta {}",
                qa.red_pixels, qa.yellow_pixels, qa.cyan_pixels, qa.magenta_pixels
            )));
            ui.label(tr("Contagens excluem regiões protegidas e cores intencionais do fundo. A reprovação depende dos critérios da auditoria, não apenas de haver pixels coloridos."));
            ui.label(tr(format!(
                "Rótulos numéricos informativos: {}",
                qa.numeric_labels_for_review
            )));
            for reason in &qa.reasons {
                ui.label(tr(reason));
            }
        }
    }
}
