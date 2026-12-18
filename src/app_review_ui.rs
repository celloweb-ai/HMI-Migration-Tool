//! Review panels split by responsibility; settings history remains one transaction.
use super::*;

impl App {
    pub(super) fn review_controls(&mut self, ui: &mut egui::Ui) {
        self.page_nav(ui);
        self.review_analysis_panel(ui);
        let before = self.settings.clone();
        self.review_display_panel(ui);
        self.review_advanced_panel(ui);
        self.review_qa_panel(ui);
        if self
            .review_validation
            .as_ref()
            .is_some_and(|v| !v.issues.is_empty())
            && ui.soft_button(tr("Revisar pendência")).clicked()
        {
            self.focus_review_issue();
        }
        if self.settings != before {
            // Slider drags edit the settings every frame: coalesce them into ONE undo step, but
            // every discrete change (checkbox, preset, combo) gets its own entry.
            let mut discrete_probe = self.settings.clone();
            discrete_probe.denoise_strength = before.denoise_strength;
            discrete_probe.dark_boost = before.dark_boost;
            discrete_probe.detail = before.detail;
            discrete_probe.unsharp_radius = before.unsharp_radius;
            discrete_probe.onnx_seg_threshold = before.onnx_seg_threshold;
            let color_drag = self.settings.background != before.background
                && ui.input(|i| i.pointer.primary_down());
            if discrete_probe == before || color_drag {
                self.snapshot_settings_coalesced(&before);
            } else {
                self.snapshot_settings_discrete(&before);
            }
            self.invalidate();
        }
        self.review_regions_panel(ui);
    }

    fn review_analysis_panel(&mut self, ui: &mut egui::Ui) {
        let has_inventory = self.has_selected_inventory_cached();
        Self::section_card(ui, "Análise e tags", |ui| {
            let pending = self.pages.iter().any(|p| p.selected && p.needs_ocr());
            if pending
                && ui
                    .soft_add_enabled(
                        !self.busy,
                        egui::Button::new(tr("Reanalisar telas pendentes")),
                    )
                    .clicked()
            {
                self.snapshot();
                self.dispatch(Task::Analyze(self.selected()));
            }
            self.inventory_buttons(ui, has_inventory);
            if let Some(i) = self.focus {
                let src_path = self.pages[i].source.path().to_path_buf();
                let src_exists = self.source_exists_cached(&src_path);
                let tag_count = self.tag_count(i);
                let p = &self.pages[i];
                ui.label(
                    RichText::new(tr(format!(
                        "{} tags · {} regiões",
                        tag_count,
                        p.regions.len()
                    )))
                    .strong()
                    .color(palette().accent),
                );
                if !p.analyzed {
                    ui.colored_label(palette().warning, tr("OCR / revisão ainda pendente"));
                }
                if !src_exists {
                    ui.colored_label(palette().warning, tr("Arquivo de origem não encontrado"));
                }
                for w in &p.warnings {
                    ui.label(RichText::new(tr(w)).small().color(palette().warning));
                }
            }
        });
    }

    fn review_display_panel(&mut self, ui: &mut egui::Ui) {
        Self::section_card(ui, "Revisão da limpeza", |ui| {
            ui.label(tr(
                "Aparência original · tags, unidades, títulos e limites protegidos",
            ));
            ui_kit::checkbox_tip(
                ui, &mut self.settings.remove_values, "Remover valores confirmados",
                "Apaga a tinta das leituras confirmadas. Preserve ou corrija cada região na imagem.",
            );
            if let Some(page) = self
                .focus
                .and_then(|i| self.pages.get(i))
                .filter(|p| p.analyzed)
            {
                let selected = page
                    .regions
                    .iter()
                    .filter(|r| r.authorized_for_removal())
                    .count();
                let pending = page
                    .regions
                    .iter()
                    .filter(|r| r.numeric_value() && !r.remove)
                    .count();
                ui.label(
                    RichText::new(tr(format!(
                        "{} valores marcados para remoção · {} candidatos para revisar",
                        selected, pending
                    )))
                    .small()
                    .color(palette().muted),
                );
                let dynamic = page.regions.iter().any(|r| r.kind == Kind::Status);
                if dynamic {
                    ui.collapsing(tr("Elementos dinâmicos detectados"), |ui| {
                        ui_kit::checkbox_tip(
                            ui,
                            &mut self.settings.remove_dynamic_status,
                            "Limpar indicadores dinâmicos",
                            "Revise as máscaras; regiões marcadas como Proteger são preservadas.",
                        );
                        ui_kit::checkbox_tip(
                            ui,
                            &mut self.settings.remove_colored_borders,
                            "Limpar molduras de alarme",
                            "Retira molduras dinâmicas reconhecidas, preservando símbolos e selos.",
                        );
                    });
                }
            }
        });
    }

    fn review_advanced_panel(&mut self, ui: &mut egui::Ui) {
        Self::section_card(ui, "Ajustes da imagem", |ui| {
            let smoke_advanced = self
                .diagnostics
                .smoke
                .as_ref()
                .is_some_and(|smoke| smoke.stage == 9);
            let advanced = egui::CollapsingHeader::new(tr("Ajustes Avançados"))
                .default_open(false).open(smoke_advanced.then_some(true)).show(ui, |ui| {
                    let response = ui_kit::checkbox_tip(ui, &mut self.settings.denoise,
                        "Tratar imagem degradada", "Redução de ruído conservadora (15%). Use somente quando a origem apresentar granulação ou compressão.");
                    if response.changed() && self.settings.denoise {
                        self.settings.denoise_strength = 15;
                    }
                    ui.separator();
                    let mut custom_background = self.settings.background.is_some();
                    if ui.soft_checkbox(&mut custom_background, tr("Personalizar cor do fundo")).changed() {
                        self.settings.background = custom_background.then_some([192; 3]);
                        // Contrast correction belongs to the custom background profile.
                        self.settings.contrast = custom_background;
                    }
                    if let Some(mut color) = self.settings.background {
                        if ui.color_edit_button_srgb(&mut color).changed() {
                            self.settings.background = Some(color);
                        }
                        ui.label(RichText::new(format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2])).small());
                    } else {
                        ui.label(RichText::new(tr("Cor do fundo: original")).small());
                    }
                    ui.separator();
                    if crate::hmi_seg::model_available() {
                        let mut enabled = self.settings.onnx_seg_mode != crate::model::OnnxSegMode::Off;
                        if ui.soft_checkbox(&mut enabled, tr("Segmentação ONNX · Ligado/Desligado")).changed() {
                            self.settings.onnx_seg_mode = if enabled { crate::model::OnnxSegMode::ForceOn } else { crate::model::OnnxSegMode::Off };
                        }
                        ui.label(RichText::new(tr("Confiança fixa: 95% · OCR independente")).small());
                    }
                    ui.collapsing(tr("Detalhes da análise"), |ui| {
                        ui.label(tr(crate::hmi_seg::status_label()));
                        ui.label(format!("RAM {:.0} MiB",crate::metrics::memory() as f64/1048576.));
                        ui.label(tr(if self.settings.onnx_seg_mode == crate::model::OnnxSegMode::Off {
                            "Segmentação desligada · heurísticas ativas"
                        } else { "Preferência de segmentação: ligada" }));
                        for filter in self.settings.applied_filters_summary(self.settings.background, false) {
                            ui.label(RichText::new(tr(filter)).small());
                        }
                    });
                    if self.settings.clean_experion_controls {
                        ui.collapsing(tr("Padrões de controles interativos"), |ui| {
                            ui.label(tr("Uma regra por linha. * aceita qualquer sufixo."));
                            let mut patterns = self.settings.interactive_controls.join("\n");
                            if ui.soft_input_enabled(true, egui::TextEdit::multiline(&mut patterns).desired_rows(4).char_limit(4096)).changed() {
                                self.settings.interactive_controls = patterns.lines().map(str::trim).filter(|line| !line.is_empty()).take(64).map(str::to_owned).collect();
                            }
                        });
                    }
                    let legacy = self.settings.legacy_effects();
                    if !legacy.is_empty() {
                        ui.colored_label(palette().warning, tr("Ajustes legados preservados nesta sessão"));
                        for effect in legacy { ui.label(RichText::new(tr(effect)).small()); }
                        ui.label(RichText::new(tr("Esses ajustes continuam alterando a imagem. Restaurar ajustes os substitui pelos padrões atuais.")).small());
                    }
                    if ui.soft_button(tr("Restaurar ajustes")).clicked() {
                        self.settings.reset_image_adjustments();
                    }
                });
            if smoke_advanced {
                advanced
                    .header_response
                    .scroll_to_me(Some(egui::Align::TOP));
            }
        });
    }

    fn review_qa_panel(&mut self, ui: &mut egui::Ui) {
        Self::section_card(ui, "QA REVIEW · QA GATE", |ui| {
            let p = palette();
            if let Some(qa) = self.preview_qa.clone() {
                if qa.passed {
                    ui.label(
                        RichText::new(tr("QA aprovado · proteções verificadas"))
                            .small()
                            .strong()
                            .color(p.accent),
                    );
                } else {
                    for reason in &qa.reasons {
                        if ui
                            .soft_button(
                                RichText::new(format!("⚠ {} — {}", tr(reason), tr("comparar →")))
                                    .small()
                                    .color(p.warning),
                            )
                            .clicked()
                        {
                            self.review_comparison = true;
                            self.comparison_split = 0.5;
                            if let (Some(page), Some(region)) =
                                (self.focus, qa.review_regions.first())
                            {
                                self.focus_region(page, *region);
                            }
                        }
                    }
                }
                ui.label(
                    RichText::new(format!(
                        "R:{} · Y:{} · C:{} px",
                        qa.red_pixels, qa.yellow_pixels, qa.cyan_pixels
                    ))
                    .small()
                    .color(p.muted),
                );
            } else {
                ui.label(
                    RichText::new(tr("Aguardando cálculo do QA Gate na prévia…"))
                        .small()
                        .color(p.muted),
                );
            }
            if !self.preview_filters.is_empty() {
                ui.label(
                    RichText::new(
                        self.preview_filters
                            .iter()
                            .map(crate::localization::tr)
                            .collect::<Vec<_>>()
                            .join(" · "),
                    )
                    .small()
                    .color(p.muted),
                );
            }
        });
    }

    fn review_regions_panel(&mut self, ui: &mut egui::Ui) {
        Self::section_card(ui, "REVISÃO DE REGIÕES", |ui| {
            let p = palette();
            ui_kit::checkbox_tip(
                ui,
                &mut self.show_boxes,
                "Mostrar caixas de texto",
                "Exibe ou oculta as marcações coloridas de OCR sobre a imagem ORIGINAL.",
            );
            ui.horizontal_wrapped(|ui| {
                for (kind, label) in [
                    (Kind::Tag, "Tag"),
                    (Kind::Value, "Remover"),
                    (Kind::Unit, "Unidade"),
                    (Kind::Status, "Status"),
                    (Kind::Alarm, "Limite / Alarme"),
                    (Kind::Interlock, "Interlock / Selo"),
                    (Kind::Protect, "Proteger"),
                    (Kind::Label, "Rótulo"),
                ] {
                    let (dot_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(10.), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(dot_rect.center(), 4.5, kind_color(kind));
                    ui.label(RichText::new(tr(label)).small().color(p.muted));
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (kind, tip) in [
                    (
                        Kind::Value,
                        "Arraste sobre um número na imagem ORIGINAL para marcá-lo para remoção.",
                    ),
                    (
                        Kind::Status,
                        "Arraste sobre um indicador de status dinâmico (OFF, OFFLINE, SIM) na imagem ORIGINAL.",
                    ),
                    (
                        Kind::Protect,
                        "Arraste sobre uma área na imagem ORIGINAL para protegê-la permanentemente.",
                    ),
                    (
                        Kind::Unit,
                        "Arraste sobre uma unidade de engenharia na imagem ORIGINAL.",
                    ),
                    (
                        Kind::Tag,
                        "Arraste sobre um identificador/tag de instrumento na imagem ORIGINAL.",
                    ),
                ] {
                    if ui
                        .soft_selectable_label(self.draw == Some(kind), tr(format!("+ {}", kind.name())))
                        .on_hover_text(tr(tip))
                        .clicked()
                    {
                        self.draw = if self.draw == Some(kind) {
                            None
                        } else {
                            Some(kind)
                        };
                        self.drag = None;

                    }
                }
            });
            if let Some(kind) = self.draw {
                egui::Frame::new()
                    .fill(p.subtle)
                    .stroke(Stroke::new(1.0_f32, kind_color(kind)))
                    .corner_radius(6.)
                    .inner_margin(6.)
                    .soft_show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    tr("Modo desenho ativo: {} — arraste na imagem ORIGINAL")
                                        .replacen("{}", &tr(kind.name()), 1),
                                )
                                .small()
                                .strong()
                                .color(kind_color(kind)),
                            );
                            if ui.soft_small_button(tr("Cancelar (Esc)")).clicked() {
                                self.draw = None;
                            }
                        });
                    });
            }
            if let Some(page) = self.focus.and_then(|idx| self.pages.get(idx)) {
                let in_crop = page
                    .regions
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        page.crop
                            .contains(r.rect.x + r.rect.w / 2., r.rect.y + r.rect.h / 2.)
                    })
                    .collect::<Vec<_>>();
                let removed_n = in_crop
                    .iter()
                    .filter(|(_, r)| r.authorized_for_removal())
                    .count();
                let review_n = in_crop
                    .iter()
                    .filter(|(_, r)| r.kind == Kind::Value && !r.remove && r.numeric_only)
                    .count();
                let blocking = in_crop
                    .iter()
                    .find(|(_, r)| r.blocks_export())
                    .map(|(j, _)| *j);
                ui.label(
                    RichText::new(
                        tr("{} a remover · {} aguardando revisão")
                            .replacen("{}", &removed_n.to_string(), 1)
                            .replacen("{}", &review_n.to_string(), 1),
                    )
                    .small()
                    .color(p.muted),
                );
                if let (Some(page_idx), Some(block_idx)) = (self.focus, blocking) {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr("⚠ Há área sem confirmação numérica"))
                                .small()
                                .strong()
                                .color(p.warning),
                        );
                        if ui.soft_small_button(tr("Revisar bloqueio →")).clicked() {
                            self.focus_region(page_idx, block_idx);
                        }
                    });
                }
            }
            ui.label(
                RichText::new(tr(
                    "Edite as caixas na imagem ORIGINAL. Arraste para adicionar; clique em uma caixa para editar.",
                ))
                .small()
                .color(p.muted),
            );
            self.region_editor(ui);
        });
    }
}
