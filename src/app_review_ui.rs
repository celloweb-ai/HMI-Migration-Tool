//! Fixed header, one queue/editor body, and temporary contextual views.
use super::*;
use app_review_workspace::{Action, Pane};

impl App {
    pub(super) fn review_footer_status(&mut self) -> String {
        if self.review_draft_dirty() {
            return tr("Edição em rascunho. Aplique ou descarte antes de prosseguir.");
        }
        if self.workspace.validation_job.is_some() {
            return tr("Validando a revisão vigente do lote.");
        }
        if self.validation_waiting() {
            return tr("Aguardando a preparação para validar o lote.");
        }
        let problems = self.review_problems(true);
        if self
            .workspace
            .problem_cache
            .as_ref()
            .is_some_and(|c| c.ready < self.count())
        {
            return tr("A preparação do lote continua em segundo plano.");
        }
        if !problems.is_empty() {
            return tr("Há avisos na fila. Você pode exportar após a preparação.");
        }
        if self.checked_workflow_limit() == 3 {
            tr("Revisão do lote aprovada.")
        } else {
            tr("Imagens preparadas. Confira o sinótico e valide o lote.")
        }
    }
    pub(super) fn queue_contains_rows(&mut self) -> bool {
        !self.review_problems(false).is_empty()
            || self.elements.all
                && self.pages.iter().enumerate().any(|(id, p)| {
                    p.selected
                        && Some(id) == self.focus
                        && p.regions
                            .iter()
                            .any(|r| r.rect.clipped_local(p.crop).is_some())
                })
    }
    pub(super) fn review_controls(&mut self, ui: &mut egui::Ui) {
        ui.visuals_mut().hyperlink_color = palette().accent;
        self.element_states();
        self.review_header(ui);
        ui.separator();
        if self.workspace.pane != Pane::Queue {
            self.review_temporary_pane(ui);
            return;
        }
        if self.workspace.draft.is_some() {
            self.review_region_editor(ui);
            return;
        }
        let problems = self.review_problems(false);
        ui.label(
            RichText::new(tr(if self.elements.all {
                "Elementos detectados"
            } else {
                "Pendências desta tela"
            }))
            .strong(),
        );
        if self.elements.all {
            if ui.link(tr("Voltar às pendências")).clicked() {
                self.elements.all = false;
                self.workspace.list_scroll = 0.;
                self.workspace.restore_scroll = true;
            }
        } else if problems.is_empty() {
            ui.label(tr(if self.focus.is_some_and(|id| self.preparation_ready(id)) {
                "Não há pendências identificadas nesta tela. Confira a imagem normalizada e continue."
            } else {
                "A análise está preparando esta tela. A comparação será liberada assim que estiver pronta."
            }));
            if ui.link(tr("Ver elementos detectados")).clicked() {
                self.elements.all = true;
            }
        } else {
            ui.label(tr(
                "Selecione um item para conferir o destaque na imagem original.",
            ));
            self.review_problem_navigation(ui);
            if ui.link(tr("Ver elementos detectados")).clicked() {
                self.elements.all = true;
                self.workspace.list_scroll = 0.;
                self.workspace.restore_scroll = true;
            }
        }
        if self
            .workspace
            .pixel_problem
            .as_ref()
            .is_some_and(|p| Some(p.page) == self.focus && p.rect.is_some())
        {
            ui.label(tr("O resíduo selecionado pisca na imagem original."));
            let remove = ui.soft_button(tr("Remover resíduo")).help_on_hover(tr("Neutraliza somente os pixels coloridos do ponto identificado pela qualidade. Preserva texto, unidades e contornos. A verificação continua obrigatória; Ctrl+Z desfaz."));
            ui_kit::prompt_action(ui, &remove);
            if remove.clicked() {
                self.remove_pixel_problem();
            }
            if ui
                .soft_button(tr("Confirmar componente estático"))
                .clicked()
            {
                self.resolve_pixel_problem(true);
            }
        }
        self.review_queue(ui);
    }
    pub(super) fn review_problem_navigation(&mut self, ui: &mut egui::Ui) {
        let rows = self.review_problems(false);
        if rows.len() < 2 {
            return;
        }
        let current = self.review_problem_position(&rows);
        ui.horizontal(|ui| {
            if ui
                .soft_small_button(tr("Anterior"))
                .help_on_hover(tr(
                    "Mostra a pendência anterior desta tela. Atalho: Alt+seta para cima.",
                ))
                .clicked()
            {
                self.next_review_problem(false);
            }
            ui.label(current.map_or_else(
                || tr(format!("{} pendências", rows.len())),
                |index| format!("{} / {}", index + 1, rows.len()),
            ));
            if ui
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
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.selected)
            .map(|(i, _)| i)
            .collect();
        let Some(id) = self.focus.filter(|i| *i < self.pages.len()) else {
            ui.label(tr("Selecione uma tela para revisar."));
            return;
        };
        let position = ids.iter().position(|i| *i == id);
        ui.horizontal_wrapped(|ui|{
            let index=position.unwrap_or(0);
            if ui.soft_add_enabled(index>0,egui::Button::new("‹")).help_on_hover(tr("Tela selecionada anterior. Page Up também navega quando nenhum campo está em edição.")).clicked(){self.set_focus(ids[index-1]);}
            ui.label(RichText::new(tr(format!("Tela {} de {}",position.map_or(0,|i|i+1),ids.len()))).strong());
            if ui.soft_add_enabled(position.is_some()&&index+1<ids.len(),egui::Button::new("›")).help_on_hover(tr("Próxima tela selecionada. Page Down também navega quando nenhum campo está em edição.")).clicked(){self.set_focus(ids[index+1]);}
        });
        if self.focus != Some(id) {
            return;
        }
        let page_label = tr(&self.pages[id].label);
        ui.add(egui::Label::new(RichText::new(&page_label).strong()).truncate())
            .help_on_hover(page_label);
        if ui.link(tr("Recolher revisão")).help_on_hover(tr("Amplia a área das imagens. Mostrar revisão reabre este painel sem perder a posição ou as decisões."))
            .clicked() {
            self.workspace.collapsed = true;
        }
        ui.label(
            RichText::new(self.preparation_label(id))
                .small()
                .color(palette().muted),
        );
        let editing = self.review_draft_dirty();
        let problems = self.review_problems(true);
        let qa = self.prepared_quality(id);
        let no_warnings =
            !editing && qa.is_some_and(|q| q.passed) && !problems.iter().any(|p| p.page == id);
        let quality = if editing {
            "Prévia em edição · qualidade ainda não validada"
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
        let ready = self.workspace.problem_cache.as_ref().map_or(0, |c| c.ready);
        ui.label(
            RichText::new(tr(format!("Lote · {} de {} preparadas", ready, ids.len())))
                .small()
                .color(palette().muted),
        );
        if !ids.is_empty() {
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
        if self.workspace.returning.is_some()
            && ui
                .soft_small_button(tr("Retornar ao ponto anterior"))
                .clicked()
        {
            self.return_to_review_context();
        }
        if self.validation_waiting() {
            ui.label(
                RichText::new(tr(
                    "Validação do lote solicitada · aguardando a revisão vigente",
                ))
                .strong(),
            );
        }
        if self.preparation_paused() {
            if ui.soft_button(tr("Retomar preparação")).clicked() {
                self.start_preparation(false);
            }
        } else if self.preparation_pending(id)
            && ui.soft_small_button(tr("Cancelar preparação")).clicked()
        {
            self.cancel_analysis();
        }
        ui.horizontal_wrapped(|ui| {
            if ui.link(tr("Ver tags")).clicked() {
                self.open_review_pane(Pane::Tags);
            }
            if ui.link(tr("Ajustes do lote")).clicked() {
                self.open_review_pane(Pane::Adjustments);
            }
        });
        if !self.settings.legacy_effects().is_empty() {
            ui.label(
                RichText::new(tr("Ajustes legados ativos · consulte Ajustes do lote")).strong(),
            );
        }
    }
    fn review_queue(&mut self, ui: &mut egui::Ui) {
        let Some(page) = self.focus else {
            return;
        };
        let problems = self.review_problems(false);
        let states = self.element_states();
        let mut rows: Vec<(
            usize,
            Option<u64>,
            String,
            Option<app_review_problems::Problem>,
        )> = problems
            .into_iter()
            .map(|p| (p.page, p.uid, p.message.clone(), Some(p)))
            .collect();
        if !self.elements.all {
            if let Some((id, uid)) = self.workspace.last_treatment.filter(|(id, _)| *id == page) {
                if !rows.iter().any(|(_, u, _, _)| *u == Some(uid)) {
                    if let Some(r) = self.pages[id].regions.iter().find(|r| {
                        r.uid == uid && r.manual && r.review_choice != Some(ReviewChoice::Pending)
                    }) {
                        rows.push((
                            id,
                            Some(uid),
                            format!("{} · {}", tr(r.kind.name()), r.text),
                            None,
                        ));
                    }
                }
            }
        }
        if self.elements.all {
            for (id, p) in self
                .pages
                .iter()
                .enumerate()
                .filter(|(id, p)| p.selected && *id == page)
            {
                for r in p
                    .regions
                    .iter()
                    .filter(|r| r.rect.clipped_local(p.crop).is_some())
                {
                    if !rows
                        .iter()
                        .any(|(p, uid, _, _)| *p == id && *uid == Some(r.uid))
                    {
                        rows.push((
                            id,
                            Some(r.uid),
                            format!("{} · {}", tr(r.kind.name()), r.text),
                            None,
                        ));
                    }
                }
            }
        }
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("review-queue-body")
            .auto_shrink([false, false]);
        if self.workspace.restore_scroll {
            scroll = scroll.vertical_scroll_offset(self.workspace.list_scroll);
            self.workspace.restore_scroll = false;
        }
        let row_height = 96.;
        let focus_row = self
            .workspace
            .queue_anchor
            .and_then(|(page, uid)| {
                rows.iter()
                    .position(|(p, u, _, _)| *p == page && *u == Some(uid))
            })
            .unwrap_or(
                self.workspace
                    .queue_position
                    .min(rows.len().saturating_sub(1)),
            );
        if self.workspace.focus_queue {
            let first = (self.workspace.list_scroll / row_height) as usize;
            let visible = (ui.available_height() / row_height).ceil() as usize;
            if focus_row < first || focus_row >= first + visible.max(1) {
                scroll = scroll.vertical_scroll_offset(focus_row as f32 * row_height);
            }
        }
        let area=scroll.show_rows(ui,row_height,rows.len(),|ui,range|{for row_index in range{let (id,uid,label,problem)=&rows[row_index];
            let target=egui::Id::new(("review-row",id,uid,label));
            let selected=Some(*id)==self.focus&&(uid.is_some_and(|uid|self.selected_region.is_some_and(|i|self.pages[*id].regions.get(i).is_some_and(|r|r.uid==uid))) || uid.is_none() && self.workspace.problem.as_ref().is_some_and(|(p,u,m)|p==id && u==uid && m==label));
            let description=problem.as_ref().and(uid.as_ref()).copied().and_then(|uid|self.pages[*id].regions.iter().position(|r|r.uid==uid)).map(|i|{
                let region=&self.pages[*id].regions[i];
                let tag=crate::review::occurrences(&self.pages[*id]).into_iter().find(|o|o.value==i).and_then(|o|o.tag).map(|i|self.pages[*id].regions[i].text.as_str()).unwrap_or("");
                format!("{} · {}",tr(region.kind.name()),if tag.is_empty(){region.text.clone()}else{format!("{tag} {}",region.text)})
            });
            let title=if let Some(description)=description {format!("{description}\n{}",tr(label))}else{tr(label)};
            let treated=problem.is_none() && uid.and_then(|uid|self.pages[*id].regions.iter().position(|r|r.uid==uid)).is_some_and(|i| self.pages[*id].regions[i].manual && states.get(i).is_some_and(|s|*s!=ReviewChoice::Pending));
            let color=if treated {palette().accent}else{palette().text};
            let title=if treated {format!("{} · {title}",tr("Tratado"))}else{title};
            let response=ui.push_id(target,|ui|ui.soft_add_sized([ui.available_width(),0.],egui::Button::new(RichText::new(title).color(color)).wrap().selected(selected).corner_radius(8.).fill(if selected {palette().active}else{palette().panel}).stroke(Stroke::new(if selected {1.0_f32}else{0.7_f32},if selected {palette().accent}else{palette().border})))).inner;
            if row_index == 0 && problem.is_some() && self.workspace.pixel_problem.is_none() && self.workspace.draft.is_none() && !self.elements.all {
                ui_kit::prompt_action(ui, &response);
            }
            response.clone().help_on_hover(format!("{}\n{}",tr(label),tr(if uid.is_some(){"Ver região: abre o editor e destaca a ocorrência na imagem original."}else if problem.as_ref().is_some_and(|p|p.rect.is_some()) {"Mostra o resíduo localizado pela qualidade, com destaque piscante na imagem original."}else{"Comparar tela: esta causa não possui uma região comprovada. O destaque anterior será retirado."})));
            if self.workspace.focus_queue&&row_index==focus_row{response.request_focus();self.workspace.queue_focus=Some(response.id);self.workspace.focus_queue=false;}
            if response.has_focus(){self.workspace.queue_focus=Some(response.id);self.elements.keyboard=true;}
            if response.clicked()||response.has_focus()&&ui.input(|i|i.key_pressed(egui::Key::Enter)){
                self.workspace.queue_position=row_index;
                if let Some(problem)=problem{self.focus_problem(problem);}else if let Some(index)=uid.and_then(|uid|self.pages[*id].regions.iter().position(|r|r.uid==uid)){self.select_element(*id,index);}
                self.elements.keyboard=true;
            }
            if self.workspace.draft.is_some(){break;}
            if problem.as_ref().is_some_and(|p|p.origin==app_review_problems::Origin::Preparation)&&ui.soft_small_button(tr("Tentar novamente")).clicked(){self.retry_preparation(*id);}
            if problem.as_ref().is_some_and(|p|p.origin==app_review_problems::Origin::Source){ui.add(egui::Label::new(self.pages[*id].source.path().display().to_string()).truncate());}
        }});
        self.workspace.list_scroll = area.state.offset.y;
    }
    pub(super) fn open_review_pane(&mut self, pane: Pane) {
        if self.guard_review(Action::Pane(pane)) {
            return;
        }
        self.workspace.pane = pane;
        if matches!(pane, Pane::Adjustments | Pane::Rules) {
            self.open_adjustment();
        }
    }
    fn review_temporary_pane(&mut self, ui: &mut egui::Ui) {
        if ui.soft_button(tr("Voltar à revisão")).clicked()
            && !self.guard_review(Action::Pane(Pane::Queue))
        {
            self.workspace.adjustment = None;
            self.workspace.pane = Pane::Queue;
        }
        let pane = self.workspace.pane;
        let adjustment = matches!(pane, Pane::Adjustments | Pane::Rules);
        if adjustment {
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                self.review_adjustment_actions(ui);
                if self.workspace.pane == pane {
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
            self.workspace.adjustment = None;
            self.workspace.rule_preview = None;
            self.workspace.pane = Pane::Queue;
            self.preview_only();
        }
        let apply = ui.soft_add_enabled(
            !self.busy,
            egui::Button::new(tr(format!("Aplicar ao lote ({})", self.count()))),
        );
        if self.review_draft_dirty() {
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
        let d = self.workspace.adjustment.as_mut().unwrap();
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
        if ui.soft_checkbox(&mut d.value.denoise,tr("Tratar imagem degradada · 15%")).help_on_hover(tr("Reduz granulação e compressão com intensidade conservadora. Mantenha desligado para uma origem nítida.")).changed()&&d.value.denoise{d.value.denoise_strength=15;}
        let mut custom = d.value.background.is_some();
        if ui
            .soft_checkbox(&mut custom, tr("Personalizar tom do fundo"))
            .changed()
        {
            d.value.background = custom.then_some([192; 3]);
            d.value.contrast = Settings::default().contrast;
        }
        if let Some(color) = &mut d.value.background {
            let mut gray = crate::processing::luma(*color);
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
    fn review_rules(&mut self, ui: &mut egui::Ui) {
        self.open_adjustment();
        ui.heading(tr("Regras da estação"));
        ui.label(tr("Configuração deste projeto. Uma regra por linha: texto exato ou prefixo com asterisco final. Máximo de 64 regras e 4.096 caracteres."));
        let d = self.workspace.adjustment.as_mut().unwrap();
        let changed=ui.soft_input_enabled(true,egui::TextEdit::multiline(&mut d.rules_text).desired_rows(5).desired_width(f32::INFINITY)).help_on_hover(tr("As regras só alcançam controles elegíveis na área da estação. Tags, áreas protegidas e marcações manuais preservadas ficam excluídas. Nenhuma lista é truncada silenciosamente.")).changed();
        let parsed = crate::experion_theme::validate_control_rules(&d.rules_text);
        if let Err(e) = &parsed {
            ui.label(RichText::new(tr(e)).strong());
        }
        if let Ok(rules) = parsed {
            if changed {
                d.value.interactive_controls = rules;
                self.workspace.rule_preview = None;
                self.preview_only();
                self.draft_changed();
            }
        }
        ui.label(tr("Confira os candidatos reais antes de aplicar. Um identificador classificado como rótulo pode exigir correção da classificação."));
        if ui
            .soft_add_enabled(
                !self.busy,
                egui::Button::new(tr("Verificar candidatos no lote")),
            )
            .clicked()
        {
            let d = self.workspace.adjustment.as_ref().unwrap();
            if crate::experion_theme::validate_control_rules(&d.rules_text).is_ok() {
                let settings = d.value.clone();
                let pages = self.selected();
                let key = self.rule_preview_key(&settings);
                self.dispatch(Task::ControlCandidates(pages, settings, key));
            }
        }
        if let Some((key, rows)) = self.workspace.rule_preview.clone() {
            if key == self.rule_preview_key(&self.workspace.adjustment.as_ref().unwrap().value) {
                for (page, uids) in rows {
                    ui.label(tr(format!(
                        "{} · {} candidatos",
                        self.pages[page].label,
                        uids.len()
                    )));
                    for uid in uids {
                        if let Some((i, r)) = self.pages[page]
                            .regions
                            .iter()
                            .enumerate()
                            .find(|(_, r)| r.uid == uid)
                        {
                            let label = r.text.clone();
                            if ui.soft_button(label).help_on_hover(tr("Confira este candidato na original. Descarte ou aplique o rascunho de regras antes de editar sua classificação.")).clicked(){self.select_element(page,i);}
                        }
                    }
                }
            }
        }
        if ui.soft_button(tr("Restaurar regras da estação")).clicked() {
            let d = self.workspace.adjustment.as_mut().unwrap();
            d.rules_text = Settings::default().interactive_controls.join("\n");
            d.value.interactive_controls = Settings::default().interactive_controls;
            self.workspace.rule_preview = None;
            self.preview_only();
            self.draft_changed();
        }
    }
    fn review_tags(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.focus else {
            return;
        };
        let recognized = self.tag_count(id);
        let rows = self.tag_rows(id);
        let exported = self
            .preview_geometry
            .map(|geometry| export::output_tags(&self.pages[id], &geometry).len());
        ui.heading(tr("Tags desta tela"));
        ui.label(tr(format!(
            "{} identificadores reconhecidos pela normalização",
            recognized
        )));
        if let Some(n) = exported {
            ui.label(tr(format!(
                "{} linhas de tags na geometria de saída atual",
                n
            )));
        } else {
            ui.label(tr(
                "Quantidade de linhas de saída pendente da geometria final.",
            ));
        }
        ui.label(tr("Tags literais podem aparecer na planilha mesmo sem corresponder ao padrão de normalização."));
        for row in rows.iter() {
            if ui.soft_button(&row.tag).clicked() {
                self.select_element(id, row.region_id);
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
        if !self.preview_error.is_empty() {
            ui.label(tr(&self.preview_error));
        }
        ui.label(format!(
            "RAM {:.0} MiB",
            crate::metrics::memory() as f64 / 1048576.
        ));
        for filter in &self.preview_filters {
            ui.label(tr(filter));
        }
        if let Some(qa) = self.preview_qa.as_ref() {
            ui.label(tr(format!(
                "Pixels residuais · vermelho {} · amarelo {} · ciano {}",
                qa.red_pixels, qa.yellow_pixels, qa.cyan_pixels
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
