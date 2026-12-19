//! Synchronized occurrence selection; a selection never edits image pixels.
use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct ElementReview {
    pub selected: BTreeSet<usize>,
    pub rectangle: bool,
    pub candidates: Option<(Pos2, Vec<usize>)>,
    all: bool,
    batch: bool,
    batch_kind: BatchCategory,
    batch_keep: bool,
    proposal: Option<BatchProposal>,
    continue_batch: bool,
    pub keyboard: bool,
    pub(super) pending_focus: Option<u64>,
    anchors: Vec<u64>,
    stamp: Option<(u64, u64, Settings)>,
    states: Arc<Vec<ReviewChoice>>,
    groups: Vec<String>,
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

#[cfg(test)]
mod batch_tests {
    use super::*;
    fn fixture() -> App {
        let ctx = egui::Context::default();
        let (mut app, _, _) = super::super::regression::app(&ctx);
        for page in 0..2 {
            let mut p = Page::new(page, "batch".into(), Source::Image("unused.png".into()));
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
    #[test]
    fn batch_proposal_is_non_mutating_and_confirmed_optional_removal_is_scoped_and_undoable() {
        let mut app = fixture();
        let before = app.pages.clone();
        app.propose_element_batch(BatchCategory::Modes, ReviewChoice::Remove);
        assert_eq!(app.pages[0].regions, before[0].regions);
        assert_eq!(app.elements.proposal.as_ref().unwrap().items, [(0, 1)]);
        app.apply_element_batch();
        assert_eq!(
            app.pages[0].regions[1].review_choice,
            Some(ReviewChoice::Remove)
        );
        assert_eq!(app.pages[0].regions[2..], before[0].regions[2..]);
        assert_eq!(app.pages[1].regions, before[1].regions);
        app.undo();
        assert_eq!(app.pages[0].regions, before[0].regions);
        app.elements.batch = true;
        app.propose_element_batch(BatchCategory::Alarms, ReviewChoice::Remove);
        assert_eq!(app.elements.proposal.as_ref().unwrap().pages, 2);
        app.apply_element_batch();
        assert!(app
            .pages
            .iter()
            .all(|p| p.regions[2].review_choice == Some(ReviewChoice::Remove)));
        assert!(app
            .pages
            .iter()
            .all(|p| p.regions[3].review_choice.is_none()));
    }
    #[test]
    fn batch_preserves_manual_keeps_and_rejects_busy_changed_focus_or_revision() {
        let mut app = fixture();
        app.pages[0].regions[1].choose(ReviewChoice::Keep);
        app.elements.batch = true;
        app.propose_element_batch(BatchCategory::Modes, ReviewChoice::Remove);
        assert_eq!(app.elements.proposal.as_ref().unwrap().kept, 1);
        assert_eq!(app.elements.proposal.as_ref().unwrap().items, [(1, 1)]);
        app.focus = Some(1);
        app.apply_element_batch();
        assert!(app.pages[1].regions[1].review_choice.is_none());
        app.propose_element_batch(BatchCategory::Modes, ReviewChoice::Remove);
        app.content_rev += 1;
        app.apply_element_batch();
        assert!(app.pages[1].regions[1].review_choice.is_none());
        app.busy = true;
        app.propose_element_batch(BatchCategory::Modes, ReviewChoice::Remove);
        assert!(app.elements.proposal.is_none());
        app.busy = false;
        app.propose_element_batch(BatchCategory::Units, ReviewChoice::Remove);
        assert!(app.elements.proposal.is_none());
    }

    fn pending_pages() -> App {
        let mut app = fixture();
        for page in &mut app.pages {
            page.regions[0].choose(ReviewChoice::Pending);
        }
        app.selected_region = Some(0);
        app.elements.selected.insert(0);
        app.elements.all = true;
        app.elements.continue_batch = true;
        app
    }

    #[test]
    fn next_pending_crosses_pages_before_deciding_and_preserves_navigation_scope() {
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
        app.decide_elements(ReviewChoice::Keep, false);
        assert_eq!(
            app.pages[0].regions, before,
            "A cross-page decision edited the previous screen"
        );
        assert_eq!(
            app.pages[1].regions[0].review_choice,
            Some(ReviewChoice::Keep)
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
            Some(ReviewChoice::Keep)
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
        let keep = super::super::regression::ux_text_centers(&shapes, "Manter");
        assert_eq!(keep.len(), 1);
        pending_panel_click(&ctx, &mut app, keep[0]);
        assert_eq!(app.pages[0].regions, before);
        assert_eq!(
            app.pages[1].regions[0].review_choice,
            Some(ReviewChoice::Keep)
        );
        assert_eq!(app.element_states()[0], ReviewChoice::Keep);
    }

    #[test]
    fn keeping_a_pending_label_resolves_its_request_without_touching_neighbors() {
        let mut app = fixture();
        app.pages[0].regions[0].kind = Kind::Label;
        app.pages[0].regions[0].text = "MSU".into();
        app.pages[0].regions[0].numeric_only = false;
        app.pages[0].regions[0].choose(ReviewChoice::Pending);
        app.selected_region = Some(0);
        app.elements.selected.insert(0);
        let before = app.pages[0].regions.clone();
        let other_page = app.pages[1].regions.clone();
        assert_eq!(app.element_states()[0], ReviewChoice::Pending);
        app.decide_elements(ReviewChoice::Keep, false);
        let kept = &app.pages[0].regions[0];
        assert_eq!(kept.uid, before[0].uid);
        assert_eq!(kept.kind, Kind::Label);
        assert_eq!(kept.review_choice, Some(ReviewChoice::Keep));
        assert!(!kept.remove && !kept.removal_requested);
        assert_eq!(app.element_states()[0], ReviewChoice::Keep);
        assert_eq!(app.pages[0].regions[1..], before[1..]);
        assert_eq!(app.pages[1].regions, other_page);
        app.undo();
        assert_eq!(app.pages[0].regions, before);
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
impl App {
    pub(super) fn set_optional_indicator_removal(
        &mut self,
        page: usize,
        index: usize,
        remove: bool,
    ) {
        let Some(region) = self.pages.get(page).and_then(|p| p.regions.get(index)) else {
            return;
        };
        if !crate::review::optional_indicator(region) || self.busy {
            return;
        }
        self.snapshot();
        self.pages[page].regions[index].choose(if remove {
            ReviewChoice::Remove
        } else {
            ReviewChoice::Keep
        });
        self.invalidate();
    }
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
            self.elements.groups = regions.iter().map(|r| r.text.clone()).collect();
            for o in links.iter() {
                self.elements.groups[o.value] = format!(
                    "{}  {}  {}",
                    o.tag.map(|i| regions[i].text.as_str()).unwrap_or(""),
                    regions[o.value].text,
                    o.unit.map(|i| regions[i].text.as_str()).unwrap_or("")
                );
            }
            self.elements.cache = Some((self.content_rev, page, links));
        }
        self.elements.cache.as_ref().unwrap().2.clone()
    }
    pub(super) fn select_element(&mut self, page: usize, index: usize, extend: bool) {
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
    pub(super) fn next_element_issue(&mut self, forward: bool) {
        let Some(current) = self.focus else {
            return;
        };
        let mut candidates = Vec::new();
        for (page, p) in self
            .pages
            .iter()
            .enumerate()
            .filter(|(i, p)| p.selected && (self.elements.continue_batch || *i == current))
        {
            let states = crate::review::choices(p, &self.settings);
            for (index, state) in states.into_iter().enumerate() {
                if p.regions[index].rect.clipped_local(p.crop).is_some()
                    && state == ReviewChoice::Pending
                {
                    candidates.push((page, index));
                }
            }
        }
        let position = (current, self.selected_region.unwrap_or(usize::MAX));
        let next = if forward {
            candidates
                .iter()
                .find(|&&p| p > position)
                .or(candidates.first())
        } else {
            candidates
                .iter()
                .rev()
                .find(|&&p| p < position)
                .or(candidates.last())
        };
        if let Some(&(page, index)) = next {
            self.select_element(page, index, false);
        }
    }
    fn decide_elements(&mut self, decision: ReviewChoice, both: bool) {
        if self.busy {
            return;
        }
        let Some(page) = self.focus else {
            return;
        };
        let links = self.element_links();
        let mut indices = self.elements.selected.clone();
        if let Some(index) = self.selected_region {
            indices.insert(index);
        }
        if both {
            for link in links
                .iter()
                .filter(|o| indices.contains(&o.value))
                .cloned()
                .collect::<Vec<_>>()
            {
                if let Some(unit) = link.unit {
                    indices.insert(unit);
                }
            }
        }
        let multiple = self.elements.selected.len() > 1;
        indices.retain(|&index| {
            self.pages[page].regions.get(index).is_some_and(|region| {
                (decision == ReviewChoice::Keep
                    || matches!(region.kind, Kind::Value | Kind::Unit | Kind::Status)
                    || crate::review::optional_indicator(region))
                    && !(decision == ReviewChoice::Remove
                        && multiple
                        && region.manual
                        && !region.remove)
            })
        });
        if indices.is_empty() {
            return;
        }
        self.snapshot();
        for index in indices {
            if let Some(region) = self.pages[page].regions.get_mut(index) {
                region.choose(decision);
            }
        }
        self.invalidate();
    }
    fn split_element(&mut self) {
        let (Some(page), Some(index), Some(pixels)) =
            (self.focus, self.selected_region, self.pixels.as_ref())
        else {
            return;
        };
        let region = self.pages[page].regions[index].clone();
        let Some(reading) = crate::numeric::parse_numeric_reading(&region.text) else {
            return;
        };
        let Some(unit) = reading.unit_suffix else {
            return;
        };
        let split = crate::processing::split_number_unit_by_ink_projection(
            pixels,
            region.rect,
            reading.numeric_text.chars().count(),
            unit.chars().count(),
        );
        let Some((number_box, unit_box)) = split else {
            self.set_notice(
                tr("Não foi possível separar número e unidade pelos pixels."),
                NoticeKind::Warning,
            );
            return;
        };
        self.snapshot();
        let mut number = region;
        let engineering = number.split_reading(reading.numeric_text, unit, number_box, unit_box);
        self.pages[page].regions[index] = number;
        self.pages[page].regions.push(engineering);
        self.invalidate();
    }
    pub(super) fn elements_panel(&mut self, ui: &mut egui::Ui) {
        let Some(page) = self.focus.filter(|&i| i < self.pages.len()) else {
            return;
        };
        let links = self.element_links();
        self.elements
            .selected
            .retain(|&i| i < self.pages[page].regions.len());
        if let Some(index) = self.selected_region {
            self.elements.selected.insert(index);
        }
        Self::section_card(ui, "Revisar pendências", |ui| {
            let total = self.pages[page].regions.len();
            let pending = (0..total)
                .filter(|&i| {
                    self.elements.states[i] == ReviewChoice::Pending
                        && self.pages[page].regions[i]
                            .rect
                            .clipped_local(self.pages[page].crop)
                            .is_some()
                })
                .count();
            let removed = (0..total)
                .filter(|&i| {
                    self.pages[page].regions[i].kind == Kind::Value
                        && self.elements.states[i] == ReviewChoice::Remove
                })
                .count();
            let units = self.pages[page]
                .regions
                .iter()
                .enumerate()
                .filter(|(i, r)| {
                    r.kind == Kind::Unit && self.elements.states[*i] == ReviewChoice::Keep
                })
                .count();
            ui.label(
                RichText::new(tr(format!("{} itens para conferir nesta tela", pending))).strong(),
            );
            ui.label(tr(if pending == 0 {
                "Nenhuma pendência nesta tela. Confira a imagem e prossiga com a exportação."
            } else {
                "Selecione um item, confira o destaque na imagem e escolha Manter ou Retirar."
            }));
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("review-list-filter")
                    .selected_text(tr(if self.elements.all { "Todos os elementos" } else { "Somente pendências" }))
                    .soft_show_ui(ui, |ui| {
                        ui.soft_selectable_value(&mut self.elements.all, false, tr("Somente pendências"));
                        ui.soft_selectable_value(&mut self.elements.all, true, tr("Todos os elementos"));
                    });
                if ui.soft_small_button(tr("Próxima pendência"))
                    .on_hover_text(tr("Localiza e destaca o próximo item que precisa de decisão. O alcance pode ser alterado em Mais opções de revisão."))
                    .clicked() {
                    self.next_element_issue(true);
                }
            });
            if self.focus != Some(page) {
                return;
            }
            if self.elements.rectangle {
                ui.label(tr(
                    "Arraste um retângulo na imagem original. Depois escolha manter ou retirar.",
                ));
            }
            let rows: Vec<_> = (0..total)
                .filter(|&i| {
                    self.pages[page].regions[i]
                        .rect
                        .clipped_local(self.pages[page].crop)
                        .is_some()
                })
                .filter(|&i| {
                    self.elements.all
                        || self.elements.selected.contains(&i)
                        || self.elements.states[i] == ReviewChoice::Pending
                })
                .map(|i| {
                    let r = &self.pages[page].regions[i];
                    let group = &self.elements.groups[i];
                    (
                        i,
                        format!("{} · {}  [#{}]", tr(r.kind.name()), group.trim(), i + 1),
                    )
                })
                .collect();
            egui::ScrollArea::vertical()
                .id_salt("element-queue")
                .max_height(180.)
                .show_rows(ui, 24., rows.len(), |ui, range| {
                    for row in &rows[range] {
                        if ui
                            .soft_selectable_label(self.elements.selected.contains(&row.0), &row.1)
                            .clicked()
                        {
                            self.select_element(
                                page,
                                row.0,
                                ui.input(|i| i.modifiers.ctrl || i.modifiers.shift),
                            );
                        }
                    }
                });
            if let Some(index) = self.selected_region.filter(|&i| i < total) {
                let r = self.pages[page].regions[index].clone();
                ui.label(RichText::new(format!("{} · {}", tr(r.kind.name()), r.text)).strong());
                if self.elements.selected.len() > 1 {
                    ui.label(tr(format!(
                        "{} itens selecionados nesta tela",
                        self.elements.selected.len()
                    )));
                }
                if let Some(reason) = crate::review::issue(&self.pages[page], index) {
                    ui.colored_label(palette().warning, tr(reason));
                } else if self.elements.states[index] == ReviewChoice::Pending {
                    ui.label(tr(
                        "Reconhecimento incerto. Confira a região destacada e escolha manter ou confirmar a retirada.",
                    ));
                }
                ui.add_enabled_ui(!self.busy, |ui| { ui.horizontal_wrapped(|ui| {
                    if ui
                        .soft_button(tr("Manter"))
                        .on_hover_text(tr("Preserva o conteúdo selecionado na imagem e no ZIP. Ctrl+Z desfaz esta decisão."))
                        .clicked()
                    {
                        self.decide_elements(ReviewChoice::Keep, false);
                    }
                    if (matches!(r.kind, Kind::Value | Kind::Unit | Kind::Status)
                        || crate::review::optional_indicator(&r))
                        && ui
                            .soft_button(tr("Retirar"))
                            .on_hover_text(tr(if r.kind == Kind::Unit {
                                "Retira a unidade selecionada. A leitura associada não é retirada por esta ação."
                            } else {
                                "Confirma a retirada da seleção nesta tela. Confira os limites do destaque; as unidades associadas são mantidas. Decisões manuais de preservação não são removidas em grupo."
                            }))
                            .clicked()
                    {
                        self.decide_elements(ReviewChoice::Remove, false);
                    }
                }); });
                ui.label(tr(format!(
                    "Decisão atual: {}",
                    tr(crate::review::label(self.elements.states[index]))
                )));
                ui.collapsing(tr("Corrigir região e associação"), |ui| {
                    if r.kind == Kind::Value
                        && links.iter().any(|o| o.value == index && o.unit.is_some())
                        && ui.soft_button(tr("Retirar valor e unidade")).clicked()
                    {
                        self.decide_elements(ReviewChoice::Remove, true);
                    }
                    if crate::numeric::parse_numeric_reading(&r.text)
                        .is_some_and(|p| p.has_unit_suffix)
                        && ui.soft_button(tr("Separar valor e unidade")).clicked()
                    {
                        self.split_element();
                    }
                    if r.kind == Kind::Value {
                        self.element_association_controls(ui, index, &links);
                    }
                });
            }
            ui.separator();
            self.optional_indicator_controls(ui, page);
            self.element_batch_controls(ui);
            ui.collapsing(tr("Mais opções de revisão"), |ui| {
                ui.label(tr(format!("{} valores a retirar · {} unidades mantidas", removed, units)));
                ui.label(tr("Buscar a próxima pendência em:"));
                ui.horizontal_wrapped(|ui| {
                    ui.soft_selectable_value(&mut self.elements.continue_batch, false, tr("Esta tela"));
                    ui.soft_selectable_value(&mut self.elements.continue_batch, true, tr("Telas selecionadas"));
                });
                if ui.soft_selectable_label(self.elements.rectangle, tr("Selecionar várias regiões na imagem"))
                    .on_hover_text(tr("Arraste na imagem original para selecionar várias regiões. Ctrl ou Shift amplia a seleção; depois escolha Manter ou Retirar."))
                    .clicked() {
                    self.elements.rectangle = !self.elements.rectangle;
                }
            });
        });
    }
    fn optional_indicator_controls(&mut self, ui: &mut egui::Ui, page: usize) {
        let optional: Vec<_> = self.pages[page]
            .regions
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                crate::review::optional_indicator(r)
                    && r.rect.clipped_local(self.pages[page].crop).is_some()
            })
            .map(|(i, r)| {
                (
                    i,
                    r.text.clone(),
                    self.elements.states[i] == ReviewChoice::Remove,
                )
            })
            .collect();
        if optional.is_empty() {
            return;
        }
        ui.collapsing(tr(format!("MOS e alarmes (opcional) · {} itens", optional.len())), |ui| {
            ui.label(tr("Marcado: retirar. Desmarcado: manter. Cada escolha afeta somente o item indicado."));
            egui::ScrollArea::vertical().id_salt("optional-indicators").max_height(150.)
                .show_rows(ui, 28., optional.len(), |ui, range| {
                    for (index, text, selected) in &optional[range] {
                        ui.push_id(index, |ui| { ui.horizontal(|ui| {
                            let mut remove = *selected;
                            ui.add_enabled_ui(!self.busy, |ui| {
                                if ui.soft_checkbox(&mut remove, tr(format!("Retirar {} [#{}]", text, index + 1)))
                                    .on_hover_text(tr("Esta escolha altera somente esta ocorrência. Desmarcar preserva o indicador na imagem e no ZIP; marcar confirma sua retirada."))
                                    .changed() {
                                    self.set_optional_indicator_removal(page, *index, remove);
                                }
                            });
                            if ui.soft_small_button(tr("Localizar")).clicked() {
                                self.select_element(page, *index, false);
                            }
                        }); });
                    }
                });
        });
    }
    pub(super) fn element_shortcuts(&mut self, ctx: &egui::Context) {
        if self.step != 2
            || self.busy
            || !self.elements.keyboard
            || self.show_help
            || self.show_about
            || self.confirm_close
        {
            return;
        }
        let alt = egui::Modifiers::ALT;
        if ctx.input_mut(|i| i.consume_key(alt, egui::Key::ArrowDown)) {
            self.next_element_issue(true);
        }
        if ctx.input_mut(|i| i.consume_key(alt, egui::Key::ArrowUp)) {
            self.next_element_issue(false);
        }
        if ctx.input_mut(|i| i.consume_key(alt, egui::Key::K)) {
            self.decide_elements(ReviewChoice::Keep, false);
        }
        if ctx.input_mut(|i| i.consume_key(alt, egui::Key::R)) {
            self.decide_elements(ReviewChoice::Remove, false);
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum BatchCategory {
    #[default]
    Values,
    Units,
    Modes,
    States,
    Alarms,
}
impl BatchCategory {
    fn label(self) -> &'static str {
        match self {
            Self::Values => "Valores reconhecidos",
            Self::Units => "Unidades de engenharia",
            Self::Modes => "MOS e modos de operação",
            Self::States => "Outros estados dinâmicos",
            Self::Alarms => "Alarmes L / LL / H / HH",
        }
    }
    fn matches(self, region: &Region) -> bool {
        match self {
            Self::Values => region.kind == Kind::Value,
            Self::Units => region.kind == Kind::Unit,
            Self::Modes => region.kind == Kind::Status && crate::review::optional_indicator(region),
            Self::States => {
                region.kind == Kind::Status
                    && !crate::review::optional_indicator(region)
                    && !crate::safety::is_safety(region)
            }
            Self::Alarms => region.kind == Kind::Alarm && crate::review::optional_indicator(region),
        }
    }
}
struct BatchProposal {
    revision: u64,
    items: Vec<(usize, usize)>,
    decision: ReviewChoice,
    category: BatchCategory,
    batch: bool,
    focus: Option<usize>,
    pages: usize,
    pending: usize,
    kept: usize,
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
        if image.response.clicked() && !self.busy && !image.panning {
            if hits.len() > 1 {
                self.elements.candidates = pointer.map(|p| (p, hits));
            } else if let Some(&index) = hits.first() {
                self.select_element(page, index, ui.input(|i| i.modifiers.ctrl));
            }
        }
    }
    fn propose_element_batch(&mut self, category: BatchCategory, decision: ReviewChoice) {
        if self.busy
            || decision == ReviewChoice::Pending
            || (category == BatchCategory::Units && decision == ReviewChoice::Remove)
        {
            return;
        }
        let mut items = Vec::new();
        let mut pending = 0;
        let mut kept = 0;
        for (page, p) in self
            .pages
            .iter()
            .enumerate()
            .filter(|(i, p)| p.selected && (self.elements.batch || Some(*i) == self.focus))
        {
            let policy = crate::review::Policy::new(p);
            for (index, r) in p
                .regions
                .iter()
                .enumerate()
                .filter(|(_, r)| category.matches(r) && r.rect.clipped_local(p.crop).is_some())
            {
                if r.review_choice == Some(decision) {
                    continue;
                }
                if decision == ReviewChoice::Remove && (r.manual && !r.remove) {
                    kept += 1;
                    continue;
                }
                let mut candidate = r.clone();
                candidate.remove = true;
                if decision == ReviewChoice::Remove
                    && ((r.kind == Kind::Value && !candidate.authorized_for_removal())
                        || policy.prospective_conflict(index).is_some())
                {
                    pending += 1;
                    continue;
                }
                if decision == ReviewChoice::Remove
                    && matches!(r.kind, Kind::Status | Kind::Alarm)
                    && ((!r.remove && !crate::review::optional_indicator(r))
                        || !crate::safety::confirmed(r))
                {
                    pending += 1;
                    continue;
                }
                items.push((page, index));
            }
        }
        let pages = items
            .iter()
            .map(|(page, _)| page)
            .collect::<BTreeSet<_>>()
            .len();
        self.elements.proposal = Some(BatchProposal {
            revision: self.content_rev,
            items,
            decision,
            category,
            batch: self.elements.batch,
            focus: self.focus,
            pages,
            pending,
            kept,
        });
    }
    fn element_batch_controls(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(tr("Aplicar a vários itens"), |ui| {
            ui.label(tr("Escolha o grupo, a ação e o alcance. Nada será alterado antes da confirmação."));
            let before = (self.elements.batch_kind, self.elements.batch_keep, self.elements.batch);
            ui.label(tr("Grupo de elementos"));
            egui::ComboBox::from_id_salt("batch-category")
                .selected_text(tr(self.elements.batch_kind.label()))
                .soft_show_ui(ui, |ui| {
                    for category in [BatchCategory::Values, BatchCategory::Units, BatchCategory::Modes,
                        BatchCategory::States, BatchCategory::Alarms] {
                        ui.soft_selectable_value(&mut self.elements.batch_kind, category, tr(category.label()));
                    }
                });
            if self.elements.batch_kind == BatchCategory::Units { self.elements.batch_keep = true; }
            ui.label(tr("Ação"));
            ui.horizontal_wrapped(|ui| {
                ui.soft_selectable_value(&mut self.elements.batch_keep, true, tr("Manter"));
                if self.elements.batch_kind != BatchCategory::Units {
                    ui.soft_selectable_value(&mut self.elements.batch_keep, false, tr("Retirar"));
                }
            });
            ui.label(tr("Aplicar em"));
            egui::ComboBox::from_id_salt("batch-scope")
                .selected_text(tr(if self.elements.batch { "Telas selecionadas" } else { "Somente esta tela" }))
                .soft_show_ui(ui, |ui| {
                    ui.soft_selectable_value(&mut self.elements.batch, false, tr("Somente esta tela"));
                    ui.soft_selectable_value(&mut self.elements.batch, true, tr("Telas selecionadas"));
                });
            if before != (self.elements.batch_kind, self.elements.batch_keep, self.elements.batch)
                || self.elements.proposal.as_ref().is_some_and(|p| p.focus != self.focus) {
                self.elements.proposal = None;
            }
            let decision = if self.elements.batch_keep { ReviewChoice::Keep } else { ReviewChoice::Remove };
            if ui.soft_add_enabled(!self.busy, egui::Button::new(tr("Conferir alterações")))
                .on_hover_text(tr("Mostra quantos itens serão alterados. Itens duvidosos e decisões manuais de preservação não são removidos em lote."))
                .clicked() {
                self.propose_element_batch(self.elements.batch_kind, decision);
            }
            if let Some(proposal) = &self.elements.proposal {
                ui.label(format!(
                    "{} · {}",
                    tr(proposal.category.label()),
                    tr(if proposal.decision == ReviewChoice::Keep { "Manter" } else { "Retirar" }),
                ));
                ui.label(tr(format!("{} itens serão alterados em {} telas", proposal.items.len(), proposal.pages)));
                ui.label(
                    tr(format!(
                        "Sem alteração: {} itens para revisar · {} decisões manuais preservadas",
                        proposal.pending,
                        proposal.kept
                    ))
                );
                let apply = ui
                    .soft_add_enabled(
                        !proposal.items.is_empty() && !self.busy,
                        egui::Button::new(tr("Confirmar alterações")),
                    )
                    .clicked();
                if apply {
                    self.apply_element_batch();
                }
                if ui.soft_small_button(tr("Cancelar")).clicked() {
                    self.elements.proposal = None;
                }
            }
        });
    }
    fn apply_element_batch(&mut self) {
        let Some(proposal) = self.elements.proposal.take() else {
            return;
        };
        if self.busy
            || proposal.revision != self.content_rev
            || proposal.focus != self.focus
            || proposal.batch != self.elements.batch
        {
            self.set_notice(
                tr("A revisão mudou. Confira novamente o alcance da ação."),
                NoticeKind::Warning,
            );
            return;
        }
        if proposal.items.is_empty() {
            return;
        }
        self.snapshot();
        for (page, index) in proposal.items {
            self.pages[page].regions[index].choose(proposal.decision);
        }
        self.invalidate();
    }
    fn element_association_controls(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        links: &[crate::review::Occurrence],
    ) {
        let Some(page) = self.focus else {
            return;
        };
        let current = links.iter().find(|o| o.value == index);
        let mut tag = current.and_then(|o| o.tag);
        let mut unit = current.and_then(|o| o.unit);
        let before = (tag, unit);
        ui.collapsing(tr("Tag e unidade desta leitura"), |ui| {
            for (kind, selected, label) in [
                (Kind::Tag, &mut tag, "Tag"),
                (Kind::Unit, &mut unit, "Unidade"),
            ] {
                ui.label(tr(label));
                egui::ComboBox::from_id_salt(("occurrence-association", index, kind.name()))
                    .selected_text(
                        selected
                            .map(|i| format!("{} #{}", self.pages[page].regions[i].text, i + 1))
                            .unwrap_or_else(|| tr("Sem associação")),
                    )
                    .soft_show_ui(ui, |ui| {
                        ui.soft_selectable_value(selected, None, tr("Sem associação"));
                        for (i, r) in self.pages[page]
                            .regions
                            .iter()
                            .enumerate()
                            .filter(|(_, r)| r.kind == kind)
                        {
                            ui.soft_selectable_value(
                                selected,
                                Some(i),
                                format!(
                                    "{} · #{} ({:.3}, {:.3})",
                                    r.text,
                                    i + 1,
                                    r.rect.x,
                                    r.rect.y
                                ),
                            );
                        }
                    });
            }
        });
        if before != (tag, unit) {
            self.snapshot();
            let value = self.pages[page].regions[index].rect;
            let link = crate::review::ReadoutLink {
                value,
                value_uid: Some(self.pages[page].regions[index].uid),
                tag_uid: tag.map(|i| self.pages[page].regions[i].uid),
                unit_uid: unit.map(|i| self.pages[page].regions[i].uid),
                tag: tag.map(|i| self.pages[page].regions[i].rect),
                unit: unit.map(|i| self.pages[page].regions[i].rect),
            };
            self.pages[page].readout_links.retain(|o| {
                o.value_uid
                    .map_or(o.value != value, |id| Some(id) != link.value_uid)
            });
            self.pages[page].readout_links.push(link);
            self.invalidate();
        }
    }
}
