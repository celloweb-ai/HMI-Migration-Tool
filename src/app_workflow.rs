//! One source of truth for step eligibility, task completion and session resume.
use super::*;

/// Only populated by interactive drawing. Actual transitions, validation and
/// publishing always recheck the originals, even within the refresh interval.
pub(super) struct PaintChecks {
    since: Instant,
    revision: (u64, u64),
    key: Option<Option<[u8; 32]>>,
    confirmed: Option<usize>,
    limit: Option<(bool, usize)>,
    pub(super) ready: HashMap<usize, bool>,
    rule_key: Option<(Settings, String)>,
    thumbnails: HashMap<usize, worker::ImageRevision>,
}

impl App {
    pub(super) fn invalidate_paint_checks(&self) {
        self.flow.paint_checks.replace(None);
    }
    pub(super) fn begin_paint_checks(&self) {
        let revision = (self.project.content_rev, crate::privacy::generation());
        let mut checks = self.flow.paint_checks.borrow_mut();
        if let Some(current) = checks.as_mut().filter(|c| c.revision == revision) {
            if current.since.elapsed() < Duration::from_millis(400) {
                return;
            }
            // Recheck each distinct source once. Retain the expensive per-page
            // results only if both the source stamps and the OCR key still match.
            if let Some(Some(old)) = current.key {
                let key = self.compute_workflow_key();
                if key == Some(old) {
                    current.since = Instant::now();
                    current.thumbnails.clear();
                    return;
                }
            }
        }
        *checks = Some(PaintChecks {
            since: Instant::now(),
            revision,
            key: None,
            confirmed: None,
            limit: None,
            ready: HashMap::new(),
            thumbnails: HashMap::new(),
            rule_key: None,
        });
    }
    pub(super) fn paint_rule_preview_matches(&self, settings: &Settings, key: &str) -> bool {
        let mut paint = self.flow.paint_checks.borrow_mut();
        let Some(c) = paint.as_mut() else {
            return self.rule_preview_key(settings) == key;
        };
        if let Some((_, cached)) = c.rule_key.as_ref().filter(|(old, _)| old == settings) {
            return cached == key;
        }
        let current = self.rule_preview_key(settings);
        let matches = current == key;
        c.rule_key = Some((settings.clone(), current));
        matches
    }
    pub(super) fn checked_during_paint(&self, at: Instant) -> bool {
        self.flow
            .paint_checks
            .borrow()
            .as_ref()
            .is_some_and(|c| at >= c.since)
    }
    pub(super) fn refresh_image_revision(
        &self,
        id: usize,
        source: &Source,
    ) -> worker::ImageRevision {
        let current = worker::image_revision(source);
        if let Some(c) = self.flow.paint_checks.borrow_mut().as_mut() {
            c.thumbnails.insert(id, current.clone());
        }
        current
    }
    pub(super) fn paint_image_revision(&self, id: usize) -> worker::ImageRevision {
        let read = || worker::image_revision(&self.project.pages[id].source);
        if let Some(c) = self.flow.paint_checks.borrow_mut().as_mut() {
            c.thumbnails.entry(id).or_insert_with(read).clone()
        } else {
            read()
        }
    }
    pub(super) fn confirmed_count(&self) -> usize {
        let count = || {
            self.project
                .pages
                .iter()
                .filter(|p| p.selected && p.crop_confirmed())
                .count()
        };
        if let Some(c) = self.flow.paint_checks.borrow_mut().as_mut() {
            *c.confirmed.get_or_insert_with(count)
        } else {
            count()
        }
    }
    pub(super) fn reset_review_presentation(&mut self) {
        self.review.workspace.collapsed = true;
        self.views.comparison = false;
        self.views.expanded = None;
    }

    pub(super) fn workflow_instruction(&mut self) -> &'static str {
        let step = self.flow.step;
        match step {
            0 if self.project.pages.is_empty() => "Adicione os arquivos para começar.",
            0 if self.count() == 0 => "Selecione pelo menos uma tela para delimitar.",
            0 => "Confira a seleção e avance para delimitar as telas.",
            1 => "Use Sugerir recorte ou ajuste as bordas à mão. Confira cada tela antes de confirmar.",
            2 if self.review.workspace.pending.is_some() => "Conclua ou descarte a edição para continuar.",
            2 if self.review.workspace.draft.is_some() => {
                if self.review.workspace.draft.clone().is_some_and(|d| self.applied_review_choice(&d).is_some()) {
                    "Confira o elemento destacado na imagem original."
                } else {
                    "Confira o elemento destacado e escolha o que fica na imagem."
                }
            }
            2 if self.review.workspace.pane == app_review_workspace::Pane::Tags => "Confira os tags reconhecidos e volte à revisão para continuar.",
            2 if self.review.workspace.pane != app_review_workspace::Pane::Queue => "Confira a prévia dos ajustes e aplique ou descarte antes de continuar.",
            2 if self.preparation_paused() => "A preparação foi pausada. Retome a análise para continuar.",
            2 if self.validation_waiting() => "Aguarde a validação. O trabalho concluído será reaproveitado.",
            2 if self.preparation_problem().is_some() => "Confira a origem e a preparação da tela indicada.",
            2 if self.batch_problems().iter().any(|p| p.origin == app_review_problems::Origin::Integrity) => "Confira a unidade ou o contorno afetado antes de exportar.",
            2 if self.removal_blocker().is_some() => "Revise a remoção indicada antes de exportar.",
            2 if self.review_preparing() => "O lote está em preparação. Você já pode conferir as telas prontas.",
            2 if !self.batch_problems().is_empty() => "Confira os avisos na fila ou continue para exportar o lote.",
            2 => "Confira a imagem normalizada e continue para exportação.",
            3 if self.export.last_error.is_some() => "Falha ao exportar. Confira o erro e tente novamente.",
            3 if self.export.report.as_ref().is_some_and(|r| r.failed > 0) => "Exportação parcial. Confira as falhas antes de tentar novamente.",
            3 if self.report_matches_current() => "Pacote salvo. Você pode abrir a pasta ou voltar à revisão.",
            _ => "Confira o conteúdo e escolha onde salvar o pacote ZIP.",
        }
    }
    pub(super) fn advance_label(&mut self) -> &'static str {
        let step = self.flow.step;
        match step {
            0 => "Delimitar telas",
            1 => "Confirmar recortes",
            2 if self.preparation_paused() => "Retomar preparação",
            2 if self.workflow_limit() == 3 => "Continuar para exportação",
            2 if self.preparation_problem().is_some() => "Revisar preparação",
            2 if self.removal_blocker().is_some() => "Revisar bloqueio",
            2 if self.review_preparing() => "Validar após a preparação",
            2 if !self.batch_problems().is_empty() => "Continuar com avisos",
            2 => "Validar e continuar",
            _ => "Exportar ZIP",
        }
    }
    pub(super) fn workflow(&self) -> crate::session::Workflow {
        let mut saved = self.history_workflow();
        if self.flow.step != 3 || !self.review_current() {
            saved.approval = None;
        }
        saved
    }
    pub(super) fn history_workflow(&self) -> crate::session::Workflow {
        crate::session::Workflow {
            approval: self
                .flow
                .review_validation
                .as_ref()
                // A history stamp is only a candidate for a full recheck on restore.
                .filter(|_| self.flow.reached >= 3 && !self.review_draft_dirty())
                .map(|v| v.configuration.clone()),
            step: self.flow.step,
            reached: self.flow.reached,
        }
    }
    fn review_current(&self) -> bool {
        if self.review_draft_dirty() {
            return false;
        }
        self.flow.review_validation.as_ref().is_some_and(|v| {
            v.configuration
                == export::review_configuration(&self.selected(), &self.project.settings)
        })
    }
    /// Cache only while the external inputs still have the same OS change stamps.
    pub(super) fn workflow_key(&self) -> Option<[u8; 32]> {
        if let Some(c) = self.flow.paint_checks.borrow_mut().as_mut() {
            *c.key.get_or_insert_with(|| self.compute_workflow_key())
        } else {
            self.compute_workflow_key()
        }
    }
    fn compute_workflow_key(&self) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(self.project.content_rev.to_le_bytes());
        hash.update(crate::privacy::generation().to_le_bytes());
        hash.update(crate::ocr::fresh_recognition_identity());
        let mut seen = std::collections::HashSet::new();
        for page in self.project.pages.iter().filter(|p| p.selected) {
            let path = page.source.path();
            if seen.insert(path) {
                let stamp = crate::model::source_revision::fingerprint(path).ok()??;
                hash.update(serde_json::to_vec(&(path, stamp)).ok()?);
            }
        }
        Some(hash.finalize().into())
    }
    pub(super) fn workflow_limit(&self) -> usize {
        let dirty = self.review_draft_dirty();
        if let Some((_, limit)) = self
            .flow
            .paint_checks
            .borrow()
            .as_ref()
            .and_then(|c| c.limit)
            .filter(|(old, _)| *old == dirty)
        {
            return limit;
        }
        let limit = self.limit_for_revision();
        if let Some(c) = self.flow.paint_checks.borrow_mut().as_mut() {
            c.limit = Some((dirty, limit));
        }
        limit
    }
    fn limit_for_revision(&self) -> usize {
        if self.review_draft_dirty() {
            return self.checked_workflow_limit().min(2);
        }
        let key = self.workflow_key();
        if let Some((revision, limit)) =
            self.flow.limit_cache.get().filter(|(r, _)| Some(*r) == key)
        {
            let _ = revision;
            return limit;
        }
        let limit = self.checked_workflow_limit();
        self.flow.limit_cache.set(key.map(|k| (k, limit)));
        limit
    }
    pub(super) fn checked_workflow_limit(&self) -> usize {
        if self.count() == 0 {
            return 0;
        }
        if self
            .project
            .pages
            .iter()
            .any(|p| p.selected && !p.crop_confirmed())
        {
            return 1;
        }
        if !self.review_current() {
            return 2;
        }
        3
    }
    pub(super) fn navigation_allowed(&self, target: usize) -> bool {
        !self.worker.busy
            && target < STEPS.len()
            && (target <= self.flow.step
                || (target <= self.flow.reached && target <= self.workflow_limit()))
    }
    pub(super) fn transition_reason(&self, target: usize) -> String {
        tr(if self.worker.busy {
            "Aguarde o término do processamento em andamento."
        } else if self.count() == 0 {
            "Selecione pelo menos uma tela"
        } else if target >= 2 && self.confirmed_count() != self.count() {
            "Confirme os recortes das telas selecionadas"
        } else {
            "Valide a revisão do lote antes de exportar"
        })
    }
    pub(super) fn advance_workflow(&mut self) {
        if self.guard_review(app_review_workspace::Action::Advance) {
            return;
        }
        if self.worker.busy || self.count() == 0 || self.flow.step == 2 && self.validation_waiting()
        {
            return;
        }
        match self.flow.step {
            0 => {
                self.flow.reached = self.flow.reached.max(1);
                self.go(1);
            }
            1 => {
                self.cancel_crop_gesture();
                // A file can disappear while checking a batch. Keep earlier
                // approvals intact if even one selected crop cannot be confirmed.
                let mut previous = Vec::new();
                let failed = self
                    .project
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
                        self.project.pages[index].crop_approval = approval;
                    }
                    self.set_focus(id);
                    self.set_notice(
                        tr("Confira o recorte e o arquivo de origem desta tela"),
                        NoticeKind::Warning,
                    );
                    return;
                }
                if !previous.is_empty() {
                    self.project.dirty = true;
                    self.bump_content();
                }
                self.flow.reached = self.flow.reached.max(2);
                self.go(2);
            }
            2 => {
                if self.checked_workflow_limit() < 2 {
                    self.set_notice(self.transition_reason(2), NoticeKind::Warning);
                    self.go(1);
                    return;
                }
                if self.preparation_paused() {
                    self.start_preparation(false);
                    return;
                }
                if self.review_current() {
                    self.flow.reached = self.flow.reached.max(3);
                    self.go(3);
                } else {
                    if let Some(problem) = self
                        .preparation_problem()
                        .or_else(|| self.removal_blocker())
                    {
                        if Some(problem.page) != self.selection.focus {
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
        if self.review.workspace.validation_job == Some(revision) {
            self.review.workspace.validation_job = None;
            self.worker.busy = false;
        }
        if self.flow.step != 2 {
            self.invalidate_preparation_validation();
            self.flow.validation_request = None;
            return;
        }
        if self.flow.validation_request != Some(revision) {
            return;
        }
        self.flow.validation_request = None;
        self.worker.busy = false;
        if self.review_draft_dirty() {
            return;
        }
        if revision != self.project.content_rev {
            self.set_notice(
                tr("A revisão mudou durante a análise. Valide novamente."),
                NoticeKind::Warning,
            );
            return;
        }
        match result {
            Ok(validation) => {
                if validation.configuration
                    != export::review_configuration(&self.selected(), &self.project.settings)
                    || validation.configuration
                        != export::review_configuration(&validation.pages, &self.project.settings)
                {
                    self.flow.review_validation = None;
                    self.flow.preparation.dirty = true;
                    self.set_notice(
                        tr("A revisão mudou durante a análise. Valide novamente."),
                        NoticeKind::Warning,
                    );
                    return;
                }
                for page in &validation.pages {
                    if let Some(current) = self
                        .project
                        .pages
                        .get_mut(page.id)
                        .filter(|p| p.source == page.source && p.crop == page.crop)
                    {
                        *current = page.clone();
                    }
                }
                self.project.dirty = true;
                self.bump_content();
                let has_warnings = !validation.issues.is_empty();
                self.flow.review_validation = Some(validation);
                if let Some(id) = self
                    .project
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
                self.flow.reached = 3;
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
        use app_review_problems::Origin;
        self.batch_problems()
            .iter()
            .find(|p| matches!(p.origin, Origin::Integrity | Origin::UnsafeRemoval))
            .cloned()
    }
    fn preparation_problem(&mut self) -> Option<app_review_problems::Problem> {
        use app_review_problems::Origin;
        self.batch_problems()
            .iter()
            .find(|p| matches!(p.origin, Origin::Source | Origin::Preparation))
            .cloned()
    }
    pub(super) fn restore_workflow(&mut self, saved: Option<crate::session::Workflow>) {
        self.flow.validation_request = None;
        self.invalidate_paint_checks();
        self.flow.limit_cache.set(None);
        let allowed = self.workflow_limit();
        let requested = saved.as_ref().map_or(allowed.min(2), |w| w.step.min(3));
        self.flow.reached = saved.map_or(allowed.min(2), |w| w.reached.min(3));
        self.flow.step = requested.min(allowed).min(self.flow.reached);
        if self.flow.step == 2 {
            self.reset_review_presentation();
            self.start_preparation(false);
        }
        if self.flow.step < requested {
            self.set_notice(self.transition_reason(requested), NoticeKind::Info);
        }
    }
}
