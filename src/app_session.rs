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
    s.settings.keep_units = !s.settings.remove_units;
}

impl App {
    pub fn configure_start(&mut self, step: Option<usize>, session: Option<PathBuf>) {
        if let Some(path) = session {
            if let Ok(bytes) = std::fs::read(path) {
                if let Ok(mut s) = serde_json::from_slice::<Session>(&bytes) {
                    if session_is_valid(&s) {
                        normalize_loaded(&mut s);
                        self.pages = s.pages;
                        self.settings = s.settings;
                        self.range = range_text(&self.pages);
                        if !self.pages.is_empty() {
                            self.set_focus(0);
                        }
                    }
                }
            }
        }
        if let Some(step) = step {
            self.step = step.min(3);
        }
    }

    /// Clears every piece of per-project UI/worker state so nothing from a previous document
    /// (textures, search hits, selections, in-flight results) can leak into the next one.
    pub(super) fn reset_project_state(&mut self) {
        self.thumbs.clear();
        self.lru.clear();
        self.visible_thumbs.clear();
        let _ = self.tx.send(Task::Thumbnails(vec![], vec![]));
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
        self.rev += 1;
        self.preview_due = None;
        if let Some(rgb) = self.settings.background {
            self.hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
        }
        self.range = range_text(&self.pages);
        if self.count() == 0 {
            self.step = 0;
        }
    }

    pub(super) fn snapshot(&mut self) {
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
        } else {
            self.snapshot();
        }
    }

    pub(super) fn undo(&mut self) {
        if let Some(s) = self.history.pop_back() {
            self.pages = s.pages;
            self.settings = s.settings;
            self.session_path = s.session_path;
            self.reset_project_state();
            if !self.pages.is_empty() {
                self.set_focus(0);
            }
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
            let result = (|| -> anyhow::Result<()> {
                let bytes = serde_json::to_vec_pretty(&Session {
                    version: PIPELINE_VERSION,
                    pages: self.pages.clone(),
                    settings: self.settings.clone(),
                    session_path: None,
                })?;
                let temp = path.with_extension("pivision.tmp");
                std::fs::write(&temp, bytes)?;
                std::fs::rename(&temp, &path)?;
                Ok(())
            })();
            match result {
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
            let result = (|| -> anyhow::Result<Session> {
                if path.metadata()?.len() > 128 * 1024 * 1024 {
                    anyhow::bail!(tr("Sessão excede 128 MiB"));
                }
                let s: Session = serde_json::from_slice(&std::fs::read(&path)?)?;
                if !session_is_valid(&s) {
                    anyhow::bail!(tr("Sessão inválida/incompatível"));
                }
                Ok(s)
            })();
            match result {
                Ok(mut s) => {
                    self.snapshot();
                    normalize_loaded(&mut s);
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
