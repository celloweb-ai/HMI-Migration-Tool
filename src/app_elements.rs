//! Synchronized occurrence selection; a selection never edits image pixels.
use super::*;

#[derive(Default)]
pub(super) struct QueueIndex {
    pub uid: HashMap<u64, usize>,
    pub tag_for: Vec<Option<usize>>,
    pub visible: Vec<usize>,
}

#[derive(Default)]
pub(super) struct ElementReview {
    pub selected_uid: Option<u64>,
    pub(super) all: bool,
    pub keyboard: bool,
    pub(super) pending_focus: Option<u64>,
    pub(super) pending_bounds: Option<(usize, BoxN)>,
    anchors: Vec<u64>,
    stamp: Option<(u64, u64, Settings)>,
    states: Arc<Vec<ReviewChoice>>,
    pub index: Arc<QueueIndex>,
    cache: Option<(u64, usize, Arc<Vec<crate::review::Occurrence>>)>,
}
impl ElementReview {
    pub(super) fn for_next_page(&self) -> Self {
        Self {
            all: self.all,
            ..Self::default()
        }
    }
}

impl App {
    pub(super) fn element_states(&mut self) -> Arc<Vec<ReviewChoice>> {
        self.element_links();
        self.review.elements.states.clone()
    }
    fn element_links(&mut self) -> Arc<Vec<crate::review::Occurrence>> {
        let Some(page) = self
            .selection
            .focus
            .filter(|&index| index < self.project.pages.len())
        else {
            self.review.elements = Default::default();
            return Arc::new(Vec::new());
        };
        if self
            .review
            .elements
            .cache
            .as_ref()
            .is_none_or(|(rev, id, _)| {
                *rev != self.project.content_rev
                    || *id != page
                    || self
                        .review
                        .elements
                        .stamp
                        .as_ref()
                        .is_none_or(|(epoch, generation, _)| {
                            *epoch != self.project.pages[page].review_epoch
                                || *generation != self.worker.project_generation
                        })
            })
        {
            if self
                .review
                .elements
                .cache
                .as_ref()
                .is_some_and(|(_, id, _)| *id == page)
                && self.review.elements.stamp.as_ref().is_some_and(
                    |(epoch, generation, settings)| {
                        *epoch == self.project.pages[page].review_epoch
                            && *generation == self.worker.project_generation
                            && *settings == self.project.settings
                    },
                )
            {
                if let Some((rev, _, links)) = self.review.elements.cache.as_mut() {
                    *rev = self.project.content_rev;
                    return links.clone();
                }
            }
            self.review.elements.stamp = Some((
                self.project.pages[page].review_epoch,
                self.worker.project_generation,
                self.project.settings.clone(),
            ));
            let regions = &self.project.pages[page].regions;
            if !self.review.elements.anchors.is_empty()
                && self.review.selected_region.is_some_and(|i| {
                    regions
                        .get(i)
                        .is_none_or(|r| self.review.elements.anchors.get(i) != Some(&r.uid))
                })
            {
                self.review.selected_region = None;
                self.review.elements.selected_uid = None;
                self.review.highlighted_bbox = None;
            }
            self.review.elements.anchors = regions.iter().map(|r| r.uid).collect();
            let links = Arc::new(crate::review::occurrences(&self.project.pages[page]));
            let mut index = QueueIndex {
                tag_for: vec![None; regions.len()],
                ..Default::default()
            };
            let crop = self.project.pages[page].crop;
            for (i, r) in regions.iter().enumerate() {
                index.uid.insert(r.uid, i);
                if r.rect.clipped_local(crop).is_some() {
                    index.visible.push(i);
                }
            }
            for link in links.iter() {
                index.tag_for[link.value] = link.tag;
            }
            self.review.elements.index = Arc::new(index);
            self.review.elements.states = Arc::new(crate::review::choices(
                &self.project.pages[page],
                &self.project.settings,
            ));
            self.review.elements.cache = Some((self.project.content_rev, page, links));
        }
        self.review
            .elements
            .cache
            .as_ref()
            .map(|(_, _, links)| links.clone())
            .unwrap_or_default()
    }
    pub(super) fn select_element(&mut self, page: usize, index: usize) {
        self.focus_region(page, index);
        self.review.elements.keyboard = true;
    }
    #[cfg(test)]
    pub(super) fn next_element_issue(&mut self, forward: bool) {
        self.next_review_problem(forward);
    }
    #[cfg(test)]
    pub(super) fn elements_panel(&mut self, ui: &mut egui::Ui) {
        self.review_controls(ui);
    }
    pub(super) fn element_shortcuts(&mut self, ctx: &egui::Context) {
        if self.flow.step != 2
            || self.worker.busy && !self.validation_waiting()
            || !self.review.elements.keyboard
            || self.review.workspace.collapsed
            || self.review.workspace.pane != app_review_workspace::Pane::Queue
            || self.review.elements.all
            || egui::Popup::is_any_open(ctx)
            || self.shell.show_help
            || self.shell.show_about
            || self.shell.confirm_close
            || self.thumbnails.zoom.is_some()
            || self.feedback.show_errors
            || self.views.expanded.is_some()
            || self.review.workspace.pending.is_some()
        {
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        let target = if let Some(draft) = &self.review.workspace.draft {
            Some(draft.text_id())
        } else {
            self.review.workspace.queue_focus
        };
        if target.is_none() || focused != target {
            return;
        }
        let alt = egui::Modifiers::ALT;
        for (key, forward) in [(egui::Key::ArrowDown, true), (egui::Key::ArrowUp, false)] {
            if ctx.input_mut(|i| i.consume_key(alt, key)) {
                // egui queues directional focus before key dispatch, then applies
                // it at end_pass. Keep focus on the newly selected decision.
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                self.next_review_problem(forward);
                break;
            }
        }
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;
    fn fixture() -> App {
        let ctx = egui::Context::default();
        let (mut app, _, _) = super::super::regression::app(&ctx);
        let source =
            super::super::regression::source(&format!("element-panel-{}", new_region_id()));
        app.shell.demo_temp_paths.push(source.path().to_path_buf());
        for page in 0..2 {
            let mut p = Page::new(page, "batch".into(), source.clone());
            p.selected = true;
            for (i, (kind, text)) in [
                (Kind::Value, "42"),
                (Kind::Status, "ASUO"),
                (Kind::Alarm, "HH"),
                (Kind::Unit, "L"),
                (Kind::Interlock, "PSD"),
            ]
            .into_iter()
            .enumerate()
            {
                p.regions.push(Region {
                    uid: new_region_id(),
                    kind,
                    text: text.into(),
                    rect: BoxN {
                        x: 0.02 + i as f32 * 0.18,
                        y: 0.4,
                        w: 0.1,
                        h: 0.04,
                    },
                    manual: false,
                    remove: kind == Kind::Value,
                    numeric_only: kind == Kind::Value,
                    number_bbox: None,
                    confidence: Some(0.99),
                    independently_confirmed: true,
                    removal_requested: false,
                    review_choice: None,
                });
            }
            app.project.pages.push(p);
        }
        app.selection.focus = Some(0);
        app
    }
    fn pending_pages() -> App {
        let mut app = fixture();
        for page in &mut app.project.pages {
            page.regions[0].numeric_only = false;
            page.regions[0].independently_confirmed = false;
            page.regions[0].choose(ReviewChoice::Pending);
        }
        app.review.selected_region = Some(0);
        app.review.elements.selected_uid = Some(app.project.pages[0].regions[0].uid);
        app.review.elements.all = true;
        app
    }

    #[test]
    fn next_pending_stays_on_this_screen_without_editing_other_pages() {
        let mut app = pending_pages();
        let before = app.project.pages[0].regions.clone();
        let other = app.project.pages[1].regions.clone();
        app.element_states();
        app.preview.geometry = Some(crate::processing::ImageGeometry::new(
            (2400, 1800),
            (200, 300, 2000, 1000),
            0.,
            (3072, 1806),
        ));
        app.views.original.scale = Some(1.5);
        app.views.normalized.scale = Some(0.9);
        for forward in [true, true, false, true] {
            app.next_element_issue(forward);
            assert_eq!(
                app.selection.focus,
                Some(0),
                "Pending navigation is local even with another pending page"
            );
        }
        assert!(app.review.elements.all);
        assert_eq!(
            app.project.pages[0].regions, before,
            "Navigation edited this screen"
        );
        assert_eq!(
            app.project.pages[1].regions[0].review_choice,
            Some(ReviewChoice::Pending)
        );
        assert_eq!(app.project.pages[1].regions, other);
        assert_eq!(
            app.project.pages[1].regions[0].review_choice,
            Some(ReviewChoice::Pending)
        );
    }

    fn pending_panel_frame(
        ctx: &egui::Context,
        app: &mut App,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(420., 1400.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.elements_panel(ui));
            },
        )
        .shapes
    }

    fn pending_panel_click(ctx: &egui::Context, app: &mut App, position: Pos2) {
        for pressed in [true, false] {
            let _ = pending_panel_frame(
                ctx,
                app,
                super::super::regression::ux_pointer_events(position, pressed),
            );
        }
    }

    #[test]
    fn next_pending_panel_click_does_not_use_the_previous_pages_cleared_cache() {
        crate::localization::set_language(Language::Portuguese);
        let ctx = egui::Context::default();
        let mut app = pending_pages();
        let before = app.project.pages[0].regions.clone();
        let mut second = app.project.pages[1].regions[0].clone();
        second.uid = new_region_id();
        app.project.pages[1].regions.push(second);
        app.review.elements.all = false;
        app.set_focus(1);
        let mut shapes = Vec::new();
        for _ in 0..3 {
            shapes = pending_panel_frame(&ctx, &mut app, vec![]);
        }
        let next = super::super::regression::ux_text_centers(&shapes, "Próxima");
        assert_eq!(next.len(), 1);
        // Changing pages explicitly clears the previous cache. Local next
        // must use the newly focused page and stay there.
        pending_panel_click(&ctx, &mut app, next[0]);
        assert_eq!(app.selection.focus, Some(1));
        assert!(!app.review.elements.all);
        for _ in 0..3 {
            shapes = pending_panel_frame(&ctx, &mut app, vec![]);
        }
        assert!(super::super::regression::ux_text_centers(&shapes, "Manter").is_empty());
        assert!(super::super::regression::ux_text_centers(&shapes, "Retirar").is_empty());
        let correction = super::super::regression::ux_text_centers(&shapes, "Corrigir análise");
        assert_eq!(
            correction.len(),
            1,
            "One click must already expose the editor"
        );
        assert!(app.review.workspace.draft.is_some());
        assert!(app.review.highlighted_bbox.is_some());
        assert_eq!(app.project.pages[0].regions, before);
        assert_eq!(
            app.project.pages[1].regions[0].review_choice,
            Some(ReviewChoice::Pending)
        );
        assert_eq!(app.element_states()[0], ReviewChoice::Pending);
    }

    #[test]
    fn a_static_analysis_exception_stays_visible_without_enabling_removal_choices() {
        let mut app = fixture();
        app.project.pages[0].regions[0].kind = Kind::Label;
        app.project.pages[0].regions[0].text = "MSU".into();
        app.project.pages[0].regions[0].numeric_only = false;
        app.project.pages[0].regions[0].choose(ReviewChoice::Pending);
        let before = app.project.pages.clone();
        assert_eq!(app.element_states()[0], ReviewChoice::Pending);
        assert!(crate::review::Policy::new(&app.project.pages[0])
            .issue(0)
            .is_some());
        assert_eq!(app.project.pages[0].regions, before[0].regions);
        assert_eq!(app.project.pages[1].regions, before[1].regions);
    }

    #[test]
    fn simplified_pending_panel_fits_narrow_sidebar_in_both_languages() {
        for language in [Language::Portuguese, Language::English] {
            crate::localization::set_language(language);
            let ctx = egui::Context::default();
            let mut app = fixture();
            app.review.selected_region = Some(1);
            crate::localization::set_language(language);
            for width in [280., 340.] {
                let mut bounds = None;
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 1100.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            app.elements_panel(ui);
                            bounds = Some(ui.min_rect());
                        });
                    },
                );
                assert!(
                    bounds.unwrap().right() <= width + 1.,
                    "sidebar overflow: {language:?}, {width}, {bounds:?}"
                );
            }
        }
        crate::localization::set_language(Language::Portuguese);
    }
}
