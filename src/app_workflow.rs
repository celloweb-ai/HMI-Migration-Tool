//! One source of truth for step eligibility, task completion and session resume.
use super::*;

impl App {
    pub(super) fn workflow(&self) -> crate::session::Workflow {
        crate::session::Workflow {
            step: self.step,
            reached: self.workflow_reached,
        }
    }
    fn review_current(&self) -> bool {
        if self.review_draft_dirty() {
            return false;
        }
        self.review_validation.as_ref().is_some_and(|v| {
            v.issues.is_empty()
                && v.configuration == export::review_configuration(&self.selected(), &self.settings)
        })
    }
    pub(super) fn workflow_limit(&self) -> usize {
        if self.review_draft_dirty() {
            return self.checked_workflow_limit().min(2);
        }
        if let Some((revision, limit)) = self
            .workflow_cache
            .get()
            .filter(|(r, _)| *r == self.content_rev)
        {
            let _ = revision;
            return limit;
        }
        let limit = self.checked_workflow_limit();
        self.workflow_cache.set(Some((self.content_rev, limit)));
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
                let failed = self
                    .pages
                    .iter()
                    .find(|p| p.selected && (!p.crop.valid() || p.source.version().is_err()))
                    .map(|p| p.id);
                if let Some(id) = failed {
                    self.set_focus(id);
                    self.set_notice(
                        tr("Confira o recorte e o arquivo de origem desta tela"),
                        NoticeKind::Warning,
                    );
                    return;
                }
                for page in self.pages.iter_mut().filter(|p| p.selected) {
                    page.confirm_crop();
                }
                self.dirty = true;
                self.bump_content();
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
                let passed = validation.issues.is_empty();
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
                if passed {
                    self.workflow_reached = 3;
                    self.set_notice(
                        tr("Revisão validada. Confira o pacote na etapa Exportar."),
                        NoticeKind::Success,
                    );
                    self.go(3);
                } else {
                    self.focus_review_issue();
                }
            }
            Err(error) => self.error(error),
        }
    }
    pub(super) fn focus_review_issue(&mut self) {
        if let Some(problem) = self.review_problems(true).first().cloned() {
            if Some(problem.page) != self.focus {
                self.remember_review_context();
            }
            self.go(2);
            self.focus_problem(&problem);
        }
    }
    pub(super) fn restore_workflow(&mut self, saved: Option<crate::session::Workflow>) {
        self.validation_request = None;
        self.workflow_cache.set(None);
        let allowed = self.workflow_limit();
        let requested = saved.as_ref().map_or(allowed.min(2), |w| w.step.min(3));
        self.workflow_reached = saved.map_or(allowed.min(2), |w| w.reached.min(3));
        self.step = requested.min(allowed).min(self.workflow_reached);
        if self.step == 2 {
            self.start_preparation(false);
        }
        if self.step < requested {
            self.set_notice(self.transition_reason(requested), NoticeKind::Info);
        }
    }
}
