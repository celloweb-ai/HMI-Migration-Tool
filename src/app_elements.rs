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
    proposal: Option<BatchProposal>,
    continue_batch: bool,
    pub keyboard: bool,
    anchors: Vec<u64>,
    stamp: Option<(u64, u64, Settings)>,
    states: Arc<Vec<ReviewChoice>>,
    groups: Vec<String>,
    cache: Option<(u64, usize, Arc<Vec<crate::review::Occurrence>>)>,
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
        if indices.is_empty() {
            return;
        }
        let multiple = self.elements.selected.len() > 1;
        self.snapshot();
        for index in indices {
            if let Some(region) = self.pages[page].regions.get_mut(index) {
                if decision == ReviewChoice::Remove && multiple && region.manual && !region.remove {
                    continue;
                }
                if matches!(region.kind, Kind::Value | Kind::Unit | Kind::Status)
                    || crate::review::optional_indicator(region)
                {
                    region.choose(decision);
                }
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
        Self::section_card(ui, "Pendências", |ui| {
            let total = self.pages[page].regions.len();
            let pending = (0..total)
                .filter(|&i| self.elements.states[i] == ReviewChoice::Pending)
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
            ui.label(tr(format!(
                "{} valores a retirar · {} unidades mantidas · {} pendências",
                removed, units, pending
            )));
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
            if !optional.is_empty() {
                egui::CollapsingHeader::new(tr(format!("MOS e alarmes · {} ocorrências", optional.len())))
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.label(tr("Marque para retirar; desmarque para manter no sinótico. As escolhas são salvas na sessão."));
                        egui::ScrollArea::vertical().id_salt("optional-indicators").max_height(150.)
                            .show_rows(ui, 28., optional.len(), |ui, range| {
                                for (index, text, selected) in &optional[range] {
                                    ui.push_id(index, |ui| {
                                        ui.horizontal(|ui| {
                                            let mut remove = *selected;
                                            ui.add_enabled_ui(!self.busy, |ui| {
                                                if ui.soft_checkbox(&mut remove, tr(format!("Retirar {} [#{}]", text, index + 1)))
                                                    .on_hover_text(tr("Esta escolha altera somente esta ocorrência. Desmarcar preserva o indicador na imagem e no ZIP; marcar confirma sua retirada."))
                                                    .changed() {
                                                    self.set_optional_indicator_removal(page, *index, remove);
                                                }
                                            });
                                            if ui.soft_small_button(tr("Ver na imagem")).clicked() {
                                                self.select_element(page, *index, false);
                                            }
                                        });
                                    });
                                }
                            });
                    });
            }
            ui.horizontal_wrapped(|ui| {
                ui.soft_selectable_value(&mut self.elements.all, false, tr("Precisam de revisão"));
                ui.soft_selectable_value(&mut self.elements.all, true, tr("Todos os elementos"));
                if ui.soft_small_button(tr("Revisar próximo")).clicked() {
                    self.next_element_issue(true);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Navegar por pendências:"));
                ui.soft_selectable_value(&mut self.elements.continue_batch, false, tr("Esta tela"));
                ui.soft_selectable_value(
                    &mut self.elements.continue_batch,
                    true,
                    tr("Telas selecionadas"),
                );
            });
            if ui.soft_selectable_label(self.elements.rectangle, tr("Selecionar área na imagem"))
                .on_hover_text(tr("Arraste sobre a imagem original para selecionar várias regiões. Ctrl ou Shift amplia a seleção; selecionar não altera a imagem."))
                .clicked() {
                self.elements.rectangle = !self.elements.rectangle;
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
                        format!(
                            "{} · {} · {}  [#{}]",
                            tr(crate::review::label(self.elements.states[i])),
                            tr(r.kind.name()),
                            group.trim(),
                            i + 1
                        ),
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
                if let Some(reason) = crate::review::issue(&self.pages[page], index) {
                    ui.colored_label(palette().warning, tr(reason));
                } else if self.elements.states[index] == ReviewChoice::Pending {
                    ui.label(tr(
                        "Reconhecimento incerto. Confira a região destacada e escolha manter ou confirmar a retirada.",
                    ));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .soft_button(tr(if r.kind == Kind::Unit {
                            "Manter unidade na imagem"
                        } else {
                            "Manter na imagem"
                        }))
                        .clicked()
                    {
                        self.decide_elements(ReviewChoice::Keep, false);
                    }
                    if (matches!(r.kind, Kind::Value | Kind::Unit | Kind::Status)
                        || crate::review::optional_indicator(&r))
                        && ui
                            .soft_button(tr(if r.kind == Kind::Unit {
                                "Confirmar retirada da unidade"
                            } else if r.kind == Kind::Value {
                                "Confirmar retirada do valor"
                            } else if r.kind == Kind::Alarm {
                                "Confirmar retirada do alarme"
                            } else {
                                "Confirmar retirada do estado"
                            }))
                            .clicked()
                    {
                        self.decide_elements(ReviewChoice::Remove, false);
                    }
                    if r.kind == Kind::Value
                        && links.iter().any(|o| o.value == index && o.unit.is_some())
                        && ui.soft_button(tr("Retirar valor e unidade")).clicked()
                    {
                        self.decide_elements(ReviewChoice::Remove, true);
                    }
                });
                if crate::numeric::parse_numeric_reading(&r.text).is_some_and(|p| p.has_unit_suffix)
                    && ui.soft_button(tr("Separar valor e unidade")).clicked()
                {
                    self.split_element();
                }
                if r.kind == Kind::Value {
                    self.element_association_controls(ui, index, &links);
                }
            }
            ui.separator();
            self.element_batch_controls(ui);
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

struct BatchProposal {
    revision: u64,
    items: Vec<(usize, usize)>,
    decision: ReviewChoice,
    title: &'static str,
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
        let links = self.element_links();
        let pair: Vec<_> = links
            .iter()
            .filter(|o| {
                self.selected_region.is_some_and(|index| {
                    index == o.value || Some(index) == o.unit || Some(index) == o.tag
                })
            })
            .flat_map(|o| [Some(o.value), o.tag, o.unit])
            .flatten()
            .collect();
        for (index, r) in self.pages[page].regions.iter().enumerate() {
            let Some(mapped) = geometry.map_rect(r.rect) else {
                continue;
            };
            let bounds = box_rect(mapped, rect);
            if pointer.is_some_and(|p| bounds.contains(p)) {
                hits.push(index);
            }
            // Keep the resting comparison faithful to the rendered pixels.
            // Tiny selected OCR boxes otherwise look like cyan image residue.
            if image.response.hovered()
                && (self.elements.selected.contains(&index)
                    || self.selected_region == Some(index)
                    || pair.contains(&index))
            {
                ui.painter().with_clip_rect(image.clip).rect_stroke(
                    bounds,
                    1.,
                    Stroke::new(2.0_f32, palette().accent),
                    StrokeKind::Inside,
                );
            }
        }
        if image.response.clicked() && !self.busy && !image.panning {
            if hits.len() > 1 {
                self.elements.candidates = pointer.map(|p| (p, hits));
            } else if let Some(&index) = hits.first() {
                self.select_element(page, index, ui.input(|i| i.modifiers.ctrl));
            }
        }
    }
    fn propose_element_batch(&mut self, kind: Kind, decision: ReviewChoice, title: &'static str) {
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
                .filter(|(_, r)| r.kind == kind && r.rect.clipped_local(p.crop).is_some())
            {
                if decision == ReviewChoice::Remove && (r.manual && !r.remove) {
                    kept += 1;
                    continue;
                }
                let mut candidate = r.clone();
                candidate.remove = true;
                if decision == ReviewChoice::Remove
                    && ((kind == Kind::Value && !candidate.authorized_for_removal())
                        || policy.prospective_conflict(index).is_some())
                {
                    pending += 1;
                    continue;
                }
                if decision == ReviewChoice::Remove
                    && matches!(kind, Kind::Status | Kind::Alarm)
                    && !r.remove
                {
                    pending += 1;
                    continue;
                }
                items.push((page, index));
            }
        }
        self.elements.proposal = Some(BatchProposal {
            revision: self.content_rev,
            items,
            decision,
            title,
            pending,
            kept,
        });
    }
    fn element_batch_controls(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(tr("Aplicar decisão por categoria"), |ui| {
            ui.soft_checkbox(
                &mut self.elements.batch,
                tr("Aplicar às telas selecionadas"),
            );
            if !self.elements.batch {
                ui.label(tr("Aplicar a esta tela"));
            }
            for (kind, decision, title) in [
                (
                    Kind::Value,
                    ReviewChoice::Remove,
                    "Retirar valores confirmados",
                ),
                (Kind::Value, ReviewChoice::Keep, "Manter leituras"),
                (Kind::Unit, ReviewChoice::Keep, "Manter unidades"),
                (
                    Kind::Status,
                    ReviewChoice::Remove,
                    "Retirar status identificados",
                ),
                (Kind::Status, ReviewChoice::Keep, "Manter status"),
                (
                    Kind::Alarm,
                    ReviewChoice::Remove,
                    "Retirar alarmes L / LL / H / HH",
                ),
                (
                    Kind::Alarm,
                    ReviewChoice::Keep,
                    "Manter alarmes L / LL / H / HH",
                ),
            ] {
                if ui.soft_button(tr(title)).clicked() {
                    self.propose_element_batch(kind, decision, title);
                }
            }
            if let Some(proposal) = &self.elements.proposal {
                ui.label(format!(
                    "{} · {}",
                    tr(proposal.title),
                    tr(format!(
                        "{} ocorrências · {} para revisar · {} decisões manuais preservadas",
                        proposal.items.len(),
                        proposal.pending,
                        proposal.kept
                    ))
                ));
                let apply = ui
                    .soft_add_enabled(
                        !proposal.items.is_empty() && !self.busy,
                        egui::Button::new(tr("Confirmar aplicação")),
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
        if proposal.revision != self.content_rev {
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
