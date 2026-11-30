//! Android gesture policy: native pointer identity, configurable shortcuts,
//! pen-only editing, and contact arbitration. The original desktop/iOS
//! touch interaction remains in the parent module.
use super::*;

impl Studio {
    #[cfg(target_os = "android")]
    pub(crate) fn poll_pen_buttons(&mut self, ctx: &egui::Context) {
        let buttons = winit::platform::android::take_stylus_buttons();
        if buttons == 0
            || self.settings_ui.open
            || ctx.egui_wants_keyboard_input()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || ctx.input(|i| i.pointer.primary_down() || i.any_touches())
        {
            return;
        }
        let shortcut = if buttons & 1 != 0 {
            self.prefs.touch.pen_button
        } else {
            self.prefs.touch.pen_button_secondary
        };
        self.fingers.pending_shortcut = shortcut.action();
    }

    /// Android: preserve native pen identity, track a gesture from its initial
    /// canvas press, and dispatch shortcuts only after every contact is up.
    pub(super) fn tablet_touch_navigate(&mut self, ctx: &egui::Context, resp: &mut egui::Response) {
        let frame = ctx.cumulative_frame_nr();
        if ctx.current_pass_index() > 0 || self.fingers.tablet_frame == Some(frame) {
            if self.fingers.suppress_frame {
                suppress_response(resp);
            }
            return;
        }
        self.fingers.tablet_frame = Some(frame);
        let prefs = self.prefs.touch.clone();
        let (events, now, focused) = ctx.input(|i| (i.events.clone(), i.time, i.focused));
        let was = self.fingers.nav;
        let mut suppress = was || self.fingers.blocked_until_up || self.fingers.suppress_release;
        let mut action = None;
        let mut canceled_finger = false;
        let mut pen_takeover = false;
        if !focused {
            if self.fingers.tablet_canvas || !self.fingers.precision.is_empty() {
                self.call_off_gesture();
            }
            let mut wheel = std::mem::take(&mut self.fingers.wheel);
            wheel.cancel();
            #[cfg(test)]
            let tablet_for_test = self.fingers.tablet_for_test;
            self.fingers = Default::default();
            #[cfg(test)]
            {
                self.fingers.tablet_for_test = tablet_for_test;
            }
            self.fingers.wheel = wheel;
            self.fingers.tablet_frame = Some(frame);
            self.fingers.suppress_frame = true;
            self.fingers.suppress_release = true;
            suppress_response(resp);
            return;
        }
        for e in events {
            let egui::Event::Touch { id, phase, pos, .. } = e else {
                continue;
            };
            let id = id.0;
            if id & PRECISION_ID != 0 {
                match phase {
                    TouchPhase::Start => {
                        if !self.fingers.precision.contains(&id) {
                            self.fingers.precision.push(id);
                        }
                        // Native palm rejection cancels the old finger before
                        // reporting the new stylus contact in the same frame.
                        // Do not swallow that new press together with the
                        // canceled finger's emulated release.
                        if canceled_finger
                            && focused
                            && self.fingers.down.is_empty()
                            && self.fingers.outside_contacts.is_empty()
                            && resp.rect.contains(pos)
                            && ctx.layer_id_at(pos) == Some(resp.layer_id)
                            && !self.panel_is_dragging()
                        {
                            suppress = false;
                            pen_takeover = true;
                            self.fingers.suppress_release = false;
                            action = None;
                        }
                        if self.fingers.tablet_canvas && !self.fingers.down.is_empty() {
                            self.call_off_gesture();
                            self.fingers.tablet_tap.invalid = true;
                            self.fingers.blocked_until_up = true;
                            suppress = true;
                        }
                    }
                    TouchPhase::End | TouchPhase::Cancel => {
                        self.fingers.precision.retain(|p| *p != id);
                        if phase == TouchPhase::Cancel {
                            self.call_off_gesture();
                            suppress = true;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            match phase {
                TouchPhase::Start => {
                    if self.fingers.down.is_empty() {
                        self.fingers.tablet_tap = Default::default();
                        self.fingers.tablet_canvas = resp.rect.contains(pos)
                            && ctx.layer_id_at(pos) == Some(resp.layer_id)
                            && self.fingers.precision.is_empty()
                            && self.fingers.outside_contacts.is_empty();
                        self.fingers.blocked_until_up = false;
                    }
                    if !self.fingers.tablet_canvas {
                        suppress = true;
                        if !self.fingers.outside_contacts.contains(&id) {
                            self.fingers.outside_contacts.push(id);
                        }
                        continue;
                    }
                    if !resp.rect.contains(pos) || ctx.layer_id_at(pos) != Some(resp.layer_id) {
                        self.fingers.tablet_tap.invalid = true;
                        self.fingers.blocked_until_up = true;
                    }
                    self.fingers.down.retain(|f| f.0 != id);
                    self.fingers.down.push((id, pos));
                    let count = self.fingers.down.len();
                    self.fingers.tablet_applied_hold = self.fingers.hold();
                    self.fingers.tablet_tap.begin(now, id, pos, count);
                    if count == 2 && self.fingers.tablet_tap.peak == 2 {
                        self.fingers.tablet_tap.initial_span = self.fingers.hold();
                        self.fingers.tablet_tap.last_span = self.fingers.hold();
                    }
                    if prefs.pen_only || count >= 2 {
                        if !self.fingers.nav {
                            self.call_off_gesture();
                        }
                        self.fingers.nav = true;
                        suppress = true;
                    }
                }
                TouchPhase::Move => {
                    let before = self.fingers.tablet_applied_hold;
                    let Some(f) = self.fingers.down.iter_mut().find(|f| f.0 == id) else {
                        continue;
                    };
                    let last = f.1;
                    f.1 = pos;
                    self.fingers.tablet_tap.moved(id, pos);
                    if self.fingers.down.len() == 2 {
                        self.fingers.tablet_tap.last_span = self.fingers.hold();
                    }
                    if self.fingers.nav && !self.fingers.blocked_until_up {
                        let mut pan = |d: egui::Vec2| {
                            self.view.center = self.view.center
                                - P::new(d.x as f64, d.y as f64) * (10.0 / self.view.scale as f64);
                        };
                        let hold = self.fingers.hold();
                        if let (Some((from, a)), Some((to, b))) = (before, hold) {
                            if !self.fingers.tablet_tap.invalid
                                && now - self.fingers.tablet_tap.start <= 0.32
                            {
                                continue;
                            }
                            if prefs.two_finger_pan {
                                pan(to - from);
                            }
                            if prefs.pinch_zoom && a > 1.0 && b > 1.0 {
                                self.view.zoom_at(resp.rect, to, b / a);
                            }
                            self.fingers.tablet_applied_hold = hold;
                        } else if prefs.pen_only
                            && prefs.one_finger_pan
                            && self.fingers.tablet_tap.peak == 1
                        {
                            pan(pos - last);
                        }
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    if phase == TouchPhase::Cancel {
                        canceled_finger = true;
                    }
                    if self.fingers.outside_contacts.contains(&id) {
                        suppress = true;
                    }
                    self.fingers.outside_contacts.retain(|p| *p != id);
                    if !self.fingers.down.iter().any(|f| f.0 == id) {
                        continue;
                    }
                    self.fingers.tablet_tap.moved(id, pos);
                    if phase == TouchPhase::Cancel {
                        self.fingers.tablet_tap.invalid = true;
                        self.fingers.tablet_tap.canceled = true;
                        self.call_off_gesture();
                        suppress = true;
                    }
                    self.fingers.down.retain(|f| f.0 != id);
                    // Adding/removing a finger changes the centroid without
                    // moving the view. Rebase, never pan across that jump.
                    self.fingers.tablet_applied_hold = self.fingers.hold();
                    if self.fingers.down.is_empty() {
                        if !self.fingers.blocked_until_up {
                            action = self.fingers.tablet_tap.finish(now, &prefs);
                        }
                        self.fingers.nav = false;
                        self.fingers.tablet_canvas = false;
                        self.fingers.blocked_until_up = false;
                    }
                }
            }
        }
        if !ctx.input(|i| i.any_touches()) {
            if !self.fingers.down.is_empty() || !self.fingers.precision.is_empty() {
                self.call_off_gesture();
                suppress = true;
            }
            self.fingers.down.clear();
            self.fingers.tablet_applied_hold = None;
            self.fingers.precision.clear();
            self.fingers.outside_contacts.clear();
            self.fingers.nav = false;
            self.fingers.tablet_canvas = false;
            self.fingers.blocked_until_up = false;
            self.fingers.tablet_tap = Default::default();
        }
        let mut open_context = None;
        if resp.long_touched()
            && self.fingers.tablet_canvas
            && self.fingers.down.len() == 1
            && self.fingers.tablet_tap.peak == 1
            && !self.fingers.tablet_tap.invalid
            && !self.fingers.blocked_until_up
            && self.fingers.precision.is_empty()
            && self.fingers.outside_contacts.is_empty()
            && !self.panel_is_dragging()
        {
            let pos = self.fingers.down[0].1;
            self.call_off_gesture();
            self.fingers.blocked_until_up = true;
            self.fingers.tablet_tap.canceled = true;
            suppress = true;
            if prefs.long_press_menu {
                open_context = Some(pos);
            } else {
                action = prefs.long_press.action();
            }
        } else if resp.long_touched() && !prefs.long_press_menu {
            resp.flags.remove(Flags::LONG_TOUCHED);
        }
        self.fingers.suppress_frame = suppress
            || self.fingers.nav
            || self.fingers.blocked_until_up
            || !self.fingers.outside_contacts.is_empty()
            || self.panel_is_dragging();
        // The emulated mouse release can arrive one frame after Touch::End.
        // Keep it from turning the completed gesture into a canvas click.
        self.fingers.suppress_release =
            self.fingers.suppress_frame && ctx.input(|i| i.pointer.primary_down());
        if self.fingers.suppress_frame {
            suppress_response(resp);
        }
        if pen_takeover && !self.fingers.suppress_frame {
            resp.flags
                .remove(Flags::CLICKED | Flags::FAKE_PRIMARY_CLICKED | Flags::DRAG_STOPPED);
        }
        if let Some(pos) = open_context {
            resp.flags
                .insert(Flags::LONG_TOUCHED | Flags::HOVERED | Flags::CONTAINS_POINTER);
            resp.interact_pointer_pos_or_nan = pos;
        }
        if let Some(a) = action {
            if !ctx.egui_wants_keyboard_input() && !egui::Popup::is_any_open(ctx) {
                self.fingers.pending_shortcut = Some(a);
            }
        }
    }
}
