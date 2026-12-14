use super::*;

fn export_button(
    ui: &mut egui::Ui,
    busy: bool,
    selected: usize,
    unconfirmed: usize,
) -> egui::Response {
    ui.soft_add_enabled(
        !busy && selected > 0 && unconfirmed == 0,
        egui::Button::new(
            RichText::new(tr(format!("Exportar {} telas em um ZIP  →", selected)))
                .color(ui_kit::contrast_text(palette().accent))
                .strong()
                .size(18.),
        )
        .fill(palette().accent)
        .min_size(Vec2::new(270., 50.)),
    )
}

impl App {
    pub(super) fn export_screen(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Pronto para o PI Vision"));
        ui.label(
            RichText::new(tr(
                "Um pacote contendo exclusivamente as imagens normalizadas PNG ou JPG.",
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
                .soft_show(ui, |ui| {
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
                    if ui.soft_button(tr("Abrir pasta de destino")).clicked() {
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
                                "{} avisos de processamento",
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
                "Exporte em PNG sem perdas ou JPG com qualidade configurável.",
            );
        });
        self.output_format_selector(ui, false);
        ui.add_space(12.);
        let blocked_pages = self.blocked_pages_cached().to_vec();
        if !blocked_pages.is_empty() {
            egui::Frame::new()
                .fill(palette().panel)
                .stroke(Stroke::new(1.0_f32, palette().danger))
                .corner_radius(14.)
                .inner_margin(12.)
                .soft_show(ui, |ui| {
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
            .corner_radius(14.)
            .inner_margin(16.)
            .soft_show(ui, |ui| {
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
                        RichText::new("displays/page_0001_SCREEN_TITLE.jpg")
                            .monospace()
                            .small(),
                    );
                }
                if self.settings.output_format.png() {
                    ui.label(
                        RichText::new("displays/page_0001_SCREEN_TITLE.png")
                            .monospace()
                            .small(),
                    );
                }
                ui.add_space(6.);
                ui.label(
                    RichText::new(tr(
                        "Perfil ICC sRGB · PNG sem perdas ou JPG com qualidade configurável",
                    ))
                    .small()
                    .color(palette().muted),
                );
                ui.label(
                    RichText::new(tr(
                        "Telas que falharem serão listadas nos avisos. Confira o resultado da exportação.",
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
                let active_filters = self
                    .settings
                    .applied_filters_summary(self.settings.background, upscaled_hint)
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
        if export_button(ui, self.busy, n, blocked_pages.len()).clicked() {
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
                "JPG",
                "Compressão JPG com qualidade configurável e sem limite de tamanho artificial",
            ),
            (
                OutputFormat::Png,
                "PNG sem perdas",
                "Máxima nitidez sem artefatos de compressão",
            ),
        ];
        if compact {
            egui::ComboBox::from_id_salt("output_format")
                .selected_text(tr(self.settings.output_format.name()))
                .soft_show_ui(ui, |ui| {
                    for (format, label, _) in options {
                        ui.soft_selectable_value(
                            &mut self.settings.output_format,
                            format,
                            tr(label),
                        );
                    }
                });
        } else {
            ui.horizontal_wrapped(|ui| {
                for (format, label, tip) in options {
                    ui.soft_selectable_value(&mut self.settings.output_format, format, tr(label))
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
                    "Tamanho em pixels das imagens exportadas (PI Vision, Experion 3702×1940, Full HD, QHD ou 4K)",
                );
            });
            self.resolution_selector(ui, true);
            ui.horizontal(|ui| {
                ui.label(tr("Formato das imagens"));
                ui_kit::help_tip(ui, "Escolha JPG compacto ou PNG sem perdas");
            });
            self.output_format_selector(ui, true);
            ui.horizontal(|ui| {
                ui.label(tr("Qualidade JPG"));
                ui_kit::help_tip(ui, "Qualidade alvo entre 92 e 95 para saída JPG");
            });
            let before_settings = self.settings.clone();
            let mut quality = f32::from(self.settings.quality);
            ui.add_enabled_ui(self.settings.output_format.jpeg(), |ui| {
                ui_kit::gradient_value_slider(ui, &mut quality, 92.0..=95.0, 1.0, "");
            });
            self.settings.quality = quality.round().clamp(92., 95.) as u8;
            if self.settings.quality != before_settings.quality {
                self.snapshot_settings_coalesced(&before_settings);
                self.report = None;
            }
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
                if ui.soft_button(tr("Selecionar todas")).clicked() {
                    choose = Some(true);
                }
                if ui.soft_button(tr("Nenhuma")).clicked() {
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
                                    .soft_checkbox(
                                        &mut sel,
                                        format!("{badge}  {}", tr(&page.label)),
                                    )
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
        Self::section_card(ui, "PROCESSAMENTO EM STREAMING", |ui| {
            ui.label(
                RichText::new(tr(
                    "Cada tela é carregada, processada e gravada no ZIP antes da próxima. Cancelar remove o arquivo temporário.",
                ))
                .small()
                .color(palette().muted),
            );
            ui.add_space(4.);
            if ui.soft_button(tr("Salvar sessão de revisão")).clicked() {
                self.save();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_control_stays_disabled_for_busy_empty_or_unconfirmed_selections() {
        let context = egui::Context::default();
        for (busy, selected, unconfirmed, enabled) in [
            (true, 1, 0, false),
            (false, 0, 0, false),
            (false, 1, 1, false),
            (false, 2, 0, true),
        ] {
            let _ = context.run(egui::RawInput::default(), |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    let button = export_button(ui, busy, selected, unconfirmed);
                    assert_eq!(button.enabled(), enabled);
                });
            });
        }
    }
}
