use super::*;

impl App {
    fn report_matches_current(&mut self) -> bool {
        if let Some((rev, current)) = self
            .cached_export_current
            .filter(|(rev, _)| *rev == self.content_rev)
        {
            let _ = rev;
            return current;
        }
        let current = self.report.as_ref().is_some_and(|r| {
            r.configuration == export::configuration(&self.selected(), &self.settings)
        });
        self.cached_export_current = Some((self.content_rev, current));
        current
    }

    pub(super) fn export_screen(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Pronto para o PI Vision"));
        ui.label(
            RichText::new(tr(
                "Um pacote contendo exclusivamente as imagens normalizadas PNG ou JPG.",
            ))
            .color(palette().muted),
        );
        ui.add_space(16.);
        let report_current = self.report_matches_current();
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
                    ui.label(format!(
                        "{} · {} × {} px",
                        report.format.name(),
                        report.dimensions.0,
                        report.dimensions.1
                    ));
                    ui.label(report.path.display().to_string());
                    if !report_current {
                        ui.colored_label(
                            palette().warning,
                            tr("Resultado anterior · configuração atual ainda não exportada"),
                        );
                    }
                    if !report.filters_applied.is_empty() {
                        let translated: Vec<_> = report.filters_applied.iter().map(tr).collect();
                        ui.collapsing(tr("Detalhes do processamento"), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{}: {}",
                                    tr("Filtros aplicados"),
                                    translated.join(" · ")
                                ))
                                .small()
                                .color(palette().muted),
                            );
                        });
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
            .filter(|p| p.selected && p.needs_ocr())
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
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("FORMATO DE SAÍDA"))
                    .small()
                    .strong()
                    .color(palette().accent),
            );
            ui_kit::help_tip(
                ui,
                "Exporte em PNG sem perdas ou JPG com qualidade fixa de 95.",
            );
        });
        ui.add_enabled_ui(!self.busy, |ui| self.output_format_selector(ui));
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
                    "{} telas exigem nova análise. Volte a Revisar para conferir as máscaras.",
                    pending_ocr
                )))
                .small()
                .color(palette().warning),
            );
            ui.add_space(6.);
        }
        ui.collapsing(tr("Detalhes do pacote"),|ui| { egui::Frame::new()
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
                        "Perfil ICC sRGB · PNG sem perdas ou JPG com qualidade fixa de 95",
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
        });
        ui.add_space(16.);
    }

    pub(super) fn choose_export(&mut self) {
        if self.busy || self.count() == 0 {
            return;
        }
        if self.step != 3 || self.checked_workflow_limit() != 3 {
            self.set_notice(self.transition_reason(3), NoticeKind::Warning);
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("Pacote ZIP"), &["zip"])
            .set_file_name("PI_Vision_Displays.zip")
            .save_file()
        {
            self.begin_export_to(path);
        }
    }

    pub(super) fn begin_export_to(&mut self, path: PathBuf) -> bool {
        if self.busy || self.step != 3 || self.checked_workflow_limit() != 3 {
            return false;
        }
        let Some(approved) = self
            .review_validation
            .as_ref()
            .map(|v| v.configuration.clone())
        else {
            return false;
        };
        self.dispatch(Task::Export(
            self.selected(),
            self.settings.clone(),
            path,
            approved,
        ));
        self.busy
    }

    pub(super) fn output_format_selector(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.clone();
        let options = [
            (
                OutputFormat::Jpeg,
                "JPG",
                "Compressão JPG com qualidade fixa de 95",
            ),
            (
                OutputFormat::Png,
                "PNG sem perdas",
                "Máxima nitidez sem artefatos de compressão",
            ),
        ];
        ui.horizontal_wrapped(|ui| {
            for (format, label, tip) in options {
                ui.soft_selectable_value(&mut self.settings.output_format, format, tr(label))
                    .on_hover_text(tr(tip));
            }
        });
        if self.settings.output_format != before.output_format {
            self.snapshot_settings_discrete(&before);
        }
    }

    pub(super) fn export_controls(&mut self, ui: &mut egui::Ui) {
        Self::section_card(ui, "Telas incluídas no lote", |ui| {
            ui.label(tr(format!(
                "{} de {} telas selecionadas",
                self.count(),
                self.pages.len()
            )));
            ui.label(
                RichText::new(tr("Para alterar o lote, volte a Selecionar telas."))
                    .small()
                    .color(palette().muted),
            );
            egui::ScrollArea::vertical()
                .id_salt("export-pages")
                .max_height(230.)
                .show(ui, |ui| {
                    for page in self.pages.iter().filter(|p| p.selected) {
                        ui.label(tr(&page.label));
                    }
                });
        });
    }
}
