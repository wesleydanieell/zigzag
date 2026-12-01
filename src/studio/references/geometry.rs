//! Geometry for reference artwork transforms and hit testing.
use eframe::egui::{self, Rect};
use zigzag::{
    document::references::ReferenceImage,
    geom::{Bounds, P},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Handle {
    Move,
    Scale(i8, i8),
    Rotate,
}

pub(super) struct ReferenceDrag {
    pub(super) handle: Handle,
    pub(super) start: P,
    pub(super) base: ReferenceImage,
}

impl ReferenceDrag {
    pub(super) fn update(&self, at: P, proportional: bool, snap: bool) -> ReferenceImage {
        let mut image = self.base.clone();
        match self.handle {
            Handle::Move => {
                let delta = at - self.start;
                image.x += delta.x;
                image.y += delta.y;
            }
            Handle::Scale(x, y) => {
                let (sin, cos) = self.base.angle.to_radians().sin_cos();
                let axis = P::new(x as f64 * self.base.width, y as f64 * self.base.height);
                let delta = (at - self.start).rotate(cos, -sin);
                let anchor = self.base.center() - (axis * 0.5).rotate(cos, sin);
                if proportional {
                    let factor = (1. + delta.dot(axis) / axis.dot(axis)).clamp(
                        (0.1 / self.base.width).max(0.1 / self.base.height),
                        (100000. / self.base.width).min(100000. / self.base.height),
                    );
                    image.width *= factor;
                    image.height *= factor;
                } else {
                    image.width = (image.width + x as f64 * delta.x).clamp(0.1, 100000.);
                    image.height = (image.height + y as f64 * delta.y).clamp(0.1, 100000.);
                }
                image.center_at(
                    anchor
                        + P::new(x as f64 * image.width / 2., y as f64 * image.height / 2.)
                            .rotate(cos, sin),
                );
            }
            Handle::Rotate => {
                let center = self.base.center();
                let a = self.start - center;
                let b = at - center;
                if b.len() > 1e-6 {
                    let angle = self.base.angle + (b.y.atan2(b.x) - a.y.atan2(a.x)).to_degrees();
                    image.angle = if snap {
                        (angle / 15.).round() * 15.
                    } else {
                        angle
                    };
                    image.angle = (image.angle + 180.).rem_euclid(360.) - 180.;
                }
            }
        }
        image
    }
}

pub(super) fn reference_bounds(r: &ReferenceImage, offset: P) -> Bounds {
    let mut b = Bounds::empty();
    for p in r.corners() {
        b.add(p - offset);
    }
    b
}

impl ReferenceDrag {
    pub(super) fn aligned(
        &self,
        at: P,
        proportional: bool,
        shift: bool,
        offset: P,
        targets: &[Bounds],
        tol: f64,
    ) -> (ReferenceImage, Vec<(P, P)>) {
        use crate::layout::{guide, snap_axis};
        let mut image = self.update(at, proportional, shift);
        let mut guides = Vec::new();
        match self.handle {
            Handle::Move => {
                let b = reference_bounds(&image, offset);
                let c = b.center();
                for (x, vals) in [
                    (true, [b.min.x, c.x, b.max.x]),
                    (false, [b.min.y, c.y, b.max.y]),
                ] {
                    if let Some((d, line, k)) = snap_axis(vals, targets, x, tol) {
                        if x {
                            image.x += d;
                        } else {
                            image.y += d;
                        }
                        guides.push((line, x, k));
                    }
                }
            }
            Handle::Scale(x, y) => {
                // Snap the actual moving handle, not the pointer's grab offset.
                let handle = |r: &ReferenceImage| {
                    let (sin, cos) = r.angle.to_radians().sin_cos();
                    r.center()
                        + P::new(x as f64 * r.width / 2., y as f64 * r.height / 2.).rotate(cos, sin)
                        - offset
                };
                let q = handle(&image);
                // A constrained handle can move only along a line. Test the
                // two candidate axis corrections independently in that case.
                let (sin, cos) = image.angle.to_radians().sin_cos();
                let direction = if proportional {
                    Some(P::new(x as f64 * image.width, y as f64 * image.height).rotate(cos, sin))
                } else if x == 0 {
                    Some(P::new(-sin, cos))
                } else if y == 0 {
                    Some(P::new(cos, sin))
                } else {
                    None
                };
                let mut correction = P::default();
                let mut best = f64::INFINITY;
                for (axis, v) in [(true, q.x), (false, q.y)] {
                    if let Some((d, line, k)) = snap_axis([v; 3], targets, axis, tol) {
                        if let Some(dir) = direction {
                            let component = if axis { dir.x } else { dir.y };
                            if component.abs() < 1e-9 {
                                continue;
                            }
                            let delta = dir * (d / component);
                            if delta.len() <= tol && delta.len() < best {
                                best = delta.len();
                                correction = delta;
                                guides.clear();
                                guides.push((line, axis, k));
                            }
                        } else {
                            if axis {
                                correction.x = d;
                            } else {
                                correction.y = d;
                            }
                            guides.push((line, axis, k));
                        }
                    }
                }
                image = self.update(at + correction, proportional, shift);
                let landed = handle(&image);
                guides.retain(|(line, axis, _)| {
                    ((if *axis { landed.x } else { landed.y }) - *line).abs() < 0.05
                });
            }
            Handle::Rotate => {}
        }
        let b = reference_bounds(&image, offset);
        (
            image,
            guides
                .into_iter()
                .map(|(line, axis, k)| guide(line, axis, &b, &targets[k]))
                .collect(),
        )
    }
}

pub(super) fn screen_handles(
    r: &ReferenceImage,
    view: crate::canvas::View,
    rect: Rect,
    offset: P,
) -> ([egui::Pos2; 4], egui::Pos2) {
    let corners = r.corners().map(|p| view.to_screen(rect, p - offset));
    let top = corners[0].lerp(corners[1], 0.5);
    let center = view.to_screen(rect, r.center() - offset);
    let rotate = top + (top - center).normalized() * 24.;
    (corners, rotate)
}

pub(super) fn contains_reference(r: &ReferenceImage, at: P) -> bool {
    let (sin, cos) = r.angle.to_radians().sin_cos();
    let p = (at - r.center()).rotate(cos, -sin);
    p.x.abs() <= r.width / 2. && p.y.abs() <= r.height() / 2.
}

pub(super) fn handle_at(
    r: &ReferenceImage,
    view: crate::canvas::View,
    rect: Rect,
    offset: P,
    pos: egui::Pos2,
) -> Option<Handle> {
    let (corners, rotate) = screen_handles(r, view, rect, offset);
    if pos.distance(rotate) <= 10. {
        return Some(Handle::Rotate);
    }
    if let Some(i) = corners.iter().position(|c| c.distance(pos) <= 9.) {
        let (x, y) = [(-1, -1), (1, -1), (1, 1), (-1, 1)][i];
        return Some(Handle::Scale(x, y));
    }
    for (i, &(x, y)) in [(0, -1), (1, 0), (0, 1), (-1, 0)].iter().enumerate() {
        if pos.distance(corners[i].lerp(corners[(i + 1) % 4], 0.5)) <= 9. {
            return Some(Handle::Scale(x, y));
        }
    }
    let at = view.to_design(rect, pos) + offset;
    contains_reference(r, at).then_some(Handle::Move)
}
