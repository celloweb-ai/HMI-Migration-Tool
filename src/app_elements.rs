//! Synchronized occurrence selection; a selection never edits image pixels.
use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct ElementReview {
    pub selected: BTreeSet<usize>,
    pub rectangle: bool,
    pub candidates: Option<(Pos2, Vec<usize>)>,
    all: bool,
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
    fn split_element(&mut self) {
        if self.busy {
            return;
        }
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
        self.pages[page].apply_operational_policy();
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
                "A limpeza é automática. Confira apenas áreas com reconhecimento incerto."
            }));
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("review-list-filter")
                    .selected_text(tr(if self.elements.all { "Todos os elementos" } else { "Somente pendências" }))
                    .soft_show_ui(ui, |ui| {
                        ui.soft_selectable_value(&mut self.elements.all, false, tr("Somente pendências"));
                        ui.soft_selectable_value(&mut self.elements.all, true, tr("Todos os elementos"));
                    }).response.help_on_hover(tr("Mostra apenas os itens que precisam de correção ou permite inspecionar todos os elementos. Este filtro não altera a limpeza nem o conteúdo exportado."));
                if ui.soft_small_button(tr("Próxima pendência"))
                    .help_on_hover(tr("Localiza o próximo reconhecimento que precisa de correção. O alcance pode ser alterado em Mais opções de revisão."))
                    .clicked() {
                    self.next_element_issue(true);
                }
            });
            if self.focus != Some(page) {
                return;
            }
            if self.elements.rectangle {
                ui.label(tr(
                    "Arraste um retângulo na imagem original para localizar as áreas da análise.",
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
                        "Reconhecimento incerto. Confira e corrija a área destacada antes de exportar.",
                    ));
                }
                if ui.soft_add_enabled(!self.busy, egui::Button::new(tr("Corrigir área destacada")))
                    .help_on_hover(tr("Abre a área selecionada para corrigir a análise. O tratamento de leituras e unidades é automático."))
                    .clicked() {
                    self.scroll_to_region_editor = true;
                    self.highlighted_bbox = Some(r.rect);
                }
                ui.label(tr(format!(
                    "Tratamento automático: {}",
                    tr(crate::review::label(self.elements.states[index]))
                )));
                ui.collapsing(tr("Corrigir região e associação"), |ui| {
                    if crate::numeric::parse_numeric_reading(&r.text)
                        .is_some_and(|p| p.has_unit_suffix)
                        && ui.soft_add_enabled(!self.busy, egui::Button::new(tr("Separar valor e unidade")))
                            .help_on_hover(tr("Usa a separação de tinta para corrigir o campo composto e preservar a unidade."))
                            .clicked()
                    {
                        self.split_element();
                    }
                    if r.kind == Kind::Value {
                        ui.add_enabled_ui(!self.busy, |ui| {
                            self.element_association_controls(ui, index, &links);
                        });
                    }
                });
            }
            ui.separator();
            ui.collapsing(tr("Mais opções de revisão"), |ui| {
                ui.label(tr(format!("{} valores a retirar · {} unidades mantidas", removed, units)));
                ui.label(tr("Buscar a próxima pendência em:"));
                ui.horizontal_wrapped(|ui| {
                    ui.soft_selectable_value(&mut self.elements.continue_batch, false, tr("Esta tela")).help_on_hover(tr("Limita a busca da próxima pendência à tela atual. Não altera a seleção do lote."));
                    ui.soft_selectable_value(&mut self.elements.continue_batch, true, tr("Telas selecionadas")).help_on_hover(tr("Busca a próxima pendência nas telas selecionadas e abre a tela correspondente. Não altera as decisões da análise."));
                });
                if ui.soft_selectable_label(self.elements.rectangle, tr("Selecionar várias regiões na imagem"))
                    .help_on_hover(tr("Arraste na imagem original para localizar várias regiões. Ctrl ou Shift amplia a seleção para conferir a análise."))
                    .clicked() {
                    self.elements.rectangle = !self.elements.rectangle;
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
        if image.response.clicked() && !self.busy && !image.panning {
            if hits.len() > 1 {
                self.elements.candidates = pointer.map(|p| (p, hits));
            } else if let Some(&index) = hits.first() {
                self.select_element(page, index, ui.input(|i| i.modifiers.ctrl));
            }
        }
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
                    }).response.help_on_hover(tr("Relaciona a leitura ao tag ou à unidade na planilha. Sem associação deixa o vínculo em branco; não muda a limpeza dos pixels nem a preservação das unidades."));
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

#[cfg(test)]
mod review_tests {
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
        let correction =
            super::super::regression::ux_text_centers(&shapes, "Corrigir área destacada");
        assert_eq!(correction.len(), 1);
        pending_panel_click(&ctx, &mut app, correction[0]);
        assert!(app.scroll_to_region_editor);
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
