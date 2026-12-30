use super::*;

#[path = "app_export_name.rs"]
mod export_name;

impl App {
    pub(super) fn export_page(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("export-package-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width().min(1120.);
                let gutter = ((ui.available_width() - width) * 0.5).max(0.);
                ui.add_space(18.);
                ui.horizontal(|ui| {
                    ui.add_space(gutter);
                    ui.allocate_ui_with_layout(
                        Vec2::new(width, 0.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(width);
                            self.export_summary(ui);
                        },
                    );
                });
            });
    }

    fn export_summary(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Exportar pacote"));
        let partial = self.export.report.as_ref().is_some_and(|r| r.failed > 0);
        let latest = self.export.last_error.is_none() && (partial || self.report_matches_current());
        if let Some(error) = &self.export.last_error {
            ui.colored_label(
                palette().warning,
                RichText::new(tr("Falha ao exportar. Confira o erro e tente novamente.")).strong(),
            );
            ui.label(tr(error));
        } else if latest {
            self.export_report_panel(ui);
        }
        ui.label(tr(
            "Imagens normalizadas e inventário de tags em um único ZIP.",
        ));
        ui.add_space(16.);
        let (w, h) = self.project.settings.size();
        ui.label(
            RichText::new(tr(if self.count() == 1 {
                format!("1 tela selecionada · {w} × {h} px")
            } else {
                format!("{} telas selecionadas · {w} × {h} px", self.count())
            }))
            .strong(),
        );
        ui.add_space(20.);
        let mut cards = vec![
            ("PNG", "Sem perdas", "Uma imagem por tela, com os mesmos pixels da prévia normalizada. Referência de maior fidelidade."),
            ("JPG", "Com perdas · qualidade 100", "Uma cópia de cada tela para uso em sistemas que exigem JPG."),
            ("XLSX", "Inventário de tags", "Tags.xlsx com os tags lidos por OCR, leituras originais, unidades associadas e coordenadas."),
        ];
        if self.project.settings.png_only {
            cards.remove(1);
        }
        if ui.available_width() >= 780. {
            ui.columns(cards.len(), |columns| {
                for (column, (format, title, tip)) in columns.iter_mut().zip(cards) {
                    Self::export_content_card(column, format, title, tip, 190.);
                }
            });
        } else {
            for (format, title, tip) in cards {
                Self::export_content_card(ui, format, title, tip, 118.);
                ui.add_space(8.);
            }
        }
        ui.add_space(18.);
        if self.workflow_limit() != 3 {
            ui.colored_label(
                palette().warning,
                tr("A revisão precisa ser validada antes de salvar o pacote."),
            );
        } else if let Some(validation) = self
            .flow
            .review_validation
            .as_ref()
            .filter(|v| !v.issues.is_empty())
        {
            let affected = validation
                .issues
                .iter()
                .map(|issue| issue.page_id)
                .collect::<std::collections::HashSet<_>>()
                .len();
            ui.colored_label(
                palette().warning,
                RichText::new(tr("Exportação disponível com avisos de QA")).strong(),
            );
            ui.label(tr(format!(
                "Telas com pendências no lote: {affected}. Todas serão incluídas no ZIP."
            )));
            ui.label(tr("Volte à revisão para conferir as ocorrências ou escolha Exportar ZIP para continuar."));
        } else if self.export.last_error.is_none() && !latest {
            ui.label(
                RichText::new(tr("Pacote pronto para exportação"))
                    .strong()
                    .color(palette().accent),
            );
        }
        ui.add_space(10.);
        ui.label(
            RichText::new(tr(
                "A cobertura integral do OCR exige uma lista de referência por tela.",
            ))
            .small()
            .color(palette().muted),
        );
        ui.label(RichText::new(tr("O fundo conserva unidades e limites fixos. As leituras retiradas continuam no inventário quando associadas a uma tag.")).small().color(palette().muted));
        if !latest && self.export.last_error.is_none() {
            ui.add_space(18.);
            ui.label(
                RichText::new(tr("Escolha o destino na janela de salvamento."))
                    .small()
                    .color(palette().muted),
            );
        }
        if !latest && self.export.report.is_some() {
            ui.collapsing(tr("Resultado anterior"), |ui| self.export_report_panel(ui));
        }
    }

    pub(super) fn export_action(&mut self, ui: &mut egui::Ui) {
        let ready = self.workflow_limit() == 3 && self.count() > 0 && !self.worker.busy;
        let export = ui.soft_add_enabled(ready,egui::Button::new(RichText::new(tr("Exportar ZIP")).strong().color(ui_kit::contrast_text(palette().accent))).fill(palette().accent).min_size(Vec2::new(210.,44.)))
            .help_on_hover(tr("Escolha onde salvar o pacote. O pacote inclui PNG, Tags.xlsx e a cópia JPG quando habilitada."));
        if self.export.last_error.is_some()
            || self.export.report.as_ref().is_some_and(|r| r.failed > 0)
            || !self.report_matches_current()
        {
            ui_kit::prompt_action(ui, &export);
        }
        if export.clicked() {
            self.choose_export();
        }
    }

    fn export_content_card(ui: &mut egui::Ui, format: &str, title: &str, tip: &str, height: f32) {
        egui::Frame::new()
            .fill(palette().panel)
            .stroke(Stroke::new(1.0_f32, palette().border))
            .corner_radius(10.)
            .inner_margin(18.)
            .soft_show(ui, |ui| {
                ui.set_min_height(height - 36.);
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format)
                        .strong()
                        .size(18.)
                        .color(palette().muted),
                );
                ui.add_space(8.);
                ui.label(
                    RichText::new(tr(title))
                        .strong()
                        .size(18.)
                        .color(palette().text),
                );
                ui.label(tr(tip));
            });
    }

    pub(super) fn report_matches_current(&mut self) -> bool {
        if self.export.report.is_none() {
            return false;
        }
        let key = self.workflow_key();
        if let Some((rev, current)) = self
            .export
            .cached_current
            .filter(|(rev, _)| Some(*rev) == key)
        {
            let _ = rev;
            return current;
        }
        let current = self.export.report.as_ref().is_some_and(|r| {
            r.configuration == export::configuration(&self.selected(), &self.project.settings)
        });
        self.export.cached_current = key.map(|k| (k, current));
        current
    }

    pub(super) fn export_report_panel(&mut self, ui: &mut egui::Ui) {
        let report_current = self.report_matches_current();
        if let Some(report) = self.export.report.clone() {
            let attention = report.failed > 0 || report.qa_warning_screens > 0;
            egui::Frame::new()
                .fill(if attention {
                    palette().panel
                } else {
                    palette().success
                })
                .stroke(if attention {
                    Stroke::new(1.0_f32, palette().warning)
                } else {
                    Stroke::NONE
                })
                .corner_radius(10.)
                .inner_margin(22.)
                .soft_show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(if report.failed > 0 {
                            "Exportação parcial — confira as falhas"
                        } else if report.qa_warning_screens > 0 {
                            "Pacote gerado com avisos de QA"
                        } else {
                            "Pacote gerado com sucesso"
                        }))
                        .size(22.)
                        .strong()
                        .color(palette().accent),
                    );
                    ui.label(format!(
                        "{} {}  ·  {} {}  ·  {} {}  ·  {:.2} MB",
                        report.exported,
                        tr(if report.exported == 1 {
                            "tela"
                        } else {
                            "telas"
                        }),
                        report.tags,
                        tr(if report.tags == 1 {
                            "tag única"
                        } else {
                            "tags únicas"
                        }),
                        report.occurrences,
                        tr(if report.occurrences == 1 {
                            "ocorrência"
                        } else {
                            "ocorrências"
                        }),
                        report.bytes as f64 / 1_000_000.
                    ));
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
                        tr(report.format.name()),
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
                        egui::CollapsingHeader::new(
                            RichText::new(tr(format!(
                                "{} avisos de processamento",
                                report.warnings.len()
                            )))
                            .color(palette().warning),
                        )
                        .default_open(report.failed > 0)
                        .show(ui, |ui| {
                            for w in &report.warnings {
                                ui.label(RichText::new(tr(w)).small());
                            }
                        });
                    }
                });
            ui.add_space(15.);
        }
    }

    pub(super) fn choose_export(&mut self) {
        if self.worker.busy || self.count() == 0 {
            return;
        }
        if self.flow.step != 3 || self.checked_workflow_limit() != 3 {
            self.set_notice(self.transition_reason(2), NoticeKind::Warning);
        } else {
            #[cfg(not(test))]
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(tr("Pacote ZIP"), &["zip"])
                .set_file_name(export_name::suggest(&self.project.pages))
                .save_file()
            {
                self.begin_export_to(path);
            }
        }
    }

    pub(super) fn begin_export_to(&mut self, path: PathBuf) -> bool {
        if self.worker.busy || self.flow.step != 3 || self.checked_workflow_limit() != 3 {
            return false;
        }
        let Some(approved) = self
            .flow
            .review_validation
            .as_ref()
            .map(|v| v.configuration.clone())
        else {
            return false;
        };
        self.export.last_error = None;
        self.dispatch(Task::Export(
            self.selected(),
            self.project.settings.clone(),
            path,
            approved,
        ));
        self.worker.busy
    }
}
