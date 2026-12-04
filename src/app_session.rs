use super::*;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Session {
    pub(super) version: u32,
    pub(super) pages: Vec<Page>,
    pub(super) settings: Settings,
    /// Where this state was saved/opened from (never serialized); restored on undo so that
    /// Ctrl+S can never overwrite a different `.pivision` file.
    #[serde(skip)]
    pub(super) session_path: Option<PathBuf>,
}

/// Shared sanity checks for sessions loaded from disk (`--session` and "Abrir sessão").
fn session_is_valid(s: &Session) -> bool {
    (1..=PIPELINE_VERSION).contains(&s.version)
        && s.pages.len() <= 10000
        && s.pages.iter().all(|p| {
            p.crop.valid()
                && p.regions.len() <= 50000
                && p.angle.is_finite()
                && p.angle.abs() <= 5.
                && p.regions.iter().all(|r| r.rect.valid())
        })
}

/// Renumbers pages (`page.id` must always equal the index in `App::pages`) and migrates
/// legacy sessions.
fn normalize_loaded(s: &mut Session) {
    let mut had_legacy = false;
    for (i, p) in s.pages.iter_mut().enumerate() {
        p.id = i;
        if p.pipeline_version < PIPELINE_VERSION {
            had_legacy = true;
        }
        p.normalize_loaded_session();
    }
    if had_legacy {
        s.settings.remove_units = false;
    }
}

fn load_validated_session(path: &std::path::Path) -> anyhow::Result<Session> {
    if path.metadata()?.len() > 128 * 1024 * 1024 {
        anyhow::bail!(tr("Sessão excede 128 MiB"));
    }
    let mut s: Session = serde_json::from_slice(&std::fs::read(path)?)?;
    if !session_is_valid(&s) {
        anyhow::bail!(tr("Sessão inválida/incompatível"));
    }
    normalize_loaded(&mut s);
    Ok(s)
}

fn write_session_file(
    path: &std::path::Path,
    pages: &[Page],
    settings: &Settings,
) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec_pretty(&Session {
        version: PIPELINE_VERSION,
        pages: pages.to_vec(),
        settings: settings.clone(),
        session_path: None,
    })?;
    let temp = crate::preferences::unique_temp_path(path);
    if let Err(err) = std::fs::write(&temp, bytes) {
        let _ = std::fs::remove_file(&temp);
        return Err(err.into());
    }
    if let Err(err) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(err.into());
    }
    Ok(())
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
                    self.pages = s.pages;
                    self.settings = s.settings;
                    self.reset_project_state();
                    self.session_path = Some(path);
                    self.range = range_text(&self.pages);
                    self.dirty = false;
                    if !self.pages.is_empty() {
                        self.set_focus(0);
                    }
                    self.set_notice(tr("Sessão aberta."), NoticeKind::Success);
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
        self.thumbs.clear();
        self.lru.clear();
        self.visible_thumbs.clear();
        let _ = self.tx.send(Task::Thumbnails(vec![], vec![]));
        let _ = self.tx.send(Task::ReleaseDocuments);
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
        self.pixels = None;
        self.preview_qa = None;
        self.preview_filters.clear();
        self.preview_error.clear();
        self.selected_region = None;
        self.highlighted_bbox = None;
        self.drag = None;
        self.crop_drag = None;
        self.draw = None;
        self.eyedropper = false;
        self.report = None;
        self.range_error.clear();
        self.source_exists_cache.clear();
        self.rev += 1;
        self.preview_due = None;
        self.bump_content();
        if let Some(rgb) = self.settings.background {
            self.hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
        }
        self.range = range_text(&self.pages);
        if self.count() == 0 {
            self.step = 0;
        }
    }

    pub(super) fn snapshot(&mut self) {
        self.text_edit_session = None;
        self.history.push_back(Session {
            version: PIPELINE_VERSION,
            pages: self.pages.clone(),
            settings: self.settings.clone(),
            session_path: self.session_path.clone(),
        });
        if self.history.len() > 20 {
            self.history.pop_front();
        }
        self.dirty = true;
        self.bump_content();
    }

    pub(super) fn snapshot_settings_discrete(&mut self, before: &Settings) {
        self.text_edit_session = None;
        self.history.push_back(Session {
            version: PIPELINE_VERSION,
            pages: self.pages.clone(),
            settings: before.clone(),
            session_path: self.session_path.clone(),
        });
        if self.history.len() > 20 {
            self.history.pop_front();
        }
        self.dirty = true;
        self.bump_content();
    }

    /// Like [`Self::snapshot`] but collapses a continuous gesture (slider/DragValue drags that
    /// edit every frame) into a single undo step instead of flooding the 20-slot history.
    pub(super) fn snapshot_coalesced(&mut self) {
        let recent = self
            .snap_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(700));
        self.snap_at = Some(Instant::now());
        if recent {
            self.dirty = true;
            self.bump_content();
        } else {
            self.snapshot();
        }
    }

    pub(super) fn undo(&mut self) {
        if let Some(s) = self.history.pop_back() {
            let prev_focus = self
                .focus
                .and_then(|i| self.pages.get(i).map(|p| (i, p.source.clone())));
            let same_sources = s.pages.len() == self.pages.len()
                && s.pages
                    .iter()
                    .zip(&self.pages)
                    .all(|(a, b)| a.source == b.source);
            self.pages = s.pages;
            self.settings = s.settings;
            self.session_path = s.session_path;
            self.text_edit_session = None;
            if !same_sources {
                self.thumbs.clear();
                self.lru.clear();
                self.visible_thumbs.clear();
                let _ = self.tx.send(Task::Thumbnails(vec![], vec![]));
                let _ = self.tx.send(Task::ReleaseDocuments);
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
            self.pixels = None;
            self.preview_qa = None;
            self.preview_filters.clear();
            self.preview_error.clear();
            self.selected_region = None;
            self.highlighted_bbox = None;
            self.drag = None;
            self.crop_drag = None;
            self.draw = None;
            self.eyedropper = false;
            self.report = None;
            self.range_error.clear();
            self.range = range_text(&self.pages);
            if let Some(rgb) = self.settings.background {
                self.hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
            }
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
            self.set_notice(tr("Última alteração desfeita."), NoticeKind::Info);
        }
    }

    pub(super) fn save(&mut self) {
        let path = self.session_path.clone().or_else(|| {
            rfd::FileDialog::new()
                .add_filter(tr("Sessão PI Vision"), &["pivision"])
                .set_file_name("Meu_projeto.pivision")
                .save_file()
        });
        if let Some(path) = path {
            match write_session_file(&path, &self.pages, &self.settings) {
                Ok(()) => {
                    self.session_path = Some(path);
                    self.dirty = false;
                    self.set_notice(
                        tr("Sessão salva. Os arquivos de origem permanecem nos caminhos originais."),
                        NoticeKind::Success,
                    );
                }
                Err(e) => self.error(tr(format!("Erro ao salvar: {e:#}"))),
            }
        }
    }

    pub(super) fn open(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("Sessão PI Vision"), &["pivision"])
            .pick_file()
        {
            match load_validated_session(&path) {
                Ok(s) => {
                    self.snapshot();
                    self.pages = s.pages;
                    self.settings = s.settings;
                    self.reset_project_state();
                    if !self.pages.is_empty() {
                        self.set_focus(0);
                    }
                    self.session_path = Some(path);
                    self.step = 0;
                    self.dirty = false;
                    self.set_notice(tr("Sessão aberta."), NoticeKind::Success);
                }
                Err(e) => self.error(tr(format!("Erro ao abrir: {e:#}"))),
            }
        }
    }
}
