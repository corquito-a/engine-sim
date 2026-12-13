//! A clipped exploded configuration schematic built from the loaded engine.
//! Cylinder axes, bore/deck geometry, head port associations and live piston/rod
//! endpoints come from the simulator. Axial spreading and pipe routing are for
//! legibility, not a dimensional/CAD model. Reading a pose never steps physics.
use crate::console_font;
use crate::{Framebuffer, Rgba8};
use engine_sim_core::Simulator;
use std::sync::Arc;
type Point = (f64, f64);
const INK: Rgba8 = Rgba8::rgb(41, 58, 67);
const PAPER: Rgba8 = Rgba8::rgb(255, 252, 242);
const METAL: Rgba8 = Rgba8::rgb(175, 187, 181);
const INTAKE: Rgba8 = Rgba8::rgb(69, 111, 111);
const EXHAUST: Rgba8 = Rgba8::rgb(160, 107, 67);
#[derive(Clone, Debug)]
pub struct Bank {
    pub axis: Point,
    pub origin: Point,
    pub bore: f64,
    pub deck: f64,
    pub count: usize,
}
#[derive(Clone, Debug)]
pub struct Cylinder {
    pub bank: usize,
    pub index: usize,
    pub intake: Option<usize>,
    pub exhaust: Option<usize>,
    pub compression_height: f64,
    pub piston: Option<Point>,
    pub wrist: Option<Point>,
    pub rod_end: Option<Point>,
    piston_body: usize,
    rod_body: usize,
    rod_big_end: f64,
    wrist_location: f64,
}
#[derive(Clone, Debug, Default)]
pub struct Schematic {
    pub crank_centres: Vec<(Point, f64)>,
    pub banks: Vec<Bank>,
    pub cylinders: Vec<Cylinder>,
    pub intake_count: usize,
    pub exhaust_count: usize,
    pub engine_name: String,
    canvas: std::cell::RefCell<Option<Framebuffer>>,
}
fn finite(p: Point) -> Option<Point> {
    if p.0.is_finite() && p.1.is_finite() {
        Some(p)
    } else {
        None
    }
}
fn add(a: Point, b: Point) -> Point {
    (a.0 + b.0, a.1 + b.1)
}
fn mul(a: Point, s: f64) -> Point {
    (a.0 * s, a.1 * s)
}
impl Schematic {
    pub fn from_simulator(sim: &Simulator) -> Self {
        let _pi_scope = engine_sim_core::constants::PiScope::enter(sim.corrected_pi());
        let banks = sim
            .engine
            .banks
            .iter()
            .map(|b| Bank {
                axis: (b.dx(), b.dy()),
                origin: (b.x(), b.y()),
                bore: b.bore(),
                deck: b.deck_height(),
                count: b.cylinder_count().max(0) as usize,
            })
            .collect();
        let cylinders = sim
            .engine
            .pistons
            .iter()
            .filter_map(|p| {
                let bank = sim
                    .engine
                    .banks
                    .iter()
                    .position(|b| Arc::ptr_eq(b, &p.bank))?;
                let index = usize::try_from(p.cylinder_index).ok()?;
                let head = sim
                    .engine
                    .heads
                    .iter()
                    .find(|h| Arc::ptr_eq(&h.bank, &p.bank));
                let ports = head.and_then(|h| h.cylinders.get(index));
                Some(Cylinder {
                    bank,
                    index,
                    intake: ports
                        .and_then(|h| h.intake)
                        .filter(|i| *i < sim.engine.intakes.len()),
                    exhaust: ports
                        .and_then(|h| h.exhaust_system)
                        .filter(|i| *i < sim.engine.exhausts.len()),
                    compression_height: p.compression_height,
                    piston: None,
                    wrist: None,
                    rod_end: None,
                    piston_body: p.body,
                    rod_body: p.rod.body.get(),
                    rod_big_end: p.rod.big_end_local(),
                    wrist_location: p.wrist_pin_location,
                })
            })
            .collect();
        let mut out = Self {
            crank_centres: sim
                .engine
                .crankshafts
                .iter()
                .map(|c| ((c.pos_x, c.pos_y), c.crank_throw))
                .collect(),
            banks,
            cylinders,
            intake_count: sim.engine.intakes.len(),
            exhaust_count: sim.engine.exhausts.len(),
            engine_name: sim.engine.name.clone(),
            canvas: Default::default(),
        };
        out.update_pose(sim);
        out
    }
    pub fn update_pose(&mut self, sim: &Simulator) {
        for c in &mut self.cylinders {
            c.wrist = sim
                .solver
                .bodies
                .get(c.piston_body)
                .and_then(|b| finite(b.local_to_world(0., c.wrist_location)));
            c.piston = sim
                .solver
                .bodies
                .get(c.piston_body)
                .and_then(|b| finite((b.p_x, b.p_y)));
            c.rod_end = sim
                .solver
                .bodies
                .get(c.rod_body)
                .and_then(|b| finite(b.local_to_world(0., c.rod_big_end)));
        }
    }
    fn offset(&self, c: &Cylinder) -> Point {
        let b = &self.banks[c.bank];
        let spread = (c.index as f64 - (b.count as f64 - 1.) / 2.) * b.bore * 1.25;
        (-b.axis.1 * spread, b.axis.0 * spread)
    }
    pub fn draw(&self, target: &mut Framebuffer) {
        let mut canvas = self.canvas.borrow_mut();
        let mut f = canvas.get_or_insert_with(|| Framebuffer::new(434, 250));
        f.clear(PAPER);
        let faint = Rgba8::rgb(242, 241, 229);
        for x in (0..434).step_by(20) {
            f.line(x, 25, x, 225, faint);
        }
        for y in (25..225).step_by(20) {
            f.line(0, y, 433, y, faint);
        }
        if self.banks.is_empty() {
            console_font::draw(&mut f, 16, 110, 2, "No loaded engine configuration", INK);
        } else {
            let mut extents = Vec::new();
            for c in &self.cylinders {
                let b = &self.banks[c.bank];
                let origin = add(b.origin, self.offset(c));
                let side = (-b.axis.1, b.axis.0);
                let top = add(origin, mul(b.axis, b.deck));
                let bottom = add(origin, mul(b.axis, b.deck - b.bore * 1.25));
                for p in [top, bottom, origin] {
                    extents.push(add(p, mul(side, b.bore * 0.6)));
                    extents.push(add(p, mul(side, -b.bore * 0.6)));
                }
            }
            for (p, radius) in &self.crank_centres {
                extents.push(add(*p, (*radius, *radius)));
                extents.push(add(*p, (-*radius, -*radius)));
            }
            extents.retain(|p| finite(*p).is_some());
            let lo = extents.iter().fold((f64::INFINITY, f64::INFINITY), |p, q| {
                (p.0.min(q.0), p.1.min(q.1))
            });
            let hi = extents
                .iter()
                .fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |p, q| {
                    (p.0.max(q.0), p.1.max(q.1))
                });
            if !extents.is_empty() {
                let scale = (320. / (hi.0 - lo.0).max(0.001)).min(160. / (hi.1 - lo.1).max(0.001));
                let centre = ((hi.0 + lo.0) / 2., (hi.1 + lo.1) / 2.);
                let project = |p: Point| -> (i32, i32) {
                    // Bound drawing work even if a failed solver emits extreme
                    // finite positions. The local canvas clips visible output.
                    let x = (217. + (p.0 - centre.0) * scale).clamp(-32., 466.) as i32;
                    let y = (126. - (p.1 - centre.1) * scale).clamp(-32., 282.) as i32;
                    (x, y)
                };
                let terminal = |index: usize, count: usize| -> i32 {
                    45 + (index as f64 * 155. / count.saturating_sub(1).max(1) as f64) as i32
                };
                // Connection IDs are the loaded head's actual system indices.
                for c in &self.cylinders {
                    let b = &self.banks[c.bank];
                    let origin = add(b.origin, self.offset(c));
                    let head = add(origin, mul(b.axis, b.deck));
                    let side = (-b.axis.1, b.axis.0);
                    for (id, count, sign, x, colour) in [
                        (c.intake, self.intake_count, -1., 20, INTAKE),
                        (c.exhaust, self.exhaust_count, 1., 413, EXHAUST),
                    ] {
                        if let Some(id) = id {
                            let p = project(add(head, mul(side, sign * b.bore * 0.25)));
                            let y = terminal(id, count);
                            pipe(&mut f, (x, y), (p.0, y), colour);
                            pipe(&mut f, (p.0, y), p, colour);
                        }
                    }
                }
                for c in &self.cylinders {
                    let b = &self.banks[c.bank];
                    let offset = self.offset(c);
                    let origin = add(b.origin, offset);
                    let top = add(origin, mul(b.axis, b.deck));
                    let side = (-b.axis.1, b.axis.0);
                    rect(
                        &mut f,
                        project,
                        mul(b.axis, 1.),
                        add(top, mul(b.axis, -b.bore * 0.625)),
                        b.bore * 1.25,
                        b.bore,
                        METAL,
                    );
                    rect(
                        &mut f,
                        project,
                        b.axis,
                        add(top, mul(b.axis, -b.bore * 0.625)),
                        b.bore * 1.20,
                        b.bore * 0.84,
                        PAPER,
                    );
                    rect(
                        &mut f,
                        project,
                        b.axis,
                        top,
                        b.bore * 0.13,
                        b.bore * 1.12,
                        INTAKE,
                    );
                    if let (Some(pin), Some(big)) = (c.piston, c.rod_end) {
                        let pin = add(pin, offset);
                        let big = add(big, offset);
                        if let Some(wrist) = c.wrist {
                            pipe(&mut f, project(big), project(add(wrist, offset)), INK);
                        }
                        let height = c.compression_height.abs().max(b.bore * 0.08);
                        rect(
                            &mut f,
                            project,
                            b.axis,
                            add(pin, mul(b.axis, height * 0.5)),
                            height,
                            b.bore * 0.78,
                            METAL,
                        );
                        for t in [0.65, 0.8] {
                            let p = add(pin, mul(b.axis, height * t));
                            let a = project(add(p, mul(side, -b.bore * 0.39)));
                            let z = project(add(p, mul(side, b.bore * 0.39)));
                            f.line_aa(a.0, a.1, z.0, z.1, INK);
                        }
                        let p = project(pin);
                        disc(&mut f, p, 3, INK);
                        let p = project(big);
                        disc(&mut f, p, 5, INK);
                        disc(&mut f, p, 3, PAPER);
                    }
                }
                // Actual configured crank centres; cylinder lanes fan out only
                // axially to make individual cylinders/rods readable.
                for (centre, _) in &self.crank_centres {
                    let p = project(*centre);
                    disc(&mut f, p, 10, INK);
                    disc(&mut f, p, 6, METAL);
                }
                for (count, x, colour, prefix) in [
                    (self.intake_count, 2, INTAKE, "I"),
                    (self.exhaust_count, 414, EXHAUST, "E"),
                ] {
                    for i in 0..count {
                        let y = terminal(i, count);
                        f.fill_rect(x, y - 5, 18, 12, PAPER);
                        f.stroke_rect(x, y - 5, 18, 12, colour);
                        console_font::draw(
                            &mut f,
                            x + 1,
                            y - 3,
                            1,
                            &format!("{prefix}{}", i + 1),
                            colour,
                        );
                    }
                }
            }
            console_font::draw(&mut f, 2, 7, 1, "INTAKE", INTAKE);
            console_font::draw(&mut f, 370, 7, 1, "EXHAUST", EXHAUST);
            console_font::draw(
                &mut f,
                24,
                233,
                1,
                "EXPLODED SCHEMATIC / LIVE SOLVER POSE",
                INK,
            );
        }
        target.blit(&f, 492, 154);
        console_font::draw(
            target,
            500,
            420,
            2,
            &format!(
                "{} BANKS / {} CYL / {} IN / {} EX",
                self.banks.len(),
                self.cylinders.len(),
                self.intake_count,
                self.exhaust_count
            ),
            INK,
        );
    }
}
fn pipe(f: &mut Framebuffer, a: (i32, i32), b: (i32, i32), colour: Rgba8) {
    for d in -1..=1 {
        f.line(a.0 + d, a.1, b.0 + d, b.1, colour);
        f.line(a.0, a.1 + d, b.0, b.1 + d, colour);
    }
}
fn disc(f: &mut Framebuffer, p: (i32, i32), r: i32, c: Rgba8) {
    f.disc_aa(p.0, p.1, r, c);
}
fn rect(
    f: &mut Framebuffer,
    project: impl Fn(Point) -> (i32, i32),
    axis: Point,
    centre: Point,
    len: f64,
    width: f64,
    colour: Rgba8,
) {
    let side = (-axis.1, axis.0);
    let points = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(a, b)| {
        project(add(
            add(centre, mul(axis, a * len / 2.)),
            mul(side, b * width / 2.),
        ))
    });
    let top = points.iter().map(|p| p.1).min().unwrap().max(0);
    let bottom = points
        .iter()
        .map(|p| p.1)
        .max()
        .unwrap()
        .min(f.height() as i32 - 1);
    for y in top..=bottom {
        let mut xs = [0; 4];
        let mut count = 0;
        for i in 0..4 {
            let a = points[i];
            let b = points[(i + 1) % 4];
            if (a.1 <= y && b.1 > y) || (b.1 <= y && a.1 > y) {
                xs[count] =
                    a.0 + ((y - a.1) as f64 * (b.0 - a.0) as f64 / (b.1 - a.1) as f64) as i32;
                count += 1;
            }
        }
        let xs = &mut xs[..count];
        xs.sort_unstable();
        if let (Some(a), Some(b)) = (xs.first(), xs.last()) {
            f.fill_rect(*a, y, b - a + 1, 1, colour);
        }
    }
    for i in 0..4 {
        let a = points[i];
        let b = points[(i + 1) % 4];
        f.line_aa(a.0, a.1, b.0, b.1, INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_schematic_renders_fallback_deterministically() {
        let s = Schematic::default();
        let mut a = Framebuffer::new(960, 540);
        let mut b = Framebuffer::new(960, 540);
        a.clear(PAPER);
        b.clear(PAPER);
        s.draw(&mut a);
        s.draw(&mut b);
        assert_eq!(a.pixels(), b.pixels());
        assert!(a.pixels().iter().any(|&px| px != 255));
    }

    #[test]
    fn non_finite_positions_and_extreme_bounds_clip_without_panicking() {
        let s = Schematic {
            crank_centres: vec![((0.0, 0.0), 0.04), ((f64::NAN, 1.0), 0.05)],
            banks: vec![Bank {
                axis: (0.0, 1.0),
                origin: (0.0, 0.0),
                bore: 0.09,
                deck: 0.22,
                count: 2,
            }],
            cylinders: vec![
                Cylinder {
                    bank: 0,
                    index: 0,
                    intake: Some(0),
                    exhaust: Some(0),
                    compression_height: 0.03,
                    piston: Some((1e18, -1e18)),
                    wrist: Some((f64::INFINITY, 0.0)),
                    rod_end: Some((0.0, 0.03)),
                    piston_body: 0,
                    rod_body: 1,
                    rod_big_end: 0.0,
                    wrist_location: 0.01,
                },
                Cylinder {
                    bank: 0,
                    index: 1,
                    intake: Some(1),
                    exhaust: None,
                    compression_height: 0.03,
                    piston: Some((0.0, 0.14)),
                    wrist: Some((0.0, 0.15)),
                    rod_end: Some((0.02, -0.02)),
                    piston_body: 0,
                    rod_body: 1,
                    rod_big_end: 0.0,
                    wrist_location: 0.01,
                },
            ],
            intake_count: 2,
            exhaust_count: 1,
            engine_name: "extreme".into(),
            ..Default::default()
        };
        let mut f1 = Framebuffer::new(960, 540);
        let mut f2 = Framebuffer::new(960, 540);
        s.draw(&mut f1);
        s.draw(&mut f2);
        assert_eq!(f1.pixels(), f2.pixels());
    }

    #[test]
    fn offset_and_draw_distinguish_single_and_multi_bank_layouts() {
        let single = Schematic {
            crank_centres: vec![((0.0, 0.0), 0.035)],
            banks: vec![Bank {
                axis: (0.0, 1.0),
                origin: (0.0, 0.0),
                bore: 0.09,
                deck: 0.20,
                count: 1,
            }],
            cylinders: vec![Cylinder {
                bank: 0,
                index: 0,
                intake: Some(0),
                exhaust: Some(0),
                compression_height: 0.03,
                piston: Some((0.0, 0.12)),
                wrist: Some((0.0, 0.13)),
                rod_end: Some((0.0, 0.035)),
                piston_body: 0,
                rod_body: 1,
                rod_big_end: 0.0,
                wrist_location: 0.01,
            }],
            intake_count: 1,
            exhaust_count: 1,
            engine_name: "single".into(),
            ..Default::default()
        };
        let mut boxer = single.clone();
        boxer.banks.push(Bank {
            axis: (1.0, 0.0),
            origin: (0.0, 0.0),
            bore: 0.09,
            deck: 0.20,
            count: 1,
        });
        boxer.cylinders.push(Cylinder {
            bank: 1,
            index: 0,
            intake: Some(0),
            exhaust: Some(0),
            compression_height: 0.03,
            piston: Some((0.12, 0.0)),
            wrist: Some((0.13, 0.0)),
            rod_end: Some((0.035, 0.0)),
            piston_body: 2,
            rod_body: 3,
            rod_big_end: 0.0,
            wrist_location: 0.01,
        });

        let mut f_single = Framebuffer::new(960, 540);
        let mut f_boxer = Framebuffer::new(960, 540);
        f_single.clear(PAPER);
        f_boxer.clear(PAPER);
        single.draw(&mut f_single);
        boxer.draw(&mut f_boxer);
        assert_ne!(f_single.pixels(), f_boxer.pixels());
    }
}
