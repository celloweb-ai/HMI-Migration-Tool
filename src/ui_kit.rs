use crate::localization::tr;
use crate::preferences::palette;
use eframe::egui::{self, Color32, Response, RichText, Stroke, StrokeKind, Vec2};
mod neumorphic;
pub use neumorphic::{ComboExt, FrameExt, NeumorphicUi};

/// The same explanation remains reachable while its control is disabled.
pub trait HoverHelp {
    fn help_on_hover(self, text: impl Into<egui::WidgetText>) -> Self;
}
impl HoverHelp for Response {
    fn help_on_hover(self, text: impl Into<egui::WidgetText>) -> Self {
        let text = text.into();
        self.on_hover_text(text.clone())
            .on_disabled_hover_text(text)
    }
}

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
    let resp = ui.soft_add(btn);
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
        resp.help_on_hover(tr(tooltip))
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
    let fill = if selected {
        lerp_color(p.input_bg, active_fill, 0.12)
    } else {
        p.panel
    };
    let text_color = if selected { active_fill } else { p.text };
    let border = if selected {
        active_fill.gamma_multiply(0.65)
    } else {
        p.border
    };
    let btn = egui::Button::new(RichText::new(label_str).strong().color(text_color))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(8.0)
        .min_size(Vec2::new(0.0, height));
    let resp = if selected {
        ui.soft_input_enabled(true, btn)
    } else {
        ui.soft_add(btn)
    };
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
        resp.help_on_hover(tr(tooltip))
    }
}

/// Small circular `?` badge displaying a helpful tooltip on hover.
pub fn help_tip(ui: &mut egui::Ui, tooltip: &str) -> Response {
    let p = palette();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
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
    let contents = |ui: &mut egui::Ui| {
        ui.set_max_width(360.0_f32.min((ui.ctx().content_rect().width() - 32.).max(120.)));
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        ui.label(egui::RichText::new(tr(tooltip)).size(14.));
    };
    resp.on_hover_ui(contents).on_disabled_hover_ui(contents)
}

pub fn checkbox_tip(ui: &mut egui::Ui, value: &mut bool, label: &str, tooltip: &str) -> Response {
    let max_w = (ui.available_width() - 30.0).max(80.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let r = ui
            .allocate_ui_with_layout(
                Vec2::new(max_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.soft_checkbox(value, tr(label))
                        .help_on_hover(tr(tooltip))
                },
            )
            .inner;
        help_tip(ui, tooltip);
        r
    })
    .inner
}

/// Called only while recognition is actually running; cached reuse is a different phase.
pub fn ocr_activity(ui: &mut egui::Ui, label: &str, completed: usize, total: usize) {
    let bright = ui.input(|i| (i.time * 2.).floor() as i64 % 2 == 0);
    let color = if bright {
        Color32::from_rgb(230, 35, 45)
    } else {
        Color32::from_rgb(175, 35, 45)
    };
    ui.vertical(|ui| {
        ui.set_max_width(ui.available_width().min(600.));
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        ui.label(
            RichText::new(tr(format!("OCR em andamento · {label}")))
                .strong()
                .color(color),
        );
        ui.add(
            egui::ProgressBar::new(completed.min(total) as f32 / total.max(1) as f32)
                .desired_width(ui.available_width().min(460.))
                .desired_height(18.)
                .animate(true)
                .text(tr(format!(
                    "{} de {} concluídas",
                    completed.min(total),
                    total
                ))),
        );
    });
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(100));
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
        neumorphic::paint_surface(painter, rail, tone(p.input_bg), 5., true, enabled);
        if x > left {
            let purple = tone(p.accent_alt);
            let red = tone(p.accent);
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
        neumorphic::paint_surface(
            painter,
            egui::Rect::from_center_size(center, egui::vec2(22., 22.)),
            tone(p.panel),
            11.,
            false,
            enabled,
        );
        painter.circle_stroke(center, 9., Stroke::new(1.0_f32, tone(p.control_edge)));
        painter.circle_filled(center, 4., tone(lerp_color(p.panel, p.accent, 0.3)));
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
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 32.),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            let number = ui.soft_input_sized(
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
        },
    )
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    fn help_centers(shapes: &[egui::epaint::ClippedShape], label: &str) -> Vec<egui::Pos2> {
        fn collect(shape: &egui::epaint::Shape, label: &str, centers: &mut Vec<egui::Pos2>) {
            match shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text == label => {
                    centers.push(egui::Rect::from_min_size(text.pos, text.galley.size()).center());
                }
                egui::epaint::Shape::Vec(children) => {
                    for child in children {
                        collect(child, label, centers);
                    }
                }
                _ => {}
            }
        }
        let mut centers = Vec::new();
        for shape in shapes {
            collect(&shape.shape, label, &mut centers);
        }
        centers
    }
    fn hover_frame(
        ctx: &egui::Context,
        time: f64,
        pointer: Option<egui::Pos2>,
        enabled: bool,
        field: bool,
        near_edge: bool,
    ) -> (egui::FullOutput, egui::Rect) {
        let mut hit = egui::Rect::NOTHING;
        let out = ctx.run(egui::RawInput {
            time: Some(time),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(440., 240.))),
            events: pointer.map(|p| vec![egui::Event::PointerMoved(p)]).unwrap_or_default(),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if near_edge { ui.add_space(178.); }
                ui.add_enabled_ui(enabled, |ui| {
                    if field {
                        let mut text = String::new();
                        hit = ui.text_edit_singleline(&mut text).help_on_hover("Ajuda do campo").rect;
                    } else {
                        hit = help_tip(ui, "Ajuda da interrogação com explicação extensa para verificar a quebra de linha e os limites da janela.").rect;
                    }
                });
            });
        });
        (out, hit)
    }

    #[test]
    fn tooltips_appear_for_enabled_disabled_fields_and_help_badges_while_pointer_moves() {
        for enabled in [true, false] {
            for field in [true, false] {
                let ctx = egui::Context::default();
                crate::preferences::Preferences::default().apply(&ctx);
                let (_, rect) = hover_frame(&ctx, 0., None, enabled, field, true);
                let pointer = rect.center() + egui::vec2(if field { 0. } else { 10. }, 0.);
                hover_frame(&ctx, 0.01, Some(pointer), enabled, field, true);
                let early = hover_frame(
                    &ctx,
                    0.1,
                    Some(pointer + egui::vec2(0.1, 0.)),
                    enabled,
                    field,
                    true,
                )
                .0;
                let label = if field {
                    "Ajuda do campo"
                } else {
                    "Ajuda da interrogação com explicação extensa para verificar a quebra de linha e os limites da janela."
                };
                assert!(help_centers(&early.shapes, label).is_empty());
                let late = hover_frame(
                    &ctx,
                    0.5,
                    Some(pointer + egui::vec2(0.2, 0.)),
                    enabled,
                    field,
                    true,
                )
                .0;
                let late = if help_centers(&late.shapes, label).is_empty() {
                    hover_frame(
                        &ctx,
                        0.6,
                        Some(pointer + egui::vec2(0.3, 0.)),
                        enabled,
                        field,
                        true,
                    )
                    .0
                } else {
                    late
                };
                let centers = help_centers(&late.shapes, label);
                assert_eq!(
                    centers.len(),
                    1,
                    "No hover help: enabled={enabled}, field={field}"
                );
                assert!(
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(440., 240.))
                        .contains(centers[0]),
                    "Tooltip outside window"
                );
            }
        }
    }

    #[test]
    fn sliders_follow_their_labels_inside_enabled_scopes() {
        let ctx = egui::Context::default();
        let mut value = 95.;
        for enabled in [false, true] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1120., 740.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let label = ui.label("JPG quality");
                        let row = ui.add_enabled_ui(enabled, |ui| {
                            gradient_value_slider(ui, &mut value, 92.0..=95.0, 1., "")
                        });
                        assert!(row.inner.rect.top() - label.rect.bottom() <= 16.);
                        assert!(row.response.rect.height() <= 36.);
                    });
                },
            );
        }
    }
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
