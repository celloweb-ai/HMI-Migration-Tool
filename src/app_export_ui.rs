use super::*;

impl App {
    pub(super) fn export_screen(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Pronto para o PI Vision"));
        ui.label(
            RichText::new(tr(
                "Um pacote com os fundos JPG/PNG, as tags originais e o registro do processamento.",
            ))
            .color(palette().muted),
        );
        ui.add_space(16.);
        if let Some(report) = self.report.clone() {
            egui::Frame::new()
                .fill(if report.failed > 0 {
                    palette().panel
                } else {
                    palette().success
                })
                .stroke(if report.failed > 0 {
                    Stroke::new(1.0_f32, palette().warning)
                } else {
                    Stroke::NONE
                })
                .corner_radius(10.)
                .inner_margin(22.)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(if report.failed == 0 {
                            "Pacote gerado com sucesso"
                        } else {
                            "Exportação parcial — confira as falhas"
                        }))
                        .size(22.)
                        .strong()
                        .color(palette().accent),
                    );
                    ui.label(tr(format!(
                        "{} telas  ·  {} tags únicas  ·  {:.2} MB",
                        report.exported,
                        report.tags,
                        report.bytes as f64 / 1_000_000.
                    )));
                    ui.label(
                        RichText::new(tr(format!(
                            "{} de {} telas exportadas; {} não exportadas.",
                            report.exported, report.requested, report.failed
                        )))
                        .strong()
                        .color(if report.failed > 0 {
                            palette().warning
                        } else {
                            palette().accent
                        }),
                    );
                    ui.label(report.path.display().to_string());
                    if !report.filters_applied.is_empty() {
                        let translated: Vec<_> = report.filters_applied.iter().map(tr).collect();
                        ui.label(
                            RichText::new(format!(
                                "{}: {}",
                                tr("Filtros aplicados"),
                                translated.join(" · ")
                            ))
                            .small()
                            .color(palette().muted),
                        );
                    }
                    if ui.button(tr("Abrir pasta de destino")).clicked() {
                        let dir = report
                            .path
                            .parent()
                            .filter(|p| !p.as_os_str().is_empty())
                            .unwrap_or_else(|| std::path::Path::new("."));
                        open_folder(dir);
                    }
                    if !report.warnings.is_empty() {
                        ui.label(
                            RichText::new(tr(format!(
                                "{} avisos — confira o manifest.json",
                                report.warnings.len()
                            )))
                            .color(palette().warning),
                        );
                        for w in report.warnings.iter().take(12) {
                            ui.label(RichText::new(tr(w)).small());
                        }
                    }
                });
            ui.add_space(15.);
        }
        let size = self.settings.size();
        let n = self.count();
        let pending_ocr = self
            .pages
            .iter()
            .filter(|p| p.selected && !p.analyzed)
            .count();
        ui.horizontal_wrapped(|ui| {
            stat(ui, tr("TELAS SELECIONADAS"), &n.to_string());
            stat(ui, tr("RESOLUÇÃO"), &format!("{} × {}", size.0, size.1));
            stat(
                ui,
                tr("COR DE FUNDO"),
                &tr(bg_name(self.settings.background)),
            );
            stat(ui, tr("FORMATO"), &tr(self.settings.output_format.name()));
        });
        ui.add_space(12.);
        ui.label(
            RichText::new(tr("RESOLUÇÃO DE SAÍDA"))
                .small()
                .strong()
                .color(palette().accent),
        );
        self.resolution_selector(ui, false);
        ui.add_space(10.);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("FORMATO DE SAÍDA"))
                    .small()
                    .strong()
                    .color(palette().accent),
            );
            ui_kit::help_tip(
                ui,
                "Exporte em JPG compacto (<= 2 MB) e/ou PNG sem perdas (alta nitidez para textos e linhas).",
            );
        });
        self.output_format_selector(ui, false);
        ui.add_space(12.);
        let blocked_pages = self.blocked_pages_cached().to_vec();
        if !blocked_pages.is_empty() {
            egui::Frame::new()
                .fill(palette().panel)
                .stroke(Stroke::new(1.0_f32, palette().danger))
                .corner_radius(8.)
                .inner_margin(12.)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(tr("Exportação bloqueada por regiões sem confirmação numérica"))
                            .strong()
                            .color(palette().danger),
                    );
                    ui.label(
                        RichText::new(tr(
                            "Áreas genéricas antigas ou manuais não podem apagar retângulos inteiros. Refaça o OCR ou confirme/desmarque essas regiões na revisão:",
                        ))
                        .small(),
                    );
                    for name in blocked_pages.iter().take(6) {
                        ui.label(RichText::new(format!("• {name}")).small().color(palette().warning));
                    }
                });
            ui.add_space(8.);
        }
        if pending_ocr > 0 {
            ui.label(
                RichText::new(tr(format!(
                    "{pending_ocr} telas serão analisadas por OCR na exportação. Faça a revisão na etapa 3 para conferir as máscaras."
                )))
                .small()
                .color(palette().warning),
            );
            ui.add_space(6.);
        }
        egui::Frame::new()
            .fill(palette().panel)
            .stroke(Stroke::new(1.0_f32, palette().border))
            .corner_radius(8.)
            .inner_margin(16.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(tr("CONTEÚDO DO PACOTE"))
                        .small()
                        .strong()
                        .color(palette().accent),
                );
                ui.add_space(4.);
                if self.settings.output_format.jpeg() {
                    ui.label(
                        RichText::new("displays/page_0001_TITULO_DA_TELA.jpg")
                            .monospace()
                            .small(),
                    );
                }
                if self.settings.output_format.png() {
                    ui.label(
                        RichText::new("displays/page_0001_TITULO_DA_TELA.png")
                            .monospace()
                            .small(),
                    );
                }
                if self.settings.txt {
                    ui.label(
                        RichText::new("tags/Lista_Tags_Original.txt")
                            .monospace()
                            .small(),
                    );
                }
                if self.settings.xlsx {
                    ui.label(
                        RichText::new("tags/Lista_Tags_Original.xlsx")
                            .monospace()
                            .small(),
                    );
                }
                ui.label(
                    RichText::new(tr("manifest.json + LEIA-ME.txt"))
                        .monospace()
                        .small(),
                );
                ui.add_space(6.);
                ui.label(
                    RichText::new(tr(
                        "Perfil ICC sRGB · JPG 92–95% até 2 MB · PNG sem perdas sem limite de 2 MB",
                    ))
                    .small()
                    .color(palette().muted),
                );
                ui.label(
                    RichText::new(tr(
                        "O tamanho é validado. Telas que ultrapassarem o limite ou falharem serão listadas nos avisos.",
                    ))
                    .small()
                    .color(palette().muted),
                );
                let target_size = self.settings.size();
                let upscaled_hint = self.pixels.as_ref().is_some_and(|px| {
                    let (_, _, cw, ch) = self
                        .focus
                        .and_then(|i| self.pages.get(i))
                        .map(|p| p.crop.to_pixel_rect(px.width(), px.height()))
                        .unwrap_or((0, 0, px.width(), px.height()));
                    target_size.0 > cw || target_size.1 > ch
                });
                let esrgan_hint = matches!(
                    self.settings.super_res,
                    crate::model::SuperResMode::ForceOn
                ) && crate::ocr::models_dir()
                    .is_some_and(|d| d.join("realesrgan_x4.onnx").is_file());
                let active_filters = self
                    .settings
                    .applied_filters_summary(upscaled_hint, esrgan_hint)
                    .into_iter()
                    .map(tr)
                    .collect::<Vec<_>>()
                    .join(" · ");
                ui.add_space(4.);
                ui.label(
                    RichText::new(format!("{}: {active_filters}", tr("Filtros do lote")))
                        .small()
                        .color(palette().accent),
                );
            });
        ui.add_space(16.);
        if ui
            .add_enabled(
                !self.busy && n > 0 && blocked_pages.is_empty(),
                egui::Button::new(
                    RichText::new(tr(format!("Exportar {} telas em um ZIP  →", n)))
                        .color(Color32::WHITE)
                        .strong()
                        .size(18.),
                )
                .fill(TEAL)
                .min_size(Vec2::new(270., 50.)),
            )
            .clicked()
        {
            self.choose_export();
        }
    }

    pub(super) fn choose_export(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("Pacote ZIP"), &["zip"])
            .set_file_name("PI_Vision_Displays.zip")
            .save_file()
        {
            self.report = None;
            self.dispatch(Task::Export(self.selected(), self.settings.clone(), path));
        }
    }

    pub(super) fn output_format_selector(&mut self, ui: &mut egui::Ui, compact: bool) {
        let before = self.settings.clone();
        let options = [
            (
                OutputFormat::Jpeg,
                "JPG compacto",
                "Menor tamanho em disco (qualidade 92–95%, limite de 2 MB por imagem)",
            ),
            (
                OutputFormat::Png,
                "PNG sem perdas",
                "Máxima nitidez sem artefatos de compressão (sem limite de 2 MB)",
            ),
            (
                OutputFormat::Both,
                "JPG + PNG sem perdas",
                "Gera as duas versões de cada tela no mesmo pacote ZIP",
            ),
        ];
        if compact {
            egui::ComboBox::from_id_salt("output_format")
                .selected_text(tr(self.settings.output_format.name()))
                .show_ui(ui, |ui| {
                    for (format, label, _) in options {
                        ui.selectable_value(&mut self.settings.output_format, format, tr(label));
                    }
                });
        } else {
            ui.horizontal_wrapped(|ui| {
                for (format, label, tip) in options {
                    ui.selectable_value(&mut self.settings.output_format, format, tr(label))
                        .on_hover_text(tr(tip));
                }
            });
        }
        if self.settings.output_format != before.output_format {
            self.snapshot_settings_discrete(&before);
            self.report = None;
        }
    }

    pub(super) fn export_controls(&mut self, ui: &mut egui::Ui) {
        Self::section_card(ui, "Saída", |ui| {
            ui.horizontal(|ui| {
                ui.label(tr("Resolução do canvas"));
                ui_kit::help_tip(
                    ui,
                    "Tamanho em pixels das imagens exportadas (Full HD, 2K, Experion 3702×1940, 4K ou 8K)",
                );
            });
            self.resolution_selector(ui, true);
            ui.horizontal(|ui| {
                ui.label(tr("Formato das imagens"));
                ui_kit::help_tip(ui, "Escolha JPG compacto, PNG sem perdas ou ambos");
            });
            self.output_format_selector(ui, true);
            ui.horizontal(|ui| {
                let before_settings = self.settings.clone();
                ui.add_enabled(
                    self.settings.output_format.jpeg(),
                    egui::Slider::new(&mut self.settings.quality, 92..=95)
                        .text(tr("Qualidade JPG")),
                );
                if self.settings.quality != before_settings.quality {
                    self.snapshot_settings_coalesced(&before_settings);
                    self.report = None;
                }
                ui_kit::help_tip(ui, "Qualidade alvo entre 92 e 95 para saída JPG");
            });
            ui.label(
                RichText::new(tr(
                    "Para maior fidelidade em textos pequenos e linhas coloridas, prefira PNG sem perdas. Os arquivos serão maiores.",
                ))
                .small()
                .color(palette().muted),
            );
        });
        Self::section_card(ui, "LOTE DE EXPORTAÇÃO", |ui| {
            ui.label(tr(format!(
                "{} de {} telas selecionadas",
                self.count(),
                self.pages.len()
            )));
            ui.label(
                RichText::new(tr(
                    "Todas as telas marcadas serão convertidas no mesmo ZIP, independentemente da tela aberta na revisão.",
                ))
                .small()
                .color(palette().muted),
            );
            let mut choose = None;
            ui.horizontal(|ui| {
                if ui.button(tr("Selecionar todas")).clicked() {
                    choose = Some(true);
                }
                if ui.button(tr("Nenhuma")).clicked() {
                    choose = Some(false);
                }
            });
            let mut changed = false;
            if let Some(selected) = choose {
                if self.pages.iter().any(|p| p.selected != selected) {
                    self.snapshot();
                    for page in &mut self.pages {
                        page.selected = selected;
                    }
                    changed = true;
                }
            }
            let mut toggled_idx = None;
            egui::CollapsingHeader::new(tr("Telas incluídas no lote"))
                .default_open(self.pages.len() <= 6)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("export-pages")
                        .max_height(145.)
                        .show(ui, |ui| {
                            for (idx, page) in self.pages.iter().enumerate() {
                                let badge = if page.analyzed { "●" } else { "○" };
                                let mut sel = page.selected;
                                if ui
                                    .checkbox(&mut sel, format!("{badge}  {}", tr(&page.label)))
                                    .changed()
                                {
                                    toggled_idx = Some((idx, sel));
                                }
                            }
                        });
                });
            if let Some((idx, sel)) = toggled_idx {
                self.snapshot();
                self.pages[idx].selected = sel;
                changed = true;
            }
            if changed {
                self.range = range_text(&self.pages);
                self.bump_content();
                self.dirty = true;
                self.report = None;
            }
        });
        Self::section_card(ui, "LISTA DE TAGS ORIGINAIS", |ui| {
            let before_lists = self.settings.clone();
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.txt,
                "Texto UTF-8 (.txt)",
                "Inclui arquivo .txt com as tags, unidades e coordenadas reconhecidas",
            );
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.xlsx,
                "Excel (.xlsx) com duas abas",
                "Inclui planilha .xlsx estruturada com tags originais e resumo por tela",
            );
            if self.settings != before_lists {
                self.snapshot_settings_discrete(&before_lists);
                self.report = None;
            }
        });
        Self::section_card(ui, "PROCESSAMENTO EM STREAMING", |ui| {
            ui.label(
                RichText::new(tr(
                    "Cada tela é carregada, processada e gravada no ZIP antes da próxima. Cancelar remove o arquivo temporário.",
                ))
                .small()
                .color(palette().muted),
            );
            ui.add_space(4.);
            if ui.button(tr("Salvar sessão de revisão")).clicked() {
                self.save();
            }
        });
    }
}
