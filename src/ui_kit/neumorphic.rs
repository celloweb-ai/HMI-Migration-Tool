//! Soft surfaces around native egui widgets preserve their interaction and accessibility.
use crate::preferences::palette;
use eframe::egui::{
    self, Color32, CornerRadius, Frame, InnerResponse, IntoAtoms, Rect, Response, Shape, Stroke,
    StrokeKind, Ui, Widget,
};

fn surface_shape(rect: Rect, fill: Color32, radius: f32, pressed: bool, enabled: bool) -> Shape {
    let p = palette();
    let radius = CornerRadius::same(radius.round().clamp(0., 255.) as u8);
    egui::epaint::RectShape::new(
        rect,
        radius,
        fill,
        Stroke::new(
            1.0_f32,
            (if pressed { p.control_edge } else { p.border }).gamma_multiply(if enabled {
                1.
            } else {
                0.4
            }),
        ),
        StrokeKind::Inside,
    )
    .into()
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
        surface_shape(response.rect, fill, 6., pressed, response.enabled()),
    );
    if response.has_focus() && response.enabled() {
        ui.painter().rect_stroke(
            response.rect.expand(2.),
            8.,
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
        self.shadow(egui::epaint::Shadow::NONE).show(ui, content)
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
