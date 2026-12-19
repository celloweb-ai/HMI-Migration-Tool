//! Synchronized occurrence selection; a selection never edits image pixels.
use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct ElementReview {
    pub selected: BTreeSet<usize>,
    pub candidates: Option<(Pos2, Vec<usize>)>,
    pub(super) all: bool,
    pub(super) continue_batch: bool,
    pub keyboard: bool,
    pub(super) pending_focus: Option<u64>,
    anchors: Vec<u64>,
    stamp: Option<(u64, u64, Settings)>,
    states: Arc<Vec<ReviewChoice>>,
    cache: Option<(u64, usize, Arc<Vec<crate::review::Occurrence>>)>,
}
impl ElementReview {
    pub(super) fn for_next_page(&self) -> Self {
        Self {
            all: self.all,
            continue_batch: self.continue_batch,
            ..Self::default()
        }
    }
}

impl App {
    pub(super) fn element_states(&mut self) -> Arc<Vec<ReviewChoice>> {
        self.element_links();
        self.elements.states.clone()
    }
    pub(super) fn select_element_rectangle(&mut self, page: usize, rect: BoxN, extend: bool) {
        if !extend {
            self.elements.selected.clear();
        }
        for (index, r) in self.pages[page].regions.iter().enumerate() {
            if rect.contains_center(r.rect) && r.rect.clipped_local(self.pages[page].crop).is_some()
            {
                self.elements.selected.insert(index);
            }
        }
        self.selected_region = self.elements.selected.first().copied();
        self.highlighted_bbox = self
            .selected_region
            .map(|i| self.pages[page].regions[i].rect);
        self.elements.keyboard = true;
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
            if !self.elements.anchors.is_empty() {
                self.elements.selected.retain(|&i| {
                    regions
                        .get(i)
                        .is_some_and(|r| self.elements.anchors.get(i) == Some(&r.uid))
                });
                if self.selected_region.is_some_and(|i| {
                    regions
                        .get(i)
                        .is_none_or(|r| self.elements.anchors.get(i) != Some(&r.uid))
                }) {
                    self.selected_region = None;
                }
            }
            self.elements.anchors = regions.iter().map(|r| r.uid).collect();
            let links = Arc::new(crate::review::occurrences(&self.pages[page]));
            self.elements.states =
                Arc::new(crate::review::choices(&self.pages[page], &self.settings));
            self.elements.cache = Some((self.content_rev, page, links));
        }
        self.elements.cache.as_ref().unwrap().2.clone()
    }
    pub(super) fn select_element(&mut self, page: usize, index: usize, extend: bool) {
        let Some(uid) = self
            .pages
            .get(page)
            .and_then(|p| p.regions.get(index))
            .map(|r| r.uid)
        else {
            return;
        };
        if (self
            .workspace
            .adjustment
            .as_ref()
            .is_some_and(|d| d.dirty())
            || self
                .workspace
                .draft
                .as_ref()
                .is_some_and(|d| d.page != page || d.value.uid != uid))
            && self.guard_review(app_review_workspace::Action::Region(page, uid, extend))
        {
            return;
        }
        let mut selection = if self.focus == Some(page) && extend {
            self.elements.selected.clone()
        } else {
            BTreeSet::new()
        };
        if !selection.insert(index) && extend {
            selection.remove(&index);
        }
        self.focus_region(page, index);
        self.elements.selected = selection;
        if !self.elements.selected.contains(&index) {
            self.selected_region = self.elements.selected.last().copied();
            self.highlighted_bbox = self
                .selected_region
                .map(|i| self.pages[page].regions[i].rect);
        }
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
            || ctx.wants_keyboard_input()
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

impl App {
    pub(super) fn element_candidates(&mut self, ctx: &egui::Context) {
        let Some((position, indices)) = self.elements.candidates.clone() else {
            return;
        };
        let Some(page) = self.focus else {
            self.elements.candidates = None;
            return;
        };
        let mut picked = None;
        let mut close = false;
        egui::Area::new(egui::Id::new("overlapping-elements"))
            .fixed_pos(position)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(tr("Escolha o elemento sob o cursor"));
                    for index in indices {
                        if let Some(r) = self.pages[page].regions.get(index) {
                            if ui
                                .soft_button(format!("{} · {}", tr(r.kind.name()), r.text))
                                .clicked()
                            {
                                picked = Some(index);
                            }
                        }
                    }
                    close = ui.soft_small_button(tr("Cancelar")).clicked();
                });
            });
        if let Some(index) = picked {
            self.select_element(page, index, false);
            self.elements.candidates = None;
        } else if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.elements.candidates = None;
        }
    }
    pub(super) fn normalized_elements(&mut self, ui: &egui::Ui, image: &crate::viewer::ImageView) {
        let (Some(page), Some(geometry)) = (self.focus, self.preview_geometry) else {
            return;
        };
        let rect = image.rect;
        let pointer = image
            .response
            .interact_pointer_pos()
            .filter(|p| image.clip.contains(*p));
        let mut hits = Vec::new();
        for (index, r) in self.pages[page].regions.iter().enumerate() {
            let Some(mapped) = geometry.map_rect(r.rect) else {
                continue;
            };
            let bounds = box_rect(mapped, rect);
            if pointer.is_some_and(|p| bounds.contains(p)) {
                hits.push(index);
            }
            // Selection is highlighted on the original. The normalized layer
            // always displays the output pixels, even while hovered: tiny OCR
            // boxes must never masquerade as residual cyan image noise.
        }
        if image.response.clicked()
            && !self.busy
            && !image.panning
            && self.workspace.tool == app_review_workspace::Tool::Select
        {
            if hits.len() > 1 {
                self.elements.candidates = pointer.map(|p| (p, hits));
            } else if let Some(&index) = hits.first() {
                self.select_element(page, index, ui.input(|i| i.modifiers.ctrl));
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
        app.demo_temp_paths.push(source.path().to_path_buf());
        for page in 0..2 {
            let mut p = Page::new(page, "batch".into(), source.clone());
            p.selected = true;
            for (i, (kind, text)) in [
                (Kind::Value, "42"),
                (Kind::Status, "MOS"),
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
        app.elements.selected.insert(0);
        app.elements.all = true;
        app.elements.continue_batch = true;
        app
    }

    #[test]
    fn next_pending_crosses_pages_without_editing_and_preserves_navigation_scope() {
        let mut app = pending_pages();
        let before = app.pages[0].regions.clone();
        let target = app.pages[1].regions[0].uid;
        app.element_states();
        app.preview_geometry = Some(crate::processing::ImageGeometry::new(
            (2400, 1800),
            (200, 300, 2000, 1000),
            0.,
            (3072, 1806),
        ));
        app.original_view.scale = Some(1.5);
        app.normalized_view.scale = Some(0.9);
        app.next_element_issue(true);
        assert_eq!(app.focus, Some(1));
        assert_eq!(app.selected_region, Some(0));
        assert_eq!(app.pages[1].regions[0].uid, target);
        assert!(
            app.preview_geometry.is_none(),
            "Previous page geometry must not be reused"
        );
        assert_eq!(app.elements.pending_focus, Some(target));
        assert!(app.elements.all && app.elements.continue_batch);
        assert_eq!(
            app.pages[0].regions, before,
            "Cross-page navigation edited the previous screen"
        );
        assert_eq!(
            app.pages[1].regions[0].review_choice,
            Some(ReviewChoice::Pending)
        );
        app.next_element_issue(true);
        assert_eq!(
            app.focus,
            Some(0),
            "The retained batch scope must allow wrapping back"
        );
        assert!(app.elements.all && app.elements.continue_batch);
        assert_eq!(app.selected_region, Some(0));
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
        let mut shapes = Vec::new();
        for _ in 0..3 {
            shapes = pending_panel_frame(&ctx, &mut app, vec![]);
        }
        let next = super::super::regression::ux_text_centers(&shapes, "Próxima pendência");
        assert_eq!(next.len(), 1);
        // The release frame changes focus from inside elements_panel. It must
        // not continue indexing the old page's now-cleared states/groups.
        pending_panel_click(&ctx, &mut app, next[0]);
        assert_eq!(app.focus, Some(1));
        assert!(app.elements.all && app.elements.continue_batch);
        for _ in 0..3 {
            shapes = pending_panel_frame(&ctx, &mut app, vec![]);
        }
        assert!(super::super::regression::ux_text_centers(&shapes, "Manter").is_empty());
        assert!(super::super::regression::ux_text_centers(&shapes, "Retirar").is_empty());
        let correction = super::super::regression::ux_text_centers(&shapes, "Corrigir região");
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
