use super::*;

impl App {
    pub(super) fn can_import_inventory(&self, has_regions: bool) -> bool {
        has_regions && !self.worker.busy && !self.review_draft_dirty()
    }

    pub(super) fn inventory_buttons(&mut self, ui: &mut egui::Ui, has_regions: bool) {
        ui.menu_button(tr("Inventário"),|ui| {
        if ui
            .soft_add_enabled(
                has_regions && !self.worker.busy,
                egui::Button::new(tr("Exportar inventário…")),
            )
            .help_on_hover(tr("Salva uma cópia do inventário em CSV, Excel ou JSON. O ZIP final já inclui Tags.xlsx automaticamente, sem esta ação."))
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(tr("CSV UTF-8"), &["csv"])
                .add_filter(tr("Planilha Excel"), &["xlsx"])
                .add_filter("JSON", &["json"])
                .set_file_name(tr("inventario.csv"))
                .save_file()
            {
                self.dispatch(Task::ExportInventory(
                    self.selected(),
                    self.project.settings.clone(),
                    path,
                ));
            }
        }
        if ui
            .soft_add_enabled(
                self.can_import_inventory(has_regions),
                egui::Button::new(tr("Importar inventário…")),
            )
            .help_on_hover(tr("Importa correções de texto, tipo e posição. As colunas unit e value são informativas. Edite os vínculos na revisão de cada leitura."))
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(tr("Inventário CSV / XLSX / JSON"), &["csv", "xlsx", "json"])
                .pick_file()
            {
                self.dispatch(Task::ImportInventory(self.selected(), path));
            }
        }
        ui.label(RichText::new(tr("Inventário separado: coordenadas normalizadas e em pixels da imagem final exportada.")).small().color(palette().muted));
        });
    }
}

#[test]
fn inventory_import_stays_disabled_until_review_edits_are_resolved() {
    let (mut app, _out, _work) = regression::app(&egui::Context::default());
    assert!(app.can_import_inventory(true));
    assert!(!app.can_import_inventory(false));
    app.review.workspace.adjustment = Some(app_review_workspace::Adjustment {
        baseline: app.project.settings.clone(),
        value: app.project.settings.clone(),
        rules_text: "changed".into(),
    });
    assert!(!app.can_import_inventory(true));
    app.discard_review_drafts();
    assert!(app.can_import_inventory(true));
    app.worker.busy = true;
    assert!(!app.can_import_inventory(true));
}
