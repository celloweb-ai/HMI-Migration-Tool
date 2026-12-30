//! The editor changes a transient draft; Apply is its only data transaction.
use super::*;
use app_review_workspace::{Action, Treatment};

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
    /// A completed decision is shown as a result, not presented as a request
    /// to repeat the same operation. Pending rows retain both choices.
    pub(super) fn applied_review_choice(
        &mut self,
        draft: &app_review_workspace::Draft,
    ) -> Option<ReviewChoice> {
        if draft.dirty()
            || !self.preparation_ready(draft.page)
            || self
                .batch_problems()
                .iter()
                .any(|p| p.page == draft.page && p.uid == Some(draft.base.uid))
        {
            return None;
        }
        let index = self
            .project
            .pages
            .get(draft.page)?
            .regions
            .iter()
            .position(|r| *r == draft.base)?;
        self.element_states()
            .get(index)
            .copied()
            .filter(|c| *c != ReviewChoice::Pending)
    }
    pub(super) fn review_region_editor(&mut self, ui: &mut egui::Ui) {
        let Some(mut draft) = self.review.workspace.draft.clone() else {
            return;
        };
        let before = draft.value.clone();
        let applied = self.applied_review_choice(&draft);
        let by_operator = draft.base.manual
            && self
                .project
                .pages
                .get(draft.page)
                .is_some_and(|page| !page.ocr_reclassified(&draft.base));
        let association = (draft.tag, draft.unit, draft.role);
        ui.horizontal_wrapped(|ui| {
            if ui.soft_button(tr("Voltar à lista")).clicked()
                && !self.guard_review(Action::CloseEditor)
            {
                self.close_review_editor();
            }
            ui.label(RichText::new(tr("Corrigir análise")).strong());
        });
        if self.review.workspace.draft.is_none() {
            return;
        }
        if self
            .review
            .workspace
            .draft
            .as_ref()
            .is_none_or(|current| current.page != draft.page || current.base.uid != draft.base.uid)
        {
            return;
        }
        // Keep the primary action reachable even with long labels, both
        // languages and the optional inventory controls expanded.
        let height = (ui.available_height() - 108.).max(20.);
        egui::ScrollArea::vertical()
            .id_salt(("review-editor-body", draft.page, draft.value.uid))
            .max_height(height)
            .auto_shrink([false,true])
            .show(ui,|ui|{
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Texto reconhecido"));
                ui.label(RichText::new(tr(draft.value.kind.name())).strong().color(palette().accent));
            });
            let id = draft.text_id();
            let text_response=ui.soft_input_enabled(true,egui::TextEdit::singleline(&mut draft.value.text).id(id).desired_width(f32::INFINITY))
                .help_on_hover(tr("Corrija o texto da ocorrência e confira a ação indicada no botão. Tab muda de campo sem salvar."));
            if self.review.workspace.editor_focus{text_response.request_focus();self.review.workspace.editor_focus=false;}
            if text_response.changed() {
                draft.split = None;
                draft.value.numeric_only = false;
                draft.value.number_bbox = None;
                draft.value.independently_confirmed = false;
            }
            egui::Frame::new().fill(palette().subtle).corner_radius(8.).inner_margin(10.).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.label(RichText::new(tr("Na imagem normalizada")).strong());
                if let Some(split) = &draft.split {
                    ui.label(tr(format!("Prévia: retirar {} · preservar {}",split.number,split.unit)));
                } else if let Some(choice) = applied.filter(|_| !draft.dirty()) {
                    ui.label(tr(match (choice, by_operator) {
                        (ReviewChoice::Remove, true) => "Remoção confirmada na revisão.",
                        (ReviewChoice::Remove, false) => "Remoção automática aplicada.",
                        (_, true) => "Preservação confirmada na revisão.",
                        (_, false) => "Elemento preservado automaticamente.",
                    }));
                } else {
                    ui.label(tr(draft.outcome()));
                }
            });
            if draft.value.kind==Kind::Value {
                if draft.pending_compound() && draft.base.kind == Kind::Value && ui.soft_button(tr("Separar valor e unidade"))
                    .help_on_hover(tr("Mostra os limites comprovados do número e da unidade. Confirme em Remover para retirar apenas o número e preservar a unidade."))
                    .clicked(){self.review.workspace.draft=Some(draft.clone());self.split_draft();let Some(updated)=self.review.workspace.draft.clone() else {return;}; draft=updated;}
                let ocr_available=draft.value.text.trim().is_empty()&&!draft.value.numeric_only&&draft.version.is_some();
                if ocr_available && ui.soft_add_enabled(!self.worker.busy&&self.review.workspace.ocr.is_none(),egui::Button::new(tr("Reconhecer texto nesta região")))
                    .help_on_hover(tr("Reconhece uma leitura Valor com campo vazio e sem confirmação numérica. O resultado vai ao rascunho; confira e aplique para incorporá-lo."))
                    .clicked(){self.review.workspace.draft=Some(draft.clone());self.recognize_draft();}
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
                        .selected_text(selected.and_then(|uid|self.project.pages[draft.page].regions.iter().find(|r|r.uid==uid)).map_or_else(||tr("Sem associação"),|r|r.text.clone()))
                        .soft_show_ui(ui,|ui|{
                            ui.soft_input_enabled(true,egui::TextEdit::singleline(filter).hint_text(tr("Buscar por texto ou #UID")));
                            if ui.soft_selectable_value(selected,None,tr("Sem associação")).clicked(){ui.close();}
                            let mut matched=false;
                            for r in self.project.pages[draft.page].regions.iter().filter(|r|r.kind==kind && association_matches(&r.text,r.uid,filter)){
                                matched=true;
                                if ui.soft_selectable_value(selected,Some(r.uid),format!("{} · #{}",r.text,r.uid)).clicked(){ui.close();}
                            }
                            if !matched {ui.label(tr("Nenhuma ocorrência encontrada."));}
                        }).response.help_on_hover(tr("Escolhe o vínculo desta ocorrência pelo identificador. Essa escolha não autoriza nova remoção de pixels."));
                }
                });
            }
            ui.label(RichText::new(tr("A imagem original permanece intacta. Ctrl+Z desfaz a última alteração.")).small().color(palette().muted));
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
        if self.review.workspace.draft.is_some() {
            self.review.workspace.draft = Some(draft);
            if changed {
                self.draft_changed();
            }
        }
        ui.separator();
        let Some(draft) = self.review.workspace.draft.as_ref() else {
            return;
        };
        let dirty = draft.dirty();
        let applied = applied.filter(|_| !dirty);
        let available = self.review.workspace.ocr.is_none();
        let alternate_keep = draft.can_keep_element();
        let restore_removal = draft.can_restore_removal();
        let treatment = draft.treatment();
        let keep_only = alternate_keep
            && (applied == Some(ReviewChoice::Remove)
                || matches!(treatment, Treatment::Invalid | Treatment::Unchanged)
                || (treatment == Treatment::Pending && !dirty));
        let enabled = (treatment != Treatment::Invalid || keep_only) && available;
        let label = if keep_only {
            "Manter na imagem"
        } else if restore_removal {
            "Remover da imagem"
        } else {
            draft.action_label()
        };
        let keep_help = "Preserva o elemento original na imagem normalizada e refaz a verificação.";
        let help = if keep_only {
            keep_help
        } else if restore_removal {
            "Solicita a remoção do elemento e refaz a verificação."
        } else {
            draft.action_help()
        };
        let button = if applied.is_some() {
            egui::Button::new(tr(label))
        } else {
            egui::Button::new(
                RichText::new(tr(label))
                    .strong()
                    .color(ui_kit::contrast_text(palette().accent)),
            )
            .fill(palette().accent)
        }
        .min_size(egui::vec2(ui.available_width(), 30.));
        let apply = ui.soft_add_enabled(enabled, button).help_on_hover(tr(help));
        if enabled && applied.is_none() {
            ui_kit::prompt_action(ui, &apply);
        }
        let keep = alternate_keep
            && !keep_only
            && ui
                .soft_add_enabled(
                    available,
                    egui::Button::new(tr("Manter na imagem"))
                        .min_size(egui::vec2(ui.available_width(), 30.)),
                )
                .help_on_hover(tr(keep_help))
                .clicked();
        if keep || (apply.clicked() && keep_only) {
            self.commit_review_choice(Some(ReviewChoice::Keep));
        } else if apply.clicked() {
            self.commit_review_choice(restore_removal.then_some(ReviewChoice::Remove));
        } else if dirty && ui.link(tr("Descartar edição")).clicked() {
            self.close_review_editor();
            self.discard_review_drafts();
        }
    }
}
