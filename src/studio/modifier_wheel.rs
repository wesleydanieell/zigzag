//! Tablet command controller: independent contact, temporary and latched
//! modifiers, with the original editor commands as the only consumers.
use crate::app::Studio;
use crate::theme::pal_ui;
use eframe::egui::{self, Modifiers, Pos2, Vec2};

const RADIUS: f32 = 42.0;
const DEAD: f32 = 12.0;
const MOVE_DELAY: i64 = 450_000_000;
const TAP_DELAY: i64 = 260_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sector {
    Shift,
    Ctrl,
    Alt,
}

fn sector(d: Vec2) -> Option<Sector> {
    if d.length() < DEAD {
        return None;
    }
    let directions = [
        (Sector::Shift, -Vec2::Y),
        (Sector::Ctrl, Vec2::new(0.866, 0.5)),
        (Sector::Alt, Vec2::new(-0.866, 0.5)),
    ];
    directions
        .into_iter()
        .max_by(|a, b| d.dot(a.1).total_cmp(&d.dot(b.1)))
        .map(|v| v.0)
}
fn set(mods: &mut Modifiers, key: Sector, on: bool) {
    match key {
        Sector::Shift => mods.shift = on,
        Sector::Ctrl => {
            mods.ctrl = on;
            mods.command = on;
        }
        Sector::Alt => mods.alt = on,
    }
}
fn enabled(mods: Modifiers, key: Sector) -> bool {
    match key {
        Sector::Shift => mods.shift,
        Sector::Ctrl => mods.ctrl,
        Sector::Alt => mods.alt,
    }
}

#[derive(Clone, Copy)]
struct Contact {
    start: Pos2,
    center: Pos2,
    time: i64,
    from_center: bool,
    moving: bool,
    directional: bool,
}
#[derive(Default)]
pub(crate) struct Wheel {
    locked: Modifiers,
    held: Option<Sector>,
    contact: Option<Contact>,
    position: Option<Pos2>,
}

impl Wheel {
    pub fn modifiers(&self) -> Modifiers {
        let mut mods = self.locked;
        if let Some(key) = self.held {
            set(&mut mods, key, true);
        }
        mods
    }

    fn center(&self, canvas: egui::Rect, saved: Option<[f32; 2]>) -> Pos2 {
        let p = self
            .position
            .or_else(|| {
                saved.map(|[x, y]| canvas.min + Vec2::new(x * canvas.width(), y * canvas.height()))
            })
            .unwrap_or(canvas.left_bottom() + Vec2::new(64.0, -64.0));
        let inset = canvas.shrink(RADIUS + 4.0);
        if inset.is_positive() {
            p.clamp(inset.min, inset.max)
        } else {
            canvas.center()
        }
    }

    fn start(&mut self, pos: Pos2, center: Pos2, time: i64) {
        let from_center = pos.distance(center) < DEAD;
        self.contact = Some(Contact {
            start: pos,
            center,
            time,
            from_center,
            moving: false,
            directional: false,
        });
        self.held = sector(pos - center);
    }

    fn moved(&mut self, pos: Pos2, time: i64) {
        let Some(c) = self.contact.as_mut() else {
            return;
        };
        let delta = pos - c.start;
        if c.from_center && !c.directional && delta.length() > 7.0 {
            if time - c.time >= MOVE_DELAY {
                c.moving = true;
            } else {
                c.directional = true;
            }
        }
        if c.moving {
            self.position = Some(c.center + delta);
            self.held = None;
        } else {
            self.held = sector(pos - c.center);
        }
    }

    fn end(&mut self, pos: Pos2, time: i64, canceled: bool) {
        let Some(c) = self.contact.take() else { return };
        self.held = None;
        if canceled || c.moving {
            return;
        }
        let d = pos - c.center;
        let tap = time - c.time <= TAP_DELAY && pos.distance(c.start) < 9.0;
        if tap && c.from_center && d.length() < DEAD {
            self.locked = Modifiers::default();
        } else if let Some(key) = sector(d) {
            if tap || d.length() >= RADIUS - 3.0 {
                let on = !enabled(self.locked, key);
                set(&mut self.locked, key, on);
            }
        }
    }

    pub(crate) fn cancel(&mut self) {
        self.contact = None;
        self.held = None;
        self.position = None;
    }
}

impl Studio {
    /// Read native events before drawing or dispatching the canvas tools.
    pub(crate) fn poll_modifier_wheel(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "android")]
        {
            use winit::event::TouchPhase;
            use winit::platform::android::{set_command_region, take_command_events};
            let events = take_command_events();
            if !self.prefs.touch.modifier_bar
                || self.settings_ui.open
                || !ctx.input(|i| i.focused)
                || egui::Popup::is_any_open(ctx)
                || ctx.memory(|m| m.top_modal_layer().is_some())
            {
                set_command_region(None);
                self.fingers.wheel.cancel();
                return;
            }
            let ppp = ctx.pixels_per_point().max(0.1) as f64;
            let center = self
                .fingers
                .wheel
                .center(self.canvas_rect, self.prefs.touch.modifier_position);
            for (phase, x, y, time) in events {
                let p = Pos2::new((x / ppp) as f32, (y / ppp) as f32);
                match phase {
                    TouchPhase::Started => self.fingers.wheel.start(p, center, time),
                    TouchPhase::Moved => {
                        self.fingers.wheel.moved(p, time);
                        if self.fingers.wheel.contact.is_some_and(|c| c.moving) {
                            self.fingers.wheel.position = Some(
                                self.fingers
                                    .wheel
                                    .center(self.canvas_rect, self.prefs.touch.modifier_position),
                            );
                        }
                    }
                    TouchPhase::Ended => {
                        let moved = self.fingers.wheel.contact.is_some_and(|c| c.moving);
                        self.fingers.wheel.end(p, time, false);
                        if moved
                            && self.canvas_rect.is_positive()
                            && let Some(at) = self.fingers.wheel.position.take()
                        {
                            let d = at - self.canvas_rect.min;
                            self.prefs.touch.modifier_position = Some([
                                (d.x / self.canvas_rect.width()).clamp(0.0, 1.0),
                                (d.y / self.canvas_rect.height()).clamp(0.0, 1.0),
                            ]);
                            self.prefs.save();
                        }
                    }
                    TouchPhase::Cancelled => {
                        self.fingers.wheel.end(p, time, true);
                        self.fingers.wheel.position = None;
                    }
                }
            }
        }
        #[cfg(not(target_os = "android"))]
        let _ = ctx;
    }

    pub(crate) fn tablet_modifier_bar(&mut self, ctx: &egui::Context) {
        if !crate::platform::TABLET_WORKSPACE
            || !self.prefs.touch.modifier_bar
            || !self.canvas_rect.is_positive()
            || self.settings_ui.open
        {
            #[cfg(target_os = "android")]
            winit::platform::android::set_command_region(None);
            if !self.prefs.touch.modifier_bar {
                self.fingers.wheel = Default::default();
            }
            return;
        }
        let center = self
            .fingers
            .wheel
            .center(self.canvas_rect, self.prefs.touch.modifier_position);
        let wheel = &self.fingers.wheel;
        let active = wheel.modifiers();
        let area = egui::Area::new(egui::Id::unique("tablet-modifiers-wheel"))
            .order(egui::Order::Foreground)
            .fixed_pos(center - Vec2::splat(RADIUS))
            .constrain_to(self.canvas_rect)
            .show(ctx, |ui| {
                let (r, _) =
                    ui.allocate_exact_size(Vec2::splat(RADIUS * 2.0), egui::Sense::hover());
                let p = pal_ui(ui);
                let c = r.center();
                let painter = ui.painter();
                painter.circle_filled(c, RADIUS, p.toolbar);
                painter.circle_stroke(c, RADIUS, egui::Stroke::new(1.0, p.control_border));
                for (key, label, d) in [
                    (Sector::Shift, "Shift", -Vec2::Y),
                    (Sector::Ctrl, "Ctrl", Vec2::new(0.866, 0.5)),
                    (Sector::Alt, "Alt", Vec2::new(-0.866, 0.5)),
                ] {
                    let at = c + d * 26.0;
                    if enabled(active, key) {
                        painter.circle_filled(at, 15.0, p.accent.gamma_multiply(0.28));
                    }
                    if enabled(wheel.locked, key) {
                        painter.circle_stroke(at, 15.0, egui::Stroke::new(1.5, p.accent));
                    }
                    painter.text(
                        at,
                        egui::Align2::CENTER_CENTER,
                        label,
                        egui::FontId::proportional(11.0),
                        if enabled(active, key) {
                            p.accent
                        } else {
                            p.text
                        },
                    );
                }
                if let Some(key) = wheel.held {
                    let d = match key {
                        Sector::Shift => -Vec2::Y,
                        Sector::Ctrl => Vec2::new(0.866, 0.5),
                        Sector::Alt => Vec2::new(-0.866, 0.5),
                    };
                    painter.line_segment(
                        [c + d * 10.0, c + d * 15.0],
                        egui::Stroke::new(2.0, p.accent),
                    );
                }
                painter.circle_filled(c, 10.0, p.control);
                painter.circle_stroke(c, 10.0, egui::Stroke::new(1.0, p.control_border));
                painter.circle_filled(c, 2.0, p.secondary);
            });
        #[cfg(target_os = "android")]
        {
            let c = area.response.rect.center();
            let k = ctx.pixels_per_point() as f64;
            let visible = ctx.input(|i| i.focused)
                && !egui::Popup::is_any_open(ctx)
                && ctx.memory(|m| m.top_modal_layer().is_none())
                && (wheel.contact.is_some() || ctx.layer_id_at(c) == Some(area.response.layer_id));
            winit::platform::android::set_command_region(visible.then_some((
                c.x as f64 * k,
                c.y as f64 * k,
                RADIUS as f64 * k,
            )));
        }
        #[cfg(not(target_os = "android"))]
        let _ = area;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn held_and_locked_are_independent() {
        let mut w = Wheel::default();
        let c = Pos2::new(100.0, 100.0);
        let shift = c - Vec2::Y * 28.0;
        w.start(shift, c, 0);
        assert!(w.modifiers().shift);
        w.end(shift, 600_000_000, false);
        assert!(!w.modifiers().shift);
        w.start(c, c, 0);
        w.moved(c - Vec2::Y * 50.0, 100_000_000);
        w.end(c - Vec2::Y * 50.0, 200_000_000, false);
        assert!(w.modifiers().shift);
        w.start(c, c, 0);
        w.end(c, 100_000_000, false);
        assert!(!w.modifiers().shift);
    }
    #[test]
    fn lock_multiple_sectors_and_normalize_position() {
        let mut w = Wheel::default();
        let c = Pos2::new(100.0, 100.0);
        let shift = c - Vec2::Y * 28.0;
        let alt = c + Vec2::new(-0.866, 0.5) * 28.0;
        w.start(shift, c, 0);
        w.end(shift, 100_000_000, false);
        w.start(alt, c, 0);
        w.end(alt, 100_000_000, false);
        assert!(w.modifiers().shift && w.modifiers().alt);
        let canvas = egui::Rect::from_min_size(Pos2::new(20.0, 30.0), Vec2::new(800.0, 600.0));
        assert_eq!(w.center(canvas, Some([0.5, 0.5])), canvas.center());
    }

    #[test]
    fn long_center_drag_moves_without_latching_and_cancel_releases() {
        let mut w = Wheel::default();
        let c = Pos2::new(100.0, 100.0);
        w.start(c, c, 0);
        w.moved(c + Vec2::X * 80.0, 600_000_000);
        w.end(c + Vec2::X * 80.0, 700_000_000, false);
        assert_eq!(w.position, Some(c + Vec2::X * 80.0));
        assert_eq!(w.modifiers(), Modifiers::default());
        w.start(c - Vec2::Y * 28.0, c, 0);
        w.cancel();
        assert_eq!(w.modifiers(), Modifiers::default());
    }
}
