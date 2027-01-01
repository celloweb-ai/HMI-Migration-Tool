use crate::ui_kit::{FrameExt, HoverHelp, NeumorphicUi};
use crate::{localization::tr, preferences::palette};
use eframe::egui::{self, Color32, Pos2, Rect, Response, RichText, TextureHandle, Vec2};

#[derive(Clone, Default)]
pub struct ViewState {
    /// None keeps the whole image fitted even when the window is resized.
    pub scale: Option<f32>,
    pub scroll_offset: Vec2,
    reset_scroll: bool,
    force_scroll: Option<Vec2>,
    target_scroll_norm: Option<Vec2>,
    target_scroll_frac: Option<Vec2>,
    /// Suppresses one frame's `changed` signal after a programmatic `sync_from` / `focus_on` so
    /// scroll clamping on a smaller normalized panel never bounces `original_view` back.
    just_synced: bool,
    last_fit: f32,
    last_size: Vec2,
    last_viewport: Vec2,
    pan_active: bool,
    rendered: bool,
    rendered_scale: f32,
}
impl ViewState {
    pub fn fit(&mut self) {
        self.rendered = false;
        self.scale = None;
        self.scroll_offset = Vec2::ZERO;
        self.reset_scroll = true;
        self.force_scroll = None;
        self.target_scroll_norm = None;
        self.target_scroll_frac = None;
        self.just_synced = false;
    }
    pub fn effective_scale(&self) -> Option<f32> {
        self.rendered.then_some(self.rendered_scale)
    }
    pub fn initialized(&self) -> bool {
        self.rendered
    }
    pub fn set_100(&mut self) {
        self.scale = Some(1.0);
    }
    pub fn invalidate_alignment(&mut self) {
        self.rendered = false;
    }
    pub fn zoom_by(&mut self, factor: f32) {
        let base = self.scale.unwrap_or(self.last_fit.max(0.01));
        self.scale = Some((base * factor).clamp(0.01, 8.));
    }
    pub fn sync_from(&mut self, other: &Self) {
        let Some(other_scale) = other.scale else {
            self.scale = None;
            self.scroll_offset = Vec2::ZERO;
            self.reset_scroll = true;
            self.force_scroll = None;
            self.target_scroll_norm = None;
            self.target_scroll_frac = None;
            self.just_synced = true;
            return;
        };
        if other.last_fit > 0. && self.last_fit > 0. {
            let rel = other_scale / other.last_fit;
            self.scale = Some((rel * self.last_fit).clamp(0.01, 8.));
        } else {
            self.scale = Some(other_scale);
        }
        let max_other = (other.last_size - other.last_viewport).max(Vec2::ZERO);
        let frac = Vec2::new(
            if max_other.x > 1. {
                (other.scroll_offset.x / max_other.x).clamp(0., 1.)
            } else {
                0.
            },
            if max_other.y > 1. {
                (other.scroll_offset.y / max_other.y).clamp(0., 1.)
            } else {
                0.
            },
        );
        self.force_scroll = None;
        self.reset_scroll = false;
        self.target_scroll_norm = None;
        self.target_scroll_frac = Some(frac);
        self.just_synced = true;
    }
    pub fn focus_on(&mut self, center_norm: Vec2) {
        self.target_scroll_norm = Some(Vec2::new(
            center_norm.x.clamp(0., 1.),
            center_norm.y.clamp(0., 1.),
        ));
        self.just_synced = true;
    }
    pub fn sync_geometry(
        &mut self,
        other: &Self,
        geometry: Option<&crate::processing::ImageGeometry>,
        to_output: bool,
    ) {
        let Some(geometry) = geometry else {
            self.sync_from(other);
            return;
        };
        let scale = other.scale.unwrap_or(other.last_fit);
        if scale <= 0. {
            self.sync_from(other);
            return;
        }
        let factor = geometry.fitted.2 as f32 / geometry.rotated_size.0.max(1) as f32;
        self.scale = Some(
            (if to_output {
                scale / factor
            } else {
                scale * factor
            })
            .clamp(0.01, 8.),
        );
        let inset =
            (other.last_size.max(other.last_viewport - Vec2::splat(16.)) - other.last_size) * 0.5;
        let center = (other.scroll_offset + other.last_viewport * 0.5 - inset)
            / other.last_size.max(Vec2::splat(1.));
        let point = if to_output {
            geometry.map_point((center.x, center.y))
        } else {
            geometry.unmap_point((center.x, center.y))
        };
        self.reset_scroll = false;
        self.force_scroll = None;
        self.target_scroll_frac = None;
        self.focus_on(Vec2::new(point.0, point.1));
    }
    #[cfg(test)]
    pub(crate) fn requested_center(&self) -> Option<Vec2> {
        self.target_scroll_norm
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
        false,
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
        let comparing = overlay.is_some();
        let available = ui.available_size();
        let prev_scale = state.scale;
        let prev_fit = state.last_fit;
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
            .corner_radius(14.)
            .inner_margin(10.)
            .soft_show(ui, |ui| {
                ui.set_width((available.x - 22.).max(1.));
                ui.set_height((available.y - 22.).max(80.));
                let mut expand = false;
                let mut draw_zoom_controls = |ui: &mut egui::Ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if expandable {
                            expand = ui
                                .soft_small_button("⛶")
                                .help_on_hover(tr("Ampliar imagem"))
                                .clicked();
                        }
                        if ui
                            .soft_small_button(tr("Ajustar"))
                            .help_on_hover(tr("Ajustar à janela (Ctrl+0)"))
                            .clicked()
                        {
                            state.fit();
                        }
                        if ui
                            .soft_small_button("100%")
                            .help_on_hover(tr("Tamanho real (100%)"))
                            .clicked()
                        {
                            state.set_100();
                        }
                        if ui
                            .soft_small_button("+")
                            .help_on_hover(tr("Aumentar zoom"))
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
                            .soft_small_button("−")
                            .help_on_hover(tr("Diminuir zoom"))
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
                let scroll_origin = ui.cursor().min;
                let fit = fit_scale(
                    (viewport - Vec2::splat(16.)).max(Vec2::splat(1.)),
                    image.size_vec2(),
                );
                let ctrl = ui.input(|i| i.modifiers.ctrl);
                let space_pan =
                    ui.input(|i| i.key_down(egui::Key::Space)) && !ui.ctx().wants_keyboard_input();
                state.last_fit = fit;
                if ctrl && ui.rect_contains_pointer(ui.max_rect()) {
                    let (delta, pointer_pos) =
                        ui.input(|i| (i.smooth_scroll_delta.y, i.pointer.hover_pos()));
                    if delta != 0. {
                        let old_scale = state.scale.unwrap_or(fit);
                        let new_scale = (old_scale * (delta * 0.002).exp()).clamp(0.01, 8.);
                        let min_area = (viewport - Vec2::splat(16.)).max(Vec2::splat(1.));
                        let old_size = image.size_vec2() * old_scale;
                        let old_area = old_size.max(min_area);
                        let new_size = image.size_vec2() * new_scale;
                        let new_area = new_size.max(min_area);
                        if let Some(ptr) = pointer_pos {
                            let rel_vp = (ptr - scroll_origin).clamp(Vec2::ZERO, viewport);
                            let pos_in_old_img =
                                state.scroll_offset + rel_vp - (old_area - old_size) * 0.5;
                            let norm = pos_in_old_img / old_size.max(Vec2::splat(1.));
                            let new_pos_in_area = (new_area - new_size) * 0.5 + norm * new_size;
                            state.force_scroll = Some((new_pos_in_area - rel_vp).max(Vec2::ZERO));
                        }
                        state.scale = Some(new_scale);
                    }
                }
                let mut panning = false;
                let mut pan_scroll: Option<Vec2> = None;
                let (middle_down, primary_down, pointer_delta) = ui.input(|i| {
                    (
                        i.pointer.button_down(egui::PointerButton::Middle),
                        i.pointer.primary_down(),
                        i.pointer.delta(),
                    )
                });
                let pan_trigger = middle_down || (space_pan && primary_down);
                if space_pan && (ui.rect_contains_pointer(ui.max_rect()) || state.pan_active) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if pan_trigger && (state.pan_active || ui.rect_contains_pointer(ui.max_rect())) {
                    state.pan_active = true;
                    panning = true;
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    if pointer_delta != Vec2::ZERO {
                        pan_scroll = Some((state.scroll_offset - pointer_delta).max(Vec2::ZERO));
                    }
                } else {
                    state.pan_active = false;
                }
                let render_scale = state.scale.unwrap_or(fit);
                let size = image.size_vec2() * render_scale;
                state.last_size = size;
                state.last_viewport = viewport;
                let mut scroll = egui::ScrollArea::both()
                    .id_salt("image-scroll")
                    .auto_shrink([false, false])
                    .max_width(viewport.x)
                    .max_height(viewport.y)
                    .scroll_source(egui::scroll_area::ScrollSource {
                        drag: !editable && !comparing && !panning && !space_pan,
                        scroll_bar: true,
                        mouse_wheel: !ctrl,
                    });
                if let Some(next) = pan_scroll {
                    scroll = scroll.scroll_offset(next);
                } else if let Some(forced) = state.force_scroll.take() {
                    scroll = scroll.scroll_offset(forced);
                } else if let Some(frac) = state.target_scroll_frac.take() {
                    let max_scroll = (size - viewport).max(Vec2::ZERO);
                    scroll = scroll.scroll_offset(frac * max_scroll);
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
                    // Register the image first: the divider on top must win pointer capture.
                    let response = ui.interact(
                        rect,
                        ui.id().with("image"),
                        if editable || comparing {
                            egui::Sense::click_and_drag()
                        } else {
                            egui::Sense::hover()
                        },
                    );
                    let mut divider_dragging = false;
                    if let Some((normalized, split)) = overlay {
                        let clip = ui.clip_rect();
                        let visible = rect.intersect(clip);
                        let right = comparison_right(visible, *split);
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
                            Pos2::new(split_x - 16., visible.top()),
                            Pos2::new(split_x + 16., visible.bottom()),
                        )
                        .intersect(clip);
                        let handle_resp = ui.interact(
                            hit,
                            ui.id().with("comparison-handle"),
                            if space_pan {
                                egui::Sense::hover()
                            } else {
                                egui::Sense::click_and_drag()
                            },
                        );
                        if handle_resp.hovered() || handle_resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        }
                        if handle_resp.dragged() || handle_resp.clicked() {
                            handle_resp.request_focus();
                            divider_dragging = true;
                            if let Some(pos) = handle_resp.interact_pointer_pos() {
                                *split = ((pos.x - visible.left()) / visible.width().max(1.))
                                    .clamp(0., 1.);
                                ui.ctx().request_repaint();
                            }
                        }
                        let split_x = comparison_right(visible, *split).left();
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
                    if comparing && response.dragged() && !divider_dragging && !space_pan {
                        panning = true;
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        let delta = ui.input(|i| i.pointer.delta());
                        state.force_scroll = Some((state.scroll_offset - delta).max(Vec2::ZERO));
                        ui.ctx().request_repaint();
                    }
                    (rect, response, ui.clip_rect(), divider_dragging)
                });
                state.scroll_offset = scroll_output.state.offset;
                let (rect, response, clip, divider_dragging) = scroll_output.inner;
                let suppressed = state.just_synced;
                state.just_synced = false;
                state.rendered_scale = render_scale;
                state.rendered = true;
                let user_scroll = panning
                    || (ui.rect_contains_pointer(ui.max_rect())
                        && ui.input(|i| i.raw_scroll_delta != Vec2::ZERO));
                let changed = state.scale != prev_scale
                    || (state.scale.is_none() && state.last_fit != prev_fit)
                    || ((!suppressed || user_scroll) && state.scroll_offset != prev_scroll);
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
    #[test]
    fn synchronization_from_fit_uses_crop_geometry_instead_of_fitting_each_image() {
        use super::*;
        let geometry = crate::processing::ImageGeometry::new(
            (2400, 1800),
            (200, 300, 2000, 1000),
            0.,
            (3072, 1806),
        );
        let source = ViewState {
            scale: None,
            last_fit: 0.25,
            last_size: Vec2::new(600., 450.),
            last_viewport: Vec2::new(800., 600.),
            ..Default::default()
        };
        let mut normalized = ViewState::default();
        normalized.sync_geometry(&source, Some(&geometry), true);
        assert!((normalized.scale.unwrap() * 1.536 - 0.25).abs() < 0.00001);
        assert!(normalized.requested_center().is_some());
        normalized.fit();
        normalized.last_fit = 0.2;
        normalized.last_size = Vec2::new(3072., 1806.) * 0.2;
        normalized.last_viewport = Vec2::new(800., 600.);
        let mut reverse = ViewState::default();
        reverse.sync_geometry(&normalized, Some(&geometry), false);
        assert!((reverse.scale.unwrap() - 0.3072).abs() < 0.00001);
    }
    #[test]
    fn synchronized_zoom_maps_the_same_source_point_through_letterbox() {
        use super::*;
        let geometry =
            crate::processing::ImageGeometry::new((2000, 400), (0, 0, 2000, 400), 0., (3072, 1806));
        let original = ViewState {
            scale: Some(2.),
            last_size: Vec2::new(4000., 800.),
            last_viewport: Vec2::new(800., 400.),
            scroll_offset: Vec2::new(400., 0.),
            ..Default::default()
        };
        let mut normalized = ViewState::default();
        normalized.sync_geometry(&original, Some(&geometry), true);
        assert!((normalized.scale.unwrap() - 2. / 1.536).abs() < 0.00001);
        let center = normalized.requested_center().unwrap();
        assert!((center.x - 0.2).abs() < 0.00001);
        assert!((center.y - (596. + 0.25 * 614.) / 1806.).abs() < 0.00001);
        normalized.last_size = Vec2::new(3072., 1806.) * normalized.scale.unwrap();
        normalized.last_viewport = Vec2::new(800., 400.);
        normalized.scroll_offset = center * normalized.last_size - normalized.last_viewport * 0.5;
        let mut reverse = ViewState::default();
        reverse.sync_geometry(&normalized, Some(&geometry), false);
        assert!((reverse.scale.unwrap() - 2.).abs() < 0.00001);
        let point = reverse.requested_center().unwrap();
        assert!((point.x - 0.2).abs() < 0.00001 && (point.y - 0.25).abs() < 0.00001);
    }
    use super::*;
    fn comparison_frame(
        ctx: &egui::Context,
        textures: &[TextureHandle; 2],
        state: &mut ViewState,
        split: &mut f32,
        events: Vec<egui::Event>,
    ) -> ImageView {
        let mut image = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    image = Some(comparison(ui, &textures[0], &textures[1], state, split));
                });
            },
        );
        image.unwrap()
    }

    #[test]
    fn image_divider_captures_drag_and_background_pans_at_full_zoom() {
        let ctx = egui::Context::default();
        let textures = [
            ctx.load_texture(
                "before-test",
                egui::ColorImage::filled([1200, 900], Color32::GRAY),
                Default::default(),
            ),
            ctx.load_texture(
                "after-test",
                egui::ColorImage::filled([1200, 900], Color32::LIGHT_GRAY),
                Default::default(),
            ),
        ];
        let mut state = ViewState {
            scale: Some(1.),
            ..Default::default()
        };
        let mut split = 0.5;
        let image = comparison_frame(&ctx, &textures, &mut state, &mut split, vec![]);
        let visible = image.rect.intersect(image.clip);
        let p = visible.center();
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        comparison_frame(
            &ctx,
            &textures,
            &mut state,
            &mut split,
            vec![egui::Event::PointerMoved(p), press(p, true)],
        );
        let target = Pos2::new(visible.right() - 12., p.y);
        comparison_frame(
            &ctx,
            &textures,
            &mut state,
            &mut split,
            vec![egui::Event::PointerMoved(target)],
        );
        let image = comparison_frame(
            &ctx,
            &textures,
            &mut state,
            &mut split,
            vec![press(target, false)],
        );
        assert!(
            split > 0.9,
            "The image widget stole the divider drag: {split}"
        );
        assert_eq!(
            state.scroll_offset,
            Vec2::ZERO,
            "Divider drag must not pan the image"
        );
        let v = image.rect.intersect(image.clip);
        let p = egui::pos2(v.left() + v.width() * 0.4, v.center().y);
        comparison_frame(
            &ctx,
            &textures,
            &mut state,
            &mut split,
            vec![egui::Event::PointerMoved(p), press(p, true)],
        );
        let target = p - Vec2::new(90., 60.);
        comparison_frame(
            &ctx,
            &textures,
            &mut state,
            &mut split,
            vec![egui::Event::PointerMoved(target)],
        );
        comparison_frame(
            &ctx,
            &textures,
            &mut state,
            &mut split,
            vec![press(target, false)],
        );
        assert!(
            state.scroll_offset.x > 50. && state.scroll_offset.y > 30.,
            "Background drag must navigate the zoomed comparison: {:?}",
            state.scroll_offset
        );
    }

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
