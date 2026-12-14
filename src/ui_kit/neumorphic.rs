//! Soft surfaces around native egui widgets preserve their interaction and accessibility.
use crate::preferences::palette;
use eframe::egui::{
    self, Color32, CornerRadius, Frame, InnerResponse, IntoAtoms, Rect, Response, Shape, Stroke,
    StrokeKind, Ui, Widget,
};

fn shadow(rect: Rect, radius: CornerRadius, light: bool, large: bool, enabled: bool) -> Shape {
    let p = palette();
    let offset = if large { 4 } else { 2 };
    egui::epaint::Shadow {
        offset: if light {
            [-offset, -offset]
        } else {
            [offset, offset]
        },
        blur: if large { 12 } else { 6 },
        spread: 0,
        color: (if light { p.shadow_light } else { p.shadow_dark }).gamma_multiply(if enabled {
            1.0
        } else {
            0.35
        }),
    }
    .as_shape(rect, radius)
    .into()
}

fn surface_shape(rect: Rect, fill: Color32, radius: f32, pressed: bool, enabled: bool) -> Shape {
    let p = palette();
    let radius = CornerRadius::same(radius.round().clamp(0., 255.) as u8);
    let mut shapes = Vec::with_capacity(3);
    if !pressed {
        let large = rect.height() > 70.;
        shapes.push(shadow(rect, radius, true, large, enabled));
        shapes.push(shadow(rect, radius, false, large, enabled));
    }
    shapes.push(
        egui::epaint::RectShape::new(
            rect,
            radius,
            fill,
            Stroke::new(
                0.65_f32,
                p.border.gamma_multiply(if enabled { 0.6 } else { 0.25 }),
            ),
            StrokeKind::Inside,
        )
        .into(),
    );
    Shape::Vec(shapes)
}

fn inset_edges(painter: &egui::Painter, rect: Rect, radius: f32, enabled: bool) {
    let p = palette();
    for band in 0..3 {
        let rect = rect.shrink(0.7 + band as f32);
        let radius = radius.min(rect.height() * 0.5).max(2.);
        let opacity = [0.6, 0.28, 0.1][band] * if enabled { 1. } else { 0.35 };
        let mut upper = vec![egui::pos2(rect.left(), rect.bottom() - radius)];
        for step in 0..=8 {
            let angle = std::f32::consts::PI + step as f32 * std::f32::consts::FRAC_PI_2 / 8.;
            upper.push(egui::pos2(
                rect.left() + radius + radius * angle.cos(),
                rect.top() + radius + radius * angle.sin(),
            ));
        }
        upper.push(egui::pos2(rect.right() - radius, rect.top()));
        let mut lower = vec![egui::pos2(rect.right(), rect.top() + radius)];
        for step in 0..=8 {
            let angle = step as f32 * std::f32::consts::FRAC_PI_2 / 8.;
            lower.push(egui::pos2(
                rect.right() - radius + radius * angle.cos(),
                rect.bottom() - radius + radius * angle.sin(),
            ));
        }
        lower.push(egui::pos2(rect.left() + radius, rect.bottom()));
        painter.add(Shape::line(
            upper,
            Stroke::new(1.0_f32, p.shadow_dark.gamma_multiply(opacity)),
        ));
        painter.add(Shape::line(
            lower,
            Stroke::new(1.0_f32, p.shadow_light.gamma_multiply(opacity)),
        ));
    }
}

pub(super) fn paint_surface(
    painter: &egui::Painter,
    rect: Rect,
    fill: Color32,
    radius: f32,
    pressed: bool,
    enabled: bool,
) {
    painter.add(surface_shape(rect, fill, radius, pressed, enabled));
    if pressed {
        inset_edges(painter, rect, radius, enabled);
    }
}

fn decorate(ui: &Ui, slot: egui::layers::ShapeIdx, response: &Response, inset: bool) {
    if !ui.is_rect_visible(response.rect) {
        return;
    }
    let p = palette();
    let pressed = inset || response.is_pointer_button_down_on();
    let fill = if inset { p.input_bg } else { p.panel };
    ui.painter().set(
        slot,
        surface_shape(response.rect, fill, 10., pressed, response.enabled()),
    );
    if pressed {
        inset_edges(ui.painter(), response.rect, 10., response.enabled());
    }
    if response.has_focus() && response.enabled() {
        ui.painter().rect_stroke(
            response.rect.expand(2.),
            12.,
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
}

pub trait FrameExt {
    fn soft_show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R>;
}
impl FrameExt for Frame {
    fn soft_show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let light = ui.painter().add(Shape::Noop);
        let dark = ui.painter().add(Shape::Noop);
        let mut prepared = self.shadow(egui::epaint::Shadow::NONE).begin(ui);
        let inner = content(&mut prepared.content_ui);
        let rect = prepared.frame.widget_rect(prepared.content_ui.min_rect());
        if ui.is_rect_visible(rect) && prepared.frame.fill.a() > 0 {
            ui.painter().set(
                light,
                shadow(rect, self.corner_radius, true, true, ui.is_enabled()),
            );
            ui.painter().set(
                dark,
                shadow(rect, self.corner_radius, false, true, ui.is_enabled()),
            );
        }
        InnerResponse::new(inner, prepared.end(ui))
    }
}

pub trait NeumorphicUi {
    fn soft_button<'a>(&mut self, text: impl IntoAtoms<'a>) -> Response;
    fn soft_small_button(&mut self, text: impl Into<egui::WidgetText>) -> Response;
    fn soft_selectable_label<'a>(&mut self, selected: bool, text: impl IntoAtoms<'a>) -> Response;
    fn soft_selectable_value<'a, T: PartialEq>(
        &mut self,
        value: &mut T,
        selected: T,
        text: impl IntoAtoms<'a>,
    ) -> Response;
    fn soft_checkbox<'a>(&mut self, value: &'a mut bool, text: impl IntoAtoms<'a>) -> Response;
    fn soft_add(&mut self, widget: impl Widget) -> Response;
    fn soft_add_enabled(&mut self, enabled: bool, widget: impl Widget) -> Response;
    fn soft_input_enabled(&mut self, enabled: bool, widget: impl Widget) -> Response;
    fn soft_add_sized(&mut self, size: impl Into<egui::Vec2>, widget: impl Widget) -> Response;
    fn soft_input_sized(&mut self, size: impl Into<egui::Vec2>, widget: impl Widget) -> Response;
}
impl NeumorphicUi for Ui {
    fn soft_button<'a>(&mut self, text: impl IntoAtoms<'a>) -> Response {
        self.soft_add(egui::Button::new(text))
    }
    fn soft_small_button(&mut self, text: impl Into<egui::WidgetText>) -> Response {
        self.soft_add(
            egui::Button::new(text.into())
                .small()
                .min_size(egui::vec2(26., 26.)),
        )
    }
    fn soft_selectable_label<'a>(&mut self, selected: bool, text: impl IntoAtoms<'a>) -> Response {
        let slot = self.painter().add(Shape::Noop);
        let response = self.selectable_label(selected, text);
        decorate(self, slot, &response, selected);
        response
    }
    fn soft_selectable_value<'a, T: PartialEq>(
        &mut self,
        value: &mut T,
        selected: T,
        text: impl IntoAtoms<'a>,
    ) -> Response {
        let was_selected = *value == selected;
        let slot = self.painter().add(Shape::Noop);
        let response = self.selectable_value(value, selected, text);
        decorate(self, slot, &response, was_selected || response.clicked());
        response
    }
    fn soft_checkbox<'a>(&mut self, value: &'a mut bool, text: impl IntoAtoms<'a>) -> Response {
        let slot = self.painter().add(Shape::Noop);
        let response = self.checkbox(value, text);
        if self.is_rect_visible(response.rect) {
            let icon = Rect::from_min_size(
                egui::pos2(
                    response.rect.left(),
                    response.rect.center().y - self.spacing().icon_width / 2.,
                ),
                egui::vec2(self.spacing().icon_width, self.spacing().icon_width),
            );
            self.painter().set(
                slot,
                surface_shape(icon, palette().input_bg, 5., true, response.enabled()),
            );
            inset_edges(self.painter(), icon, 5., response.enabled());
            self.painter().rect_stroke(
                icon,
                5.,
                Stroke::new(1.0_f32, palette().control_edge),
                StrokeKind::Inside,
            );
        }
        if response.has_focus() && response.enabled() {
            self.painter().rect_stroke(
                response.rect.expand(2.),
                7.,
                Stroke::new(1.5_f32, palette().accent),
                StrokeKind::Outside,
            );
        }
        response
    }
    fn soft_add(&mut self, widget: impl Widget) -> Response {
        let slot = self.painter().add(Shape::Noop);
        let response = self.add(widget);
        decorate(self, slot, &response, false);
        response
    }
    fn soft_add_enabled(&mut self, enabled: bool, widget: impl Widget) -> Response {
        let slot = self.painter().add(Shape::Noop);
        let response = self.add_enabled(enabled, widget);
        decorate(self, slot, &response, false);
        response
    }
    fn soft_input_enabled(&mut self, enabled: bool, widget: impl Widget) -> Response {
        let slot = self.painter().add(Shape::Noop);
        let response = self.add_enabled(enabled, widget);
        decorate(self, slot, &response, true);
        response
    }
    fn soft_add_sized(&mut self, size: impl Into<egui::Vec2>, widget: impl Widget) -> Response {
        let slot = self.painter().add(Shape::Noop);
        let response = self.add_sized(size, widget);
        decorate(self, slot, &response, false);
        response
    }
    fn soft_input_sized(&mut self, size: impl Into<egui::Vec2>, widget: impl Widget) -> Response {
        let slot = self.painter().add(Shape::Noop);
        let response = self.add_sized(size, widget);
        decorate(self, slot, &response, true);
        response
    }
}

pub trait ComboExt {
    fn soft_show_ui<R>(
        self,
        ui: &mut Ui,
        contents: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>>;
}
impl ComboExt for egui::ComboBox {
    fn soft_show_ui<R>(
        self,
        ui: &mut Ui,
        contents: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>> {
        let slot = ui.painter().add(Shape::Noop);
        let response = self.show_ui(ui, contents);
        decorate(ui, slot, &response.response, false);
        response
    }
}

#[cfg(test)]
mod tests;
