//! Preparation is independent from foreground editing and export tasks.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Queued,
    Ready,
    Failed,
    Waiting,
}
struct Entry {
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
        self.workspace.problem_cache = None;
        self.preparation.entries.insert(
            id,
            Entry {
                input: worker::preparation_key(&self.pages[id], &self.settings).unwrap(),
                ticket: 0,
                token: Arc::new(AtomicBool::new(false)),
                stage: Stage::Ready,
                configuration: export::review_configuration(
                    std::slice::from_ref(&self.pages[id]),
                    &self.settings,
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
        self.workspace.problem_cache = None;
        let entry = self.preparation.entries.get_mut(&id).unwrap();
        entry.stage = Stage::Queued;
        entry.qa = None;
        entry.phase = phase;
        entry.message = "Na fila".into();
    }
    pub(super) fn invalidate_preparation_validation(&mut self) {
        self.preparation.waiting_validation = false;
    }
    pub(super) fn prepared_quality(
        &self,
        id: usize,
    ) -> Option<&crate::experion_theme::QaGateReport> {
        self.preparation
            .entries
            .get(&id)
            .filter(|_| self.preparation_ready(id))
            .and_then(|e| e.qa.as_ref())
    }
    pub(super) fn preparation_label(&self, id: usize) -> String {
        if self.preparation_ready(id) {
            return tr("Imagem preparada");
        }
        self.preparation.entries.get(&id).map_or_else(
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
        self.preparation
            .entries
            .get(&id)
            .filter(|e| e.stage == Stage::Failed)
            .map(|e| e.message.clone())
    }
    pub(super) fn preparation_paused(&self) -> bool {
        self.preparation.paused
    }
    pub(super) fn validation_waiting(&self) -> bool {
        self.preparation.waiting_validation || self.validation_request.is_some()
    }
    pub(super) fn retry_preparation(&mut self, id: usize) {
        if let Some(entry) = self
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
        if self.busy && self.foreground_ocr && !self.cancel.load(Ordering::Relaxed) {
            return Some((
                tr("Região selecionada"),
                self.progress.0,
                self.progress.1.max(1),
            ));
        }
        let (id, _) = self
            .preparation
            .entries
            .iter()
            .filter(|(id, entry)| {
                entry.stage == Stage::Queued
                    && entry.phase == Some(worker::AnalysisPhase::Recognizing)
                    && !entry.token.load(Ordering::Relaxed)
                    && self.pages.get(**id).is_some_and(|p| p.selected)
            })
            .min_by_key(|(id, _)| (Some(**id) != self.focus, **id))?;
        let ready = self
            .pages
            .iter()
            .filter(|p| p.selected && self.preparation_ready(p.id))
            .count();
        Some((self.pages[*id].label.clone(), ready, self.count()))
    }

    pub(super) fn ocr_detail(&self) -> crate::ocr::progress::Progress {
        if self.busy && self.foreground_ocr {
            return self.foreground_ocr_progress;
        }
        self.preparation
            .entries
            .iter()
            .filter(|(id, e)| {
                e.stage == Stage::Queued
                    && e.phase == Some(worker::AnalysisPhase::Recognizing)
                    && !e.token.load(Ordering::Relaxed)
                    && self.pages.get(**id).is_some_and(|p| p.selected)
            })
            .min_by_key(|(id, _)| (Some(**id) != self.focus, **id))
            .map_or_else(Default::default, |(_, e)| e.detail)
    }

    pub(super) fn preparation_progress(
        &mut self,
        ticket: u64,
        id: usize,
        detail: crate::ocr::progress::Progress,
    ) {
        if let Some(entry) = self.preparation.entries.get_mut(&id).filter(|e| {
            e.ticket == ticket
                && e.stage == Stage::Queued
                && !e.token.load(Ordering::Relaxed)
                && self.pages.get(id).is_some_and(|p| {
                    p.selected
                        && worker::preparation_key(p, &self.settings).ok().as_ref()
                            == Some(&e.input)
                })
        }) {
            entry.detail.update(detail);
        }
    }

    fn cancel_preparation(&mut self) {
        self.preparation.paused = true;
        self.preparation.waiting_validation = false;
        for entry in self
            .preparation
            .entries
            .values_mut()
            .filter(|e| e.stage == Stage::Queued)
        {
            entry.token.store(true, Ordering::Relaxed);
            entry.stage = Stage::Waiting;
        }
    }

    pub(super) fn cancel_analysis(&mut self) {
        if self.busy && self.foreground_ocr {
            self.cancel.store(true, Ordering::Relaxed);
        } else {
            self.cancel_preparation();
        }
    }

    pub(super) fn interrupt_preparation(&mut self) {
        for entry in self.preparation.entries.values_mut() {
            entry.token.store(true, Ordering::Relaxed);
            if entry.stage == Stage::Queued {
                entry.stage = Stage::Waiting;
            }
        }
        self.preparation.waiting_validation = false;
        self.preparation.dirty = true;
    }
    pub(super) fn preparation_started(&mut self, ticket: u64, id: usize) {
        if let Some(entry) = self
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
        if let Some(entry) = self.preparation.entries.get_mut(&id).filter(|e| {
            e.ticket == ticket && e.stage == Stage::Queued && !e.token.load(Ordering::Relaxed)
        }) {
            entry.message = tr(phase.label());
            entry.phase = Some(phase);
        }
    }
    pub(super) fn start_preparation(&mut self, retry: bool) {
        self.preparation.paused = false;
        self.preparation.dirty = true;
        if retry {
            for entry in self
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
        if !self.preparation.dirty
            && self
                .preparation
                .scanned
                .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.preparation.dirty = false;
        self.preparation.scanned = Some(Instant::now());
        // Invalid crops cancel their own work even while the operator is back in step 2.
        for (&id, entry) in &mut self.preparation.entries {
            let valid = self.pages.get(id).is_some_and(|p| {
                p.selected
                    && p.crop_confirmed()
                    && worker::preparation_key(p, &self.settings).ok().as_ref()
                        == Some(&entry.input)
            });
            if !valid {
                entry.token.store(true, Ordering::Relaxed);
                entry.stage = Stage::Waiting;
                entry.message = tr("Origem ou recorte alterado · confirme novamente");
            }
        }
        if self.step != 2 || self.busy || self.preparation.paused {
            return;
        }
        let mut pages = self.selected();
        pages.sort_by_key(|p| Some(p.id) != self.focus);
        for page in pages.into_iter().filter(|p| p.crop_confirmed()) {
            let Ok(input) = worker::preparation_key(&page, &self.settings) else {
                continue;
            };
            let configuration =
                export::review_configuration(std::slice::from_ref(&page), &self.settings);
            if self.preparation.entries.get(&page.id).is_some_and(|entry| {
                entry.input == input
                    && (entry.stage == Stage::Queued
                        || entry.stage == Stage::Failed
                        || entry.stage == Stage::Ready && entry.configuration == configuration)
            }) {
                continue;
            }
            if let Some(old) = self.preparation.entries.get(&page.id) {
                old.token.store(true, Ordering::Relaxed);
            }
            self.preparation.next = self.preparation.next.wrapping_add(1);
            let token = Arc::new(AtomicBool::new(false));
            let ticket = self.preparation.next;
            let id = page.id;
            let job = worker::PreparationJob {
                ticket,
                input: input.clone(),
                page: Box::new(page),
                settings: self.settings.clone(),
                focused: Some(id) == self.focus,
                cancel: token.clone(),
            };
            self.preparation.entries.insert(
                id,
                Entry {
                    input,
                    ticket,
                    token,
                    stage: Stage::Queued,
                    configuration,
                    qa: None,
                    message: tr("Na fila"),
                    phase: None,
                    detail: Default::default(),
                },
            );
            if !self.send_task(Task::PreparePage(Box::new(job))) {
                if let Some(entry) = self.preparation.entries.get_mut(&id) {
                    entry.stage = Stage::Failed;
                    entry.message = tr("Não foi possível enfileirar a preparação.");
                }
            }
        }
        if let Some(id) = self.focus {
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
        let Some(entry) = self.preparation.entries.get(&id) else {
            return;
        };
        if entry.ticket != ticket || entry.input != input {
            return;
        }
        if self.pages.get(id).is_none_or(|p| {
            worker::preparation_key(p, &self.settings).ok().as_ref() != Some(&input)
        }) {
            return;
        }
        let cancelled = entry.token.load(Ordering::Relaxed);
        let same_review = self.pages.get(id).is_some_and(|page| {
            entry.configuration
                == export::review_configuration(std::slice::from_ref(page), &self.settings)
        });
        match result {
            Ok(prepared) => {
                let recognized = prepared.ocr_regions.is_some();
                let current = &mut self.pages[id];
                if same_review {
                    // Adopt the normalized regions and their stable UIDs together. Raw OCR
                    // alone would lose compound splitting and enqueue this input forever.
                    // A cached re-render of an unchanged saved page only
                    // refreshes its preview and QA, not the session data.
                    if recognized
                        || current.regions != prepared.page.regions
                        || current.warnings != prepared.page.warnings
                    {
                        *current = (*prepared.page).clone();
                        self.dirty = true;
                        self.bump_content();
                    }
                } else if current.needs_ocr() && prepared.page.analyzed {
                    if let (Some(automatic), Some(version)) =
                        (prepared.ocr_regions, prepared.page.analysis_source_version)
                    {
                        current.apply_ocr_result(automatic, prepared.page.angle, version);
                        current.warnings = prepared.page.warnings.clone();
                    }
                    self.dirty = true;
                    self.bump_content();
                }
                if !same_review {
                    let policy_changed = if let Some(images) = &prepared.images {
                        let normalized =
                            crate::processing::operational_page(&images.original, &self.pages[id]);
                        let changed = normalized.regions != self.pages[id].regions;
                        self.pages[id] = normalized;
                        changed
                    } else {
                        self.pages[id].apply_operational_policy()
                    };
                    if policy_changed {
                        self.dirty = true;
                        self.bump_content();
                    }
                }
                let configuration = export::review_configuration(
                    std::slice::from_ref(&self.pages[id]),
                    &self.settings,
                );
                let entry = self.preparation.entries.get_mut(&id).unwrap();
                if prepared.cancelled && prepared.qa.is_none() {
                    entry.stage = Stage::Waiting;
                    entry.message = prepared.effective;
                } else if prepared.configuration == configuration && !self.pages[id].needs_ocr() {
                    entry.stage = Stage::Ready;
                    entry.configuration = configuration;
                    entry.qa = prepared.qa.clone();
                    entry.message = prepared.effective;
                    if recognized && self.focus == Some(id) && self.step == 2 {
                        self.review_comparison = false;
                        self.expanded = None;
                    }
                    if self.focus == Some(id)
                        && self.step == 2
                        && self.workspace.adjustment.is_none()
                    {
                        if let Some(images) = prepared.images {
                            self.set_preview_geometry(images.geometry);
                            self.pixels = Some(images.original.to_rgb8());
                            self.original = Some(texture(ctx, "preview-before", &images.original));
                            self.preview_source_version = images.source_version;
                            self.cleaned = images
                                .normalized
                                .as_ref()
                                .map(|i| texture(ctx, "preview-after", i));
                            self.comparison_original = images
                                .comparison_original
                                .as_ref()
                                .map(|i| texture(ctx, "comparison-before", i));
                            self.preview_qa = images.qa_gate;
                            self.preview_filters = images.filters_applied;
                            self.preview_error = images.warning;
                            self.preview_due = None;
                            self.align_pending_region();
                        } else {
                            self.preview_due = Some(Instant::now());
                        }
                    }
                } else {
                    entry.stage = Stage::Waiting;
                    self.preparation.dirty = true;
                }
            }
            Err(error) => {
                let entry = self.preparation.entries.get_mut(&id).unwrap();
                entry.stage = if cancelled {
                    Stage::Waiting
                } else {
                    Stage::Failed
                };
                entry.message = error;
                if self.focus == Some(id) {
                    self.preview_due = Some(Instant::now());
                }
            }
        }
        if self.focus == Some(id)
            && self.step == 2
            && self.workspace.adjustment.is_some()
            && self.preparation_ready(id)
        {
            self.preview_only();
        }
        self.finish_prepared_validation();
    }
    pub(super) fn preparation_pending(&self, id: usize) -> bool {
        self.preparation
            .entries
            .get(&id)
            .is_some_and(|e| e.stage == Stage::Queued)
    }
    pub(super) fn preparation_ready(&self, id: usize) -> bool {
        self.preparation.entries.get(&id).is_some_and(|e| {
            e.stage == Stage::Ready
                && self.pages.get(id).is_some_and(|p| {
                    e.configuration
                        == export::review_configuration(std::slice::from_ref(p), &self.settings)
                })
        })
    }
    pub(super) fn validate_preparation(&mut self) {
        self.preparation.waiting_validation = true;
        self.preparation.dirty = true;
        self.schedule_preparation();
        self.finish_prepared_validation();
    }
    pub(super) fn finish_prepared_validation(&mut self) {
        if self.busy || self.review_draft_dirty() || !self.preparation.waiting_validation {
            return;
        }
        if let Some((id, message)) = self.pages.iter().filter(|p| p.selected).find_map(|p| {
            self.preparation
                .entries
                .get(&p.id)
                .filter(|e| e.stage == Stage::Failed)
                .map(|e| (p.id, e.message.clone()))
        }) {
            self.preparation.waiting_validation = false;
            self.set_focus(id);
            self.set_notice(
                tr(format!("A preparação desta tela falhou: {message}")),
                NoticeKind::Warning,
            );
            return;
        }
        let ready = self.pages.iter().filter(|p| p.selected).all(|p| {
            self.preparation.entries.get(&p.id).is_some_and(|e| {
                e.stage == Stage::Ready
                    && e.configuration
                        == export::review_configuration(std::slice::from_ref(p), &self.settings)
            })
        });
        if !ready || self.count() == 0 {
            return;
        }
        let pages = self.selected();
        let cached = pages
            .iter()
            .filter_map(|page| {
                let entry = self.preparation.entries.get(&page.id)?;
                Some(worker::PreparedValidation {
                    page_id: page.id,
                    configuration: entry.configuration.clone(),
                    qa: entry.qa.clone()?,
                })
            })
            .collect();
        self.preparation.waiting_validation = false;
        let revision = self.content_rev;
        self.validation_request = Some(revision);
        self.workspace.validation_job = Some(revision);
        self.dispatch(Task::ValidateReview(
            pages,
            self.settings.clone(),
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
    fn final_preparation_while_inventory_is_busy_defers_then_dispatches_validation() {
        for success in [true, false] {
            let ctx = egui::Context::default();
            let (mut app, out, work) = app(&ctx);
            let source = source("validation-during-inventory");
            app.pages = (0..2)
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
            assert!(app.preparation.waiting_validation);
            assert!(app.validation_request.is_none());
            app.dispatch(Task::ExportInventory(
                app.selected(),
                app.settings.clone(),
                PathBuf::from("fixture-inventory.csv"),
            ));
            assert!(app.busy);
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
            assert!(app.preparation.waiting_validation);
            assert!(app.validation_request.is_none());
            assert!(app.workspace.validation_job.is_none());
            assert!(work
                .try_iter()
                .all(|(_, task)| !matches!(task, Task::ValidateReview(..))));

            let result = if success {
                Ok(PathBuf::from("fixture-inventory.csv"))
            } else {
                Err("Inventory fixture failure".into())
            };
            out.send((app.project_generation, Message::InventoryExported(result)))
                .unwrap();
            app.receive(&ctx);
            assert_eq!(
                work.try_iter()
                    .filter(|(_, task)| matches!(task, Task::ValidateReview(..)))
                    .count(),
                1
            );
            assert!(app.busy);
            assert!(app.validation_request.is_some());
            assert_eq!(app.workspace.validation_job, app.validation_request);
            assert!(!app.preparation.waiting_validation);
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
        app.pages = vec![page];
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
        app.preparation_progress(job.ticket, 0, detail);
        assert_eq!(app.ocr_detail(), detail);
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
        app.foreground_ocr = true;
        app.busy = true;
        app.progress = (0, 1, String::new());
        app.cancel.store(false, Ordering::Relaxed);
        assert!(app.ocr_activity().is_some());
        app.busy = false;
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
                Box::new(worker::PreviewImages {
                    geometry: None,
                    analyzed_page: None,
                    source_version: page.source.version().ok(),
                    original,
                    normalized: None,
                    comparison_original: None,
                    warning: String::new(),
                    qa_gate: Some(qa.clone()),
                    filters_applied: vec![],
                })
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
            app.pages = vec![page];
            app.set_focus(0);
            app.step = 2;
            app.workflow_reached = 2;
            app.schedule_preparation();
            let mut queued = jobs(&work);
            assert_eq!(queued.len(), 1);
            let job = queued.pop().unwrap();
            assert_eq!(job.page.needs_ocr(), needs_ocr);
            let result = normalized_result(&job, &raw, false);
            assert_eq!(result.page.regions.len(), 2);
            let expected = result.page.regions.clone();
            app.review_comparison = true;
            app.receive_prepared(&ctx, job.ticket, 0, job.input, Ok(Box::new(result)));
            assert_eq!(
                app.review_comparison, !needs_ocr,
                "New OCR opens the two panels; cached render preserves a later view choice"
            );
            assert_eq!(app.pages[0].regions, expected);
            assert!(app.preparation_ready(0));
            assert!(app.preparation.entries[&0].qa.as_ref().unwrap().passed);
            assert!(!app.pages[0].needs_ocr());
            assert!(app.pages[0].regions[0].authorized_for_removal());
            let unit = &app.pages[0].regions[1];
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
            app.settings.background = Some([221; 3]);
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
            assert_eq!(app.pages[0].regions[1].uid, unit_uid);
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
            app.pages = vec![page];
            app.set_focus(0);
            app.step = 2;
            app.workflow_reached = 2;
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
            app.pages[0].regions.push(guard.clone());
            app.invalidate();
            let before_receive = app.content_rev;
            app.receive_prepared(&ctx, job.ticket, 0, job.input, Ok(Box::new(result)));
            assert!(app.pages[0].regions.contains(&guard));
            assert!(!app.preparation_ready(0));
            assert_eq!(
                app.preparation.entries[&0].stage as u8,
                Stage::Waiting as u8
            );
            assert!(
                app.preparation.entries[&0].qa.is_none(),
                "Never adopt the stale result's QA"
            );
            assert!(app.preview_qa.is_none());
            assert_ne!(
                export::review_configuration(&app.pages, &app.settings),
                stale_configuration
            );
            let current_unit = app.pages[0]
                .regions
                .iter()
                .find(|r| r.kind == Kind::Unit)
                .map(|r| r.uid);
            if with_images {
                assert!(current_unit.is_some());
                assert!(
                    app.content_rev > before_receive,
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
            assert_eq!(app.pages[0].regions, final_regions);
            assert!(app.pages[0].regions.contains(&guard));
            assert!(app.preparation_ready(0));
            assert_eq!(
                app.preparation.entries[&0].configuration,
                export::review_configuration(&app.pages, &app.settings)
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
        app.pages = (0..3)
            .map(|id| {
                let mut p = Page::new(id, format!("page{id}"), source.clone());
                p.selected = true;
                p
            })
            .collect();
        app.set_focus(2);
        app.advance_workflow();
        app.advance_workflow();
        assert_eq!(app.step, 2);
        assert!(app.workspace.collapsed);
        assert!(!app.review_comparison);
        assert!(!app.busy);
        let mut pending = jobs(&work);
        assert_eq!(pending.len(), 3);
        assert_eq!(pending[0].page.id, 2);
        app.workspace.collapsed = false;
        app.review_comparison = true;
        app.go(1);
        app.go(2);
        assert!(app.workspace.collapsed);
        assert!(!app.review_comparison);
        app.schedule_preparation();
        assert!(jobs(&work).is_empty());
        complete(&mut app, &ctx, pending.remove(0));
        assert!(app.pages[2].analyzed);
        assert!(!app.busy);
        assert_eq!(app.focus, Some(2));
        assert_eq!(app.preparation.entries[&2].stage as u8, Stage::Ready as u8);
        app.advance_workflow();
        assert!(app.validation_request.is_none());
        assert!(jobs(&work).is_empty());
        for job in pending {
            complete(&mut app, &ctx, job);
        }
        let validation: Vec<_> = work
            .try_iter()
            .filter(|(_, task)| matches!(task, Task::ValidateReview(..)))
            .collect();
        assert_eq!(validation.len(), 1);
        assert!(app.busy);
        std::fs::remove_file(source.path()).unwrap();
    }
    #[test]
    fn a_changed_crop_requeues_only_that_page_and_late_results_cannot_replace_it() {
        let ctx = egui::Context::default();
        let (mut app, _, work) = app(&ctx);
        let source = source("automatic-crop");
        app.pages = (0..2)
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
        app.pages[1].set_crop(BoxN {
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
        app.pages[1].set_crop(BoxN::default());
        app.invalidate();
        complete(&mut app, &ctx, old);
        assert!(!app.pages[1].analyzed);
        assert!(app.pages[0].analyzed);
        std::fs::remove_file(source.path()).unwrap();
    }
    #[test]
    fn cancel_and_retry_keep_completed_pages_and_retry_only_failure_or_pending_work() {
        let ctx = egui::Context::default();
        let (mut app, _, work) = app(&ctx);
        let source = source("automatic-retry");
        app.pages = (0..3)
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
        app.preparation.paused = true;
        assert!(pending[0].cancel.load(Ordering::Relaxed));
        assert!(app.pages[0].analyzed);
        app.start_preparation(true);
        let resumed = jobs(&work);
        assert_eq!(resumed.len(), 2);
        assert!(resumed
            .iter()
            .all(|job| job.page.id != 0 && !job.cancel.load(Ordering::Relaxed)));
        let generation = app.project_generation;
        app.reset_project_state();
        assert!(app.project_generation > generation);
        for job in resumed {
            assert!(job.cancel.load(Ordering::Relaxed));
            complete(&mut app, &ctx, job);
        }
        assert!(app.preparation.entries.is_empty());
        std::fs::remove_file(source.path()).unwrap();
    }
    #[test]
    fn paused_preparation_cannot_restart_ocr_through_a_preview_request() {
        let ctx = egui::Context::default();
        let (mut app, _out, work) = app(&ctx);
        let source = source("automatic-paused-preview");
        let mut page = Page::new(0, "paused".into(), source.clone());
        page.selected = true;
        app.pages = vec![page];
        app.set_focus(0);
        app.advance_workflow();
        app.advance_workflow();
        assert_eq!(jobs(&work).len(), 1);
        app.interrupt_preparation();
        app.preparation.paused = true;
        app.preview_due = Some(Instant::now());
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
        app.pages = vec![page];
        app.workflow_reached = 2;
        app.step = 2;
        let file = source.path().with_extension("pivision");
        crate::session::write_session_with_workflow(
            &file,
            &app.pages,
            &app.settings,
            Some(app.workflow()),
        )
        .unwrap();
        let old_generation = app.project_generation;
        app.configure_start(None, Some(file.clone()));
        assert_eq!(app.step, 2);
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
            !app.dirty,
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
        app.pages = vec![page];
        app.set_focus(0);
        app.advance_workflow();
        app.advance_workflow();
        let mut pending = jobs(&work);
        assert_eq!(pending.len(), 1);
        app.pages[0].regions[0].choose(crate::model::ReviewChoice::Keep);
        let mut recognized = region;
        recognized.text = "12.5".into();
        recognized.manual = false;
        recognized.numeric_only = true;
        recognized.number_bbox = Some(recognized.rect);
        recognized.independently_confirmed = true;
        recognized.confidence = Some(1.);
        complete_with_ocr(&mut app, &ctx, &mut pending[0], vec![recognized]);
        assert!(app.pages[0].analyzed);
        assert_eq!(app.pages[0].regions.len(), 1);
        assert_eq!(app.pages[0].regions[0].text, "12.5");
        assert_eq!(
            app.pages[0].regions[0].review_choice,
            Some(crate::model::ReviewChoice::Keep)
        );
        assert!(!app.pages[0].regions[0].remove);
        assert!(app.preparation.dirty);
        std::fs::remove_file(source.path()).unwrap();
    }
}
