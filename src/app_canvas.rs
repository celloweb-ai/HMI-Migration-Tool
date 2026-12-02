use super::*;

impl App {
    pub(super) fn canvas(&mut self, ui: &mut egui::Ui, review: bool) {
        if review {
            let narrow = ui.available_width() < 760.0;
            if narrow {
                ui.heading(tr("Original e normalizada"));
            }
            ui.horizontal_wrapped(|ui| {
                if !narrow {
                    ui.heading(tr("Original e normalizada"));
                    ui.add_space(10.);
                }
                ui.label(
                    RichText::new(tr("Visualização"))
                        .small()
                        .color(palette().muted),
                );
                ui.selectable_value(&mut self.review_comparison, false, tr("Dois painéis"))
                    .on_hover_text(tr("Mostra ORIGINAL e NORMALIZADA lado a lado"));
                ui.selectable_value(&mut self.review_comparison, true, tr("Comparação"))
                    .on_hover_text(tr(
                        "Sobrepõe ORIGINAL e NORMALIZADA com divisória arrastável",
                    ));
                if !self.review_comparison {
                    ui.separator();
                    ui.checkbox(&mut self.sync_views, tr("Sincronizar zoom"));
                    ui_kit::help_tip(
                        ui,
                        "Mantém o mesmo nível de zoom e enquadramento entre ORIGINAL e NORMALIZADA",
                    );
                }
            });
            if self.review_comparison {
                ui.horizontal(|ui| {
                    ui.spacing_mut().slider_width = 180.;
                    ui.label(RichText::new(tr("ORIGINAL")).small().strong());
                    ui.add(
                        egui::Slider::new(&mut self.comparison_split, 0.0..=1.0).show_value(false),
                    );
                    ui.label(RichText::new(tr("NORMALIZADA")).small().strong());
                    ui.label(
                        RichText::new(format!("{:.0}%", self.comparison_split * 100.))
                            .small()
                            .color(palette().muted),
                    );
                });
            }
            if let Some(i) = self.focus {
                let rows = export::tags(&self.pages[i]);
                egui::CollapsingHeader::new(tr(format!(
                    "Tags originais · {} ocorrências",
                    rows.len()
                )))
                .default_open(false)
                .show(ui, |ui| {
                    egui::ScrollArea::both()
                        .id_salt("tag-table")
                        .max_height(112.)
                        .show(ui, |ui| {
                            egui::Grid::new("original-tags")
                                .striped(true)
                                .min_col_width(110.)
                                .show(ui, |ui| {
                                    for label in
                                        ["Tag", "Unidade", "Valor original", "X / Y original"]
                                    {
                                        ui.label(RichText::new(tr(label)).strong());
                                    }
                                    ui.end_row();
                                    for row in rows {
                                        if ui.selectable_label(false, &row.tag).clicked() {
                                            let bbox = BoxN {
                                                x: row.x,
                                                y: row.y,
                                                w: row.w,
                                                h: row.h,
                                            };
                                            self.highlighted_bbox = Some(bbox);
                                            let tag_idx =
                                                self.pages[i].regions.iter().position(|r| {
                                                    r.kind == Kind::Tag && r.rect == bbox
                                                });
                                            self.selected_region = tag_idx.or_else(|| {
                                                let wanted = crate::ocr::normalize_tag(&row.tag);
                                                self.pages[i].regions.iter().position(|r| {
                                                    wanted.is_some()
                                                        && r.kind == Kind::Tag
                                                        && crate::ocr::normalize_tag(&r.text)
                                                            == wanted
                                                })
                                            });
                                            self.original_view.focus_on(Vec2::new(
                                                bbox.x + bbox.w / 2.,
                                                bbox.y + bbox.h / 2.,
                                            ));
                                            let local_b = bbox.local(self.pages[i].crop);
                                            self.normalized_view.focus_on(Vec2::new(
                                                local_b.x + local_b.w / 2.,
                                                local_b.y + local_b.h / 2.,
                                            ));
                                            self.comparison_view.focus_on(Vec2::new(
                                                local_b.x + local_b.w / 2.,
                                                local_b.y + local_b.h / 2.,
                                            ));
                                        }
                                        ui.label(&row.unit);
                                        ui.label(&row.value);
                                        ui.label(format!("{:.3} / {:.3}", row.x, row.y));
                                        ui.end_row();
                                    }
                                });
                        });
                });
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.heading(tr("Somente a área do processo"));
                ui.add_space(10.);
                ui.label(
                    RichText::new(tr(if self.draw.is_some() {
                        "Arraste sobre um valor ou área para marcar. Clique em uma caixa para editar."
                    } else {
                        "Arraste na página para recortar apenas o display."
                    }))
                    .small()
                    .color(palette().muted),
                );
            });
        }
        if self.preview_inflight {
            ui.label(
                RichText::new(tr(
                    if review && self.focus.is_some_and(|i| !self.pages[i].analyzed) {
                        "Reconhecendo valores e tags para aplicar a remoção…"
                    } else {
                        "Atualizando prévia em alta definição…"
                    },
                ))
                .small()
                .color(palette().muted),
            );
        }
        if !self.preview_error.is_empty() {
            ui.colored_label(palette().warning, tr(&self.preview_error));
        }
        let Some(original) = self.original.clone() else {
            ui.centered_and_justified(|ui| {
                ui.label(tr("A prévia aparecerá aqui."));
            });
            return;
        };
        if review {
            let normalized = self.cleaned.clone().unwrap_or(original.clone());
            if self.review_comparison {
                let before = self.comparison_original.clone().unwrap_or(original);
                let mut image = crate::viewer::comparison(
                    ui,
                    &before,
                    &normalized,
                    &mut self.comparison_view,
                    &mut self.comparison_split,
                );
                image.clip = image.clip.intersect(Rect::from_min_max(
                    image.rect.min,
                    Pos2::new(
                        image.rect.left() + self.comparison_split * image.rect.width(),
                        image.rect.bottom(),
                    ),
                ));
                let frame = self.focus.map(|i| self.pages[i].crop).unwrap_or_default();
                self.original_interaction_in(ui, &image, review, frame);
                return;
            }
            ui.columns(2, |columns| {
                let orig_view = crate::viewer::show(
                    &mut columns[0],
                    "original-view",
                    &tr("ORIGINAL"),
                    &original,
                    &mut self.original_view,
                    true,
                    true,
                );
                self.original_interaction(&columns[0], &orig_view, review);
                if orig_view.expand {
                    self.expanded = Some(false);
                    self.expanded_view.fit();
                }
                let norm_view = crate::viewer::show(
                    &mut columns[1],
                    "normalized-view",
                    &tr("NORMALIZADA"),
                    &normalized,
                    &mut self.normalized_view,
                    true,
                    false,
                );
                if norm_view.expand {
                    self.expanded = Some(true);
                    self.expanded_view.fit();
                }
                if self.sync_views {
                    if orig_view.changed {
                        self.normalized_view.sync_from(&self.original_view);
                    } else if norm_view.changed {
                        self.original_view.sync_from(&self.normalized_view);
                    }
                }
            });
        } else {
            let image = crate::viewer::show(
                ui,
                "crop-view",
                &tr("ORIGINAL"),
                &original,
                &mut self.original_view,
                true,
                true,
            );
            self.original_interaction(ui, &image, review);
            if image.expand {
                self.expanded = Some(false);
                self.expanded_view.fit();
            }
        }
    }

    pub(super) fn expanded_image(&mut self, ctx: &egui::Context) {
        let Some(normalized) = self.expanded else {
            return;
        };
        let Some(texture) = (if normalized {
            self.cleaned.clone()
        } else {
            self.original.clone()
        }) else {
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
                    if ui.button(tr("Fechar")).clicked() {
                        self.expanded = None;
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
                &mut self.expanded_view,
                false,
                !normalized,
            );
            if !normalized {
                self.original_interaction(ui, &image, self.step == 2);
            }
        });
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.expanded = None;
        }
    }

    pub(super) fn original_interaction(
        &mut self,
        ui: &egui::Ui,
        image: &crate::viewer::ImageView,
        review: bool,
    ) {
        self.original_interaction_in(ui, image, review, BoxN::default());
    }

    pub(super) fn original_interaction_in(
        &mut self,
        ui: &egui::Ui,
        image: &crate::viewer::ImageView,
        review: bool,
        frame: BoxN,
    ) {
        let (rect, response) = (image.rect, &image.response);
        let Some(i) = self.focus else {
            return;
        };
        let page = self.pages[i].clone();
        let painter = ui.painter().with_clip_rect(image.clip.intersect(rect));
        let crop = box_rect(page.crop.local(frame), rect);
        if page.crop != BoxN::default() && frame == BoxN::default() {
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
        if page.crop != BoxN::default() && frame == BoxN::default() {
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
        let hover_norm = response
            .hover_pos()
            .filter(|p| image.clip.contains(*p) && rect.contains(*p))
            .map(|position| {
                (
                    frame.x
                        + ((position.x - rect.left()) / rect.width().max(1.)).clamp(0., 1.)
                            * frame.w,
                    frame.y
                        + ((position.y - rect.top()) / rect.height().max(1.)).clamp(0., 1.)
                            * frame.h,
                )
            });
        let hovered_region = if self.show_boxes {
            hover_norm.and_then(|(x, y)| {
                page.regions
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        (review || matches!(r.kind, Kind::Value | Kind::Protect))
                            && r.rect.contains(x, y)
                    })
                    .min_by(|(_, a), (_, b)| {
                        (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h))
                    })
                    .map(|(j, _)| j)
            })
        } else {
            None
        };
        if self.show_boxes {
            for (j, region) in page.regions.iter().enumerate() {
                if !review && !matches!(region.kind, Kind::Value | Kind::Protect) {
                    continue;
                }
                let color = if matches!(region.kind, Kind::Value | Kind::Status) && !region.remove {
                    kind_color(Kind::Protect)
                } else {
                    kind_color(region.kind)
                };
                let bounds = box_rect(region.rect.local(frame), rect);
                if bounds.intersects(rect) {
                    let is_selected = self.selected_region == Some(j);
                    let is_hovered = hovered_region == Some(j);
                    if is_selected {
                        painter.rect_filled(bounds, 1., color.gamma_multiply(0.16));
                    }
                    painter.rect_stroke(
                        bounds,
                        1.,
                        Stroke::new(
                            if is_selected {
                                3.0_f32
                            } else if is_hovered {
                                2.0_f32
                            } else {
                                1.0_f32
                            },
                            color,
                        ),
                        StrokeKind::Inside,
                    );
                }
            }
        }
        if let Some(hl) = self.highlighted_bbox {
            let bounds = box_rect(hl.local(frame), rect);
            if bounds.intersects(rect) {
                let expanded = bounds.expand(3.);
                painter.rect_stroke(
                    expanded,
                    2.,
                    Stroke::new(3.0_f32, palette().warning),
                    StrokeKind::Outside,
                );
                painter.rect_stroke(
                    bounds,
                    1.,
                    Stroke::new(2.0_f32, palette().accent),
                    StrokeKind::Inside,
                );
            }
        }
        let cropping_mode = !review && self.draw.is_none() && frame == BoxN::default();
        let handles = crop_handles(crop);
        let hovered_handle = if cropping_mode && !self.busy {
            response
                .hover_pos()
                .filter(|p| image.clip.contains(*p))
                .and_then(|pos| {
                    handles
                        .iter()
                        .find(|(_, hp, _)| pos.distance(*hp) <= 10.0)
                        .map(|(h, _, icon)| (*h, *icon))
                })
        } else {
            None
        };
        if cropping_mode {
            let grip_painter = ui.painter().with_clip_rect(image.clip);
            for (h, hp, _) in handles {
                let active_h = self.crop_drag.is_some_and(|(dh, _)| dh == h)
                    || hovered_handle.is_some_and(|(hh, _)| hh == h);
                let size = if active_h { 10.0 } else { 8.0 };
                let grip = Rect::from_center_size(hp, Vec2::splat(size));
                grip_painter.rect_filled(grip, 1.5, Color32::WHITE);
                grip_painter.rect_stroke(
                    grip,
                    1.5,
                    Stroke::new(if active_h { 2.0_f32 } else { 1.5_f32 }, palette().accent),
                    StrokeKind::Outside,
                );
            }
        }
        if response.hovered() && !image.panning && !self.busy {
            if let Some((dh, _)) = self.crop_drag {
                let (_, _, icon) = handles
                    .iter()
                    .find(|(h, _, _)| *h == dh)
                    .copied()
                    .unwrap_or((dh, Pos2::ZERO, egui::CursorIcon::Crosshair));
                ui.ctx().set_cursor_icon(icon);
            } else if let Some((_, icon)) = hovered_handle {
                ui.ctx().set_cursor_icon(icon);
            } else if self.eyedropper || self.draw.is_some() || (!review && self.draw.is_none()) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            } else if hovered_region.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        if let Some(j) = hovered_region {
            if !image.panning && self.drag.is_none() && self.crop_drag.is_none() {
                let region = &page.regions[j];
                response.clone().on_hover_ui(|ui| {
                    ui.label(RichText::new(tr(region.kind.name())).strong());
                    if !region.text.is_empty() {
                        ui.label(&region.text);
                    }
                    if region.kind == Kind::Value {
                        let status = if !region.numeric_only && region.remove {
                            "Sem confirmação numérica — clique para editar"
                        } else if region.remove {
                            "Marcado para remover"
                        } else if region.numeric_only {
                            "Aguardando revisão — clique para editar"
                        } else {
                            "Preservado"
                        };
                        ui.label(RichText::new(tr(status)).small().color(
                            if !region.numeric_only && region.remove {
                                palette().warning
                            } else {
                                palette().muted
                            },
                        ));
                    } else if region.kind == Kind::Status {
                        let status = if region.remove && self.settings.remove_dynamic_status {
                            "Status dinâmico (removido)"
                        } else {
                            "Status preservado"
                        };
                        ui.label(RichText::new(tr(status)).small().color(palette().muted));
                    } else if region.kind == Kind::Unit {
                        let status = if self.settings.remove_units {
                            "Unidade (removida)"
                        } else {
                            "Unidade (preservada)"
                        };
                        ui.label(RichText::new(tr(status)).small().color(palette().muted));
                    }
                });
            }
        }
        if image.panning {
            self.drag = None;
            if let Some((_, init)) = self.crop_drag.take() {
                self.pages[i].crop = init;
            }
            return;
        }
        if response.drag_started() && !self.busy {
            if let Some(pos) = response
                .interact_pointer_pos()
                .filter(|p| image.clip.contains(*p))
            {
                if cropping_mode {
                    if let Some((h, _, _)) =
                        handles.iter().find(|(_, hp, _)| pos.distance(*hp) <= 10.0)
                    {
                        self.crop_drag = Some((*h, page.crop));
                        self.drag = None;
                    } else {
                        self.drag = Some(pos);
                    }
                } else if self.draw.is_some() {
                    self.drag = Some(pos);
                } else {
                    self.drag = None;
                }
            }
        }
        if self.crop_drag.is_some()
            && !response.dragged()
            && !response.drag_stopped()
            && !ui.input(|input| input.pointer.primary_down())
        {
            // The drag ended without a release event reaching us (window focus loss, etc.):
            // restore the crop so the canvas never stays frozen in drag mode.
            if let Some((_, init)) = self.crop_drag.take() {
                self.pages[i].crop = init;
            }
        }
        if let Some((handle, init)) = self.crop_drag {
            if let Some(pos) = response.interact_pointer_pos() {
                let nx = ((pos.x - rect.left()) / rect.width().max(1.)).clamp(0., 1.);
                let ny = ((pos.y - rect.top()) / rect.height().max(1.)).clamp(0., 1.);
                let img_aspect = self
                    .original
                    .as_ref()
                    .map(|t| t.size_vec2().x / t.size_vec2().y.max(1.))
                    .unwrap_or(16. / 9.);
                let next = apply_crop_handle(init, handle, nx, ny, self.lock_aspect, img_aspect);
                if next.valid() {
                    if response.dragged() && !self.busy {
                        self.pages[i].crop = next;
                        if let Some(orig) = &self.original {
                            paint_crop_loupe(ui, image.clip, rect, orig, pos, next);
                        }
                    } else if response.drag_stopped() && !self.busy {
                        self.crop_drag = None;
                        self.pages[i].crop = init;
                        if next != init {
                            self.snapshot();
                            self.pages[i].set_crop(next);
                            self.selected_region = None;
                            self.highlighted_bbox = None;
                            self.invalidate();
                        }
                    } else if response.drag_stopped() {
                        self.crop_drag = None;
                        self.pages[i].crop = init;
                    }
                } else if response.drag_stopped() {
                    self.crop_drag = None;
                    self.pages[i].crop = init;
                }
            } else if response.drag_stopped() {
                self.crop_drag = None;
                self.pages[i].crop = init;
            }
            return;
        }
        if let (Some(start), Some(end)) = (self.drag, response.interact_pointer_pos()) {
            if response.dragged() && !self.busy {
                let preview = Rect::from_two_pos(start, end).intersect(rect);
                let accent = palette().accent;
                painter.rect_filled(
                    preview,
                    0.,
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28),
                );
                painter.rect_stroke(
                    preview,
                    0.,
                    Stroke::new(2.0_f32, accent),
                    StrokeKind::Inside,
                );
                if cropping_mode {
                    let b = BoxN {
                        x: ((preview.left() - rect.left()) / rect.width().max(1.)).clamp(0., 1.),
                        y: ((preview.top() - rect.top()) / rect.height().max(1.)).clamp(0., 1.),
                        w: (preview.width() / rect.width().max(1.)).clamp(0., 1.),
                        h: (preview.height() / rect.height().max(1.)).clamp(0., 1.),
                    };
                    if let Some(orig) = &self.original {
                        paint_crop_loupe(ui, image.clip, rect, orig, end, b);
                    }
                }
            }
        }
        if response.drag_stopped() && !self.busy {
            if let (Some(start), Some(end)) = (self.drag.take(), response.interact_pointer_pos()) {
                if start.distance(end) > 6. {
                    let selected = Rect::from_two_pos(start, end)
                        .intersect(rect)
                        .intersect(image.clip);
                    let mut b = BoxN {
                        x: (selected.left() - rect.left()) / rect.width().max(1.),
                        y: (selected.top() - rect.top()) / rect.height().max(1.),
                        w: selected.width() / rect.width().max(1.),
                        h: selected.height() / rect.height().max(1.),
                    };
                    let cropping = !review && self.draw.is_none();
                    if cropping && self.lock_aspect {
                        if let Some(original) = self.original.as_ref() {
                            let size = original.size_vec2();
                            b.h = b.w * size.x / size.y.max(1.) * 9. / 16.;
                            if b.y + b.h > 1. {
                                b.h = 1. - b.y;
                                b.w = b.h * size.y / size.x.max(1.) * 16. / 9.;
                            }
                        }
                    }
                    if b.valid() {
                        if cropping {
                            self.snapshot();
                            self.pages[i].set_crop(b);
                            self.selected_region = None;
                            self.highlighted_bbox = None;
                            self.invalidate();
                        } else if let Some(kind) = self.draw {
                            self.snapshot();
                            let global_rect = b.global(frame);
                            if kind == Kind::Value {
                                let matched =
                                    self.pages[i].match_manual_value_area(global_rect, true);
                                if matched > 0 {
                                    self.selected_region = self.pages[i]
                                        .regions
                                        .iter()
                                        .position(|r| {
                                            r.kind == Kind::Value
                                                && r.numeric_only
                                                && (global_rect.contains_center(r.rect)
                                                    || r.rect.contains_center(global_rect))
                                        })
                                        .or_else(|| self.pages[i].regions.len().checked_sub(1));
                                    self.scroll_to_region_editor = true;
                                    self.set_notice(
                                        tr(format!(
                                            "Área resolvida em {} valor(es) numérico(s) do OCR.",
                                            matched
                                        )),
                                        NoticeKind::Success,
                                    );
                                } else {
                                    let existing_idx = self.pages[i].regions.iter().position(|r| {
                                        crate::numeric::parse_numeric_reading(&r.text).is_some()
                                            && (global_rect.contains_center(r.rect)
                                                || r.rect.contains_center(global_rect)
                                                || global_rect.iou(r.rect) >= 0.35)
                                    });
                                    let promoted = if let Some(idx) = existing_idx {
                                        let r = &self.pages[i].regions[idx];
                                        let parsed =
                                            crate::numeric::parse_numeric_reading(&r.text).unwrap();
                                        if parsed.has_unit_suffix {
                                            if let (Some(pixels), Some(unit_str)) =
                                                (&self.pixels, parsed.unit_suffix.clone())
                                            {
                                                let num_c = parsed
                                                    .numeric_text
                                                    .chars()
                                                    .filter(|c| !c.is_whitespace())
                                                    .count();
                                                let unit_c = unit_str
                                                    .chars()
                                                    .filter(|c| !c.is_whitespace())
                                                    .count();
                                                if let Some((nb, ub)) =
                                                    crate::processing::split_number_unit_by_ink_projection(
                                                        pixels, r.rect, num_c, unit_c,
                                                    )
                                                {
                                                    let reg = &mut self.pages[i].regions[idx];
                                                    reg.kind = Kind::Value;
                                                    reg.text = parsed.numeric_text;
                                                    reg.rect = nb;
                                                    reg.number_bbox = Some(nb);
                                                    reg.numeric_only = true;
                                                    reg.remove = true;
                                                    reg.manual = true;
                                                    self.pages[i].regions.push(Region {
                                                        manual: true,
                                                        remove: false,
                                                        numeric_only: false,
                                                        number_bbox: None,
                                                        confidence: None,
                                                        engines_agreed: false,
                                                        text: unit_str,
                                                        rect: ub,
                                                        kind: Kind::Unit,
                                                    });
                                                    self.selected_region = Some(idx);
                                                    self.scroll_to_region_editor = true;
                                                    true
                                                } else {
                                                    false
                                                }
                                            } else {
                                                false
                                            }
                                        } else {
                                            let reg = &mut self.pages[i].regions[idx];
                                            let rect = reg.rect;
                                            reg.kind = Kind::Value;
                                            reg.text = parsed.numeric_text;
                                            reg.number_bbox = Some(rect);
                                            reg.numeric_only = true;
                                            reg.remove = true;
                                            reg.manual = true;
                                            self.selected_region = Some(idx);
                                            self.scroll_to_region_editor = true;
                                            true
                                        }
                                    } else {
                                        false
                                    };
                                    if promoted {
                                        self.set_notice(
                                            tr("Região confirmada como valor numérico para remoção."),
                                            NoticeKind::Success,
                                        );
                                    } else if let Some((num_txt, nb, opt_unit)) =
                                        self.pixels.as_ref().and_then(|px| {
                                            crate::ocr::recognize_manual_value_patch(
                                                px,
                                                global_rect,
                                            )
                                        })
                                    {
                                        self.pages[i].regions.push(Region {
                                            manual: true,
                                            remove: true,
                                            numeric_only: true,
                                            number_bbox: Some(nb),
                                            confidence: None,
                                            engines_agreed: false,
                                            text: num_txt,
                                            rect: nb,
                                            kind: Kind::Value,
                                        });
                                        let new_idx = self.pages[i].regions.len() - 1;
                                        if let Some((unit_txt, ub)) = opt_unit {
                                            self.pages[i].regions.push(Region {
                                                manual: true,
                                                remove: false,
                                                numeric_only: false,
                                                number_bbox: None,
                                                confidence: None,
                                                engines_agreed: false,
                                                text: unit_txt,
                                                rect: ub,
                                                kind: Kind::Unit,
                                            });
                                        }
                                        self.selected_region = Some(new_idx);
                                        self.scroll_to_region_editor = true;
                                        self.set_notice(
                                            tr("Área confirmada por OCR local e marcada para remoção."),
                                            NoticeKind::Success,
                                        );
                                    } else {
                                        self.pages[i].regions.push(Region {
                                            manual: true,
                                            remove: true,
                                            numeric_only: false,
                                            number_bbox: None,
                                            confidence: None,
                                            engines_agreed: false,
                                            text: String::new(),
                                            rect: global_rect,
                                            kind: Kind::Value,
                                        });
                                        self.selected_region =
                                            Some(self.pages[i].regions.len() - 1);
                                        self.scroll_to_region_editor = true;
                                        self.set_notice(
                                            tr("Área manual sem confirmação numérica: execute o OCR ou informe o número no editor."),
                                            NoticeKind::Warning,
                                        );
                                    }
                                }
                            } else {
                                self.pages[i].regions.push(Region {
                                    manual: true,
                                    remove: kind == Kind::Status,
                                    numeric_only: false,
                                    number_bbox: None,
                                    confidence: None,
                                    engines_agreed: false,
                                    text: if kind == Kind::Tag {
                                        "TAG-000".into()
                                    } else if kind == Kind::Status {
                                        "OFF".into()
                                    } else {
                                        String::new()
                                    },
                                    rect: global_rect,
                                    kind,
                                });
                                self.selected_region = Some(self.pages[i].regions.len() - 1);
                            }
                            self.highlighted_bbox = Some(global_rect);
                            self.invalidate();
                        }
                    }
                }
            }
        }
        if response.clicked() && !self.busy {
            if let Some(position) = response
                .interact_pointer_pos()
                .filter(|p| image.clip.contains(*p))
            {
                let x = frame.x
                    + ((position.x - rect.left()) / rect.width().max(1.)).clamp(0., 1.) * frame.w;
                let y = frame.y
                    + ((position.y - rect.top()) / rect.height().max(1.)).clamp(0., 1.) * frame.h;
                if self.eyedropper {
                    if let Some(pixels) = self
                        .pixels
                        .as_ref()
                        .filter(|p| p.width() > 0 && p.height() > 0)
                    {
                        let color = pixels
                            .get_pixel(
                                (x * pixels.width() as f32)
                                    .min(pixels.width().saturating_sub(1) as f32)
                                    .max(0.) as u32,
                                (y * pixels.height() as f32)
                                    .min(pixels.height().saturating_sub(1) as f32)
                                    .max(0.) as u32,
                            )
                            .0;
                        self.snapshot();
                        self.settings.background = Some(color);
                        self.hex = format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2]);
                        self.eyedropper = false;
                        self.invalidate();
                    }
                } else if self.show_boxes {
                    self.selected_region = page
                        .regions
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| {
                            (review || matches!(r.kind, Kind::Value | Kind::Protect))
                                && r.rect.contains(x, y)
                        })
                        .min_by(|(_, a), (_, b)| {
                            (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h))
                        })
                        .map(|(j, _)| j);
                    self.highlighted_bbox = self
                        .selected_region
                        .and_then(|j| page.regions.get(j).map(|r| r.rect));
                    if self.selected_region.is_some() {
                        self.scroll_to_region_editor = true;
                    }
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

fn apply_crop_handle(
    init: BoxN,
    handle: CropHandle,
    nx: f32,
    ny: f32,
    lock_aspect: bool,
    img_aspect: f32,
) -> BoxN {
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
    if lock_aspect
        && matches!(
            handle,
            CropHandle::N | CropHandle::S | CropHandle::E | CropHandle::W
        )
    {
        // Edge handles keep 16:9 too: the perpendicular axis follows, centred on the box.
        let ratio = (img_aspect * 9. / 16.).max(0.0001);
        if matches!(handle, CropHandle::E | CropHandle::W) {
            let h = ((x1 - x0) * ratio).clamp(min_span, 1.);
            let cy = (y0 + y1) * 0.5;
            y0 = (cy - h * 0.5).clamp(0., 1. - h);
            y1 = y0 + h;
        } else {
            let w = ((y1 - y0) / ratio).clamp(min_span, 1.);
            let cx = (x0 + x1) * 0.5;
            x0 = (cx - w * 0.5).clamp(0., 1. - w);
            x1 = x0 + w;
        }
    }
    if lock_aspect
        && matches!(
            handle,
            CropHandle::Nw | CropHandle::Ne | CropHandle::Sw | CropHandle::Se
        )
    {
        let mut w = (x1 - x0).max(min_span);
        let mut h = w * img_aspect * 9. / 16.;
        if matches!(handle, CropHandle::Nw | CropHandle::Ne) {
            if y1 - h < 0. {
                h = y1;
                w = h / (img_aspect * 9. / 16.);
                if matches!(handle, CropHandle::Nw) {
                    x0 = (x1 - w).max(0.);
                } else {
                    x1 = (x0 + w).min(1.);
                }
            }
            y0 = (y1 - h).max(0.);
        } else {
            if y0 + h > 1. {
                h = 1. - y0;
                w = h / (img_aspect * 9. / 16.);
                if matches!(handle, CropHandle::Sw) {
                    x0 = (x1 - w).max(0.);
                } else {
                    x1 = (x0 + w).min(1.);
                }
            }
            y1 = (y0 + h).min(1.);
        }
        let _ = w;
        // After clamping at the page border the width may have shrunk: re-derive the height
        // from the final width so the 16:9 ratio always holds.
        let want_h = ((x1 - x0) * img_aspect * 9. / 16.).max(min_span);
        if matches!(handle, CropHandle::Nw | CropHandle::Ne) {
            y0 = (y1 - want_h).max(0.);
        } else {
            y1 = (y0 + want_h).min(1.);
        }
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

    fn ratio_ok(b: BoxN, img_aspect: f32) -> bool {
        let want_h = b.w * img_aspect * 9. / 16.;
        (b.h - want_h).abs() < 2e-3
    }

    #[test]
    fn locked_aspect_holds_for_edges_and_for_corners_at_the_page_border() {
        let aspect = 16. / 9.;
        let init = BoxN {
            x: 0.1,
            y: 0.2,
            w: 0.4,
            h: 0.4 * aspect * 9. / 16.,
        };
        for (handle, nx, ny) in [
            (CropHandle::E, 0.7, 0.4),
            (CropHandle::W, 0.05, 0.4),
            (CropHandle::Se, 1.0, 0.45),
            (CropHandle::Ne, 0.95, 0.15),
        ] {
            let b = apply_crop_handle(init, handle, nx, ny, true, aspect);
            assert!(b.valid(), "{handle:?} produced an invalid box {b:?}");
            assert!(ratio_ok(b, aspect), "{handle:?} broke 16:9: {b:?}");
        }
    }

    #[test]
    fn unlocked_edge_handles_only_move_their_own_edge() {
        let init = BoxN {
            x: 0.1,
            y: 0.2,
            w: 0.4,
            h: 0.3,
        };
        let b = apply_crop_handle(init, CropHandle::E, 0.8, 0.9, false, 16. / 9.);
        assert!((b.x - init.x).abs() < 1e-6 && (b.y - init.y).abs() < 1e-6);
        assert!((b.h - init.h).abs() < 1e-6);
        assert!((b.w - 0.7).abs() < 1e-5);
    }
}
