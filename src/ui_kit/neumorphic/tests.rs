use super::*;
use crate::preferences::{Preferences, Theme};

#[derive(Default)]
struct State {
    clicks: usize,
    checked: bool,
    selected: usize,
    value: f32,
}

struct Controls {
    button: Response,
    disabled: Response,
    checkbox: Response,
    selection: Response,
    slider: Response,
}

fn frame(ctx: &egui::Context, state: &mut State, events: Vec<egui::Event>) -> Controls {
    let mut controls = None;
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(520., 400.),
            )),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                Frame::new()
                    .fill(palette().panel)
                    .inner_margin(16.)
                    .soft_show(ui, |ui| {
                        let button = ui.soft_button("Action");
                        if button.clicked() {
                            state.clicks += 1;
                        }
                        let disabled = ui.soft_add_enabled(false, egui::Button::new("Unavailable"));
                        let checkbox = ui.soft_checkbox(&mut state.checked, "Option");
                        let selection =
                            ui.soft_selectable_value(&mut state.selected, 1, "Selection");
                        let slider =
                            super::super::gradient_slider(ui, &mut state.value, 0.0..=100.0, 1.0);
                        controls = Some(Controls {
                            button,
                            disabled,
                            checkbox,
                            selection,
                            slider,
                        });
                    });
            });
        },
    );
    controls.unwrap()
}

fn key(key: egui::Key, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn native_keyboard_activation_and_disabled_controls_are_preserved() {
    for theme in [Theme::Light, Theme::Dark] {
        let ctx = egui::Context::default();
        Preferences {
            theme,
            ..Default::default()
        }
        .apply(&ctx);
        let mut state = State::default();
        let controls = frame(&ctx, &mut state, vec![]);
        ctx.memory_mut(|memory| memory.request_focus(controls.button.id));
        let controls = frame(&ctx, &mut state, vec![key(egui::Key::Space, true)]);
        assert!(controls.button.clicked());
        assert_eq!(state.clicks, 1);
        let controls = frame(&ctx, &mut state, vec![key(egui::Key::Space, false)]);
        ctx.memory_mut(|memory| memory.request_focus(controls.disabled.id));
        let controls = frame(&ctx, &mut state, vec![key(egui::Key::Enter, true)]);
        assert!(!controls.disabled.enabled());
        assert!(!controls.disabled.clicked());
        assert_eq!(state.clicks, 1);
    }
}

#[test]
fn checkboxes_selections_and_sliders_keep_native_focus_and_changed_events() {
    let ctx = egui::Context::default();
    Preferences::default().apply(&ctx);
    let mut state = State {
        value: 40.,
        ..Default::default()
    };
    let controls = frame(&ctx, &mut state, vec![]);
    ctx.memory_mut(|memory| memory.request_focus(controls.checkbox.id));
    let controls = frame(&ctx, &mut state, vec![key(egui::Key::Space, true)]);
    assert!(state.checked && controls.checkbox.changed());
    let controls = frame(&ctx, &mut state, vec![key(egui::Key::Space, false)]);
    ctx.memory_mut(|memory| memory.request_focus(controls.selection.id));
    let controls = frame(&ctx, &mut state, vec![key(egui::Key::Enter, true)]);
    assert_eq!(state.selected, 1);
    assert!(controls.selection.changed());
    let controls = frame(&ctx, &mut state, vec![key(egui::Key::Enter, false)]);
    ctx.memory_mut(|memory| memory.request_focus(controls.slider.id));
    let controls = frame(&ctx, &mut state, vec![key(egui::Key::ArrowRight, true)]);
    assert!(state.value > 40. && controls.slider.changed());
    assert!(controls.slider.has_focus());
    state.value = 100.;
    let _ = frame(&ctx, &mut state, vec![key(egui::Key::ArrowRight, false)]);
    let _ = frame(&ctx, &mut state, vec![key(egui::Key::ArrowRight, true)]);
    assert_eq!(state.value, 100.);
}

#[test]
fn theme_foregrounds_have_readable_contrast_and_controls_have_visible_edges() {
    fn luminance(color: Color32) -> f32 {
        let linear = |v: u8| {
            let v = f32::from(v) / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
    }
    let ratio = |a: Color32, b: Color32| {
        let a = luminance(a);
        let b = luminance(b);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    };
    let ctx = egui::Context::default();
    for theme in [Theme::Light, Theme::Dark] {
        Preferences {
            theme,
            ..Default::default()
        }
        .apply(&ctx);
        let p = palette();
        for text in [
            p.text,
            p.muted,
            p.accent,
            p.accent_alt,
            p.emerald,
            p.amber,
            p.violet,
        ] {
            for surface in [p.panel, p.subtle] {
                assert!(
                    ratio(text, surface) >= 4.5,
                    "Unreadable text in {theme:?}: {text:?}"
                );
            }
        }
        assert!(ratio(p.control_edge, p.input_bg) >= 3.0);
        assert!(ratio(p.accent, p.background) >= 3.0);
    }
}
