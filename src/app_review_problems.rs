//! One queue for regional, preparation and final-quality causes.
use super::*;
use app_review_workspace::{Action, ReturnPoint};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origin {
    Source,
    Preparation,
    Region,
    Quality,
    Validation,
}
#[derive(Clone)]
pub(super) struct Problem {
    pub page: usize,
    pub epoch: u64,
    pub source: Source,
    pub version: Option<SourceVersion>,
    pub crop: BoxN,
    pub origin: Origin,
    pub uid: Option<u64>,
    pub rect: Option<BoxN>,
    pub component: Option<[u8; 32]>,
    pub message: String,
}
pub(super) struct ProblemCache {
    pub at: Instant,
    pub key: Option<[u8; 32]>,
    pub settings: Settings,
    pub records: Vec<Problem>,
    pub ready: usize,
}
impl App {
    pub(super) fn review_problems(&mut self, batch: bool) -> Vec<Problem> {
        let key = self.workflow_key();
        if let Some(cache) = self.workspace.problem_cache.as_ref().filter(|c| {
            key.is_some()
                && c.key == key
                && c.settings == self.settings
                && c.at.elapsed() < Duration::from_secs(1)
        }) {
            return cache
                .records
                .iter()
                .filter(|p| batch || Some(p.page) == self.focus)
                .cloned()
                .collect();
        }
        let mut ready = 0;
        let mut problems = Vec::new();
        let ids: Vec<_> = self
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.selected)
            .map(|(i, _)| i)
            .collect();
        let validation_current = self.review_validation.as_ref().is_some_and(|v| {
            v.configuration == export::review_configuration(&self.selected(), &self.settings)
        });
        for id in ids {
            if self.preparation_ready(id) {
                ready += 1;
            }
            let path = self.pages[id].source.path().to_path_buf();
            let missing = !self.source_exists_cached(&path);
            let page = &self.pages[id];
            let mut add = |origin: Origin,
                           uid: Option<u64>,
                           message: String,
                           rect: Option<BoxN>,
                           component: Option<[u8; 32]>| {
                if !problems.iter().any(|p: &Problem| {
                    p.page == id
                        && p.uid == uid
                        && p.message == message
                        && p.rect == rect
                        && p.component == component
                }) {
                    problems.push(Problem {
                        page: id,
                        epoch: page.review_epoch,
                        source: page.source.clone(),
                        version: page.source.version().ok(),
                        crop: page.crop,
                        origin,
                        uid,
                        rect,
                        component,
                        message,
                    });
                }
            };
            if missing {
                add(
                    Origin::Source,
                    None,
                    tr("Arquivo de origem não encontrado. Confira o caminho desta tela."),
                    None,
                    None,
                );
            }
            if let Some(error) = self.preparation_failure(id) {
                add(Origin::Preparation, None, error, None, None);
            }
            let regional = worker::regional_issues(page, &self.settings);
            for issue in &regional {
                add(
                    Origin::Region,
                    issue.region.map(|i| page.regions[i].uid),
                    issue.message.clone(),
                    None,
                    None,
                );
            }
            if let Some(qa) = self.prepared_quality(id) {
                for issue in worker::quality_issues(page, qa) {
                    // This audit count describes the same pending recognitions.
                    if issue
                        .message
                        .starts_with("leituras numéricas sem confirmação")
                        && !regional.is_empty()
                    {
                        continue;
                    }
                    let locations: Vec<_> = qa
                        .pixel_findings
                        .iter()
                        .filter(|p| issue.region.is_none() && issue.message.starts_with(&p.reason))
                        .collect();
                    if !locations.is_empty() {
                        for (index, finding) in locations.iter().enumerate() {
                            add(
                                Origin::Quality,
                                None,
                                format!(
                                    "{}: {} · {} {}/{}",
                                    finding.reason,
                                    finding.pixels,
                                    tr("Ponto"),
                                    index + 1,
                                    locations.len()
                                ),
                                Some(finding.rect),
                                finding.component,
                            );
                        }
                        continue;
                    }
                    add(
                        Origin::Quality,
                        issue.region.map(|i| page.regions[i].uid),
                        issue.message,
                        None,
                        None,
                    );
                }
            }
            if validation_current {
                for issue in self
                    .review_validation
                    .as_ref()
                    .unwrap()
                    .issues
                    .iter()
                    .filter(|i| i.page_id == id)
                {
                    let uid = issue
                        .region
                        .and_then(|i| page.regions.get(i))
                        .filter(|r| r.rect.clipped_local(page.crop).is_some())
                        .map(|r| r.uid);
                    // The prepared pixel findings above already locate this
                    // aggregate quality cause; do not append a global duplicate.
                    if uid.is_none()
                        && self.prepared_quality(id).is_some_and(|q| {
                            q.pixel_findings
                                .iter()
                                .any(|p| issue.message.starts_with(&p.reason))
                        })
                    {
                        continue;
                    }
                    add(Origin::Validation, uid, issue.message.clone(), None, None);
                }
            }
        }
        problems.sort_by_key(|p| (p.origin.clone(), p.page, p.uid));
        self.workspace.problem_cache = Some(ProblemCache {
            at: Instant::now(),
            key,
            settings: self.settings.clone(),
            records: problems.clone(),
            ready,
        });
        problems
            .into_iter()
            .filter(|p| batch || Some(p.page) == self.focus)
            .collect()
    }
    pub(super) fn remember_review_context(&mut self) {
        if self.workspace.returning.is_some() {
            return;
        }
        let Some(id) = self.focus else {
            return;
        };
        let page = &self.pages[id];
        self.workspace.returning = Some(ReturnPoint {
            page: id,
            source: page.source.clone(),
            version: page.source.version().ok(),
            crop: page.crop,
            region: self
                .selected_region
                .and_then(|i| page.regions.get(i))
                .map(|r| r.uid),
            original: self.original_view.clone(),
            normalized: self.normalized_view.clone(),
            comparison: self.comparison_view.clone(),
            split: self.comparison_split,
            compare: self.review_comparison,
            scroll: self.workspace.list_scroll,
        });
    }
    pub(super) fn return_to_review_context(&mut self) {
        if self.guard_review(Action::Return) {
            return;
        }
        let Some(saved) = self.workspace.returning.take() else {
            return;
        };
        let valid = self.pages.get(saved.page).is_some_and(|p| {
            p.source == saved.source
                && p.crop == saved.crop
                && p.source.version().ok() == saved.version
        });
        if !valid {
            self.set_notice(
                tr("A origem ou o recorte mudou. O enquadramento anterior não foi reaplicado."),
                NoticeKind::Warning,
            );
            return;
        }
        self.set_focus(saved.page);
        if let Some(i) = saved.region.and_then(|uid| {
            self.pages[saved.page]
                .regions
                .iter()
                .position(|r| r.uid == uid)
        }) {
            self.focus_region(saved.page, i);
        } else {
            self.selected_region = None;
            self.highlighted_bbox = None;
            self.workspace.draft = None;
        }
        self.original_view = saved.original;
        self.normalized_view = saved.normalized;
        self.comparison_view = saved.comparison;
        self.review_comparison = saved.compare;
        self.comparison_split = saved.split;
        self.workspace.list_scroll = saved.scroll;
        self.workspace.restore_scroll = true;
        // Geometry arriving later must not recenter the restored views.
        self.elements.pending_focus = None;
    }
    pub(super) fn focus_problem(&mut self, problem: &Problem) {
        if !self.pages.get(problem.page).is_some_and(|p| {
            p.review_epoch == problem.epoch
                && p.source == problem.source
                && p.crop == problem.crop
                && p.source.version().ok() == problem.version
        }) {
            return;
        }
        self.workspace.collapsed = false;
        self.expanded = None;
        self.workspace.pixel_problem = None;
        if let Some(uid) = problem.uid {
            if let Some(i) = self.pages[problem.page]
                .regions
                .iter()
                .position(|r| r.uid == uid)
            {
                self.select_element(problem.page, i);
            }
        } else {
            if self.guard_review(Action::Problem(Box::new(problem.clone()))) {
                return;
            }
            self.set_focus(problem.page);
            self.workspace.draft = None;
            self.selected_region = None;
            self.elements.selected_uid = None;
            self.elements.pending_focus = None;
            self.elements.pending_bounds = None;
            self.highlighted_bbox = problem.rect;
            self.workspace.problem = Some((problem.page, problem.uid, problem.message.clone()));
            if let Some(rect) = problem.rect {
                if self.prepared_quality(problem.page).is_some_and(|q| {
                    q.pixel_findings.iter().any(|f| {
                        f.component.is_some()
                            && f.component == problem.component
                            && f.rect == rect
                            && problem.message.starts_with(&f.reason)
                    })
                }) {
                    self.workspace.pixel_problem = Some(problem.clone());
                }
                self.review_comparison = false;
                self.align_region_views(rect);
                if self.preview_geometry.is_none() {
                    self.elements.pending_bounds = Some((problem.page, rect));
                }
            } else {
                self.review_comparison = true;
                self.comparison_view.fit();
            }
        }
        if self.workspace.pending.is_none() {
            self.workspace.problem = Some((problem.page, problem.uid, problem.message.clone()));
            if problem.uid.is_some() {
                self.review_comparison = false;
            }
        }
        self.set_notice(tr(&problem.message), NoticeKind::Warning);
    }
    pub(super) fn review_problem_position(&self, rows: &[Problem]) -> Option<usize> {
        self.workspace
            .problem
            .as_ref()
            .and_then(|(page, uid, cause)| {
                rows.iter()
                    .position(|p| p.page == *page && p.uid == *uid && p.message == *cause)
            })
            .or_else(|| {
                rows.iter().position(|p| {
                    p.uid.is_some()
                        && Some(p.page) == self.focus
                        && p.uid
                            == self
                                .selected_region
                                .and_then(|i| self.focus.map(|id| self.pages[id].regions[i].uid))
                })
            })
    }
    pub(super) fn next_review_problem(&mut self, forward: bool) {
        let rows = self.review_problems(false);
        if rows.is_empty() {
            return;
        }
        let current = self.review_problem_position(&rows);
        let index = current.map_or(if forward { 0 } else { rows.len() - 1 }, |i| {
            if forward {
                (i + 1) % rows.len()
            } else {
                (i + rows.len() - 1) % rows.len()
            }
        });
        let problem = &rows[index];
        self.focus_problem(problem);
        if self.workspace.pending.is_none() {
            self.workspace.problem = Some((problem.page, problem.uid, problem.message.clone()));
        }
    }

    pub(super) fn remove_pixel_problem(&mut self) {
        self.resolve_pixel_problem(false);
    }
    pub(super) fn resolve_pixel_problem(&mut self, keep: bool) {
        let Some(problem) = self.workspace.pixel_problem.clone() else {
            return;
        };
        let Some(version) = problem.version else {
            return;
        };
        let Some(page) = self.pages.get(problem.page) else {
            return;
        };
        if page.review_epoch != problem.epoch
            || page.source != problem.source
            || page.crop != problem.crop
            || page.source.version().ok() != Some(version)
        {
            return;
        }
        let finding = self
            .prepared_quality(problem.page)
            .and_then(|qa| {
                qa.pixel_findings.iter().find(|f| {
                    f.component == problem.component
                        && Some(f.rect) == problem.rect
                        && problem.message.starts_with(&f.reason)
                })
            })
            .cloned();
        let Some(finding) = finding else {
            return;
        };
        if finding.component.is_none() {
            return;
        }
        let request = PixelCleanup {
            component: finding.component,
            keep,
            rect: finding.rect,
            reason: finding.reason,
            source: problem.source,
            version,
            crop: problem.crop,
        };
        if page.pixel_cleanups.contains(&request) || page.pixel_cleanups.len() >= 1000 {
            return;
        }
        self.snapshot();
        self.pages[problem.page].pixel_cleanups.push(request);
        self.workspace.pixel_problem = None;
        self.workspace.problem = None;
        self.review_committed(Some(problem.page));
        self.set_notice(
            tr(if keep {
                "Componente estático confirmado. Conferindo o resultado."
            } else {
                "Remoção solicitada. Conferindo o resultado e preservando unidades e contornos."
            }),
            NoticeKind::Info,
        );
    }
}
