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
    pub message: String,
}
pub(super) struct ProblemCache {
    pub at: Instant,
    pub revision: u64,
    pub settings: Settings,
    pub records: Vec<Problem>,
    pub ready: usize,
}
impl App {
    pub(super) fn review_problems(&mut self, batch: bool) -> Vec<Problem> {
        if let Some(cache) = self.workspace.problem_cache.as_ref().filter(|c| {
            c.revision == self.content_rev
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
            let mut add = |origin: Origin, uid: Option<u64>, message: String| {
                if !problems
                    .iter()
                    .any(|p: &Problem| p.page == id && p.uid == uid && p.message == message)
                {
                    problems.push(Problem {
                        page: id,
                        epoch: page.review_epoch,
                        source: page.source.clone(),
                        version: page.source.version().ok(),
                        crop: page.crop,
                        origin,
                        uid,
                        message,
                    });
                }
            };
            if missing {
                add(
                    Origin::Source,
                    None,
                    tr("Arquivo de origem não encontrado. Confira o caminho desta tela."),
                );
            }
            if let Some(error) = self.preparation_failure(id) {
                add(Origin::Preparation, None, error);
            }
            let regional = worker::regional_issues(page, &self.settings);
            for issue in &regional {
                add(
                    Origin::Region,
                    issue.region.map(|i| page.regions[i].uid),
                    issue.message.clone(),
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
                    add(
                        Origin::Quality,
                        issue.region.map(|i| page.regions[i].uid),
                        issue.message,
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
                    add(Origin::Validation, uid, issue.message.clone());
                }
            }
        }
        problems.sort_by_key(|p| (p.origin.clone(), p.page, p.uid));
        self.workspace.problem_cache = Some(ProblemCache {
            at: Instant::now(),
            revision: self.content_rev,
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
        self.elements.continue_batch = false;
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
        if let Some(uid) = problem.uid {
            if let Some(i) = self.pages[problem.page]
                .regions
                .iter()
                .position(|r| r.uid == uid)
            {
                self.select_element(problem.page, i, false);
            }
        } else {
            if self.guard_review(Action::Problem(Box::new(problem.clone()))) {
                return;
            }
            self.set_focus(problem.page);
            self.workspace.draft = None;
            self.selected_region = None;
            self.elements.selected.clear();
            self.elements.pending_focus = None;
            self.highlighted_bbox = None;
            self.workspace.problem = Some((problem.page, problem.uid, problem.message.clone()));
            self.review_comparison = true;
            self.comparison_view.fit();
        }
        if self.workspace.pending.is_none() {
            self.workspace.problem = Some((problem.page, problem.uid, problem.message.clone()));
        }
        self.set_notice(tr(&problem.message), NoticeKind::Warning);
    }
    pub(super) fn next_review_problem(&mut self, forward: bool) {
        let rows = self.review_problems(self.elements.continue_batch);
        if rows.is_empty() {
            return;
        }
        let current = self
            .workspace
            .problem
            .as_ref()
            .and_then(|(page, uid, cause)| {
                rows.iter()
                    .position(|p| p.page == *page && p.uid == *uid && p.message == *cause)
            })
            .or_else(|| {
                rows.iter().position(|p| {
                    Some(p.page) == self.focus
                        && p.uid
                            == self
                                .selected_region
                                .and_then(|i| self.focus.map(|id| self.pages[id].regions[i].uid))
                })
            });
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
}
