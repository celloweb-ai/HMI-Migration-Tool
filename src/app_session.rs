use super::*;
use crate::session::{load_validated_session, write_session_with_workflow};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReplaceDecision {
    Save,
    Discard,
    Cancel,
}

impl App {
    pub fn configure_start(&mut self, step: Option<usize>, session: Option<PathBuf>) {
        if let Some(path) = session {
            if self.busy {
                self.cancel.store(true, Ordering::Relaxed);
                self.busy = false;
            }
            match load_validated_session(&path) {
                Ok(s) => {
                    let workflow = s.workflow;
                    self.pages = s.pages;
                    self.settings = s.settings;
                    self.reset_project_state();
                    self.session_path = Some(path);
                    self.range = range_text(&self.pages);
                    self.mark_saved();
                    if !self.pages.is_empty() {
                        self.set_focus(0);
                    }
                    self.set_notice(tr("Sessão aberta."), NoticeKind::Success);
                    self.restore_workflow(workflow);
                }
                Err(e) => {
                    self.error(tr(format!("Erro ao abrir: {e:#}")));
                }
            }
        }
        if let Some(step) = step {
            let target = step.min(3);
            if target == 0 {
                self.go(0);
            } else if !self.pages.is_empty() && self.count() > 0 {
                self.go(target);
            }
        }
    }

    /// Clears every piece of per-project UI/worker state so nothing from a previous document
    /// (textures, search hits, selections, in-flight results) can leak into the next one.
    pub(super) fn reset_project_state(&mut self) {
        self.workspace = Default::default();
        self.elements = Default::default();
        self.preparation = Default::default();
        self.project_generation = self.project_generation.wrapping_add(1);
        self.pending_import = None;
        self.validation_request = None;
        self.review_validation = None;
        self.workflow_reached = 0;
        self.step = 0;
        self.preview_inflight = false;
        self.undo_coalescing.reset();
        self.thumbs.clear();
        self.thumbnail_revisions.clear();
        self.lru.clear();
        self.visible_thumbs.clear();
        let _ = self.send_task(Task::Thumbnails(vec![], vec![]));
        let _ = self.send_task(Task::ReleaseDocuments);
        self.focus = None;
        self.thumb_zoom = None;
        self.thumb_zoom_tex = None;
        self.thumb_zoom_loading = None;
        self.pending_zoom = None;
        self.expanded = None;
        self.search_rev = self.search_rev.wrapping_add(1);
        self.search_matches.clear();
        self.search_last_query.clear();
        self.search_pos = 0;
        self.search_busy = false;
        self.scroll_to_page = None;
        self.original = None;
        self.comparison_original = None;
        self.cleaned = None;
        self.preview_geometry = None;
        self.pixels = None;
        self.preview_qa = None;
        self.preview_filters.clear();
        self.preview_error.clear();
        self.selected_region = None;
        self.highlighted_bbox = None;
        self.drag = None;
        self.crop_drag = None;

        self.report = None;
        self.range_error.clear();
        self.source_exists_cache.clear();
        self.rev += 1;
        self.preview_due = None;
        self.bump_content();
        self.range = range_text(&self.pages);
        if self.count() == 0 {
            self.step = 0;
        }
    }

    // Only persisted project data participates, not selection, viewport,
    // preparation tickets, or the transient review epoch touched by undo.
    fn project_digest(&self) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        serde_json::to_writer(
            &mut digest,
            &(&self.session_path, &self.pages, &self.settings),
        )
        .ok()?;
        Some(digest.finalize().into())
    }
    pub(super) fn mark_saved(&mut self) {
        self.saved_content = self.project_digest();
        self.dirty = false;
        self.undo_coalescing.reset();
    }

    pub(super) fn snapshot(&mut self) {
        self.undo_coalescing.reset();
        self.push_snapshot(self.settings.clone());
    }

    pub(super) fn snapshot_settings_discrete(&mut self, before: &Settings) {
        self.undo_coalescing.reset();
        self.push_snapshot(before.clone());
    }

    pub(super) fn push_snapshot(&mut self, settings: Settings) {
        self.redo_history = crate::history::History::default();
        self.text_edit_session = None;
        self.history.push_back(Session {
            version: PIPELINE_VERSION,
            pages: self.pages.clone(),
            settings,
            workflow: Some(self.workflow()),
            session_path: self.session_path.clone(),
        });
        self.dirty = true;
        self.bump_content();
    }

    /// Like [`Self::snapshot`] but collapses a continuous gesture (slider/DragValue drags that
    /// edit every frame) into a single undo step instead of flooding the 20-slot history.
    pub(super) fn snapshot_coalesced(&mut self, control: u64) {
        if !self.undo_coalescing.should_snapshot(control) {
            self.dirty = true;
            self.bump_content();
        } else {
            self.push_snapshot(self.settings.clone());
        }
    }

    fn current_history_state(&self) -> Session {
        Session {
            version: PIPELINE_VERSION,
            pages: self.pages.clone(),
            settings: self.settings.clone(),
            workflow: Some(self.workflow()),
            session_path: self.session_path.clone(),
        }
    }
    pub(super) fn undo(&mut self) {
        if self.guard_review(app_review_workspace::Action::Undo) {
            return;
        }
        self.workspace.draft = None;
        if let Some(session) = self.history.pop_back() {
            self.redo_history.push_back(self.current_history_state());
            self.restore_history(session);
            self.set_notice(tr("Última alteração desfeita."), NoticeKind::Info);
        }
    }
    pub(super) fn redo(&mut self) {
        if self.guard_review(app_review_workspace::Action::Redo) {
            return;
        }
        self.workspace.draft = None;
        if let Some(session) = self.redo_history.pop_back() {
            self.history.push_back(self.current_history_state());
            self.restore_history(session);
            self.set_notice(tr("Última alteração refeita."), NoticeKind::Info);
        }
    }
    fn restore_history(&mut self, s: Session) {
        self.interrupt_preparation();
        self.undo_coalescing.reset();
        let prev_focus = self
            .focus
            .and_then(|i| self.pages.get(i).map(|p| (i, p.source.clone())));
        let same_sources = s.pages.len() == self.pages.len()
            && s.pages
                .iter()
                .zip(&self.pages)
                .all(|(a, b)| a.source == b.source);
        self.project_generation = self.project_generation.wrapping_add(1);
        self.pending_import = None;
        self.preview_inflight = false;
        self.pages = s.pages;
        self.settings = s.settings;
        self.session_path = s.session_path;
        self.restore_workflow(s.workflow);
        self.text_edit_session = None;
        if !same_sources {
            self.thumbs.clear();
            self.thumbnail_revisions.clear();
            self.lru.clear();
            self.visible_thumbs.clear();
            let _ = self.send_task(Task::Thumbnails(vec![], vec![]));
            let _ = self.send_task(Task::ReleaseDocuments);
            self.thumb_zoom = None;
            self.thumb_zoom_tex = None;
            self.thumb_zoom_loading = None;
            self.pending_zoom = None;
            self.search_rev = self.search_rev.wrapping_add(1);
            self.search_matches.clear();
            self.search_last_query.clear();
            self.search_pos = 0;
            self.search_busy = false;
            self.scroll_to_page = None;
        }
        self.expanded = None;
        self.original = None;
        self.comparison_original = None;
        self.cleaned = None;
        self.preview_geometry = None;
        self.pixels = None;
        self.preview_qa = None;
        self.preview_filters.clear();
        self.preview_error.clear();
        self.selected_region = None;
        self.highlighted_bbox = None;
        self.drag = None;
        self.crop_drag = None;

        self.range_error.clear();
        self.range = range_text(&self.pages);
        self.focus = None;
        if !self.pages.is_empty() {
            let target_focus = prev_focus
                .and_then(|(old_idx, old_src)| {
                    self.pages
                        .get(old_idx)
                        .filter(|p| p.source == old_src)
                        .map(|_| old_idx)
                        .or_else(|| self.pages.iter().position(|p| p.source == old_src))
                        .or_else(|| Some(old_idx.min(self.pages.len() - 1)))
                })
                .unwrap_or(0);
            self.set_focus(target_focus);
        }
        if self.count() == 0 {
            self.step = 0;
        }
        self.bump_content();
        self.invalidate();
        self.dirty = self.saved_content.is_none() || self.project_digest() != self.saved_content;
    }

    pub(super) fn save(&mut self) {
        if self.guard_review(app_review_workspace::Action::Save) {
            return;
        }
        let path = self.session_path.clone().or_else(|| {
            rfd::FileDialog::new()
                .add_filter(tr("Sessão PI Vision"), &["pivision"])
                .set_file_name("Meu_projeto.pivision")
                .save_file()
        });
        if let Some(path) = path {
            match write_session_with_workflow(
                &path,
                &self.pages,
                &self.settings,
                Some(self.workflow()),
            ) {
                Ok(()) => {
                    self.session_path = Some(path);
                    self.mark_saved();
                    self.set_notice(
                        tr("Sessão salva. Os arquivos de origem permanecem nos caminhos originais."),
                        NoticeKind::Success,
                    );
                }
                Err(e) => self.error(tr(format!("Erro ao salvar: {e:#}"))),
            }
        }
    }

    fn replacement_decision(&self) -> ReplaceDecision {
        if !self.dirty {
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
        if decision == ReplaceDecision::Save && self.dirty {
            self.save();
            return !self.dirty;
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
        let session = load_validated_session(&path)?;
        self.snapshot();
        let workflow = session.workflow;
        self.pages = session.pages;
        self.settings = session.settings;
        self.reset_project_state();
        if !self.pages.is_empty() {
            self.set_focus(0);
        }
        self.session_path = Some(path);
        self.mark_saved();
        self.set_notice(tr("Sessão aberta."), NoticeKind::Success);
        self.restore_workflow(workflow);
        Ok(true)
    }
    pub(super) fn new_project(&mut self) {
        if self.guard_review(app_review_workspace::Action::New) {
            return;
        }
        if self.allow_project_replacement() {
            self.snapshot();
            self.pages.clear();
            self.settings = Settings::default();
            self.session_path = None;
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
