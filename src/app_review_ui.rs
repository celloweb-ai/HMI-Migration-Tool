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
        if self.settings != before {
            // Slider drags edit the settings every frame: coalesce them into ONE undo step, but
            // every discrete change (checkbox, preset, combo) gets its own entry.
            let mut discrete_probe = self.settings.clone();
            discrete_probe.denoise_strength = before.denoise_strength;
            discrete_probe.dark_boost = before.dark_boost;
            discrete_probe.detail = before.detail;
            discrete_probe.unsharp_radius = before.unsharp_radius;
            discrete_probe.onnx_seg_threshold = before.onnx_seg_threshold;
            if discrete_probe == before {
                self.snapshot_settings_coalesced(&before);
            } else {
                self.snapshot_settings_discrete(&before);
            }
            if self.settings.background != before.background {
                if let Some(rgb) = self.settings.background {
                    self.hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                }
            }
            self.report = None;
            self.invalidate();
        }
        self.review_regions_panel(ui);
    }

    fn review_analysis_panel(&mut self, ui: &mut egui::Ui) {
        let has_inventory = self.has_selected_inventory_cached();
        Self::section_card(ui, "Análise e tags", |ui| {
            if ui
                .soft_add_enabled(
                    !self.busy,
                    egui::Button::new(
                        RichText::new(tr("Extrair tags do lote (OCR)"))
                            .color(ui_kit::contrast_text(palette().accent)),
                    )
                    .fill(palette().accent)
                    .min_size(Vec2::new(ui.available_width(), 32.)),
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
        Self::section_card(ui, "Configurações do display", |ui| {
            ui_kit::section_heading_tip(
                ui,
                "PRESETS RÁPIDOS",
                "Aplica rapidamente combinações recomendadas para PI Vision #C0C0C0, PDFs escaneados/JPGs ou estilo original.",
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .soft_button(tr("Padrão AVEVA PI Vision #C0C0C0"))
                    .on_hover_text(tr(
                        "Ativa limpeza completa Experion → PI Vision com resolução 3072×1806 e filtros automáticos",
                    ))
                    .clicked()
                {
                    self.settings.apply_preset_pi_vision();
                    self.report = None;
                }
                if ui
                    .soft_button(tr("PDF Escaneado / JPG"))
                    .on_hover_text(tr(
                        "Ativa redução de ruído leve, sem Dark-Boost ou nitidez automática",
                    ))
                    .clicked()
                {
                    self.settings.apply_preset_scanned_pdf();
                    self.report = None;
                }
                if ui
                    .soft_button(tr("Original"))
                    .on_hover_text(tr(
                        "Mantém o estilo original sem alteração de paleta, preservando controles e fundo",
                    ))
                    .clicked()
                {
                    self.settings.apply_preset_original();
                    self.report = None;
                }
            });
            ui.label(
                RichText::new(
                    self.settings
                        .applied_filters_summary(self.settings.background, false)
                        .into_iter()
                        .map(tr)
                        .collect::<Vec<_>>()
                        .join(" · "),
                )
                .small()
                .color(palette().accent),
            );
            ui.separator();
            ui_kit::section_heading_tip(
                ui,
                "REMOÇÃO NA IMAGEM NORMALIZADA",
                "Controle quais elementos dinâmicos e bordas de alarme são apagados preservando fundo, tubulações, tags e símbolos.",
            );
            let rm_val_resp = ui_kit::checkbox_tip(
                ui,
                &mut self.settings.remove_values,
                "Remover valores numéricos",
                "Apaga apenas a tinta dos números marcados (com confirmação de limites), mantendo fundo, bordas e símbolos.",
            );
            let rm_unit_resp = ui_kit::checkbox_tip(
                ui,
                &mut self.settings.remove_units,
                "Remover unidades de engenharia (bar, %, kg, etc.)",
                "Quando marcado, também apaga unidades de engenharia reconhecidas (bar, %, °C, kg, etc.). Desmarque para mantê-las.",
            );
            egui::ComboBox::from_id_salt("value-placeholder")
                .selected_text(tr(match self.settings.value_placeholder {
                    ValuePlaceholder::Off => "Sem placeholder",
                    ValuePlaceholder::Outline => "Caixa neutra contornada",
                    ValuePlaceholder::Filled => "Caixa neutra preenchida",
                }))
                .soft_show_ui(ui, |ui| {
                    ui.soft_selectable_value(
                        &mut self.settings.value_placeholder,
                        ValuePlaceholder::Off,
                        tr("Sem placeholder"),
                    );
                    ui.soft_selectable_value(
                        &mut self.settings.value_placeholder,
                        ValuePlaceholder::Outline,
                        tr("Caixa neutra contornada"),
                    );
                    ui.soft_selectable_value(
                        &mut self.settings.value_placeholder,
                        ValuePlaceholder::Filled,
                        tr("Caixa neutra preenchida"),
                    );
                });
            if self.settings.value_placeholder != ValuePlaceholder::Off {
                ui.horizontal(|ui| {
                    ui.label(tr("Cor neutra do placeholder"));
                    if ui
                        .color_edit_button_srgb(&mut self.settings.placeholder_color)
                        .changed()
                    {
                        self.settings.placeholder_color =
                            [crate::processing::luma(self.settings.placeholder_color); 3];
                    }
                });
            }
            let _rm_status_resp = ui_kit::checkbox_tip(
                ui,
                &mut self.settings.remove_dynamic_status,
                "Remover status digitais e alertas dinâmicos (OFF/ON, triângulos, SIM)",
                "Remove status dinâmicos confirmados e indicadores de alerta. Os identificadores PSD/HIPPS/ESD e limites L/LL/H/HH seguem a política explícita de preservação abaixo.",
            );
            let _rm_borders_resp = ui_kit::checkbox_tip(
                ui,
                &mut self.settings.remove_colored_borders,
                "Remover bordas coloridas de alarme (azul/ciano, amarelo, vermelho)",
                "Apaga molduras coloridas de destaque/alarme ao redor de indicadores, válvulas, barras de nível e abas, preservando bordas cinzas, tubulações e selos estáticos.",
            );
            let _ = (rm_unit_resp, rm_val_resp);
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
            }
            ui.add_space(4.);
            ui_kit::section_heading_tip(
                ui,
                "PADRÃO EXPERION PKS / ISA-101",
                "Opções adicionais para telas coloridas/azuis e janelas pop-up do Experion.",
            );
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.experion_monochrome,
                "Converter paleta colorida → Experion monocromático (ISA-101)",
                "Converte fundos coloridos para #C0C0C0, tubulações para #5F5F5F e caixas/vasos para cinza neutro #DDDDDD/#D2D2D2.",
            );
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.preserve_static_labels,
                "Preservar rótulos estáticos e limites",
                "Mantém identificadores e limites L/LL/H/HH; nunca apaga selos PSD/HIPPS/ESD.",
            );
            egui::ComboBox::from_id_salt("safety-seals")
                .selected_text(tr(match self.settings.safety_seals {
                    crate::safety::SealPolicy::Preserve => "Preservar selos PSD/HIPPS/ESD",
                    crate::safety::SealPolicy::Neutralize => {
                        "Neutralizar cor dos selos (com registro)"
                    }
                }))
                .soft_show_ui(ui, |ui| {
                    ui.soft_selectable_value(
                        &mut self.settings.safety_seals,
                        crate::safety::SealPolicy::Preserve,
                        tr("Preservar selos PSD/HIPPS/ESD"),
                    );
                    ui.soft_selectable_value(
                        &mut self.settings.safety_seals,
                        crate::safety::SealPolicy::Neutralize,
                        tr("Neutralizar cor dos selos (com registro)"),
                    );
                });
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.trim_system_chrome,
                "Remover barras do sistema / bordas de pop-up",
                "Remove banner superior de alarmes/rodapé do HMI e ícones/botão X de janelas pop-up.",
            );
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.clean_experion_controls,
                "Remover controles interativos do Experion (SHOW *, CTRL:* / LOCAL/REMOTE)",
                "Remove botões e seletores exclusivos do Experion no canto superior direito (como SHOW * e CTRL: LOCAL | REMOTE), evitando estados ativos no fundo do PI Vision.",
            );
            ui.collapsing(tr("Padrões de controles interativos"), |ui| {
                ui.label(tr("Uma regra por linha. * aceita qualquer sufixo."));
                let mut patterns = self.settings.interactive_controls.join("\n");
                if ui
                    .soft_input_enabled(
                        true,
                        egui::TextEdit::multiline(&mut patterns)
                            .margin(egui::Margin::symmetric(10, 6))
                            .desired_rows(4)
                            .char_limit(4096),
                    )
                    .changed()
                {
                    self.settings.interactive_controls = patterns
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .take(64)
                        .map(str::to_owned)
                        .collect();
                }
            });
            ui.separator();
            ui_kit::section_heading_tip(ui, "SEGMENTAÇÃO ONNX OPCIONAL", "Protege elementos estáticos e complementa a limpeza. O OCR e as heurísticas continuam ativos.");
            ui.horizontal_wrapped(|ui| {
                for mode in [
                    crate::model::OnnxSegMode::Auto,
                    crate::model::OnnxSegMode::ForceOn,
                    crate::model::OnnxSegMode::Off,
                ] {
                    ui.soft_selectable_value(
                        &mut self.settings.onnx_seg_mode,
                        mode,
                        tr(mode.name()),
                    );
                }
            });
            ui.label(
                RichText::new(tr(crate::hmi_seg::status_label()))
                    .small()
                    .color(palette().muted),
            );
            ui.label(RichText::new(tr("Confiança mínima do modelo")).small());
            ui.add_enabled_ui(
                self.settings.onnx_seg_mode != crate::model::OnnxSegMode::Off,
                |ui| {
                    ui_kit::gradient_value_slider(
                        ui,
                        &mut self.settings.onnx_seg_threshold,
                        0.5..=0.95,
                        0.01,
                        "",
                    );
                },
            );
            ui.separator();
            ui_kit::section_heading_tip(
                ui,
                "FUNDO DO DISPLAY",
                "Aplica cor de fundo global (Original, ISA-101, PI Vision Dark ou personalizada).",
            );
            let current = self.settings.background;
            egui::ComboBox::from_id_salt("background")
                .selected_text(tr(bg_name(current)))
                .width(240.)
                .soft_show_ui(ui, |ui| {
                    for (label, color) in [
                        (tr("Original"), None),
                        (tr("ISA-101 · #D9D9D9"), Some([217, 217, 217])),
                        (tr("PI Vision Dark · #1E1E1E"), Some([30, 30, 30])),
                        (tr("Experion PKS Silver · #C0C0C0"), Some([192, 192, 192])),
                    ] {
                        ui.soft_selectable_value(&mut self.settings.background, color, label);
                    }
                });
            if current != self.settings.background {
                self.hex = self
                    .settings
                    .background
                    .map(|c| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]))
                    .unwrap_or_default();
            }
            ui.horizontal(|ui| {
                if let Some(mut rgb) = self.settings.background {
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        self.settings.background = Some(rgb);
                        self.hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                    }
                }
                let r = ui.soft_input_enabled(
                    true,
                    egui::TextEdit::singleline(&mut self.hex)
                        .margin(egui::Margin::symmetric(10, 6))
                        .desired_width(90.),
                );
                if r.changed() {
                    if let Some(rgb) = parse_hex(&self.hex) {
                        self.settings.background = Some(rgb);
                    }
                }
                if ui
                    .soft_selectable_label(self.eyedropper, tr("Conta-gotas"))
                    .on_hover_text(tr(
                        "Clique na imagem ORIGINAL para capturar uma cor de fundo",
                    ))
                    .clicked()
                {
                    self.eyedropper = !self.eyedropper;
                    if self.eyedropper {
                        self.draw = None;
                        self.drag = None;
                    }
                }
            });
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.contrast,
                "Inverter traços neutros no fundo escuro",
                "Converte textos e traços pretos/escuros para claro quando o fundo escolhido é escuro.",
            );
            ui.separator();
            ui_kit::section_heading_tip(
                ui,
                "RESOLUÇÃO DE EXPORTAÇÃO",
                "Define a resolução alvo dos arquivos exportados (PI Vision, Experion, Full HD, QHD ou 4K).",
            );
            self.resolution_selector(ui, true);
        });
    }

    fn review_advanced_panel(&mut self, ui: &mut egui::Ui) {
        Self::section_card(ui, "PÓS-PROCESSAMENTO · AJUSTES AVANÇADOS", |ui| {
            let smoke_advanced = self
                .diagnostics
                .smoke
                .as_ref()
                .is_some_and(|smoke| smoke.stage == 9);
            let advanced = egui::CollapsingHeader::new(tr("Ajustes Avançados"))
                .default_open(false)
                .open(smoke_advanced.then_some(true))
                .show(ui, |ui| {
                    ui_kit::checkbox_tip(
                        ui,
                        &mut self.settings.denoise,
                        "Denoise Bilateral (preserva linhas e tracejados)",
                        "Recomendado apenas para PDFs escaneados ou JPGs com ruído de compressão; suaviza granulação mantendo tracejados (- - -) intactos.",
                    );
                    ui_kit::checkbox_tip(ui, &mut self.settings.background_snap, "Uniformizar fundo", "Uniformiza apenas pixels a até quatro níveis da cor de fundo selecionada, após os demais filtros.");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Intensidade Bilateral")).small());
                        ui_kit::help_tip(
                            ui,
                            "Intensidade do filtro Bilateral após a limpeza OCR (0 a 100%)",
                        );
                    });
                    ui.add_enabled_ui(self.settings.denoise, |ui| ui_kit::percent_slider(ui, &mut self.settings.denoise_strength));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Reforço de escuros (Dark-Boost)")).small());
                        ui_kit::help_tip(
                            ui,
                            "Escurece suavemente apenas traços e textos escuros (luminância < 110) sem alterar o fundo #C0C0C0 nem o interior dos faceplates.",
                        );
                    });
                    ui_kit::percent_slider(ui, &mut self.settings.dark_boost);
                    ui_kit::checkbox_tip(
                        ui,
                        &mut self.settings.sharpness,
                        "Ajuste fino de Nitidez (Unsharp Mask)",
                        "Realça bordas e tags após o redimensionamento com teto seguro contra halos brancos.",
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Força")).small());
                        ui_kit::help_tip(ui, "Força do Unsharp Mask (0 a 100%)");
                    });
                    ui.add_enabled_ui(self.settings.sharpness, |ui| ui_kit::percent_slider(ui, &mut self.settings.detail));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Raio (σ)")).small());
                        ui_kit::help_tip(ui, "Raio sigma do Unsharp Mask (0.5 a 2.0 px)");
                    });
                    ui.add_enabled_ui(self.settings.sharpness, |ui| ui_kit::gradient_value_slider(ui, &mut self.settings.unsharp_radius, 0.5..=2.0, 0.1, " px"));
                    ui_kit::checkbox_tip(
                        ui,
                        &mut self.settings.deskew,
                        "Corrigir inclinação",
                        "Compensa pequenas inclinações detectadas no alinhamento do documento digitalizado.",
                    );
                    ui.label(tr("PDF vetorial em alta qualidade (até 600 DPI)"));
                    if let Some(i) = self.focus {
                        let mut angle = self.pages[i].angle;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(tr("° inclinação")).small());
                            ui_kit::help_tip(ui, "Ajuste manual fino de rotação em graus (-5° a +5°)");
                        });
                        let resp =
                            ui.add_enabled_ui(!self.busy, |ui| ui_kit::gradient_value_slider(ui, &mut angle, -5.0..=5.0, 0.1, "°")).inner;
                        if resp.changed() {
                            self.snapshot_coalesced();
                            self.pages[i].angle = angle;
                            self.pages[i].manual_angle = true;
                            self.invalidate();
                        }
                    }
                    if ui
                        .soft_button(tr("Restaurar Padrão"))
                        .on_hover_text(tr(
                            "Restaura os filtros de pós-processamento para o padrão recomendado",
                        ))
                        .clicked()
                    {
                        self.settings.reset_post_filters();
                    }
                });
            if smoke_advanced {
                advanced
                    .header_response
                    .scroll_to_me(Some(egui::Align::TOP));
            }
            ui.label(
                RichText::new(tr(
                    "Prévia em alta definição, sem reduzir a tela antes da limpeza. OCR automático na primeira revisão da página.",
                ))
                .small()
                .color(palette().muted),
            );
        });
    }

    fn review_qa_panel(&mut self, ui: &mut egui::Ui) {
        Self::section_card(ui, "QA REVIEW · QA GATE", |ui| {
            let p = palette();
            if let Some(ref qa) = self.preview_qa {
                if qa.passed {
                    ui.label(
                        RichText::new(tr("✔ Aprovado no QA Gate · sem resíduos saturados"))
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
                        self.eyedropper = false;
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
