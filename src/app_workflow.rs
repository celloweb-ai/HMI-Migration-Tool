//! One source of truth for step eligibility, task completion and session resume.
use super::*;

impl App {
    pub(super) fn reset_review_presentation(&mut self) {
        self.workspace.collapsed = true;
        self.review_comparison = false;
        self.expanded = None;
    }

    pub(super) fn workflow_instruction(&mut self) -> &'static str {
        let step = self.step;
        match step {
            0 if self.pages.is_empty() => "Adicione os arquivos para começar.",
            0 if self.count() == 0 => "Selecione pelo menos uma tela para delimitar.",
            0 => "Confira a seleção e avance para delimitar as telas.",
            1 => "Confira o enquadramento de cada tela e confirme os recortes para iniciar a análise.",
            2 if self.workspace.pending.is_some() => "Conclua ou descarte a edição para continuar.",
            2 if self.workspace.draft.is_some() => "Confira o elemento destacado e escolha o que fica na imagem.",
            2 if self.workspace.pane == app_review_workspace::Pane::Tags => "Confira os tags reconhecidos e volte à revisão para continuar.",
            2 if self.workspace.pane != app_review_workspace::Pane::Queue => "Confira a prévia dos ajustes e aplique ou descarte antes de continuar.",
            2 if self.validation_waiting() => "Aguarde a validação. O trabalho concluído será reaproveitado.",
            2 if self.preparation_paused() => "A preparação foi pausada. Retome a análise para continuar.",
            2 if self.preparation_problem().is_some() => "Confira a origem e a preparação da tela indicada.",
            2 if self.removal_blocker().is_some() => "Revise a remoção indicada antes de exportar.",
            2 if self.focus.is_some_and(|id| !self.preparation_ready(id)) => "A análise é automática. A comparação aparecerá assim que esta tela estiver pronta.",
            2 if !self.review_problems(true).is_empty() => "Confira os avisos na fila ou continue para exportar o lote.",
            2 => "Confira a imagem normalizada e continue para exportação.",
            3 if self.report_matches_current() => "Pacote salvo. Você pode abrir a pasta ou voltar à revisão.",
            _ => "Confira o conteúdo e escolha onde salvar o pacote ZIP.",
        }
    }
    pub(super) fn advance_label(&mut self) -> &'static str {
        let step = self.step;
        match step {
            0 => "Delimitar telas",
            1 => "Confirmar recortes",
            2 if self.checked_workflow_limit() == 3 => "Continuar para exportação",
            2 if self.preparation_problem().is_some() => "Revisar preparação",
            2 if self.removal_blocker().is_some() => "Revisar bloqueio",
            2 if !self.review_problems(true).is_empty() => "Continuar com avisos",
            2 => "Validar e continuar",
            _ => "Exportar ZIP",
        }
    }
    pub(super) fn workflow(&self) -> crate::session::Workflow {
        crate::session::Workflow {
            approval: self
                .review_validation
                .as_ref()
                .filter(|_| self.step == 3 && self.review_current())
                .map(|v| v.configuration.clone()),
            step: self.step,
            reached: self.workflow_reached,
        }
    }
    fn review_current(&self) -> bool {
        if self.review_draft_dirty() {
            return false;
        }
        self.review_validation.as_ref().is_some_and(|v| {
            v.configuration == export::review_configuration(&self.selected(), &self.settings)
        })
    }
    /// Cache only while the external inputs still have the same OS change stamps.
    pub(super) fn workflow_key(&self) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(self.content_rev.to_le_bytes());
        hash.update(crate::privacy::generation().to_le_bytes());
        hash.update(crate::ocr::recognition_identity());
        let mut seen = std::collections::HashSet::new();
        for page in self.pages.iter().filter(|p| p.selected) {
            let path = page.source.path();
            if seen.insert(path) {
                let stamp = crate::model::source_revision::fingerprint(path).ok()??;
                hash.update(serde_json::to_vec(&(path, stamp)).ok()?);
            }
        }
        Some(hash.finalize().into())
    }
    pub(super) fn workflow_limit(&self) -> usize {
        if self.review_draft_dirty() {
            return self.checked_workflow_limit().min(2);
        }
        let key = self.workflow_key();
        if let Some((revision, limit)) = self.workflow_cache.get().filter(|(r, _)| Some(*r) == key)
        {
            let _ = revision;
            return limit;
        }
        let limit = self.checked_workflow_limit();
        self.workflow_cache.set(key.map(|k| (k, limit)));
        limit
    }
    pub(super) fn checked_workflow_limit(&self) -> usize {
        if self.count() == 0 {
            return 0;
        }
        if self.pages.iter().any(|p| p.selected && !p.crop_confirmed()) {
            return 1;
        }
        if !self.review_current() {
            return 2;
        }
        3
    }
    pub(super) fn navigation_allowed(&self, target: usize) -> bool {
        !self.busy
            && target < STEPS.len()
            && (target <= self.step
                || (target <= self.workflow_reached && target <= self.workflow_limit()))
    }
    pub(super) fn transition_reason(&self, target: usize) -> String {
        tr(if self.busy {
            "Aguarde o término do processamento em andamento."
        } else if self.count() == 0 {
            "Selecione pelo menos uma tela"
        } else if target >= 2 && self.pages.iter().any(|p| p.selected && !p.crop_confirmed()) {
            "Confirme os recortes das telas selecionadas"
        } else {
            "Valide a revisão do lote antes de exportar"
        })
    }
    pub(super) fn advance_workflow(&mut self) {
        if self.guard_review(app_review_workspace::Action::Advance) {
            return;
        }
        if self.busy || self.count() == 0 || self.step == 2 && self.validation_waiting() {
            return;
        }
        match self.step {
            0 => {
                self.workflow_reached = self.workflow_reached.max(1);
                self.go(1);
            }
            1 => {
                // A file can disappear while checking a batch. Keep earlier
                // approvals intact if even one selected crop cannot be confirmed.
                let mut previous = Vec::new();
                let failed = self
                    .pages
                    .iter_mut()
                    .enumerate()
                    .filter(|(_, p)| p.selected && !p.crop_confirmed())
                    .find_map(|(id, page)| {
                        previous.push((id, page.crop_approval.clone()));
                        (!page.confirm_crop()).then_some(id)
                    });
                if let Some(id) = failed {
                    for (index, approval) in previous {
                        self.pages[index].crop_approval = approval;
                    }
                    self.set_focus(id);
                    self.set_notice(
                        tr("Confira o recorte e o arquivo de origem desta tela"),
                        NoticeKind::Warning,
                    );
                    return;
                }
                if !previous.is_empty() {
                    self.dirty = true;
                    self.bump_content();
                }
                self.workflow_reached = self.workflow_reached.max(2);
                self.go(2);
            }
            2 => {
                if self.checked_workflow_limit() < 2 {
                    self.set_notice(self.transition_reason(2), NoticeKind::Warning);
                    self.go(1);
                    return;
                }
                if self.review_current() {
                    self.workflow_reached = self.workflow_reached.max(3);
                    self.go(3);
                } else {
                    if let Some(problem) = self
                        .preparation_problem()
                        .or_else(|| self.removal_blocker())
                    {
                        if Some(problem.page) != self.focus {
                            self.remember_review_context();
                        }
                        self.focus_problem(&problem);
                        return;
                    }
                    self.validate_preparation();
                }
            }
            3 => self.choose_export(),
            _ => {}
        }
    }
    pub(super) fn receive_validation(
        &mut self,
        revision: u64,
        result: Result<worker::ValidatedReview, String>,
    ) {
        if self.workspace.validation_job == Some(revision) {
            self.workspace.validation_job = None;
            self.busy = false;
        }
        if self.review_draft_dirty() || self.validation_request != Some(revision) {
            return;
        }
        self.validation_request = None;
        self.busy = false;
        if revision != self.content_rev {
            self.set_notice(
                tr("A revisão mudou durante a análise. Valide novamente."),
                NoticeKind::Warning,
            );
            return;
        }
        match result {
            Ok(validation) => {
                if validation.configuration
                    != export::review_configuration(&self.selected(), &self.settings)
                    || validation.configuration
                        != export::review_configuration(&validation.pages, &self.settings)
                {
                    self.review_validation = None;
                    self.preparation.dirty = true;
                    self.set_notice(
                        tr("A revisão mudou durante a análise. Valide novamente."),
                        NoticeKind::Warning,
                    );
                    return;
                }
                for page in &validation.pages {
                    if let Some(current) = self
                        .pages
                        .get_mut(page.id)
                        .filter(|p| p.source == page.source && p.crop == page.crop)
                    {
                        *current = page.clone();
                    }
                }
                self.dirty = true;
                self.bump_content();
                let has_warnings = !validation.issues.is_empty();
                self.review_validation = Some(validation);
                if let Some(id) = self
                    .pages
                    .iter()
                    .find(|p| p.selected && !p.crop_confirmed())
                    .map(|p| p.id)
                {
                    self.go(1);
                    self.set_focus(id);
                    self.set_notice(
                        tr("A origem ou o recorte mudou. Confirme o enquadramento novamente."),
                        NoticeKind::Warning,
                    );
                    return;
                }
                self.workflow_reached = 3;
                self.go(3);
                if has_warnings {
                    self.set_notice(
                        tr("Exportação disponível com avisos de QA. As pendências continuam na revisão."),
                        NoticeKind::Warning,
                    );
                } else {
                    self.set_notice(
                        tr("Revisão validada. Confira o pacote na etapa Exportar."),
                        NoticeKind::Success,
                    );
                }
            }
            Err(error) => self.error(error),
        }
    }
    pub(super) fn removal_blocker(&mut self) -> Option<app_review_problems::Problem> {
        self.review_problems(true)
            .into_iter()
            .find(|p| p.origin == app_review_problems::Origin::UnsafeRemoval)
    }
    fn preparation_problem(&mut self) -> Option<app_review_problems::Problem> {
        use app_review_problems::Origin;
        self.review_problems(true)
            .into_iter()
            .find(|p| matches!(p.origin, Origin::Source | Origin::Preparation))
    }
    pub(super) fn restore_workflow(&mut self, saved: Option<crate::session::Workflow>) {
        self.validation_request = None;
        self.workflow_cache.set(None);
        let allowed = self.workflow_limit();
        let requested = saved.as_ref().map_or(allowed.min(2), |w| w.step.min(3));
        self.workflow_reached = saved.map_or(allowed.min(2), |w| w.reached.min(3));
        self.step = requested.min(allowed).min(self.workflow_reached);
        if self.step == 2 {
            self.reset_review_presentation();
            self.start_preparation(false);
        }
        if self.step < requested {
            self.set_notice(self.transition_reason(requested), NoticeKind::Info);
        }
    }
}
