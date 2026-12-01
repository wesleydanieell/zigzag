//! References have their own editor and never participate in canvas hit testing.
mod geometry;
use crate::app::{Studio, Tool};
use crate::icons::Icon;
use crate::theme;
use eframe::egui::{self, Color32, Rect};
use geometry::{
    Handle, ReferenceDrag, contains_reference, handle_at, reference_bounds, screen_handles,
};
use std::sync::Arc;
use zigzag::i18n::tr;
use zigzag::{
    document::references::ReferenceImage,
    geom::{Bounds, P},
};

#[derive(Default)]
pub(crate) struct ReferenceUi {
    edit: Option<Edit>,
    pub(crate) show_layers: bool,
    textures: Vec<(Arc<Vec<u8>>, egui::TextureHandle)>,
    proportional: bool,
    cursor: bool,
    undo: Vec<ReferenceSnapshot>,
    redo: Vec<ReferenceSnapshot>,
    // Only while editing: indices into the unmodified document stack.
    order: Vec<usize>,
    pending: Option<ReferenceImage>,
    drag: Option<ReferenceDrag>,
    leave_for: Option<ReferenceDestination>,
    hidden: bool,
    lightened: bool,
    guides: Vec<(P, P)>,
    targets: Vec<Bounds>,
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

struct ReferenceSnapshot {
    image: ReferenceImage,
    order: Vec<usize>,
}

#[derive(Clone, Copy)]
enum ReferenceDestination {
    Tool(Tool),
    Image(usize),
    Quit,
}

struct Edit {
    revision: u64,
    index: usize,
    image: ReferenceImage,
}
impl ReferenceUi {
    fn ordered_indices(&self, count: usize) -> Vec<usize> {
        if self.order.len() != count {
            (0..count).collect()
        } else {
            self.order.clone()
        }
    }

    fn snapshot(&self, image: ReferenceImage) -> ReferenceSnapshot {
        ReferenceSnapshot {
            image,
            order: self.order.clone(),
        }
    }

    fn push_undo(&mut self, base: ReferenceImage) {
        let snapshot = self.snapshot(base);
        if self.undo.len() >= crate::app::UNDO_STEPS {
            self.undo.remove(0);
        }
        self.undo.push(snapshot);
        self.redo.clear();
    }

    fn texture(&mut self, ctx: &egui::Context, r: &ReferenceImage) -> egui::TextureHandle {
        if let Some((_, t)) = self
            .textures
            .iter()
            .find(|(b, _)| Arc::ptr_eq(b, r.bytes()))
        {
            return t.clone();
        }
        let [w, h] = r.pixel_size();
        let limit = ctx.input(|i| i.max_texture_side).max(1);
        let pixels = if w.max(h) > limit {
            let scale = limit as f64 / w.max(h) as f64;
            let nw = ((w as f64 * scale).floor() as usize).max(1);
            let nh = ((h as f64 * scale).floor() as usize).max(1);
            let buffer = image::RgbaImage::from_raw(w as u32, h as u32, r.pixels().to_vec())
                .expect("validated reference pixels");
            let resized = image::imageops::resize(
                &buffer,
                nw as u32,
                nh as u32,
                image::imageops::FilterType::Triangle,
            );
            egui::ColorImage::from_rgba_unmultiplied([nw, nh], resized.as_raw())
        } else {
            egui::ColorImage::from_rgba_unmultiplied([w, h], r.pixels())
        };
        let t = ctx.load_texture("reference", pixels, egui::TextureOptions::LINEAR);
        self.textures.push((r.bytes().clone(), t.clone()));
        t
    }
}

impl Studio {
    pub(crate) fn editing_reference(&self) -> bool {
        self.references.cursor || self.references.edit.is_some()
    }
    /// A second finger, interrupted touch or focus loss cancels only the live
    /// gesture, never the earlier draft or its history.
    pub(crate) fn cancel_reference_drag(&mut self) {
        if let Some(drag) = self.references.drag.take()
            && let Some(e) = self.references.edit.as_mut()
        {
            e.image = drag.base;
        }
        self.references.guides.clear();
        self.references.targets.clear();
    }

    pub(crate) fn cancel_reference_edit(&mut self) {
        self.references.edit = None;
        self.references.cursor = false;
        self.references.proportional = false;
        self.references.drag = None;
        self.references.undo.clear();
        self.references.redo.clear();
        self.references.order.clear();
        self.references.pending = None;
        self.references.leave_for = None;
        self.references.guides.clear();
        self.references.targets.clear();
    }

    fn push_reference_undo(&mut self, base: ReferenceImage) {
        self.references.push_undo(base);
    }

    /// Build the final stack without mutating the saved document during preview.
    fn reference_result(&self, e: &Edit, remove: bool) -> Vec<ReferenceImage> {
        self.references
            .ordered_indices(self.doc.references.len())
            .into_iter()
            .filter(|&i| !remove || i != e.index)
            .map(|i| {
                if i == e.index {
                    e.image.clone()
                } else {
                    self.doc.references[i].clone()
                }
            })
            .collect()
    }

    /// Apply the draft as one document history step, whatever control confirmed it.
    pub(crate) fn apply_reference_edit(&mut self, remove: bool) {
        let Some(e) = self.references.edit.take() else {
            return;
        };
        if e.revision != self.doc.rev() || e.index >= self.doc.references.len() {
            self.cancel_reference_edit();
            return;
        }
        let refs = self.reference_result(&e, remove);
        if refs != self.doc.references
            && let Err(err) = self.structural(|d| d.set_references(refs))
        {
            self.status = err.to_string();
            self.references.edit = Some(e);
            return;
        }
        self.cancel_reference_edit();
    }

    pub(crate) fn reference_bar_bounds(&self, canvas: Rect) -> Option<Rect> {
        if self.references.hidden || self.references.drag.is_some() || self.reference_leaving() {
            return None;
        }
        let e = self.references.edit.as_ref()?;
        if e.revision != self.doc.rev() {
            return None;
        }
        let b = reference_bounds(&e.image, self.doc.offset);
        Some(Rect::from_two_pos(
            self.view.to_screen(canvas, b.min),
            self.view.to_screen(canvas, b.max),
        ))
    }

    pub(crate) fn reference_can_history(&self, redo: bool) -> bool {
        if self.references.edit.is_none() {
            return if redo {
                !self.redo.is_empty()
            } else {
                !self.undo.is_empty()
            };
        }
        if redo {
            !self.references.redo.is_empty()
        } else {
            !self.references.undo.is_empty() || self.references.pending.is_some()
        }
    }

    pub(crate) fn reference_history(&mut self, redo: bool) {
        let Some(mut e) = self.references.edit.take() else {
            self.apply_history(if redo {
                crate::app::History::Redo
            } else {
                crate::app::History::Undo
            });
            if self.doc.references.is_empty() {
                self.cancel_reference_edit();
            }
            return;
        };
        if let Some(drag) = self.references.drag.take() {
            e.image = drag.base;
        }
        if let Some(base) = self.references.pending.take()
            && base != e.image
        {
            self.references.push_undo(base);
        }
        let current = self.references.snapshot(e.image.clone());
        let (from, to) = if redo {
            (&mut self.references.redo, &mut self.references.undo)
        } else {
            (&mut self.references.undo, &mut self.references.redo)
        };
        if let Some(snapshot) = from.pop() {
            to.push(current);
            e.image = snapshot.image;
            self.references.order = snapshot.order;
        }
        self.references.edit = Some(e);
    }

    /// One guard for switching tools, selecting another reference and quitting.
    fn leave_reference(&mut self, destination: ReferenceDestination) -> bool {
        if !self.editing_reference() {
            return true;
        }
        if self.reference_leaving() {
            return false;
        }
        let changed = self.references.edit.as_ref().is_some_and(|e| {
            e.revision == self.doc.rev()
                && e.index < self.doc.references.len()
                && self.reference_result(e, false) != self.doc.references
        });
        if changed {
            self.references.leave_for = Some(destination);
            self.references.drag = None;
            false
        } else {
            self.cancel_reference_edit();
            true
        }
    }

    pub(crate) fn leave_reference_for(&mut self, tool: Tool) -> bool {
        self.leave_reference(ReferenceDestination::Tool(tool))
    }

    fn select_reference(&mut self, index: usize) {
        if index >= self.doc.references.len()
            || self
                .references
                .edit
                .as_ref()
                .is_some_and(|e| e.index == index)
            || self.reference_leaving()
        {
            return;
        }
        if self.leave_reference(ReferenceDestination::Image(index)) {
            self.begin_reference_edit(index);
        }
    }

    fn finish_reference_switch(&mut self, destination: ReferenceDestination) {
        self.cancel_reference_edit();
        match destination {
            ReferenceDestination::Tool(tool) => self.set_tool(tool),
            ReferenceDestination::Image(index) => self.begin_reference_edit(index),
            ReferenceDestination::Quit => self.request_quit(),
        }
    }

    pub(crate) fn leave_reference_for_quit(&mut self) -> bool {
        self.leave_reference(ReferenceDestination::Quit)
    }

    pub(crate) fn reference_leave_prompt(&mut self, ctx: &egui::Context) {
        let Some(destination) = self.references.leave_for else {
            return;
        };
        let mut choice = None;
        let modal = crate::dialog::show(
            ctx,
            egui::Id::unique("reference-leave"),
            crate::dialog::Place::Center,
            |ui| {
                crate::dialog::heading(ui, tr("Keep changes to the reference image?"));
                crate::dialog::buttons(ui, |ui| {
                    if crate::dialog::primary(ui, tr("Keep"), true).clicked() {
                        choice = Some(Some(true));
                    }
                    if crate::dialog::secondary(ui, tr("Cancel")).clicked() {
                        choice = Some(None);
                    }
                    crate::dialog::apart(ui, |ui| {
                        if crate::dialog::secondary(ui, tr("Discard Changes")).clicked() {
                            choice = Some(Some(false));
                        }
                    });
                });
            },
        );
        if modal.should_close() {
            choice = choice.or(Some(None));
        }
        if let Some(choice) = choice {
            self.references.leave_for = None;
            if let Some(keep) = choice {
                let mut destination = destination;
                if keep && let Some(e) = self.references.edit.as_ref() {
                    if e.revision != self.doc.rev() || e.index >= self.doc.references.len() {
                        self.finish_reference_switch(destination);
                        return;
                    }
                    // The target is an index in the old stack. Resolve it before committing
                    // a reordered stack, so the next selection still refers to that image.
                    if let ReferenceDestination::Image(index) = destination {
                        let order = self.references.ordered_indices(self.doc.references.len());
                        if let Some(at) = order.iter().position(|&i| i == index) {
                            destination = ReferenceDestination::Image(at);
                        }
                    }
                    let refs = self.reference_result(e, false);
                    if let Err(err) = self.structural(|d| d.set_references(refs)) {
                        self.status = err.to_string();
                        return;
                    }
                }
                self.finish_reference_switch(destination);
            }
        }
    }

    pub(crate) fn reference_leaving(&self) -> bool {
        self.references.leave_for.is_some()
    }

    pub(crate) fn can_start_reference_edit(&self) -> bool {
        !self.previewing()
            && !self.file_dialog_open()
            && !self.playing
            && self.lettering.typing.is_none()
            && self.picker.is_none()
            && self.layout.offset_dialog.is_none()
            && self.layout.cleanup_dialog.is_none()
            && self.shapes.dialog.is_none()
            && self.trace.is_none()
            && self.review.showing.is_none()
    }

    pub(crate) fn toggle_reference_cursor(&mut self) {
        if self.doc.references.is_empty() || self.reference_leaving() {
            return;
        }
        if self.editing_reference() {
            self.set_tool(Tool::Select);
        } else {
            if !self.can_start_reference_edit() {
                return;
            }
            self.set_tool(Tool::Select);
            self.call_off_gesture();
            self.references.cursor = true;
            self.references.show_layers = true;
            self.references.hidden = false;
            self.dock.reveal(crate::dock::PanelId::Transform);
            if self.doc.references.len() == 1 {
                self.begin_reference_edit(0);
            }
        }
    }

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
        if drag.revision != self.doc.rev() || self.reference_leaving() {
            return;
        }
        let mut order = self.references.ordered_indices(self.doc.references.len());
        let Some(from) = order.iter().position(|&i| i == drag.index) else {
            return;
        };
        if !reorder_reference(&mut order, from, before) {
            return;
        }
        if let Some(e) = &self.references.edit {
            if e.revision != drag.revision {
                return;
            }
            let image = e.image.clone();
            if let Some(base) = self.references.pending.take()
                && base != image
            {
                self.references.push_undo(base);
            }
            self.references.push_undo(image);
            self.references.order = order;
        } else {
            let refs = order
                .into_iter()
                .map(|i| self.doc.references[i].clone())
                .collect();
            if let Err(err) = self.structural(|d| d.set_references(refs)) {
                self.status = err.to_string();
            }
        }
    }

    pub(crate) fn reference_cursor_button(&mut self, ui: &mut egui::Ui, size: f32) {
        let active = self.editing_reference();
        let response = ui
            .add_enabled_ui(
                !self.doc.references.is_empty() && (active || self.can_start_reference_edit()),
                |ui| theme::icon_button(ui, Icon::Select, tr("Reference Selection"), active, size),
            )
            .inner;
        // The small frame distinguishes this cursor from embroidery selection.
        let r = Rect::from_min_size(
            response.rect.right_bottom() - egui::vec2(12., 12.),
            egui::vec2(8., 8.),
        );
        ui.painter().rect_stroke(
            r,
            1.,
            egui::Stroke::new(1.2, theme::pal_ui(ui).secondary),
            egui::StrokeKind::Inside,
        );
        if response
            .on_hover_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::I,
            )))
            .clicked()
        {
            self.toggle_reference_cursor();
        }
    }

    fn begin_reference_edit(&mut self, index: usize) {
        if self.references.edit.is_some()
            || (!self.editing_reference() && !self.can_start_reference_edit())
        {
            return;
        }
        if !self.editing_reference() {
            self.set_tool(Tool::Select);
        }
        let Some(image) = self.doc.references.get(index).cloned() else {
            return;
        };
        self.call_off_gesture();
        self.references.cursor = true;
        self.references.show_layers = true;
        self.dock.reveal(crate::dock::PanelId::Transform);
        self.references.undo.clear();
        self.references.redo.clear();
        self.references.order.clear();
        self.references.pending = None;
        self.references.proportional = false;
        self.references.drag = None;
        self.references.edit = Some(Edit {
            revision: self.doc.rev(),
            index,
            image,
        });
    }

    fn reference_at(&self, rect: Rect, pos: egui::Pos2) -> Option<usize> {
        let at = self.view.to_design(rect, pos) + self.doc.offset;
        self.references
            .ordered_indices(self.doc.references.len())
            .into_iter()
            .rev()
            .find(|&i| {
                let r = self
                    .references
                    .edit
                    .as_ref()
                    .filter(|e| e.revision == self.doc.rev() && e.index == i)
                    .map_or(&self.doc.references[i], |e| &e.image);
                r.visible && contains_reference(r, at)
            })
    }

    pub(crate) fn reference_canvas_input(&mut self, resp: &egui::Response, rect: Rect) {
        if self.reference_leaving() || self.references.hidden || !resp.ctx.input(|i| i.focused) {
            self.cancel_reference_drag();
            return;
        }
        if resp.clicked_by(egui::PointerButton::Primary)
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let on_handle = self.references.edit.as_ref().is_some_and(|e| {
                matches!(
                    handle_at(&e.image, self.view, rect, self.doc.offset, pos),
                    Some(Handle::Scale(..) | Handle::Rotate)
                )
            });
            if !on_handle
                && let Some(i) = self.reference_at(rect, pos)
                && self.references.edit.as_ref().is_none_or(|e| e.index != i)
            {
                self.select_reference(i);
                return;
            }
        }
        if self.references.edit.is_none() {
            return;
        }
        let mut fit = false;
        let mut center = false;
        let mut reveal = false;
        let mut lighten = false;
        resp.context_menu(|ui| {
            if ui.button(tr("Transform")).clicked() {
                reveal = true;
                ui.close();
            }
            if ui.button(tr("Fit to Hoop")).clicked() {
                fit = true;
                ui.close();
            }
            if ui.button(tr("Center in Hoop")).clicked() {
                center = true;
                ui.close();
            }
            if ui.button(tr("Lighten Reference Images")).clicked() {
                lighten = true;
                ui.close();
            }
        });
        if reveal {
            self.dock.reveal(crate::dock::PanelId::Transform);
        }
        if lighten {
            self.toggle_reference_lighten();
        }
        if fit || center {
            let Some(e) = self.references.edit.as_mut() else {
                return;
            };
            let before = e.image.clone();
            if fit {
                e.image.fit_to_hoop(self.doc.offset, self.doc.settings.hoop);
            } else {
                e.image.center_at(self.doc.offset);
            }
            if before != e.image {
                self.push_reference_undo(before);
            }
            return;
        }
        self.references.guides.clear();
        if self.prefs.smart_guides
            && self.references.drag.is_none()
            && resp.is_pointer_button_down_on()
        {
            let (hw, hh) = self.hoop_dims();
            let mut targets = vec![Bounds {
                min: P::new(-hw * 5., -hh * 5.),
                max: P::new(hw * 5., hh * 5.),
            }];
            targets.extend(
                (0..self.doc.shapes.len())
                    .filter(|&i| !self.doc.shapes[i].params.hidden())
                    .map(|i| self.art_bounds(&[i]))
                    .filter(|b| !b.is_empty()),
            );
            let selected = self.references.edit.as_ref().map(|e| e.index);
            targets.extend(
                self.doc
                    .references
                    .iter()
                    .enumerate()
                    .filter(|(i, r)| Some(*i) != selected && r.visible)
                    .map(|(_, r)| reference_bounds(r, self.doc.offset)),
            );
            self.references.targets = targets;
        }
        let tol = self.snap_tol();
        let snap = self.edit_modifiers(&resp.ctx).shift;
        let Some(e) = self.references.edit.as_mut() else {
            return;
        };
        if e.revision != self.doc.rev() {
            return;
        }
        let primary = egui::PointerButton::Primary;
        // Capture the actual press, rather than the first frame past the drag threshold.
        if resp.is_pointer_button_down_on()
            && resp.ctx.input(|i| i.pointer.primary_down())
            && self.references.drag.is_none()
            && let Some(start) = resp.ctx.input(|i| i.pointer.press_origin())
            && let Some(handle) = handle_at(&e.image, self.view, rect, self.doc.offset, start)
        {
            self.references.drag = Some(ReferenceDrag {
                handle,
                start: self.view.to_design(rect, start) + self.doc.offset,
                base: e.image.clone(),
            });
        }
        if let Some(drag) = &self.references.drag
            && (resp.dragged_by(primary) || resp.drag_stopped_by(primary))
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let at = self.view.to_design(rect, pos) + self.doc.offset;
            let proportional = self.references.proportional || snap;
            let (image, guides) = drag.aligned(
                at,
                proportional,
                snap,
                self.doc.offset,
                if self.prefs.smart_guides {
                    &self.references.targets
                } else {
                    &[]
                },
                tol,
            );
            e.image = image;
            self.references.guides = guides;
        }
        let released = if !resp.ctx.input(|i| i.pointer.primary_down()) {
            self.references
                .drag
                .take()
                .filter(|d| d.base != e.image)
                .map(|d| d.base)
        } else {
            None
        };
        if self.references.drag.is_none() {
            self.references.guides.clear();
            self.references.targets.clear();
        }
        let handle = self.references.drag.as_ref().map(|d| d.handle).or_else(|| {
            resp.hover_pos()
                .and_then(|p| handle_at(&e.image, self.view, rect, self.doc.offset, p))
        });
        if let Some(handle) = handle {
            resp.ctx.set_cursor_icon(match handle {
                Handle::Move => egui::CursorIcon::Move,
                Handle::Rotate => egui::CursorIcon::Alias,
                Handle::Scale(0, _) => egui::CursorIcon::ResizeVertical,
                Handle::Scale(_, 0) => egui::CursorIcon::ResizeHorizontal,
                Handle::Scale(x, y) if x == y => egui::CursorIcon::ResizeNwSe,
                Handle::Scale(..) => egui::CursorIcon::ResizeNeSw,
            });
        }
        if let Some(base) = released {
            self.references.push_undo(base);
        }
    }

    pub(crate) fn paint_reference_handles(&self, painter: &egui::Painter, rect: Rect) {
        if self.references.hidden {
            return;
        }
        let Some(e) = &self.references.edit else {
            return;
        };
        let (corners, rotate) = screen_handles(&e.image, self.view, rect, self.doc.offset);
        let accent = theme::pal(painter.ctx()).accent;
        let stroke = egui::Stroke::new(1.5, accent);
        painter.add(egui::Shape::closed_line(corners.to_vec(), stroke));
        painter.line_segment([corners[0].lerp(corners[1], 0.5), rotate], stroke);
        for point in corners
            .into_iter()
            .chain((0..4).map(|i| corners[i].lerp(corners[(i + 1) % 4], 0.5)))
        {
            let r = Rect::from_center_size(point, egui::Vec2::splat(9.));
            painter.rect_filled(r, 1., Color32::WHITE);
            painter.rect_stroke(r, 1., stroke, egui::StrokeKind::Middle);
        }
        painter.circle(rotate, 5., Color32::WHITE, stroke);
        crate::layout::paint_alignment_guides(painter, rect, &self.view, &self.references.guides);
    }

    pub(crate) fn import_reference(&mut self, path: &std::path::Path) {
        self.status = match self.structural(|d| d.import_reference(path)) {
            Ok(()) => {
                self.references.show_layers = true;
                tr("Reference image imported.").into()
            }
            Err(e) => e.to_string(),
        };
    }
    pub(crate) fn reference_layers(&mut self, ui: &mut egui::Ui, height: f32) -> f32 {
        let editing = self.references.edit.is_some();
        let mut toggle = None;
        let mut select = None;
        let mut drop = None;
        let order = self.references.ordered_indices(self.doc.references.len());
        let rev = self.doc.rev();
        let p = theme::pal_ui(ui);
        // Lay out only the rows in view, as Layers does.
        let list_top = ui.cursor().top();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            egui::ScrollArea::vertical()
                .id_salt("reference-stack")
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, false])
                .show_rows(ui, crate::dock::LAYER_ROW_H, order.len(), |ui, range| {
                    for row_index in range {
                        let position = order.len() - 1 - row_index;
                        let i = order[position];
                        ui.push_id(("reference-row", i), |ui| {
                            let r = &self.doc.references[i];
                            let tex = self.references.texture(ui.ctx(), r);
                            let name = if r.name.is_empty() {
                                format!("{} {}", tr("Reference image"), i + 1)
                            } else {
                                r.name.clone()
                            };
                            let active =
                                self.references.edit.as_ref().is_some_and(|e| e.index == i);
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
                                    !editing,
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
                            if eye.clicked() && !editing {
                                toggle = Some(i);
                            }
                            // References have an eye but no lock or stitch-type column.
                            let body = Rect::from_min_max(
                                egui::pos2(
                                    row.left() + crate::dock::FLAG_COL + theme::space::XS,
                                    row.top(),
                                ),
                                row.right_bottom(),
                            );
                            let drag = ui.interact(
                                body,
                                ui.scope_id().with("body"),
                                if self.tablet_workspace() {
                                    egui::Sense::click()
                                } else {
                                    egui::Sense::click_and_drag()
                                },
                            );
                            drag.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::ListItem,
                                    true,
                                    active,
                                    &name,
                                )
                            });
                            if active || drag.hovered() {
                                ui.painter().rect_filled(
                                    body,
                                    5.,
                                    if active { p.accent } else { p.hover },
                                );
                            }
                            let thumb = Rect::from_center_size(
                                egui::pos2(body.left() + 14., row.center().y),
                                egui::Vec2::splat(20.),
                            );
                            let size =
                                egui::vec2(r.pixel_size()[0] as f32, r.pixel_size()[1] as f32);
                            ui.painter().rect_filled(thumb, 3., p.control);
                            ui.painter().image(
                                tex.id(),
                                Rect::from_center_size(
                                    thumb.center(),
                                    size * (thumb.width() / size.x.max(size.y)),
                                ),
                                Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
                                if r.visible {
                                    Color32::WHITE
                                } else {
                                    Color32::from_white_alpha(110)
                                },
                            );
                            let edit_rect = Rect::from_center_size(
                                egui::pos2(row.right() - theme::PANEL_ICON / 2., row.center().y),
                                egui::vec2(theme::PANEL_ICON, crate::dock::LAYER_ROW_H),
                            );
                            let edit = ui.interact(
                                edit_rect,
                                ui.scope_id().with("edit"),
                                egui::Sense::click(),
                            );
                            edit.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    !self.reference_leaving(),
                                    tr("Edit reference…"),
                                )
                            });
                            crate::icons::paint(
                                ui.painter(),
                                edit_rect.shrink(4.),
                                Icon::Pencil,
                                if active { Color32::WHITE } else { p.secondary },
                            );
                            let text_rect = Rect::from_min_max(
                                egui::pos2(thumb.right() + theme::space::S, row.top()),
                                egui::pos2(edit_rect.left() - theme::space::XS, row.bottom()),
                            );
                            let fg = if active {
                                Color32::WHITE
                            } else if r.visible {
                                p.text
                            } else {
                                p.secondary
                            };
                            let mut job = egui::text::LayoutJob::simple_singleline(
                                name.clone(),
                                egui::FontId::proportional(12.5),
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
                            if (edit.clicked()
                                || (drag.double_clicked()
                                    || (self.references.cursor && drag.clicked())))
                                && !self.reference_leaving()
                            {
                                select = Some(i);
                            }
                            if !self.reference_leaving() {
                                let payload = ReferenceOrderDrag {
                                    revision: rev,
                                    index: i,
                                };
                                if self.tablet_workspace() {
                                    ui.interact(
                                        thumb.expand(2.),
                                        drag.id.with("reorder-grip"),
                                        egui::Sense::drag(),
                                    )
                                    .on_hover_text(tr("Drag thumbnail to reorder"))
                                    .dnd_set_drag_payload(payload);
                                } else {
                                    drag.dnd_set_drag_payload(payload);
                                }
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
        let list_drawn = ui.cursor().top() - list_top;
        theme::hline(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            let action = crate::commands::Action::ImportReference;
            ui.add_enabled_ui(self.action_enabled(action), |ui| {
                if theme::icon_button(
                    ui,
                    Icon::Plus,
                    tr("Import Reference Image…"),
                    false,
                    theme::PANEL_ICON,
                )
                .clicked()
                {
                    self.run_action(action);
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                theme::caption(
                    ui,
                    zigzag::trn!("{n} layer", "{n} layers", n = self.doc.references.len()),
                );
            });
        });
        let overhead = (ui.cursor().top() - list_top - list_drawn).max(0.);
        if let Some(payload) = egui::DragAndDrop::payload::<ReferenceOrderDrag>(ui.ctx())
            && payload.revision == rev
            && let Some(r) = self.doc.references.get(payload.index)
            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
        {
            crate::dock::paint_layer_drag_ghost(ui, at, &r.name);
        }
        if let Some(i) = select {
            self.select_reference(i);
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
        overhead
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
        for i in self.references.ordered_indices(self.doc.references.len()) {
            let saved = &self.doc.references[i];
            let r = self
                .references
                .edit
                .as_ref()
                .filter(|e| e.revision == self.doc.rev() && e.index == i)
                .map_or(saved, |e| &e.image);
            if !r.visible
                && !(self.editing_reference()
                    && self.references.edit.as_ref().is_some_and(|e| e.index == i))
            {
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
    pub(crate) fn reference_transform(&mut self, ui: &mut egui::Ui) {
        let Some(mut e) = self.references.edit.take() else {
            if self.references.cursor {
                theme::caption(ui, tr("Select a reference image."));
                if ui.button(tr("Cancel")).clicked() {
                    self.cancel_reference_edit();
                }
            }
            return;
        };
        if e.revision != self.doc.rev() {
            self.cancel_reference_edit();
            return;
        }
        let before = e.image.clone();
        let name = if e.image.name.is_empty() {
            tr("Reference image").to_owned()
        } else {
            e.image.name.clone()
        };
        ui.add(egui::Label::new(egui::RichText::new(name.clone()).strong()).truncate())
            .on_hover_text(name);
        ui.checkbox(&mut self.references.proportional, tr("Lock proportions"));
        let mut x = (e.image.x - self.doc.offset.x) / 10.;
        let mut y = (e.image.y - self.doc.offset.y) / 10.;
        let mut width = e.image.width / 10.;
        let mut height = e.image.height / 10.;
        let ratio = width / height;
        theme::form(ui, "reference-transform", |f| {
            for (label, value) in [(tr("X (mm)"), &mut x), (tr("Y (mm)"), &mut y)] {
                f.row(label, |ui, l| {
                    ui.add(
                        egui::DragValue::new(value)
                            .range(-10000. ..=10000.)
                            .speed(0.1),
                    )
                    .labelled_by(l);
                });
            }
            let changed = f.row(tr("Width (mm)"), |ui, l| {
                ui.add(
                    egui::DragValue::new(&mut width)
                        .range(0.01..=10000.)
                        .speed(0.1),
                )
                .labelled_by(l)
                .changed()
            });
            if changed && self.references.proportional {
                width = width.clamp(0.01_f64.max(0.01 * ratio), 10000_f64.min(10000. * ratio));
                height = width / ratio;
            }
            let changed = f.row(tr("Height (mm)"), |ui, l| {
                ui.add(
                    egui::DragValue::new(&mut height)
                        .range(0.01..=10000.)
                        .speed(0.1),
                )
                .labelled_by(l)
                .changed()
            });
            if changed && self.references.proportional {
                height = height.clamp(0.01_f64.max(0.01 / ratio), 10000_f64.min(10000. / ratio));
                width = height * ratio;
            }
            f.row(tr("Angle"), |ui, l| {
                ui.add(
                    egui::DragValue::new(&mut e.image.angle)
                        .range(-360. ..=360.)
                        .speed(1.)
                        .suffix("°"),
                )
                .labelled_by(l);
            });
            f.row(tr("Opacity"), |ui, l| {
                ui.add(egui::Slider::new(&mut e.image.opacity, 0. ..=1.))
                    .labelled_by(l);
            });
        });
        if x != (e.image.x - self.doc.offset.x) / 10. {
            e.image.x = x * 10. + self.doc.offset.x;
        }
        if y != (e.image.y - self.doc.offset.y) / 10. {
            e.image.y = y * 10. + self.doc.offset.y;
        }
        if width != e.image.width / 10. {
            e.image.width = width * 10.;
        }
        if height != e.image.height / 10. {
            e.image.height = height * 10.;
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Center in Hoop")).clicked() {
                e.image.center_at(self.doc.offset);
            }
            if ui.button(tr("Fit to Hoop")).clicked() {
                e.image.fit_to_hoop(self.doc.offset, self.doc.settings.hoop);
            }
            if ui.button(tr("Reset proportions")).clicked() {
                let center = e.image.center();
                let ratio = 1. / e.image.aspect_ratio();
                e.image.width = e
                    .image
                    .width
                    .clamp(0.1_f64.max(0.1 / ratio), 100000_f64.min(100000. / ratio));
                e.image.height = e.image.width * ratio;
                e.image.center_at(center);
            }
        });
        let mut hidden = !e.image.visible;
        ui.checkbox(&mut hidden, tr("Hide"));
        e.image.visible = !hidden;
        ui.separator();
        if before != e.image && self.references.drag.is_none() {
            self.references.pending.get_or_insert(before);
            self.references.redo.clear();
        }
        if !ui.input(|i| i.pointer.any_down())
            && let Some(base) = self.references.pending.take()
            && base != e.image
        {
            self.push_reference_undo(base);
        }
        let (mut apply, mut cancel, mut remove) = (false, false, false);
        crate::dialog::buttons(ui, |ui| {
            apply = crate::dialog::primary(ui, tr("Apply"), true).clicked();
            cancel = crate::dialog::secondary(ui, tr("Cancel")).clicked();
        });
        remove |= ui.button(tr("Remove reference")).clicked();
        if cancel {
            self.cancel_reference_edit();
        } else {
            self.references.edit = Some(e);
            if apply || remove {
                self.apply_reference_edit(remove);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::History;
    use egui_kittest::{
        Harness,
        kittest::{NodeT, Queryable},
    };
    use std::io::Cursor;

    fn png() -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 2, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }
    fn harness() -> Harness<'static, Studio> {
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        Harness::builder()
            .with_size(egui::vec2(900., 700.))
            .build_ui_state(
                |ui, s: &mut Studio| {
                    s.reference_layers(ui, 156.);
                    s.paint_references(ui.painter(), ui.max_rect());
                    s.reference_transform(ui);
                },
                s,
            )
    }
    #[test]
    fn references_are_locked_and_drafts_require_apply() {
        let mut h = harness();
        // References are open by default.
        h.run_steps(3);
        assert!(h.state().references.edit.is_none());
        assert!(h.state().doc.shapes.is_empty());
        assert!(crate::canvas::hit_test(&h.state().doc.shapes, P::default(), 1000.).is_none());
        h.get_by_label("Edit reference…").click();
        h.run_steps(3);
        assert!(h.state().references.edit.is_some());
        let original = h.state().doc.to_svg().unwrap();
        let undo = h.state().undo.len();
        h.state_mut().references.edit.as_mut().unwrap().image.x += 100.;
        h.state_mut().references.edit.as_mut().unwrap().image.width = 200.;
        h.state_mut().references.edit.as_mut().unwrap().image.height = 100.;
        h.state_mut()
            .references
            .edit
            .as_mut()
            .unwrap()
            .image
            .opacity = 0.2;
        h.run_steps(3);
        assert_eq!(
            h.state().doc.to_svg().unwrap(),
            original,
            "preview never changes saved/recovery SVG"
        );
        h.get_by_label("Cancel").click();
        h.run_steps(3);
        assert_eq!(h.state().doc.to_svg().unwrap(), original);
        assert_eq!(h.state().undo.len(), undo);
        h.get_by_label("Edit reference…").click();
        h.run_steps(3);
        h.state_mut().references.edit.as_mut().unwrap().image.width = 200.;
        h.state_mut().references.edit.as_mut().unwrap().image.height = 100.;
        h.get_by_label("Apply").click();
        h.run_steps(3);
        assert_eq!(h.state().doc.references[0].width, 200.);
        assert_eq!(h.state().doc.references[0].height(), 100.);
        assert_eq!(h.state().undo.len(), undo + 1);
        assert!(h.state().references.edit.is_none());
        h.state_mut().apply_history(History::Undo);
        h.run_steps(3);
        assert_eq!(h.state().doc.to_svg().unwrap(), original);
        h.state_mut().apply_history(History::Redo);
        h.run_steps(3);
        assert_eq!(h.state().doc.references[0].width, 200.);
        h.get_by_label("Edit reference…").click();
        h.run_steps(3);
        h.get_by_label("Remove reference").click();
        h.run_steps(3);
        assert!(h.state().doc.references.is_empty());
        assert!(h.state().references.textures.is_empty());
        h.state_mut().apply_history(History::Undo);
        h.run_steps(3);
        assert_eq!(h.state().doc.references.len(), 1);
        assert_eq!(h.state().references.textures.len(), 1);
    }
    #[test]
    fn reference_texture_respects_backend_limit() {
        let mut bytes = Cursor::new(Vec::new());
        image::RgbaImage::new(2400, 1200)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let r = ReferenceImage::decode(bytes.into_inner()).unwrap();
        let ctx = egui::Context::default();
        let mut ui = ReferenceUi::default();
        let input = egui::RawInput {
            max_texture_side: Some(1024),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |u| {
            let t = ui.texture(u.ctx(), &r);
            assert_eq!(t.size(), [1024, 512]);
        });
        output.textures_delta.clear();
        assert_eq!(r.pixel_size(), [2400, 1200]);
    }

    #[test]
    fn reference_drag_cancellation_preserves_completed_draft_changes() {
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        s.begin_reference_edit(0);
        s.references.edit.as_mut().unwrap().image.x += 20.;
        let base = s.references.edit.as_ref().unwrap().image.clone();
        s.references.drag = Some(ReferenceDrag {
            handle: Handle::Move,
            start: base.center(),
            base: base.clone(),
        });
        s.references.edit.as_mut().unwrap().image.x += 40.;
        s.call_off_gesture();
        assert!(s.references.drag.is_none());
        assert_eq!(s.references.edit.as_ref().unwrap().image, base);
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
    fn transform_geometry_preserves_anchor_and_center() {
        let mut base = ReferenceImage::decode(png()).unwrap();
        base.angle = 37.;
        let corners = base.corners();
        for i in 0..4 {
            let anchor = corners[(i + 2) % 4];
            let start = corners[i];
            let drag = ReferenceDrag {
                handle: {
                    let (x, y) = [(-1, -1), (1, -1), (1, 1), (-1, 1)][i];
                    Handle::Scale(x, y)
                },
                start,
                base: base.clone(),
            };
            let scaled = drag.update(anchor + (start - anchor) * 1.5, true, false);
            assert!((scaled.width / base.width - 1.5).abs() < 1e-9);
            assert!(scaled.corners()[(i + 2) % 4].dist(anchor) < 1e-8);
            assert!((scaled.width / scaled.height() - 2.).abs() < 1e-9);
        }
        let (sin, cos) = base.angle.to_radians().sin_cos();
        let start = corners[2];
        let drag = ReferenceDrag {
            handle: Handle::Scale(1, 1),
            start,
            base: base.clone(),
        };
        let free = drag.update(start + P::new(100., -30.).rotate(cos, sin), false, false);
        assert!((free.width - base.width - 100.).abs() < 1e-8);
        assert!((free.height - base.height + 30.).abs() < 1e-8);
        assert!(free.corners()[0].dist(corners[0]) < 1e-8);
        let start = corners[1].lerp(corners[2], 0.5);
        let drag = ReferenceDrag {
            handle: Handle::Scale(1, 0),
            start,
            base: base.clone(),
        };
        let free = drag.update(start + P::new(80., 50.).rotate(cos, sin), false, false);
        assert!((free.width - base.width - 80.).abs() < 1e-8);
        assert_eq!(free.height, base.height);
        assert!(
            free.corners()[0]
                .lerp(free.corners()[3], 0.5)
                .dist(corners[0].lerp(corners[3], 0.5))
                < 1e-8
        );
        let center = base.center();
        let drag = ReferenceDrag {
            handle: Handle::Rotate,
            start: center + P::new(100., 0.),
            base: base.clone(),
        };
        let turned = drag.update(center + P::new(0., 100.), false, false);
        assert!((turned.angle - 127.).abs() < 1e-9);
        assert!(turned.center().dist(center) < 1e-9);
        assert_eq!(
            drag.update(center + P::new(0., 100.), false, true).angle,
            120.
        );
    }

    #[test]
    fn reference_alignment_uses_native_bounds_and_preserves_resize_anchor() {
        let mut r = ReferenceImage::decode(png()).unwrap();
        r.width = 100.;
        r.height = 50.;
        r.center_at(P::new(100., 100.));
        let target = Bounds {
            min: P::new(0., 0.),
            max: P::new(200., 200.),
        };
        let drag = ReferenceDrag {
            handle: Handle::Move,
            start: r.center(),
            base: r.clone(),
        };
        let (moved, guides) = drag.aligned(
            r.center() + P::new(3., -2.),
            false,
            false,
            P::default(),
            &[target],
            6.,
        );
        assert_eq!(moved.center(), r.center());
        assert_eq!(guides.len(), 2);
        let anchor = r.corners()[0];
        let drag = ReferenceDrag {
            handle: Handle::Scale(1, 1),
            start: r.corners()[2],
            base: r.clone(),
        };
        let (scaled, guides) = drag.aligned(
            P::new(197., 198.),
            false,
            false,
            P::default(),
            &[target],
            6.,
        );
        assert!(scaled.corners()[2].dist(P::new(200., 200.)) < 1e-8);
        assert!(scaled.corners()[0].dist(anchor) < 1e-8);
        assert_eq!(guides.len(), 2);
        let (free, guides) = drag.aligned(P::new(197., 198.), false, false, P::default(), &[], 6.);
        assert!(free.corners()[2].dist(P::new(197., 198.)) < 1e-8);
        assert!(guides.is_empty());
    }

    #[test]
    fn canvas_drag_changes_only_the_explicit_draft() {
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        s.prefs.smart_guides = false;
        let before = s.doc.to_svg().unwrap();
        let saved = s.doc.references[0].clone();
        let order = s.dock.order.clone();
        let places = s.dock.place;
        let sides = (s.dock.left, s.dock.right);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1200., 850.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(4);
        h.run_steps(4);
        h.get_by_label("Reference Selection").click();
        h.run_steps(4);
        assert!(h.state().editing_reference());
        assert_eq!(h.state().dock.order, order);
        assert_eq!(h.state().dock.place, places);
        assert_eq!((h.state().dock.left, h.state().dock.right), sides);
        assert!(h.state().references.edit.is_some());
        let at = h
            .state()
            .view
            .to_screen(h.state().canvas_rect, saved.center() - h.state().doc.offset);
        h.hover_at(at);
        h.run_steps(2);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(3);
        assert!(h.state().references.edit.is_some());
        let dest = at + egui::vec2(40., 25.);
        h.hover_at(at);
        h.run_steps(2);
        h.drag_at(at);
        h.run_steps(2);
        h.hover_at(dest);
        h.run_steps(2);
        h.drop_at(dest);
        h.run_steps(2);
        let draft = &h.state().references.edit.as_ref().unwrap().image;
        assert!((draft.x - saved.x - 400. / h.state().view.scale as f64).abs() < 1e-5);
        assert!((draft.y - saved.y - 250. / h.state().view.scale as f64).abs() < 1e-5);
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
        assert!(h.state().doc.shapes.is_empty());
        let moved = h.state().references.edit.as_ref().unwrap().image.clone();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(3);
        assert_eq!(h.state().references.edit.as_ref().unwrap().image, saved);
        h.key_press_modifiers(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::Z,
        );
        h.run_steps(3);
        assert_eq!(h.state().references.edit.as_ref().unwrap().image, moved);
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
        h.state_mut().run_action(crate::commands::Action::New);
        assert_eq!(h.state().tab_count(), 1);
        h.get_by_label("Apply").click();
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        assert!(h.state().doc.references[0].x > saved.x);
        assert_eq!(h.state().undo.len(), 2);
        let committed = h.state().doc.to_svg().unwrap();
        assert!(h.state_mut().apply_history(History::Undo));
        h.run_steps(3);
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
        assert!(h.state_mut().apply_history(History::Redo));
        h.run_steps(3);
        assert_eq!(h.state().doc.to_svg().unwrap(), committed);
        let r = h.state().doc.references[0].clone();
        let rev = h.state().doc.rev();
        h.state_mut().references.edit = Some(Edit {
            revision: rev,
            index: 0,
            image: r.clone(),
        });
        h.run_steps(3);
        h.run_steps(4);
        let (corners, _) = screen_handles(
            &r,
            h.state().view,
            h.state().canvas_rect,
            h.state().doc.offset,
        );
        let from = corners[2];
        let to = from + (from - corners[0]) * 0.15;
        h.hover_at(from);
        h.run_steps(2);
        h.drag_at(from);
        h.run_steps(2);
        h.hover_at(to);
        h.run_steps(2);
        h.drop_at(to);
        h.run_steps(2);
        assert!(h.state().references.edit.as_ref().unwrap().image.width > r.width);
        assert_eq!(h.state().doc.to_svg().unwrap(), committed);
        h.get_by_label("Cancel").click();
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        assert_eq!(h.state().doc.to_svg().unwrap(), committed);
        assert_eq!(h.state().undo.len(), 2);
    }

    #[test]
    fn reference_mode_preserves_floating_transform_and_other_panels() {
        use crate::dock::{PanelId, Place};
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        s.dock.move_panel(PanelId::Transform, Place::Float, None);
        let order = s.dock.order.clone();
        let places = s.dock.place;
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 900.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(4);
        h.get_by_label("Reference Selection").click();
        h.run_steps(4);
        assert_eq!(h.state().dock.order, order);
        assert_eq!(h.state().dock.place, places);
        assert_eq!(h.state().dock.place_of(PanelId::Transform), Place::Float);
        assert!(h.state().editing_reference());
        h.state_mut().begin_reference_edit(0);
        h.run_steps(4);
        h.get_by_label("Lock proportions").click();
        h.run_steps(3);
        assert!(h.state().references.proportional);
        h.get_by_label("Cancel").click();
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        assert_eq!(h.state().dock.place, places);
    }

    #[test]
    fn switching_tools_asks_only_for_changed_references() {
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        let before = s.doc.to_svg().unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 900.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(4);
        h.get_by_label("Reference Selection").click();
        h.run_steps(3);
        assert!(h.state().references.edit.is_some());
        h.get_by_label("Select").click();
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        assert!(!h.state().reference_leaving());
        h.get_by_label("Reference Selection").click();
        h.run_steps(3);
        h.state_mut().references.edit.as_mut().unwrap().image.x += 42.;
        h.get_by_label("Pen").click();
        h.run_steps(3);
        assert!(h.state().reference_leaving());
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
        // Escape in the confirmation continues editing, not discarding the draft.
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(!h.state().reference_leaving());
        assert!(h.state().editing_reference());
        assert_eq!(
            h.state().references.edit.as_ref().unwrap().image.x,
            h.state().doc.references[0].x + 42.
        );
        h.get_by_label("Pen").click();
        h.run_steps(3);
        h.get_by_label("Discard Changes").click();
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        assert_eq!(h.state().tool, Tool::Pen);
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
        h.get_by_label("Reference Selection").click();
        h.run_steps(3);
        h.state_mut().references.edit.as_mut().unwrap().image.x += 42.;
        h.key_press(egui::Key::V);
        h.run_steps(3);
        assert!(h.state().reference_leaving());
        h.get_by_label("Keep").click();
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        assert_eq!(h.state().tool, Tool::Select);
        assert_ne!(h.state().doc.to_svg().unwrap(), before);
        assert_eq!(h.state().undo.len(), 2);
        assert!(h.state_mut().apply_history(History::Undo));
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
    }

    #[test]
    fn reference_order_is_separate_and_undoable() {
        let mut s = Studio::with_file(None, None);
        for _ in 0..3 {
            s.structural(|d| d.add_reference(png())).unwrap();
        }
        let mut refs = s.doc.references.clone();
        for (i, r) in refs.iter_mut().enumerate() {
            r.name = i.to_string();
        }
        s.structural(|d| d.set_references(refs)).unwrap();
        let before = s.doc.to_svg().unwrap();
        let rev = s.doc.rev();
        let history = s.undo.len();
        s.reorder_reference_images(
            ReferenceOrderDrag {
                revision: rev,
                index: 0,
            },
            3,
        );
        assert_eq!(
            s.doc
                .references
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>(),
            ["1", "2", "0"]
        );
        assert_eq!(s.undo.len(), history + 1);
        s.reorder_reference_images(
            ReferenceOrderDrag {
                revision: rev,
                index: 0,
            },
            3,
        );
        assert_eq!(s.undo.len(), history + 1);
        assert!(s.apply_history(History::Undo));
        assert_eq!(s.doc.to_svg().unwrap(), before);
        assert!(s.apply_history(History::Redo));
        assert_eq!(s.doc.references[2].name, "0");
        assert!(s.doc.shapes.is_empty());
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
        h.get_by_label("References").click();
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
        assert!(!h.state().editing_reference());
        assert!(h.state_mut().apply_history(History::Undo));
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
    }

    #[test]
    fn dragging_during_reference_edit_preserves_target_and_local_history() {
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
        let history = s.undo.len();
        s.begin_reference_edit(0);
        s.references.edit.as_mut().unwrap().image.x += 25.;
        let mut h = Harness::builder()
            .with_size(egui::vec2(500., 650.))
            .build_ui_state(
                |ui, s: &mut Studio| {
                    s.reference_layers(ui, 156.);
                    s.reference_transform(ui);
                },
                s,
            );
        h.run_steps(4);
        let from = h
            .query_all_by_label("Artwork 0")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
            .unwrap()
            .rect()
            .center();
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
        assert_eq!(h.state().references.order, [1, 2, 0]);
        assert_eq!(h.state().references.edit.as_ref().unwrap().index, 0);
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
        h.state_mut().reference_history(false);
        h.run_steps(2);
        assert!(h.state().references.order.is_empty());
        h.state_mut().reference_history(true);
        h.run_steps(2);
        assert_eq!(h.state().references.order, [1, 2, 0]);
        h.get_by_label("Apply").click();
        h.run_steps(3);
        assert_eq!(h.state().doc.references[2].name, "Artwork 0");
        assert_eq!(h.state().undo.len(), history + 1);
        assert!(h.state_mut().apply_history(History::Undo));
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
    }

    #[test]
    fn reference_cursor_switches_images_and_keeps_reordered_target() {
        let mut s = Studio::with_file(None, None);
        for _ in 0..2 {
            s.structural(|d| d.add_reference(png())).unwrap();
        }
        let mut refs = s.doc.references.clone();
        for (i, r) in refs.iter_mut().enumerate() {
            r.name = format!("Artwork {i}");
            r.width = 180.;
            r.height = 100.;
            r.center_at(s.doc.offset + P::new(if i == 0 { -160. } else { 160. }, 0.));
        }
        s.structural(|d| d.set_references(refs)).unwrap();
        let before = s.doc.to_svg().unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 1000.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(4);
        h.get_by_label("Reference Selection").click();
        h.run_steps(4);
        let click = |h: &mut Harness<'_, Studio>, i: usize| {
            let pos = h.state().view.to_screen(
                h.state().canvas_rect,
                h.state().doc.references[i].center() - h.state().doc.offset,
            );
            h.hover_at(pos);
            h.run_steps(2);
            h.drag_at(pos);
            h.run_steps(1);
            h.drop_at(pos);
            h.run_steps(3);
        };
        click(&mut h, 0);
        assert_eq!(h.state().references.edit.as_ref().unwrap().index, 0);
        click(&mut h, 1);
        assert_eq!(h.state().references.edit.as_ref().unwrap().index, 1);
        assert!(!h.state().reference_leaving());
        click(&mut h, 0);
        h.state_mut().references.edit.as_mut().unwrap().image.y += 20.;
        let rev = h.state().doc.rev();
        h.state_mut().reorder_reference_images(
            ReferenceOrderDrag {
                revision: rev,
                index: 0,
            },
            2,
        );
        click(&mut h, 1);
        assert!(h.state().reference_leaving());
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert_eq!(h.state().references.edit.as_ref().unwrap().index, 0);
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
        click(&mut h, 1);
        h.get_by_label("Keep").click();
        h.run_steps(3);
        assert_eq!(
            h.state().references.edit.as_ref().unwrap().image.name,
            "Artwork 1"
        );
        assert_eq!(h.state().references.edit.as_ref().unwrap().index, 0);
        assert_eq!(h.state().doc.references[1].name, "Artwork 0");
        assert!(h.state().editing_reference());
        h.state_mut().references.edit.as_mut().unwrap().image.y += 15.;
        click(&mut h, 1);
        h.get_by_label("Discard Changes").click();
        h.run_steps(3);
        assert_eq!(
            h.state().references.edit.as_ref().unwrap().image.name,
            "Artwork 0"
        );
        assert!(h.state().editing_reference());
    }

    #[test]
    fn quit_does_not_silently_discard_reference_draft() {
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        s.modified = false;
        s.begin_reference_edit(0);
        s.references.edit.as_mut().unwrap().image.x += 20.;
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 900.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(3);
        assert!(!h.state_mut().may_close());
        h.run_steps(3);
        assert!(h.state().reference_leaving());
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(h.state().editing_reference());
        assert!(!h.state().reference_leaving());
        h.state_mut().request_quit();
        h.run_steps(3);
        h.get_by_label("Keep").click();
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        assert!(h.state().modified);
    }

    #[test]
    fn backdrop_shortcuts_keep_normal_tools_and_document_intact() {
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        let svg = s.doc.to_svg().unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 900.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(3);
        h.key_press(egui::Key::I);
        h.run_steps(3);
        assert_eq!(h.state().tool, Tool::Measure);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
        h.run_steps(3);
        assert!(h.state().editing_reference());
        h.key_press(egui::Key::I);
        h.run_steps(3);
        assert!(!h.state().references_shown());
        h.key_press(egui::Key::L);
        h.run_steps(3);
        assert!(h.state().references_lightened());
        assert_eq!(h.state().doc.to_svg().unwrap(), svg);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        h.key_press_modifiers(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::I,
        );
        h.run_steps(3);
        assert!(h.state().references_shown());
        assert_eq!(h.state().doc.to_svg().unwrap(), svg);
    }

    #[test]
    fn layers_selector_switches_lists_without_changing_document() {
        let mut s = Studio::with_file(None, None);
        for _ in 0..12 {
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
        assert!(h.query_by_label("Artwork 11").is_none());
        let edge = h.get_by_label("Layers panel height").rect().bottom();
        h.get_by_label("References").click();
        h.run_steps(4);
        assert!(h.query_by_label("Artwork 11").is_some());
        assert!((h.get_by_label("Layers panel height").rect().bottom() - edge).abs() < 1.5);
        h.get_by_label("Embroidery").click();
        h.run_steps(4);
        assert!(h.query_by_label("Artwork 11").is_none());
        assert!((h.get_by_label("Layers panel height").rect().bottom() - edge).abs() < 1.5);
        h.get_by_label("Reference Selection").click();
        h.run_steps(4);
        assert!(h.query_by_label("Artwork 11").is_some());
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
    }

    #[test]
    fn text_in_separate_layers_and_sequence_has_no_widget_id_clashes() {
        use crate::dock::{PanelId, Place};
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        assert!(
            !s.run_mcp_call(
                "add_text",
                &serde_json::json!({"text":"CAMP","size_mm":15.0})
            )
            .is_error
        );
        s.replan();
        s.dock.separate(PanelId::Sequence);
        s.dock
            .move_panel(PanelId::Sequence, Place::Right, Some(PanelId::Objects));
        s.dock.reveal(PanelId::Sequence);
        s.dock.reveal(PanelId::Objects);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1800., 1100.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        fn clashes(shape: &egui::Shape) -> Vec<String> {
            match shape {
                egui::Shape::Text(t) if t.galley.text().contains("use of widget ID") => {
                    vec![t.galley.text().to_owned()]
                }
                egui::Shape::Vec(v) => v.iter().flat_map(clashes).collect(),
                _ => Vec::new(),
            }
        }
        h.ctx
            .set_missing_glyph_policy(egui::epaint::text::MissingGlyphPolicy::Tofu);
        h.run_steps(8);
        assert_eq!(h.query_all_by_label("Letters").count(), 2);
        let errors: Vec<_> = h
            .output()
            .shapes
            .iter()
            .flat_map(|s| clashes(&s.shape))
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn tablet_navigation_cancels_only_the_live_reference_drag() {
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        let before = s.doc.to_svg().unwrap();
        s.begin_reference_edit(0);
        let initial = s.references.edit.as_ref().unwrap().image.clone();
        s.references.edit.as_mut().unwrap().image.x += 25.;
        s.push_reference_undo(initial);
        let base = s.references.edit.as_ref().unwrap().image.clone();
        s.references.drag = Some(ReferenceDrag {
            handle: Handle::Move,
            start: base.center(),
            base: base.clone(),
        });
        s.references.edit.as_mut().unwrap().image.x += 40.;
        s.call_off_gesture();
        assert!(s.references.drag.is_none());
        assert_eq!(s.references.edit.as_ref().unwrap().image, base);
        assert_eq!(s.references.undo.len(), 1);
        assert_eq!(s.doc.to_svg().unwrap(), before);
        s.run_action(crate::commands::Action::Undo);
        assert_eq!(
            s.references.edit.as_ref().unwrap().image,
            s.doc.references[0]
        );
    }

    #[test]
    fn enter_and_contextual_bar_confirm_reference_edits() {
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        let before = s.doc.to_svg().unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 1000.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(4);
        h.state_mut().begin_reference_edit(0);
        h.state_mut().references.edit.as_mut().unwrap().image.x += 20.;
        h.run_steps(4);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        assert_ne!(h.state().doc.to_svg().unwrap(), before);
        assert!(h.state_mut().apply_history(History::Undo));
        assert_eq!(h.state().doc.to_svg().unwrap(), before);
        h.state_mut().begin_reference_edit(0);
        h.state_mut().references.edit.as_mut().unwrap().image.x += 30.;
        h.run_steps(4);
        h.get_by_label("Apply (Enter)").click();
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        assert_ne!(h.state().doc.to_svg().unwrap(), before);
        let applied = h.state().doc.to_svg().unwrap();
        h.state_mut().begin_reference_edit(0);
        h.state_mut().references.edit.as_mut().unwrap().image.x += 20.;
        h.run_steps(4);
        h.get_by_label("Cancel (Esc)").click();
        h.run_steps(3);
        assert!(!h.state().editing_reference());
        assert_eq!(h.state().doc.to_svg().unwrap(), applied);
    }

    #[test]
    fn add_text_dialog_with_references_uses_normal_lettering_path() {
        let mut s = Studio::with_file(None, None);
        s.structural(|d| d.add_reference(png())).unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 1000.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(4);
        h.state_mut().run_action(crate::commands::Action::AddText);
        h.run_steps(3);
        h.get_by_label("Text").click();
        h.run_steps(1);
        h.get_by_label("Text").type_text("CAMP");
        h.run_steps(2);
        h.get_by_label("Add to Design").click();
        h.run_steps(5);
        assert_eq!(h.state().doc.shapes.len(), 1);
        assert_eq!(h.state().doc.lettering(0).unwrap().text, "CAMP");
        assert_eq!(h.state().doc.references.len(), 1);
        assert!(h.state().design.stitch_count() > 100);
    }

    #[test]
    fn adding_lettering_with_references_keeps_native_layers_and_sequence() {
        let mut s = Studio::with_file(None, None);
        let mut ordinary = Studio::with_file(None, None);
        for _ in 0..2 {
            s.structural(|d| d.add_reference(png())).unwrap();
        }
        let args = serde_json::json!({"text":"CAMP","size_mm":15.0});
        assert!(!ordinary.run_mcp_call("add_text", &args).is_error);
        assert!(!s.run_mcp_call("add_text", &args).is_error);
        ordinary.replan();
        s.replan();
        assert_eq!(s.doc.shapes.len(), ordinary.doc.shapes.len());
        assert_eq!(s.doc.lettering(0).unwrap().text, "CAMP");
        assert_eq!(s.doc.glyph_boxes(0).len(), 4);
        assert_eq!(s.design.trim_count(), ordinary.design.trim_count());
        assert_eq!(s.design.sew_order, ordinary.design.sew_order);
        assert_eq!(
            s.letter_visits(0)
                .iter()
                .map(|v| v.label.clone())
                .collect::<Vec<_>>(),
            ordinary
                .letter_visits(0)
                .iter()
                .map(|v| v.label.clone())
                .collect::<Vec<_>>()
        );
        let reopened =
            zigzag::document::Document::from_svg(&s.doc.to_svg().unwrap(), "lettering", None)
                .unwrap();
        assert_eq!(reopened.lettering(0).unwrap().text, "CAMP");
        assert_eq!(reopened.references.len(), 2);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400., 1000.))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(5);
        h.get_by_label("Layers tab").click();
        h.run_steps(4);
        h.get_by_label("References").click();
        h.run_steps(4);
        h.get_by_label("Embroidery").click();
        h.run_steps(4);
        h.get_by_label("Letters").click();
        h.run_steps(4);
        assert_eq!(h.query_all_by_label("After this letter").count(), 3);
        assert_eq!(h.state().doc.lettering(0).unwrap().text, "CAMP");
    }

    #[test]
    fn visibility_is_independent_and_undoable() {
        let mut h = harness();
        // References are open by default.
        h.run_steps(3);
        let before = h.state().undo.len();
        h.get_by_label("Hide").click();
        h.run_steps(3);
        assert!(!h.state().doc.references[0].visible);
        assert!(h.state().references.edit.is_none());
        assert_eq!(h.state().undo.len(), before + 1);
        h.get_by_label("Show").click();
        h.run_steps(3);
        assert!(h.state().doc.references[0].visible);
        assert!(h.state_mut().apply_history(History::Undo));
        h.run_steps(3);
        assert!(!h.state().doc.references[0].visible);
        assert!(h.state_mut().apply_history(History::Undo));
        h.run_steps(3);
        assert!(h.state().doc.references[0].visible);
    }

    #[test]
    fn import_is_one_undo_step_and_stale_edit_is_cancelled() {
        let mut s = Studio::with_file(None, None);
        let plan = format!("{:?}", s.doc.plan());
        let path =
            std::env::temp_dir().join(format!("zigzag-reference-ui-{}.png", std::process::id()));
        std::fs::write(&path, png()).unwrap();
        s.import_reference(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(s.doc.references.len(), 1);
        assert_eq!(s.undo.len(), 1);
        assert_eq!(format!("{:?}", s.doc.plan()), plan);
        assert!(s.modified);
        s.references.edit = Some(Edit {
            revision: s.doc.rev(),
            index: 0,
            image: s.doc.references[0].clone(),
        });
        assert!(s.apply_history(History::Undo));
        let mut h =
            Harness::builder().build_ui_state(|ui, s: &mut Studio| s.reference_transform(ui), s);
        h.run_steps(2);
        let s = h.state_mut();
        assert!(s.references.edit.is_none());
        assert!(s.doc.references.is_empty());
        assert!(s.apply_history(History::Redo));
        assert_eq!(s.doc.references.len(), 1);
        let undo = s.undo.len();
        s.import_reference(&path); // Missing file leaves document and history intact.
        assert_eq!(s.undo.len(), undo);
        assert_eq!(s.doc.references.len(), 1);
    }
}
