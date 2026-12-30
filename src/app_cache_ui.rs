use super::*;
impl App {
    pub(super) fn cache_controls(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(tr("Armazenamento local"), |ui| {
            if ui.soft_checkbox(&mut self.shell.preferences.ram_only_cache, tr("Desativar cache em disco (somente RAM)"))
                .help_on_hover(tr("Mantém os resultados temporários apenas na memória. Ao encerrar o app, eles são perdidos e o OCR pode precisar ser executado novamente. Sessões e exportações são salvas normalmente."))
                .changed() {
                crate::privacy::configure(self.shell.preferences.ram_only_cache);
                if self.shell.preferences.ram_only_cache {
                    if let Err(error) = crate::privacy::clear_automatic() { self.error(tr(format!("Não foi possível limpar todos os caches anteriores: {error:#}"))); }
                }
            }
            ui.label(RichText::new(tr("Afeta os caches automáticos de OCR e miniaturas. Sessões e inventários são gravados ao salvar ou exportar.")).small());
            if ui.soft_button(tr("Limpar cache de OCR"))
                .help_on_hover(tr("Apaga os resultados temporários de reconhecimento na memória e no disco. Não remove origens, sessões ou arquivos exportados; a próxima análise pode demorar mais."))
                .clicked() {
                match crate::privacy::clear_ocr() {
                    Ok(count) => self.set_notice(tr(format!("Cache de OCR limpo: {count} arquivos e os resultados em RAM.")), NoticeKind::Success),
                    Err(error) => self.error(tr(format!("Falha ao limpar cache de OCR: {error:#}"))),
                }
            }
        });
    }
}
