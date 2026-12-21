//! Synchronized occurrence selection; a selection never edits image pixels.
use super::*;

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
        self.elements.states.clone()
    }
    fn element_links(&mut self) -> Arc<Vec<crate::review::Occurrence>> {
        let Some(page) = self.focus else {
            return Arc::new(Vec::new());
        };
        if self.elements.cache.as_ref().is_none_or(|(rev, id, _)| {
            *rev != self.content_rev
                || *id != page
                || self
                    .elements
                    .stamp
                    .as_ref()
                    .is_none_or(|(epoch, generation, _)| {
                        *epoch != self.pages[page].review_epoch
                            || *generation != self.project_generation
                    })
        }) {
            if self
                .elements
                .cache
                .as_ref()
                .is_some_and(|(_, id, _)| *id == page)
                && self
                    .elements
                    .stamp
                    .as_ref()
                    .is_some_and(|(epoch, generation, settings)| {
                        *epoch == self.pages[page].review_epoch
                            && *generation == self.project_generation
                            && *settings == self.settings
                    })
            {
                self.elements.cache.as_mut().unwrap().0 = self.content_rev;
                return self.elements.cache.as_ref().unwrap().2.clone();
            }
            self.elements.stamp = Some((
                self.pages[page].review_epoch,
                self.project_generation,
                self.settings.clone(),
            ));
            let regions = &self.pages[page].regions;
            if !self.elements.anchors.is_empty()
                && self.selected_region.is_some_and(|i| {
                    regions
                        .get(i)
                        .is_none_or(|r| self.elements.anchors.get(i) != Some(&r.uid))
                })
            {
                self.selected_region = None;
                self.elements.selected_uid = None;
                self.highlighted_bbox = None;
            }
            self.elements.anchors = regions.iter().map(|r| r.uid).collect();
            let links = Arc::new(crate::review::occurrences(&self.pages[page]));
            self.elements.states =
                Arc::new(crate::review::choices(&self.pages[page], &self.settings));
            self.elements.cache = Some((self.content_rev, page, links));
        }
        self.elements.cache.as_ref().unwrap().2.clone()
    }
    pub(super) fn select_element(&mut self, page: usize, index: usize) {
        self.focus_region(page, index);
        self.elements.keyboard = true;
        self.scroll_to_region_editor = false;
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
        if self.step != 2
            || self.busy && !self.validation_waiting()
            || !self.elements.keyboard
            || self
                .workspace
                .queue_focus
                .is_none_or(|id| ctx.memory(|m| m.focused() != Some(id)))
            || self.show_help
            || self.show_about
            || self.confirm_close
            || self.thumb_zoom.is_some()
            || self.show_errors
            || self.expanded.is_some()
            || self.workspace.pending.is_some()
        {
            return;
        }
        let alt = egui::Modifiers::ALT;
        if ctx.input_mut(|i| i.consume_key(alt, egui::Key::ArrowDown)) {
            self.next_review_problem(true);
        }
        if ctx.input_mut(|i| i.consume_key(alt, egui::Key::ArrowUp)) {
            self.next_review_problem(false);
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
        app.demo_temp_paths.push(source.path().to_path_buf());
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
            app.pages.push(p);
        }
        app.focus = Some(0);
        app
    }
    fn pending_pages() -> App {
        let mut app = fixture();
        for page in &mut app.pages {
            page.regions[0].numeric_only = false;
            page.regions[0].independently_confirmed = false;
            page.regions[0].choose(ReviewChoice::Pending);
        }
        app.selected_region = Some(0);
        app.elements.selected_uid = Some(app.pages[0].regions[0].uid);
        app.elements.all = true;
        app
    }

    #[test]
    fn next_pending_stays_on_this_screen_without_editing_other_pages() {
        let mut app = pending_pages();
        let before = app.pages[0].regions.clone();
        let other = app.pages[1].regions.clone();
        app.element_states();
        app.preview_geometry = Some(crate::processing::ImageGeometry::new(
            (2400, 1800),
            (200, 300, 2000, 1000),
            0.,
            (3072, 1806),
        ));
        app.original_view.scale = Some(1.5);
        app.normalized_view.scale = Some(0.9);
        for forward in [true, true, false, true] {
            app.next_element_issue(forward);
            assert_eq!(
                app.focus,
                Some(0),
                "Pending navigation is local even with another pending page"
            );
        }
        assert!(app.elements.all);
        assert_eq!(
            app.pages[0].regions, before,
            "Navigation edited this screen"
        );
        assert_eq!(
            app.pages[1].regions[0].review_choice,
            Some(ReviewChoice::Pending)
        );
        assert_eq!(app.pages[1].regions, other);
        assert_eq!(
            app.pages[1].regions[0].review_choice,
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
        let before = app.pages[0].regions.clone();
        let mut second = app.pages[1].regions[0].clone();
        second.uid = new_region_id();
        app.pages[1].regions.push(second);
        app.elements.all = false;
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
        assert_eq!(app.focus, Some(1));
        assert!(!app.elements.all);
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
        assert!(app.workspace.draft.is_some());
        assert!(
            !app.scroll_to_region_editor,
            "The direct editor no longer needs nested scrolling"
        );
        assert_eq!(app.pages[0].regions, before);
        assert_eq!(
            app.pages[1].regions[0].review_choice,
            Some(ReviewChoice::Pending)
        );
        assert_eq!(app.element_states()[0], ReviewChoice::Pending);
    }

    #[test]
    fn a_static_analysis_exception_stays_visible_without_enabling_removal_choices() {
        let mut app = fixture();
        app.pages[0].regions[0].kind = Kind::Label;
        app.pages[0].regions[0].text = "MSU".into();
        app.pages[0].regions[0].numeric_only = false;
        app.pages[0].regions[0].choose(ReviewChoice::Pending);
        let before = app.pages.clone();
        assert_eq!(app.element_states()[0], ReviewChoice::Pending);
        assert!(crate::review::Policy::new(&app.pages[0]).issue(0).is_some());
        assert_eq!(app.pages[0].regions, before[0].regions);
        assert_eq!(app.pages[1].regions, before[1].regions);
    }

    #[test]
    fn simplified_pending_panel_fits_narrow_sidebar_in_both_languages() {
        for language in [Language::Portuguese, Language::English] {
            crate::localization::set_language(language);
            let ctx = egui::Context::default();
            let mut app = fixture();
            app.selected_region = Some(1);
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
