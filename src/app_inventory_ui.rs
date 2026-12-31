use super::*;

impl App {
    fn inventory_available(&self, has_regions: bool) -> bool {
        has_regions && !self.worker.busy && !self.review_draft_dirty()
    }

    fn missing_inventory_page(&self) -> Option<&Page> {
        self.project
            .pages
            .iter()
            .find(|p| p.selected && p.needs_ocr())
    }

    pub(super) fn inventory_buttons(&mut self, ui: &mut egui::Ui, has_regions: bool) {
        ui.menu_button(tr("Inventário"),|ui| {
        let available = self.inventory_available(has_regions);
        let missing = self.missing_inventory_page();
        if self.review_draft_dirty() {
            ui.label(tr("Aplique ou descarte as alterações da revisão antes de importar ou exportar o inventário."));
        } else if let Some(page) = missing {
            ui.label(format!("{} · {}", page.label, tr("Execute o OCR antes de exportar o inventário.")));
        }
        if ui
            .soft_add_enabled(
                available && missing.is_none(),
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
                match crate::session::disk_revision(&path) {
                    Ok(expected) => self.dispatch(Task::ExportInventory(
                        self.selected(),
                        self.project.settings.clone(),
                        path,
                        expected,
                    )),
                    Err(error) => self.error(error.to_string()),
                }
            }
        }
        if ui
            .soft_add_enabled(
                available,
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
fn inventory_import_and_export_stay_disabled_until_review_edits_are_resolved() {
    let (mut app, _out, _work) = regression::app(&egui::Context::default());
    assert!(app.inventory_available(true));
    assert!(!app.inventory_available(false));
    app.review.workspace.adjustment = Some(app_review_workspace::Adjustment {
        baseline: app.project.settings.clone(),
        value: app.project.settings.clone(),
        rules_text: "changed".into(),
    });
    assert!(!app.inventory_available(true));
    app.discard_review_drafts();
    assert!(app.inventory_available(true));
    app.worker.busy = true;
    assert!(!app.inventory_available(true));
}

#[test]
fn inventory_export_uses_only_the_applied_text_in_all_formats() {
    let (mut app, _out, _work) = regression::app(&egui::Context::default());
    let src = regression::source("inventory-draft");
    let mut page = Page::new(0, "A".into(), src.clone());
    page.selected = true;
    page.analyzed = true;
    page.regions.push(
        serde_json::from_value(serde_json::json!({
            "text":"PT-100","kind":"Tag","manual":false,"remove":false,
            "rect":{"x":0.25,"y":0.25,"w":0.25,"h":0.25}
        }))
        .unwrap(),
    );
    app.project.pages.push(page);
    app.selection.focus = Some(0);
    for apply in [false, true] {
        app.open_region_draft(0, 0);
        app.review.workspace.draft.as_mut().unwrap().value.text = "PT-200".into();
        assert!(!app.inventory_available(true));
        assert!(app.review_draft_dirty());
        if apply {
            assert!(app.apply_region_draft());
        } else {
            app.discard_review_drafts();
        }
        assert!(app.inventory_available(true));
        let rows = crate::inventory::collect(
            &app.selected(),
            &app.project.settings,
            &AtomicBool::new(false),
            |_, _, _| {},
        )
        .unwrap();
        for format in ["csv", "xlsx", "json"] {
            let file = crate::inventory::encode(&rows, format).unwrap();
            let decoded = crate::inventory::decode(&file, format).unwrap();
            assert_eq!(decoded[0].text, if apply { "PT-200" } else { "PT-100" });
        }
    }
    std::fs::remove_file(src.path()).unwrap();
}

#[test]
fn all_selected_inventory_sources_must_still_match_the_ocr() {
    let (mut app, _out, _work) = regression::app(&egui::Context::default());
    let src = regression::source("inventory-preflight");
    app.shell.demo_temp_paths.push(src.path().clone());
    app.project.pages = (0..2)
        .map(|id| {
            let mut p = Page::new(id, format!("P{id}"), src.clone());
            p.selected = true;
            p.analyzed = id == 0;
            p
        })
        .collect();
    assert_eq!(app.missing_inventory_page().unwrap().id, 1);
    app.project.pages[1].analyzed = true;
    assert!(app.missing_inventory_page().is_none());
    std::fs::write(src.path(), b"changed").unwrap();
    assert!(app.missing_inventory_page().is_some());
}
