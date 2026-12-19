use super::*;

impl App {
    pub(super) fn inventory_buttons(&mut self, ui: &mut egui::Ui, has_regions: bool) {
        ui.menu_button(tr("Inventário"),|ui| {
        if ui
            .soft_add_enabled(
                has_regions && !self.busy,
                egui::Button::new(tr("Exportar inventário…")),
            )
            .help_on_hover(tr("Salva uma cópia do inventário em CSV, Excel ou JSON. O ZIP final já inclui Tags.xlsx automaticamente, sem esta ação."))
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(tr("CSV UTF-8"), &["csv"])
                .add_filter(tr("Planilha Excel"), &["xlsx"])
                .add_filter("JSON", &["json"])
                .set_file_name("inventario.csv")
                .save_file()
            {
                self.dispatch(Task::ExportInventory(
                    self.selected(),
                    self.settings.clone(),
                    path,
                ));
            }
        }
        if ui
            .soft_add_enabled(
                has_regions && !self.busy,
                egui::Button::new(tr("Importar inventário…")),
            )
            .help_on_hover(tr("Carrega correções de texto e associação de um inventário exportado por este app. As unidades continuam protegidas e a política de limpeza automática é mantida."))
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
