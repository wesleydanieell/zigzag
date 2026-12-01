//! Non-sewing references, painted beneath the embroidery.
use crate::app::Studio;
use crate::theme;
use eframe::egui::{self, Color32, Rect};
use std::sync::Arc;
use zigzag::{document::references::ReferenceImage, i18n::tr};

#[derive(Default)]
pub(crate) struct ReferenceUi {
    textures: Vec<(Arc<Vec<u8>>, egui::TextureHandle)>,
    hidden: bool,
    lightened: bool,
}
#[derive(Clone, Copy)]
struct ReferenceOrderDrag {
    revision: u64,
    index: usize,
}

/// The stored stack is bottom to top; the visible list is top to bottom.
fn reorder_reference<T>(refs: &mut Vec<T>, from: usize, before: usize) -> bool {
    if from >= refs.len() || before > refs.len() {
        return false;
    }
    let to = before - usize::from(from < before);
    if from == to {
        return false;
    }
    let item = refs.remove(from);
    refs.insert(to, item);
    true
}

/// Additional artwork retained by undo, not counting assets still in the
/// document. Keep the newest contiguous steps so undo remains chronological.
const REFERENCE_HISTORY_BYTES: usize = 128 * 1024 * 1024;

pub(crate) fn trim_reference_history(
    undo: &mut Vec<zigzag::document::Document>,
    current: &zigzag::document::Document,
) {
    trim_reference_history_to(undo, current, REFERENCE_HISTORY_BYTES);
}

fn trim_reference_history_to(
    undo: &mut Vec<zigzag::document::Document>,
    current: &zigzag::document::Document,
    budget: usize,
) {
    use std::collections::HashSet;
    let mut seen: HashSet<_> = current
        .references
        .iter()
        .map(|r| Arc::as_ptr(r.bytes()))
        .collect();
    let mut bytes = 0usize;
    for (i, doc) in undo.iter().enumerate().rev() {
        for r in &doc.references {
            if seen.insert(Arc::as_ptr(r.bytes())) {
                bytes = bytes.saturating_add(r.memory_bytes());
            }
        }
        if bytes > budget {
            undo.drain(..=i);
            break;
        }
    }
}

impl ReferenceUi {
    fn texture(&mut self, ctx: &egui::Context, r: &ReferenceImage) -> egui::TextureHandle {
        if let Some((_, t)) = self
            .textures
            .iter()
            .find(|(b, _)| Arc::ptr_eq(b, r.bytes()))
        {
            return t.clone();
        }
        let t = ctx.load_texture(
            "reference",
            egui::ColorImage::from_rgba_unmultiplied(r.pixel_size(), r.pixels()),
            egui::TextureOptions::LINEAR,
        );
        self.textures.push((r.bytes().clone(), t.clone()));
        t
    }
}

impl Studio {
    pub(crate) fn toggle_reference_visibility(&mut self) {
        self.references.hidden = !self.references.hidden;
    }
    pub(crate) fn toggle_reference_lighten(&mut self) {
        self.references.lightened = !self.references.lightened;
    }
    pub(crate) fn references_shown(&self) -> bool {
        !self.references.hidden
    }
    pub(crate) fn references_lightened(&self) -> bool {
        self.references.lightened
    }

    fn reorder_reference_images(&mut self, drag: ReferenceOrderDrag, before: usize) {
        if drag.revision != self.doc.rev() {
            return;
        }
        let mut refs = self.doc.references.clone();
        if reorder_reference(&mut refs, drag.index, before)
            && let Err(err) = self.structural(|d| d.set_references(refs))
        {
            self.status = err.to_string();
        }
    }

    pub(crate) fn import_reference(&mut self, path: &std::path::Path) {
        self.status = match self.structural(|d| d.import_reference(path)) {
            Ok(()) => tr("Reference image imported.").into(),
            Err(e) => e.to_string(),
        };
    }
    pub(crate) fn reference_layers(&mut self, ui: &mut egui::Ui) {
        if self.doc.references.is_empty() {
            return;
        }
        let mut toggle = None;
        let mut drop = None;
        let order: Vec<_> = (0..self.doc.references.len()).collect();
        let rev = self.doc.rev();
        let p = theme::pal_ui(ui);
        ui.separator();
        egui::CollapsingHeader::new(tr("Reference images"))
            .default_open(true)
            .show_unindented(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("reference-stack")
                    .max_height(crate::dock::LAYER_ROW_H * 6.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        for (position, &i) in order.iter().enumerate().rev() {
                            ui.push_id(("reference-row", i), |ui| {
                                let r = &self.doc.references[i];
                                let tex = self.references.texture(ui.ctx(), r);
                                let name = if r.name.is_empty() {
                                    format!("{} {}", tr("Reference image"), i + 1)
                                } else {
                                    r.name.clone()
                                };
                                let (row, _) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), crate::dock::LAYER_ROW_H),
                                    egui::Sense::hover(),
                                );
                                let gutter = |x: f32| {
                                    Rect::from_center_size(
                                        egui::pos2(row.left() + x, row.center().y),
                                        egui::vec2(crate::dock::FLAG_COL, row.height()),
                                    )
                                };
                                let eye = ui.interact(
                                    gutter(crate::dock::FLAG_COL * 0.5),
                                    ui.scope_id().with("eye"),
                                    egui::Sense::click(),
                                );
                                eye.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        if r.visible { tr("Hide") } else { tr("Show") },
                                    )
                                });
                                crate::dock::paint_layer_eye(
                                    ui.painter(),
                                    row,
                                    ui.input(|i| i.pointer.hover_pos())
                                        .filter(|at| row.contains(*at)),
                                    !r.visible,
                                    &p,
                                );
                                if eye.clicked() {
                                    toggle = Some(i);
                                }
                                let body = crate::dock::row_body(row);
                                let drag = ui.interact(
                                    body,
                                    ui.scope_id().with("body"),
                                    egui::Sense::click_and_drag(),
                                );
                                drag.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::Role::ListItem,
                                        true,
                                        false,
                                        &name,
                                    )
                                });
                                if drag.hovered() {
                                    ui.painter().rect_filled(body, 5., p.hover);
                                }
                                let thumb = Rect::from_center_size(
                                    egui::pos2(body.left() + 12., row.center().y),
                                    egui::Vec2::splat(18.),
                                );
                                let size =
                                    egui::vec2(r.pixel_size()[0] as f32, r.pixel_size()[1] as f32);
                                ui.painter().rect_filled(thumb, 3., p.control);
                                ui.painter().image(
                                    tex.id(),
                                    Rect::from_center_size(
                                        thumb.center(),
                                        size * (18. / size.x.max(size.y)),
                                    ),
                                    Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
                                    Color32::WHITE,
                                );
                                let text_rect = Rect::from_min_max(
                                    egui::pos2(thumb.right() + 6., row.top()),
                                    row.right_bottom(),
                                );
                                let fg = if r.visible { p.text } else { p.secondary };
                                let mut job = egui::text::LayoutJob::simple_singleline(
                                    name.clone(),
                                    egui::FontId::proportional(12.),
                                    fg,
                                );
                                job.wrap = egui::text::TextWrapping::truncate_at_width(
                                    text_rect.width().max(0.),
                                );
                                let galley = ui.painter().layout_job(job);
                                ui.painter().galley(
                                    egui::pos2(
                                        text_rect.left(),
                                        text_rect.center().y - galley.size().y / 2.,
                                    ),
                                    galley,
                                    fg,
                                );
                                {
                                    drag.dnd_set_drag_payload(ReferenceOrderDrag {
                                        revision: rev,
                                        index: i,
                                    });
                                    if let Some(payload) =
                                        drag.dnd_hover_payload::<ReferenceOrderDrag>()
                                        && payload.revision == rev
                                        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                                    {
                                        let above = pos.y < row.center().y;
                                        let before = if above { position + 1 } else { position };
                                        let y = if above { row.top() } else { row.bottom() };
                                        ui.painter().hline(
                                            body.x_range(),
                                            y,
                                            egui::Stroke::new(2., p.accent),
                                        );
                                        if let Some(payload) =
                                            drag.dnd_release_payload::<ReferenceOrderDrag>()
                                        {
                                            drop = Some((*payload, before));
                                        }
                                    }
                                }
                                drag.on_hover_text(name);
                            });
                        }
                    });
            });
        if let Some(payload) = egui::DragAndDrop::payload::<ReferenceOrderDrag>(ui.ctx())
            && payload.revision == rev
            && let Some(r) = self.doc.references.get(payload.index)
            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
        {
            crate::dock::paint_layer_drag_ghost(ui, at, &r.name);
        }
        if let Some(i) = toggle {
            let mut refs = self.doc.references.clone();
            refs[i].visible = !refs[i].visible;
            if let Err(err) = self.structural(|d| d.set_references(refs)) {
                self.status = err.to_string();
            }
        }
        if let Some((payload, before)) = drop {
            self.reorder_reference_images(payload, before);
        }
    }

    pub(crate) fn paint_references(&mut self, painter: &egui::Painter, rect: Rect) {
        // Only the active document keeps GPU textures; removed images release theirs.
        self.references.textures.retain(|(b, _)| {
            self.doc
                .references
                .iter()
                .any(|r| Arc::ptr_eq(b, r.bytes()))
        });
        if self.references.hidden {
            return;
        }
        for r in &self.doc.references {
            if !r.visible {
                continue;
            }
            let r = r.clone();
            let tex = self.references.texture(painter.ctx(), &r);
            let corners = r
                .corners()
                .map(|p| self.view.to_screen(rect, p - self.doc.offset));
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let opacity = r.opacity * if self.references.lightened { 0.35 } else { 1. };
            let color = Color32::from_white_alpha((opacity * 255.).round() as u8);
            for (pos, uv) in corners.into_iter().zip([
                egui::pos2(0., 0.),
                egui::pos2(1., 0.),
                egui::pos2(1., 1.),
                egui::pos2(0., 1.),
            ]) {
                mesh.vertices.push(egui::epaint::Vertex { pos, uv, color });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(mesh));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::History;
    use egui_kittest::{Harness, kittest::Queryable};
    use std::io::Cursor;
    fn png() -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 2, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn reference_history_budget_counts_shared_assets_once() {
        let mut old = zigzag::document::Document::empty();
        old.add_reference(png()).unwrap();
        let mut current = zigzag::document::Document::empty();
        current.add_reference(png()).unwrap();
        let bytes = old.references[0].memory_bytes();
        // Multiple snapshots of one artwork cost one allocation, not one per step.
        let mut undo = vec![old.clone(), old.clone(), current.clone()];
        trim_reference_history_to(&mut undo, &current, bytes);
        assert_eq!(undo.len(), 3);
        trim_reference_history_to(&mut undo, &current, bytes - 1);
        assert_eq!(undo.len(), 1);
        assert!(Arc::ptr_eq(
            undo[0].references[0].bytes(),
            current.references[0].bytes()
        ));
    }

    #[test]
    fn dragging_reference_rows_changes_only_the_reference_stack() {
        let mut s = Studio::with_file(None, None);
        for _ in 0..3 {
            s.structural(|d| d.add_reference(png())).unwrap();
        }
        let mut refs = s.doc.references.clone();
        for (i, r) in refs.iter_mut().enumerate() {
            r.name = format!("Artwork {i}");
        }
        s.structural(|d| d.set_references(refs)).unwrap();
        let before = s.doc.to_svg().unwrap();
        s.dock.reveal(crate::dock::PanelId::Objects);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 1000.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(4);
        h.get_by_label("Layers tab").click();
        h.run_steps(4);
        let from = h.get_by_label("Artwork 0").rect().center();
        let row = h.get_by_label("Artwork 2").rect();
        let to = egui::pos2(row.center().x, row.top() + 3.);
        h.hover_at(from);
        h.run_steps(2);
        h.drag_at(from);
        h.run_steps(2);
        h.hover_at(to);
        h.run_steps(3);
        h.drop_at(to);
        h.run_steps(3);
        assert_eq!(
            h.state()
                .doc
                .references
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>(),
            ["Artwork 1", "Artwork 2", "Artwork 0"]
        );
        assert!(h.state_mut().apply_history(History::Undo));
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
    }

    #[test]
    fn import_and_visibility_are_undoable_without_sewing() {
        let mut s = Studio::with_file(None, None);
        let path =
            std::env::temp_dir().join(format!("zigzag-stack-import-{}.png", std::process::id()));
        std::fs::write(&path, png()).unwrap();
        s.import_reference(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(s.undo.len(), 1);
        assert!(s.doc.shapes.is_empty());
        let mut h = Harness::builder()
            .with_size(egui::vec2(400., 400.))
            .build_ui_state(|ui, s: &mut Studio| s.reference_layers(ui), s);
        h.run_steps(3);
        h.get_by_label("Hide").click();
        h.run_steps(3);
        assert!(!h.state().doc.references[0].visible);
        assert!(h.state_mut().apply_history(History::Undo));
        assert!(h.state().doc.references[0].visible);
        assert!(h.state_mut().apply_history(History::Undo));
        assert!(h.state().doc.references.is_empty());
    }
}
