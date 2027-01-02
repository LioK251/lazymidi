//! A single closed glove-shaped control cage. The four finger webs and the
//! thumb saddle share vertices with the palm. Only the cage moves per frame,
//! subdivision connectivity and the index buffer are built once.
use crate::{
    anatomy::{HEADER, STRIDE},
    point::Point,
    HAND_SIZE,
};
use std::{cell::RefCell, collections::BTreeMap};

const BAND: usize = 20;
const PALM: usize = 6 * BAND;
const ROOT: usize = PALM + 4;
const THUMB_SOCKET: [usize; 8] = [
    2 * BAND + 19,
    2 * BAND,
    3 * BAND,
    4 * BAND,
    4 * BAND + 19,
    4 * BAND + 18,
    3 * BAND + 18,
    2 * BAND + 18,
];
const RINGS: usize = 12;
const DIGIT: usize = RINGS * 8 + 1;
const COUNT: usize = ROOT + 5 * DIGIT;
const RADII: [f32; 5] = [0.40, 0.319, 0.325, 0.309, 0.275];
type Quad = [usize; 4];

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Vertex {
    p: Point,
    n: Point,
    // Across, dorsal and along the finger, used for creases and nails.
    uv: Point,
}

impl Vertex {
    fn add(&mut self, b: Self) {
        self.p = self.p + b.p;
        self.uv = self.uv + b.uv;
    }
    fn scale(&mut self, factor: f32) {
        self.p = self.p * factor;
        self.uv = self.uv * factor;
    }
}

fn cage() -> Vec<Quad> {
    let mut faces = Vec::with_capacity(COUNT);
    for row in 0..5 {
        for j in 0..BAND {
            if (2..4).contains(&row) && j >= 18 {
                continue;
            }
            let a = row * BAND + j;
            let b = row * BAND + (j + 1) % BAND;
            faces.push([a, a + BAND, b + BAND, b]);
        }
    }
    // Close the wrist inside the shirt.
    for i in (0..BAND).step_by(2) {
        faces.push([PALM + 3, i, i + 1, (i + 2) % BAND]);
    }
    let last = 5 * BAND;
    let webs = [last + 19, PALM, PALM + 1, PALM + 2, last + 9];
    for finger in 0..5 {
        let mut base = if finger == 0 {
            THUMB_SOCKET
        } else {
            let top = last + (finger - 1) * 2;
            let bottom = last + 18 - (finger - 1) * 2;
            [
                webs[finger - 1],
                top,
                top + 1,
                top + 2,
                webs[finger],
                bottom - 2,
                bottom - 1,
                bottom,
            ]
        };
        let first = ROOT + finger * DIGIT;
        for ring in 0..RINGS {
            let next = std::array::from_fn(|j| first + ring * 8 + j);
            for j in 0..8 {
                let k = (j + 1) % 8;
                faces.push([base[j], next[j], next[k], base[k]]);
            }
            base = next;
        }
        for j in (0..8).step_by(2) {
            faces.push([first + DIGIT - 1, base[(j + 2) % 8], base[j + 1], base[j]]);
        }
    }
    faces
}

struct Level {
    degree: Vec<f32>,
    faces: Vec<Quad>,
    edges: Vec<Quad>,
}

impl Level {
    fn new(count: usize, faces: Vec<Quad>) -> (Self, Vec<Quad>) {
        let mut degree = vec![0.; count];
        let mut next = Vec::with_capacity(faces.len() * 4);
        let mut edges = Vec::with_capacity(faces.len() * 2);
        let mut seen = BTreeMap::new();
        for (i, face) in faces.iter().enumerate() {
            let center = count + i;
            let mut mids = [0; 4];
            for j in 0..4 {
                let (a, b) = (face[j], face[(j + 1) % 4]);
                let key = (a.min(b), a.max(b));
                degree[a] += 1.;
                let idx = *seen.entry(key).or_insert_with(|| {
                    edges.push([a, b, center, 0]);
                    edges.len() - 1
                });
                if edges[idx][2] != center {
                    debug_assert_eq!([b, a], [edges[idx][0], edges[idx][1]]);
                    edges[idx][3] = center;
                }
                mids[j] = count + faces.len() + idx;
            }
            for j in 0..4 {
                next.push([face[j], mids[j], center, mids[(j + 3) % 4]]);
            }
        }
        debug_assert!(edges.iter().all(|e| e[3] >= count));
        (
            Self {
                degree,
                faces,
                edges,
            },
            next,
        )
    }

    fn count(&self) -> usize {
        self.degree.len() + self.faces.len() + self.edges.len()
    }

    fn subdivide(&self, src: &[Vertex], dst: &mut [Vertex]) {
        let n = src.len();
        dst[..n].fill(Vertex::default());
        for (i, q) in self.faces.iter().enumerate() {
            let mut v = Vertex::default();
            for &j in q {
                v.add(src[j]);
            }
            v.scale(0.25);
            dst[n + i] = v;
            for &j in q {
                dst[j].add(v);
            }
        }
        for (i, &[a, b, left, right]) in self.edges.iter().enumerate() {
            let mut v = src[a];
            v.add(src[b]);
            v.add(dst[left]);
            v.add(dst[right]);
            v.scale(0.25);
            dst[n + self.faces.len() + i] = v;
            dst[a].add(src[b]);
            dst[b].add(src[a]);
        }
        for (i, &d) in self.degree.iter().enumerate() {
            if d == 0. {
                continue;
            }
            let mut v = src[i];
            v.scale(1. - 2. / d);
            dst[i].scale(1. / (d * d));
            dst[i].add(v);
        }
    }
}

fn palm(data: &[f64], base: [Point; 5], verts: &mut [Vertex]) {
    let (wx, wy) = (data[6] as f32, data[7] as f32);
    let (s, c) = ((data[8] - data[3]) as f32).sin_cos();
    let wrist_z = 1.32 + data[4] as f32;
    let knuckle = |i: usize| match i {
        0 => base[1] + Point(-0.43, 0.06, -0.07),
        8 => base[4] + Point(0.38, 0.12, -0.08),
        i if i % 2 == 0 => base[i / 2].toward(base[i / 2 + 1], 0.5) + Point(0., -0.08, -0.05),
        i => base[i.div_ceil(2)],
    };
    let mut center = Point::default();
    for row in 0..6 {
        for j in 0..BAND {
            let k = if j < 9 { j } else { 18_usize.saturating_sub(j) };
            let edge = j == 19 || j == 9;
            let k = k.min(8);
            let u = (k as f32 - 4.) / 4.;
            let mut p = match row {
                0 | 1 => {
                    let dx = u * [1.07, 1.02][row];
                    let dist = [0.29, -0.45][row];
                    Point(wx + c * dx - s * dist, wy + s * dx + c * dist, wrist_z)
                }
                5 => knuckle(k),
                _ => {
                    // Let the heel turn gradually from the shirt into the knuckle ridge.
                    let (t, spread, dy, bend) = [
                        (0.28, 0.74, 2.04, 0.56),
                        (0.58, 0.585, 1.27, 0.16),
                        (0.83, 0.259, 0.47, 0.),
                    ][row - 2];
                    let heel = Point(wx, wy - 3.10, wrist_z).toward(knuckle(k), t)
                        + Point(u * spread, dy, -0.10);
                    let (x, y) = (heel.0 - wx, heel.1 - wy);
                    heel + Point((c - 1.) * x - s * y, s * x + (c - 1.) * y, 0.) * bend
                }
            };
            if edge {
                p.0 += u * 0.13;
            } else {
                let depth = [0.51, 0.48, 0.56, 0.59, 0.51, 0.38][row] * (1. - 0.38 * u.powi(4));
                p.2 += if j < 9 { depth } else { -depth };
            }
            if row == 0 {
                center = center + p;
            }
            verts[row * BAND + j].p = p;
        }
    }
    verts[PALM + 3].p = center * (1. / BAND as f32);
    for i in 1..4 {
        // Anchor the web in the palm and let both proximal phalanges draw it forward.
        let left = ROOT + i * DIGIT + 4;
        let right = ROOT + (i + 1) * DIGIT;
        let edge = verts[left].p.toward(verts[right].p, 0.5);
        let web = base[i].toward(base[i + 1], 0.5).toward(edge, 0.56);
        verts[PALM + i - 1].p = web;
        verts[left].p.0 = verts[left].p.0.min(web.0 - 0.045);
        verts[right].p.0 = verts[right].p.0.max(web.0 + 0.045);
    }
}

// Cross sections straddle the knuckles. The terminal rows round the pad
// off beyond its contact centre, even when its nail faces away from us.
fn digit(verts: &mut [Vertex], index: usize, [m, p, q, end, across]: [Point; 5]) {
    let radius = RADII[index];
    let a = (p - m).unit();
    let b = (q - p).unit();
    let c = (end - q).unit();
    let ab = (a + b).unit();
    let bc = (b + c).unit();
    let profile = [
        (m.toward(p, 0.36), a, 1.035, 0.23),
        (m.toward(p, 0.53), a, 0.98, 0.52),
        (p - a * 0.33, a.toward(ab, 0.17).unit(), 1., 0.78),
        (p, ab, 1.045, 1.0),
        (p.toward(q, 0.36), b.toward(ab, 0.23).unit(), 0.975, 1.31),
        (p.toward(q, 0.58), b, 0.935, 1.56),
        (q.toward(p, 0.24), b.toward(bc, 0.17).unit(), 0.93, 1.77),
        (q, bc, 0.95, 2.),
        (q.toward(end, 0.36), c.toward(bc, 0.15).unit(), 0.9, 2.36),
        (end, c, 0.90, 3.),
        (end + c * (radius * 0.57), c, 0.76, 3.25),
        (end + c * (radius * 0.84), c, 0.41, 3.41),
    ];
    const CIRCLE: [(f32, f32); 8] = [
        (-1., 0.),
        (-0.72, 0.73),
        (0., 1.),
        (0.72, 0.73),
        (1., 0.),
        (0.74, -0.68),
        (0., -1.),
        (-0.74, -0.68),
    ];
    for (row, (center, axis, width, v)) in profile.into_iter().enumerate() {
        let back = axis.cross(across).unit();
        for (j, (x, y)) in CIRCLE.into_iter().enumerate() {
            let r = radius * width;
            let vert = &mut verts[row * 8 + j];
            vert.p = center + across * (x * r) + back * (y * r * if y > 0. { 0.89 } else { 1.03 });
            vert.uv = Point(x, y, if index == 0 { -v } else { v });
        }
    }
    let cap = &mut verts[DIGIT - 1];
    cap.p = end + c * (radius * 0.95);
    cap.uv = Point(0., 0., if index == 0 { -3.45 } else { 3.45 });
}

// The first thumb bone sits under the thenar muscle. Skin the web and heel
// across it, tapering into the exposed thumb just before the last joint.
fn saddle(verts: &mut [Vertex]) {
    for (j, anchor) in THUMB_SOCKET.into_iter().enumerate() {
        let end = verts[ROOT + 5 * 8 + j].p;
        let dir = (verts[ROOT + 6 * 8 + j].p - end).unit();
        let outside = [1., 0.90, 0.55, 0.15, 0., 0.15, 0.55, 0.90][j];
        // The web sweeps from the index knuckle into the opening thumb.
        let start = &mut verts[anchor].p;
        start.1 -= 0.30 * (1. - outside);
        let start = *start;
        let dx = (start.0 - end.0).clamp(0., 1.7);
        let dy = (start.1 - end.1).max(0.);
        let a = start
            + Point(
                -dx * (0.24 + 0.32 * outside),
                0.18 * (1. - outside) - 0.18 * outside * dy,
                0.,
            );
        let b = Point(
            end.0 - dir.0 * (0.21 + 0.34 * outside),
            end.1 + (0.53 + 0.17 * outside) * dy + 0.095 * (1. - outside),
            end.2 - dir.2 * 0.43,
        );
        for i in 0..5 {
            let t = (i as f32 + 1.) / 6.;
            let u = 1. - t;
            let vert = &mut verts[ROOT + i * 8 + j];
            vert.p = start * (u * u * u)
                + a * (3. * t * u * u)
                + b * (3. * u * t * t)
                + end * (t * t * t);
            vert.uv.2 = -t * 1.56;
        }
    }
}

struct Skin {
    input: [f64; HAND_SIZE],
    cage: Vec<Vertex>,
    mid: Vec<Vertex>,
    surface: Vec<Vertex>,
    first: Level,
    second: Level,
    faces: Vec<Quad>,
    triangles: Vec<u16>,
}

impl Skin {
    fn new() -> Self {
        let (first, quads) = Level::new(COUNT, cage());
        let (second, faces) = Level::new(first.count(), quads);
        let triangles = faces
            .iter()
            .flat_map(|&[a, b, c, d]| [a, b, c, a, c, d].map(|i| i as u16))
            .collect();
        Self {
            input: [0.; HAND_SIZE],
            cage: vec![Vertex::default(); COUNT],
            mid: vec![Vertex::default(); first.count()],
            surface: vec![Vertex::default(); second.count()],
            first,
            second,
            faces,
            triangles,
        }
    }

    fn pose(&mut self) {
        let mut base = [Point::default(); 5];
        let (fingers, _) = self.input[HEADER..].as_chunks::<STRIDE>();
        for (i, finger) in fingers.iter().enumerate() {
            let points = std::array::from_fn(|i| {
                let j = 2 + i * 3;
                Point(finger[j] as f32, finger[j + 1] as f32, finger[j + 2] as f32)
            });
            base[i] = points[0];
            digit(&mut self.cage[ROOT + i * DIGIT..], i, points);
        }
        palm(&self.input, base, &mut self.cage);
        saddle(&mut self.cage);
        self.first.subdivide(&self.cage, &mut self.mid);
        self.second.subdivide(&self.mid, &mut self.surface);
        let verts = &mut self.surface;
        for &[a, b, c, d] in &self.faces {
            let normal = (verts[c].p - verts[a].p).cross(verts[d].p - verts[b].p);
            for i in [a, b, c, d] {
                verts[i].n = verts[i].n + normal;
            }
        }
    }
}

thread_local! {
    static MODEL:RefCell<Skin> = RefCell::new(Skin::new());
}

// Pointers refer to fixed-size buffers in the player's own WebAssembly instance.
#[no_mangle]
pub extern "C" fn skin_input() -> *mut f64 {
    MODEL.with_borrow_mut(|s| s.input.as_mut_ptr())
}

#[no_mangle]
pub extern "C" fn skin_vertices() -> *const f32 {
    MODEL.with_borrow_mut(|s| {
        s.pose();
        s.surface.as_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn skin_size() -> usize {
    MODEL.with_borrow(|s| s.surface.len() * 9)
}

#[no_mangle]
pub extern "C" fn skin_indices() -> *const u16 {
    MODEL.with_borrow(|s| s.triangles.as_ptr())
}

#[no_mangle]
pub extern "C" fn skin_count() -> usize {
    MODEL.with_borrow(|s| s.triangles.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{anatomy, fingering, pose, Note};

    #[test]
    fn a_straight_finger_keeps_its_dorsal_surface_through_extension() {
        let mut verts = [Vertex::default(); DIGIT];
        for i in 0..5 {
            for bend in [-0.0001, 0., 0.0001] {
                let end = Point(0., -3., bend * 2.);
                let across = if i == 0 {
                    Point(0.6, 0., 0.8)
                } else {
                    Point(1., 0., 0.)
                };
                digit(
                    &mut verts,
                    i,
                    [
                        Point::default(),
                        Point(0., -1., 0.),
                        Point(0., -2., bend),
                        end,
                        across,
                    ],
                );
                let nail = verts[9 * 8 + 2].p - end;
                assert!(nail.2 > 0.12, "digit {i} turned down: {nail:?}");
                if i == 0 {
                    assert!(nail.0 < -0.12, "thumb lost opposition: {nail:?}");
                }
            }
        }
    }

    #[test]
    fn webs_stay_behind_the_finger_edges_during_independent_lifts() {
        let mut skin = Skin::new();
        for side in [-1., 1.] {
            let notes = [
                (0., 0),
                (0., 4),
                (0., 7),
                (0., 9),
                (0., 11),
                (0.36, 12),
                (0.65, 11),
                (0.94, 12),
            ]
            .map(|(start, step)| Note {
                pitch: (60. + side * step as f64) as u8,
                start,
                end: if step == 9 { 1.25 } else { start + 0.16 },
                velocity: 0.82,
            });
            let events = fingering::plan(&notes, side, &[]);
            for frame in 0..=28 {
                let hand =
                    pose::sample(&events, &[], side, frame as f64 / 20., (5., 26., 0.), false);
                anatomy::write(&hand, side, (0., 11.), &mut skin.input);
                skin.pose();
                for mesh in [&skin.cage, &skin.surface] {
                    for i in 1..4 {
                        let web = mesh[PALM + i - 1].p;
                        let left = mesh[ROOT + i * DIGIT + 4].p;
                        let right = mesh[ROOT + (i + 1) * DIGIT].p;
                        assert!(
                            left.0 < right.0,
                            "{frame} web {i} folds over: {left:?} {right:?}"
                        );
                        assert!(
                            web.1 > (left.1 + right.1) * 0.5,
                            "{frame} web {i}: {web:?} {left:?} {right:?}"
                        );
                        let back = mesh[5 * BAND + i * 2].p;
                        let front = mesh[5 * BAND + 18 - i * 2].p;
                        assert!(back.2 - front.2 > 0.29);
                    }
                }
            }
        }
    }

    #[test]
    fn mesh_is_closed_with_finite_positions_and_consistent_winding() {
        let mut skin = Skin::new();
        let mut edges = BTreeMap::new();
        for face in skin.triangles.as_chunks::<3>().0 {
            for i in 0..3 {
                let (a, b) = (face[i], face[(i + 1) % 3]);
                assert_ne!(a, b);
                assert!(edges.insert((a, b), ()).is_none());
            }
        }
        for &(a, b) in edges.keys() {
            assert!(edges.contains_key(&(b, a)));
        }
        let notes = [48, 51, 55, 60].map(|pitch| Note {
            pitch,
            start: 0.1,
            end: 0.35,
            velocity: 0.85,
        });
        for side in [-1., 1.] {
            let events = fingering::plan(&notes, side, &[]);
            for t in [0., 0.16, 0.48, 1.4] {
                let p = pose::sample(&events, &[], side, t, (5., 26., 0.09), false);
                anatomy::write(&p, side, (0., 11.1), &mut skin.input);
                skin.pose();
                for &idx in &skin.triangles {
                    let v = &skin.surface[idx as usize];
                    assert!(v.p.length().is_finite() && v.n.length() > 0.);
                }
                assert!(skin.surface[3 * BAND + 4].n.2 > 0.);
            }
        }
    }
}
