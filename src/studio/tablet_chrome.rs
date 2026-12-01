//! Android's optional stitch strip and touch-first playback footer.
//! The desktop chrome continues to own its original toolbar and status bar.
use crate::app::{SPM, Studio};
use crate::chrome::bars;
use crate::commands::Action;
use crate::icons::Icon;
use crate::theme::{icon_button, pal_ui};
use crate::widgets::fmt_int;
use eframe::egui::{self, Pos2, Rect, Sense, Stroke, Vec2};
use zigzag::i18n::tr;
use zigzag::{tr, trn};

const PLAYBACK_SPEEDS: [(f32, &str); 4] = [
    (100.0, "0.25×"),
    (400.0, "1×"),
    (1600.0, "4×"),
    (6400.0, "16×"),
];

impl Studio {
    /// Common stitch types are one tap away; all 13 remain in the picker.
    fn tablet_stitch_picker(&mut self, ui: &mut egui::Ui) {
        use crate::widgets::{ALL_KINDS, kind_button, kind_label, kind_tile};
        use zigzag::params::Kind;
        let has_selection = self.has_selection();
        let mut chosen = None;
        {
            for k in [Kind::Fill, Kind::Satin, Kind::Run, Kind::Contour] {
                let a = Action::Kind(k);
                if kind_button(
                    ui,
                    k,
                    self.action_checked(a) == Some(true),
                    self.action_enabled(a),
                )
                .on_hover_text(kind_label(k))
                .clicked()
                    && self.action_enabled(a)
                {
                    chosen = Some(k);
                }
            }
        }
        let more = icon_button(ui, Icon::More, tr("Stitch types"), false, 30.0);
        egui::Popup::menu(&more).show(|ui| {
            let w = 76.0;
            egui::ScrollArea::vertical()
                .max_height((ui.ctx().content_rect().height() - 120.0).max(90.0))
                .show(ui, |ui| {
                    for row in ALL_KINDS.chunks(3) {
                        ui.horizontal(|ui| {
                            for &k in row {
                                let a = Action::Kind(k);
                                let enabled = self.action_enabled(a);
                                if kind_tile(
                                    ui,
                                    k,
                                    self.action_checked(a) == Some(true),
                                    enabled,
                                    w,
                                    48.0,
                                )
                                .clicked()
                                    && enabled
                                {
                                    chosen = Some(k);
                                    ui.close();
                                }
                            }
                        });
                    }
                    if !has_selection {
                        ui.label(tr("Select an object to change its stitch type."));
                    }
                });
        });
        if let Some(k) = chosen {
            self.run_action(Action::Kind(k));
        }
    }

    /// The same strip can be docked in the title bar or floated over
    /// the canvas. Hiding it remembers its last placement.
    pub(crate) fn tablet_stitch_toolbar(&mut self, ctx: &egui::Context) {
        if !crate::platform::TABLET_WORKSPACE
            || self.editing_reference()
            || !self.dock.stitch_toolbar
            || !self.dock.stitch_toolbar_floating
            || !self.canvas_rect.is_positive()
        {
            return;
        }
        let canvas = self.canvas_rect.shrink(6.0);
        let mut area = egui::Area::new(egui::Id::unique("tablet-stitch-toolbar"))
            .order(egui::Order::Foreground)
            .default_pos(canvas.left_top())
            .movable(true)
            .constrain_to(canvas);
        if let Some(pos) =
            ctx.data_mut(|d| d.remove_temp::<Pos2>(egui::Id::unique("stitch-detach-at")))
        {
            area = area.current_pos(pos);
        }
        let moved = area
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::symmetric(5, 2))
                    .show(ui, |ui| {
                        ui.set_max_width((canvas.width() - 12.0).max(80.0));
                        self.tablet_stitch_controls(ui);
                    });
            })
            .response;
        // The area stays inside the canvas, but the pointer can reach the
        // title bar. Use the pointer, not the constrained window position,
        // to detect the dock target.
        let target = stitch_dock_target(ctx.content_rect(), bars(ctx).titlebar);
        let over = ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|pos| target.contains(pos));
        if moved.dragged() && over {
            let accent = crate::theme::pal(ctx).accent;
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("stitch-dock-target"),
            ));
            painter.rect_filled(target.shrink(2.0), 4.0, accent.gamma_multiply(0.20));
            painter.rect_stroke(
                target.shrink(2.0),
                4.0,
                Stroke::new(2.0, accent),
                egui::StrokeKind::Inside,
            );
        }
        if moved.drag_stopped_by(egui::PointerButton::Primary) && over {
            self.dock.stitch_toolbar_floating = false;
            ctx.request_repaint();
        }
    }

    pub(crate) fn tablet_stitch_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            let floating = self.dock.stitch_toolbar_floating;
            let (grip, response) = ui.allocate_exact_size(
                Vec2::new(18.0, 30.0),
                if floating {
                    Sense::hover()
                } else {
                    Sense::click_and_drag()
                },
            );
            for x in [-3.0, 3.0] {
                for y in [-6.0, 0.0, 6.0] {
                    ui.painter().circle_filled(
                        grip.center() + Vec2::new(x, y),
                        1.2,
                        pal_ui(ui).secondary,
                    );
                }
            }
            if !floating
                && response.drag_stopped()
                && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                && pos.y > grip.bottom() + 12.0
            {
                self.dock.stitch_toolbar_floating = true;
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::unique("stitch-detach-at"),
                        pos - Vec2::new(9.0, 15.0),
                    )
                });
                ui.ctx().request_repaint();
            }
            ui.separator();
            egui::ScrollArea::horizontal()
                .id_salt("tablet-stitch-tools")
                .auto_shrink([true, true])
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        self.tablet_stitch_picker(ui);
                        if let Some(&i) = self.subjects().first() {
                            ui.separator();
                            self.tablet_stitch_properties(ui, i);
                        }
                    });
                });
        });
    }

    /// Quick properties use the same units, fabric defaults and limits as
    /// the Stitch panel. As there, values edit the primary subject only.
    fn tablet_stitch_properties(&mut self, ui: &mut egui::Ui, i: usize) {
        use zigzag::params::{Kind, defaults};
        let f = self.doc.settings.fabric();
        let pr = &mut self.doc.shapes[i].params;
        match pr.kind.unwrap_or(Kind::Fill) {
            Kind::Fill => {
                quick_mm(
                    ui,
                    tr("Spacing"),
                    &mut pr.spacing,
                    f.fill_spacing,
                    0.15..=0.8,
                    0.01,
                );
                let mut angle = pr.angle.unwrap_or(defaults::FILL_ANGLE);
                ui.label(tr("Angle"));
                if ui
                    .add(
                        egui::DragValue::new(&mut angle)
                            .range(-90.0..=90.0)
                            .speed(1.0)
                            .suffix("°"),
                    )
                    .changed()
                {
                    pr.angle = Some(angle);
                }
                quick_mm(ui, tr("Length"), &mut pr.len, f.fill_len, 1.5..=7.0, 0.1);
            }
            Kind::Satin => {
                quick_mm(
                    ui,
                    tr("Density"),
                    &mut pr.spacing,
                    f.satin_spacing,
                    0.2..=1.0,
                    0.01,
                );
                quick_mm(
                    ui,
                    tr("Pull comp."),
                    &mut pr.pull,
                    f.satin_pull,
                    0.0..=0.6,
                    0.05,
                );
            }
            Kind::Run => quick_mm(ui, tr("Length"), &mut pr.len, f.run_len, 1.0..=5.0, 0.1),
            Kind::Contour => {
                quick_mm(
                    ui,
                    tr("Spacing"),
                    &mut pr.spacing,
                    defaults::CONTOUR_SPACING,
                    0.25..=1.5,
                    0.05,
                );
                quick_mm(ui, tr("Length"), &mut pr.len, f.run_len, 1.0..=5.0, 0.1);
            }
            _ => {}
        }
        if icon_button(ui, Icon::ViewOptions, tr("Stitch settings"), false, 28.0).clicked() {
            let id = crate::dock::PanelId::Stitch;
            self.dock.reveal(id);
            let side = self.dock.place_of(id);
            if side != crate::dock::Place::Float && self.dock_iconic(side) {
                self.dock_ui.flyout = Some(id);
            }
        }
    }

    /// The tablet footer gives playback a continuous left-to-right flow,
    /// and keeps production details together in one on-demand popover.
    pub(crate) fn tablet_status_bar(&mut self, ui: &mut egui::Ui) {
        use crate::canvas::StitchView;
        let p = pal_ui(ui);
        let total = self.design.stitch_count();
        let wide = ui.available_width() >= 760.0;
        let width = ui.available_width();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_enabled_ui(total > 0, |ui| {
                if icon_button(
                    ui,
                    if self.playing {
                        Icon::Pause
                    } else {
                        Icon::Play
                    },
                    if self.playing {
                        tr("Pause")
                    } else {
                        tr("Play")
                    },
                    false,
                    30.0,
                )
                .clicked()
                {
                    self.toggle_play();
                }
            });
            let pos = self.player.unwrap_or(total).min(total);
            ui.add_enabled_ui(pos > 0, |ui| {
                if icon_button(ui, Icon::ChevronLeft, tr("Previous Stop"), false, 26.0).clicked() {
                    self.jump_stop(false);
                }
            });
            let track = if wide {
                (width * 0.23).clamp(100.0, 260.0)
            } else {
                (width - 240.0).clamp(48.0, 200.0)
            };
            self.stitch_bar(ui, track);
            let pos = self.player.unwrap_or(total).min(total);
            ui.add_enabled_ui(pos < total, |ui| {
                if icon_button(ui, Icon::ChevronRight, tr("Next Stop"), false, 26.0).clicked() {
                    self.jump_stop(true);
                }
            });
            if wide {
                ui.label(
                    egui::RichText::new(format!("{} / {}", fmt_int(pos), fmt_int(total)))
                        .size(11.0)
                        .monospace()
                        .color(p.secondary),
                );
                egui::ComboBox::from_id_salt("tablet-speed")
                    .selected_text(format!("{}×", (self.speed / 400.0).max(0.25)))
                    .width(42.0)
                    .show_ui(ui, |ui| {
                        for (v, l) in PLAYBACK_SPEEDS {
                            ui.selectable_value(&mut self.speed, v, l);
                        }
                    });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.issues_button(ui);
                if icon_button(
                    ui,
                    Icon::Swatches,
                    tr("Floating thread palette"),
                    self.dock.thread_strip,
                    26.0,
                )
                .clicked()
                {
                    self.dock.thread_strip = !self.dock.thread_strip;
                }
                if wide {
                    self.machine_chip(ui);
                }
                let b = self.design_bounds();
                let size = crate::units::fmt_size(b.width(), b.height());
                let stats = format!(
                    "{} · {}",
                    trn!("{n} color", "{n} colors", n = self.design.blocks.len()),
                    trn!("{n} trim", "{n} trims", n = self.design.trim_count())
                );
                let label = if width >= 1050.0 {
                    format!("{size} · {stats}")
                } else {
                    size.clone()
                };
                let details = ui.button(if wide {
                    label
                } else {
                    tr("Details").to_string()
                });
                let room = (details.rect.top() - ui.ctx().content_rect().top() - 12.0).max(80.0);
                egui::Popup::from_toggle_button_response(&details)
                    .align(egui::RectAlign::TOP_END)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        egui::ScrollArea::vertical()
                            .max_height(room)
                            .show(ui, |ui| {
                                ui.set_min_width(200.0);
                                ui.label(size);
                                ui.label(format!(
                                    "{} / {} {}",
                                    fmt_int(pos),
                                    fmt_int(total),
                                    tr("Stitches")
                                ));
                                ui.label(trn!(
                                    "{n} color",
                                    "{n} colors",
                                    n = self.design.blocks.len()
                                ));
                                ui.label(trn!(
                                    "{n} trim",
                                    "{n} trims",
                                    n = self.design.trim_count()
                                ));
                                ui.label(tr!(
                                    "~{minutes} min",
                                    minutes = (total as f64 / SPM).ceil() as u64
                                ));
                                ui.label(tr!(
                                    "Estimate at {spm} stitches/min. Planned in {ms} ms.",
                                    spm = SPM,
                                    ms = format!("{:.1}", self.plan_ms)
                                ));
                                if self.planner.pending {
                                    ui.label(tr("Updating stitches…"));
                                }
                                if !self.status.is_empty() {
                                    ui.label(&self.status);
                                }
                                ui.separator();
                                // These are controls, not menu commands: do not
                                // open a nested menu or dismiss the details popover.
                                self.tablet_detail_controls(ui);
                                crate::theme::segmented(
                                    ui,
                                    "tablet-detail-view",
                                    &mut self.view_tools.stitch_view,
                                    &[
                                        (StitchView::Thread, tr("Thread")),
                                        (StitchView::Lines, tr("Stitch Lines")),
                                    ],
                                );
                                if !wide {
                                    self.machine_chip(ui);
                                }
                            });
                    });
                if wide {
                    let line = self.view_tools.stitch_view == StitchView::Lines;
                    if ui
                        .button(if line {
                            tr("Stitch Lines")
                        } else {
                            tr("Thread")
                        })
                        .clicked()
                    {
                        self.view_tools.stitch_view = if line {
                            StitchView::Thread
                        } else {
                            StitchView::Lines
                        };
                    }
                    if self.planner.pending {
                        ui.add(egui::Spinner::new().size(12.0));
                    }
                }
            });
        });
    }

    /// Inline choices keep both touch controls in the same popover.
    fn tablet_detail_controls(&mut self, ui: &mut egui::Ui) {
        use crate::units::Unit;
        ui.label(tr("Units"));
        let mut unit = self.dock.units;
        ui.horizontal_wrapped(|ui| {
            for v in Unit::ALL {
                if ui
                    .selectable_value(&mut unit, v, v.suffix())
                    .on_hover_text(tr(v.label()))
                    .clicked()
                {
                    self.set_units(v);
                }
            }
        });
        ui.label(tr("Playback speed"));
        ui.horizontal_wrapped(|ui| {
            for (value, label) in PLAYBACK_SPEEDS {
                ui.selectable_value(&mut self.speed, value, label);
            }
        });
        ui.separator();
    }
}

fn quick_mm(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<f64>,
    default: f64,
    range: std::ops::RangeInclusive<f64>,
    speed: f64,
) {
    let shown = value.unwrap_or((default / speed).round() * speed);
    let mut v = shown;
    let range = range.start().min(shown)..=range.end().max(shown);
    let decimals = if speed >= 0.1 { 1 } else { 2 };
    ui.label(label);
    let field = ui.add(
        egui::DragValue::new(&mut v)
            .range(range)
            .speed(speed)
            .fixed_decimals(decimals)
            .suffix(" mm"),
    );
    if field.changed() && v != shown {
        *value = Some(v);
    }
}

/// A small tolerance beneath the title bar makes the drop reachable with
/// a finger without overlapping the system status bar.
fn stitch_dock_target(safe: Rect, titlebar_height: f32) -> Rect {
    Rect::from_min_max(
        safe.min,
        Pos2::new(
            safe.right(),
            (safe.top() + titlebar_height + 8.0).min(safe.bottom()),
        ),
    )
}

#[cfg(test)]
mod tablet_toolbar_tests {
    use super::*;

    #[test]
    fn tablet_details_controls_keep_popover_open() {
        use crate::units::Unit;
        use egui_kittest::{Harness, kittest::Queryable};
        let mut studio = Studio::with_file(None, None);
        studio.set_units(Unit::Mm);
        studio.speed = 400.0;
        let mut h = Harness::builder()
            .with_size(Vec2::new(700.0, 600.0))
            .build_ui_state(
                |ui, s: &mut Studio| {
                    egui::Panel::bottom("tablet-test-footer")
                        .exact_size(34.0)
                        .show(ui, |ui| s.tablet_status_bar(ui));
                },
                studio,
            );
        h.run_steps(3);
        h.get_by_label("Details").click();
        h.run_steps(3);
        h.get_by_label("cm").click();
        h.run_steps(3);
        assert_eq!(h.state().dock.units, Unit::Cm);
        h.get_by_label("4×").click();
        h.run_steps(3);
        assert_eq!(h.state().speed, 1600.0);
        h.get_by_label("in").click();
        h.run_steps(3);
        assert_eq!(h.state().dock.units, Unit::In);
        h.get_by_label("16×");
        h.get_by_label("Details").click();
        h.run_steps(3);
        assert!(h.query_by_label("16×").is_none());
    }

    #[test]
    fn docking_target_respects_safe_area_and_toolbar_height() {
        let safe = Rect::from_min_max(Pos2::new(0.0, 30.0), Pos2::new(1000.0, 700.0));
        let target = stitch_dock_target(safe, 40.0);
        assert!(target.contains(Pos2::new(200.0, 50.0)));
        assert!(target.contains(Pos2::new(200.0, 75.0)));
        assert!(!target.contains(Pos2::new(200.0, 20.0)));
        assert!(!target.contains(Pos2::new(200.0, 100.0)));
    }
}
