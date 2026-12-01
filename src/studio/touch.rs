//! Two fingers on the canvas: a pinch zooms about the place between them
//! and a drag pans, whatever the tool, as on any touch screen. (A
//! trackpad's pinch and scroll come as a zoom and a scroll, and are the
//! canvas's own to handle.)
//!
//! The first finger down is a press like any other, and the tool in hand
//! has begun on it by the time the second lands. That's called off, nothing
//! changed, and the tool sits out until every finger is up: the last one
//! leaving doesn't draw, select or let go of anything.

use crate::app::Studio;
use eframe::egui::{self, Pos2, TouchPhase, response::Flags};
use zigzag::geom::P;

use crate::commands::Action;

#[cfg(any(target_os = "android", test))]
mod tablet;
// Run the actual native Android contact policy in the host regression suite.
#[cfg(test)]
#[path = "../../vendor/winit/src/platform_impl/android/contact_router.rs"]
mod android_contact_router;
/// Native Android adapter marks precision pointers with this bit.
const PRECISION_ID: u64 = 1 << 63;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    None,
    Undo,
    Redo,
    Fit,
    Deselect,
    SelectAll,
    PlayPause,
    SelectTool,
    NodeTool,
    Duplicate,
    Group,
    Ungroup,
}
impl Shortcut {
    pub const ALL: [Self; 12] = [
        Self::None,
        Self::Undo,
        Self::Redo,
        Self::Fit,
        Self::Deselect,
        Self::SelectAll,
        Self::PlayPause,
        Self::SelectTool,
        Self::NodeTool,
        Self::Duplicate,
        Self::Group,
        Self::Ungroup,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Fit => "fit",
            Self::Deselect => "deselect",
            Self::SelectAll => "select-all",
            Self::PlayPause => "play-pause",
            Self::SelectTool => "select-tool",
            Self::NodeTool => "node-tool",
            Self::Duplicate => "duplicate",
            Self::Group => "group",
            Self::Ungroup => "ungroup",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Fit => "Zoom to Fit",
            Self::Deselect => "Deselect",
            Self::SelectAll => "Select All",
            Self::PlayPause => "Play / Pause",
            Self::SelectTool => "Selection Tool",
            Self::NodeTool => "Direct Selection Tool",
            Self::Duplicate => "Duplicate",
            Self::Group => "Group",
            Self::Ungroup => "Ungroup",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.key() == s)
    }
    fn action(self) -> Option<Action> {
        use crate::app::Tool;
        Some(match self {
            Self::None => return None,
            Self::Undo => Action::Undo,
            Self::Redo => Action::Redo,
            Self::Fit => Action::ZoomFit,
            Self::Deselect => Action::Deselect,
            Self::SelectAll => Action::SelectAll,
            Self::PlayPause => Action::PlayPause,
            Self::SelectTool => Action::Tool(Tool::Select),
            Self::NodeTool => Action::Tool(Tool::Direct),
            Self::Duplicate => Action::Duplicate,
            Self::Group => Action::Group,
            Self::Ungroup => Action::Ungroup,
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct TouchPrefs {
    pub pen_only: bool,
    pub detach_on_header_drag: bool,
    pub modifier_bar: bool,
    pub modifier_position: Option<[f32; 2]>,
    pub palm_rejection: bool,
    pub one_finger_pan: bool,
    pub pinch_zoom: bool,
    pub fast_pinch_fit: bool,
    pub long_press_menu: bool,
    pub long_press: Shortcut,
    pub pen_button: Shortcut,
    pub pen_button_secondary: Shortcut,
    pub two_finger_pan: bool,
    pub two_tap: Shortcut,
    pub three_tap: Shortcut,
}
impl Default for TouchPrefs {
    fn default() -> Self {
        Self {
            pen_only: false,
            detach_on_header_drag: false,
            modifier_bar: false,
            modifier_position: None,
            palm_rejection: true,
            one_finger_pan: true,
            pinch_zoom: true,
            fast_pinch_fit: false,
            long_press_menu: true,
            long_press: Shortcut::None,
            pen_button: Shortcut::None,
            pen_button_secondary: Shortcut::None,
            two_finger_pan: true,
            two_tap: Shortcut::Undo,
            three_tap: Shortcut::Redo,
        }
    }
}
impl TouchPrefs {
    pub fn read(v: &serde_json::Value) -> Self {
        let d = Self::default();
        Self {
            pen_only: v["pen_only"].as_bool().unwrap_or(d.pen_only),
            detach_on_header_drag: v["detach_on_header_drag"].as_bool().unwrap_or(false),
            modifier_bar: v["modifier_bar"].as_bool().unwrap_or(d.modifier_bar),
            modifier_position: v["modifier_position"].as_array().and_then(|a| {
                let x = a.first()?.as_f64()? as f32;
                let y = a.get(1)?.as_f64()? as f32;
                (x.is_finite() && y.is_finite()).then_some([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)])
            }),
            palm_rejection: v["palm_rejection"].as_bool().unwrap_or(d.palm_rejection),
            one_finger_pan: v["one_finger_pan"].as_bool().unwrap_or(d.one_finger_pan),
            pinch_zoom: v["pinch_zoom"].as_bool().unwrap_or(d.pinch_zoom),
            fast_pinch_fit: v["fast_pinch_fit"].as_bool().unwrap_or(d.fast_pinch_fit),
            long_press_menu: v["long_press_menu"].as_bool().unwrap_or(d.long_press_menu),
            long_press: v["long_press"]
                .as_str()
                .and_then(Shortcut::from_key)
                .unwrap_or(d.long_press),
            pen_button: v["pen_button"]
                .as_str()
                .and_then(Shortcut::from_key)
                .unwrap_or(d.pen_button),
            pen_button_secondary: v["pen_button_secondary"]
                .as_str()
                .and_then(Shortcut::from_key)
                .unwrap_or(d.pen_button_secondary),
            two_finger_pan: v["two_finger_pan"].as_bool().unwrap_or(d.two_finger_pan),
            two_tap: v["two_tap"]
                .as_str()
                .and_then(Shortcut::from_key)
                .unwrap_or(d.two_tap),
            three_tap: v["three_tap"]
                .as_str()
                .and_then(Shortcut::from_key)
                .unwrap_or(d.three_tap),
        }
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"pen_only":self.pen_only,"detach_on_header_drag":self.detach_on_header_drag,"modifier_bar":self.modifier_bar,"modifier_position":self.modifier_position,"palm_rejection":self.palm_rejection,
            "one_finger_pan":self.one_finger_pan,"pinch_zoom":self.pinch_zoom,"fast_pinch_fit":self.fast_pinch_fit,"long_press_menu":self.long_press_menu,
            "long_press":self.long_press.key(),"pen_button":self.pen_button.key(),"pen_button_secondary":self.pen_button_secondary.key(),
            "two_finger_pan":self.two_finger_pan,"two_tap":self.two_tap.key(),"three_tap":self.three_tap.key()})
    }
}
#[derive(Default)]
struct Tap {
    start: f64,
    peak: usize,
    origins: Vec<(u64, Pos2)>,
    invalid: bool,
    canceled: bool,
    initial_span: Option<(Pos2, f32)>,
    last_span: Option<(Pos2, f32)>,
}
impl Tap {
    fn begin(&mut self, now: f64, id: u64, pos: Pos2, count: usize) {
        if count == 1 && self.origins.is_empty() {
            self.start = now;
        }
        if self.origins.iter().any(|(old, _)| *old == id) {
            self.invalid = true;
        }
        self.origins.push((id, pos));
        self.peak = self.peak.max(count);
        if self.origins.len() > self.peak {
            self.invalid = true;
            self.canceled = true;
        }
    }
    fn moved(&mut self, id: u64, pos: Pos2) {
        if self
            .origins
            .iter()
            .find(|(old, _)| *old == id)
            .is_some_and(|(_, start)| start.distance(pos) > 12.0)
        {
            self.invalid = true;
        }
    }
    fn finish(&mut self, now: f64, prefs: &TouchPrefs) -> Option<Action> {
        let old = std::mem::take(self);
        if old.canceled {
            return None;
        }
        if prefs.fast_pinch_fit
            && prefs.pinch_zoom
            && old.peak == 2
            && now - old.start <= 0.35
            && let (Some((center, initial)), Some((end, span))) = (old.initial_span, old.last_span)
            && initial >= 30.0
            && span <= initial * 0.50
            && center.distance(end) < 60.0
        {
            return Some(Action::ZoomFit);
        }
        if old.invalid || now - old.start > 0.32 {
            return None;
        }
        match old.peak {
            2 => prefs.two_tap.action(),
            3 => prefs.three_tap.action(),
            _ => None,
        }
    }
}

/// The fingers on the screen, as of the last touch seen. (Kept here, one
/// touch at a time, rather than read from egui's own account of a pinch:
/// that one starts over in any frame a finger lands in, and so loses what
/// the fingers did in a frame that was slow to come.)
#[derive(Default)]
pub struct Fingers {
    /// Which, and where each is.
    down: Vec<(u64, Pos2)>,
    /// Two of them are moving the view: until every one is up, the tools
    /// sit out.
    pub nav: bool,
    /// Latched touch modifiers; never synthesize keyboard shortcuts.
    pub(crate) wheel: crate::modifier_wheel::Wheel,
    tablet_tap: Tap,
    // Last centroid/span applied to the camera. Unlike raw touch positions,
    // this is not advanced while a possible two-finger tap is pending.
    tablet_applied_hold: Option<(Pos2, f32)>,
    tablet_canvas: bool,
    precision: Vec<u64>,
    blocked_until_up: bool,
    outside_contacts: Vec<u64>,
    pub pending_shortcut: Option<Action>,
    tablet_frame: Option<u64>,
    suppress_frame: bool,
    suppress_release: bool,
    #[cfg(test)]
    tablet_for_test: bool,
}

impl Fingers {
    /// The middle of two fingers or more, and how far from it they are.
    fn hold(&self) -> Option<(Pos2, f32)> {
        if self.down.len() < 2 {
            return None;
        }
        let n = self.down.len() as f32;
        let mid = self
            .down
            .iter()
            .fold(egui::Vec2::ZERO, |sum, f| sum + f.1.to_vec2())
            / n;
        let mid = mid.to_pos2();
        let apart = self.down.iter().map(|f| f.1.distance(mid)).sum::<f32>() / n;
        Some((mid, apart))
    }
}

fn suppress_response(resp: &mut egui::Response) {
    resp.flags.remove(
        Flags::HOVERED
            | Flags::CONTAINS_POINTER
            | Flags::CLICKED
            | Flags::FAKE_PRIMARY_CLICKED
            | Flags::LONG_TOUCHED
            | Flags::DRAG_STARTED
            | Flags::DRAGGED
            | Flags::DRAG_STOPPED
            | Flags::IS_POINTER_BUTTON_DOWN_ON,
    );
    resp.interact_pointer_pos_or_nan = Pos2::NAN;
}

impl Studio {
    /// Merge the on-screen modifiers with the real keyboard, only for
    /// editor interactions (not text fields or keyboard shortcuts).
    pub(crate) fn tablet_workspace(&self) -> bool {
        #[cfg(test)]
        if self.fingers.tablet_for_test {
            return true;
        }
        crate::platform::TABLET_WORKSPACE
    }

    #[cfg(test)]
    pub(crate) fn enable_tablet_workspace_for_test(&mut self) {
        self.fingers.tablet_for_test = true;
    }

    pub(crate) fn edit_modifiers(&self, ctx: &egui::Context) -> egui::Modifiers {
        let physical = ctx.input(|i| i.modifiers);
        if crate::platform::TABLET_WORKSPACE && self.prefs.touch.modifier_bar {
            physical | self.fingers.wheel.modifiers()
        } else {
            physical
        }
    }

    /// Once a frame, with the canvas's response before any tool has seen
    /// it: move the view with two fingers, and keep the tools out of it.
    pub(crate) fn touch_navigate(&mut self, ctx: &egui::Context, resp: &mut egui::Response) {
        #[cfg(target_os = "android")]
        {
            self.tablet_touch_navigate(ctx, resp);
        }
        #[cfg(not(target_os = "android"))]
        {
            #[cfg(test)]
            if self.fingers.tablet_for_test {
                self.tablet_touch_navigate(ctx, resp);
                return;
            }
            self.desktop_touch_navigate(ctx, resp);
        }
    }

    #[cfg(not(target_os = "android"))]
    fn desktop_touch_navigate(&mut self, ctx: &egui::Context, resp: &mut egui::Response) {
        let (touches, any, left) = ctx.input(|i| {
            let touches: Vec<(u64, TouchPhase, Pos2)> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Touch { id, phase, pos, .. } => Some((id.0, *phase, *pos)),
                    _ => None,
                })
                .collect();
            // (The app sent to the background, or the window left, mid-
            // gesture: the touches' ends may never come.)
            let left = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(false)));
            (touches, i.any_touches(), left)
        });
        if left {
            self.fingers.down.clear();
        }
        let was = self.fingers.nav;
        // (It starts with a finger that pressed the canvas: one holding a
        // slider in a panel isn't half of a pinch.)
        let on_canvas = was || resp.is_pointer_button_down_on();
        for (id, phase, pos) in touches {
            match phase {
                TouchPhase::Start => {
                    self.fingers.down.retain(|f| f.0 != id);
                    self.fingers.down.push((id, pos));
                    if on_canvas && self.fingers.down.len() >= 2 && !self.fingers.nav {
                        self.fingers.nav = true;
                        self.call_off_gesture();
                    }
                }
                TouchPhase::Move => {
                    let before = self.fingers.hold();
                    if let Some(f) = self.fingers.down.iter_mut().find(|f| f.0 == id) {
                        f.1 = pos;
                    }
                    if let (true, Some((from, was_apart)), Some((to, apart))) =
                        (self.fingers.nav, before, self.fingers.hold())
                    {
                        // What was between the fingers stays between them:
                        // along with them first, then scaled about where
                        // they are now.
                        let d = to - from;
                        self.view.center = self.view.center
                            - P::new(d.x as f64, d.y as f64) * (10.0 / self.view.scale as f64);
                        if was_apart > 1.0 && apart > 1.0 {
                            self.view.zoom_at(resp.rect, to, apart / was_apart);
                        }
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    self.fingers.down.retain(|f| f.0 != id);
                }
            }
        }
        // (By egui's count too: a touch whose end never came isn't held
        // against the next.)
        if !any {
            self.fingers.down.clear();
        }
        if self.fingers.down.is_empty() {
            self.fingers.nav = false;
        }
        // (The frame the fingers leave in included: a release there is the
        // end of the gesture, not a click.)
        if was || self.fingers.nav {
            resp.flags.remove(
                Flags::HOVERED
                    | Flags::CONTAINS_POINTER
                    | Flags::CLICKED
                    | Flags::FAKE_PRIMARY_CLICKED
                    | Flags::LONG_TOUCHED
                    | Flags::DRAG_STARTED
                    | Flags::DRAGGED
                    | Flags::DRAG_STOPPED
                    | Flags::IS_POINTER_BUTTON_DOWN_ON,
            );
            resp.interact_pointer_pos_or_nan = Pos2::NAN;
        }
    }

    /// Drop what the tool in hand began on the press that's still down,
    /// the document and the path being drawn as they were before it.
    pub(crate) fn call_off_gesture(&mut self) {
        self.cancel_reference_drag();
        // Something being moved, sized or turned.
        if let Some(d) = self.drag.take() {
            self.doc = d.base;
            self.dirty |= d.split;
        }
        // A point, a handle or a corner.
        self.cancel_point_drag();
        self.marquee = None;
        self.panning = false;
        // A stitch angle or a start or end marker, changed as it's dragged.
        let live = self.angle_drag.take().is_some() | self.view_tools.marker_drag.take().is_some();
        if live && self.editing {
            self.doc = self.stable.clone();
            self.undo.pop();
            self.editing = false;
            self.dirty = true;
        }
        if std::mem::take(&mut self.view_tools.measuring) {
            self.view_tools.measure = None;
        }
        // A shape, a stroke or a loop being drawn.
        self.shapes.call_off();
        self.brush.call_off();
        self.gesture = Default::default();
        self.view_tools.lasso.clear();
        self.view_tools.build.cancel();
        // The point the Pen or the Curvature tool placed on the press.
        if self.view_tools.pen_press.take().is_some() {
            self.view_tools.pen = self.view_tools.pen_base.clone();
            if self.view_tools.pen.is_empty() {
                self.view_tools.pen_continue = None;
            }
        }
        self.view_tools.curve.call_off();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Tool;
    use eframe::egui::{Event, TouchDeviceId, TouchId, Vec2};
    use egui_kittest::Harness;

    fn harness() -> Harness<'static, Studio> {
        let path =
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(Some(path), None),
            );
        h.run_steps(4);
        h
    }

    /// A finger, as a touch screen reports it: the touch itself, and (for
    /// the first one down) the pointer it stands in for.
    fn finger(h: &mut Harness<'_, Studio>, id: u64, phase: TouchPhase, pos: Pos2) {
        h.event(Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(id),
            phase,
            pos,
            force: None,
        });
        if id == 0 || id & PRECISION_ID != 0 {
            match phase {
                TouchPhase::Start => {
                    h.event(Event::PointerMoved(pos));
                    h.event(Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Default::default(),
                    });
                }
                TouchPhase::Move => h.event(Event::PointerMoved(pos)),
                TouchPhase::End | TouchPhase::Cancel => {
                    h.event(Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Default::default(),
                    });
                    h.event(Event::PointerGone);
                }
            }
        }
        h.run_steps(1);
    }

    /// Two fingers down at `a` and `b`, moved to `a2` and `b2` in steps,
    /// and lifted (the first one down last).
    fn two_fingers(h: &mut Harness<'_, Studio>, a: Pos2, b: Pos2, a2: Pos2, b2: Pos2) {
        finger(h, 0, TouchPhase::Start, a);
        // (The first is already going somewhere when the second lands.)
        finger(h, 0, TouchPhase::Move, a + Vec2::new(12.0, 9.0));
        finger(h, 0, TouchPhase::Move, a);
        finger(h, 1, TouchPhase::Start, b);
        for k in 1..=8 {
            let t = k as f32 / 8.0;
            finger(h, 0, TouchPhase::Move, a + (a2 - a) * t);
            finger(h, 1, TouchPhase::Move, b + (b2 - b) * t);
        }
        finger(h, 1, TouchPhase::End, b2);
        finger(h, 0, TouchPhase::Move, a2 + Vec2::new(20.0, 0.0));
        finger(h, 0, TouchPhase::End, a2 + Vec2::new(20.0, 0.0));
        h.run_steps(2);
    }

    #[test]
    fn two_fingers_zoom_and_pan_the_view() {
        let mut h = harness();
        let rect = h.state().canvas_rect;
        let c = rect.center();
        let before = h.state().view;
        // Apart: twice as far from each other, about the same middle.
        let (a, b) = (c + Vec2::new(-50.0, 0.0), c + Vec2::new(50.0, 0.0));
        let (a2, b2) = (c + Vec2::new(-100.0, 0.0), c + Vec2::new(100.0, 0.0));
        let under = before.to_design(rect, c);
        two_fingers(&mut h, a, b, a2, b2);
        let zoomed = h.state().view;
        assert!(
            (zoomed.scale / before.scale - 2.0).abs() < 0.05,
            "{} from {}",
            zoomed.scale,
            before.scale
        );
        // What was between the fingers still is.
        let now = zoomed.to_screen(rect, under);
        assert!((now - c).length() < 1.5, "{now:?} for {c:?}");
        // Together, the same way: the view goes along, no nearer or further.
        let by = Vec2::new(120.0, -60.0);
        two_fingers(&mut h, a, b, a + by, b + by);
        let panned = h.state().view;
        assert!((panned.scale - zoomed.scale).abs() < 1e-3);
        let now = panned.to_screen(rect, under);
        assert!((now - (c + by)).length() < 1.5, "{now:?}");
        assert!(
            !h.state().fingers.nav,
            "and it's over when the fingers are up"
        );
    }

    #[test]
    fn a_pinch_that_comes_all_in_one_frame_is_all_there() {
        // A frame slow to come has the fingers landing and moving in it:
        // none of the way they went is lost.
        let mut h = harness();
        let rect = h.state().canvas_rect;
        let c = rect.center();
        let before = h.state().view;
        let touch = |id: u64, phase: TouchPhase, pos: Pos2| Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(id),
            phase,
            pos,
            force: None,
        };
        let (a, b) = (c + Vec2::new(-40.0, 0.0), c + Vec2::new(40.0, 0.0));
        h.event(touch(0, TouchPhase::Start, a));
        h.event(Event::PointerMoved(a));
        h.event(Event::PointerButton {
            pos: a,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        });
        h.event(touch(1, TouchPhase::Start, b));
        for k in 1..=4 {
            let out = Vec2::new(10.0 * k as f32, 0.0);
            h.event(touch(0, TouchPhase::Move, a - out));
            h.event(Event::PointerMoved(a - out));
            h.event(touch(1, TouchPhase::Move, b + out));
        }
        h.run_steps(1);
        let now = h.state().view;
        assert!(
            (now.scale / before.scale - 2.0).abs() < 0.01,
            "{} from {}",
            now.scale,
            before.scale
        );
        finger(&mut h, 1, TouchPhase::End, b);
        finger(&mut h, 0, TouchPhase::End, a);
        h.run_steps(2);
        assert!(!h.state().fingers.nav);
    }

    #[test]
    fn a_second_finger_calls_off_what_the_first_began() {
        let mut h = harness();
        let rect = h.state().canvas_rect;
        let c = rect.center();
        let (a, b) = (c + Vec2::new(-60.0, 10.0), c + Vec2::new(60.0, -10.0));
        let (a2, b2) = (c + Vec2::new(-90.0, 40.0), c + Vec2::new(90.0, 20.0));
        let svg = h.state().doc.to_svg().unwrap();
        let (shapes, undo) = (h.state().doc.shapes.len(), h.state().undo.len());
        let unchanged = |h: &Harness<'_, Studio>, what: &str| {
            let s = h.state();
            assert_eq!(s.doc.shapes.len(), shapes, "{what}: a shape more or less");
            assert_eq!(s.doc.to_svg().unwrap(), svg, "{what}: the document changed");
            assert_eq!(s.undo.len(), undo, "{what}: an undo step");
            assert!(
                s.drag.is_none() && s.marquee.is_none(),
                "{what}: still dragging"
            );
        };
        // Selecting: nothing is moved, and no selection box is left open.
        let all: Vec<usize> = (0..shapes).collect();
        h.state_mut().set_selection(&all);
        h.run_steps(1);
        two_fingers(&mut h, a, b, a2, b2);
        unchanged(&h, "Selection");
        // Drawing: no rectangle, stroke or blob from a pinch.
        for tool in [
            Tool::Shape,
            Tool::Brush,
            Tool::Blob,
            Tool::Lasso,
            Tool::Knife,
            Tool::PathEraser,
        ] {
            h.state_mut().tool = tool;
            h.run_steps(2);
            two_fingers(&mut h, a, b, a2, b2);
            unchanged(&h, &format!("{tool:?}"));
        }
        // The Pen and the Curvature tool place a point on the press: it's
        // taken back, and the path so far is kept.
        h.state_mut().set_selection(&[]);
        for tool in [Tool::Pen, Tool::Curvature, Tool::QuickDraw] {
            h.state_mut().tool = tool;
            h.run_steps(2);
            // (On the cloth beside the design.)
            let at = Pos2::new(rect.left() + 60.0, rect.bottom() - 60.0);
            finger(&mut h, 0, TouchPhase::Start, at);
            finger(&mut h, 0, TouchPhase::End, at);
            let drawn = |h: &Harness<'_, Studio>| {
                let v = &h.state().view_tools;
                v.pen.len() + v.curve.pts.len()
            };
            assert_eq!(drawn(&h), 1, "{tool:?}: a tap places a point");
            two_fingers(&mut h, a, b, a2, b2);
            assert_eq!(drawn(&h), 1, "{tool:?}: a pinch doesn't");
            unchanged(&h, &format!("{tool:?}"));
            h.key_press(egui::Key::Escape);
            h.run_steps(2);
        }
    }

    #[test]
    fn one_finger_still_works_the_tool_after_a_pinch() {
        let mut h = harness();
        let rect = h.state().canvas_rect;
        let c = rect.center();
        two_fingers(
            &mut h,
            c + Vec2::new(-60.0, 0.0),
            c + Vec2::new(60.0, 0.0),
            c + Vec2::new(-80.0, 0.0),
            c + Vec2::new(80.0, 0.0),
        );
        let shapes = h.state().doc.shapes.len();
        h.state_mut().tool = Tool::Shape;
        h.run_steps(2);
        let at = Pos2::new(rect.left() + 60.0, rect.bottom() - 160.0);
        finger(&mut h, 0, TouchPhase::Start, at);
        for k in 1..=6 {
            finger(
                &mut h,
                0,
                TouchPhase::Move,
                at + Vec2::splat(15.0 * k as f32),
            );
        }
        finger(&mut h, 0, TouchPhase::End, at + Vec2::splat(90.0));
        h.run_steps(2);
        assert_eq!(h.state().doc.shapes.len(), shapes + 1);
    }

    #[test]
    fn tablet_tap_shortcuts_only_fire_once_and_never_on_drag_or_cancel() {
        let prefs = TouchPrefs::default();
        let mut tap = Tap::default();
        let a = Pos2::new(100.0, 100.0);
        let b = Pos2::new(180.0, 100.0);
        tap.begin(1.0, 0, a, 1);
        tap.begin(1.03, 1, b, 2);
        assert_eq!(tap.finish(1.15, &prefs), Some(Action::Undo));
        assert_eq!(tap.finish(1.16, &prefs), None);
        tap.begin(2.0, 0, a, 1);
        tap.begin(2.03, 1, b, 2);
        tap.begin(2.04, 2, b + Vec2::Y * 50.0, 3);
        assert_eq!(tap.finish(2.18, &prefs), Some(Action::Redo));
        tap.begin(3.0, 0, a, 1);
        tap.begin(3.03, 1, b, 2);
        tap.moved(1, b + Vec2::X * 30.0);
        assert_eq!(tap.finish(3.15, &prefs), None);
        tap.begin(4.0, 0, a, 1);
        tap.begin(4.03, 1, b, 2);
        tap.invalid = true;
        assert_eq!(tap.finish(4.15, &prefs), None);
        tap.begin(5.0, 0, a, 1);
        tap.begin(5.03, 1, b, 2);
        assert_eq!(tap.finish(5.5, &prefs), None);
    }

    #[test]
    fn fast_pinch_fit_never_turns_a_pan_or_cancel_into_a_shortcut() {
        let prefs = TouchPrefs {
            fast_pinch_fit: true,
            ..Default::default()
        };
        let center = Pos2::new(100.0, 100.0);
        let pinch = || Tap {
            start: 1.0,
            peak: 2,
            invalid: true,
            initial_span: Some((center, 80.0)),
            last_span: Some((center, 30.0)),
            ..Default::default()
        };
        assert_eq!(pinch().finish(1.25, &prefs), Some(Action::ZoomFit));
        assert_eq!(pinch().finish(1.5, &prefs), None);
        let mut pan = pinch();
        pan.last_span = Some((center + egui::Vec2::X * 100.0, 30.0));
        assert_eq!(pan.finish(1.25, &prefs), None);
        let mut canceled = pinch();
        canceled.canceled = true;
        assert_eq!(canceled.finish(1.25, &prefs), None);
    }

    #[test]
    fn tablet_preferences_roundtrip_and_migrate() {
        let mut p = TouchPrefs::default();
        p.pen_only = true;
        p.detach_on_header_drag = true;
        p.modifier_bar = true;
        p.modifier_position = Some([0.25, 0.75]);
        p.palm_rejection = false;
        p.one_finger_pan = false;
        p.pinch_zoom = false;
        p.fast_pinch_fit = true;
        p.long_press_menu = false;
        p.long_press = Shortcut::Fit;
        p.pen_button = Shortcut::Undo;
        p.pen_button_secondary = Shortcut::Redo;
        p.two_finger_pan = false;
        p.two_tap = Shortcut::Fit;
        p.three_tap = Shortcut::None;
        assert_eq!(TouchPrefs::read(&p.json()), p);
        assert_eq!(
            TouchPrefs::read(&serde_json::Value::Null),
            TouchPrefs::default()
        );
        assert_eq!(
            TouchPrefs::read(&serde_json::json!({"two_tap":"unknown"})),
            TouchPrefs::default()
        );
    }

    #[test]
    fn quickdraw_pen_and_independent_command_contact_with_palm_rejection() {
        use android_contact_router::{CommandInput, Contact, Phase};
        let mut h = harness();
        h.state_mut().fingers.tablet_for_test = true;
        h.state_mut().prefs.touch.pen_only = true;
        h.state_mut().prefs.touch.palm_rejection = true;
        h.state_mut().set_tool(Tool::QuickDraw);
        h.run_steps(2);
        let rect = h.state().canvas_rect;
        let c = rect.left_bottom() + Vec2::new(64., -64.);
        let mut router = CommandInput::new();
        router.set_region(Some((c.x as f64, c.y as f64, 42.)));
        let at = Contact {
            device: 1,
            x: c.x as f64,
            y: c.y as f64,
        };
        assert!(router.capture(1, Phase::Started, at, 0, true));
        assert!(!router.capture(PRECISION_ID, Phase::Started, at, 0, false));
        let a = rect.left_top() + Vec2::new(150., 150.);
        let pen = |h: &mut Harness<'_, Studio>, p| {
            finger(h, PRECISION_ID, TouchPhase::Start, p);
            finger(h, PRECISION_ID, TouchPhase::End, p);
            h.run_steps(2);
        };
        pen(&mut h, a);
        h.state_mut().fingers.wheel.start(c, c, 0);
        pen(&mut h, a + Vec2::new(120., 50.));
        assert!(router.capture(1, Phase::Ended, at, 600_000_000, true));
        h.state_mut().fingers.wheel.end(c, 600_000_000, false);
        pen(&mut h, a + Vec2::new(240., 0.));
        assert_eq!(
            h.state()
                .view_tools
                .curve
                .pts
                .iter()
                .map(|p| p.1)
                .collect::<Vec<_>>(),
            [true, false, true]
        );
        assert!(!h.state().fingers.nav);
    }

    #[test]
    fn canceled_palm_and_pen_press_in_the_same_frame_can_begin_a_shape() {
        let mut h = harness();
        h.state_mut().fingers.tablet_for_test = true;
        h.state_mut().prefs.touch.pen_only = true;
        h.state_mut().prefs.touch.one_finger_pan = false;
        h.state_mut().tool = Tool::Shape;
        h.run_steps(2);
        let rect = h.state().canvas_rect;
        let a = rect.left_top() + Vec2::new(70.0, 100.0);
        let b = a + Vec2::new(100.0, 120.0);
        let n = h.state().doc.shapes.len();
        finger(&mut h, 0, TouchPhase::Start, a);
        let outside = Pos2::new(-10000.0, -10000.0);
        h.event(Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(0),
            phase: TouchPhase::Cancel,
            pos: a,
            force: None,
        });
        h.event(Event::PointerMoved(outside));
        h.event(Event::PointerButton {
            pos: outside,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        });
        h.event(Event::PointerGone);
        h.event(Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(PRECISION_ID),
            phase: TouchPhase::Start,
            pos: b,
            force: None,
        });
        h.event(Event::PointerMoved(b));
        h.event(Event::PointerButton {
            pos: b,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        });
        h.run_steps(1);
        for k in 1..=6 {
            finger(
                &mut h,
                PRECISION_ID,
                TouchPhase::Move,
                b + Vec2::splat(k as f32 * 15.0),
            );
        }
        finger(&mut h, PRECISION_ID, TouchPhase::End, b + Vec2::splat(90.0));
        h.run_steps(2);
        assert_eq!(h.state().doc.shapes.len(), n + 1);
    }

    #[test]
    fn tablet_pen_mode_blocks_finger_shapes_but_allows_precision_pointer() {
        let mut h = harness();
        h.state_mut().fingers.tablet_for_test = true;
        h.state_mut().prefs.touch.pen_only = true;
        h.state_mut().prefs.touch.one_finger_pan = false;
        h.state_mut().tool = Tool::Shape;
        h.run_steps(2);
        let rect = h.state().canvas_rect;
        let at = Pos2::new(rect.left() + 60.0, rect.bottom() - 160.0);
        let shapes = h.state().doc.shapes.len();
        finger(&mut h, 0, TouchPhase::Start, at);
        for k in 1..=6 {
            finger(
                &mut h,
                0,
                TouchPhase::Move,
                at + Vec2::splat(k as f32 * 15.0),
            );
        }
        finger(&mut h, 0, TouchPhase::End, at + Vec2::splat(90.0));
        h.run_steps(2);
        assert_eq!(h.state().doc.shapes.len(), shapes);
        finger(&mut h, PRECISION_ID, TouchPhase::Start, at);
        for k in 1..=6 {
            finger(
                &mut h,
                PRECISION_ID,
                TouchPhase::Move,
                at + Vec2::splat(k as f32 * 15.0),
            );
        }
        finger(
            &mut h,
            PRECISION_ID,
            TouchPhase::End,
            at + Vec2::splat(90.0),
        );
        h.run_steps(2);
        assert_eq!(h.state().doc.shapes.len(), shapes + 1);
    }

    #[test]
    fn tablet_pan_keeps_movement_before_tap_threshold() {
        let mut h = harness();
        h.state_mut().enable_tablet_workspace_for_test();
        h.state_mut().prefs.touch.pinch_zoom = false;
        h.state_mut().prefs.touch.two_finger_pan = true;
        let mid = h.state().canvas_rect.center();
        let a = mid - Vec2::X * 80.0;
        let b = mid + Vec2::X * 80.0;
        let before = h.state().view.center;
        let scale = h.state().view.scale;
        finger(&mut h, 0, TouchPhase::Start, a);
        finger(&mut h, 1, TouchPhase::Start, b);
        for dx in [4.0, 8.0, 16.0, 24.0] {
            finger(&mut h, 0, TouchPhase::Move, a + Vec2::X * dx);
            finger(&mut h, 1, TouchPhase::Move, b + Vec2::X * dx);
        }
        let expected = before - P::new(24.0, 0.0) * (10.0 / scale as f64);
        assert!((h.state().view.center - expected).len() < 0.01);
        finger(&mut h, 1, TouchPhase::End, b + Vec2::X * 24.0);
        finger(&mut h, 0, TouchPhase::End, a + Vec2::X * 24.0);
    }

    #[test]
    fn tablet_two_finger_undo_removes_only_the_last_draft_pen_point() {
        for pen_only in [false, true] {
            let mut h = harness();
            h.state_mut().fingers.tablet_for_test = true;
            h.state_mut().prefs.touch.pen_only = pen_only;
            h.state_mut().prefs.touch.two_tap = Shortcut::Undo;
            h.state_mut().set_selection(&[]);
            h.state_mut().tool = Tool::Pen;
            h.run_steps(2);
            let r = h.state().canvas_rect;
            let a = r.left_top() + Vec2::new(90.0, 140.0);
            let b = a + Vec2::new(80.0, 90.0);
            let c = b + Vec2::new(100.0, -30.0);
            let svg = h.state().doc.to_svg().unwrap();
            let history = h.state().undo.len();
            let id = if pen_only { PRECISION_ID } else { 0 };
            for pos in [a, b, c] {
                finger(&mut h, id, TouchPhase::Start, pos);
                finger(&mut h, id, TouchPhase::End, pos);
                h.run_steps(2);
            }
            assert_eq!(h.state().view_tools.pen.len(), 3);
            let before = h.state().view_tools.pen.clone();
            let center = r.center();
            let (x, y) = (center - Vec2::X * 50.0, center + Vec2::X * 50.0);
            for expected in [2, 1, 0] {
                finger(&mut h, 0, TouchPhase::Start, x);
                finger(&mut h, 1, TouchPhase::Start, y);
                finger(&mut h, 1, TouchPhase::End, y);
                finger(&mut h, 0, TouchPhase::End, x);
                h.run_steps(2);
                let n = h.state().view_tools.pen.len();
                assert_eq!(n, expected, "pen-only={pen_only}");
                assert_eq!(h.state().view_tools.pen, before[..n]);
                assert_eq!(h.state().doc.to_svg().unwrap(), svg);
                assert_eq!(h.state().undo.len(), history);
            }
            assert!(h.state().view_tools.pen.is_empty());
        }
    }

    #[test]
    fn tablet_quickdraw_undo_preserves_reference_and_document_history() {
        let mut h = harness();
        h.state_mut().fingers.tablet_for_test = true;
        h.state_mut().prefs.touch.pen_only = true;
        h.state_mut().prefs.touch.two_tap = Shortcut::Undo;
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(4, 4)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        h.state_mut()
            .structural(|d| d.add_reference(bytes.into_inner()))
            .unwrap();
        h.state_mut().set_selection(&[]);
        h.state_mut().set_tool(Tool::QuickDraw);
        h.run_steps(2);
        let r = h.state().canvas_rect;
        let a = r.left_top() + Vec2::new(120., 140.);
        let svg = h.state().doc.to_svg().unwrap();
        let history = h.state().undo.len();
        for p in [a, a + Vec2::new(80., 90.), a + Vec2::new(160., 20.)] {
            finger(&mut h, PRECISION_ID, TouchPhase::Start, p);
            finger(&mut h, PRECISION_ID, TouchPhase::End, p);
            h.run_steps(2);
        }
        assert_eq!(h.state().view_tools.curve.pts.len(), 3);
        let before = h.state().view_tools.curve.pts.clone();
        let (x, y) = (r.center() - Vec2::X * 50., r.center() + Vec2::X * 50.);
        for expected in [2, 1, 0] {
            finger(&mut h, 0, TouchPhase::Start, x);
            finger(&mut h, 1, TouchPhase::Start, y);
            finger(&mut h, 1, TouchPhase::End, y);
            finger(&mut h, 0, TouchPhase::End, x);
            h.run_steps(2);
            assert_eq!(h.state().view_tools.curve.pts, before[..expected]);
            assert_eq!(h.state().doc.to_svg().unwrap(), svg);
            assert_eq!(h.state().undo.len(), history);
        }
    }

    #[test]
    fn tablet_two_finger_tap_runs_mapped_shortcut() {
        let mut h = harness();
        h.state_mut().fingers.tablet_for_test = true;
        h.state_mut().prefs.touch.two_tap = Shortcut::SelectAll;
        h.state_mut().run_action(Action::SelectAll);
        let expected = h.state().sel_indices();
        h.run_steps(2);
        h.state_mut().set_selection(&[]);
        h.run_steps(2);
        let c = h.state().canvas_rect.center();
        let a = c - Vec2::X * 50.0;
        let b = c + Vec2::X * 50.0;
        finger(&mut h, 0, TouchPhase::Start, a);
        finger(&mut h, 1, TouchPhase::Start, b);
        finger(&mut h, 1, TouchPhase::End, b);
        finger(&mut h, 0, TouchPhase::End, a);
        h.run_steps(1);
        h.run_steps(1);
        assert_eq!(h.state().sel_indices(), expected);
    }
}
