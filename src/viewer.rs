use crate::{localization::tr, preferences::palette};
use eframe::egui::{self, Color32, Pos2, Rect, Response, RichText, TextureHandle, Vec2};

#[derive(Default)]
pub struct ViewState {
    /// None keeps the whole image fitted even when the window is resized.
    pub scale: Option<f32>,
    reset_scroll: bool,
    last_fit: f32,
}
impl ViewState {
    pub fn fit(&mut self) {
        self.scale = None;
        self.reset_scroll = true;
    }
}
pub struct ImageView {
    pub rect: Rect,
    pub clip: Rect,
    pub response: Response,
    pub expand: bool,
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
    split: f32,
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
    overlay: Option<(&TextureHandle, f32)>,
) -> ImageView {
    ui.push_id(id, |ui| {
        let available = ui.available_size();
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
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).strong().color(palette().accent));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if expandable {
                            expand = ui
                                .small_button("⛶")
                                .on_hover_text(tr("Ampliar imagem"))
                                .clicked();
                        }
                        if ui.small_button(tr("Ajustar")).clicked() {
                            state.fit();
                        }
                        if ui
                            .small_button("+")
                            .on_hover_text(tr("Aumentar zoom"))
                            .clicked()
                        {
                            state.scale = Some((state.scale.unwrap_or(fit) * 1.25).clamp(0.01, 8.));
                        }
                        ui.label(format!("{:.0}%", state.scale.unwrap_or(fit) * 100.));
                        if ui
                            .small_button("−")
                            .on_hover_text(tr("Diminuir zoom"))
                            .clicked()
                        {
                            state.scale = Some((state.scale.unwrap_or(fit) / 1.25).clamp(0.01, 8.));
                        }
                    });
                });
                ui.separator();
                let viewport = ui.available_size().max(Vec2::splat(1.));
                let fit = fit_scale(
                    (viewport - Vec2::splat(16.)).max(Vec2::splat(1.)),
                    image.size_vec2(),
                );
                let ctrl = ui.input(|i| i.modifiers.ctrl);
                state.last_fit = fit;
                if ctrl && ui.rect_contains_pointer(ui.max_rect()) {
                    let delta = ui.input(|i| i.smooth_scroll_delta.y);
                    if delta != 0. {
                        state.scale = Some(
                            (state.scale.unwrap_or(fit) * (delta * 0.002).exp()).clamp(0.01, 8.),
                        );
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
                if state.reset_scroll {
                    scroll = scroll.scroll_offset(Vec2::ZERO);
                    state.reset_scroll = false;
                }
                let (rect, response, clip) = scroll
                    .show_viewport(ui, |ui, viewport| {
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
                        if let Some((normalized, split)) = overlay {
                            let right = comparison_right(rect, split);
                            ui.painter()
                                .with_clip_rect(right.intersect(ui.clip_rect()))
                                .image(
                                    normalized.id(),
                                    rect,
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                                    Color32::WHITE,
                                );
                            ui.painter().line_segment(
                                [right.left_top(), right.left_bottom()],
                                egui::Stroke::new(2.0_f32, palette().accent),
                            );
                        }
                        let response = ui.interact(
                            rect,
                            ui.id().with("image"),
                            if editable {
                                egui::Sense::click_and_drag()
                            } else {
                                egui::Sense::hover()
                            },
                        );
                        (rect, response, ui.clip_rect())
                    })
                    .inner;
                ImageView {
                    rect,
                    clip,
                    response,
                    expand,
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
