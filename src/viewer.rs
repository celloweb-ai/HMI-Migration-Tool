use crate::{localization::tr, preferences::palette};
use eframe::egui::{self, Color32, Pos2, Rect, Response, RichText, TextureHandle, Vec2};

#[derive(Default)]
pub struct ViewState {
    /// None keeps the whole image fitted even when the window is resized.
    pub scale: Option<f32>,
    pub scroll_offset: Vec2,
    reset_scroll: bool,
    force_scroll: Option<Vec2>,
    target_scroll_norm: Option<Vec2>,
    /// Suppresses one frame's `changed` signal after a programmatic `sync_from` / `focus_on` so
    /// scroll clamping on a smaller normalized panel never bounces `original_view` back.
    just_synced: bool,
    last_fit: f32,
}
impl ViewState {
    pub fn fit(&mut self) {
        self.scale = None;
        self.scroll_offset = Vec2::ZERO;
        self.reset_scroll = true;
        self.force_scroll = None;
        self.target_scroll_norm = None;
        self.just_synced = false;
    }
    pub fn set_100(&mut self) {
        self.scale = Some(1.0);
    }
    pub fn zoom_by(&mut self, factor: f32) {
        let base = self.scale.unwrap_or(self.last_fit.max(0.01));
        self.scale = Some((base * factor).clamp(0.01, 8.));
    }
    pub fn sync_from(&mut self, other: &Self) {
        self.scale = other.scale;
        self.scroll_offset = other.scroll_offset;
        self.force_scroll = Some(other.scroll_offset);
        self.reset_scroll = false;
        self.target_scroll_norm = None;
        self.just_synced = true;
    }
    pub fn focus_on(&mut self, center_norm: Vec2) {
        self.target_scroll_norm = Some(Vec2::new(
            center_norm.x.clamp(0., 1.),
            center_norm.y.clamp(0., 1.),
        ));
        self.just_synced = true;
    }
}
pub struct ImageView {
    pub rect: Rect,
    pub clip: Rect,
    pub response: Response,
    pub expand: bool,
    pub panning: bool,
    pub changed: bool,
}
pub fn fit_scale(available: Vec2, image: Vec2) -> f32 {
    (available.x.max(1.) / image.x.max(1.)).min(available.y.max(1.) / image.y.max(1.))
}
pub fn show(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    image: &TextureHandle,
    state: &mut ViewState,
    expandable: bool,
    editable: bool,
) -> ImageView {
    show_layers(ui, id, title, image, state, expandable, editable, None)
}
pub fn comparison(
    ui: &mut egui::Ui,
    original: &TextureHandle,
    normalized: &TextureHandle,
    state: &mut ViewState,
    split: &mut f32,
) -> ImageView {
    show_layers(
        ui,
        "comparison-view",
        &tr("Comparação"),
        original,
        state,
        false,
        true,
        Some((normalized, split)),
    )
}
#[allow(clippy::too_many_arguments)]
fn show_layers(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    image: &TextureHandle,
    state: &mut ViewState,
    expandable: bool,
    editable: bool,
    overlay: Option<(&TextureHandle, &mut f32)>,
) -> ImageView {
    ui.push_id(id, |ui| {
        let available = ui.available_size();
        let prev_scale = state.scale;
        let prev_scroll = state.scroll_offset;
        let fit = if state.last_fit > 0. {
            state.last_fit
        } else {
            fit_scale(
                (available - Vec2::new(20., 64.)).max(Vec2::splat(1.)),
                image.size_vec2(),
            )
        };
        egui::Frame::new()
            .fill(palette().panel)
            .stroke(egui::Stroke::new(1.0_f32, palette().border))
            .corner_radius(8.)
            .inner_margin(10.)
            .show(ui, |ui| {
                ui.set_width((available.x - 22.).max(1.));
                ui.set_height((available.y - 22.).max(80.));
                let mut expand = false;
                let mut draw_zoom_controls = |ui: &mut egui::Ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if expandable {
                            expand = ui
                                .small_button("⛶")
                                .on_hover_text(tr("Ampliar imagem"))
                                .clicked();
                        }
                        if ui
                            .small_button(tr("Ajustar"))
                            .on_hover_text(tr("Ajustar à janela (Ctrl+0)"))
                            .clicked()
                        {
                            state.fit();
                        }
                        if ui
                            .small_button("100%")
                            .on_hover_text(tr("Tamanho real (100%)"))
                            .clicked()
                        {
                            state.set_100();
                        }
                        if ui
                            .small_button("+")
                            .on_hover_text(tr("Aumentar zoom"))
                            .clicked()
                        {
                            state.zoom_by(1.25);
                        }
                        ui.label(
                            RichText::new(format!("{:.0}%", state.scale.unwrap_or(fit) * 100.))
                                .small()
                                .color(palette().muted),
                        );
                        if ui
                            .small_button("−")
                            .on_hover_text(tr("Diminuir zoom"))
                            .clicked()
                        {
                            state.zoom_by(1.0 / 1.25);
                        }
                    });
                };
                if available.x < 365.0 {
                    ui.label(
                        RichText::new(title)
                            .small()
                            .strong()
                            .color(palette().accent),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.spacing_mut().button_padding = Vec2::new(6.0, 2.0);
                        draw_zoom_controls(ui);
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.spacing_mut().button_padding = Vec2::new(6.0, 2.0);
                        ui.label(
                            RichText::new(title)
                                .small()
                                .strong()
                                .color(palette().accent),
                        );
                        draw_zoom_controls(ui);
                    });
                }
                ui.separator();
                let viewport = ui.available_size().max(Vec2::splat(1.));
                let fit = fit_scale(
                    (viewport - Vec2::splat(16.)).max(Vec2::splat(1.)),
                    image.size_vec2(),
                );
                let ctrl = ui.input(|i| i.modifiers.ctrl);
                let space_pan =
                    ui.input(|i| i.key_down(egui::Key::Space)) && !ui.ctx().wants_keyboard_input();
                state.last_fit = fit;
                if ctrl && ui.rect_contains_pointer(ui.max_rect()) {
                    let delta = ui.input(|i| i.smooth_scroll_delta.y);
                    if delta != 0. {
                        state.scale = Some(
                            (state.scale.unwrap_or(fit) * (delta * 0.002).exp()).clamp(0.01, 8.),
                        );
                    }
                }
                let mut panning = false;
                let mut pan_scroll: Option<Vec2> = None;
                if editable && ui.rect_contains_pointer(ui.max_rect()) {
                    let (middle_down, primary_down, pointer_delta) = ui.input(|i| {
                        (
                            i.pointer.button_down(egui::PointerButton::Middle),
                            i.pointer.primary_down(),
                            i.pointer.delta(),
                        )
                    });
                    if space_pan {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    if middle_down || (space_pan && primary_down) {
                        panning = true;
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        if pointer_delta != Vec2::ZERO {
                            pan_scroll =
                                Some((state.scroll_offset - pointer_delta).max(Vec2::ZERO));
                        }
                    }
                }
                let size = image.size_vec2() * state.scale.unwrap_or(fit);
                let mut scroll = egui::ScrollArea::both()
                    .id_salt("image-scroll")
                    .auto_shrink([false, false])
                    .max_width(viewport.x)
                    .max_height(viewport.y)
                    .scroll_source(egui::scroll_area::ScrollSource {
                        drag: !editable,
                        scroll_bar: true,
                        mouse_wheel: !ctrl,
                    });
                if let Some(next) = pan_scroll {
                    scroll = scroll.scroll_offset(next);
                } else if let Some(forced) = state.force_scroll.take() {
                    scroll = scroll.scroll_offset(forced);
                } else if let Some(center) = state.target_scroll_norm.take() {
                    let offset = (center * size - viewport * 0.5).max(Vec2::ZERO);
                    scroll = scroll.scroll_offset(offset);
                } else if state.reset_scroll {
                    scroll = scroll.scroll_offset(Vec2::ZERO);
                    state.reset_scroll = false;
                }
                let scroll_output = scroll.show_viewport(ui, |ui, viewport| {
                    let area_size =
                        size.max((viewport.size() - Vec2::splat(16.)).max(Vec2::splat(1.)));
                    let (area, _) = ui.allocate_exact_size(area_size, egui::Sense::hover());
                    ui.painter().rect_filled(area, 4., palette().canvas);
                    let rect = Rect::from_center_size(area.center(), size);
                    ui.painter().image(
                        image.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                        Color32::WHITE,
                    );
                    let mut divider_dragging = false;
                    if let Some((normalized, split)) = overlay {
                        let right = comparison_right(rect, *split);
                        let clip = ui.clip_rect();
                        ui.painter().with_clip_rect(right.intersect(clip)).image(
                            normalized.id(),
                            rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                            Color32::WHITE,
                        );
                        let badge_bg = Color32::from_black_alpha(150);
                        let left_badge_pos = Pos2::new(
                            rect.left().max(clip.left()) + 10.,
                            rect.top().max(clip.top()) + 10.,
                        );
                        if *split > 0.08 {
                            let galley = ui.painter().layout_no_wrap(
                                tr("ORIGINAL"),
                                egui::FontId::proportional(11.),
                                Color32::WHITE,
                            );
                            let pill = Rect::from_min_size(
                                left_badge_pos,
                                galley.size() + Vec2::new(14., 6.),
                            );
                            ui.painter().rect_filled(pill, 4., badge_bg);
                            ui.painter().galley(
                                pill.min + Vec2::new(7., 3.),
                                galley,
                                Color32::WHITE,
                            );
                        }
                        if *split < 0.92 {
                            let galley = ui.painter().layout_no_wrap(
                                tr("NORMALIZADA"),
                                egui::FontId::proportional(11.),
                                Color32::WHITE,
                            );
                            let right_edge = rect.right().min(clip.right()) - 10.;
                            let pill_size = galley.size() + Vec2::new(14., 6.);
                            let pill = Rect::from_min_size(
                                Pos2::new(
                                    right_edge - pill_size.x,
                                    rect.top().max(clip.top()) + 10.,
                                ),
                                pill_size,
                            );
                            ui.painter().rect_filled(pill, 4., badge_bg);
                            ui.painter().galley(
                                pill.min + Vec2::new(7., 3.),
                                galley,
                                Color32::WHITE,
                            );
                        }
                        let split_x = right.left();
                        let hit = Rect::from_min_max(
                            Pos2::new(split_x - 9., rect.top()),
                            Pos2::new(split_x + 9., rect.bottom()),
                        )
                        .intersect(clip);
                        let handle_resp = ui.interact(
                            hit,
                            ui.id().with("comparison-handle"),
                            egui::Sense::drag(),
                        );
                        if handle_resp.hovered() || handle_resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        }
                        if handle_resp.dragged() {
                            divider_dragging = true;
                            if let Some(pos) = handle_resp.interact_pointer_pos() {
                                *split =
                                    ((pos.x - rect.left()) / rect.width().max(1.)).clamp(0., 1.);
                            }
                        }
                        let vis_top = rect.top().max(clip.top());
                        let vis_bottom = rect.bottom().min(clip.bottom());
                        if vis_bottom > vis_top {
                            ui.painter().line_segment(
                                [Pos2::new(split_x, vis_top), Pos2::new(split_x, vis_bottom)],
                                egui::Stroke::new(2.0_f32, palette().accent),
                            );
                            let handle_center = Pos2::new(split_x, (vis_top + vis_bottom) * 0.5);
                            ui.painter()
                                .circle_filled(handle_center, 13., palette().accent);
                            ui.painter().circle_stroke(
                                handle_center,
                                13.,
                                egui::Stroke::new(1.5_f32, Color32::WHITE),
                            );
                            ui.painter().text(
                                handle_center,
                                egui::Align2::CENTER_CENTER,
                                "↔",
                                egui::FontId::proportional(13.),
                                Color32::WHITE,
                            );
                        }
                    }
                    let response = ui.interact(
                        rect,
                        ui.id().with("image"),
                        if editable && !divider_dragging {
                            egui::Sense::click_and_drag()
                        } else {
                            egui::Sense::hover()
                        },
                    );
                    (rect, response, ui.clip_rect(), divider_dragging)
                });
                state.scroll_offset = scroll_output.state.offset;
                let (rect, response, clip, divider_dragging) = scroll_output.inner;
                let suppressed = state.just_synced;
                state.just_synced = false;
                let changed = !suppressed
                    && (state.scale != prev_scale || state.scroll_offset != prev_scroll);
                ImageView {
                    rect,
                    clip,
                    response,
                    expand,
                    panning: panning || space_pan || divider_dragging,
                    changed,
                }
            })
            .inner
    })
    .inner
}
pub fn comparison_right(rect: Rect, split: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(rect.left() + rect.width() * split.clamp(0., 1.), rect.top()),
        rect.max,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comparison_reveals_either_complete_image_at_the_ends() {
        let rect = Rect::from_min_size(Pos2::new(30., 40.), Vec2::new(600., 400.));
        assert_eq!(comparison_right(rect, 0.), rect);
        assert_eq!(comparison_right(rect, 1.).width(), 0.);
        assert_eq!(comparison_right(rect, 0.5).left(), 330.);
    }
    #[test]
    fn fit_shows_the_entire_image_at_any_aspect_ratio() {
        for image in [
            Vec2::new(1600., 900.),
            Vec2::new(900., 1600.),
            Vec2::new(50000., 100.),
            Vec2::new(10., 50000.),
        ] {
            let available = Vec2::new(420., 310.);
            let size = image * fit_scale(available, image);
            assert!(size.x <= available.x + 0.01 && size.y <= available.y + 0.01);
            assert!((size.x / size.y - image.x / image.y).abs() < 0.01);
        }
    }
}
