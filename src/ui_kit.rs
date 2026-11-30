use crate::localization::tr;
use crate::preferences::palette;
use eframe::egui::{self, Color32, Response, RichText, Stroke, StrokeKind, Vec2};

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
        Color32::WHITE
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
