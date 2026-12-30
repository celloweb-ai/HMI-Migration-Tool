//! One queue for regional, preparation and final-quality causes.
use super::*;
use app_review_workspace::{Action, ReturnPoint};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origin {
    Source,
    Preparation,
    UnsafeRemoval,
    Region,
    MissingValue { index: usize, uid: u64 },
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
/// Keep all causes in the audit cache, but present each editable region once.
/// A bounding box alone cannot authorize a pixel decision.
#[derive(Default)]
pub(super) struct LocalReview {
    pub decisions: Vec<Problem>,
    pub notices: Vec<Problem>,
}
impl LocalReview {
    fn collect(rows: Vec<Problem>) -> Self {
        let mut local = Self::default();
        let mut seen = std::collections::HashMap::<(usize, u64), usize>::new();
        for row in rows {
            if let Some(uid) = row.uid {
                if let Some(&index) = seen.get(&(row.page, uid)) {
                    let prior = &mut local.decisions[index];
                    prior.message.push('\n');
                    prior.message.push_str(&row.message);
                    continue;
                }
                seen.insert((row.page, uid), local.decisions.len());
            } else if row.rect.is_none()
                || !matches!(row.origin, Origin::MissingValue { .. })
                    && !(row.origin == Origin::Quality && row.component.is_some())
            {
                local.notices.push(row);
                continue;
            }
            local.decisions.push(row);
        }
        local
    }
}
pub(super) struct ProblemCache {
    pub at: Instant,
    pub key: Option<[u8; 32]>,
    pub settings: Settings,
    pub records: Vec<Problem>,
    pub ready: usize,
}
impl App {
    pub(super) fn local_review(&mut self) -> LocalReview {
        LocalReview::collect(self.review_problems(false))
    }
    pub(super) fn review_problems(&mut self, batch: bool) -> Vec<Problem> {
        let key = self.workflow_key();
        if let Some(cache) = self.review.workspace.problem_cache.as_ref().filter(|c| {
            (key.is_some() || self.checked_during_paint(c.at))
                && c.key == key
                && c.settings == self.project.settings
                && c.at.elapsed() < Duration::from_secs(1)
        }) {
            return cache
                .records
                .iter()
                .filter(|p| batch || Some(p.page) == self.selection.focus)
                .cloned()
                .collect();
        }
        let mut ready = 0;
        let mut problems = Vec::new();
        let ids: Vec<_> = self
            .project
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.selected)
            .map(|(i, _)| i)
            .collect();
        let validation_current = self.flow.review_validation.as_ref().is_some_and(|v| {
            v.configuration
                == export::review_configuration(&self.selected(), &self.project.settings)
        });
        for id in ids {
            if self.preparation_ready(id) {
                ready += 1;
            }
            let path = self.project.pages[id].source.path().to_path_buf();
            let missing = !self.source_exists_cached(&path);
            let page = &self.project.pages[id];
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
                    "Arquivo de origem não encontrado. Confira o caminho desta tela.".into(),
                    None,
                    None,
                );
            }
            if let Some(error) = self.preparation_failure(id) {
                add(Origin::Preparation, None, error, None, None);
            }
            let regional = worker::regional_issues(page, &self.project.settings);
            // An unresolved link with no surviving value has no region to
            // open. Keep those rows distinct, including coincident boxes.
            let mut missing_values = Vec::new();
            if regional.iter().any(|issue| issue.region.is_none()) {
                let present: std::collections::HashSet<_> = page
                    .regions
                    .iter()
                    .filter(|r| r.kind == Kind::Value)
                    .map(|r| r.uid)
                    .collect();
                for (index, link) in page.readout_links.iter().enumerate() {
                    if let Some(uid) = link.value_uid.filter(|v| !present.contains(v)) {
                        missing_values.push((index, uid, link.value));
                    }
                }
            }
            let mut missing_values = missing_values.into_iter();
            for issue in &regional {
                if issue.region.is_none() {
                    if let Some((index, uid, rect)) = missing_values.next() {
                        add(
                            Origin::MissingValue { index, uid },
                            None,
                            format!("Vínculo {} sem leitura de origem", index + 1),
                            Some(rect),
                            None,
                        );
                        continue;
                    }
                }
                add(
                    if issue.message == crate::review::UNPROVEN_REMOVAL {
                        Origin::UnsafeRemoval
                    } else {
                        Origin::Region
                    },
                    issue.region.map(|i| page.regions[i].uid),
                    issue.message.clone(),
                    None,
                    None,
                );
            }
            if let Some(qa) = self.prepared_quality(id) {
                for issue in worker::distinct_quality_issues(page, qa, &regional) {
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
                                    "{}: {} · Ponto {}/{}",
                                    finding.reason,
                                    finding.pixels,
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
                    .flow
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
                    if issue.region.is_none() && regional.contains(issue) {
                        continue;
                    }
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
        self.review.workspace.problem_cache = Some(ProblemCache {
            at: Instant::now(),
            key,
            settings: self.project.settings.clone(),
            records: problems.clone(),
            ready,
        });
        problems
            .into_iter()
            .filter(|p| batch || Some(p.page) == self.selection.focus)
            .collect()
    }
    pub(super) fn remember_review_context(&mut self) {
        if self.review.workspace.returning.is_some() {
            return;
        }
        let Some(id) = self.selection.focus else {
            return;
        };
        let page = &self.project.pages[id];
        self.review.workspace.returning = Some(ReturnPoint {
            page: id,
            source: page.source.clone(),
            version: page.source.version().ok(),
            crop: page.crop,
            region: self
                .review
                .selected_region
                .and_then(|i| page.regions.get(i))
                .map(|r| r.uid),
            original: self.views.original.clone(),
            normalized: self.views.normalized.clone(),
            comparison: self.views.comparison_view.clone(),
            split: self.views.split,
            compare: self.views.comparison,
            scroll: self.review.workspace.list_scroll,
        });
    }
    pub(super) fn return_to_review_context(&mut self) {
        if self.guard_review(Action::Return) {
            return;
        }
        let Some(saved) = self.review.workspace.returning.take() else {
            return;
        };
        let valid = self.project.pages.get(saved.page).is_some_and(|p| {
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
            self.project.pages[saved.page]
                .regions
                .iter()
                .position(|r| r.uid == uid)
        }) {
            self.focus_region(saved.page, i);
        } else {
            self.review.selected_region = None;
            self.review.highlighted_bbox = None;
            self.review.workspace.draft = None;
        }
        self.views.original = saved.original;
        self.views.normalized = saved.normalized;
        self.views.comparison_view = saved.comparison;
        self.views.comparison = saved.compare;
        self.views.split = saved.split;
        self.review.workspace.list_scroll = saved.scroll;
        self.review.workspace.restore_scroll = true;
        // Geometry arriving later must not recenter the restored views.
        self.review.elements.pending_focus = None;
    }
    pub(super) fn focus_problem(&mut self, problem: &Problem) {
        if !self.project.pages.get(problem.page).is_some_and(|p| {
            p.review_epoch == problem.epoch
                && p.source == problem.source
                && p.crop == problem.crop
                && p.source.version().ok() == problem.version
        }) {
            return;
        }
        self.review.workspace.collapsed = false;
        self.views.expanded = None;
        if let Some(uid) = problem.uid {
            if let Some(i) = self.project.pages[problem.page]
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
            self.review.workspace.pixel_problem = None;
            self.set_focus(problem.page);
            self.review.workspace.draft = None;
            self.review.selected_region = None;
            self.review.elements.selected_uid = None;
            self.review.elements.pending_focus = None;
            self.review.elements.pending_bounds = None;
            self.review.highlighted_bbox = problem.rect;
            self.review.workspace.problem =
                Some((problem.page, problem.uid, problem.message.clone()));
            if let Some(rect) = problem.rect {
                if self.prepared_quality(problem.page).is_some_and(|q| {
                    q.pixel_findings.iter().any(|f| {
                        f.component.is_some()
                            && f.component == problem.component
                            && f.rect == rect
                            && problem.message.starts_with(&f.reason)
                    })
                }) {
                    self.review.workspace.pixel_problem = Some(problem.clone());
                }
                self.views.comparison = false;
                self.align_region_views(rect);
                if self.preview.geometry.is_none() {
                    self.review.elements.pending_bounds = Some((problem.page, rect));
                }
            } else {
                self.views.comparison = true;
                self.views.comparison_view.fit();
            }
        }
        if self.review.workspace.pending.is_none() {
            self.review.workspace.problem =
                Some((problem.page, problem.uid, problem.message.clone()));
            if problem.uid.is_some() {
                self.review.workspace.pixel_problem = None;
                self.views.comparison = false;
            }
        }
        self.set_notice(tr(&problem.message), NoticeKind::Warning);
    }
    pub(super) fn review_problem_position(&self, rows: &[Problem]) -> Option<usize> {
        let page = self.selection.focus?;
        let selected = self
            .review
            .workspace
            .draft
            .as_ref()
            .filter(|d| d.page == page)
            .map(|d| d.base.uid)
            .or_else(|| {
                self.project
                    .pages
                    .get(page)?
                    .regions
                    .get(self.review.selected_region?)
                    .map(|r| r.uid)
            });
        if let Some(uid) = selected {
            return rows
                .iter()
                .position(|p| p.page == page && p.uid == Some(uid));
        }
        let (id, uid, cause) = self.review.workspace.problem.as_ref()?;
        rows.iter().position(|p| {
            *id == page
                && p.page == page
                && uid.is_none()
                && p.uid.is_none()
                && p.message == *cause
                && p.rect == self.review.highlighted_bbox
        })
    }
    pub(super) fn next_review_problem(&mut self, forward: bool) {
        if self.review.elements.all
            || self.review.workspace.pane != app_review_workspace::Pane::Queue
        {
            return;
        }
        let rows = self.local_review().decisions;
        let current = self.review_problem_position(&rows);
        let index = if forward {
            Some(current.map_or(0, |i| i + 1))
        } else {
            current.and_then(|i| i.checked_sub(1))
        };
        if let Some(problem) = index.and_then(|i| rows.get(i)) {
            self.focus_problem(problem);
        }
    }

    pub(super) fn can_discard_missing_link(&self, problem: &Problem) -> bool {
        let Origin::MissingValue { index, uid } = problem.origin else {
            return false;
        };
        if self.selection.focus != Some(problem.page)
            || self.worker.busy
            || self.review.workspace.draft.is_some()
            || !self
                .review
                .workspace
                .problem
                .as_ref()
                .is_some_and(|(page, region, cause)| {
                    *page == problem.page && region.is_none() && cause == &problem.message
                })
        {
            return false;
        }
        self.project.pages.get(problem.page).is_some_and(|page| {
            page.selected
                && page.review_epoch == problem.epoch
                && page.source == problem.source
                && page.crop == problem.crop
                && problem.version.is_some()
                && page.source.version().ok() == problem.version
                && !page.needs_ocr()
                && page.readout_links.get(index).is_some_and(|link| {
                    link.value_uid == Some(uid) && Some(link.value) == problem.rect
                })
                && !page
                    .regions
                    .iter()
                    .any(|r| r.kind == Kind::Value && r.uid == uid)
        })
    }
    pub(super) fn discard_missing_link(&mut self, problem: &Problem) {
        let Origin::MissingValue { index, .. } = problem.origin else {
            return;
        };
        if !self.can_discard_missing_link(problem) {
            return;
        }
        self.snapshot();
        self.project.pages[problem.page].readout_links.remove(index);
        self.review.workspace.problem = None;
        self.review.highlighted_bbox = None;
        self.review.elements.pending_bounds = None;
        self.review_committed(Some(problem.page));
        self.set_notice(
            tr("Vínculo descartado. Use Ctrl+Z para desfazer."),
            NoticeKind::Info,
        );
    }
    pub(super) fn remove_pixel_problem(&mut self) {
        self.resolve_pixel_problem(false);
    }
    pub(super) fn resolve_pixel_problem(&mut self, keep: bool) {
        let Some(problem) = self.review.workspace.pixel_problem.clone() else {
            return;
        };
        let Some(version) = problem.version else {
            return;
        };
        let Some(page) = self.project.pages.get(problem.page) else {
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
        self.project.pages[problem.page]
            .pixel_cleanups
            .push(request);
        self.review.workspace.pixel_problem = None;
        self.review.workspace.problem = None;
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
