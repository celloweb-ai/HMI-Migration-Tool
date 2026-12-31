use super::*;

impl App {
    pub(super) fn canvas(&mut self, ui: &mut egui::Ui, review: bool) {
        let mut sync_activated = false;
        if review {
            let narrow = ui.available_width() < 760.0;
            if narrow {
                ui.heading(tr("Original e normalizada"));
            }
            ui.horizontal_wrapped(|ui| {
                if self.review.workspace.collapsed {
                    let show = ui.soft_button(tr("Mostrar revisão"))
                        .help_on_hover(tr("Abre o estado da tela, as pendências e os detalhes da análise."));
                    if !self.preparation_paused() && !self.review_problems(false).is_empty() {
                        ui_kit::prompt_action(ui, &show);
                    }
                    if show.clicked() { self.review.workspace.collapsed = false; }
                }
                if !narrow {
                    ui.heading(tr("Original e normalizada"));
                    ui.add_space(10.);
                }
                ui.label(
                    RichText::new(tr("Visualização"))
                        .small()
                        .color(palette().muted),
                );
                ui.soft_selectable_value(&mut self.views.comparison, false, tr("Dois painéis"))
                    .help_on_hover(tr("Mostra ORIGINAL e NORMALIZADA lado a lado"));
                ui.soft_selectable_value(&mut self.views.comparison, true, tr("Comparação"))
                    .help_on_hover(tr(
                        "Sobrepõe ORIGINAL e NORMALIZADA com divisória arrastável",
                    ));
                if !self.views.comparison {
                    ui.separator();
                    sync_activated = ui.soft_checkbox(&mut self.views.synced, tr("Sincronizar zoom"))
                        .help_on_hover(tr("Alinha a mesma região do processo nos dois painéis. Use os controles de qualquer imagem para ampliar ou mover as duas; os percentuais podem diferir conforme as dimensões."))
                        .changed() && self.views.synced;
                    ui_kit::help_tip(
                        ui,
                        "Alinha a mesma região do processo nos dois painéis. Os percentuais podem ser diferentes porque a origem e a saída têm dimensões distintas. Use os controles de qualquer imagem para ampliar ou mover as duas.",
                    );
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.heading(tr("Somente a área do processo"));
                ui.add_space(10.);
                ui.label(
                    RichText::new(tr("Arraste na página para recortar apenas o display."))
                        .small()
                        .color(palette().muted),
                );
            });
        }
        if self.preview.inflight {
            ui.label(
                RichText::new(tr(if review && self.ocr_activity().is_some() {
                    "Reconhecendo valores e tags para aplicar a remoção…"
                } else {
                    "Atualizando prévia em alta definição…"
                }))
                .small()
                .color(palette().muted),
            );
        }
        if !self.preview.error.is_empty() && (!review || self.preview.original.is_none()) {
            ui.colored_label(palette().warning, tr(&self.preview.error));
        }
        let Some(original) = self.preview.original.clone() else {
            ui.centered_and_justified(|ui| {
                ui.label(tr("A prévia aparecerá aqui."));
            });
            return;
        };
        if review {
            let Some(normalized) = self.preview.cleaned.clone() else {
                ui.label(tr(
                    if self
                        .selection
                        .focus
                        .is_some_and(|id| self.preparation_pending(id))
                    {
                        "Atualizando comparação da revisão atual…"
                    } else {
                        "Normalização indisponível. Confira a análise."
                    },
                ));
                if !self.preview.error.is_empty() {
                    ui.colored_label(palette().warning, tr(&self.preview.error));
                }
                let view = crate::viewer::show(
                    ui,
                    "preparing-original",
                    &tr("ORIGINAL"),
                    &original,
                    &mut self.views.original,
                    true,
                    false,
                );
                self.original_interaction(ui, &view, true);
                return;
            };
            if self.views.comparison {
                let before = self.preview.comparison_original.clone().unwrap_or(original);
                ui.label(RichText::new(tr("Arraste a divisória para comparar · Arraste a imagem para mover · Ctrl+roda: zoom")).small().color(palette().muted));
                crate::viewer::comparison(
                    ui,
                    &before,
                    &normalized,
                    &mut self.views.comparison_view,
                    &mut self.views.split,
                );
                return;
            }
            ui.columns(2, |columns| {
                let orig_view = crate::viewer::show(
                    &mut columns[0],
                    "original-view",
                    &tr("ORIGINAL"),
                    &original,
                    &mut self.views.original,
                    true,
                    false,
                );
                self.original_interaction(&columns[0], &orig_view, review);
                if orig_view.expand {
                    self.views.expanded = Some(false);
                    self.views.expanded_view.fit();
                }
                if self.views.synced
                    && (sync_activated || orig_view.changed || !self.views.normalized.initialized())
                {
                    self.views.normalized.sync_geometry(
                        &self.views.original,
                        self.preview.geometry.as_ref(),
                        true,
                    );
                }
                let norm_view = crate::viewer::show(
                    &mut columns[1],
                    "normalized-view",
                    &tr("NORMALIZADA"),
                    &normalized,
                    &mut self.views.normalized,
                    true,
                    false,
                );
                if norm_view.expand {
                    self.views.expanded = Some(true);
                    self.views.expanded_view.fit();
                }
                if self.views.synced && norm_view.changed && !orig_view.changed {
                    self.views.original.sync_geometry(
                        &self.views.normalized,
                        self.preview.geometry.as_ref(),
                        false,
                    );
                    columns[1].ctx().request_repaint();
                }
            });
        } else {
            let image = crate::viewer::show(
                ui,
                "crop-view",
                &tr("ORIGINAL"),
                &original,
                &mut self.views.original,
                true,
                true,
            );
            self.original_interaction(ui, &image, review);
            if image.expand {
                self.views.expanded = Some(false);
                self.views.expanded_view.fit();
            }
        }
    }

    pub(super) fn expanded_image(&mut self, ctx: &egui::Context) {
        if self.shell.confirm_close || self.shell.show_about || self.shell.show_help {
            return;
        }
        let Some(normalized) = self.views.expanded else {
            return;
        };
        let Some(texture) = (if normalized {
            self.preview.cleaned.clone()
        } else {
            self.preview.original.clone()
        }) else {
            self.views.expanded = None;
            return;
        };
        egui::Modal::new(egui::Id::new("expanded-image")).show(ctx, |ui| {
            let bounds = ctx.content_rect().size() - Vec2::splat(70.);
            ui.set_width(bounds.x.max(300.));
            ui.set_height(bounds.y.max(240.));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(if normalized {
                        "NORMALIZADA"
                    } else {
                        "ORIGINAL"
                    }))
                    .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.soft_button(tr("Fechar")).clicked() {
                        self.views.expanded = None;
                    }
                });
            });
            let image = crate::viewer::show(
                ui,
                "expanded-view",
                &tr(if normalized {
                    "NORMALIZADA"
                } else {
                    "ORIGINAL"
                }),
                &texture,
                &mut self.views.expanded_view,
                false,
                !normalized && self.flow.step != 2,
            );
            if !normalized {
                self.original_interaction(ui, &image, self.flow.step == 2);
            }
        });
    }

    pub(super) fn cancel_crop_gesture(&mut self) -> bool {
        let dragged = self.crop.drag.take().is_some();
        let resizing = self.crop.resize.take();
        if let Some((_, crop)) = resizing {
            self.invalidate_paint_checks();
            if let Some(page) = self
                .selection
                .focus
                .and_then(|id| self.project.pages.get_mut(id))
            {
                page.crop = crop;
            }
        }
        dragged || resizing.is_some()
    }

    pub(super) fn original_interaction(
        &mut self,
        ui: &egui::Ui,
        image: &crate::viewer::ImageView,
        review: bool,
    ) {
        let (rect, response) = (image.rect, &image.response);
        let Some(i) = self.selection.focus else {
            return;
        };
        let page_crop = self.project.pages[i].crop;
        let painter = ui.painter().with_clip_rect(image.clip.intersect(rect));
        let crop = box_rect(page_crop, rect);
        if page_crop != BoxN::default() {
            let scrim = Color32::from_black_alpha(105);
            let clipped_crop = crop.intersect(rect);
            if clipped_crop.top() > rect.top() {
                painter.rect_filled(
                    Rect::from_min_max(rect.min, Pos2::new(rect.right(), clipped_crop.top())),
                    0.,
                    scrim,
                );
            }
            if clipped_crop.bottom() < rect.bottom() {
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(rect.left(), clipped_crop.bottom()), rect.max),
                    0.,
                    scrim,
                );
            }
            if clipped_crop.left() > rect.left() {
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(rect.left(), clipped_crop.top()),
                        Pos2::new(clipped_crop.left(), clipped_crop.bottom()),
                    ),
                    0.,
                    scrim,
                );
            }
            if clipped_crop.right() < rect.right() {
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(clipped_crop.right(), clipped_crop.top()),
                        Pos2::new(rect.right(), clipped_crop.bottom()),
                    ),
                    0.,
                    scrim,
                );
            }
        }
        painter.rect_stroke(
            crop,
            0.,
            Stroke::new(1.5_f32, palette().accent),
            StrokeKind::Inside,
        );
        if page_crop != BoxN::default() {
            let bracket = 12.0_f32.min(crop.width() * 0.25).min(crop.height() * 0.25);
            let stroke = Stroke::new(3.0_f32, palette().accent);
            if bracket > 2. {
                let (l, r, t, b) = (crop.left(), crop.right(), crop.top(), crop.bottom());
                for (corner, dx, dy) in [
                    (Pos2::new(l, t), bracket, bracket),
                    (Pos2::new(r, t), -bracket, bracket),
                    (Pos2::new(l, b), bracket, -bracket),
                    (Pos2::new(r, b), -bracket, -bracket),
                ] {
                    painter.line_segment([corner, corner + Vec2::new(dx, 0.)], stroke);
                    painter.line_segment([corner, corner + Vec2::new(0., dy)], stroke);
                }
            }
        }
        if review {
            if let Some(target) = self.review.highlighted_bbox {
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Image,
                        true,
                        tr("Imagem original com o elemento em revisão destacado"),
                    )
                });
                let bounds = box_rect(target, rect);
                if bounds.intersects(image.clip) {
                    let visible = Rect::from_center_size(
                        bounds.center(),
                        bounds.size().max(Vec2::splat(14.)),
                    );
                    let alpha = (255. * ui_kit::attention_phase(ui.input(|i| i.time))) as u8;
                    let color = palette().warning;
                    let color =
                        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
                    painter.rect_filled(visible.expand(3.), 3., color.gamma_multiply(0.08));
                    painter.rect_stroke(
                        visible.expand(3.),
                        3.,
                        Stroke::new(3.0_f32, color),
                        StrokeKind::Outside,
                    );
                    ui.ctx().request_repaint_after(Duration::from_millis(80));
                }
            }
            return;
        }
        let handles = crop_handles(crop);
        let hovered = response
            .hover_pos()
            .filter(|p| image.clip.contains(*p))
            .and_then(|pos| {
                handles
                    .iter()
                    .find(|(_, point, _)| pos.distance(*point) <= 10.)
                    .copied()
            });
        for (handle, point, _) in handles {
            let active = self.crop.resize.is_some_and(|(h, _)| h == handle)
                || hovered.is_some_and(|(h, _, _)| h == handle);
            let grip = Rect::from_center_size(point, Vec2::splat(if active { 10. } else { 8. }));
            let p = ui.painter().with_clip_rect(image.clip);
            p.rect_filled(grip, 1.5, Color32::WHITE);
            p.rect_stroke(
                grip,
                1.5,
                Stroke::new(1.5_f32, palette().accent),
                StrokeKind::Inside,
            );
        }
        if image.panning {
            self.crop.drag = None;
            if let Some((_, initial)) = self.crop.resize.take() {
                self.project.pages[i].crop = initial;
            }
            return;
        }
        if response.hovered() && !self.worker.busy {
            ui.ctx()
                .set_cursor_icon(hovered.map_or(egui::CursorIcon::Crosshair, |(_, _, icon)| icon));
        }
        if response.drag_started() && !self.worker.busy {
            if let Some(pos) = response
                .interact_pointer_pos()
                .filter(|p| image.clip.contains(*p))
            {
                if let Some((handle, _, _)) = hovered {
                    self.crop.resize = Some((handle, page_crop));
                    self.crop.drag = None;
                } else {
                    self.crop.drag = Some(pos);
                }
            }
        }
        let released = !response.dragged()
            && !response.drag_stopped()
            && !ui.input(|i| i.pointer.primary_down());
        if released {
            if let Some((_, initial)) = self.crop.resize.take() {
                self.project.pages[i].crop = initial;
            }
            self.crop.drag = None;
        }
        if let Some((handle, initial)) = self.crop.resize {
            if let Some(pos) = response.interact_pointer_pos() {
                let nx = ((pos.x - rect.left()) / rect.width().max(1.)).clamp(0., 1.);
                let ny = ((pos.y - rect.top()) / rect.height().max(1.)).clamp(0., 1.);
                let next = apply_crop_handle(initial, handle, nx, ny);
                if response.dragged() && !self.worker.busy && next.valid() {
                    self.project.pages[i].crop = next;
                    if let Some(original) = &self.preview.original {
                        paint_crop_loupe(ui, image.clip, rect, original, pos, next);
                    }
                } else if response.drag_stopped() {
                    self.crop.resize = None;
                    self.project.pages[i].crop = initial;
                    if !self.worker.busy && next.valid() && next != initial {
                        self.snapshot();
                        self.project.pages[i].set_crop(next);
                        self.review.selected_region = None;
                        self.review.highlighted_bbox = None;
                        self.invalidate();
                    }
                }
            } else if response.drag_stopped() {
                self.crop.resize = None;
                self.project.pages[i].crop = initial;
            }
            return;
        }
        if let (Some(start), Some(end)) = (self.crop.drag, response.interact_pointer_pos()) {
            let preview = Rect::from_two_pos(start, end)
                .intersect(rect)
                .intersect(image.clip);
            if response.dragged() && !self.worker.busy {
                painter.rect_filled(preview, 0., palette().accent.gamma_multiply(0.12));
                painter.rect_stroke(
                    preview,
                    0.,
                    Stroke::new(2.0_f32, palette().accent),
                    StrokeKind::Inside,
                );
                let bounds = BoxN {
                    x: (preview.left() - rect.left()) / rect.width().max(1.),
                    y: (preview.top() - rect.top()) / rect.height().max(1.),
                    w: preview.width() / rect.width().max(1.),
                    h: preview.height() / rect.height().max(1.),
                };
                if let Some(original) = &self.preview.original {
                    paint_crop_loupe(ui, image.clip, rect, original, end, bounds);
                }
            }
            if response.drag_stopped() {
                self.crop.drag = None;
                let bounds = BoxN {
                    x: (preview.left() - rect.left()) / rect.width().max(1.),
                    y: (preview.top() - rect.top()) / rect.height().max(1.),
                    w: preview.width() / rect.width().max(1.),
                    h: preview.height() / rect.height().max(1.),
                };
                if !self.worker.busy && start.distance(end) > 6. && bounds.valid() {
                    self.snapshot();
                    self.project.pages[i].set_crop(bounds);
                    self.review.selected_region = None;
                    self.review.highlighted_bbox = None;
                    self.invalidate();
                }
            }
        }
    }
}

fn crop_handles(crop: Rect) -> [(CropHandle, Pos2, egui::CursorIcon); 8] {
    let cx = (crop.left() + crop.right()) * 0.5;
    let cy = (crop.top() + crop.bottom()) * 0.5;
    [
        (
            CropHandle::Nw,
            crop.left_top(),
            egui::CursorIcon::ResizeNwSe,
        ),
        (
            CropHandle::Ne,
            crop.right_top(),
            egui::CursorIcon::ResizeNeSw,
        ),
        (
            CropHandle::Sw,
            crop.left_bottom(),
            egui::CursorIcon::ResizeNeSw,
        ),
        (
            CropHandle::Se,
            crop.right_bottom(),
            egui::CursorIcon::ResizeNwSe,
        ),
        (
            CropHandle::N,
            Pos2::new(cx, crop.top()),
            egui::CursorIcon::ResizeVertical,
        ),
        (
            CropHandle::S,
            Pos2::new(cx, crop.bottom()),
            egui::CursorIcon::ResizeVertical,
        ),
        (
            CropHandle::W,
            Pos2::new(crop.left(), cy),
            egui::CursorIcon::ResizeHorizontal,
        ),
        (
            CropHandle::E,
            Pos2::new(crop.right(), cy),
            egui::CursorIcon::ResizeHorizontal,
        ),
    ]
}

fn apply_crop_handle(init: BoxN, handle: CropHandle, nx: f32, ny: f32) -> BoxN {
    let min_span = 0.02_f32;
    let mut x0 = init.x;
    let mut y0 = init.y;
    let mut x1 = init.x + init.w;
    let mut y1 = init.y + init.h;
    match handle {
        CropHandle::W | CropHandle::Nw | CropHandle::Sw => {
            x0 = nx.clamp(0., (x1 - min_span).max(0.));
        }
        CropHandle::E | CropHandle::Ne | CropHandle::Se => {
            x1 = nx.clamp((x0 + min_span).min(1.), 1.);
        }
        _ => {}
    }
    match handle {
        CropHandle::N | CropHandle::Nw | CropHandle::Ne => {
            y0 = ny.clamp(0., (y1 - min_span).max(0.));
        }
        CropHandle::S | CropHandle::Sw | CropHandle::Se => {
            y1 = ny.clamp((y0 + min_span).min(1.), 1.);
        }
        _ => {}
    }
    BoxN {
        x: x0,
        y: y0,
        w: (x1 - x0).max(0.001),
        h: (y1 - y0).max(0.001),
    }
}

fn paint_crop_loupe(
    ui: &egui::Ui,
    clip: Rect,
    rect: Rect,
    orig: &TextureHandle,
    pos: Pos2,
    active_box: BoxN,
) {
    let accent = palette().accent;
    let guide_color = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 150);
    let guide_painter = ui.painter().with_clip_rect(clip.intersect(rect));
    guide_painter.line_segment(
        [
            Pos2::new(rect.left(), pos.y),
            Pos2::new(rect.right(), pos.y),
        ],
        Stroke::new(1.0_f32, guide_color),
    );
    guide_painter.line_segment(
        [
            Pos2::new(pos.x, rect.top()),
            Pos2::new(pos.x, rect.bottom()),
        ],
        Stroke::new(1.0_f32, guide_color),
    );

    let loupe_painter = ui.painter().with_clip_rect(clip);
    let loupe_size = 112.0_f32;
    let lx = if pos.x + 18. + loupe_size <= clip.right() {
        pos.x + 18.
    } else {
        (pos.x - 18. - loupe_size).max(clip.left() + 4.)
    };
    let ly = if pos.y + 18. + loupe_size + 26. <= clip.bottom() {
        pos.y + 18.
    } else {
        (pos.y - 18. - loupe_size - 26.).max(clip.top() + 4.)
    };
    let loupe_rect = Rect::from_min_size(Pos2::new(lx, ly), Vec2::splat(loupe_size));

    let img_size = orig.size_vec2();
    let uv_cx = ((pos.x - rect.left()) / rect.width().max(1.)).clamp(0., 1.);
    let uv_cy = ((pos.y - rect.top()) / rect.height().max(1.)).clamp(0., 1.);
    let half_u = (loupe_size / (rect.width().max(1.) * 8.0)).clamp(8. / img_size.x.max(1.), 0.25);
    let half_v = (loupe_size / (rect.height().max(1.) * 8.0)).clamp(8. / img_size.y.max(1.), 0.25);
    let u0 = (uv_cx - half_u).clamp(0., (1. - 2. * half_u).max(0.));
    let v0 = (uv_cy - half_v).clamp(0., (1. - 2. * half_v).max(0.));
    let uv = Rect::from_min_max(
        Pos2::new(u0, v0),
        Pos2::new((u0 + 2. * half_u).min(1.), (v0 + 2. * half_v).min(1.)),
    );

    loupe_painter.rect_filled(loupe_rect, 6., palette().canvas);
    loupe_painter.image(orig.id(), loupe_rect, uv, Color32::WHITE);
    let c = loupe_rect.center();
    loupe_painter.line_segment(
        [
            Pos2::new(loupe_rect.left(), c.y),
            Pos2::new(loupe_rect.right(), c.y),
        ],
        Stroke::new(1.0_f32, guide_color),
    );
    loupe_painter.line_segment(
        [
            Pos2::new(c.x, loupe_rect.top()),
            Pos2::new(c.x, loupe_rect.bottom()),
        ],
        Stroke::new(1.0_f32, guide_color),
    );
    loupe_painter.rect_stroke(
        loupe_rect,
        6.,
        Stroke::new(2.0_f32, accent),
        StrokeKind::Outside,
    );

    let px_x = (active_box.x * img_size.x).round() as i32;
    let px_y = (active_box.y * img_size.y).round() as i32;
    let px_w = (active_box.w * img_size.x).round() as i32;
    let px_h = (active_box.h * img_size.y).round() as i32;
    let hud = format!("{px_x}, {px_y} · {px_w}×{px_h} px");
    let galley = loupe_painter.layout_no_wrap(hud, egui::FontId::monospace(11.), Color32::WHITE);
    let hud_rect = Rect::from_min_size(
        Pos2::new(loupe_rect.left(), loupe_rect.bottom() + 4.),
        Vec2::new(
            (galley.size().x + 12.).max(loupe_size),
            galley.size().y + 6.,
        ),
    );
    loupe_painter.rect_filled(hud_rect, 4., Color32::from_black_alpha(200));
    loupe_painter.galley(hud_rect.min + Vec2::new(6., 3.), galley, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlocked_edge_handles_only_move_their_own_edge() {
        let init = BoxN {
            x: 0.1,
            y: 0.2,
            w: 0.4,
            h: 0.3,
        };
        let b = apply_crop_handle(init, CropHandle::E, 0.8, 0.9);
        assert!((b.x - init.x).abs() < 1e-6 && (b.y - init.y).abs() < 1e-6);
        assert!((b.h - init.h).abs() < 1e-6);
        assert!((b.w - 0.7).abs() < 1e-5);
    }
}
