//! Preparation is independent from foreground editing and export tasks.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Queued,
    Ready,
    Failed,
    Waiting,
}
// This inexpensive fingerprint avoids rebuilding the readout graph on repaint.
// The worker always checks the normalized configuration again before approval.
fn review_state(page: &Page, settings: &Settings) -> Option<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let mut visual = settings.operational();
    visual.png_only = false;
    let bytes = serde_json::to_vec(&(page, visual)).ok()?;
    Some(Sha256::digest(bytes).into())
}
struct Entry {
    state: Option<[u8; 32]>,
    input: Vec<u8>,
    ticket: u64,
    token: Arc<AtomicBool>,
    stage: Stage,
    configuration: String,
    qa: Option<crate::experion_theme::QaGateReport>,
    message: String,
    phase: Option<worker::AnalysisPhase>,
    detail: crate::ocr::progress::Progress,
}
pub(super) struct Preparation {
    entries: HashMap<usize, Entry>,
    next: u64,
    paused: bool,
    waiting_validation: bool,
    pub dirty: bool,
    scanned: Option<Instant>,
}
impl Default for Preparation {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            next: 0,
            paused: false,
            waiting_validation: false,
            dirty: true,
            scanned: None,
        }
    }
}
impl Drop for Preparation {
    fn drop(&mut self) {
        for entry in self.entries.values() {
            entry.token.store(true, Ordering::Relaxed);
        }
    }
}
impl App {
    #[cfg(test)]
    pub(super) fn fixture_prepared(&mut self, id: usize, qa: crate::experion_theme::QaGateReport) {
        self.review.workspace.problem_cache = None;
        self.flow.preparation.entries.insert(
            id,
            Entry {
                state: review_state(&self.project.pages[id], &self.project.settings),
                input: worker::preparation_key(&self.project.pages[id], &self.project.settings)
                    .unwrap(),
                ticket: 0,
                token: Arc::new(AtomicBool::new(false)),
                stage: Stage::Ready,
                configuration: export::review_configuration(
                    std::slice::from_ref(&self.project.pages[id]),
                    &self.project.settings,
                ),
                qa: Some(qa),
                message: "OCR concluído · comparação pronta".into(),
                phase: None,
                detail: Default::default(),
            },
        );
    }
    #[cfg(test)]
    pub(super) fn fixture_pending(&mut self, id: usize, phase: Option<worker::AnalysisPhase>) {
        self.review.workspace.problem_cache = None;
        let entry = self
            .flow
            .preparation
            .entries
            .get_mut(&id)
            .expect("queued fixture must be prepared");
        entry.stage = Stage::Queued;
        entry.qa = None;
        entry.phase = phase;
        entry.message = "Na fila".into();
    }
    pub(super) fn invalidate_preparation_validation(&mut self) {
        self.flow.preparation.waiting_validation = false;
    }
    pub(super) fn prepared_quality(
        &self,
        id: usize,
    ) -> Option<&crate::experion_theme::QaGateReport> {
        self.flow
            .preparation
            .entries
            .get(&id)
            .filter(|_| self.preparation_ready(id))
            .and_then(|e| e.qa.as_ref())
    }
    pub(super) fn preparation_label(&self, id: usize) -> String {
        if self.preparation_ready(id) {
            return tr("Imagem preparada");
        }
        self.flow.preparation.entries.get(&id).map_or_else(
            || tr("Aguardando preparação"),
            |e| {
                if e.stage == Stage::Ready {
                    tr("Prévia desatualizada")
                } else {
                    e.phase.map_or_else(|| tr(&e.message), |p| tr(p.label()))
                }
            },
        )
    }
    pub(super) fn preparation_failure(&self, id: usize) -> Option<String> {
        self.flow
            .preparation
            .entries
            .get(&id)
            .filter(|e| e.stage == Stage::Failed)
            .map(|e| e.message.clone())
    }
    pub(super) fn preparation_paused(&self) -> bool {
        self.flow.preparation.paused
    }
    pub(super) fn validation_waiting(&self) -> bool {
        self.flow.preparation.waiting_validation || self.flow.validation_request.is_some()
    }
    pub(super) fn retry_preparation(&mut self, id: usize) {
        if let Some(entry) = self
            .flow
            .preparation
            .entries
            .get_mut(&id)
            .filter(|e| e.stage == Stage::Failed)
        {
            entry.stage = Stage::Waiting;
        }
        self.start_preparation(false);
    }
    pub(super) fn ocr_activity(&self) -> Option<(String, usize, usize)> {
        if self.worker.busy
            && self.worker.foreground_ocr
            && !self.worker.cancel.load(Ordering::Relaxed)
        {
            return Some((
                tr("Região selecionada"),
                self.worker.progress.0,
                self.worker.progress.1.max(1),
            ));
        }
        let (id, _) = self
            .flow
            .preparation
            .entries
            .iter()
            .filter(|(id, entry)| {
                entry.stage == Stage::Queued
                    && entry.phase == Some(worker::AnalysisPhase::Recognizing)
                    && !entry.token.load(Ordering::Relaxed)
                    && self.project.pages.get(**id).is_some_and(|p| p.selected)
            })
            .min_by_key(|(id, _)| (Some(**id) != self.selection.focus, **id))?;
        let ready = self
            .project
            .pages
            .iter()
            .filter(|p| p.selected && self.preparation_ready(p.id))
            .count();
        Some((self.project.pages[*id].label.clone(), ready, self.count()))
    }

    pub(super) fn ocr_detail(&self) -> crate::ocr::progress::Progress {
        if self.worker.busy && self.worker.foreground_ocr {
            return self.worker.foreground_ocr_progress;
        }
        self.flow
            .preparation
            .entries
            .iter()
            .filter(|(id, e)| {
                e.stage == Stage::Queued
                    && e.phase == Some(worker::AnalysisPhase::Recognizing)
                    && !e.token.load(Ordering::Relaxed)
                    && self.project.pages.get(**id).is_some_and(|p| p.selected)
            })
            .min_by_key(|(id, _)| (Some(**id) != self.selection.focus, **id))
            .map_or_else(Default::default, |(_, e)| e.detail)
    }

    pub(super) fn preparation_progress(
        &mut self,
        ticket: u64,
        id: usize,
        detail: crate::ocr::progress::Progress,
    ) {
        if let Some(entry) = self.flow.preparation.entries.get_mut(&id).filter(|e| {
            e.ticket == ticket
                && e.stage == Stage::Queued
                && !e.token.load(Ordering::Relaxed)
                // Progress belongs to the running job. Only accepting its output
                // requires reopening sources and checking the full input key.
                && self.project.pages.get(id).is_some_and(|p| p.selected)
        }) {
            entry.detail.update(detail);
        }
    }

    fn cancel_preparation(&mut self) {
        self.flow.preparation.paused = true;
        self.flow.preparation.waiting_validation = false;
        for entry in self
            .flow
            .preparation
            .entries
            .values_mut()
            .filter(|e| e.stage == Stage::Queued)
        {
            entry.token.store(true, Ordering::Relaxed);
            entry.stage = Stage::Waiting;
            entry.phase = None;
            entry.message = tr("Preparação pausada");
        }
    }

    pub(super) fn cancel_analysis(&mut self) {
        if self.worker.busy && self.worker.foreground_ocr {
            self.worker.cancel.store(true, Ordering::Relaxed);
        } else {
            self.cancel_preparation();
        }
    }

    pub(super) fn interrupt_preparation(&mut self) {
        for entry in self.flow.preparation.entries.values_mut() {
            entry.token.store(true, Ordering::Relaxed);
            if entry.stage == Stage::Queued {
                entry.stage = Stage::Waiting;
            }
        }
        self.flow.preparation.waiting_validation = false;
        self.flow.preparation.dirty = true;
    }
    pub(super) fn preparation_started(&mut self, ticket: u64, id: usize) {
        if let Some(entry) = self
            .flow
            .preparation
            .entries
            .get_mut(&id)
            .filter(|e| e.ticket == ticket)
        {
            entry.message = tr("Preparando tela");
            entry.phase = None;
        }
    }
    pub(super) fn preparation_phase(
        &mut self,
        ticket: u64,
        id: usize,
        phase: worker::AnalysisPhase,
    ) {
        if let Some(entry) = self.flow.preparation.entries.get_mut(&id).filter(|e| {
            e.ticket == ticket && e.stage == Stage::Queued && !e.token.load(Ordering::Relaxed)
        }) {
            entry.message = tr(phase.label());
            entry.phase = Some(phase);
        }
    }
    pub(super) fn start_preparation(&mut self, retry: bool) {
        self.flow.preparation.paused = false;
        self.flow.preparation.dirty = true;
        if retry {
            for entry in self
                .flow
                .preparation
                .entries
                .values_mut()
                .filter(|e| e.stage == Stage::Failed)
            {
                entry.stage = Stage::Waiting;
            }
        }
        self.schedule_preparation();
    }
    pub(super) fn schedule_preparation(&mut self) {
        if !self.flow.preparation.dirty
            && self
                .flow
                .preparation
                .scanned
                .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.flow.preparation.dirty = false;
        self.flow.preparation.scanned = Some(Instant::now());
        let mut scan = worker::PreparationScan::default();
        // Invalid crops cancel their own work even while the operator is back in step 2.
        for (&id, entry) in &mut self.flow.preparation.entries {
            let valid = self.project.pages.get(id).is_some_and(|p| {
                p.selected
                    && scan.confirmed_key(p, &self.project.settings).as_ref() == Some(&entry.input)
            });
            if !valid {
                entry.token.store(true, Ordering::Relaxed);
                entry.stage = Stage::Waiting;
                entry.message = tr("Origem ou recorte alterado · confirme novamente");
            }
        }
        if self.flow.step != 2 || self.worker.busy || self.flow.preparation.paused {
            return;
        }
        let mut ids: Vec<_> = self
            .project
            .pages
            .iter()
            .filter(|p| p.selected)
            .map(|p| p.id)
            .collect();
        ids.sort_by_key(|id| Some(*id) != self.selection.focus);
        for id in ids {
            let page = &self.project.pages[id];
            let Some(input) = scan.confirmed_key(page, &self.project.settings) else {
                continue;
            };
            let state = review_state(page, &self.project.settings);
            if self.flow.preparation.entries.get(&id).is_some_and(|entry| {
                entry.input == input
                    && (entry.stage == Stage::Queued
                        || entry.stage == Stage::Failed
                        || entry.stage == Stage::Ready && state.is_some() && entry.state == state)
            }) {
                continue;
            }
            let configuration =
                export::review_configuration(std::slice::from_ref(page), &self.project.settings);
            let page = page.clone();
            if let Some(old) = self.flow.preparation.entries.get(&page.id) {
                old.token.store(true, Ordering::Relaxed);
            }
            self.flow.preparation.next = self.flow.preparation.next.wrapping_add(1);
            let token = Arc::new(AtomicBool::new(false));
            let ticket = self.flow.preparation.next;
            let id = page.id;
            let job = worker::PreparationJob {
                ticket,
                input: input.clone(),
                page: Box::new(page),
                settings: self.project.settings.clone(),
                focused: Some(id) == self.selection.focus,
                cancel: token.clone(),
            };
            self.flow.preparation.entries.insert(
                id,
                Entry {
                    input,
                    ticket,
                    token,
                    stage: Stage::Queued,
                    state,
                    configuration,
                    qa: None,
                    message: tr("Na fila"),
                    phase: None,
                    detail: Default::default(),
                },
            );
            if !self.send_task(Task::PreparePage(Box::new(job))) {
                if let Some(entry) = self.flow.preparation.entries.get_mut(&id) {
                    entry.stage = Stage::Failed;
                    entry.message = tr("Não foi possível enfileirar a preparação.");
                }
            }
        }
        if let Some(id) = self.selection.focus {
            let _ = self.send_task(Task::PrioritizePreparation(id));
        }
    }
    pub(super) fn receive_prepared(
        &mut self,
        ctx: &egui::Context,
        ticket: u64,
        id: usize,
        input: Vec<u8>,
        result: Result<Box<worker::PreparedPage>, String>,
    ) {
        let Some(entry) = self.flow.preparation.entries.get(&id) else {
            return;
        };
        if entry.ticket != ticket || entry.input != input {
            return;
        }
        if self.project.pages.get(id).is_none_or(|p| {
            worker::preparation_key(p, &self.project.settings)
                .ok()
                .as_ref()
                != Some(&input)
        }) {
            return;
        }
        let cancelled = entry.token.load(Ordering::Relaxed);
        let same_review = self.project.pages.get(id).is_some_and(|page| {
            entry.configuration
                == export::review_configuration(std::slice::from_ref(page), &self.project.settings)
        });
        match result {
            Ok(prepared) => {
                let recognized = prepared.ocr_regions.is_some();
                let current = &mut self.project.pages[id];
                if same_review {
                    if !prepared.cancelled && prepared.qa.is_some() {
                        current.preview_pixels = prepared.page.preview_pixels;
                    }
                    // Adopt the normalized regions and their stable UIDs together. Raw OCR
                    // alone would lose compound splitting and enqueue this input forever.
                    // A cached re-render of an unchanged saved page only
                    // refreshes its preview and QA, not the session data.
                    if recognized
                        || current.regions != prepared.page.regions
                        || current.warnings != prepared.page.warnings
                    {
                        *current = (*prepared.page).clone();
                        self.project.dirty = true;
                        self.bump_content();
                    }
                } else if current.needs_ocr() && prepared.page.analyzed {
                    if let (Some(automatic), Some(version)) =
                        (prepared.ocr_regions, prepared.page.analysis_source_version)
                    {
                        current.apply_ocr_result(automatic, prepared.page.angle, version);
                        current.warnings = prepared.page.warnings.clone();
                    }
                    self.project.dirty = true;
                    self.bump_content();
                }
                if !same_review {
                    let policy_changed = if let Some(images) = &prepared.images {
                        let normalized = crate::processing::operational_page(
                            &images.original.pixels,
                            &self.project.pages[id],
                        );
                        let changed = normalized.regions != self.project.pages[id].regions;
                        self.project.pages[id] = normalized;
                        changed
                    } else {
                        self.project.pages[id].apply_operational_policy()
                    };
                    if policy_changed {
                        self.project.dirty = true;
                        self.bump_content();
                    }
                }
                let configuration = export::review_configuration(
                    std::slice::from_ref(&self.project.pages[id]),
                    &self.project.settings,
                );
                let Some(entry) = self.flow.preparation.entries.get_mut(&id) else {
                    return;
                };
                if prepared.cancelled && prepared.qa.is_none() {
                    entry.stage = Stage::Waiting;
                    entry.message = prepared.effective;
                } else if prepared.configuration == configuration
                    && !self.project.pages[id].needs_ocr()
                {
                    entry.stage = Stage::Ready;
                    entry.state = review_state(&self.project.pages[id], &self.project.settings);
                    entry.configuration = configuration;
                    entry.qa = prepared.qa.clone();
                    entry.message = prepared.effective;
                    if recognized && self.selection.focus == Some(id) && self.flow.step == 2 {
                        self.views.comparison = false;
                        self.views.expanded = None;
                    }
                    if self.selection.focus == Some(id)
                        && self.flow.step == 2
                        && self.review.workspace.adjustment.is_none()
                    {
                        if let Some(images) = prepared.images {
                            self.set_preview_geometry(images.geometry);
                            self.preview.pixels = Some(images.original.pixels);
                            self.preview.original =
                                Some(texture(ctx, "preview-before", images.original.image));
                            self.preview.source_version = images.source_version;
                            self.preview.cleaned =
                                images.normalized.map(|i| texture(ctx, "preview-after", i));
                            self.preview.comparison_original = images
                                .comparison_original
                                .map(|i| texture(ctx, "comparison-before", i));
                            self.preview.qa = images.qa_gate;
                            self.preview.filters = images.filters_applied;
                            self.preview.rendered(images.warning);
                            self.preview.due = None;
                            self.align_pending_region();
                        } else {
                            self.preview.due = Some(Instant::now());
                        }
                    }
                } else {
                    entry.stage = Stage::Waiting;
                    self.flow.preparation.dirty = true;
                }
            }
            Err(error) => {
                let Some(entry) = self.flow.preparation.entries.get_mut(&id) else {
                    return;
                };
                entry.stage = if cancelled {
                    Stage::Waiting
                } else {
                    Stage::Failed
                };
                entry.message = error;
                if self.selection.focus == Some(id) {
                    self.preview.due = Some(Instant::now());
                }
            }
        }
        self.review.workspace.problem_cache = None;
        if self.selection.focus == Some(id)
            && self.flow.step == 2
            && self
                .review
                .workspace
                .deferred_problem
                .as_ref()
                .is_some_and(|p| p.page == id)
            && (self.preparation_ready(id) || self.preparation_failure(id).is_some())
        {
            if let Some(target) = self.review.workspace.deferred_problem.take() {
                self.follow_review_problem(target);
            }
        }
        if self.selection.focus == Some(id)
            && self.flow.step == 2
            && self.review.workspace.adjustment.is_some()
            && self.preparation_ready(id)
        {
            self.preview_only();
        }
        self.finish_prepared_validation();
    }
    pub(super) fn preparation_pending(&self, id: usize) -> bool {
        self.flow
            .preparation
            .entries
            .get(&id)
            .is_some_and(|e| e.stage == Stage::Queued)
    }
    pub(super) fn preparation_ready(&self, id: usize) -> bool {
        if let Some(c) = self.flow.paint_checks.borrow_mut().as_mut() {
            *c.ready
                .entry(id)
                .or_insert_with(|| self.check_preparation_ready(id))
        } else {
            self.check_preparation_ready(id)
        }
    }
    fn check_preparation_ready(&self, id: usize) -> bool {
        let Some(page) = self.project.pages.get(id) else {
            return false;
        };
        self.flow.preparation.entries.get(&id).is_some_and(|entry| {
            entry.stage == Stage::Ready
                && entry.state.is_some()
                && entry.state == review_state(page, &self.project.settings)
                && page.crop_confirmed()
                && !page.needs_ocr()
        })
    }
    fn cached_validation(&self, pages: &[Page]) -> Vec<worker::PreparedValidation> {
        pages
            .iter()
            .filter_map(|page| {
                let entry = self.flow.preparation.entries.get(&page.id)?;
                if entry.stage != Stage::Ready {
                    return None;
                }
                Some(worker::PreparedValidation {
                    page_id: page.id,
                    configuration: entry.configuration.clone(),
                    qa: entry.qa.clone()?,
                })
            })
            .collect()
    }
    /// Undo may return to a previously approved revision. Never inherit the
    /// outgoing review. Rebuild it only from complete, still-valid QA evidence.
    pub(super) fn revalidate_history(&self, expected: &str) -> Option<worker::ValidatedReview> {
        let pages = self.selected();
        let cached = self.cached_validation(&pages);
        if cached.len() != pages.len()
            || pages.is_empty()
            || pages.iter().any(|p| !p.crop_confirmed())
        {
            return None;
        }
        worker::validate_review(
            pages,
            &self.project.settings,
            &AtomicBool::new(false),
            cached,
            |_, _, _| {},
        )
        .ok()
        .filter(|review| review.configuration == expected)
    }
    pub(super) fn validate_preparation(&mut self) {
        if self.preparation_paused() {
            self.start_preparation(false);
            return;
        }
        self.flow.preparation.waiting_validation = true;
        self.flow.preparation.dirty = true;
        self.schedule_preparation();
        self.finish_prepared_validation();
    }
    pub(super) fn finish_prepared_validation(&mut self) {
        if self.flow.step != 2 {
            self.invalidate_preparation_validation();
            return;
        }
        if self.worker.busy
            || self.review_draft_dirty()
            || !self.flow.preparation.waiting_validation
        {
            return;
        }
        if !self.project.pages.iter().any(|page| page.selected) {
            self.invalidate_preparation_validation();
            self.go(0);
            return;
        }
        // A stale source leaves no job to complete a queued validation. Only
        // query the disk for entries the scheduler couldn't enqueue.
        if let Some(id) = self
            .project
            .pages
            .iter()
            .find(|p| {
                p.selected
                    && self
                        .flow
                        .preparation
                        .entries
                        .get(&p.id)
                        .is_none_or(|entry| entry.stage == Stage::Waiting)
                    && !p.crop_confirmed()
            })
            .map(|p| p.id)
        {
            self.invalidate_preparation_validation();
            self.go(1);
            self.set_focus(id);
            self.set_notice(
                tr("A origem ou o recorte mudou. Confirme o enquadramento novamente."),
                NoticeKind::Warning,
            );
            return;
        }
        if let Some((id, message)) =
            self.project
                .pages
                .iter()
                .filter(|p| p.selected)
                .find_map(|p| {
                    self.flow
                        .preparation
                        .entries
                        .get(&p.id)
                        .filter(|e| e.stage == Stage::Failed)
                        .map(|e| (p.id, e.message.clone()))
                })
        {
            self.flow.preparation.waiting_validation = false;
            self.set_focus(id);
            self.set_notice(
                tr(format!("A preparação desta tela falhou: {message}")),
                NoticeKind::Warning,
            );
            return;
        }
        let mut selected = self.project.pages.iter().filter(|p| p.selected).peekable();
        if selected.peek().is_none()
            || !selected.clone().all(|p| {
                self.flow
                    .preparation
                    .entries
                    .get(&p.id)
                    .is_some_and(|e| e.stage == Stage::Ready)
            })
        {
            return;
        }
        if !selected.all(|p| self.check_preparation_ready(p.id)) {
            self.flow.preparation.dirty = true;
            return;
        }
        let pages = self.selected();
        let cached = self.cached_validation(&pages);
        self.flow.preparation.waiting_validation = false;
        let revision = self.project.content_rev;
        self.flow.validation_request = Some(revision);
        self.review.workspace.validation_job = Some(revision);
        self.dispatch(Task::ValidateReview(
            pages,
            self.project.settings.clone(),
            revision,
            cached,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::regression::{app, source};
    #[test]
    fn changed_source_during_validation_returns_to_its_crop() {
        let ctx = egui::Context::default();
        let (mut app, _out, _work) = app(&ctx);
        let src = source("invalidated-validation");
        app.shell.demo_temp_paths.push(src.path().clone());
        let mut page = Page::new(0, "test".into(), src.clone());
        page.selected = true;
        assert!(page.confirm_crop());
        app.project.pages = vec![page];
        app.flow.step = 2;
        app.flow.reached = 2;
        app.flow.preparation.waiting_validation = true;
        std::fs::write(src.path(), b"changed").unwrap();
        app.flow.preparation.dirty = true;
        app.schedule_preparation();
        app.finish_prepared_validation();
        assert_eq!(app.flow.step, 1);
        assert!(!app.validation_waiting());
        assert_eq!(app.selection.focus, Some(0));
        assert_eq!(app.feedback.notice_kind, NoticeKind::Warning);
    }
    #[test]
    fn final_preparation_while_inventory_is_busy_defers_then_dispatches_validation() {
        for success in [true, false] {
            let ctx = egui::Context::default();
            let (mut app, out, work) = app(&ctx);
            let source = source("validation-during-inventory");
            app.project.pages = (0..2)
                .map(|id| {
                    let mut page = Page::new(id, format!("Tela {id}"), source.clone());
                    page.selected = true;
                    page
                })
                .collect();
            app.set_focus(0);
            app.advance_workflow();
            app.advance_workflow();
            let mut queued = jobs(&work);
            assert_eq!(queued.len(), 2);
            let mut first = queued.remove(0);
            complete_with_ocr(&mut app, &ctx, &mut first, vec![compound()]);
            assert!(app.has_selected_inventory_cached());
            let preparation = queued.remove(0);

            app.validate_preparation();
            assert!(app.flow.preparation.waiting_validation);
            assert!(app.flow.validation_request.is_none());
            app.dispatch(Task::ExportInventory(
                app.selected(),
                app.project.settings.clone(),
                PathBuf::from("fixture-inventory.csv"),
                None,
            ));
            assert!(app.worker.busy);
            let foreground = work.try_iter().collect::<Vec<_>>();
            assert_eq!(
                foreground
                    .iter()
                    .filter(|(_, task)| matches!(task, Task::ExportInventory(..)))
                    .count(),
                1
            );

            // The last background result must preserve the deferred intent while
            // foreground work owns dispatch, rather than recording an unsent job.
            complete(&mut app, &ctx, preparation);
            assert!(app.flow.preparation.waiting_validation);
            assert!(app.flow.validation_request.is_none());
            assert!(app.review.workspace.validation_job.is_none());
            assert!(work
                .try_iter()
                .all(|(_, task)| !matches!(task, Task::ValidateReview(..))));

            let result = if success {
                Ok(PathBuf::from("fixture-inventory.csv"))
            } else {
                Err("Inventory fixture failure".into())
            };
            out.send((
                app.worker.project_generation,
                Message::InventoryExported(result),
            ))
            .unwrap();
            app.receive(&ctx);
            assert_eq!(
                work.try_iter()
                    .filter(|(_, task)| matches!(task, Task::ValidateReview(..)))
                    .count(),
                1
            );
            assert!(app.worker.busy);
            assert!(app.flow.validation_request.is_some());
            assert_eq!(
                app.review.workspace.validation_job,
                app.flow.validation_request
            );
            assert!(!app.flow.preparation.waiting_validation);
            app.receive(&ctx);
            assert!(work
                .try_iter()
                .all(|(_, task)| !matches!(task, Task::ValidateReview(..))));
            std::fs::remove_file(source.path()).unwrap();
        }
    }
    #[test]
    fn ocr_activity_tracks_recognition_not_cache_reuse_and_stops_on_cancel() {
        let ctx = egui::Context::default();
        let (mut app, _, work) = app(&ctx);
        let source = source("ocr-visible-progress");
        let mut page = Page::new(0, "Tela em análise".into(), source.clone());
        page.selected = true;
        app.project.pages = vec![page];
        app.set_focus(0);
        app.advance_workflow();
        app.advance_workflow();
        let mut queued = jobs(&work);
        let job = queued.pop().unwrap();
        assert!(app.ocr_activity().is_none());
        app.preparation_phase(job.ticket, 0, worker::AnalysisPhase::Reusing);
        assert!(app.ocr_activity().is_none());
        app.preparation_phase(job.ticket, 0, worker::AnalysisPhase::Recognizing);
        assert_eq!(app.ocr_activity(), Some(("Tela em análise".into(), 0, 1)));
        let detail = crate::ocr::progress::Progress {
            batch: 10,
            stage: "Blocos de texto",
            completed: 3,
            total: 8,
        };
        app.preparation_progress(job.ticket + 1, 0, detail);
        assert_eq!(
            app.ocr_detail().completed,
            0,
            "Late progress must match the active job"
        );
        // Replacing a file cannot stall progress reporting for an active job,
        // but the worker result must still be rejected by receive_prepared.
        std::fs::write(source.path(), b"replaced during OCR").unwrap();
        app.preparation_progress(job.ticket, 0, detail);
        assert_eq!(app.ocr_detail(), detail);
        app.receive_prepared(&ctx, job.ticket, 0, job.input.clone(), Err("stale".into()));
        assert!(app.preparation_pending(0));
        app.preparation_progress(
            job.ticket,
            0,
            crate::ocr::progress::Progress {
                completed: 2,
                ..detail
            },
        );
        assert_eq!(
            app.ocr_detail().completed,
            3,
            "Parallel reports cannot move progress backwards"
        );
        app.cancel_analysis();
        assert!(job.cancel.load(Ordering::Relaxed));
        assert!(app.ocr_activity().is_none());
        app.worker.foreground_ocr = true;
        app.worker.busy = true;
        app.worker.progress = (0, 1, String::new());
        app.worker.cancel.store(false, Ordering::Relaxed);
        assert!(app.ocr_activity().is_some());
        app.worker.busy = false;
        assert!(app.ocr_activity().is_none());
        std::fs::remove_file(source.path()).unwrap();
    }
    fn jobs(work: &std::sync::mpsc::Receiver<(u64, Task)>) -> Vec<worker::PreparationJob> {
        work.try_iter()
            .filter_map(|(_, task)| {
                if let Task::PreparePage(job) = task {
                    Some(*job)
                } else {
                    None
                }
            })
            .collect()
    }

    fn compound() -> Region {
        Region {
            kind: Kind::Value,
            text: "10 %".into(),
            rect: BoxN {
                x: 0.1,
                y: 0.2,
                w: 0.5,
                h: 0.2,
            },
            number_bbox: Some(BoxN {
                x: 0.1,
                y: 0.2,
                w: 0.2,
                h: 0.2,
            }),
            manual: false,
            remove: true,
            numeric_only: true,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: true,
            review_choice: None,
        }
    }

    fn normalized_result(
        job: &worker::PreparationJob,
        raw: &[Region],
        images: bool,
    ) -> worker::PreparedPage {
        let original = Arc::new(crate::ingest::load_native(&job.page.source).unwrap());
        let mut page = (*job.page).clone();
        let ocr_regions = page.needs_ocr().then(|| {
            page.apply_ocr_result(raw.to_vec(), 0., page.source.version().unwrap());
            raw.to_vec()
        });
        page = crate::processing::operational_page(&original, &page);
        let qa = crate::experion_theme::run_qa_gate(
            &image::RgbImage::from_pixel(1, 1, image::Rgb([192; 3])),
            (1, 1),
            0,
        );
        worker::PreparedPage {
            configuration: export::review_configuration(std::slice::from_ref(&page), &job.settings),
            images: images.then(|| {
                worker::PreviewImages {
                    geometry: None,
                    analyzed_page: None,
                    source_version: page.source.version().ok(),
                    original,
                    normalized: None,
                    comparison_original: None,
                    warning: String::new(),
                    qa_gate: Some(qa.clone()),
                    filters_applied: vec![],
                }
                .into_ui()
            }),
            page: Box::new(page),
            ocr_regions,
            qa: Some(qa),
            effective: "OCR concluído · comparação pronta".into(),
            cancelled: false,
        }
    }

    #[test]
    fn operational_preparation_adopts_compound_split_once_and_keeps_unit_identity_without_more_ocr()
    {
        for needs_ocr in [false, true] {
            let ctx = egui::Context::default();
            let (mut app, _, work) = app(&ctx);
            let source = source(&format!("operational-prepared-split-{needs_ocr}"));
            let raw = vec![compound()];
            let mut page = Page::new(0, "compound".into(), source.clone());
            page.selected = true;
            page.confirm_crop();
            page.apply_ocr_result(raw.clone(), 0., source.version().unwrap());
            page.analyzed = !needs_ocr;
            app.project.pages = vec![page];
            app.set_focus(0);
            app.flow.step = 2;
            app.flow.reached = 2;
            app.schedule_preparation();
            let mut queued = jobs(&work);
            assert_eq!(queued.len(), 1);
            let job = queued.pop().unwrap();
            assert_eq!(job.page.needs_ocr(), needs_ocr);
            let result = normalized_result(&job, &raw, false);
            assert_eq!(result.page.regions.len(), 2);
            let expected = result.page.regions.clone();
            app.views.comparison = true;
            app.receive_prepared(&ctx, job.ticket, 0, job.input, Ok(Box::new(result)));
            assert_eq!(
                app.views.comparison, !needs_ocr,
                "New OCR opens the two panels; cached render preserves a later view choice"
            );
            assert_eq!(app.project.pages[0].regions, expected);
            assert!(app.preparation_ready(0));
            assert!(app.flow.preparation.entries[&0].qa.as_ref().unwrap().passed);
            assert!(!app.project.pages[0].needs_ocr());
            assert!(app.project.pages[0].regions[0].authorized_for_removal());
            let unit = &app.project.pages[0].regions[1];
            assert_eq!(unit.kind, Kind::Unit);
            assert_eq!(unit.text, "%");
            assert!(!unit.remove);
            let unit_uid = unit.uid;
            for _ in 0..3 {
                app.schedule_preparation();
            }
            assert!(
                jobs(&work).is_empty(),
                "A successful split cannot requeue itself"
            );
            // An appearance edit requires one render, while the reviewed OCR
            // and generated unit identity remain reusable.
            app.project.settings.background = Some([221; 3]);
            app.invalidate();
            app.schedule_preparation();
            let mut queued = jobs(&work);
            assert_eq!(queued.len(), 1);
            let job = queued.pop().unwrap();
            assert!(!job.page.needs_ocr());
            let result = normalized_result(&job, &raw, false);
            assert!(result.ocr_regions.is_none());
            assert_eq!(result.page.regions[1].uid, unit_uid);
            app.receive_prepared(&ctx, job.ticket, 0, job.input, Ok(Box::new(result)));
            assert!(app.preparation_ready(0));
            assert_eq!(app.project.pages[0].regions[1].uid, unit_uid);
            app.schedule_preparation();
            assert!(jobs(&work).is_empty());
            std::fs::remove_file(source.path()).unwrap();
        }
    }

    #[test]
    fn concurrent_protection_survives_normalized_preparation_and_requires_only_one_fresh_render() {
        for with_images in [false, true] {
            let ctx = egui::Context::default();
            let (mut app, _, work) = app(&ctx);
            let source = source(&format!("operational-prepared-concurrent-{with_images}"));
            let raw = vec![compound()];
            let mut page = Page::new(0, "compound".into(), source.clone());
            page.selected = true;
            page.confirm_crop();
            page.apply_ocr_result(raw.clone(), 0., source.version().unwrap());
            app.project.pages = vec![page];
            app.set_focus(0);
            app.flow.step = 2;
            app.flow.reached = 2;
            app.schedule_preparation();
            let mut queued = jobs(&work);
            assert_eq!(queued.len(), 1);
            let job = queued.pop().unwrap();
            let result = normalized_result(&job, &raw, with_images);
            let stale_configuration = result.configuration.clone();
            let mut guard = compound();
            guard.kind = Kind::Protect;
            guard.text = "new operator protection".into();
            guard.numeric_only = false;
            guard.number_bbox = None;
            guard.choose(ReviewChoice::Keep);
            app.project.pages[0].regions.push(guard.clone());
            app.invalidate();
            let before_receive = app.project.content_rev;
            app.receive_prepared(&ctx, job.ticket, 0, job.input, Ok(Box::new(result)));
            assert!(app.project.pages[0].regions.contains(&guard));
            assert!(!app.preparation_ready(0));
            assert_eq!(
                app.flow.preparation.entries[&0].stage as u8,
                Stage::Waiting as u8
            );
            assert!(
                app.flow.preparation.entries[&0].qa.is_none(),
                "Never adopt the stale result's QA"
            );
            assert!(app.preview.qa.is_none());
            assert_ne!(
                export::review_configuration(&app.project.pages, &app.project.settings),
                stale_configuration
            );
            let current_unit = app.project.pages[0]
                .regions
                .iter()
                .find(|r| r.kind == Kind::Unit)
                .map(|r| r.uid);
            if with_images {
                assert!(current_unit.is_some());
                assert!(
                    app.project.content_rev > before_receive,
                    "Derived regions must invalidate cached counters"
                );
            }
            app.schedule_preparation();
            let mut queued = jobs(&work);
            assert_eq!(
                queued.len(),
                1,
                "Only the changed review needs another render"
            );
            let job = queued.pop().unwrap();
            assert!(!job.page.needs_ocr());
            let result = normalized_result(&job, &raw, with_images);
            assert!(result.ocr_regions.is_none());
            if let Some(uid) = current_unit {
                assert_eq!(
                    result
                        .page
                        .regions
                        .iter()
                        .find(|r| r.kind == Kind::Unit)
                        .unwrap()
                        .uid,
                    uid
                );
            }
            let final_regions = result.page.regions.clone();
            app.receive_prepared(&ctx, job.ticket, 0, job.input, Ok(Box::new(result)));
            assert_eq!(app.project.pages[0].regions, final_regions);
            assert!(app.project.pages[0].regions.contains(&guard));
            assert!(app.preparation_ready(0));
            assert_eq!(
                app.flow.preparation.entries[&0].configuration,
                export::review_configuration(&app.project.pages, &app.project.settings)
            );
            app.schedule_preparation();
            assert!(
                jobs(&work).is_empty(),
                "A fresh matching result ends the render cycle"
            );
            std::fs::remove_file(source.path()).unwrap();
        }
    }

    fn complete(app: &mut App, ctx: &egui::Context, mut job: worker::PreparationJob) {
        complete_with_ocr(app, ctx, &mut job, Vec::new());
    }
    fn complete_with_ocr(
        app: &mut App,
        ctx: &egui::Context,
        job: &mut worker::PreparationJob,
        regions: Vec<Region>,
    ) {
        let version = job.page.source.version().unwrap();
        job.page.apply_ocr_result(regions.clone(), 0., version);
        let qa = crate::experion_theme::run_qa_gate(
            &image::RgbImage::from_pixel(1, 1, image::Rgb([192; 3])),
            (1, 1),
            0,
        );
        let result = worker::PreparedPage {
            configuration: export::review_configuration(
                std::slice::from_ref(job.page.as_ref()),
                &job.settings,
            ),
            page: job.page.clone(),
            ocr_regions: Some(regions),
            qa: Some(qa),
            effective: "OCR concluído · comparação pronta".into(),
            images: None,
            cancelled: false,
        };
        app.receive_prepared(
            ctx,
            job.ticket,
            result.page.id,
            job.input.clone(),
            Ok(Box::new(result)),
        );
    }
    #[test]
    fn confirming_crops_queues_focus_first_once_and_ready_pages_remain_editable() {
        let ctx = egui::Context::default();
        let (mut app, _, work) = app(&ctx);
        let source = source("automatic-focus");
        app.project.pages = (0..3)
            .map(|id| {
                let mut p = Page::new(id, format!("page{id}"), source.clone());
                p.selected = true;
                p
            })
            .collect();
        app.set_focus(2);
        app.advance_workflow();
        app.advance_workflow();
        assert_eq!(app.flow.step, 2);
        assert!(app.review.workspace.collapsed);
        assert!(!app.views.comparison);
        assert!(!app.worker.busy);
        let mut pending = jobs(&work);
        assert_eq!(pending.len(), 3);
        assert_eq!(pending[0].page.id, 2);
        app.review.workspace.collapsed = false;
        app.views.comparison = true;
        app.go(1);
        app.go(2);
        assert!(app.review.workspace.collapsed);
        assert!(!app.views.comparison);
        app.schedule_preparation();
        assert!(jobs(&work).is_empty());
        complete(&mut app, &ctx, pending.remove(0));
        assert!(app.project.pages[2].analyzed);
        assert!(!app.worker.busy);
        assert_eq!(app.selection.focus, Some(2));
        assert_eq!(
            app.flow.preparation.entries[&2].stage as u8,
            Stage::Ready as u8
        );
        app.advance_workflow();
        assert!(app.flow.validation_request.is_none());
        assert!(jobs(&work).is_empty());
        for job in pending {
            complete(&mut app, &ctx, job);
        }
        let validation: Vec<_> = work
            .try_iter()
            .filter(|(_, task)| matches!(task, Task::ValidateReview(..)))
            .collect();
        assert_eq!(validation.len(), 1);
        assert!(app.worker.busy);
        std::fs::remove_file(source.path()).unwrap();
    }
    #[test]
    fn a_changed_crop_requeues_only_that_page_and_late_results_cannot_replace_it() {
        let ctx = egui::Context::default();
        let (mut app, _, work) = app(&ctx);
        let source = source("automatic-crop");
        app.project.pages = (0..2)
            .map(|id| {
                let mut p = Page::new(id, format!("page{id}"), source.clone());
                p.selected = true;
                p
            })
            .collect();
        app.set_focus(0);
        app.advance_workflow();
        app.advance_workflow();
        for job in jobs(&work) {
            complete(&mut app, &ctx, job);
        }
        app.go(1);
        app.project.pages[1].set_crop(BoxN {
            x: 0.1,
            y: 0.1,
            w: 0.8,
            h: 0.8,
        });
        app.invalidate();
        app.advance_workflow();
        let mut changed = jobs(&work);
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].page.id, 1);
        let old = changed.remove(0);
        app.project.pages[1].set_crop(BoxN::default());
        app.invalidate();
        complete(&mut app, &ctx, old);
        assert!(!app.project.pages[1].analyzed);
        assert!(app.project.pages[0].analyzed);
        std::fs::remove_file(source.path()).unwrap();
    }
    #[test]
    fn cancel_and_retry_keep_completed_pages_and_retry_only_failure_or_pending_work() {
        let ctx = egui::Context::default();
        let (mut app, _, work) = app(&ctx);
        let source = source("automatic-retry");
        app.project.pages = (0..3)
            .map(|id| {
                let mut p = Page::new(id, format!("page{id}"), source.clone());
                p.selected = true;
                p
            })
            .collect();
        app.set_focus(0);
        app.advance_workflow();
        app.advance_workflow();
        let mut pending = jobs(&work);
        complete(&mut app, &ctx, pending.remove(0));
        let failure = pending.remove(0);
        app.receive_prepared(
            &ctx,
            failure.ticket,
            failure.page.id,
            failure.input,
            Err("OCR fixture failure".into()),
        );
        app.interrupt_preparation();
        app.flow.preparation.paused = true;
        assert!(pending[0].cancel.load(Ordering::Relaxed));
        assert!(app.project.pages[0].analyzed);
        app.start_preparation(true);
        let resumed = jobs(&work);
        assert_eq!(resumed.len(), 2);
        assert!(resumed
            .iter()
            .all(|job| job.page.id != 0 && !job.cancel.load(Ordering::Relaxed)));
        let generation = app.worker.project_generation;
        app.reset_project_state();
        assert!(app.worker.project_generation > generation);
        for job in resumed {
            assert!(job.cancel.load(Ordering::Relaxed));
            complete(&mut app, &ctx, job);
        }
        assert!(app.flow.preparation.entries.is_empty());
        std::fs::remove_file(source.path()).unwrap();
    }
    #[test]
    fn paused_preparation_cannot_restart_ocr_through_a_preview_request() {
        let ctx = egui::Context::default();
        let (mut app, _out, work) = app(&ctx);
        let source = source("automatic-paused-preview");
        let mut page = Page::new(0, "paused".into(), source.clone());
        page.selected = true;
        app.project.pages = vec![page];
        app.set_focus(0);
        app.advance_workflow();
        app.advance_workflow();
        assert_eq!(jobs(&work).len(), 1);
        app.interrupt_preparation();
        app.flow.preparation.paused = true;
        app.preview.due = Some(Instant::now());
        app.receive(&ctx);
        let previews: Vec<_> = work
            .try_iter()
            .filter_map(|(_, task)| match task {
                Task::Preview(_, _, _, full) => Some(full),
                Task::PreparePage(_) => panic!("Paused preparation must not enqueue OCR"),
                _ => None,
            })
            .collect();
        assert_eq!(previews, vec![true]);
        std::fs::remove_file(source.path()).unwrap();
    }
    #[test]
    fn reopening_a_review_reuses_valid_ocr_and_rejects_the_old_sessions_results() {
        let ctx = egui::Context::default();
        let (mut app, out, work) = app(&ctx);
        let source = source("automatic-resume");
        let mut page = Page::new(0, "saved review".into(), source.clone());
        page.selected = true;
        page.confirm_crop();
        page.apply_ocr_result(Vec::new(), 0., source.version().unwrap());
        app.project.pages = vec![page];
        app.flow.reached = 2;
        app.flow.step = 2;
        let file = source.path().with_extension("pivision");
        crate::session::write_session_with_workflow(
            &file,
            &app.project.pages,
            &app.project.settings,
            Some(app.workflow()),
        )
        .unwrap();
        let old_generation = app.worker.project_generation;
        app.configure_start(None, Some(file.clone()));
        assert_eq!(app.flow.step, 2);
        let resumed = jobs(&work);
        assert_eq!(resumed.len(), 1);
        assert!(!resumed[0].page.needs_ocr());
        let input = resumed[0].input.clone();
        let ticket = resumed[0].ticket;
        out.send((
            old_generation,
            Message::Prepared(ticket, 0, input, Err("Previous session error".into())),
        ))
        .unwrap();
        app.receive(&ctx);
        assert!(app.preparation_pending(0));
        assert!(jobs(&work).is_empty());
        let job = resumed.into_iter().next().unwrap();
        let result = normalized_result(&job, &[], false);
        assert!(result.ocr_regions.is_none());
        app.receive_prepared(&ctx, job.ticket, 0, job.input, Ok(Box::new(result)));
        assert!(app.preparation_ready(0));
        assert!(
            !app.project.dirty,
            "Reusing saved OCR must not prompt for another save"
        );
        std::fs::remove_file(file).unwrap();
        std::fs::remove_file(source.path()).unwrap();
    }
    #[test]
    fn a_generic_region_receives_the_recognized_number_and_the_latest_manual_choice() {
        let ctx = egui::Context::default();
        let (mut app, _out, work) = app(&ctx);
        let source = source("automatic-manual-choice");
        let mut page = Page::new(0, "manual".into(), source.clone());
        page.selected = true;
        let region = Region {
            kind: Kind::Value,
            text: String::new(),
            rect: BoxN::default(),
            manual: true,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        };
        page.regions.push(region.clone());
        app.project.pages = vec![page];
        app.set_focus(0);
        app.advance_workflow();
        app.advance_workflow();
        let mut pending = jobs(&work);
        assert_eq!(pending.len(), 1);
        app.project.pages[0].regions[0].choose(crate::model::ReviewChoice::Keep);
        let mut recognized = region;
        recognized.text = "12.5".into();
        recognized.manual = false;
        recognized.numeric_only = true;
        recognized.number_bbox = Some(recognized.rect);
        recognized.independently_confirmed = true;
        recognized.confidence = Some(1.);
        complete_with_ocr(&mut app, &ctx, &mut pending[0], vec![recognized]);
        assert!(app.project.pages[0].analyzed);
        assert_eq!(app.project.pages[0].regions.len(), 1);
        assert_eq!(app.project.pages[0].regions[0].text, "12.5");
        assert_eq!(
            app.project.pages[0].regions[0].review_choice,
            Some(crate::model::ReviewChoice::Keep)
        );
        assert!(!app.project.pages[0].regions[0].remove);
        assert!(app.flow.preparation.dirty);
        std::fs::remove_file(source.path()).unwrap();
    }
}
