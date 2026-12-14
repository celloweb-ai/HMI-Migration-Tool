use super::*;
impl App {
    pub(super) fn privacy_controls(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(tr("Privacidade"), |ui| {
            if ui.soft_checkbox(&mut self.preferences.ram_only_cache, tr("Desativar cache em disco (somente RAM)")).changed() {
                crate::privacy::configure(self.preferences.ram_only_cache);
                if self.preferences.ram_only_cache {
                    if let Err(error) = crate::privacy::clear_automatic() { self.error(tr(format!("Não foi possível limpar todos os caches anteriores: {error:#}"))); }
                }
            }
            ui.label(RichText::new(tr("Afeta os caches automáticos de OCR e miniaturas. Sessões e inventários são gravados ao salvar ou exportar.")).small());
            if ui.soft_button(tr("Limpar cache de OCR")).clicked() {
                match crate::privacy::clear_ocr() {
                    Ok(count) => self.set_notice(tr(format!("Cache de OCR limpo: {count} arquivos e os resultados em RAM.")), NoticeKind::Success),
                    Err(error) => self.error(tr(format!("Falha ao limpar cache de OCR: {error:#}"))),
                }
            }
        });
    }
}
