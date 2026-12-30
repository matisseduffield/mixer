//! The small line drawings, as lines on a square of 20 around the middle, for the popup, the taskbar and the app's own icon.

use crate::mix::Kind;
use std::f32::consts::TAU;

pub struct Line {
    pub points: Vec<(f32, f32)>,
    pub closed: bool,
}

fn open(points: Vec<(f32, f32)>) -> Line {
    Line { points, closed: false }
}

/// Points along part of a circle, clockwise from the top, a whole turn being 1.
fn arc((x, y): (f32, f32), radius: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
    let steps = (((to - from).abs() * 60.0).ceil() as usize).max(2);
    (0..=steps)
        .map(|i| {
            let turn = (from + (to - from) * i as f32 / steps as f32) * TAU;
            (x + radius * turn.sin(), y - radius * turn.cos())
        })
        .collect()
}

/// A closed line around these corners, each rounded off a little.
fn soft(corners: &[(f32, f32)], round: f32) -> Line {
    let many = corners.len();
    let mut points = Vec::new();
    for i in 0..many {
        let (before, here, after) = (corners[(i + many - 1) % many], corners[i], corners[(i + 1) % many]);
        let toward = |to: (f32, f32)| {
            let (dx, dy) = (to.0 - here.0, to.1 - here.1);
            let long = dx.hypot(dy);
            let part = round.min(long / 2.0) / long;
            (here.0 + dx * part, here.1 + dy * part)
        };
        let (a, b) = (toward(before), toward(after));
        points.extend((0..=5).map(|step| {
            let t = step as f32 / 5.0;
            let mix = |a: f32, c: f32, b: f32| (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * c + t * t * b;
            (mix(a.0, here.0, b.0), mix(a.1, here.1, b.1))
        }));
    }
    Line { points, closed: true }
}

fn boxed((x, y): (f32, f32), (w, h): (f32, f32), round: f32) -> Line {
    let (w, h) = (w / 2.0, h / 2.0);
    soft(&[(x - w, y - h), (x + w, y - h), (x + w, y + h), (x - w, y + h)], round)
}

pub fn of(kind: Kind) -> Vec<Line> {
    match kind {
        Kind::Headset => {
            // The band stops where the cups begin, so that nothing is drawn twice.
            let mut band = vec![(-9.0, 1.0)];
            band.extend(arc((0.0, -0.25), 9.0, -0.25, 0.25));
            band.push((9.0, 1.0));
            vec![open(band), boxed((-7.25, 5.0), (5.5, 7.5), 3.0), boxed((7.25, 5.0), (5.5, 7.5), 3.0)]
        }
        Kind::Speakers => vec![
            soft(&[(-0.6, -6.6), (-5.0, -2.8), (-8.8, -2.8), (-8.8, 2.8), (-5.0, 2.8), (-0.6, 6.6)], 1.4),
            open(arc((-0.4, 0.0), 4.4, 0.13, 0.37)),
            open(arc((-0.4, 0.0), 8.6, 0.13, 0.37)),
        ],
        Kind::Screen => vec![boxed((0.0, -1.8), (18.0, 12.4), 2.6), open(vec![(-4.0, 8.4), (4.0, 8.4)])],
        Kind::Mic => {
            let mut bow = vec![(-6.6, -1.0)];
            bow.extend(arc((0.0, -1.0), 6.6, 0.75, 0.25));
            vec![boxed((0.0, -3.9), (6.6, 11.2), 3.3), open(bow), open(vec![(0.0, 5.6), (0.0, 9.0)])]
        }
        Kind::Earbuds => [-1.0, 1.0]
            .into_iter()
            .flat_map(|side| {
                let mut round = arc((side * 5.4, -3.6), 3.4, 0.0, 1.0);
                round.pop();
                [Line { points: round, closed: true }, open(vec![(side * 8.8, -2.2), (side * 8.8, 7.0)])]
            })
            .collect(),
    }
}

/// One of them with a line through it, which has some room on both sides.
pub fn muted(kind: Kind) -> Vec<Line> {
    let (from, to) = ((-8.0f32, -8.4f32), (8.0f32, 9.2f32));
    let long = (to.0 - from.0).hypot(to.1 - from.1);
    let clear = |p: &(f32, f32)| ((to.0 - from.0) * (p.1 - from.1) - (to.1 - from.1) * (p.0 - from.0)).abs() / long > 2.6;
    let mut lines = vec![open(vec![from, to])];
    for line in of(kind) {
        // Closely enough that it ends right where the room begins.
        let mut corners = line.points;
        if line.closed {
            corners.push(corners[0]);
        }
        let mut part = Vec::new();
        for two in corners.windows(2) {
            for step in 0..=12 {
                let at = step as f32 / 12.0;
                let p = (two[0].0 + (two[1].0 - two[0].0) * at, two[0].1 + (two[1].1 - two[0].1) * at);
                if clear(&p) {
                    if part.last() != Some(&p) {
                        part.push(p);
                    }
                } else if !part.is_empty() {
                    lines.push(open(std::mem::take(&mut part)));
                }
            }
        }
        lines.push(open(part));
    }
    lines.retain(|line| line.points.len() > 1);
    lines
}

/// How far a point is from a straight piece of a line.
fn away((a, b): &((f32, f32), (f32, f32)), x: f32, y: f32) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx * dx + dy * dy;
    let at = if long > 0.0 { (((x - a.0) * dx + (y - a.1) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
    (x - a.0 - at * dx).hypot(y - a.1 - at * dy)
}

/// Red, green, blue and how solid, from the top: these lines in one colour, `part` of the square high.
pub fn dots(lines: &[Line], size: usize, part: f32, thick: f32, colour: [u8; 3]) -> Vec<u8> {
    const FINE: usize = 5;
    let scale = 20.0 / (size as f32 * part);
    let pieces: Vec<_> = lines
        .iter()
        .flat_map(|line| {
            let last = if line.closed { Some((line.points[line.points.len() - 1], line.points[0])) } else { None };
            line.points.windows(2).map(|two| (two[0], two[1])).chain(last)
        })
        .collect();
    let mut dots = Vec::with_capacity(size * size * 4);
    let middle = size as f32 / 2.0;
    // From the middle of a dot to its corners, and then the line's own half: what's further off can't reach any of it.
    let reach = scale * std::f32::consts::FRAC_1_SQRT_2 + thick / 2.0 + 0.001;
    let mut near = Vec::new();
    for i in 0..size * size {
        let (left, top) = ((i % size) as f32, (i / size) as f32);
        let (x, y) = ((left + 0.5 - middle) * scale, (top + 0.5 - middle) * scale);
        near.clear();
        near.extend(pieces.iter().filter(|piece| away(piece, x, y) <= reach));
        let full = if near.is_empty() {
            0
        } else {
            let fine = |from: f32, j: usize| (from + (j as f32 + 0.5) / FINE as f32 - middle) * scale;
            (0..FINE * FINE).filter(|j| near.iter().any(|piece| away(piece, fine(left, j % FINE), fine(top, j / FINE)) <= thick / 2.0)).count()
        };
        dots.extend(colour);
        dots.push((full * 255 / (FINE * FINE)) as u8);
    }
    dots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_out_what_is_far_off_changes_no_dot() {
        // Every bit of every dot, against every piece.
        fn slowly(lines: &[Line], size: usize, part: f32, thick: f32) -> Vec<u8> {
            let scale = 20.0 / (size as f32 * part);
            let covered = |x: f32, y: f32| {
                lines.iter().any(|line| {
                    let last = line.closed.then(|| (line.points[line.points.len() - 1], line.points[0]));
                    line.points.windows(2).map(|two| (two[0], two[1])).chain(last).any(|piece| away(&piece, x, y) <= thick / 2.0)
                })
            };
            let at = |whole: usize, fine: usize| (whole as f32 + (fine as f32 + 0.5) / 5.0 - size as f32 / 2.0) * scale;
            (0..size * size).map(|i| ((0..25).filter(|j| covered(at(i % size, j % 5), at(i / size, j / 5))).count() * 255 / 25) as u8).collect()
        }
        for kind in Kind::ALL.into_iter().chain([Kind::Mic]) {
            for lines in [of(kind), muted(kind)] {
                for (size, part, thick) in [(16, 0.86, 2.0), (21, 0.6, 1.5)] {
                    let quick: Vec<u8> = dots(&lines, size, part, thick, [255; 3]).chunks_exact(4).map(|dot| dot[3]).collect();
                    assert!(quick == slowly(&lines, size, part, thick), "{} at {size}", kind.name());
                }
            }
        }
    }
}
