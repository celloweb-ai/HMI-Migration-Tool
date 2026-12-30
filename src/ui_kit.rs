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
        show_help(&self, |ui| {
            ui.label(text);
        });
        self
    }
}

/// Count uninterrupted hover over a control, rather than resetting the delay
/// for every small pointer movement. Native popup placement keeps help visible.
fn show_help(response: &Response, contents: impl FnOnce(&mut egui::Ui)) {
    let ctx = &response.ctx;
    let key = response.id.with("help-entered");
    let (now, interacting, pointer) = ctx.input(|i| {
        (
            i.time,
            i.pointer.any_down() || i.pointer.any_click() || i.smooth_scroll_delta != Vec2::ZERO,
            i.pointer.hover_pos(),
        )
    });
    let hovering =
        response.contains_pointer() && pointer.is_some_and(|p| response.interact_rect.contains(p));
    let frame = ctx.cumulative_frame_nr();
    let keyboard_key = egui::Id::new("help-input-mode");
    let keyboard = ctx.data(|d| d.get_temp::<(u64, bool)>(keyboard_key));
    let keyboard = if keyboard.is_some_and(|(at, _)| at == frame) {
        keyboard.unwrap().1
    } else {
        let mode = ctx.input(|i| {
            if i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::PointerMoved(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::MouseWheel { .. }
                        | egui::Event::Text(_)
                )
            }) {
                false
            } else {
                i.key_pressed(egui::Key::Tab) || keyboard.is_some_and(|(_, mode)| mode)
            }
        });
        ctx.data_mut(|d| d.insert_temp(keyboard_key, (frame, mode)));
        mode
    };
    let pinned = response.id.with("help-pinned");
    if !response.has_focus() || !keyboard && pointer.is_some() && !hovering {
        ctx.data_mut(|d| d.remove::<bool>(pinned));
    }
    let focused = response.enabled()
        && response.has_focus()
        && (keyboard || ctx.data(|d| d.get_temp::<bool>(pinned).unwrap_or(false)));
    // A stationary pointer must not override the help of the control reached
    // with Tab. Moving the pointer switches back to pointer help above.
    let hovering =
        hovering && (!keyboard || ctx.memory(|m| m.focused().is_none_or(|id| id == response.id)));
    let active = hovering || focused;
    let dismissed = response.id.with("help-dismissed");
    if !active {
        ctx.data_mut(|d| d.remove::<bool>(dismissed));
    }
    let other_popup =
        egui::Popup::is_any_open(ctx) && response.layer_id.order != egui::Order::Foreground;
    if !active
        || interacting
        || other_popup
        || ctx.data(|d| d.get_temp::<bool>(dismissed).unwrap_or(false))
    {
        ctx.data_mut(|d| d.remove::<(f64, u64)>(key));
        return;
    }
    // contains_pointer includes overlapping widgets on the same layer. The
    // native hover set can retain two independent enabled targets: e.g. a
    // covered TextEdit for dragging and the button
    // above it for clicking. Help follows the click target in that case.
    let hovered: Vec<_> = ctx.interaction_snapshot(|s| s.hovered.iter().copied().collect());
    let area_rect = egui::AreaState::load(ctx, response.layer_id.id).map(|area| area.rect());
    let covered_drag_target = hovering
        && response.sense.senses_drag()
        && hovered.iter().filter(|&&id| id != response.id).any(|&id| {
            ctx.read_response(id).is_some_and(|other| {
                other.layer_id == response.layer_id
                    // A popup's background receives clicks over disabled children;
                    // that container does not cover the child drawn inside it.
                    && area_rect.is_none_or(|rect| {
                        // Area placement snaps after its hit widget is created.
                        // Submenus can differ by less than one physical pixel.
                        let pixel = ctx.pixels_per_point().recip();
                        !(rect.expand(pixel).contains_rect(other.rect)
                            && other.rect.expand(pixel).contains_rect(rect))
                    })
                    && other.enabled()
                    && other.sense.senses_click()
                    && !other.sense.senses_drag()
                    && pointer.is_some_and(|p| other.interact_rect.contains(p))
            })
        });
    if (hovering && response.enabled() && !hovered.contains(&response.id)) || covered_drag_target {
        ctx.data_mut(|d| d.remove::<(f64, u64)>(key));
        return;
    }
    let entered = ctx.data_mut(|d| {
        let entered = d
            .get_temp::<(f64, u64)>(key)
            .filter(|(start, last)| *start <= now && last.saturating_add(1) >= frame)
            .map_or(now, |(start, _)| start);
        d.insert_temp(key, (entered, frame));
        entered
    });
    let remaining = f64::from(ctx.style().interaction.tooltip_delay) - (now - entered);
    if remaining > 0. {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        return;
    }
    egui::Tooltip::for_widget(response)
        .width(360.0_f32.min((ctx.content_rect().width() - 32.).max(120.)))
        .show(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            contents(ui);
        });
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("help-visible"), (frame, response.id)));
}

/// Let Escape dismiss contextual help before the application closes its editor.
pub fn dismiss_help_on_escape(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    let visible = ctx.data(|d| d.get_temp::<(u64, egui::Id)>(egui::Id::new("help-visible")));
    if let Some((_, id)) = visible.filter(|(at, _)| at.saturating_add(1) >= frame) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            ctx.data_mut(|d| {
                d.insert_temp(id.with("help-dismissed"), true);
                d.remove::<(u64, egui::Id)>(egui::Id::new("help-visible"));
            });
            ctx.memory_mut(|memory| memory.request_focus(id));
        }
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

/// Attention without hiding the command or flashing the entire interface.
pub fn attention_phase(time: f64) -> f32 {
    (0.7 + 0.3 * (time * std::f64::consts::TAU / 1.6).cos()) as f32
}

pub fn prompt_action(ui: &egui::Ui, response: &Response) {
    if !response.enabled() || !ui.is_rect_visible(response.rect) {
        return;
    }
    let phase = attention_phase(ui.input(|i| i.time));
    ui.painter().rect_stroke(
        response.rect.expand(2.),
        8.,
        Stroke::new(2.0_f32, palette().accent.gamma_multiply(phase)),
        StrokeKind::Outside,
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(50));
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

/// Navigation keeps the established button measurements, with a quieter surface
/// for inactive steps. This is local to the step bar; image controls are unchanged.
pub fn workflow_step(
    ui: &mut egui::Ui,
    selected: bool,
    label: impl Into<String>,
    active_fill: Color32,
    height: f32,
    tooltip: &str,
) -> Response {
    let p = palette();
    let response = ui.add(
        egui::Button::new(RichText::new(label.into()).strong().color(if selected {
            active_fill
        } else {
            p.text
        }))
        .fill(if selected {
            p.active
        } else {
            Color32::TRANSPARENT
        })
        .stroke(if selected {
            Stroke::new(1.0_f32, active_fill.gamma_multiply(0.7))
        } else {
            Stroke::NONE
        })
        .corner_radius(6.)
        .min_size(Vec2::new(0., height)),
    );
    if response.hovered() && response.enabled() && !selected {
        ui.painter().rect_stroke(
            response.rect,
            6.,
            Stroke::new(1.0_f32, p.control_edge),
            StrokeKind::Inside,
        );
    }
    if response.has_focus() && response.enabled() {
        ui.painter().rect_stroke(
            response.rect.expand(2.),
            8.,
            Stroke::new(1.5_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    if tooltip.is_empty() {
        response
    } else {
        response.help_on_hover(tr(tooltip))
    }
}

/// The help badge is reachable by pointer and Tab; native activation opens help.
pub fn help_tip(ui: &mut egui::Ui, tooltip: &str) -> Response {
    let p = palette();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            tr("Ajuda contextual"),
        )
    });
    if resp.has_focus() {
        ui.painter()
            .rect_stroke(rect, 6., Stroke::new(2.0_f32, p.accent), StrokeKind::Inside);
    }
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
    if resp.clicked() {
        resp.request_focus();
        let entered = (ui.input(|i| i.time) - 1., ui.ctx().cumulative_frame_nr());
        ui.ctx().data_mut(|d| {
            d.remove::<bool>(resp.id.with("help-dismissed"));
            d.insert_temp(resp.id.with("help-entered"), entered);
            d.insert_temp(resp.id.with("help-pinned"), true);
        });
        egui::Tooltip::for_widget(&resp).width(360.).show(contents);
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new("help-visible"),
                (ui.ctx().cumulative_frame_nr(), resp.id),
            )
        });
    } else {
        show_help(&resp, contents);
    }
    resp
}

/// Called only while recognition is actually running; cached reuse is a different phase.
pub fn ocr_activity(
    ui: &mut egui::Ui,
    label: &str,
    completed: usize,
    total: usize,
    detail: crate::ocr::progress::Progress,
) {
    let phase = attention_phase(ui.input(|i| i.time));
    let color = lerp_color(palette().danger, palette().panel, (1. - phase) * 0.65);
    ui.vertical(|ui| {
        ui.set_max_width(ui.available_width().min(600.));
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        ui.label(
            RichText::new(tr(format!("OCR em andamento · {label}")))
                .strong()
                .color(color),
        );
        ui.horizontal_wrapped(|ui| {
            ui.small(tr(format!(
                "{} · {} / {}",
                tr(detail.stage),
                detail.completed,
                detail.total
            )));
            ui.separator();
            ui.small(if total == 1 {
                tr(format!("{} de 1 tela pronta", completed.min(1)))
            } else {
                tr(format!(
                    "{} de {} telas prontas",
                    completed.min(total),
                    total
                ))
            });
        });
        // Rounded ends give egui a minimum fill width even at zero progress.
        ui.add(
            egui::ProgressBar::new(detail.completed as f32 / detail.total.max(1) as f32)
                .desired_width(ui.available_width().min(460.))
                .desired_height(6.)
                .corner_radius(0)
                .animate(false)
                .fill(palette().danger),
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
    #[test]
    fn contextual_help_is_reachable_by_tab_and_escape_keeps_it_dismissed() {
        fn frame(ctx: &egui::Context, time: f64, events: Vec<egui::Event>) -> egui::FullOutput {
            ctx.run(
                egui::RawInput {
                    time: Some(time),
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440., 240.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    dismiss_help_on_escape(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        help_tip(ui, "Keyboard context help");
                        let _ = ui.button("Next control");
                    });
                },
            )
        }
        let ctx = egui::Context::default();
        crate::preferences::Preferences::default().apply(&ctx);
        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, 0., vec![]);
        frame(&ctx, 0.1, vec![key(egui::Key::Tab, true)]);
        frame(&ctx, 0.2, vec![key(egui::Key::Tab, false)]);
        frame(&ctx, 0.5, vec![]);
        let output = frame(&ctx, 0.6, vec![]);
        let centers = help_centers(&output.shapes, "Keyboard context help");
        assert_eq!(centers.len(), 1);
        assert!(ctx.content_rect().contains(centers[0]));
        let output = frame(&ctx, 0.7, vec![key(egui::Key::Escape, true)]);
        assert!(help_centers(&output.shapes, "Keyboard context help").is_empty());
        let output = frame(&ctx, 1., vec![key(egui::Key::Escape, false)]);
        assert!(help_centers(&output.shapes, "Keyboard context help").is_empty());
        frame(&ctx, 1.1, vec![key(egui::Key::Tab, true)]);
        frame(&ctx, 1.2, vec![key(egui::Key::Tab, false)]);
        let output = frame(&ctx, 1.6, vec![]);
        assert!(help_centers(&output.shapes, "Keyboard context help").is_empty());
    }

    #[test]
    fn action_pulse_is_visible_throughout_its_cycle() {
        let ctx = egui::Context::default();
        crate::preferences::Preferences::default().apply(&ctx);
        assert!((attention_phase(0.) - attention_phase(1.6)).abs() < 0.001);
        assert!(attention_phase(0.8) >= 0.39 && attention_phase(0.8) < 0.41);
    }

    #[test]
    fn keyboard_field_help_takes_priority_over_a_stationary_pointer_on_another_button() {
        fn frame(
            ctx: &egui::Context,
            time: f64,
            events: Vec<egui::Event>,
        ) -> (egui::FullOutput, Response, Response) {
            let mut responses = None;
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440., 240.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut text = String::new();
                        let field = ui
                            .text_edit_singleline(&mut text)
                            .help_on_hover("Keyboard field help");
                        let button = ui
                            .button("Another button")
                            .help_on_hover("Pointer button help");
                        responses = Some((field, button));
                    });
                },
            );
            let (field, button) = responses.unwrap();
            (output, field, button)
        }
        let ctx = egui::Context::default();
        crate::preferences::Preferences::default().apply(&ctx);
        frame(&ctx, 0., vec![]);
        let (_, _, button) = frame(&ctx, 0.1, vec![]);
        frame(
            &ctx,
            0.2,
            vec![egui::Event::PointerMoved(button.rect.center())],
        );
        let key = |pressed| egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, 0.3, vec![key(true)]);
        let (_, field, _) = frame(&ctx, 0.4, vec![key(false)]);
        assert!(field.has_focus());
        frame(&ctx, 0.7, vec![]);
        let (output, _, _) = frame(&ctx, 0.8, vec![]);
        assert_eq!(help_centers(&output.shapes, "Keyboard field help").len(), 1);
        assert!(help_centers(&output.shapes, "Pointer button help").is_empty());
        frame(
            &ctx,
            0.9,
            vec![egui::Event::PointerMoved(button.rect.center())],
        );
        // Let the old tooltip's hit layer disappear before starting the
        // ordinary hover delay on the button it previously covered.
        frame(&ctx, 1., vec![]);
        frame(&ctx, 1.1, vec![]);
        frame(&ctx, 1.5, vec![]);
        let (output, _, _) = frame(&ctx, 1.6, vec![]);
        assert!(help_centers(&output.shapes, "Keyboard field help").is_empty());
        assert_eq!(help_centers(&output.shapes, "Pointer button help").len(), 1);
    }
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
                let left =
                    hover_frame(&ctx, 0.7, Some(egui::pos2(430., 10.)), enabled, field, true).0;
                assert!(
                    help_centers(&left.shapes, label).is_empty(),
                    "Help must close on leaving the control"
                );
                let returned = hover_frame(&ctx, 0.8, Some(pointer), enabled, field, true).0;
                assert!(
                    help_centers(&returned.shapes, label).is_empty(),
                    "Returning starts a fresh hover delay"
                );
            }
        }
    }

    #[test]
    fn tooltip_help_respects_disabled_scroll_clipping_and_restarts_after_scrolling() {
        struct Hit {
            rect: egui::Rect,
            visible: egui::Rect,
            offset: f32,
        }
        fn frame(
            ctx: &egui::Context,
            time: f64,
            pointer: Option<egui::Pos2>,
            enabled: bool,
            offset: f32,
            wheel: bool,
        ) -> (egui::FullOutput, Hit) {
            let mut hit = Hit {
                rect: egui::Rect::NOTHING,
                visible: egui::Rect::NOTHING,
                offset: 0.,
            };
            let mut events: Vec<_> = pointer.into_iter().map(egui::Event::PointerMoved).collect();
            if wheel {
                events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., -160.),
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440., 240.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let scroll = egui::ScrollArea::vertical()
                            .id_salt("clipped-help")
                            .max_height(80.)
                            .max_width(260.)
                            .auto_shrink([false, false])
                            .vertical_scroll_offset(offset)
                            .show(ui, |ui| {
                                ui.add_space(54.);
                                ui.add_enabled_ui(enabled, |ui| {
                                    let response = ui
                                        .add_sized(
                                            [210., 48.],
                                            egui::Button::new("Clipped control"),
                                        )
                                        .help_on_hover("Clipped control help");
                                    hit.rect = response.rect;
                                    hit.visible = response.interact_rect;
                                });
                                ui.add_space(400.);
                            });
                        hit.offset = scroll.state.offset.y;
                    });
                },
            );
            (output, hit)
        }
        for enabled in [true, false] {
            let ctx = egui::Context::default();
            crate::preferences::Preferences::default().apply(&ctx);
            ctx.style_mut(|s| s.interaction.tooltip_delay = 0.25);
            frame(&ctx, 0., None, enabled, 0., false);
            let (_, hit) = frame(&ctx, 0.01, None, enabled, 0., false);
            assert!(hit.visible.height() > 0. && hit.visible.bottom() < hit.rect.bottom());
            let clipped = egui::pos2(hit.rect.center().x, hit.rect.bottom() - 2.);
            assert!(hit.rect.contains(clipped) && !hit.visible.contains(clipped));
            for time in [0.1, 0.5, 0.6] {
                let out = frame(&ctx, time, Some(clipped), enabled, 0., false).0;
                assert!(
                    help_centers(&out.shapes, "Clipped control help").is_empty(),
                    "The clipped portion cannot start a hover timer: enabled={enabled}"
                );
            }
            let visible = hit.visible.center();
            frame(&ctx, 0.7, Some(visible), enabled, 0., false);
            frame(&ctx, 0.8, Some(visible), enabled, 0., false);
            frame(&ctx, 1.1, Some(visible), enabled, 0., false);
            let out = frame(&ctx, 1.2, Some(visible), enabled, 0., false).0;
            assert_eq!(help_centers(&out.shapes, "Clipped control help").len(), 1);
            let (out, moved) = frame(&ctx, 1.3, Some(visible), enabled, 0., true);
            assert!(
                moved.offset > 0.,
                "The fixture must perform a real wheel scroll"
            );
            assert!(help_centers(&out.shapes, "Clipped control help").is_empty());
            for time in [1.6, 1.7, 2.0] {
                let out = frame(&ctx, time, Some(visible), enabled, 200., false).0;
                assert!(help_centers(&out.shapes, "Clipped control help").is_empty());
            }
            frame(&ctx, 2.1, Some(visible), enabled, 0., false);
            let out = frame(&ctx, 2.2, Some(visible), enabled, 0., false).0;
            assert!(
                help_centers(&out.shapes, "Clipped control help").is_empty(),
                "Scrolling back starts a fresh hover delay"
            );
            frame(&ctx, 2.6, Some(visible), enabled, 0., false);
            let out = frame(&ctx, 2.7, Some(visible), enabled, 0., false).0;
            assert_eq!(help_centers(&out.shapes, "Clipped control help").len(), 1);
        }
    }

    #[test]
    fn tooltip_help_does_not_leak_through_a_widget_covering_the_same_layer() {
        fn frame(
            ctx: &egui::Context,
            time: f64,
            pointer: Option<egui::Pos2>,
            enabled: bool,
            covered: bool,
        ) -> (egui::FullOutput, egui::Rect) {
            let mut field = egui::Rect::NOTHING;
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440., 240.),
                    )),
                    events: pointer.into_iter().map(egui::Event::PointerMoved).collect(),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = ui
                            .add_enabled_ui(enabled, |ui| {
                                let mut value = String::new();
                                ui.text_edit_singleline(&mut value)
                                    .help_on_hover("Underlying field help")
                            })
                            .inner;
                        field = response.rect;
                        if covered {
                            let cover = ui
                                .put(
                                    field,
                                    egui::Button::new("Covering control").min_size(field.size()),
                                )
                                .help_on_hover("Covering control help");
                            assert_eq!(response.layer_id, cover.layer_id);
                            assert_ne!(response.id, cover.id);
                            if let Some(pointer) = pointer {
                                assert!(cover.rect.contains(pointer));
                                assert!(cover.interact_rect.contains(pointer));
                                assert!(
                                    cover.contains_pointer() && cover.hovered(),
                                    "The covering button must be the real native click/hover hit"
                                );
                            }
                        }
                    });
                },
            );
            (output, field)
        }
        for enabled in [true, false] {
            let ctx = egui::Context::default();
            crate::preferences::Preferences::default().apply(&ctx);
            ctx.style_mut(|s| s.interaction.tooltip_delay = 0.25);
            frame(&ctx, 0., None, enabled, true);
            let (_, field) = frame(&ctx, 0.01, None, enabled, true);
            frame(&ctx, 0.1, Some(field.center()), enabled, true);
            frame(&ctx, 0.2, Some(field.center()), enabled, true);
            frame(&ctx, 0.6, Some(field.center()), enabled, true);
            let out = frame(&ctx, 0.7, Some(field.center()), enabled, true).0;
            assert!(help_centers(&out.shapes, "Underlying field help").is_empty());
            assert_eq!(help_centers(&out.shapes, "Covering control help").len(), 1);
            frame(&ctx, 0.8, Some(field.center()), enabled, false);
            let out = frame(&ctx, 0.9, Some(field.center()), enabled, false).0;
            assert!(help_centers(&out.shapes, "Underlying field help").is_empty());
            frame(&ctx, 1.3, Some(field.center()), enabled, false);
            let out = frame(&ctx, 1.4, Some(field.center()), enabled, false).0;
            assert_eq!(help_centers(&out.shapes, "Underlying field help").len(), 1);
            assert!(help_centers(&out.shapes, "Covering control help").is_empty());
        }
    }

    #[test]
    fn tooltip_help_prefers_a_text_edit_above_a_button_when_it_owns_click_and_drag() {
        fn frame(
            ctx: &egui::Context,
            time: f64,
            pointer: Option<egui::Pos2>,
        ) -> (egui::FullOutput, egui::Rect) {
            let mut field = egui::Rect::NOTHING;
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440., 240.),
                    )),
                    events: pointer.into_iter().map(egui::Event::PointerMoved).collect(),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let area =
                            egui::Rect::from_min_size(ui.cursor().min, egui::vec2(288., 32.));
                        let button = ui
                            .put(
                                area,
                                egui::Button::new("Button below text edit").min_size(area.size()),
                            )
                            .help_on_hover("Lower button help");
                        let mut value = String::new();
                        let response = ui
                            .put(area, egui::TextEdit::singleline(&mut value))
                            .help_on_hover("Upper text edit help");
                        field = response.rect;
                        assert_eq!(button.layer_id, response.layer_id);
                        assert_ne!(button.id, response.id);
                        if let Some(pointer) = pointer {
                            assert!(button.interact_rect.contains(pointer));
                            assert!(response.interact_rect.contains(pointer));
                            assert!(response.contains_pointer() && response.hovered());
                            assert!(
                                ctx.interaction_snapshot(|s| s.hovered.contains(&response.id)
                                    && !s.hovered.contains(&button.id)),
                                "The upper text edit must own both native click and drag hits"
                            );
                        }
                    });
                },
            );
            (output, field)
        }
        let ctx = egui::Context::default();
        crate::preferences::Preferences::default().apply(&ctx);
        ctx.style_mut(|s| s.interaction.tooltip_delay = 0.25);
        frame(&ctx, 0., None);
        let (_, field) = frame(&ctx, 0.01, None);
        frame(&ctx, 0.1, Some(field.center()));
        frame(&ctx, 0.2, Some(field.center()));
        frame(&ctx, 0.6, Some(field.center()));
        let out = frame(&ctx, 0.7, Some(field.center())).0;
        assert!(help_centers(&out.shapes, "Lower button help").is_empty());
        assert_eq!(help_centers(&out.shapes, "Upper text edit help").len(), 1);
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
    fn tooltip_help_remains_available_inside_an_open_preferences_popup() {
        fn popup_frame(
            ctx: &egui::Context,
            time: f64,
            pointer: Option<egui::Pos2>,
            enabled: bool,
        ) -> (egui::FullOutput, egui::Rect) {
            let mut field = egui::Rect::NOTHING;
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600., 400.),
                    )),
                    events: pointer
                        .map(|p| vec![egui::Event::PointerMoved(p)])
                        .unwrap_or_default(),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let anchor = ui.button("Preferências");
                        egui::Popup::open_id(ctx, egui::Popup::default_response_id(&anchor));
                        egui::Popup::from_response(&anchor)
                            .open_memory(None)
                            .show(|ui| {
                                ui.add_enabled_ui(enabled, |ui| {
                                    let mut value = String::new();
                                    field = ui
                                        .text_edit_singleline(&mut value)
                                        .help_on_hover("Ajuda dentro do menu")
                                        .rect;
                                });
                            });
                    });
                },
            );
            (output, field)
        }
        for enabled in [true, false] {
            let ctx = egui::Context::default();
            crate::preferences::Preferences::default().apply(&ctx);
            ctx.style_mut(|s| s.interaction.tooltip_delay = 0.25);
            popup_frame(&ctx, 0., None, enabled);
            let (_, field) = popup_frame(&ctx, 0.01, None, enabled);
            let mut output = None;
            for time in [0.1, 0.5, 0.6] {
                output = Some(popup_frame(&ctx, time, Some(field.center()), enabled).0);
            }
            assert_eq!(
                help_centers(&output.unwrap().shapes, "Ajuda dentro do menu").len(),
                1,
                "Help hidden inside popup: enabled={enabled}"
            );
            let out = popup_frame(&ctx, 0.7, Some(egui::pos2(590., 390.)), enabled).0;
            assert!(help_centers(&out.shapes, "Ajuda dentro do menu").is_empty());
            popup_frame(&ctx, 0.8, Some(field.center()), enabled);
            let out = popup_frame(&ctx, 0.9, Some(field.center()), enabled).0;
            assert!(
                help_centers(&out.shapes, "Ajuda dentro do menu").is_empty(),
                "Reentering the popup field starts a fresh delay"
            );
            popup_frame(&ctx, 1.3, Some(field.center()), enabled);
            let out = popup_frame(&ctx, 1.4, Some(field.center()), enabled).0;
            assert_eq!(help_centers(&out.shapes, "Ajuda dentro do menu").len(), 1);
        }
    }

    #[test]
    fn tooltip_help_survives_a_real_storage_submenu_and_leave_reenter_cycle() {
        fn frame(
            ctx: &egui::Context,
            time: f64,
            pointer: Option<egui::Pos2>,
            enabled: bool,
        ) -> (egui::FullOutput, egui::Rect, egui::Rect) {
            let (mut submenu, mut field) = (egui::Rect::NOTHING, egui::Rect::NOTHING);
            let output = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600., 400.),
                    )),
                    events: pointer.into_iter().map(egui::Event::PointerMoved).collect(),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let anchor = ui.button("Preferences menu");
                        egui::Popup::open_id(ctx, egui::Popup::default_response_id(&anchor));
                        egui::Popup::menu(&anchor).open_memory(None).show(|ui| {
                            let menu = ui.menu_button("Local storage submenu", |ui| {
                                ui.add_enabled_ui(enabled, |ui| {
                                    let mut value = String::new();
                                    let response = ui
                                        .text_edit_singleline(&mut value)
                                        .help_on_hover("Local storage submenu field help");
                                    assert_eq!(response.layer_id.order, egui::Order::Foreground);
                                    field = response.rect;
                                });
                            });
                            submenu = menu.response.rect;
                        });
                    });
                },
            );
            (output, submenu, field)
        }
        for enabled in [true, false] {
            let ctx = egui::Context::default();
            crate::preferences::Preferences::default().apply(&ctx);
            ctx.style_mut(|s| s.interaction.tooltip_delay = 0.25);
            frame(&ctx, 0., None, enabled);
            let (_, submenu, _) = frame(&ctx, 0.01, None, enabled);
            assert!(submenu.is_positive());
            frame(&ctx, 0.1, Some(submenu.center()), enabled);
            let (_, _, field) = frame(&ctx, 0.2, Some(submenu.center()), enabled);
            assert!(
                field.is_positive(),
                "The real submenu must open before testing its help"
            );
            assert!(egui::Popup::is_any_open(&ctx));
            frame(&ctx, 0.3, Some(field.center()), enabled);
            let out = frame(&ctx, 0.4, Some(field.center()), enabled).0;
            assert!(help_centers(&out.shapes, "Local storage submenu field help").is_empty());
            frame(&ctx, 0.8, Some(field.center()), enabled);
            let out = frame(&ctx, 0.9, Some(field.center()), enabled).0;
            assert_eq!(
                help_centers(&out.shapes, "Local storage submenu field help").len(),
                1,
                "Submenu help hidden: enabled={enabled}"
            );
            let out = frame(&ctx, 1.0, Some(egui::pos2(590., 390.)), enabled).0;
            assert!(help_centers(&out.shapes, "Local storage submenu field help").is_empty());
            frame(&ctx, 1.1, Some(submenu.center()), enabled);
            let (_, _, returned) = frame(&ctx, 1.2, Some(submenu.center()), enabled);
            assert!(returned.is_positive());
            frame(&ctx, 1.3, Some(returned.center()), enabled);
            let out = frame(&ctx, 1.4, Some(returned.center()), enabled).0;
            assert!(
                help_centers(&out.shapes, "Local storage submenu field help").is_empty(),
                "Returning to the submenu starts a fresh delay"
            );
            frame(&ctx, 1.8, Some(returned.center()), enabled);
            let out = frame(&ctx, 1.9, Some(returned.center()), enabled).0;
            assert_eq!(
                help_centers(&out.shapes, "Local storage submenu field help").len(),
                1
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
