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

    pub(super) fn export_report_panel(&mut self, ui: &mut egui::Ui) {
        Self::section_card(ui, "Pacote de saída", |ui| {
            ui.label(tr("PNG sem perdas + JPG de qualidade 100 + Tags.xlsx"));
            ui.label(tr(
                "Perfil fixo: 3072 × 1806 px. Revise as pendências e use Exportar ZIP.",
            ));
        });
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
    }

    pub(super) fn choose_export(&mut self) {
        if self.busy || self.count() == 0 {
            return;
        }
        if self.step != 2 || self.checked_workflow_limit() != 3 {
            self.set_notice(self.transition_reason(2), NoticeKind::Warning);
        } else {
            #[cfg(not(test))]
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(tr("Pacote ZIP"), &["zip"])
                .set_file_name("PI_Vision_Displays.zip")
                .save_file()
            {
                self.begin_export_to(path);
            }
        }
    }

    pub(super) fn begin_export_to(&mut self, path: PathBuf) -> bool {
        if self.busy || self.step != 2 || self.checked_workflow_limit() != 3 {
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
}
