//! The editor changes a transient draft; Apply is its only data transaction.
use super::*;
use app_review_workspace::Action;

impl App {
    pub(super) fn review_region_editor(&mut self, ui: &mut egui::Ui) {
        let Some(mut draft) = self.workspace.draft.clone() else {
            return;
        };
        let before = draft.value.clone();
        let association = (draft.tag, draft.unit);
        ui.horizontal_wrapped(|ui| {
            if ui.soft_button(tr("Voltar à lista")).clicked()
                && !self.guard_review(Action::CloseEditor)
            {
                self.close_review_editor();
            }
            ui.label(RichText::new(tr("Corrigir análise")).strong());
        });
        if self.workspace.draft.is_none() {
            return;
        }
        self.review_problem_navigation(ui);
        if self
            .workspace
            .draft
            .as_ref()
            .is_none_or(|current| current.page != draft.page || current.base.uid != draft.base.uid)
        {
            return;
        }
        let height = (ui.available_height() - 48.).max(64.);
        egui::ScrollArea::vertical().id_salt("review-editor-body").max_height(height).auto_shrink([false,false]).show(ui,|ui|{
            if let Some(index)=self.pages[draft.page].regions.iter().position(|p|p.uid==draft.base.uid) {
                if let Some(reason)=crate::review::issue(&self.pages[draft.page],index){ui.label(RichText::new(tr(reason)).strong());}
            }
            ui.label(tr("Texto reconhecido"));
            let text_response=ui.soft_input_enabled(true,egui::TextEdit::singleline(&mut draft.value.text).id(egui::Id::new(("region-draft-text",draft.value.uid))).desired_width(f32::INFINITY))
                .help_on_hover(tr("Corrija o texto da ocorrência. Use Remover ou Aceitar análise para confirmar. Tab muda de campo sem salvar."));
            if self.workspace.editor_focus{text_response.request_focus();self.workspace.editor_focus=false;}

            ui.label(tr("Classificação"));
            egui::ComboBox::from_id_salt("draft-kind").selected_text(tr(draft.value.kind.name())).soft_show_ui(ui,|ui|{
                for kind in [Kind::Value,Kind::Tag,Kind::Unit,Kind::Label,Kind::Status,Kind::Alarm,Kind::Interlock] {
                    ui.soft_selectable_value(&mut draft.value.kind,kind,tr(kind.name()));
                }
            }).response.help_on_hover(tr("O tipo distingue leitura dinâmica, unidade, identificador e conteúdo estático. Confirme uma mudança de classificação antes de separar número e unidade."));
            let treatment=match draft.value.kind {
                Kind::Value if crate::numeric::parse_numeric_reading(&draft.value.text).is_some_and(|r|r.has_unit_suffix)=>"O número e a unidade ocupam a mesma região. Separe para preservar a unidade.",
                Kind::Value=>"Após confirmar os limites numéricos, a leitura será retirada. O valor original permanece no inventário.",
                Kind::Unit=>"Unidade sempre preservada.",
                Kind::Status|Kind::Alarm=>"MOS permanece em retângulo cinza claro. Estados dinâmicos confirmados são retirados. L, LL, H e HH são preservados.",
                Kind::Protect=>"Os pixels desta área serão preservados. A proteção tem prioridade sobre a limpeza.",
                _=>"Texto, identificador e contornos estáticos são preservados.",
            };
            ui.separator();ui.label(RichText::new(tr("Tratamento previsto")).strong());ui.label(tr(treatment));
            if draft.value.kind==Kind::Value {
                let compound=crate::numeric::parse_numeric_reading(&draft.value.text).is_some_and(|r|r.has_unit_suffix);
                let classified=draft.base.kind==Kind::Value;
                if ui.soft_add_enabled(compound&&classified,egui::Button::new(tr("Separar valor e unidade")))
                    .help_on_hover(tr("Mostra os limites comprovados do número e da unidade. Confirme em Remover para retirar apenas o número e preservar a unidade."))
                    .clicked(){self.workspace.draft=Some(draft.clone());self.split_draft();draft=self.workspace.draft.clone().unwrap();}
                if !classified {ui.label(tr("Confirme a classificação Valor antes de separar a leitura."));}
                if let Some(split)=&draft.split {ui.label(tr(format!("Prévia: retirar {} · preservar {}",split.number,split.unit)));}
                let ocr_possible=draft.value.text.trim().is_empty()&&!draft.value.numeric_only&&!self.busy&&draft.version.is_some();
                if ui.soft_add_enabled(ocr_possible,egui::Button::new(tr("Reconhecer texto nesta região")))
                    .help_on_hover(tr("Reconhece uma leitura Valor com campo vazio e sem confirmação numérica. O resultado vai ao rascunho; confira e aplique para incorporá-lo."))
                    .clicked(){self.workspace.draft=Some(draft.clone());self.recognize_draft();}
                if !draft.value.text.trim().is_empty(){ui.label(RichText::new(tr("OCR local disponível para uma leitura Valor com texto vazio e sem limites confirmados.")).small());}
                ui.separator();ui.label(RichText::new(tr("Associação para o inventário")).strong());
                ui.label(tr("Opcional. Sem associação mantém o vínculo em branco e não bloqueia a exportação."));
                for (kind,selected,label) in [(Kind::Tag,&mut draft.tag,"Tag"),(Kind::Unit,&mut draft.unit,"Unidade")] {
                    ui.label(tr(label));
                    egui::ComboBox::from_id_salt(("draft-association",kind.name())).width(ui.available_width().min(250.))
                        .selected_text(selected.and_then(|uid|self.pages[draft.page].regions.iter().find(|r|r.uid==uid)).map_or_else(||tr("Sem associação"),|r|r.text.clone()))
                        .soft_show_ui(ui,|ui|{
                            ui.soft_selectable_value(selected,None,tr("Sem associação"));
                            for r in self.pages[draft.page].regions.iter().filter(|r|r.kind==kind){
                                ui.soft_selectable_value(selected,Some(r.uid),format!("{} · #{}",r.text,r.uid));
                            }
                        }).response.help_on_hover(tr("Escolhe o vínculo desta ocorrência pelo identificador. Essa escolha não autoriza nova remoção de pixels."));
                }
            }
            ui.separator();
            ui.label(tr("A ocorrência pisca na imagem original. A imagem normalizada mantém apenas o resultado da conversão."));
        });
        let value_changed = before != draft.value;
        if value_changed {
            draft.split = None;
            draft.value.numeric_only = false;
            draft.value.number_bbox = None;
            draft.value.independently_confirmed = false;
        }
        if association != (draft.tag, draft.unit) {
            draft.association_changed = draft.initial_link != Some((draft.tag, draft.unit));
        }
        let changed = value_changed || association != (draft.tag, draft.unit);
        if self.workspace.draft.is_some() {
            self.workspace.draft = Some(draft);
            if changed {
                self.draft_changed();
            }
        }
        ui.separator();
        ui.horizontal_wrapped(|ui|{
            let valid=self.workspace.draft.as_ref().is_some_and(|d|d.valid_data());
            let remove=self.workspace.draft.as_ref().is_some_and(|d| !crate::safety::preserved_alarm_limit(&d.value) && !crate::safety::preserved_badge(&d.value) && (d.value.kind==Kind::Value || d.value.kind==Kind::Status));
            let apply = ui.soft_add_enabled(valid&&self.workspace.ocr.is_none(),egui::Button::new(tr(if remove {"Remover"}else{"Aceitar análise"}))).help_on_hover(tr("Confirma a análise desta ocorrência e aplica o tratamento previsto à imagem. Unidades, identificadores e L/LL/H/HH são preservados. A qualidade é recalculada; Ctrl+Z desfaz."));
            ui_kit::prompt_action(ui, &apply);
            if apply.clicked(){self.apply_region_draft();}
            if ui.soft_button(tr("Descartar edição")).clicked(){self.close_review_editor();self.discard_review_drafts();}
        });
    }
}
