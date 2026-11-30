//! References have their own editor and never participate in canvas hit testing.
use crate::app::Studio;
use crate::icons::Icon;
use crate::theme;
use eframe::egui::{self, Color32, Rect};
use std::sync::Arc;
use zigzag::document::references::ReferenceImage;
use zigzag::i18n::tr;

#[derive(Default)]
pub(crate) struct ReferenceUi {
    edit: Option<Edit>,
    textures: Vec<(Arc<Vec<u8>>, egui::TextureHandle)>,
}
struct Edit {
    revision: u64,
    index: usize,
    image: ReferenceImage,
}
impl ReferenceUi {
    fn texture(&mut self, ctx: &egui::Context, r: &ReferenceImage) -> egui::TextureHandle {
        if let Some((_, t)) = self.textures.iter().find(|(b, _)| Arc::ptr_eq(b, &r.bytes)) {
            return t.clone();
        }
        let t = ctx.load_texture(
            "reference",
            egui::ColorImage::from_rgba_unmultiplied(r.pixel_size, &r.pixels),
            egui::TextureOptions::LINEAR,
        );
        self.textures.push((r.bytes.clone(), t.clone()));
        t
    }
}

impl Studio {
    pub(crate) fn editing_reference(&self) -> bool {
        self.references.edit.is_some()
    }
    pub(crate) fn cancel_reference_edit(&mut self) {
        self.references.edit = None;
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
        ui.collapsing(tr("Reference images"), |ui| {
            for i in (0..self.doc.references.len()).rev() {
                ui.push_id(i, |ui| {
                    let r = &self.doc.references[i];
                    let tex = self.references.texture(ui.ctx(), r);
                    let name = if r.name.is_empty() {
                        format!("{} {}", tr("Reference image"), i + 1)
                    } else {
                        r.name.clone()
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        if theme::icon_button(
                            ui,
                            if r.visible { Icon::Eye } else { Icon::EyeOff },
                            if r.visible { tr("Hide") } else { tr("Show") },
                            false,
                            22.,
                        )
                        .clicked()
                        {
                            toggle = Some(i);
                        }
                        let (lock, lock_resp) =
                            ui.allocate_exact_size(egui::vec2(16., 24.), egui::Sense::hover());
                        crate::icons::paint(
                            ui.painter(),
                            lock.shrink(2.),
                            Icon::Lock,
                            theme::pal_ui(ui).secondary,
                        );
                        lock_resp.on_hover_text(tr("Locked · outside sewing order"));
                        let (thumb, _) =
                            ui.allocate_exact_size(egui::Vec2::splat(28.), egui::Sense::hover());
                        let size = egui::vec2(r.pixel_size[0] as f32, r.pixel_size[1] as f32);
                        let fitted = size * (28. / size.x.max(size.y));
                        ui.painter()
                            .rect_filled(thumb, 3., theme::pal_ui(ui).control);
                        ui.painter().image(
                            tex.id(),
                            Rect::from_center_size(thumb.center(), fitted),
                            Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
                            Color32::WHITE,
                        );
                        let width = (ui.available_width() - 25.).max(0.);
                        ui.add_sized([width, 28.], egui::Label::new(name.clone()).truncate())
                            .on_hover_text(name);
                        if theme::icon_button(ui, Icon::Pencil, tr("Edit reference…"), false, 22.)
                            .clicked()
                        {
                            self.references.edit = Some(Edit {
                                revision: self.doc.rev(),
                                index: i,
                                image: r.clone(),
                            });
                        }
                    });
                });
            }
        });
        if let Some(i) = toggle {
            let mut refs = self.doc.references.clone();
            refs[i].visible = !refs[i].visible;
            if let Err(err) = self.structural(|d| d.set_references(refs)) {
                self.status = err.to_string();
            }
        }
        ui.separator();
    }
    pub(crate) fn paint_references(&mut self, painter: &egui::Painter, rect: Rect) {
        // At most four bounded textures; removed images and old documents release theirs.
        self.references
            .textures
            .retain(|(b, _)| self.doc.references.iter().any(|r| Arc::ptr_eq(b, &r.bytes)));
        for (i, saved) in self.doc.references.iter().enumerate() {
            let r = self
                .references
                .edit
                .as_ref()
                .filter(|e| e.revision == self.doc.rev() && e.index == i)
                .map_or(saved, |e| &e.image);
            if !r.visible {
                continue;
            }
            let r = r.clone();
            let tex = self.references.texture(painter.ctx(), &r);
            let corners = r
                .corners()
                .map(|p| self.view.to_screen(rect, p - self.doc.offset));
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let color = Color32::from_white_alpha((r.opacity * 255.).round() as u8);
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
    pub(crate) fn reference_window(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.references.edit.take() else {
            return;
        };
        if e.revision != self.doc.rev() {
            return;
        }
        let (mut apply, mut remove, mut cancel) = (false, false, false);
        let modal = crate::dialog::show(
            ctx,
            egui::Id::unique("reference-image-editor"),
            crate::dialog::Place::TopLeft,
            |ui| {
                crate::dialog::heading(ui, tr("Edit reference image"));
                // Only this draft changes until Apply. Closing the window cancels it.
                let mut x = (e.image.x - self.doc.offset.x) / 10.;
                let mut y = (e.image.y - self.doc.offset.y) / 10.;
                let mut width = e.image.width / 10.;
                egui::Grid::new("reference-placement").show(ui, |ui| {
                    for (label, value) in [
                        (tr("X (mm)"), &mut x),
                        (tr("Y (mm)"), &mut y),
                        (tr("Width (mm)"), &mut width),
                    ] {
                        ui.label(label);
                        ui.add(egui::DragValue::new(value).speed(0.1));
                        ui.end_row();
                    }
                });
                e.image.x = x * 10. + self.doc.offset.x;
                e.image.y = y * 10. + self.doc.offset.y;
                e.image.width = width.clamp(0.01, 10000.) * 10.;
                let mut height = e.image.height() / 10.;
                ui.horizontal(|ui| {
                    ui.label(tr("Height (mm)"));
                    if ui
                        .add(egui::DragValue::new(&mut height).speed(0.1))
                        .changed()
                    {
                        e.image.width = (height * 10. * e.image.pixel_size[0] as f64
                            / e.image.pixel_size[1] as f64)
                            .clamp(0.1, 100000.);
                    }
                });
                ui.label(tr("Aspect ratio locked"));
                ui.horizontal(|ui| {
                    ui.label(tr("Angle"));
                    ui.add(
                        egui::DragValue::new(&mut e.image.angle)
                            .range(-360.0..=360.0)
                            .speed(1.)
                            .suffix("°"),
                    );
                });
                ui.horizontal(|ui| {
                    if ui.button(tr("Center in Hoop")).clicked() {
                        e.image.center_at(self.doc.offset);
                    }
                    if ui.button(tr("Fit to Hoop")).clicked() {
                        e.image.fit_to_hoop(self.doc.offset, self.doc.settings.hoop);
                    }
                });
                ui.add(egui::Slider::new(&mut e.image.opacity, 0.0..=1.0).text(tr("Opacity")));
                let mut hidden = !e.image.visible;
                ui.checkbox(&mut hidden, tr("Hide"));
                e.image.visible = !hidden;
                crate::dialog::buttons(ui, |ui| {
                    apply = crate::dialog::primary(ui, tr("Apply"), true).clicked();
                    cancel = crate::dialog::secondary(ui, tr("Cancel")).clicked();
                    crate::dialog::apart(ui, |ui| {
                        remove = crate::dialog::secondary(ui, tr("Remove reference")).clicked();
                    });
                });
            },
        );
        if apply || remove {
            if !remove && e.image == self.doc.references[e.index] {
                return;
            }
            let mut refs = self.doc.references.clone();
            if remove {
                refs.remove(e.index);
            } else {
                refs[e.index] = e.image;
            }
            if let Err(err) = self.structural(|d| d.set_references(refs)) {
                self.status = err.to_string();
            }
        } else if !modal.should_close() && !cancel {
            self.references.edit = Some(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::History;
    use egui_kittest::{Harness, kittest::Queryable};
    use std::io::Cursor;
    use zigzag::geom::P;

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
                    s.reference_layers(ui);
                    s.paint_references(ui.painter(), ui.max_rect());
                    s.reference_window(ui.ctx());
                },
                s,
            )
    }
    #[test]
    fn references_are_locked_and_drafts_require_apply() {
        let mut h = harness();
        h.get_by_label("Reference images").click();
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
    fn visibility_is_independent_and_undoable() {
        let mut h = harness();
        h.get_by_label("Reference images").click();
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
        let ctx = egui::Context::default();
        s.reference_window(&ctx);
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
