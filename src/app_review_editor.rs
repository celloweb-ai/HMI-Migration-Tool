//! The editor changes a transient draft; Apply is its only data transaction.
use super::*;
use app_review_workspace::Action;

fn association_matches(text: &str, uid: u64, filter: &str) -> bool {
    let query = filter.trim();
    if let Some(id) = query.strip_prefix('#') {
        return id.parse::<u64>() == Ok(uid);
    }
    query.is_empty()
        || text.to_lowercase().contains(&query.to_lowercase())
        || uid.to_string() == query
}

#[test]
fn association_search_distinguishes_equal_text_by_uid() {
    assert!(association_matches("Válvula 01", 123, " VÁLVULA "));
    assert!(association_matches("Válvula 01", 123, "#123"));
    assert!(!association_matches("Válvula 01", 1234, "#123"));
    assert!(association_matches("Válvula 01", 123, "123"));
}

impl App {
    pub(super) fn review_region_editor(&mut self, ui: &mut egui::Ui) {
        let Some(mut draft) = self.workspace.draft.clone() else {
            return;
        };
        let before = draft.value.clone();
        let association = (draft.tag, draft.unit, draft.role);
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

            ui.label(RichText::new(tr(draft.value.kind.name())).small().color(palette().muted));
            let treatment=match draft.value.kind {
                Kind::Value if crate::numeric::parse_numeric_reading(&draft.value.text).is_some_and(|r|r.has_unit_suffix)=>"O número e a unidade ocupam a mesma região. Separe para preservar a unidade.",
                Kind::Value=>"Após confirmar os limites numéricos, a leitura será retirada. O valor original permanece no inventário.",
                Kind::Unit=>"Unidade sempre preservada.",
                Kind::ActiveAlarm=>"A limpeza retira a indicação de alarme ativo ao lado do visor e preserva os limites fixos.",
                Kind::Status|Kind::Alarm=>"MOS, ASUO e MSUO mantêm a sigla e a caixa. A limpeza retira estados dinâmicos confirmados e preserva legendas e limites fixos.",
                Kind::Protect=>"Os pixels desta área serão preservados. A proteção tem prioridade sobre a limpeza.",
                _=>"Texto, identificador e contornos estáticos são preservados.",
            };
            egui::Frame::new().fill(palette().subtle).corner_radius(8.).inner_margin(10.).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.label(RichText::new(tr("Tratamento previsto")).strong());
                ui.label(tr(treatment));
            });
            if draft.value.kind==Kind::Value {
                let compound=crate::numeric::parse_numeric_reading(&draft.value.text).is_some_and(|r|r.has_unit_suffix);
                let classified=draft.base.kind==Kind::Value;
                if compound&&classified && ui.soft_button(tr("Separar valor e unidade"))
                    .help_on_hover(tr("Mostra os limites comprovados do número e da unidade. Confirme em Remover para retirar apenas o número e preservar a unidade."))
                    .clicked(){self.workspace.draft=Some(draft.clone());self.split_draft();draft=self.workspace.draft.clone().unwrap();}
                if compound&&!classified {ui.label(tr("Confirme a classificação Valor antes de separar a leitura."));}
                if let Some(split)=&draft.split {ui.label(tr(format!("Prévia: retirar {} · preservar {}",split.number,split.unit)));}
                let ocr_available=draft.value.text.trim().is_empty()&&!draft.value.numeric_only&&draft.version.is_some();
                if ocr_available && ui.soft_add_enabled(!self.busy&&self.workspace.ocr.is_none(),egui::Button::new(tr("Reconhecer texto nesta região")))
                    .help_on_hover(tr("Reconhece uma leitura Valor com campo vazio e sem confirmação numérica. O resultado vai ao rascunho; confira e aplique para incorporá-lo."))
                    .clicked(){self.workspace.draft=Some(draft.clone());self.recognize_draft();}
            }
            egui::CollapsingHeader::new(tr("Corrigir classificação")).id_salt(("draft-classification",draft.page,draft.value.uid)).show(ui,|ui|{
                egui::ComboBox::from_id_salt("draft-kind").selected_text(tr(draft.value.kind.name())).soft_show_ui(ui,|ui|{
                    for kind in [Kind::Value,Kind::Tag,Kind::Unit,Kind::Label,Kind::Status,Kind::Alarm,Kind::Interlock] {
                        ui.soft_selectable_value(&mut draft.value.kind,kind,tr(kind.name()));
                    }
                }).response.help_on_hover(tr("O tipo distingue leitura dinâmica, unidade, identificador e conteúdo estático. Confirme uma mudança de classificação antes de separar número e unidade."));
            });
            if draft.value.kind==Kind::Value {
                egui::CollapsingHeader::new(tr("Vínculos do inventário · opcional")).id_salt(("draft-inventory",draft.page,draft.value.uid)).show(ui,|ui|{
                ui.label(tr("Opcional. Sem associação mantém o vínculo em branco e não bloqueia a exportação."));
                use crate::review::ReadoutRole;
                ui.label(tr("Função da leitura"));
                ui.horizontal_wrapped(|ui|{
                    for (role,name) in [(ReadoutRole::Unspecified,"Não informada"),(ReadoutRole::Pv,"PV"),(ReadoutRole::Sp,"SP")] {
                        ui.soft_selectable_value(&mut draft.role,role,tr(name));
                    }
                });
                for (slot,(kind,selected,label)) in [(Kind::Tag,&mut draft.tag,"Tag"),(Kind::Unit,&mut draft.unit,"Unidade")].into_iter().enumerate() {
                    let filter=&mut draft.association_filter[slot];
                    ui.label(tr(label));
                    egui::ComboBox::from_id_salt(("draft-association",kind.name())).width(ui.available_width().min(250.))
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .selected_text(selected.and_then(|uid|self.pages[draft.page].regions.iter().find(|r|r.uid==uid)).map_or_else(||tr("Sem associação"),|r|r.text.clone()))
                        .soft_show_ui(ui,|ui|{
                            ui.soft_input_enabled(true,egui::TextEdit::singleline(filter).hint_text(tr("Buscar por texto ou #UID")));
                            if ui.soft_selectable_value(selected,None,tr("Sem associação")).clicked(){ui.close();}
                            let mut matched=false;
                            for r in self.pages[draft.page].regions.iter().filter(|r|r.kind==kind && association_matches(&r.text,r.uid,filter)){
                                matched=true;
                                if ui.soft_selectable_value(selected,Some(r.uid),format!("{} · #{}",r.text,r.uid)).clicked(){ui.close();}
                            }
                            if !matched {ui.label(tr("Nenhuma ocorrência encontrada."));}
                        }).response.help_on_hover(tr("Escolhe o vínculo desta ocorrência pelo identificador. Essa escolha não autoriza nova remoção de pixels."));
                }
                });
            }
            ui.separator();
            ui.label(RichText::new(tr("A ocorrência pisca na imagem original. A imagem normalizada mantém apenas o resultado da conversão.")).small().color(palette().muted));
        });
        let value_changed = before != draft.value;
        if value_changed {
            draft.split = None;
            draft.value.numeric_only = false;
            draft.value.number_bbox = None;
            draft.value.independently_confirmed = false;
        }
        if association != (draft.tag, draft.unit, draft.role) {
            draft.association_changed = draft.initial_link != Some((draft.tag, draft.unit))
                || draft.initial_role != draft.role;
        }
        let changed = value_changed || association != (draft.tag, draft.unit, draft.role);
        if self.workspace.draft.is_some() {
            self.workspace.draft = Some(draft);
            if changed {
                self.draft_changed();
            }
        }
        ui.separator();
        ui.horizontal_wrapped(|ui|{
            let valid=self.workspace.draft.as_ref().is_some_and(|d|d.valid_data());
            let remove=self.workspace.draft.as_ref().is_some_and(|d|d.requests_removal());
            let apply = ui.soft_add_enabled(valid&&self.workspace.ocr.is_none(),egui::Button::new(RichText::new(tr(if remove {"Remover"}else{"Aceitar análise"})).strong().color(ui_kit::contrast_text(palette().accent))).fill(palette().accent)).help_on_hover(tr("Confirma a análise, aplica o tratamento e recalcula a qualidade. Unidades, identificadores e limites fixos permanecem. Use Ctrl+Z para desfazer."));
            ui_kit::prompt_action(ui, &apply);
            if apply.clicked(){self.apply_region_draft();}
            if ui.soft_button(tr("Descartar edição")).clicked(){self.close_review_editor();self.discard_review_drafts();}
        });
    }
}
