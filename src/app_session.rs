use super::*;
use crate::session::{
    disk_revision, load_session_revision, save_session_revision, DiskRevision, SaveConflict,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReplaceDecision {
    Save,
    Discard,
    Cancel,
}

impl App {
    pub fn configure_start(&mut self, step: Option<usize>, session: Option<PathBuf>) {
        if let Some(path) = session {
            if self.worker.busy {
                self.worker.cancel.store(true, Ordering::Relaxed);
                self.worker.busy = false;
            }
            match load_session_revision(&path) {
                Ok((session, revision)) => self.install_session(path, session, revision),
                Err(e) => {
                    self.error(tr(format!("Erro ao abrir: {e:#}")));
                }
            }
        }
        if let Some(step) = step {
            let target = step.min(3);
            if target == 0 {
                self.go(0);
            } else if !self.project.pages.is_empty() && self.count() > 0 {
                self.go(target);
            }
        }
    }

    fn install_session(&mut self, path: PathBuf, session: Session, revision: DiskRevision) {
        let preferred = self.selection.focus.filter(|&index| {
            self.project.pages.get(index).is_some_and(|old| {
                session
                    .pages
                    .get(index)
                    .is_some_and(|p| p.source == old.source)
            })
        });
        self.project.pages = session.pages;
        self.project.settings = session.settings;
        self.reset_project_state();
        self.focus_session_page(preferred);
        self.record_session(path, revision);
        self.set_notice(tr("Sessão aberta."), NoticeKind::Success);
        self.restore_workflow(session.workflow);
    }

    fn focus_session_page(&mut self, preferred: Option<usize>) {
        let pages = &self.project.pages;
        if !pages.is_empty() {
            let target = preferred
                .filter(|&index| pages.get(index).is_some_and(|p| p.selected))
                .or_else(|| pages.iter().position(|p| p.selected))
                .or_else(|| preferred.filter(|&index| index < pages.len()))
                .unwrap_or(0);
            self.set_focus(target);
        }
    }

    fn record_session(&mut self, path: PathBuf, revision: DiskRevision) {
        // Undo can return to a different file. Keep its last observed revision,
        // never adopt a later writer's contents as the baseline during undo.
        self.project.session_revisions.retain(|key, _| {
            self.history.undo.contains_path(key) || self.history.redo.contains_path(key)
        });
        self.project
            .session_revisions
            .insert(path.clone(), revision);
        self.project.session_path = Some(path);
        self.mark_saved();
    }

    /// Switching documents and restoring history both retire jobs sent under
    /// the previous generation. Keep the project data and undo/redo stacks.
    fn begin_project_revision(&mut self) {
        self.worker.project_generation = self.worker.project_generation.wrapping_add(1);
        self.worker.pending_import = None;
        self.history.coalescing.reset();
        self.history.text_edit_session = None;
        self.review = Default::default();
        self.preview = PreviewState {
            revision: self.preview.revision.wrapping_add(1),
            ..Default::default()
        };
        self.views.expanded = None;
        self.crop = CropState {
            in_pixels: self.crop.in_pixels,
            ..Default::default()
        };
        self.selection.focus = None;
        self.selection.range_error.clear();
        self.selection.range = range_text(&self.project.pages);
    }

    fn release_document_views(&mut self) {
        crate::ingest::release_shared_layouts();
        self.thumbnails = Default::default();
        self.cache = Default::default();
        self.search.discard_results();
        self.selection.scroll_to_page = None;
        let _ = self.send_task(Task::Thumbnails(vec![], vec![]));
        let _ = self.send_task(Task::ReleaseDocuments);
    }

    pub(super) fn reset_project_state(&mut self) {
        self.worker.failures = 0;
        self.flow = Default::default();
        self.export = Default::default();
        self.begin_project_revision();
        self.release_document_views();
        self.bump_content();
    }

    // Only persisted project data participates, not selection, viewport,
    // preparation tickets, or the transient review epoch touched by undo.
    fn project_digest(&self) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        serde_json::to_writer(
            &mut digest,
            &(
                &self.project.session_path,
                &self.project.pages,
                &self.project.settings,
            ),
        )
        .ok()?;
        Some(digest.finalize().into())
    }
    pub(super) fn mark_saved(&mut self) {
        self.project.saved_content = self.project_digest();
        self.project.dirty = false;
        self.history.coalescing.reset();
    }

    pub(super) fn snapshot(&mut self) {
        self.history.coalescing.reset();
        self.push_snapshot(self.project.settings.clone());
    }

    pub(super) fn snapshot_settings_discrete(&mut self, before: &Settings) {
        self.history.coalescing.reset();
        self.push_snapshot(before.clone());
    }

    pub(super) fn push_snapshot(&mut self, settings: Settings) {
        self.history.redo = crate::history::History::default();
        self.history.text_edit_session = None;
        self.history.undo.push_back(Session {
            version: crate::versions::SESSION_SCHEMA,
            pages: self.project.pages.clone(),
            settings,
            workflow: Some(self.history_workflow()),
            session_path: self.project.session_path.clone(),
        });
        self.project.dirty = true;
        self.bump_content();
    }

    /// Like [`Self::snapshot`] but collapses a continuous gesture (slider/DragValue drags that
    /// edit every frame) into a single undo step instead of flooding the 20-slot history.
    pub(super) fn snapshot_coalesced(&mut self, control: u64) {
        if !self.history.coalescing.should_snapshot(control) {
            self.project.dirty = true;
            self.bump_content();
        } else {
            self.push_snapshot(self.project.settings.clone());
        }
    }

    fn current_history_state(&self) -> Session {
        Session {
            version: crate::versions::SESSION_SCHEMA,
            pages: self.project.pages.clone(),
            settings: self.project.settings.clone(),
            workflow: Some(self.history_workflow()),
            session_path: self.project.session_path.clone(),
        }
    }
    pub(super) fn undo(&mut self) {
        self.cancel_crop_gesture();
        if self.history.undo.is_empty() || self.guard_review(app_review_workspace::Action::Undo) {
            return;
        }
        self.review.workspace.draft = None;
        if let Some(session) = self.history.undo.pop_back() {
            self.history.redo.push_back(self.current_history_state());
            self.restore_history(session);
            self.set_notice(tr("Última alteração desfeita."), NoticeKind::Info);
        }
    }
    pub(super) fn redo(&mut self) {
        self.cancel_crop_gesture();
        if self.history.redo.is_empty() || self.guard_review(app_review_workspace::Action::Redo) {
            return;
        }
        self.review.workspace.draft = None;
        if let Some(session) = self.history.redo.pop_back() {
            self.history.undo.push_back(self.current_history_state());
            self.restore_history(session);
            self.set_notice(tr("Última alteração refeita."), NoticeKind::Info);
        }
    }
    fn restore_history(&mut self, s: Session) {
        self.interrupt_preparation();
        let prev_focus = self
            .selection
            .focus
            .and_then(|i| self.project.pages.get(i).map(|p| (i, p.source.clone())));
        let same_sources = s.pages.len() == self.project.pages.len()
            && s.pages
                .iter()
                .zip(&self.project.pages)
                .all(|(a, b)| a.source == b.source);
        self.project.pages = s.pages;
        self.project.settings = s.settings;
        self.project.session_path = s.session_path;
        self.begin_project_revision();
        self.flow.review_validation = None;
        self.flow.validation_request = None;
        if same_sources {
            // Completed images and search results still apply. In-flight
            // messages will be discarded by the generation check in receive.
            self.thumbnails.discard_requests();
            if self.search.busy {
                self.search.discard_results();
            }
        } else {
            self.flow.preparation = Default::default();
            self.release_document_views();
        }
        if !self.project.pages.is_empty() {
            let target_focus = prev_focus
                .and_then(|(old_idx, old_src)| {
                    self.project
                        .pages
                        .get(old_idx)
                        .filter(|p| p.source == old_src)
                        .map(|_| old_idx)
                        .or_else(|| self.project.pages.iter().position(|p| p.source == old_src))
                        .or_else(|| Some(old_idx.min(self.project.pages.len() - 1)))
                })
                .unwrap_or(0);
            self.focus_session_page(Some(target_focus));
        }
        // restore_workflow can enqueue OCR immediately. Its first ticket must
        // use the restored focus and the final content revision.
        self.invalidate_view();
        if same_sources {
            if let Some(approval) = s.workflow.as_ref().and_then(|w| w.approval.as_deref()) {
                self.flow.review_validation = self.revalidate_history(approval);
            }
        }
        self.restore_workflow(s.workflow);
        let blank = self.project.pages.is_empty()
            && self.project.session_path.is_none()
            && self.project.settings == Settings::default();
        self.project.dirty = !blank
            && (self.project.saved_content.is_none()
                || self.project_digest() != self.project.saved_content);
    }

    pub(super) fn save(&mut self) {
        self.cancel_crop_gesture();
        if self.project.pages.is_empty() {
            self.set_notice(tr("Adicione os arquivos para começar."), NoticeKind::Info);
            return;
        }
        if self.guard_review(app_review_workspace::Action::Save) {
            return;
        }
        let path = self.project.session_path.clone().or_else(|| {
            rfd::FileDialog::new()
                .add_filter(tr("Sessão PI Vision"), &["pivision"])
                .set_file_name(tr("Meu_projeto.pivision"))
                .save_file()
        });
        if let Some(path) = path {
            if let Err(err) = self.save_to(path, false) {
                if err.is::<SaveConflict>() {
                    self.offer_session_copy();
                } else {
                    self.error(tr(format!("Erro ao salvar: {err:#}")));
                }
            }
        }
    }

    fn save_to(&mut self, path: PathBuf, copy: bool) -> anyhow::Result<()> {
        let expected = if copy {
            None
        } else if let Some(revision) = self.project.session_revisions.get(&path) {
            Some(*revision)
        } else {
            // A new destination can already exist if the native file dialog
            // confirmed replacing it. Check again just before publication.
            disk_revision(&path)?
        };
        let mut workflow = self.workflow();
        let pages = self.session_pages(&path)?;
        if matches!(pages, std::borrow::Cow::Owned(_)) {
            // The persisted demo has a new source identity. Never transfer
            // approval from the scratch path to the saved file.
            workflow.approval = None;
        }
        let revision = save_session_revision(
            &path,
            &pages,
            &self.project.settings,
            Some(workflow),
            expected,
        )?;
        self.record_session(path, revision);
        self.set_notice(
            tr("Sessão salva. Os arquivos de origem permanecem nos caminhos originais."),
            NoticeKind::Success,
        );
        Ok(())
    }

    fn session_pages(
        &self,
        path: &std::path::Path,
    ) -> anyhow::Result<std::borrow::Cow<'_, [Page]>> {
        // Demo inputs normally live only until App::drop. Materialize one
        // immutable sibling per saved project, leaving other sources alone.
        let mut pages = std::borrow::Cow::Borrowed(self.project.pages.as_slice());
        for (id, p) in self.project.pages.iter().enumerate() {
            let input = p.source.path();
            if !self.shell.demo_temp_paths.contains(input)
                || !input
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("hmi-demo."))
            {
                continue;
            }
            let mut name = path.as_os_str().to_owned();
            name.push(".demo.jpg");
            let permanent = PathBuf::from(name);
            let bytes = include_bytes!("../assets/Demo_Separacao.jpg");
            let old = p.source.version()?;
            let confirmed = p.crop_confirmed();
            if !permanent.try_exists()? {
                crate::preferences::write_new(&permanent, bytes)?;
            }
            let source = Source::Image(permanent);
            let version = source.version()?;
            anyhow::ensure!(
                disk_revision(source.path())? == disk_revision(input)?
                    && source.version()? == version
                    && p.source.version()? == old,
                "A imagem de demonstração mudou. Salve uma cópia da sessão com outro nome."
            );
            let stored = &mut pages.to_mut()[id];
            stored.source = source;
            if confirmed {
                stored.confirm_crop();
            }
            if stored.analysis_source_version == Some(old) {
                stored.analysis_source_version = Some(version);
            }
            for cleanup in &mut stored.pixel_cleanups {
                if cleanup.source == p.source && cleanup.version == old {
                    cleanup.source = stored.source.clone();
                    cleanup.version = version;
                }
            }
        }
        Ok(pages)
    }

    fn offer_session_copy(&mut self) {
        let save = tr("Salvar cópia");
        let choice = rfd::MessageDialog::new()
            .set_title(tr("Conflito ao salvar a sessão"))
            .set_description(tr("O arquivo foi alterado, removido ou está sendo salvo em outra janela. Salve uma cópia com outro nome para preservar as duas versões."))
            .set_buttons(rfd::MessageButtons::OkCancelCustom(save.clone(), tr("Cancelar")))
            .show();
        if choice != rfd::MessageDialogResult::Ok
            && choice != rfd::MessageDialogResult::Custom(save)
        {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("Sessão PI Vision"), &["pivision"])
            .set_title(tr("Escolha um nome novo para a cópia da sessão."))
            .save_file()
        {
            if let Err(err) = self.save_to(path, true) {
                if err.is::<SaveConflict>() {
                    self.error(tr("Escolha um nome novo para a cópia da sessão."));
                } else {
                    self.error(tr(format!("Erro ao salvar: {err:#}")));
                }
            }
        }
    }

    fn replacement_decision(&self) -> ReplaceDecision {
        if !self.project.dirty {
            return ReplaceDecision::Discard;
        }
        let save = tr("Salvar");
        let discard = tr("Descartar alterações");
        let cancel = tr("Cancelar");
        match rfd::MessageDialog::new()
            .set_title(tr("Há alterações não salvas nesta sessão."))
            .set_description(tr("Deseja salvar o projeto atual antes de abrir outro?"))
            .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
                save.clone(),
                discard.clone(),
                cancel,
            ))
            .show()
        {
            rfd::MessageDialogResult::Custom(label) if label == save => ReplaceDecision::Save,
            rfd::MessageDialogResult::Custom(label) if label == discard => ReplaceDecision::Discard,
            rfd::MessageDialogResult::Yes => ReplaceDecision::Save,
            rfd::MessageDialogResult::No => ReplaceDecision::Discard,
            _ => ReplaceDecision::Cancel,
        }
    }
    pub(super) fn resolve_replacement(&mut self, decision: ReplaceDecision) -> bool {
        if decision == ReplaceDecision::Cancel {
            return false;
        }
        if decision == ReplaceDecision::Save && self.project.dirty {
            self.save();
            return !self.project.dirty;
        }
        true
    }
    pub(super) fn allow_project_replacement(&mut self) -> bool {
        let decision = self.replacement_decision();
        self.resolve_replacement(decision)
    }
    pub(super) fn open_session(
        &mut self,
        path: PathBuf,
        decision: ReplaceDecision,
    ) -> anyhow::Result<bool> {
        if !self.resolve_replacement(decision) {
            return Ok(false);
        }
        // Save can replace the very file being opened, including via an alias.
        // Read it only after the operator's decision has taken effect.
        let (session, revision) = load_session_revision(&path)?;
        self.snapshot();
        self.install_session(path, session, revision);
        Ok(true)
    }
    pub(super) fn new_project(&mut self) {
        if self.guard_review(app_review_workspace::Action::New) {
            return;
        }
        if self.allow_project_replacement() {
            self.snapshot();
            self.project.pages.clear();
            self.project.settings = Settings::default();
            self.project.session_path = None;
            self.reset_project_state();
            self.mark_saved();
        }
    }
    pub(super) fn open(&mut self) {
        if self.guard_review(app_review_workspace::Action::Open) {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("Sessão PI Vision"), &["pivision"])
            .pick_file()
        {
            let decision = self.replacement_decision();
            if let Err(error) = self.open_session(path, decision) {
                self.error(tr(format!("Erro ao abrir: {error:#}")));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_a_demo_keeps_its_pixels_after_drop_in_single_and_mixed_sessions() {
        for mixed in [false, true] {
            let ctx = egui::Context::default();
            let (mut app, _out, _work) = regression::app(&ctx);
            app.load_demo();
            let temp = app.shell.demo_temp_paths[0].clone();
            let mut page = Page::new(0, "demo".into(), Source::Image(temp.clone()));
            assert!(page.confirm_crop());
            page.analyzed = true;
            app.project.pages = vec![page];
            let other = regression::source("mixed-demo");
            if mixed {
                app.project
                    .pages
                    .push(Page::new(1, "external".into(), other.clone()));
            }
            let path =
                crate::preferences::unique_temp_path(&std::env::temp_dir().join("demo.pivision"));
            app.save_to(path.clone(), false).unwrap();
            app.save_to(path.clone(), false).unwrap();
            drop(app);
            assert!(!temp.exists());
            let (saved, _) = load_session_revision(&path).unwrap();
            assert_eq!(saved.pages.len(), if mixed { 2 } else { 1 });
            let restored = &saved.pages[0];
            assert_eq!(
                std::fs::read(restored.source.path()).unwrap().as_slice(),
                include_bytes!("../assets/Demo_Separacao.jpg")
            );
            assert!(restored.analyzed && restored.crop_confirmed());
            if mixed {
                assert_eq!(saved.pages[1].source, other);
            }
            for item in [restored.source.path(), &path, other.path()] {
                std::fs::remove_file(item).unwrap();
            }
        }
    }
    #[test]
    fn empty_history_does_not_prompt_to_discard_an_edit() {
        let (mut app, _out, _work) = regression::app(&egui::Context::default());
        app.review.workspace.adjustment = Some(app_review_workspace::Adjustment {
            baseline: app.project.settings.clone(),
            value: app.project.settings.clone(),
            rules_text: "changed".into(),
        });
        app.undo();
        app.redo();
        assert!(app.review_draft_dirty());
        assert!(app.review.workspace.pending.is_none());
    }

    #[test]
    fn session_conflict_preserves_pending_changes_and_saves_a_separate_copy() {
        let ctx = egui::Context::default();
        let (mut first, _out_a, _work_a) = regression::app(&ctx);
        let (mut second, _out_b, _work_b) = regression::app(&ctx);
        let path =
            crate::preferences::unique_temp_path(&std::env::temp_dir().join("concurrent.pivision"));
        let copy = crate::preferences::unique_temp_path(&path);
        let page = Page::new(0, "original".into(), Source::Image("missing.png".into()));
        crate::session::write_session_file(&path, &[page], &Settings::default()).unwrap();
        first.configure_start(None, Some(path.clone()));
        second
            .open_session(path.clone(), ReplaceDecision::Discard)
            .unwrap();
        first.project.pages[0].label = "first".into();
        second.project.pages[0].label = "second".into();
        second.project.dirty = true;
        first.save_to(path.clone(), false).unwrap();
        assert!(second
            .save_to(path.clone(), false)
            .unwrap_err()
            .is::<SaveConflict>());
        assert!(second.project.dirty);
        assert_eq!(second.project.pages[0].label, "second");
        assert_eq!(second.project.session_path.as_ref(), Some(&path));
        second.save_to(copy.clone(), true).unwrap();
        assert!(!second.project.dirty);
        assert_eq!(second.project.session_path.as_ref(), Some(&copy));
        assert_eq!(
            crate::session::load_validated_session(&path).unwrap().pages[0].label,
            "first"
        );
        assert_eq!(
            crate::session::load_validated_session(&copy).unwrap().pages[0].label,
            "second"
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(copy).unwrap();
    }

    #[test]
    fn project_change_retires_document_state_without_erasing_history_or_view_preferences() {
        let (mut app, _out, _work) = regression::app(&egui::Context::default());
        app.snapshot();
        app.views.synced = false;
        app.crop.in_pixels = false;
        app.history.text_edit_session = Some((0, 1));
        app.preview.inflight = true;
        app.preview.revision = 20;
        app.search.revision = 12;
        app.search.matches.push(0);
        app.cache.tag_rows = Some((0, 0, Arc::new(Vec::new())));
        app.export.cached_current = Some(([0; 32], true));
        let generation = app.worker.project_generation;

        app.reset_project_state();

        assert_ne!(generation, app.worker.project_generation);
        assert_eq!(app.search.revision, 13);
        assert!(app.search.matches.is_empty());
        assert_eq!(app.preview.revision, 21);
        assert!(!app.preview.inflight && app.preview.due.is_none());
        assert!(app.cache.tag_rows.is_none() && app.export.cached_current.is_none());
        assert!(app.history.text_edit_session.is_none());
        assert_eq!(app.history.undo.len(), 1);
        assert!(!app.views.synced && !app.crop.in_pixels);
    }

    #[test]
    fn undo_on_same_sources_releases_pending_search_and_rejects_its_late_reply() {
        let ctx = egui::Context::default();
        let (mut app, out, work) = regression::app(&ctx);
        let source = regression::source("undo-search");
        app.project
            .pages
            .push(Page::new(0, "screen".into(), source.clone()));
        app.snapshot();
        app.thumbnails.images.insert(0, None);
        app.thumbnails.visible.push(0);
        app.search.query = "sample".into();
        app.run_search();
        let (generation, Task::SearchText(_, query, revision)) = work.try_recv().unwrap() else {
            panic!("expected the original search");
        };
        assert!(app.search.busy);
        app.undo();
        assert!(app.thumbnails.visible.is_empty());
        assert!(matches!(app.thumbnails.images.get(&0), Some(None)));
        assert!(!app.search.busy);
        assert_eq!(app.search.query, query);
        app.run_search();
        assert!(app.search.busy);
        out.send((generation, Message::SearchResults(query, vec![0], revision)))
            .unwrap();
        app.receive(&ctx);
        assert!(app.search.busy && app.search.matches.is_empty());
        out.send((
            app.worker.project_generation,
            Message::SearchResults(app.search.query.clone(), vec![0], app.search.revision),
        ))
        .unwrap();
        app.receive(&ctx);
        assert!(!app.search.busy);
        assert_eq!(app.search.matches, [0]);
        std::fs::remove_file(source.path()).unwrap();
    }

    #[test]
    fn history_discards_transient_review_and_prioritizes_the_restored_focus() {
        let (mut app, _out, work) = regression::app(&egui::Context::default());
        let sources = [
            regression::source("history-left"),
            regression::source("history-right"),
        ];
        for (id, source) in sources.iter().enumerate() {
            let mut page = Page::new(id, format!("screen {id}"), source.clone());
            page.selected = true;
            assert!(page.confirm_crop());
            app.project.pages.push(page);
        }
        app.flow.step = 2;
        app.flow.reached = 2;
        app.snapshot();
        app.project.pages.remove(0);
        app.project.pages[0].id = 0;
        app.selection.focus = Some(0);
        app.flow.step = 0;
        app.review.workspace.pane = app_review_workspace::Pane::Adjustments;
        app.review.workspace.adjustment = Some(app_review_workspace::Adjustment {
            baseline: app.project.settings.clone(),
            value: app.project.settings.clone(),
            rules_text: app.project.settings.interactive_controls.join("\n"),
        });
        app.review.workspace.rule_preview = Some(("old".into(), Vec::new()));
        app.review.workspace.problem = Some((0, None, "old".into()));
        app.review.workspace.validation_job = Some(42);
        app.flow.validation_request = Some(42);
        app.flow.review_validation = Some(worker::ValidatedReview {
            pages: app.selected(),
            issues: vec![],
            configuration: export::review_configuration(&app.selected(), &app.project.settings),
        });
        app.review.elements.all = true;
        app.cache
            .source_exists
            .insert(sources[1].path().clone(), (false, Instant::now()));
        let revision = app.project.content_rev;
        app.undo();
        assert_eq!(app.flow.step, 2);
        assert_eq!(app.selection.focus, Some(1));
        assert_ne!(app.project.content_rev, revision);
        assert!(app.review.workspace.pane == app_review_workspace::Pane::Queue);
        assert!(
            app.review.workspace.adjustment.is_none()
                && app.review.workspace.rule_preview.is_none()
        );
        assert!(
            app.review.workspace.problem.is_none() && app.review.workspace.validation_job.is_none()
        );
        assert!(app.flow.review_validation.is_none() && app.flow.validation_request.is_none());
        assert!(!app.review.elements.all && app.cache.source_exists.is_empty());
        let first = work.try_iter().find_map(|(_, task)| match task {
            Task::PreparePage(job) => Some((job.page.id, job.focused)),
            _ => None,
        });
        assert_eq!(first, Some((1, true)));
        app.redo();
        assert_eq!(app.flow.step, 0);
        assert_eq!(app.selection.focus, Some(0));
        assert_eq!(app.preparation_label(0), tr("Aguardando preparação"));
        for source in sources {
            std::fs::remove_file(source.path()).unwrap();
        }
    }

    #[test]
    fn undo_to_initial_project_is_clean_and_empty_save_cannot_overwrite_a_file() {
        let (mut app, _out, _work) = regression::app(&egui::Context::default());
        app.snapshot();
        app.project.pages.push(Page::new(
            0,
            "screen".into(),
            Source::Image("unused.png".into()),
        ));
        app.undo();
        assert!(app.project.pages.is_empty() && !app.project.dirty);
        app.redo();
        assert!(!app.project.pages.is_empty() && app.project.dirty);
        app.undo();
        let target =
            crate::preferences::unique_temp_path(&std::env::temp_dir().join("empty-save.pivision"));
        std::fs::write(&target, b"previous").unwrap();
        app.project.session_path = Some(target.clone());
        app.save();
        assert_eq!(std::fs::read(&target).unwrap(), b"previous");
        std::fs::remove_file(target).unwrap();
    }
}
