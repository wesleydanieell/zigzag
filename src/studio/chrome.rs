//! Window chrome: the unified title bar / toolbar, the tool strip, and the
//! status bar with the stitch player.

use crate::app::{SPM, Studio, Tool};
use crate::commands::{Action, TOOLS};
use crate::icons::Icon;
use crate::theme::{caption, icon_button, pal_ui};
use crate::widgets::fmt_int;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use zigzag::i18n::{tr, trc};
use zigzag::{tr, trn};

/// The issues popover's width.
const ISSUES_W: f32 = 340.0;
/// The least height of its list, under its header.
const ISSUES_MIN_H: f32 = 96.0;
const PLAYBACK_SPEEDS: [(f32, &str); 4] = [
    (100.0, "0.25×"), (400.0, "1×"), (1600.0, "4×"), (6400.0, "16×"),
];

/// Room at the toolbar's ends, inside it.
pub const TITLEBAR_PAD: i8 = 10;

/// The sizes of the window's bars, in the layout it's in (Settings ›
/// General › Layout).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bars {
    /// The toolbar's height. On the Mac the window's close, minimise and
    /// zoom buttons are centred in it too (`lights`).
    pub titlebar: f32,
    /// The status bar along the bottom.
    pub statusbar: f32,
    /// The tool strip along the left: its width (the panel in `app.rs`).
    /// Its buttons are 30 points either way.
    pub tools: f32,
    /// A dock collapsed to icons: its width.
    pub icon_strip: f32,
}

impl Bars {
    pub const STANDARD: Bars = Bars {
        titlebar: 48.0,
        statusbar: 30.0,
        tools: 44.0,
        icon_strip: crate::dock::ICON_STRIP_W,
    };

    /// Compact: every bar one size, top, bottom and sides, leaving the
    /// canvas the room.
    pub const COMPACT: Bars = Bars {
        titlebar: 34.0,
        statusbar: 34.0,
        tools: 34.0,
        icon_strip: 34.0,
    };
}

/// The bars' sizes in the layout this frame is drawn in.
pub fn bars(ctx: &egui::Context) -> Bars {
    if cfg!(target_os = "android") {
        return Bars {
            titlebar: 40.0,
            statusbar: 34.0,
            tools: 38.0,
            icon_strip: 40.0,
        };
    }
    if crate::theme::compact(ctx) {
        Bars::COMPACT
    } else {
        Bars::STANDARD
    }
}

/// The Android tool rail leaves room around a finger or stylus tip.
pub fn tool_button_size() -> f32 {
    if cfg!(target_os = "android") {
        34.0
    } else {
        30.0
    }
}

impl Studio {
    pub fn titlebar(&mut self, ui: &mut egui::Ui) {
        let p = pal_ui(ui);
        let ctx = ui.ctx().clone();
        // The whole bar, its padding at the ends too.
        let button_size = if cfg!(target_os = "android") { 34.0 } else { 28.0 };
        let rect = ui
            .max_rect()
            .expand2(Vec2::new(f32::from(TITLEBAR_PAD), 0.0));
        // Empty toolbar space moves and zooms the window, as on macOS.
        let bg = ui.interact(
            rect,
            ui.make_persistent_id("titlebar-bg"),
            Sense::click_and_drag(),
        );
        if cfg!(target_os = "macos") {
            if bg.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if bg.double_clicked() {
                let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
        }
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if cfg!(target_os = "macos") {
                // Past the window's own buttons, which share this strip.
                ui.add_space((crate::lights::room() - ui.cursor().min.x).max(0.0));
            } else {
                self.menu_bar(ui);
                ui.add_space(4.0);
                if cfg!(target_os = "android") {
                    for (action, icon, label) in [
                        (Action::Undo, Icon::Undo, tr("Undo")),
                        (Action::Redo, Icon::Redo, tr("Redo")),
                    ] {
                        let enabled = self.action_enabled(action);
                        if ui.add_enabled_ui(enabled, |ui| {
                            icon_button(ui, icon, label, false, button_size).clicked()
                        }).inner {
                            self.run_action(action);
                        }
                    }
                    ui.add_space(4.0);
                }
            }
            // Only while there's a panel in the left dock to show: the
            // Agent floating, it's empty (the tool strip's Agent button
            // shows and hides the floating chat).
            if !self.panels_in(crate::dock::Place::Left).is_empty()
                && icon_button(ui, Icon::LeftPanel, tr("Show or Hide Layers"), false, button_size).clicked()
            {
                self.run_action(Action::ToggleLeftDock);
            }
            // (No document name here: the tabs show it and its edited dot,
            // and the window's own title, for the Window menu and Mission
            // Control, is kept by `update_title`.)
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::RightPanel, tr("Show or Hide Panels"), false, button_size).clicked() {
                    self.run_action(Action::ToggleRightDock);
                }
                ui.add_space(6.0);
                // (Only for a machine ZigZag sends to.)
                if self.sends_direct() {
                    self.send_button(ui);
                }
                let share = icon_button(
                    ui,
                    Icon::Share,
                    tr("Share and Export"),
                    self.share.open.is_some(),
                    button_size,
                );
                // (The panel hangs from it: see `share.rs`.)
                self.share.anchor = Some(share.rect);
                if share.clicked() {
                    self.toggle_share_panel();
                }
                let view = icon_button(ui, Icon::ViewOptions, tr("View Options"), false, button_size);
                egui::Popup::from_toggle_button_response(&view)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        ui.set_min_width(200.0);
                        if crate::platform::TABLET_WORKSPACE {
                            ui.checkbox(&mut self.dock.stitch_toolbar, tr("Stitch toolbar"));
                            ui.checkbox(&mut self.dock.thread_strip, tr("Floating thread palette"));
                            ui.add_enabled_ui(self.dock.stitch_toolbar, |ui| {
                                ui.horizontal(|ui| {
                                    ui.selectable_value(&mut self.dock.stitch_toolbar_floating, false, tr("Dock toolbar"));
                                    ui.selectable_value(&mut self.dock.stitch_toolbar_floating, true, tr("Float"));
                                });
                            });
                            if ui.checkbox(&mut self.prefs.touch.modifier_bar, tr("Modifier controller")).changed() {
                                self.prefs.save();
                            }
                            ui.separator();
                        }
                        ui.checkbox(&mut self.view_tools.grid, tr("Grid"));
                        ui.checkbox(&mut self.view_tools.points, tr("Needle points"));
                        if ui
                            .checkbox(&mut self.prefs.show_jumps, tr("Jump stitches"))
                            .changed()
                        {
                            self.prefs.save();
                        }
                        ui.horizontal(|ui| {
                            ui.color_edit_button_srgb(&mut self.doc.settings.cloth);
                            ui.label(tr("Fabric color"));
                        });
                        ui.separator();
                        if ui.button(tr("Zoom to Fit")).clicked() {
                            self.request_fit();
                        }
                    });
                // (To the left of the rest, when there's a newer ZigZag.)
                ui.add_space(crate::theme::space::XS);
                self.update_button(ui);
                // Reserve the right-hand commands first, then let the stitch
                // tools scroll in the remaining width of the original bar.
                if crate::platform::TABLET_WORKSPACE && self.dock.stitch_toolbar
                    && !self.dock.stitch_toolbar_floating
                {
                    let rect = ui.available_rect_before_wrap();
                    ui.scope_builder(
                        egui::UiBuilder::new().max_rect(rect)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        |ui| self.tablet_stitch_controls(ui),
                    );
                }
            });
        });
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, p.separator),
        );
    }

    /// The Share and Export panel's Export tab: a file for every machine.
    /// True once one was chosen (the panel goes, for the save dialog).
    pub(crate) fn export_list(&mut self, ui: &mut egui::Ui) -> bool {
        let mut chose = None;
        let on = !self.design.blocks.is_empty();
        let row = crate::share::format_row;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            // The document's machine, and the file it reads, first.
            if let Some((name, ext)) = self
                .machine()
                .and_then(|p| Some((p.name.clone(), p.format?)))
            {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    caption(ui, tr("Your machine"));
                });
                if row(ui, &ext.to_uppercase(), &name, false, on).clicked() {
                    chose = Some(ext);
                }
                crate::share::divider(ui);
            }
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                caption(ui, tr("Machine files"));
            });
            for (ext, label) in zigzag::formats::MACHINE_FORMATS {
                // "PES (Brother, Baby Lock: …)": the brands, without the brackets.
                let brands = tr(label)
                    .split_once(" (")
                    .map_or("", |(_, b)| b.trim_end_matches(')'));
                if row(ui, &ext.to_uppercase(), brands, true, on).clicked() {
                    chose = Some(ext);
                }
            }
            crate::share::divider(ui);
            if row(ui, "HTML", tr("Production worksheet"), false, on).clicked() {
                chose = Some("html");
            }
        });
        match chose {
            Some(ext) => {
                self.run_action(Action::Export(ext));
                true
            }
            None => false,
        }
    }

    /// The toolbar's Send: the window for the document's machine (the
    /// Skitch's, connecting to it, or the Wi-Fi one).
    fn send_button(&mut self, ui: &mut egui::Ui) {
        let (label, hover, open) = if self.sends_by_window() {
            (
                tr("Send to Machine"),
                tr("Send it to your machine: over the network, or by its USB cable"),
                self.wlan.open,
            )
        } else {
            (tr("Send to Skitch"), tr("Sew it on your Skitch"), self.machine.open)
        };
        if icon_button(ui, Icon::Send, label, open, 28.0)
            .on_hover_text(hover)
            .clicked()
        {
            self.send_action();
        }
    }

    /// The vertical tool strip, Illustrator-style.
    pub fn tool_strip(&mut self, ui: &mut egui::Ui) {
        if cfg!(target_os = "android") {
            egui::ScrollArea::vertical().id_salt("android-tool-rail").auto_shrink([false, false])
                .show(ui, |ui| self.tool_strip_contents(ui));
        } else {
            self.tool_strip_contents(ui);
        }
    }

    fn tool_strip_contents(&mut self, ui: &mut egui::Ui) {
        let button_size = tool_button_size();
        let p = pal_ui(ui);
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = if crate::platform::TABLET_WORKSPACE { 2.0 } else { 4.0 };
            ui.add_space(if crate::platform::TABLET_WORKSPACE { 4.0 } else { 8.0 });
            for (t, label, key) in TOOLS {
                // Groups: the Pen's (Pen, Add / Delete Anchor Point, Anchor
                // Point) and the shapes', each in one slot with a flyout.
                match t {
                    Tool::Direct => {
                        self.group_button(ui, crate::flyout::Group::Direct);
                        continue;
                    }
                    Tool::Measure => {
                        self.group_button(ui, crate::flyout::Group::Sample);
                        continue;
                    }
                    Tool::Pen => {
                        self.group_button(ui, crate::flyout::Group::Pen);
                        continue;
                    }
                    Tool::Shape => {
                        self.group_button(ui, crate::flyout::Group::Shape);
                        // Rotate comes after the drawing tools, as in
                        // Illustrator. (Not one of `TOOLS`: R alone is
                        // the Run stitch, so its key is Shift+R.)
                        let r = icon_button(
                            ui,
                            Icon::RotateTool,
                            trc("tool", "Rotate"),
                            self.tool == Tool::Rotate,
                            button_size,
                        )
                        .on_hover_text(format!("{} (Shift+R)", trc("tool", "Rotate")));
                        if r.clicked() {
                            self.set_tool(Tool::Rotate);
                        }
                        // A double-click on the tool: its dialog, as in
                        // VectorCraft and Illustrator.
                        if r.double_clicked() {
                            self.open_rotate_dialog(None);
                        }
                        self.group_button(ui, crate::flyout::Group::Build);
                        continue;
                    }
                    Tool::Brush => {
                        self.group_button(ui, crate::flyout::Group::Brush);
                        continue;
                    }
                    _ => {}
                }
                let icon = match t {
                    Tool::Select => Icon::Select,
                    Tool::Hand => Icon::Hand,
                    Tool::Text => Icon::Text,
                    Tool::Angle => Icon::Angle,
                    _ => continue,
                };
                // (The names in `TOOLS`, translated here: see its note.)
                let label = trc("tool", label);
                let tip = if t == Tool::Text {
                    tr!("Type ({key}): click to place text, click text to edit it, click a selected path to put text on it", key = key.name())
                } else {
                    format!("{label} ({})", key.name())
                };
                let r = icon_button(ui, icon, label, self.tool == t, button_size).on_hover_text(tip);
                if r.clicked() {
                    self.set_tool(t);
                }
            }
            ui.add_space(6.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 1.0), Sense::hover());
            ui.painter()
                .hline(r.x_range(), r.center().y, Stroke::new(1.0, p.separator));
            ui.add_space(6.0);
            if icon_button(ui, Icon::ZoomFit, tr("Zoom to Fit"), false, button_size).clicked() {
                self.request_fit();
            }
            // The selection's thread, like Illustrator's fill swatch: click
            // it for the color picker.
            ui.add_space(10.0);
            use crate::threads::SelThread;
            let thread = self.selection_thread();
            let sense = if thread == SelThread::None {
                Sense::hover()
            } else {
                Sense::click()
            };
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(if cfg!(target_os = "android") { 34.0 } else { 24.0 }), sense);
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    thread != SelThread::None,
                    if thread == SelThread::Mixed {
                        tr("Thread Color: several")
                    } else {
                        tr("Thread Color")
                    },
                )
            });
            match thread {
                SelThread::One(c) => {
                    ui.painter().rect_filled(r, 5.0, crate::canvas::color32(c));
                    ui.painter().rect_stroke(
                        r,
                        5.0,
                        Stroke::new(1.0, Color32::from_black_alpha(70)),
                        egui::StrokeKind::Inside,
                    );
                }
                // Layers in different threads: no one color to show.
                SelThread::Mixed => crate::threads::paint_mixed(ui.painter(), r, 5.0, &p),
                SelThread::None => {
                    // No selection: an empty swatch with a slash, like "None".
                    ui.painter().rect_stroke(
                        r,
                        5.0,
                        Stroke::new(1.0, p.tertiary),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().line_segment(
                        [
                            r.left_bottom() + Vec2::new(4.0, -4.0),
                            r.right_top() + Vec2::new(-4.0, 4.0),
                        ],
                        Stroke::new(1.0, p.error),
                    );
                }
            }
            let resp = resp.on_hover_text(match thread {
                SelThread::One(c) => tr!(
                    "Thread: {name} · click to change",
                    name = crate::threads::named(self.view_tools.brand, c).1
                ),
                SelThread::Mixed => {
                    tr("Several threads · click to pick one for all the selected layers").into()
                }
                SelThread::None => tr("Select layers to set their thread color").into(),
            });
            if resp.clicked() {
                // (Open for an outline, it becomes the selection's.)
                if self.picker.is_some() && self.picker_for.is_none() {
                    self.close_picker();
                } else {
                    self.open_picker(r.right_top() + Vec2::new(10.0, -8.0), None);
                }
            }
            // A floating panel rather than a popup, so the palette menus
            // inside it can open their own popups.
            if let Some(at) = self.picker {
                let ctx = ui.ctx().clone();
                let area = egui::Area::new(ui.make_persistent_id("thread-picker"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(at)
                    .show(&ctx, |ui| {
                        egui::Frame::popup(ui.style())
                            .inner_margin(crate::theme::pad())
                            .show(ui, |ui| self.thread_picker(ui));
                    });
                // A click anywhere else closes it (but not one in its menus).
                let outside = ctx.input(|i| {
                    i.pointer.any_pressed()
                        && i.pointer
                            .interact_pos()
                            .is_some_and(|p| !area.response.rect.contains(p) && !r.contains(p))
                });
                if outside && !egui::Popup::is_any_open(&ctx) {
                    self.close_picker();
                }
            }
            // At the bottom, apart from the tools: the agent's panel.
            if !crate::platform::PROGRAMS {
                return;
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                let on = self.agent_showing();
                if on {
                    self.agent.unread = false;
                }
                let name = self.agent.kind.name();
                let r = icon_button(ui, Icon::Sparkle, tr("Agent"), on, 30.0).on_hover_text(
                    if self.agent.running() {
                        tr!("{agent} (Cmd+K) · working", agent = name)
                    } else {
                        format!("{name} (Cmd+K)")
                    },
                );
                // Put away: while it works, the sparkle fills with blue from
                // the bottom up, over and over; a reply not yet read, a dot
                // in place of its small star.
                if !on {
                    let p = pal_ui(ui);
                    // (At work on this document, or on one in another tab.)
                    if self.agent_tab().is_some() {
                        // (The icon's box, as `icon_button` draws it.)
                        let icon = r.rect.shrink(30.0 * 0.22);
                        const PERIOD: f64 = 1.6;
                        let t = (ui.input(|i| i.time) % PERIOD / PERIOD) as f32;
                        // Rises over most of it, then holds full a moment.
                        let level = (t / 0.8).min(1.0);
                        let level = level * level * (3.0 - 2.0 * level);
                        let mut fill = icon.expand(1.0);
                        fill.min.y = fill.max.y - fill.height() * level;
                        let painter = ui.painter().with_clip_rect(fill.intersect(ui.clip_rect()));
                        crate::icons::paint(&painter, icon, crate::icons::Icon::Sparkle, p.accent);
                        // (Ten steps a second: the window redraws that
                        // often anyway while it works, for its output (see
                        // `agent_tick`), so this costs no frames of its own.)
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                    } else if self.agent.unread {
                        // (On a disc of the strip's colour, over the star.)
                        let at = r.rect.center() + Vec2::new(5.0, -5.0);
                        ui.painter().circle_filled(at, 5.0, p.toolbar);
                        ui.painter().circle_filled(at, 3.5, p.accent);
                    }
                }
                if r.clicked() {
                    self.toggle_agent();
                }
            });
        });
    }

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
        if !crate::platform::TABLET_WORKSPACE || !self.dock.stitch_toolbar
            || !self.dock.stitch_toolbar_floating || !self.canvas_rect.is_positive()
        {
            return;
        }
        let canvas = self.canvas_rect.shrink(6.0);
        let mut area = egui::Area::new(egui::Id::unique("tablet-stitch-toolbar"))
            .order(egui::Order::Foreground)
            .default_pos(canvas.left_top())
            .movable(true)
            .constrain_to(canvas);
        if let Some(pos) = ctx.data_mut(|d| d.remove_temp::<Pos2>(egui::Id::unique("stitch-detach-at"))) {
            area = area.current_pos(pos);
        }
        let moved = area.show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::symmetric(5, 2))
                .show(ui, |ui| {
                    ui.set_max_width((canvas.width() - 12.0).max(80.0));
                    self.tablet_stitch_controls(ui);
                });
        }).response;
        // The area stays inside the canvas, but the pointer can reach the
        // title bar. Use the pointer, not the constrained window position,
        // to detect the dock target.
        let target = stitch_dock_target(ctx.content_rect(), bars(ctx).titlebar);
        let over = ctx.input(|i| i.pointer.interact_pos())
            .is_some_and(|pos| target.contains(pos));
        if moved.dragged() && over {
            let accent = crate::theme::pal(ctx).accent;
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip, egui::Id::unique("stitch-dock-target")));
            painter.rect_filled(target.shrink(2.0), 4.0, accent.gamma_multiply(0.20));
            painter.rect_stroke(target.shrink(2.0), 4.0,
                Stroke::new(2.0, accent), egui::StrokeKind::Inside);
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
                if floating { Sense::hover() } else { Sense::click_and_drag() },
            );
            for x in [-3.0, 3.0] {
                for y in [-6.0, 0.0, 6.0] {
                    ui.painter().circle_filled(grip.center() + Vec2::new(x, y), 1.2, pal_ui(ui).secondary);
                }
            }
            if !floating && response.drag_stopped()
                && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                && pos.y > grip.bottom() + 12.0
            {
                self.dock.stitch_toolbar_floating = true;
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("stitch-detach-at"), pos - Vec2::new(9.0, 15.0)));
                ui.ctx().request_repaint();
            }
            ui.separator();
            egui::ScrollArea::horizontal().id_salt("tablet-stitch-tools")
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
                quick_mm(ui, tr("Spacing"), &mut pr.spacing, f.fill_spacing, 0.15..=0.8, 0.01);
                let mut angle = pr.angle.unwrap_or(defaults::FILL_ANGLE);
                ui.label(tr("Angle"));
                if ui.add(egui::DragValue::new(&mut angle).range(-90.0..=90.0).speed(1.0).suffix("°")).changed() {
                    pr.angle = Some(angle);
                }
                quick_mm(ui, tr("Length"), &mut pr.len, f.fill_len, 1.5..=7.0, 0.1);
            }
            Kind::Satin => {
                quick_mm(ui, tr("Density"), &mut pr.spacing, f.satin_spacing, 0.2..=1.0, 0.01);
                quick_mm(ui, tr("Pull comp."), &mut pr.pull, f.satin_pull, 0.0..=0.6, 0.05);
            }
            Kind::Run => quick_mm(ui, tr("Length"), &mut pr.len, f.run_len, 1.0..=5.0, 0.1),
            Kind::Contour => {
                quick_mm(ui, tr("Spacing"), &mut pr.spacing, defaults::CONTOUR_SPACING, 0.25..=1.5, 0.05);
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
    fn tablet_status_bar(&mut self, ui: &mut egui::Ui) {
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
                if icon_button(ui, Icon::Swatches, tr("Floating thread palette"), self.dock.thread_strip, 26.0).clicked() {
                    self.dock.thread_strip = !self.dock.thread_strip;
                }
                if wide {
                    self.machine_chip(ui);
                }
                let b = self.design_bounds();
                let size = crate::units::fmt_size(b.width(), b.height());
                let stats = format!("{} · {}", trn!("{n} color", "{n} colors", n = self.design.blocks.len()),
                    trn!("{n} trim", "{n} trims", n = self.design.trim_count()));
                let label = if width >= 1050.0 { format!("{size} · {stats}") } else { size.clone() };
                let details = ui.button(if wide { label } else { tr("Details").to_string() });
                let room = (details.rect.top() - ui.ctx().content_rect().top() - 12.0).max(80.0);
                egui::Popup::from_toggle_button_response(&details)
                    .align(egui::RectAlign::TOP_END)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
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
                            ui.label(trn!("{n} trim", "{n} trims", n = self.design.trim_count()));
                            ui.label(tr!(
                                "~{minutes} min",
                                minutes = (total as f64 / SPM).ceil() as u64
                            ));
                            ui.label(tr!("Estimate at {spm} stitches/min. Planned in {ms} ms.",
                                spm = SPM, ms = format!("{:.1}", self.plan_ms)));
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
                if ui.selectable_value(&mut unit, v, v.suffix())
                    .on_hover_text(tr(v.label())).clicked() {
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

    pub fn status_bar(&mut self, ui: &mut egui::Ui) {
        if crate::platform::TABLET_WORKSPACE {
            self.tablet_status_bar(ui);
            return;
        }
        let p = pal_ui(ui);
        let total = self.design.stitch_count();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let icon = if self.playing {
                Icon::Pause
            } else {
                Icon::Play
            };
            ui.add_enabled_ui(total > 0, |ui| {
                if icon_button(
                    ui,
                    icon,
                    if self.playing { tr("Pause") } else { tr("Play") },
                    false,
                    if cfg!(target_os = "android") { 32.0 } else { 22.0 },
                )
                .on_hover_text(tr("Play the stitch-out (Space)"))
                .clicked()
                {
                    self.toggle_play();
                }
            });
            // Step from stop to stop (a thread change, or an appliqué's
            // stop in the same thread), either side of the bar.
            let pos = self.player.unwrap_or(total).min(total);
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_enabled_ui(pos > 0, |ui| {
                if icon_button(ui, Icon::ChevronLeft, tr("Previous Stop"), false, if cfg!(target_os = "android") { 30.0 } else { 20.0 })
                    .on_hover_text(tr("Back to where this stop began (,)"))
                    .clicked()
                {
                    self.jump_stop(false);
                }
            });
            self.stitch_bar(ui, 220.0);
            let pos = self.player.unwrap_or(total).min(total);
            ui.add_enabled_ui(pos < total, |ui| {
                if icon_button(ui, Icon::ChevronRight, tr("Next Stop"), false, if cfg!(target_os = "android") { 30.0 } else { 20.0 })
                    .on_hover_text(tr("On to where this stop ends, where the machine stops (.)"))
                    .clicked()
                {
                    self.jump_stop(true);
                }
            });
            ui.spacing_mut().item_spacing.x = 8.0;
            // As wide as it gets (all of it sewn), whatever it says now: the
            // count grows into the room left on its right, and what's after
            // it stays put while it plays or is scrubbed.
            let count = |n: usize| {
                egui::RichText::new(format!("{} / {}", fmt_int(n), fmt_int(total)))
                    .size(11.0)
                    .color(p.secondary)
                    .monospace()
            };
            let widest = egui::WidgetText::from(count(total))
                .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body)
                .size();
            ui.allocate_ui_with_layout(
                widest,
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(widest.x);
                    ui.label(count(pos.min(total)));
                },
            );
            egui::ComboBox::from_id_salt("speed")
                .selected_text(
                    egui::RichText::new(format!("{}×", (self.speed / 400.0).max(0.25))).size(11.0),
                )
                .width(52.0)
                .show_ui(ui, |ui| {
                    for (v, l) in [
                        (100.0, "0.25×"),
                        (400.0, "1×"),
                        (1600.0, "4×"),
                        (6400.0, "16×"),
                    ] {
                        ui.selectable_value(&mut self.speed, v, l);
                    }
                })
                .response
                .on_hover_text(tr("Playback speed"));
            ui.add_space(8.0);
            use crate::canvas::StitchView;
            crate::theme::segmented(
                ui,
                "stitch-view",
                &mut self.view_tools.stitch_view,
                &[
                    (StitchView::Thread, tr("Thread")),
                    (StitchView::Lines, tr("Stitch Lines")),
                ],
            );
            let b = self.design_bounds();
            let stats = [
                crate::units::fmt_size(b.width(), b.height()),
                trn!("{n} color", "{n} colors", n = self.design.blocks.len()),
                trn!("{n} trim", "{n} trims", n = self.design.trim_count()),
                tr!("~{minutes} min", minutes = (total as f64 / SPM).ceil() as u64),
            ]
            .join(" · ");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.issues_button(ui);
                self.machine_chip(ui);
                if crate::platform::PROGRAMS {
                    self.mcp_chip(ui);
                }
                ui.add_space(4.0);
                self.units_picker(ui);
                if self.planner.pending {
                    // A big design re-planning on the worker: the stitches
                    // shown are the last plan's until it's done.
                    ui.label(
                        egui::RichText::new(tr("Updating stitches…"))
                            .size(11.0)
                            .color(p.secondary),
                    );
                    ui.add(egui::Spinner::new().size(10.0));
                }
                ui.label(egui::RichText::new(stats).size(11.0).color(p.secondary))
                    .on_hover_text(tr!(
                        "Estimate at {spm} stitches/min. Planned in {ms} ms.",
                        spm = SPM,
                        ms = format!("{:.1}", self.plan_ms)
                    ));
                ui.add_space(12.0);
                self.status_message(ui);
            });
        });
    }

    /// The unit lengths are shown in (also View › Units).
    fn units_picker(&mut self, ui: &mut egui::Ui) {
        let mut u = self.dock.units;
        egui::ComboBox::from_id_salt("units")
            .selected_text(egui::RichText::new(u.suffix()).size(11.0))
            .width(44.0)
            .show_ui(ui, |ui| {
                for v in crate::units::Unit::ALL {
                    ui.selectable_value(&mut u, v, format!("{} ({})", tr(v.label()), v.suffix()));
                }
            })
            .response
            .on_hover_text(tr("Units for sizes, positions, the grid and measuring"));
        if u != self.dock.units {
            self.set_units(u);
        }
    }

    /// The design's issues at the right of the status bar: a warning sign
    /// and how many (colored by the worst), opening the list above it.
    fn issues_button(&mut self, ui: &mut egui::Ui) {
        use zigzag::checks::Level;
        let p = pal_ui(ui);
        let n = self.issues.len();
        let worst = self.issues.iter().map(|i| match i.level {
            Level::Error => 2,
            Level::Warning => 1,
            Level::Info => 0,
        });
        let (color, icon) = match worst.max() {
            Some(2) => (p.error, Icon::Warning),
            Some(1) => (p.warning, Icon::Warning),
            Some(_) => (p.secondary, Icon::Info),
            // (The machine's and the agent's gray beside it: a fainter
            // one makes its thin diagonals look lighter than they are.)
            None => (p.secondary, Icon::Check),
        };
        let text = if n == 0 { String::new() } else { n.to_string() };
        let galley = ui
            .painter()
            .layout_no_wrap(text, egui::FontId::proportional(11.5), color);
        let w = 26.0 + if n == 0 { 0.0 } else { galley.size().x + 4.0 };
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Issues")));
        let popup_id = egui::Id::unique("issues-popover");
        let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
        if resp.hovered() || open {
            ui.painter().rect_filled(r, 5.0, p.hover);
        }
        crate::icons::paint(
            ui.painter(),
            Rect::from_center_size(
                Pos2::new(r.left() + 13.0, r.center().y),
                Vec2::splat(crate::theme::STATUS_ICON),
            ),
            icon,
            color,
        );
        if n > 0 {
            ui.painter().galley(
                Pos2::new(r.left() + 24.0, r.center().y - galley.size().y / 2.0),
                galley,
                color,
            );
        }
        let resp = resp.on_hover_text(match n {
            0 => tr("No problems found").to_string(),
            n => trn!("{n} issue", "{n} issues", n = n),
        });
        if std::mem::take(&mut self.open_issues) && !open {
            egui::Popup::open_id(ui.ctx(), popup_id);
        }
        let busy = self.agent.running();
        let mut fix = false;
        // As tall as there's room for above the status bar.
        let room = (resp.rect.top() - ui.ctx().content_rect().top() - 120.0).clamp(120.0, 440.0);
        egui::Popup::from_toggle_button_response(&resp)
            .id(popup_id)
            .align(egui::RectAlign::TOP_END)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            // (Its parts pad themselves, so the dividers go edge to edge.)
            .frame(egui::Frame::popup(ui.style()).inner_margin(egui::Margin::ZERO))
            .width(ISSUES_W)
            .show(|ui| {
                ui.set_width(ISSUES_W);
                ui.spacing_mut().item_spacing.y = 0.0;
                // The agent can fix them: one is installed, and the
                // studio's MCP server (which it works through) is running.
                // (Asked here, with the list showing: finding the agent's
                // program runs the login shell, the first time.)
                let can_fix = n > 0
                    && self.mcp.is_some()
                    && self.agent.installed(self.agent.kind, ui.ctx()) == Some(true);
                // The title, staying put while the list scrolls under it: a
                // bar like a panel's header, as tall and with its text.
                let radius = ui.style().visuals.menu_corner_radius;
                let (bar, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), crate::dock::HEADER_H),
                    Sense::hover(),
                );
                ui.painter().rect_filled(
                    bar,
                    egui::CornerRadius {
                        nw: radius.nw,
                        ne: radius.ne,
                        sw: 0,
                        se: 0,
                    },
                    p.header,
                );
                let pad = f32::from(crate::dock::ISSUE_PAD.left);
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(bar.shrink2(Vec2::new(pad, 0.0)))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(tr("Issues")).size(12.0).color(p.text));
                            if n > 0 {
                                ui.label(
                                    egui::RichText::new(n.to_string())
                                        .size(12.0)
                                        .color(p.secondary),
                                );
                            }
                            if can_fix {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        // (A pill with room either side of
                                        // its word, and the bar's height to
                                        // spare above and below it.)
                                        ui.spacing_mut().button_padding = Vec2::new(12.0, 0.0);
                                        let b = ui
                                            .add_enabled(
                                                !busy,
                                                egui::Button::new(
                                                    egui::RichText::new(tr("Fix"))
                                                        .size(12.0)
                                                        .color(Color32::WHITE),
                                                )
                                                .min_size(Vec2::new(0.0, crate::dock::HEADER_H - 8.0))
                                                .corner_radius((crate::dock::HEADER_H - 8.0) / 2.0)
                                                .fill(p.accent)
                                                .stroke(Stroke::NONE),
                                            )
                                            .on_hover_text(tr!(
                                                "Ask {agent} to fix these in the design",
                                                agent = self.agent.kind.name()
                                            ))
                                            .on_disabled_hover_text(tr("The agent is working"));
                                        fix = b.clicked();
                                    },
                                );
                            }
                        });
                    },
                );
                crate::dock::divider(ui);
                // (Room for a couple of issues at least: with none, or one,
                // it isn't a sliver over the status bar.)
                ui.scope(|ui| {
                    ui.set_min_height(ISSUES_MIN_H);
                    // (All the room it may take, whatever height the window
                    // was the last time it showed: a list sizes itself
                    // within the room it's given, and given only what it
                    // had with fewer or shorter issues, it stayed that tall
                    // with the rest cut off at its foot.)
                    ui.set_max_height(room);
                    self.issues_body(ui, room);
                });
            });
        if fix {
            egui::Popup::close_id(ui.ctx(), popup_id);
            self.fix_issues_with_agent(ui.ctx());
        }
    }

    fn status_message(&mut self, ui: &mut egui::Ui) {
        let p = pal_ui(ui);
        let w = ui.available_width();
        ui.add_sized(
            [w, 18.0],
            egui::Label::new(
                egui::RichText::new(&self.status)
                    .size(11.0)
                    .color(p.secondary),
            )
            .truncate()
            .halign(egui::Align::LEFT),
        );
    }

    /// A floating HUD capsule on the canvas (tool hints), Mac-style.
    pub fn hud(&self, painter: &egui::Painter, canvas: Rect, msg: &str) {
        let p = crate::theme::pal(painter.ctx());
        let galley = painter.layout(
            msg.into(),
            egui::FontId::proportional(12.0),
            Color32::WHITE,
            canvas.width() - 120.0,
        );
        let size = galley.size() + Vec2::new(28.0, 12.0);
        let pos = Pos2::new(
            canvas.center().x - size.x / 2.0,
            canvas.bottom() - self.hud_lift - size.y - 18.0,
        );
        let bg = Rect::from_min_size(pos, size);
        painter.rect_filled(bg, size.y.min(30.0) / 2.0, p.hud);
        painter.galley(bg.min + Vec2::new(14.0, 6.0), galley, Color32::WHITE);
    }
}

fn quick_mm(ui: &mut egui::Ui, label: &str, value: &mut Option<f64>, default: f64,
    range: std::ops::RangeInclusive<f64>, speed: f64) {
    let shown = value.unwrap_or((default / speed).round() * speed);
    let mut v = shown;
    let range = range.start().min(shown)..=range.end().max(shown);
    let decimals = if speed >= 0.1 { 1 } else { 2 };
    ui.label(label);
    let field = ui.add(egui::DragValue::new(&mut v).range(range)
        .speed(speed).fixed_decimals(decimals).suffix(" mm"));
    if field.changed() && v != shown {
        *value = Some(v);
    }
}

/// A small tolerance beneath the title bar makes the drop reachable with
/// a finger without overlapping the system status bar.
fn stitch_dock_target(safe: Rect, titlebar_height: f32) -> Rect {
    Rect::from_min_max(safe.min, Pos2::new(safe.right(),
        (safe.top() + titlebar_height + 8.0).min(safe.bottom())))
}

#[cfg(test)]
mod tablet_toolbar_tests {
    use super::*;

    #[test]
    fn tablet_details_controls_keep_popover_open() {
        use egui_kittest::{Harness, kittest::Queryable};
        use crate::units::Unit;
        let mut studio = Studio::with_file(None, None);
        studio.set_units(Unit::Mm);
        studio.speed = 400.0;
        let mut h = Harness::builder()
            .with_size(Vec2::new(700.0, 600.0))
            .build_ui_state(|ui, s: &mut Studio| {
                egui::Panel::bottom("tablet-test-footer").exact_size(34.0)
                    .show(ui, |ui| s.tablet_status_bar(ui));
            }, studio);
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
