// Android-only contact arbitration, independent of JNI and the event loop.
// Kept separate so the exact backend policy can be tested on a build host.
use std::collections::BTreeMap;

pub const PRECISION_ID: u64 = 1 << 63;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub device: i32,
    pub x: f64,
    pub y: f64,
}

// Android pointer IDs are nonnegative and at most 31. Include the device,
// since different input devices may report the same pointer ID.
pub fn contact_id(device: i32, pointer: i32, precision: bool) -> u64 {
    ((device as u32 as u64) << 31)
        | (pointer as u32 as u64 & 0x7fff_ffff)
        | if precision { PRECISION_ID } else { 0 }
}

#[derive(Default)]
pub struct Contacts(BTreeMap<u64, Contact>);

impl Contacts {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn has_precision(&self) -> bool {
        self.0.keys().any(|id| id & PRECISION_ID != 0)
    }

    pub fn route(&mut self, id: u64, at: Contact, phase: Phase, reject: bool) -> Option<Phase> {
        if reject {
            return self.0.remove(&id).map(|_| Phase::Cancelled);
        }
        match phase {
            Phase::Started => {
                if self.0.contains_key(&id) {
                    return None;
                }
                self.0.insert(id, at);
            }
            Phase::Moved => *self.0.get_mut(&id)? = at,
            Phase::Ended | Phase::Cancelled => {
                self.0.remove(&id)?;
            }
        }
        Some(phase)
    }

    pub fn cancel_where(
        &mut self,
        predicate: impl Fn(u64, Contact) -> bool,
    ) -> Vec<(u64, Contact)> {
        let canceled = self
            .0
            .iter()
            .filter_map(|(&id, &at)| predicate(id, at).then_some((id, at)))
            .collect::<Vec<_>>();
        for (id, _) in &canceled {
            self.0.remove(id);
        }
        canceled
    }
}

pub type CommandEvent = (Phase, f64, f64, i64);

#[derive(Default)]
pub struct CommandInput {
    region: Option<(f64, f64, f64)>,
    active: Option<(u64, Contact, i64)>,
    pub events: Vec<CommandEvent>,
}

impl CommandInput {
    pub const fn new() -> Self {
        Self {
            region: None,
            active: None,
            events: Vec::new(),
        }
    }

    pub fn set_region(&mut self, region: Option<(f64, f64, f64)>) {
        self.region = region;
        if region.is_none() {
            self.cancel_where(|_| true);
        }
    }

    pub fn cancel_where(&mut self, predicate: impl Fn(Contact) -> bool) {
        if let Some((_, at, time)) = self.active.filter(|(_, at, _)| predicate(*at)) {
            self.active = None;
            self.events.push((Phase::Cancelled, at.x, at.y, time));
        }
    }

    /// Discard queued actions across a lifecycle boundary, even if a
    /// release arrived before the next redraw.
    pub fn reset(&mut self) {
        self.region = None;
        self.active = None;
        self.events.clear();
        self.events.push((Phase::Cancelled, 0.0, 0.0, 0));
    }

    pub fn capture(&mut self, id: u64, phase: Phase, at: Contact, time: i64, finger: bool) -> bool {
        if phase == Phase::Started
            && finger
            && self.active.is_none()
            && self
                .region
                .is_some_and(|(cx, cy, r)| (at.x - cx).hypot(at.y - cy) <= r)
        {
            self.active = Some((id, at, time));
        }
        if self.active.map(|(id, _, _)| id) != Some(id) {
            return false;
        }
        // Keep a crossing of the upper edge, even if the finger returns
        // inside before the next redraw. QuickDraw uses it to latch curves.
        let above = |x: f64, y: f64| self.region.is_some_and(|(cx, cy, r)| {
            let (dx, dy) = (x - cx, y - cy);
            dx.hypot(dy) > r && -dy >= dx.abs()
        });
        if phase == Phase::Moved && self.events.last().is_some_and(|e| {
            e.0 == Phase::Moved && above(e.1, e.2) == above(at.x, at.y)
        }) {
            self.events.pop();
        }
        self.events.push((phase, at.x, at.y, time));
        self.active = if matches!(phase, Phase::Ended | Phase::Cancelled) {
            None
        } else {
            Some((id, at, time))
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(device: i32, x: f64) -> Contact {
        Contact { device, x, y: 0.0 }
    }
    #[test]
    fn device_and_precision_identity_do_not_collide() {
        assert_ne!(contact_id(1, 0, false), contact_id(2, 0, false));
        assert_ne!(contact_id(1, 0, true), contact_id(1, 0, false));
        assert_eq!(contact_id(-1, 31, false) & PRECISION_ID, 0);
    }
    #[test]
    fn canceled_finger_never_resumes_without_new_down() {
        let mut c = Contacts::default();
        let p = at(1, 0.0);
        assert_eq!(c.route(1, p, Phase::Started, false), Some(Phase::Started));
        assert_eq!(c.route(1, p, Phase::Moved, true), Some(Phase::Cancelled));
        assert_eq!(c.route(1, p, Phase::Moved, false), None);
        assert_eq!(c.route(1, p, Phase::Ended, false), None);
        assert!(c.is_empty());
        assert_eq!(c.route(1, p, Phase::Started, false), Some(Phase::Started));
    }
    #[test]
    fn palm_reclassification_cancels_once_and_rejects_initial_palm() {
        let mut c = Contacts::default();
        let p = at(1, 0.0);
        assert_eq!(c.route(1, p, Phase::Started, true), None);
        c.route(1, p, Phase::Started, false);
        assert_eq!(c.route(1, p, Phase::Moved, true), Some(Phase::Cancelled));
        assert_eq!(c.route(1, p, Phase::Ended, true), None);
    }
    #[test]
    fn cancellation_preserves_other_devices_and_latest_position() {
        let mut c = Contacts::default();
        c.route(1, at(1, 0.0), Phase::Started, false);
        c.route(1, at(1, 9.0), Phase::Moved, false);
        c.route(2, at(2, 0.0), Phase::Started, false);
        assert_eq!(c.cancel_where(|_, p| p.device == 1), vec![(1, at(1, 9.0))]);
        assert_eq!(
            c.route(2, at(2, 1.0), Phase::Ended, false),
            Some(Phase::Ended)
        );
        assert!(c.is_empty());
    }
    #[test]
    fn command_capture_is_finger_only_and_keeps_transitions() {
        let mut w = CommandInput::new();
        w.set_region(Some((0.0, 0.0, 10.0)));
        assert!(!w.capture(2, Phase::Started, at(2, 0.0), 0, false));
        assert!(w.capture(1, Phase::Started, at(1, 0.0), 0, true));
        assert!(!w.capture(2, Phase::Started, at(2, 0.0), 0, true));
        assert!(w.capture(1, Phase::Moved, at(1, 5.0), 1, true));
        assert!(w.capture(1, Phase::Moved, at(1, 20.0), 2, true));
        assert!(w.capture(1, Phase::Ended, at(1, 20.0), 3, true));
        assert_eq!(
            w.events.iter().map(|e| e.0).collect::<Vec<_>>(),
            vec![Phase::Started, Phase::Moved, Phase::Ended]
        );
        assert_eq!(w.events[1].1, 20.0);
    }
    #[test]
    fn command_capture_preserves_upper_edge_crossing_before_redraw() {
        let mut w = CommandInput::new();
        w.set_region(Some((0., 0., 10.)));
        let p = |y| Contact { device: 1, x: 0., y };
        assert!(w.capture(1, Phase::Started, p(0.), 0, true));
        assert!(w.capture(1, Phase::Moved, p(-8.), 1, true));
        assert!(w.capture(1, Phase::Moved, p(-12.), 2, true));
        assert!(w.capture(1, Phase::Moved, p(-8.), 3, true));
        assert!(w.capture(1, Phase::Ended, p(0.), 4, true));
        assert!(w.events.iter().any(|e| e.0 == Phase::Moved && e.2 == -12.));
    }

    #[test]
    fn pause_discards_queued_release_and_cancels_a_held_modifier() {
        let mut w = CommandInput::new();
        w.set_region(Some((0.0, 0.0, 10.0)));
        w.capture(1, Phase::Started, at(1, 0.0), 0, true);
        w.capture(1, Phase::Ended, at(1, 0.0), 1, true);
        w.reset();
        assert_eq!(w.events, vec![(Phase::Cancelled, 0.0, 0.0, 0)]);
        assert!(!w.capture(1, Phase::Started, at(1, 0.0), 2, true));
    }

    #[test]
    fn precision_contact_remains_active_when_fingers_are_canceled() {
        let mut c = Contacts::default();
        let pen = contact_id(2, 0, true);
        let finger = contact_id(1, 0, false);
        c.route(finger, at(1, 0.0), Phase::Started, false);
        assert!(!c.has_precision());
        c.route(pen, at(2, 0.0), Phase::Started, false);
        assert!(c.has_precision());
        assert_eq!(
            c.cancel_where(|id, _| id & PRECISION_ID == 0),
            vec![(finger, at(1, 0.0))]
        );
        assert!(c.has_precision());
        c.route(pen, at(2, 0.0), Phase::Ended, false);
        assert!(!c.has_precision());
        assert!(c.is_empty());
    }

    #[test]
    fn hiding_wheel_cancels_hold_and_never_recaptures_old_contact() {
        let mut w = CommandInput::new();
        w.set_region(Some((0.0, 0.0, 10.0)));
        w.capture(1, Phase::Started, at(1, 0.0), 0, true);
        w.set_region(None);
        w.set_region(None);
        assert_eq!(w.events.last().unwrap().0, Phase::Cancelled);
        assert_eq!(w.events.len(), 2);
        w.set_region(Some((0.0, 0.0, 10.0)));
        assert!(!w.capture(1, Phase::Moved, at(1, 0.0), 1, true));
        assert!(!w.capture(1, Phase::Ended, at(1, 0.0), 2, true));
    }
}
