use crate::localization::tr;
use crate::preferences::palette;
use eframe::egui::{self, Color32, Response, RichText, Stroke, StrokeKind, Vec2};

pub fn embedded_fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    // Hack supplies UI arrows/bullets missing from the default proportional family.
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .push("Hack".into());
    fonts
}

pub fn contrast_text(fill: Color32) -> Color32 {
    let linear = |channel: u8| {
        let value = f32::from(channel) / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance =
        0.2126 * linear(fill.r()) + 0.7152 * linear(fill.g()) + 0.0722 * linear(fill.b());
    if luminance > 0.179 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

pub fn anim_button(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: impl Into<String>,
    base_fill: Color32,
    text_color: Color32,
    min_size: Vec2,
    tooltip: &str,
) -> Response {
    let p = palette();
    let label_str = label.into();
    let id = ui.id().with(id_salt);
    let fill_hover = lerp_color(base_fill, Color32::WHITE, 0.14);
    let text_color = if text_color == Color32::WHITE {
        contrast_text(base_fill)
    } else {
        text_color
    };
    let btn = egui::Button::new(RichText::new(label_str).strong().color(text_color))
        .fill(base_fill)
        .stroke(Stroke::new(1.0_f32, lerp_color(p.border, p.accent, 0.25)))
        .corner_radius(8.0)
        .min_size(min_size);
    let resp = ui.add(btn);
    let anim =
        ui.ctx()
            .animate_bool_with_time(id.with("anim"), resp.hovered() && resp.enabled(), 0.14);
    if anim > 0.01 && resp.enabled() {
        let glow_rect = resp.rect.expand(anim * 1.5);
        ui.painter().rect_stroke(
            glow_rect,
            9.0,
            Stroke::new(1.5_f32, fill_hover.gamma_multiply(0.55 * anim)),
            StrokeKind::Outside,
        );
    }
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tr(tooltip))
    }
}

pub fn anim_toggle_pill(
    ui: &mut egui::Ui,
    id_salt: &str,
    selected: bool,
    label: impl Into<String>,
    active_fill: Color32,
    height: f32,
    tooltip: &str,
) -> Response {
    let p = palette();
    let label_str = label.into();
    let id = ui.id().with(id_salt);
    let target_selected = if selected { 1.0 } else { 0.0 };
    let sel_t = ui
        .ctx()
        .animate_value_with_time(id.with("sel"), target_selected, 0.16);
    let fill = lerp_color(p.inactive, active_fill, sel_t);
    let text_color = if selected {
        contrast_text(active_fill)
    } else {
        lerp_color(p.text, Color32::WHITE, sel_t * 0.85)
    };
    let border = if selected {
        active_fill
    } else {
        lerp_color(p.border, active_fill, 0.25)
    };
    let btn = egui::Button::new(RichText::new(label_str).strong().color(text_color))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(8.0)
        .min_size(Vec2::new(0.0, height));
    let resp = ui.add(btn);
    let hov_t =
        ui.ctx()
            .animate_bool_with_time(id.with("hov"), resp.hovered() && resp.enabled(), 0.12);
    if hov_t > 0.01 && resp.enabled() {
        ui.painter().rect_stroke(
            resp.rect.expand(hov_t * 1.2),
            9.0,
            Stroke::new(1.4_f32, active_fill.gamma_multiply(0.5 * hov_t)),
            StrokeKind::Outside,
        );
    }
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tr(tooltip))
    }
}

/// Small circular `?` badge displaying a helpful tooltip on hover.
pub fn help_tip(ui: &mut egui::Ui, tooltip: &str) -> Response {
    let p = palette();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
    let hov_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("tip_h"), resp.hovered(), 0.12);
    let fill = lerp_color(p.subtle, p.accent_alt, hov_t);
    let stroke_c = lerp_color(p.border, p.accent_alt, 0.35 + 0.65 * hov_t);
    let text_c = lerp_color(p.accent, Color32::WHITE, hov_t);
    let painter = ui.painter();
    painter.circle_filled(rect.center(), 7.5 + hov_t * 0.6, fill);
    painter.circle_stroke(
        rect.center(),
        7.5 + hov_t * 0.6,
        Stroke::new(1.0_f32, stroke_c),
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "?",
        egui::FontId::proportional(11.0),
        text_c,
    );
    resp.on_hover_text(tr(tooltip))
}

pub fn checkbox_tip(ui: &mut egui::Ui, value: &mut bool, label: &str, tooltip: &str) -> Response {
    let max_w = (ui.available_width() - 24.0).max(80.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let r = ui
            .allocate_ui_with_layout(
                Vec2::new(max_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.checkbox(value, tr(label))
                },
            )
            .inner;
        help_tip(ui, tooltip);
        r
    })
    .inner
}

pub fn section_heading_tip(ui: &mut egui::Ui, label: &str, tooltip: &str) {
    let p = palette();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(tr(label)).small().strong().color(p.muted));
        help_tip(ui, tooltip);
    });
}

/// Native slider interaction/accessibility with a visible gradient rail and circular thumb.
pub fn gradient_slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
) -> Response {
    let start = *range.start();
    let end = *range.end();
    let width = ui.spacing().slider_width.min(ui.available_width()).max(48.);
    let response = ui
        .allocate_ui_with_layout(
            egui::vec2(width, 28.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().interact_size.y = 28.;
                ui.spacing_mut().slider_width = width;
                let visuals = ui.visuals_mut();
                for widget in [
                    &mut visuals.widgets.noninteractive,
                    &mut visuals.widgets.inactive,
                    &mut visuals.widgets.hovered,
                    &mut visuals.widgets.active,
                    &mut visuals.widgets.open,
                ] {
                    widget.bg_fill = Color32::TRANSPARENT;
                    widget.weak_bg_fill = Color32::TRANSPARENT;
                    widget.bg_stroke = Stroke::NONE;
                    widget.fg_stroke = Stroke::NONE;
                }
                visuals.selection.bg_fill = Color32::TRANSPARENT;
                visuals.selection.stroke = Stroke::NONE;
                ui.add(
                    egui::Slider::new(value, range)
                        .show_value(false)
                        .smart_aim(false)
                        .step_by(step)
                        .handle_shape(egui::style::HandleShape::Circle),
                )
            },
        )
        .inner;
    if ui.is_rect_visible(response.rect) {
        let rect = response.rect;
        let radius = rect.height() / 2.5;
        let left = rect.left() + radius;
        let right = rect.right() - radius;
        let fraction = ((*value - start) / (end - start)).clamp(0., 1.);
        let x = egui::lerp(left..=right, fraction);
        let y = rect.center().y;
        let enabled = ui.is_enabled();
        let tone = |c: Color32| {
            if enabled {
                c
            } else {
                lerp_color(palette().panel, c, 0.45)
            }
        };
        let p = palette();
        let painter = ui.painter();
        let rail = egui::Rect::from_min_max(
            egui::pos2(left - 4., y - 5.),
            egui::pos2(right + 4., y + 5.),
        );
        painter.rect_filled(
            rail.expand(1.),
            6.,
            tone(lerp_color(p.subtle, p.border, 0.55)),
        );
        painter.rect_filled(rail, 5., tone(lerp_color(p.inactive, p.border, 0.35)));
        if x > left {
            let purple = tone(p.violet);
            let red = tone(p.danger);
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(egui::pos2(left, y - 4.), purple);
            mesh.colored_vertex(egui::pos2(x, y - 4.), red);
            mesh.colored_vertex(egui::pos2(x, y + 4.), red);
            mesh.colored_vertex(egui::pos2(left, y + 4.), purple);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(mesh));
            painter.circle_filled(egui::pos2(left, y), 4., purple);
        }
        let center = egui::pos2(x, y);
        painter.circle_filled(
            center + egui::vec2(0., 1.),
            11.5,
            Color32::from_black_alpha(if ui.visuals().dark_mode { 64 } else { 22 }),
        );
        painter.circle_filled(center, 11., tone(lerp_color(p.panel, p.hover, 0.7)));
        painter.circle_stroke(
            center,
            10.,
            Stroke::new(1.6_f32, tone(lerp_color(p.border, p.accent, 0.45))),
        );
        painter.circle_filled(center, 7.4, tone(lerp_color(p.panel, p.accent, 0.25)));
        if response.has_focus() || response.hovered() || response.dragged() {
            painter.circle_stroke(center, 12.5, Stroke::new(1.5_f32, palette().accent));
        }
    }
    response
}

pub fn gradient_value_slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    suffix: &str,
) -> Response {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let number = ui.add_sized(
            [58., 28.],
            egui::DragValue::new(value)
                .range(range.clone())
                .speed(step)
                .suffix(suffix),
        );
        ui.spacing_mut().slider_width = ui.available_width().max(48.);
        let slider = gradient_slider(ui, value, range, step);
        let changed = slider.changed() || number.changed();
        let mut response = slider.union(number);
        if changed {
            response.mark_changed();
        }
        response
    })
    .inner
}

pub fn percent_slider(ui: &mut egui::Ui, value: &mut u8) -> Response {
    let mut number = f32::from(*value);
    let response = gradient_value_slider(ui, &mut number, 0.0..=100.0, 1.0, "%");
    if response.changed() {
        *value = number.round().clamp(0., 100.) as u8;
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_proportional_fallback_covers_navigation_and_status_symbols() {
        use ab_glyph::Font;
        let definitions = embedded_fonts();
        let family = &definitions.families[&egui::FontFamily::Proportional];
        for character in "←→↔●◀▶✔".chars() {
            assert!(
                family.iter().any(|name| {
                    let data = &definitions.font_data[name];
                    ab_glyph::FontRef::try_from_slice(&data.font)
                        .is_ok_and(|font| font.glyph_id(character).0 != 0)
                }),
                "Missing bundled glyph: {character}"
            );
        }
    }

    #[test]
    fn advanced_sliders_do_not_widen_the_tools_panel() {
        let ctx = egui::Context::default();
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(10., 10.);
        style.spacing.button_padding = egui::vec2(13., 9.);
        ctx.set_style(style);
        let mut value = 40.0;
        let mut radius = 1.1;
        for _ in 0..12 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1120., 740.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    let tools = egui::SidePanel::left("tools-test")
                        .exact_width(316.)
                        .frame(egui::Frame::new().inner_margin(16.))
                        .show(ctx, |ui| {
                            egui::ScrollArea::vertical()
                                .max_width(ui.available_width())
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    egui::Frame::new().inner_margin(10.).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.indent("advanced", |ui| {
                                            gradient_value_slider(
                                                ui,
                                                &mut value,
                                                0.0..=100.0,
                                                1.0,
                                                "%",
                                            );
                                            gradient_value_slider(
                                                ui,
                                                &mut radius,
                                                0.5..=2.0,
                                                0.1,
                                                " px",
                                            );
                                        });
                                    });
                                    ui.add_space(1200.);
                                });
                        });
                    let images = egui::CentralPanel::default().show(ctx, |_| {});
                    assert!(
                        tools.response.rect.width() <= 317.,
                        "Slider enlarged the sidebar to {}px",
                        tools.response.rect.width()
                    );
                    assert!(
                        (images.response.rect.left() - tools.response.rect.right()).abs() < 1.,
                        "Unused gap between tools and images"
                    );
                },
            );
        }
    }
}
