//! Evaluate in song time, including preparation for the next attack. The wrist
//! is in keyboard space. The fingers use one right-hand frame, mirrored at draw time.
use crate::{fingering::REACH, key, Event};

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub turn: f64,
    pub lift: f64,
    pub rest: f64,
    pub wrist: f64,
    pub roll: f64,
    pub tips: [Tip; 5],
}

#[derive(Clone, Copy, Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Tip {
    pub root: f64,
    pub x: f64,
    pub y: f64,
    pub hover: f64,
    pub curl: f64,
    pub weight: f64,
    preparation: f64,
    over_key: bool,
    pub pitch: u8,
}

// Projected reach envelopes for placing the wrist. Fixed bone lengths live in anatomy.
// The palm opens slightly across the metacarpals. Most of the spread comes from the fingers.
fn root(f: usize, open: f64) -> f64 {
    [-1.61, -1.20, -0.40, 0.36, 1.115][f] + open * [-0.34, -0.065, -0.025, 0.027, 0.091][f]
}
pub(super) const Y: [f64; 5] = [1.31, 0.05, -0.19, -0.02, 0.31];
pub(super) const LENGTH: [f64; 5] = [2.83, 2.78, 3.03, 2.83, 2.25];

fn ease(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

const STEP: f64 = 0.017;
const FOLLOW_THROUGH: f64 = 1.01;
const PREPARATION: f64 = 0.44;
const CLEARANCE: f64 = 0.68;
const COAST: f64 = 0.16;
const REST_DELAY: f64 = 0.22;
const RETURN: f64 = 0.69;
const SEAT: f64 = 25.5;
const SHOULDER: f64 = 8.5;

// Keep both neighbors of the gesture window for interval endpoints and tempo.
fn window(events: &[Event], t: f64, ahead: f64, contacts: bool) -> &[Event] {
    let mut first = events
        .partition_point(|e| e.start < t - 7. * STEP - FOLLOW_THROUGH)
        .saturating_sub(1);
    let last = events.partition_point(|e| e.start <= t + 7. * STEP + ahead);
    if contacts && first > 0 {
        first -= *events[first].held.iter().max().unwrap() as usize;
    }
    &events[first..(last + 1).min(events.len())]
}

// Match the scale of a white key under the palm, including foreshortening.
pub fn size(slope: f64) -> f64 {
    1.26 * (1. + 0.78 * slope)
}

#[derive(Clone, Copy)]
struct Grip {
    x: f64,
    y: f64,
    turn: f64,
    open: f64,
    pads: [Tip; 5],
}

fn fit(value: f64, min: f64, max: f64) -> f64 {
    if min > max {
        (min + max) * 0.5
    } else {
        value.clamp(min, max)
    }
}

// Solve the entire chord in the rotated wrist frame. Depth can slide along
// a key, while its center line follows the keyboard's perspective.
fn grip(e: &Event, side: f64, h: f64, focus: f64, slope: f64) -> Grip {
    let scale = size(slope);
    let origin = e.center + (e.center - focus) * slope * 0.78;
    let mut pads = [Tip::default(); 5];
    let mut keys = [0.; 5];
    let mut depths = [0.; 5];
    let mut first = 5;
    let mut last = 0;
    let mut count = 0.;
    for (f, &pitch) in e.position.iter().enumerate() {
        if pitch != 0 {
            first = first.min(f);
            last = f;
            keys[f] = key(pitch);
            depths[f] = if keys[f].fract() == 0. {
                [0.553, 0.344, 0.254, 0.346, 0.433][f]
            } else {
                [0.892, 0.733, 0.699, 0.740, 0.793][f]
            };
            count += 1.;
        }
    }
    if e.touch.run {
        // Keep the palm at a consistent depth as each successive finger takes the weight.
        let f = first;
        let turn = (side * (origin - 26.) * 0.015 - 0.055).clamp(-0.17, 0.14);
        let (s, c) = turn.sin_cos();
        let black = keys[f].fract() == 0.;
        let depth = depths[f];
        let y = (h * 0.85 + 0.64 * scale)
            - if black {
                [1.30, 0.46, 0.41, 0.49, 0.77][f] * scale
            } else {
                0.
            };
        let inset = if black { 0.045 } else { 0.08 };
        let dx = (side * (keys[f] + (keys[f] - focus) * slope * depth - origin)
            + inset * [-1., 0., 1., 1., 0.][f])
            / scale;
        let dy = (h * depth - y) / scale;
        pads[f].x = c * dx + s * dy;
        pads[f].y = c * dy - s * dx;
        return Grip {
            x: origin,
            y,
            turn,
            open: 0.,
            pads,
        };
    }
    let span = (keys[last] - keys[first]) * side;
    // Keep a single outer finger extended when the planned wrist is
    // already reaching for the other side of a broken octave.
    let extension = if count == 1. && (first == 0 || first == 4) {
        ease(((keys[first] - e.center).abs() - REACH[first].abs()) / 1.15)
    } else {
        0.
    };
    let spread = ease((span - 3.5) / 3.5);
    let open = extension.max(spread);
    // On a wide chord the pads land just inside the outer keys.
    let mut insets = [0.; 5];
    for (f, direction) in [(first, 1.), (last, -1.)] {
        insets[f] = direction * spread * if keys[f].fract() == 0. { 0.065 } else { 0.145 };
    }
    let neutral = (side * ((e.center - 26.) * 0.029 - ((origin - e.center) / h).atan() * 0.45)
        - 0.163)
        .clamp(-0.27, 0.24);
    let natural_y = [0.17 - open * 0.18, -1.52, -1.80, -1.56, -1.03];
    let rise = (depths[last] - depths[first]) * h / scale - (natural_y[last] - natural_y[first]);
    let turn = mix(
        neutral,
        rise.atan2(span.max(0.1)).clamp(-0.34, 0.36),
        ease(span / 5.) * (1. - 0.18 * spread),
    );
    let (sin, cos) = turn.sin_cos();
    let mut x = 0.;
    let mut y = 0.;
    for _ in 0..4 {
        let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
        let mut sum = 0.;
        for (f, pad) in pads.iter_mut().enumerate() {
            if e.position[f] == 0 {
                continue;
            }
            let dx = (side * (keys[f] + (keys[f] - focus) * slope * depths[f] - origin)
                + insets[f])
                / scale;
            let dy = h * depths[f] / scale;
            pad.x = dx * cos + dy * sin;
            pad.y = dy * cos - dx * sin;
            sum += pad.x - REACH[f];
            lo = lo.max(pad.x - [-2.04, -0.61, 0.32, 1.13, 2.26][f]);
            hi = hi.min(pad.x - [-3.72, -2.10, -1.02, -0.18, 1.03][f]);
        }
        x = fit(
            mix(sin * h * 0.78 / scale, sum / count, 0.65 - 0.58 * extension),
            lo,
            hi,
        );
        let (mut bottom, mut top) = (f64::NEG_INFINITY, f64::INFINITY);
        let mut home = 0.;
        let mut limits = [(0., 0.); 5];
        for (f, pad) in pads.iter_mut().enumerate() {
            if e.position[f] == 0 {
                continue;
            }
            pad.x -= x;
            let (near, far) = reach(f, pad.x - root(f, open));
            limits[f] = (pad.y - Y[f] + near, pad.y - Y[f] + far);
            bottom = bottom.max(limits[f].0);
            top = top.min(limits[f].1);
            home += pad.y - natural_y[f];
        }
        // Keep room for the curled fingers above a thumb on a black key.
        // Otherwise the palm follows the thumb right into the fallboard.
        let clearance = (2.54 - sin * x) / cos;
        y = (home / count).max(bottom).max(clearance).min(top);
        let mut aligned = true;
        for (f, pad) in pads.iter_mut().enumerate() {
            if e.position[f] == 0 {
                continue;
            }
            pad.y -= y;
            if y < limits[f].0 || y > limits[f].1 {
                aligned = false;
                let depth = depths[f] + (y - y.clamp(limits[f].0, limits[f].1)) * scale / (cos * h);
                depths[f] = if keys[f].fract() == 0. {
                    depth.clamp(0.24, 0.557)
                } else {
                    depth.clamp(0.39, 0.90)
                };
            }
        }
        if aligned {
            break;
        }
    }
    Grip {
        x: origin + side * scale * (cos * x - sin * y),
        y: scale * (sin * x + cos * y),
        turn,
        open,
        pads,
    }
}

fn reach(f: usize, dx: f64) -> (f64, f64) {
    let near =
        [0.70_f64, 0.83, 0.92, 0.85, 0.82][f].max(dx.abs() * [0.78, 1.28, 1.45, 1.35, 1.65][f]);
    let far = (LENGTH[f].powi(2) - dx * dx - 0.86).max(0.5).sqrt();
    (near.min(far), far)
}

// The long fingers share some flexion. A single reach lifts its neighbours
// with it while a deeply curled, planted pad draws them back toward the palm.
fn couple(tips: &mut [Tip; 5], open: f64) {
    let lengths = [0., 1.56, 1.75, 1.52, 1.18];
    let raw = *tips;
    for f in 1..5 {
        let mut extend: f64 = 0.;
        let mut fold: f64 = 0.;
        let mut lean = 0.;
        for j in 1_usize..5 {
            if j == f {
                continue;
            }
            let gap = j.abs_diff(f) as f64;
            let delta = (Y[j] - raw[j].y) * lengths[f] / lengths[j] - (Y[f] - raw[f].y);
            if gap == 1. {
                let span = raw[j].x - raw[j].root;
                lean += span * (0.46 + 0.12 * raw[j].weight);
            }
            extend = extend.max((delta - 0.23 * gap) * (1. - 0.16 * gap));
            fold = fold.max((-delta - 0.28 * gap) * raw[j].weight);
        }
        // An open octave needs curved free fingers, even beside a fully extended one.
        let free = 1. - raw[f].preparation;
        let amount = (extend * (1. - 0.7 * open) - 0.52 * fold - 0.20 * open) * free;
        tips[f].x +=
            (lean * (1. - 0.4 * open) - 0.4 * (raw[f].x - raw[f].root)) * (1. - raw[f].weight);
        if f < 4 && open > 0. && free > 0. {
            let between = (raw[f - 1].x + raw[f + 1].x) * 0.5;
            let support = raw[f - 1].preparation.min(raw[f + 1].preparation);
            tips[f].x += open * support * free * (between - tips[f].x).clamp(-0.45, 0.45);
        }
        tips[f].y -= amount;
        tips[f].curl = (tips[f].curl - 0.61 * amount).clamp(0., 1.);
    }
}

fn separate(tips: &mut [Tip; 5]) {
    // A folded finger must clear the side of a straighter neighbor at the
    // same depth. Move the free digit first and preserve adjacent contacts.
    for _ in 0..4 {
        for i in 0..4 {
            let (l, r) = (tips[i], tips[i + 1]);
            let narrow = if l.y > r.y {
                l.x - l.root
            } else {
                r.root - r.x
            };
            let gap = if i == 0 {
                // The thumb passes underneath a longer finger at the back
                // of the keyboard without pushing it off the black key.
                1.05 - 0.67 * ease(((r.y - l.y).abs() - 0.58) / 1.06)
            } else {
                0.67 + 0.035 * r.curl + (narrow * (r.y - l.y).abs() * 0.5).clamp(0., 0.35)
            };
            let correction = (gap - (r.x - l.x)).max(0.) / (2. - l.weight - r.weight).max(1.);
            tips[i].x -= correction * (1. - l.weight);
            tips[i + 1].x += correction * (1. - r.weight);
        }
    }
}

// Plan how the forearm transfers weight between fingers once, after fingering.
// The same grip can play an entire trill or a broken chord without relocating.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Touch {
    velocity: f64,
    duration: f64,
    lean: f64,
    black: f64,
    carry: f64,
    rock: f64,
    reach: f64,
    swing: f64,
    phrase: f64,
    pass: f64,
    rebound: f64,
    run: bool,
    handoff: bool,
    speed: f64,
}

impl Touch {
    fn new(keys: &[Option<crate::Note>; 5]) -> Self {
        let mut touch = Self::default();
        let mut total = 0.;
        for (f, n) in keys.iter().enumerate() {
            if let Some(n) = n {
                touch.velocity = touch.velocity.max(n.velocity);
                // A closed expression pedal still has an articulated fingering.
                let weight = n.velocity.max(0.01);
                touch.duration += weight * (n.end - n.start).min(1.);
                touch.lean += (f as f64 - 2.) * weight;
                if key(n.pitch).fract() == 0. {
                    touch.black += weight;
                }
                total += weight;
            }
        }
        touch.duration /= total.max(0.001);
        touch.lean /= total.max(0.001);
        touch.black /= total.max(0.001);
        touch
    }
}

fn same_notes(a: &Event, b: &Event) -> bool {
    a.keys
        .iter()
        .flatten()
        .map(|n| n.pitch)
        .eq(b.keys.iter().flatten().map(|n| n.pitch))
}

fn prepare_runs(events: &mut [Event], side: f64) {
    // Free the wrist when one hand travels roughly an octave in four steps.
    for i in 4..events.len() {
        let group = &mut events[i - 4..=i];
        if group
            .iter()
            .any(|e| e.held != [0; 5] || e.keys.iter().flatten().count() != 1)
        {
            continue;
        }
        let pitch = |e: &Event| e.keys.iter().flatten().next().unwrap().pitch;
        let direction = pitch(&group[4]).cmp(&pitch(&group[0]));
        if pitch(&group[4]).abs_diff(pitch(&group[0])) >= 11
            && group.windows(2).all(|w| {
                w[1].start - w[0].start < 0.20
                    && pitch(&w[1]).cmp(&pitch(&w[0])) == direction
                    && pitch(&w[1]).abs_diff(pitch(&w[0])) <= 10
            })
        {
            for e in group {
                e.touch.run = true;
                e.position = e.keys.map(|n| n.map_or(0, |note| note.pitch));
                let f = e.keys.iter().position(Option::is_some).unwrap();
                e.center = key(e.position[f]) - side * [-2.74, -1.64, -0.52, 0.56, 2.12][f];
            }
        }
    }
}

pub(super) fn phrase(events: &mut [Event], side: f64) {
    for e in events.iter_mut() {
        e.touch = Touch::new(&e.keys);
    }
    // Listen to each hand independently. Keep recorded accents relative to
    // the surrounding line, inferring an arc only where the dynamics are flat.
    for line in events.chunk_by_mut(|a, b| {
        let gap = b.start - a.start;
        gap < 0.8 && gap - a.touch.duration < 0.36
    }) {
        if line.len() < 3 {
            continue;
        }
        let start = line[0].start;
        let span = line.last().unwrap().start - start;
        let mut mean = 0.;
        let (mut low, mut high) = (1_f64, 0_f64);
        for e in line.iter() {
            mean += e.touch.velocity;
            low = low.min(e.touch.velocity);
            high = high.max(e.touch.velocity);
        }
        mean /= line.len() as f64;
        let flat = (1. - ease((high - low - 0.025) / 0.10)) * ease(span / 0.65);
        let arcs = (span / 3.6).round().max(1.);
        let mut previous = start;
        for e in line {
            let v = e.touch.velocity;
            let gap = e.start - previous;
            let accent = (0.28 * (v - mean)).clamp(-0.075, 0.075);
            mean += (v - mean) * ease(gap / 0.75);
            previous = e.start;
            let phase = (e.start - start) / span;
            let bow = (std::f64::consts::PI * arcs * phase).sin().powi(2);
            let weight = 0.022 * (e.keys.iter().flatten().count() - 1) as f64
                + 0.035 * ease(e.touch.duration / 0.42);
            let contour = (0.17 * (bow - 0.57) + weight) * (0.55 + 0.45 * ease(gap / 0.21));
            e.touch.velocity = (v + mix(accent, contour, flat) * ease(v / 0.53)).clamp(0., 1.);
        }
    }
    prepare_runs(events, side);
    for i in 1..events.len() {
        let (before, after) = events.split_at_mut(i);
        let (a, b) = (&mut before[i - 1], &mut after[0]);
        let dt = b.start - a.start;
        let distance = (b.center - a.center) * side;
        let running = a.touch.run && b.touch.run && dt < 0.20;
        let near = if running {
            let speed = ease((0.076 - dt) / 0.048);
            a.touch.speed = a.touch.speed.max(speed);
            b.touch.speed = speed;
            0.26
        } else {
            1. - ease((distance.abs() - 1.1) / 3.2)
        };
        let flow = near * (1. - ease((dt - 0.21) / 0.20)) * ease(dt / 0.085);
        let change = b.touch.lean - a.touch.lean;
        let thumb = if distance > 0. {
            b.keys[0].is_some() && a.keys[0].is_none()
        } else {
            a.keys[0].is_some() && b.keys[0].is_none()
        };
        if thumb && distance * change < 0. && dt < 0.45 {
            let passage = ease((distance.abs() - 2.) / 1.8)
                * (1. - ease((distance.abs() - 7.) / 2.))
                * ease(dt / 0.085)
                * (1. - ease((dt - 0.25) / 0.20));
            a.touch.pass = distance.clamp(-6., 6.) * passage * if running { 0.16 } else { 1. };
        }
        // Repeated chords leave the keyboard together, even with finger substitution.
        if same_notes(a, b) {
            a.touch.rebound = flow * ease(dt / 0.135);
        }
        let transfer = flow * change.clamp(-1., 1.) * 0.5;
        a.touch.rock -= transfer;
        b.touch.rock += transfer;
        let depth = (b.touch.black - a.touch.black) * flow * 0.5;
        a.touch.reach -= depth;
        b.touch.reach += depth;
        for e in [a, b] {
            // On a run the transfers add, on a trill they cancel.
            e.touch.swing += transfer;
            e.touch.carry += transfer.abs() * e.touch.lean;
        }
    }
    // A trill has a longer arc across the phrase as well as the individual attacks.
    let mut start = 0;
    while start + 3 < events.len() {
        let mut end = start + 1;
        while end < events.len()
            && events[end].start - events[end - 1].start < 0.27
            && (end == start + 1 || same_notes(&events[end], &events[end - 2]))
        {
            end += 1;
        }
        if end - start < 4 {
            start += 1;
            continue;
        }
        let first = events[start].start;
        let duration = events[end - 1].start - first;
        let groups = (duration / 1.35).round().max(1.);
        let mean = (events[start].touch.lean + events[start + 1].touch.lean) * 0.5;
        let intensity = events[start..end]
            .iter()
            .map(|e| e.touch.velocity)
            .sum::<f64>()
            / (end - start) as f64;
        let amplitude = ease(duration / 0.55) * (0.33 + 0.78 * intensity);
        let alternating = !same_notes(&events[start], &events[start + 1]);
        for e in &mut events[start..end] {
            if alternating {
                e.touch.carry = mix(e.touch.carry, mean, 0.50);
            }
            let phase = (e.start - first) / duration;
            e.touch.phrase = (std::f64::consts::PI * phase * groups).sin().powi(2) * amplitude;
        }
        start = end;
    }
}

// A pianist prepares before the sound. Accents follow through into the key
// and spring back. The envelopes overlap across attacks and depend only on score time.
#[derive(Default)]
struct Gesture {
    height: f64,
    skim: f64,
    forward: f64,
    roll: f64,
    sweep: f64,
    release: f64,
    carry: f64,
    rock: f64,
    phrase: f64,
    pass: f64,
    tuck: f64,
    flex: [f64; 5],
}

fn gesture(events: &[Event], t: f64, side: f64) -> Gesture {
    let mut g = Gesture::default();
    let (mut balance, mut intensity, mut support) = (0., 0., 0.);
    let first = events.partition_point(|e| e.start < t - FOLLOW_THROUGH);
    for (i, e) in events.iter().enumerate().skip(first) {
        let dt = t - e.start;
        if dt < -PREPARATION {
            break;
        }
        // The wrist follows several fingers at once, slightly behind the attack.
        let w = ease(1. - (dt - 0.08).abs() / 0.52);
        support += w;
        balance += w * e.touch.lean * (0.5 + 0.5 * e.touch.velocity);
        intensity += w * (e.touch.velocity - 0.55);
        let after = events.get(i + 1).map_or(1., |next| next.start - e.start);
        let slow = ease((after - 0.12) / 0.65);
        let release = 0.25 + 0.58 * slow;
        let sweep_end = after + 0.23;
        // A rapid run has a much shorter follow-through than a held note.
        if dt >= release + 0.064 && dt >= sweep_end {
            continue;
        }
        let before = if i == 0 {
            1.
        } else {
            e.start - events[i - 1].start
        };
        let v = e.touch.velocity;
        let detached = ease((0.78 - e.touch.duration / after.min(0.46)) / 0.56);
        // The forearm starts the transfer, then the hand rolls onto the playing finger.
        if dt > -before - 0.012 && dt < after + 0.014 {
            let tone = 0.33 + 0.78 * v;
            let blend =
                |time: f64| ease(1. + time / before.min(0.27)) * ease(1. - time / after.min(0.30));
            let approach = tone * blend(dt + 0.012);
            g.carry += e.touch.carry * approach;
            g.rock += e.touch.rock * tone * blend(dt - 0.014);
            g.forward += (0.13 * e.touch.reach + 0.14 * e.touch.swing) * approach;
            g.height += 0.22 * e.touch.swing * approach;
            g.phrase += e.touch.phrase * blend(dt);
            if e.touch.rebound > 0. && dt > 0. && dt < after {
                let pulse = e.touch.rebound
                    * tone
                    * ease(dt / (after * 0.42))
                    * ease((after - dt) / (after * 0.58));
                g.height += (0.29 + 0.52 * detached) * pulse;
                g.forward += (0.09 + 0.10 * detached) * pulse;
                g.release += 0.16 * pulse;
            }
        }
        // Lead a run with the arm and let the wrist turn after the keys.
        // The two sides of a change of direction overlap and cancel.
        if let Some(next) = events.get(i + 1) {
            let distance = (next.center - e.center) * side;
            // Follow the melodic line even when several strokes share a grip.
            let travel = distance + next.touch.lean - e.touch.lean;
            let lead = (travel / 4.).clamp(-1., 1.) * (1. - ease((after - 0.40) / 0.58));
            let along = ease((dt + 0.18) / 0.28) * ease((sweep_end - dt) / 0.30);
            g.sweep += lead * along;
            // Blend the short grip change into an arm movement spanning the
            // surrounding strokes. Make room below the knuckles for the thumb.
            if e.touch.pass != 0. && dt > -0.16 && dt < after + 0.16 {
                let phase = ease((dt + 0.16) / (after + 0.32));
                g.pass += e.touch.pass * (phase - progress(e, next, t)) * 0.64;
                g.tuck += e.touch.pass.abs() / 6. * 4. * phase * (1. - phase);
            }
        }
        let strength = 0.15 + 0.85 * v.powi(2);
        let prep = before.min(0.42 - v * 0.15).max(0.135);
        let rebound = (0.12 + 0.18 * slow).min((after * 0.88).max(0.09));
        let up = ease((dt + prep) / (prep * 0.56)) * ease(-dt / (prep * 0.44));
        let down = ease(1. + dt / (0.095 + 0.04 * (1. - v))) * ease(1. - dt / rebound);
        let float = ease(dt / rebound) * ease(1. - dt / release);
        let room = 0.10 + 0.90 * ease(before / 0.35);
        let staccato = detached * ease(after / 0.26);
        let accent = strength * (0.45 + 0.55 * room);
        // Weight travels out from the playing fingers. Nearby fingers open
        // first, then curl back a little later as the arm rebounds.
        let energy = (0.20 + 0.78 * v) * ease(after / 0.13);
        for (f, flex) in g.flex.iter_mut().enumerate() {
            let lag = (f as f64 - 2. - e.touch.lean).abs() * 0.016;
            let age = dt - lag;
            let opening = ease(1. + age / before.min(0.24)) * ease(1. - age / rebound);
            let closing = ease(age / rebound) * ease(1. - age / release);
            *flex += energy * (1.36 * closing - opening);
        }
        g.height += strength * room * up - 0.49 * accent * down
            + (accent + 0.26 * slow) * (0.54 + 0.38 * staccato) * float;
        g.forward += accent * (0.24 * down - 0.31 * up * room) + 0.22 * slow * float;
        g.release += slow * (1. - v * 0.5) * float + staccato * float;
        g.roll +=
            e.touch.lean * (0.035 + 0.054 * v) * ease(1. + dt / prep) * ease(1. - dt / release);
    }
    // Carry weight into a crescendo, then float back as the line softens.
    let lean = balance / support.max(1.);
    let pressure = intensity / support.max(1.);
    // Several quiet attacks under the same wrist arc call for a low, close touch.
    g.skim = ease((support - 2.) / 1.6) * ease(-pressure / 0.4);
    g.carry += 0.82 * lean;
    g.roll += 0.065 * lean;
    g.forward += 0.38 * pressure;
    g.height -= 0.21 * pressure + 0.16 * g.skim;
    g.sweep = g.sweep.tanh();
    g.roll += 0.095 * g.rock;
    g.height += 0.32 * g.phrase + 0.40 * g.tuck;
    g.forward += 0.32 * g.phrase + 0.095 * g.carry;
    g
}

// The torso follows the register of a whole phrase. Each elbow also leads
// its own wrist into shorter reaches, measured in white-key widths.
pub(super) fn elbows(parts: &[Vec<Event>; 2], t: f64) -> [f64; 2] {
    let registers = std::array::from_fn::<_, 2, _>(|i| {
        let part = &parts[i];
        let side = if i == 0 { -1. } else { 1. };
        if part.is_empty() {
            return (SEAT + side * SHOULDER, SEAT + side * SHOULDER);
        }
        let first = part
            .partition_point(|e| e.start <= t - 1.16)
            .saturating_sub(1);
        // The arm has the same destinations as the hand, but with a slow
        // torso response and an earlier, shorter lead at the elbow.
        let mut center = if first == 0 {
            mix(
                part[0].center,
                ready(side),
                0.76 * ease(part[0].start / 1.4),
            )
        } else {
            part[first].center
        };
        let mut phrase = center;
        let mut reach = phrase;
        let mut lead = |target, when| {
            let until = when - t;
            let step = target - center;
            phrase += step * ease((1.4 - until) / 2.56);
            reach += step * ease((0.54 - until) / 0.98);
            center = target;
        };
        for (j, a) in part.iter().enumerate().skip(first) {
            if a.start >= t + 1.4 {
                break;
            }
            lead(a.center, a.start);
            let next = part.get(j + 1);
            let entry = next.map_or(f64::INFINITY, |b| b.start);
            if entry - a.end > 0.45 && a.end < t + 1.4 {
                let (home, duration) = destination(a, next, side);
                lead(home, (a.end + REST_DELAY + duration * 0.5).min(entry));
            }
        }
        (phrase, reach)
    });
    let mid = (registers[0].0 + registers[1].0) * 0.5;
    let body = SEAT + 5.8 * ((mid - SEAT) / 12.).tanh();
    std::array::from_fn(|i| {
        let shoulder = body + if i == 0 { -SHOULDER } else { SHOULDER };
        let (phrase, reach) = registers[i];
        shoulder + 3.85 * ((mix(phrase, reach, 0.28) - shoulder) / 12.2).tanh()
    })
}

// Clear a shared register when the other hand takes over a phrase.
pub(super) fn handoffs(events: &mut [Event], other: &[Event]) {
    if other.is_empty() {
        return;
    }
    // A key can change hands after several other attacks. Follow key releases
    // independently of which palm needs to move out of the way.
    let mut takeover = [f64::INFINITY; 128];
    let mut j = other.len();
    let mut released = false;
    for e in events.iter_mut().rev() {
        while j != 0 && other[j - 1].start > e.start {
            j -= 1;
            for n in other[j].keys.iter().flatten() {
                takeover[n.pitch as usize] = n.start;
            }
        }
        for n in e.keys.iter_mut().flatten() {
            let incoming = takeover[n.pitch as usize];
            if incoming - 0.14 < n.end {
                let contact = ((incoming - n.start) * 0.74).min(crate::FRAME);
                n.end = n.end.min((incoming - 0.14).max(n.start + contact));
                released = true;
            }
        }
    }
    for i in 0..events.len() {
        if released {
            events[i].end = crate::fingering::contact_end(events, i);
        }
        let next = events.get(i + 1);
        let center = next.map_or(events[i].center, |e| e.center);
        let next = next.map_or(f64::INFINITY, |e| e.start);
        let e = &mut events[i];
        if next - e.start < 0.28 {
            continue;
        }
        let first = other.partition_point(|n| n.start < e.start + 0.022);
        e.touch.handoff = other[first..]
            .iter()
            .take_while(|n| n.start < next - 0.09)
            .any(|n| {
                (n.start < e.end + 0.48 && (n.center - e.center).abs() < 6.5)
                    || (n.start > next - 0.50 && (n.center - center).abs() < 6.5)
            });
    }
}

// Pick the upper hand once per encounter. Change layers only while the
// palms are apart, including when seeking directly into a crossed passage.
pub(super) fn crossings(parts: &[Vec<Event>; 2]) -> Vec<f64> {
    let mut changes = Vec::new();
    if parts.iter().any(Vec::is_empty) {
        return changes;
    }
    let mut times: Vec<_> = parts.iter().flatten().map(|e| e.start).collect();
    times.sort_unstable_by(f64::total_cmp);
    times.dedup();
    let mut open = (f64::NEG_INFINITY, 2. * key(60));
    let mut closest = 8.5;
    for t in times {
        let [left, right] = parts.each_ref().map(|part| {
            let (a, b, p, _) = interval(part, t);
            mix(a.center, b.center, p)
        });
        let gap = right - left;
        if gap >= 8.5 {
            open = (t, left + right);
            closest = 8.5;
        } else if gap < closest {
            // Raise the arm travelling farther. The register breaks ties.
            let travel = left + right - open.1;
            let register = (left + right - 2. * key(60)).clamp(-1.5, 1.5);
            if (travel + register >= 0.) != (changes.len() % 2 == 1) {
                if changes.last() == Some(&open.0) {
                    changes.pop();
                } else {
                    changes.push(open.0);
                }
            }
            closest = gap;
        }
    }
    changes
}

// Start long reaches earlier. Keep the last fraction of a second free for
// opening the fingers and transferring weight to the new grip.
fn preparation(distance: f64) -> f64 {
    RETURN + (0.041 * (distance - 5.).max(0.)).min(0.96)
}

fn progress(a: &Event, b: &Event, t: f64) -> f64 {
    let distance = (b.center - a.center).abs();
    // Start moving as the resting offset fades, or the palm backs up toward the old grip.
    let returning = (b.start - a.end - REST_DELAY).min(preparation(distance));
    let travel = (0.32 + distance * 0.044).min(0.75).max(returning);
    // A sustained voice can end exactly on the next attack, or a fraction
    // of a frame before it. Give a nearby grip room to pivot on that
    // finger instead of forcing the whole move into the remaining tick.
    let free = if a.end > b.start {
        a.start
    } else {
        // Keep the minimum contact reserved by the fingering planner.
        // A wide leap still waits for the fingers to leave the keys.
        let pivot = 0.085 * ease((4.8 - distance) / 1.8);
        a.end.min((b.start - pivot).max(a.start + 1. / 60.))
    };
    let start = (b.start - travel).max(free);
    let u = ((t - start) / (b.start - start).max(1e-6)).clamp(0., 1.);
    if a.touch.run && b.touch.run && b.start - a.start < 0.20 {
        u
    } else {
        // Ease less on fast leaps so the wrist does not snap across the middle.
        let eased = 0.5 - 0.5 * (std::f64::consts::PI * u).cos();
        let rush = ease((distance - 60. * (b.start - start)) / 14.);
        mix(eased, u, rush * 0.52)
    }
}

fn interval(events: &[Event], t: f64) -> (&Event, &Event, f64, f64) {
    let i = events.partition_point(|e| e.start <= t);
    let a = &events[i.saturating_sub(1)];
    let b = events.get(i).unwrap_or(a);
    // An incoming hand can require immediate clearance, handled by the
    // short retreat in target(). Keep the release and finger relaxation
    // independent of it, even for a handoff on the very last note.
    let release = if i == 0 {
        1.
    } else {
        ease((t - a.end - REST_DELAY) / 0.56)
    };
    let rest = if i == events.len() {
        release
    } else {
        let lead = if i == 0 {
            preparation((b.center - SEAT).abs()) + 0.21 * ease((b.start - 0.4) / 0.7)
        } else {
            preparation((b.center - a.center).abs())
        };
        release * ease((b.start - t) / lead)
    };
    if i == 0 || i == events.len() {
        return (a, b, 0., rest);
    }
    let p = progress(a, b, t);
    (a, b, p, rest)
}

// A release has one destination in keyboard space. Between entries, stay
// close to a repeated grip or cover most of a leap. Before the first entry
// and after the final release, relax back toward the player's own side.
fn ready(side: f64) -> f64 {
    SEAT + side * 6.7
}

fn destination(a: &Event, next: Option<&Event>, side: f64) -> (f64, f64) {
    let seat = ready(side);
    let home = if let Some(b) = next {
        let middle = mix(a.center, b.center, 0.62);
        let bias = ((seat - middle) * 0.23).clamp(-1.1, 1.1);
        mix(
            a.center,
            middle + bias,
            ease((b.start - a.end - 0.45) / 0.92),
        )
    } else {
        mix(a.center, seat, 0.83)
    };
    (home, 0.68 + 0.062 * (home - a.center).abs())
}

fn resting_register(a: &Event, b: &Event, side: f64, t: f64, p: f64, rest: f64) -> (f64, f64) {
    if rest == 0. {
        let center = mix(a.center, b.center, p);
        return (center, center);
    }
    if t < a.start {
        let home = mix(a.center, ready(side), 0.76);
        return (mix(a.center, home, rest), home);
    }
    let (home, duration) = destination(a, (t < b.start).then_some(b), side);
    let settle = ease((t - a.end - REST_DELAY) / duration);
    (mix(mix(a.center, home, settle), b.center, p), home)
}

// Work in the moving palm's frame. A finger can prepare during another
// finger's hold, or finish curling after the wrist has already moved on.
#[derive(Clone, Copy)]
struct Contact {
    note: crate::Note,
    pad: Tip,
    key_gap: f64,
    event: usize,
}

fn stroke(
    finger: usize,
    before: Option<Contact>,
    after: Option<Contact>,
    t: f64,
    idle: Tip,
) -> Tip {
    let gap = match (before, after) {
        (Some(a), Some(b)) => (b.note.start - a.note.end).max(1e-6),
        _ => f64::INFINITY,
    };
    let repeat = matches!((before, after), (Some(a), Some(b)) if b.event == a.event + 1 && b.note.pitch == a.note.pitch);
    let mut tip = Tip {
        over_key: repeat && gap <= 0.21,
        ..idle
    };
    let mut key_level = 0.;
    let mut substitution: f64 = 0.;
    for (contact, incoming) in [(before, false), (after, true)] {
        let Some(Contact {
            note, pad, key_gap, ..
        }) = contact
        else {
            continue;
        };
        let age = if incoming {
            note.start - t
        } else {
            t - note.end
        };
        let speed = note.velocity;
        let duration = if incoming { 0.24 - 0.046 * speed } else { 0.21 };
        let reach = ease(1. - age / duration.min(gap));
        let pressure = if incoming {
            0.098 - 0.025 * speed
        } else {
            0.090
        };
        let approach = ease(1. - age / pressure.min(0.5 * gap));
        let weight = if key_gap < gap {
            approach * ease(1. - age / (0.5 * key_gap).max(1e-6))
        } else {
            approach
        };
        let lift = reach - approach;
        tip.preparation += reach;
        tip.x += (pad.x - idle.x) * reach;
        // A free finger swings forward and opens as it prepares, then curls
        // under on release. Repeated strikes rebound over the same key.
        let open = incoming && !repeat && finger != 0;
        let fold = if repeat {
            lift * ease((gap - 0.08) / 0.09)
        } else {
            lift * ease(gap / 0.17) * if open { -1. } else { 1. }
        };
        let swing = if open {
            1.08 + 0.62 * speed
        } else {
            0.38 + 0.28 * speed
        };
        tip.y += (pad.y - idle.y) * reach + fold * swing + 0.22 * (approach - weight);
        let key_height = if key(note.pitch).fract() == 0. {
            0.25
        } else {
            0.
        };
        key_level += key_height * reach;
        substitution += reach * ease((0.18 - key_gap) / 0.14);
        tip.hover += (0.44 + 0.49 * speed) * lift + (key_height - idle.hover) * weight;
        tip.curl += idle.curl * (fold.max(0.) - reach);
        if weight > tip.weight || (tip.over_key && tip.pitch == 0) {
            tip.weight = weight;
            tip.pitch = note.pitch;
        }
    }
    // A fast repetition skims the key. Scale the free arc, never the
    // difference in height between the two key surfaces.
    tip.hover = mix(
        key_level,
        tip.hover,
        0.14 + 0.86 * ease((gap - 0.055) / 0.16) * (1. - 0.78 * substitution),
    );
    tip
}

fn target(
    events: &[Event],
    other: &[Event],
    side: f64,
    t: f64,
    (h, focus, slope): (f64, f64, f64),
    above: bool,
    mut shape: impl FnMut(&Event) -> Grip,
) -> Pose {
    let scale = size(slope);
    let (a, b, p, rest) = interval(events, t);
    let from = shape(a);
    let to = if p == 0. { from } else { shape(b) };
    let distance = to.x - from.x;
    // Scale down the wrist swing on grace notes.
    let travel_arc = 4. * p * (1. - p);
    let arc = travel_arc * ease((b.start - a.end) / 0.18);
    let airborne = travel_arc * ease((distance.abs() - 3.) / 4.);
    let jump = arc * (distance.abs() / 5.).min(1.);
    let mut x = mix(from.x, to.x, p);
    let mut y = mix(from.y, to.y, p);
    let heading = mix(from.turn, to.turn, p);
    let mut crossing = 0.;
    let mut retreat = 0.;
    let mut clearance = 0.;
    let mut shared_rest = 0.;
    let (register, anchor) = resting_register(a, b, side, t, p, rest);
    if !other.is_empty() {
        let (l, r, q, idle) = interval(other, t);
        if idle > 0.24 && rest > 0.24 {
            let (_, neighbor) = resting_register(l, r, -side, t, q, idle);
            let space = side * (anchor - neighbor);
            // Divide a shared rest equally. A distant crossed arm needs
            // no correction, just like a distant uncrossed one.
            let settled = ease((idle - 0.24) / 0.76) * ease((rest - 0.24) / 0.76);
            shared_rest = 0.5 * (5.8 - space).max(0.) * ease((space + 6.1) / 5.2) * settled;
        }
        let gap = side * (mix(a.center, b.center, p) - mix(l.center, r.center, q));
        let active = (1. - idle) * (1. - rest);
        crossing = ease((4.8 - gap) / 4.) * active;
        let near = ease((6.1 - gap.abs()) / 6.1) * active;
        // When hands trade the same keys, the free wrist arcs out of the way.
        if a.touch.handoff || t < a.start {
            let out = if t < a.start {
                1.
            } else {
                ease((t - a.end) / 0.14)
            };
            let back = if t > b.start {
                1.
            } else {
                ease((b.start - t) / 0.14)
            };
            retreat = 5.3 * near * out * back;
        } else if above {
            clearance = 1.75 * near * jump;
        }
    }
    let mut g = gesture(events, t, side);
    let flowing = mix(f64::from(a.touch.run), f64::from(b.touch.run), p);
    g.forward += (0.135 + 0.095 * flowing) * g.sweep;
    g.height += (0.18 + 0.12 * flowing) * g.sweep.abs();
    g.carry += 0.44 * g.sweep + 0.41 * g.phrase;
    // Roll the weight across a sustained chord, then lead into its release.
    // The pads counter-rotate with the motion below, leaving them on the keys.
    let held = a.end - a.start;
    let age = t - a.start;
    let settle = ease((held - 0.32) / 0.5) * ease((age - 0.17) / 0.46) * ease((a.end - t) / 0.42);
    if settle > 0. {
        let strength = settle * (0.52 + 0.55 * a.touch.velocity);
        let phase = std::f64::consts::TAU * age / held.clamp(1.8, 4.6);
        let (sway, rise) = phase.sin_cos();
        let across = strength * (sway - 0.25 * rise);
        g.roll += 0.06 * settle + 0.127 * across;
        g.carry += 0.42 * across;
        g.height += 0.25 * settle - 0.36 * strength * rise;
        g.forward += 0.16 * settle + 0.115 * across - 0.105 * strength * rise;
        for (i, flex) in g.flex.iter_mut().enumerate() {
            *flex += strength * (0.32 * rise - 0.15 * (i as f64 - 2.) * sway);
        }
    }
    // Release the weight once, then gather the fingers. A sustained note
    // needs this rebound even when its original attack was many beats ago.
    let released = t - a.end;
    let room = if t < b.start {
        ease((b.start - t - 0.2) / 0.6)
    } else {
        1.
    };
    let rebound = ease(released / 0.22)
        * ease((0.72 - released) / 0.5)
        * room
        * (0.38 + 0.62 * a.touch.velocity);
    g.height += 0.49 * rebound;
    g.forward -= 0.12 * rebound;
    g.roll += 0.058 * rebound;
    g.release += 0.26 * rebound;
    // The fingers trail the idle wrist roll. Fade it before landing without
    // moving the hand sideways from its own resting position.
    let idle = rest * room;
    let phase = t * 2.27 + side * 1.4;
    if idle > 0. {
        let drift = idle * (phase.sin() + 0.35 * (t * 3.7).sin());
        g.height += 0.15 * drift;
        g.forward += 0.058 * drift;
        g.roll += 0.044 * drift;
    }
    // Turn toward the next grip before the individual fingers start to open.
    let anticipate = if t < b.start {
        ease((1.46 - (b.start - t)) / 1.06)
    } else {
        0.
    };
    let relaxed = (side * (register - SEAT) - SHOULDER) * 0.024 - 0.04;
    let resting_turn = if anticipate * rest > 0. {
        mix(relaxed.clamp(-0.24, 0.2), shape(b).turn, anticipate)
    } else {
        relaxed.clamp(-0.24, 0.2)
    };
    let over = if above { crossing } else { 0. };
    let lift = (0.36 + 0.53 * jump + 0.49 * g.height + 0.44 * over - 0.19 * rest).clamp(0., 1.2);
    let tuck = if (distance * side > 0. && b.keys[0].is_some() && a.keys[0].is_none())
        || (distance * side < 0. && a.keys[0].is_some() && b.keys[0].is_none())
    {
        arc * ease(distance.abs() / 1.7) * ease((6. - distance.abs()) / 2.5)
    } else {
        0.
    };
    let yaw = (resting_turn - heading) * rest - 0.067 * crossing - g.roll * (0.66 - 0.35 * flowing)
        + g.sweep * (0.13 - 0.12 * flowing)
        - 0.14 * g.release
        - 0.118 * g.phrase
        + arc * (distance * side * 0.044).clamp(-0.15, 0.15);
    let turn = heading + yaw;

    let mut withdraw = 0.;
    if rest > 0. {
        // The grip solver compensates for individual key depths. Let go
        // of that correction with the keys so a camera pan cannot steer
        // a waiting hand.
        let project = |key: f64| key + (key - focus) * slope * 0.78;
        let correction = x - project(mix(a.center, b.center, p));
        let home = project(register) + (1. - rest) * correction;
        // Occupied space is local on either side of a crossing. Blend the
        // closest approach over a short arc so adjacent attacks share a
        // single withdrawal. The heel draws back before the palm moves out.
        let mut arc = [[0_f64; 2]; 9];
        for (index, e) in other.iter().enumerate() {
            let projected = project(e.center);
            let overlap = ease((5.25 - (home - projected).abs() / scale) / 3.7);
            if overlap == 0. {
                continue;
            }
            // Choose the escape direction relative to the settled grip.
            // Moving the wrist itself must never invert the correction.
            let crossed = usize::from(side * (anchor - e.center) < -1.55);
            // A held finger can outlast several changes of grip. Its
            // new grip takes over clearance at the next onset, so an
            // obsolete palm has faded before it leaves the local window.
            let end = other
                .get(index + 1)
                .map_or(e.end, |next| e.end.min(next.start));
            for (i, x) in arc.iter_mut().enumerate() {
                let time = t + (i as f64 - 4.) * (COAST / 4.);
                let age = (e.start - time).max(time - end);
                x[crossed] =
                    x[crossed].max(overlap * ease((CLEARANCE - age) / (CLEARANCE - COAST)));
            }
        }
        let [ordinary, crossed] =
            [0, 1].map(|i| arc.iter().map(|x| x[i]).sum::<f64>() / arc.len() as f64);
        let pressure = ordinary.max(crossed);
        withdraw = 0.78 * ease(pressure / 0.78) * rest;
        let outward = ease((ordinary - 0.14) / 0.86);
        let inward = ease((crossed - 0.14) / 0.86) * (1. - ease(ordinary / 0.64));
        let avoid = 3.64 * scale * (outward - 0.86 * inward);
        let reserve = shared_rest * (1. + slope * 0.78) * (1. - ease(pressure / 0.68));
        x = home + side * (avoid + reserve) * rest;
    }
    let carry = 0.218 * g.carry + 0.076 * g.rock + 0.17 * g.phrase + g.pass;
    x += side * (scale * carry + retreat);
    let depth = 0.23 - anticipate * (0.12 + 0.45 * b.touch.black);
    let yshift = ((h - y) / scale + depth) * rest + withdraw + jump * (0.34 - 0.78 * over)
        - clearance
        - g.forward
        + 0.10 * crossing
        + 0.22 * retreat;
    y += yshift * scale;
    // Keep pads planted in keyboard space while the wrist rolls above them.
    let (sn, cs) = yaw.sin_cos();
    let (s, c) = turn.sin_cos();
    // The incoming and outgoing pads follow opposite sides of the same wrist turn.
    let passing = travel_arc * a.touch.pass * 0.64;
    let mut spread = 0.;
    let mut before: [Option<Contact>; 5] = [None; 5];
    let mut after = [None; 5];
    // Releases finish out of order. The preceding grip points to any older holds.
    let first = events
        .partition_point(|e| e.start < t - 0.24)
        .saturating_sub(1);
    for (i, e) in events.iter().enumerate().skip(first) {
        if e.start > t + 0.24 {
            break;
        }
        for f in 0..5 {
            let i = if i == first {
                i - e.held[f] as usize
            } else {
                i
            };
            let e = &events[i];
            let Some(note) = e.keys[f] else { continue };
            if note.end < t - 0.24 {
                continue;
            }
            let shape = shape(e);
            // A run can share a chord's fingering long before the
            // outer fingers need to open for that chord.
            let age = (note.start - t).max(t - note.end);
            if f == 0 || f == 4 {
                spread = mix(spread, 1., ease(1. - age / 0.22));
            }
            let mut pad = shape.pads[f];
            let offset = if e.start >= b.start { p - 1. } else { p };
            // Prepare for the target key's depth before the palm changes rows.
            let approach = ease(1. - age / 0.102);
            let depth = (mix(from.y, to.y, p) - shape.y) / scale;
            let yshift = yshift + depth.clamp(-0.75, 0.75) * approach;
            let travel = if e.touch.run {
                0.15 * ((mix(from.x, to.x, p) - shape.x) * side / scale).tanh()
            } else {
                0.
            };
            let carry = (carry + offset * passing + travel) * approach;
            (pad.x, pad.y) = (
                pad.x * cs + pad.y * sn - s * yshift - c * carry,
                pad.y * cs - pad.x * sn - c * yshift + s * carry,
            );
            if events.get(i + 1).is_some_and(|next| next.held[f] != 0) {
                // Keep a held note fixed across grip changes. During a
                // leap, neither a previously released chord nor the next
                // chord can still pull the airborne palm toward its keys.
                let lock = approach * (1. - airborne * ease((b.start - a.end) / 0.08));
                let (sin, cos) = shape.turn.sin_cos();
                let original = shape.pads[f];
                let dx = (shape.x - x) * side / scale + cos * original.x - sin * original.y;
                let dy = (shape.y - y) / scale + sin * original.x + cos * original.y;
                pad.x = mix(pad.x, c * dx + s * dy, lock);
                pad.y = mix(pad.y, c * dy - s * dx, lock);
            }
            let mut key_gap = f64::INFINITY;
            // Release a repeated key even when a different finger takes over.
            for old in before.iter_mut().flatten() {
                if old.note.pitch == note.pitch {
                    let gap = note.start - old.note.end;
                    old.key_gap = old.key_gap.min(gap);
                    key_gap = key_gap.min(gap);
                }
            }
            let contact = Contact {
                note,
                pad,
                key_gap: if note.start <= t {
                    f64::INFINITY
                } else {
                    key_gap
                },
                event: i,
            };
            if note.start <= t {
                before[f] = Some(contact);
            } else if after[f].is_none() {
                after[f] = Some(contact);
            }
        }
    }
    let open = mix(from.open, to.open, p) * spread;
    // Let unoccupied fingers follow the arc of the wrist with a
    // relaxed curve. The index and little finger have more freedom.
    let close =
        (0.34 * jump + 0.54 * g.release + 0.52 * g.height + 0.29 * g.sweep.abs()).clamp(-0.26, 0.9);
    let mut tips = std::array::from_fn(|f| {
        let follow = (2. - f as f64) * (g.rock + 0.6 * g.sweep + 0.65 * g.carry);
        let mut flex = 0.85 * withdraw - 0.50 * anticipate * rest * f64::from(b.keys[f].is_some());
        if idle > 0. {
            flex += idle * (1. - withdraw) * (phase - [0.7, 0., 0.44, 0.76, 1.26][f]).sin();
        }
        let wave = g.flex[f] * [0.36, 1., 0.76, 0.85, 1.04][f];
        let base = root(f, open);
        let relaxed = [-0.72, 0.03, 0.021, -0.091, -0.19][f];
        let fan = [-0.03, -0.06, -0.012, 0.09, -0.14][f];
        let idle_x = base
            + mix(relaxed, [-0.47, 0.052, 0.015, -0.075, -0.16][f], rest)
            + open * fan
            - (0.12 * g.sweep + 0.11 * g.rock + 0.13 * g.release) * [0.3, 1., 0.66, 0.77, 1.1][f]
            + (flex + 0.72 * wave) * [-0.08, -0.06, -0.013, 0.064, 0.076][f]
            + if f == 0 {
                0.58 * tuck + 0.14 * close
            } else {
                0.
            };
        // The other fingers gather under the palm as weight transfers.
        // Keep the middle knuckle high and let the outside fingers trail.
        let gather =
            (0.48 * open + 0.37 * g.carry.abs() + 0.26 * g.sweep.abs() + 0.48 * jump).min(1.);
        // When the palm turns inward, keep the thumb above the front of
        // the keys instead of tucking its pad behind their edge.
        let thumb_reach = 1.74 + (-2.08 * s).max(0.);
        let idle_y =
            Y[f] - mix(
                [1.55, 1.76, 1.97, 1.74, 1.36][f],
                [thumb_reach, 1.94, 2.14, 1.95, 1.54][f],
                rest,
            ) + [0.07, 0.56, 0.45, 0.47, 0.32][f] * close
                + [0.09, 0.12, 0.08, 0.15, 0.13][f] * gather
                + 0.11 * follow
                + [0.062, 0.075, 0.071, 0.066, 0.058][f] * flex
                + 0.48 * wave;
        let curl =
            mix(
                [0., 0.57, 0.39, 0.53, 0.59][f],
                [0., 0.62, 0.48, 0.61, 0.68][f],
                rest,
            ) * (1. + close * 0.72 + 0.41 * gather + 0.37 * flex + 0.16 * follow + 0.59 * wave);
        stroke(
            f,
            before[f],
            after[f],
            t,
            Tip {
                root: base,
                x: idle_x,
                y: idle_y,
                hover: (0.66 - 0.21 * rest - 0.25 * g.skim
                    + 0.32 * jump
                    + 0.09 * follow
                    + 0.105 * flex
                    + 0.21 * wave)
                    .max(0.34),
                curl,
                ..Tip::default()
            },
        )
    });
    let thumb = &mut tips[0];
    let under = g.tuck * (1. - thumb.weight);
    thumb.x = mix(thumb.x, thumb.root - 0.30, under);
    thumb.y = mix(thumb.y, 0.06, under);
    for (i, tip) in tips.iter_mut().enumerate() {
        // A quick leap still has to clear the black keys.
        tip.hover = tip.hover.max(0.62 * airborne);
        // On a mixed black/white chord the short fingers can be crowded
        // into the palm. Slide up the key's own centerline, within its face.
        if tip.weight > 0. || tip.over_key {
            let k = key(tip.pitch);
            let black = k.fract() == 0.;
            let room = (y - h * if black { 0.25 } else { 0.69 }) / scale + s * tip.x + c * tip.y;
            let want = if i == 0 {
                tip.y - 0.22 + (0.68 - 0.48 * flowing) * ease((tip.x + 3.31) / 1.18)
            } else {
                let arch = mix(0.88, [0., 1.53, 1.69, 1.55, 1.14][i], tip.weight);
                ((tip.x - tip.root).abs() * 1.72).max(arch) + tip.y - Y[i]
            };
            let slide = want.min(room).clamp(0., 0.60)
                * if tip.over_key {
                    tip.preparation
                } else {
                    tip.weight
                };
            let lateral = (k - focus) * side * slope / h;
            tip.x -= (s + c * lateral) * slide;
            tip.y -= (c - s * lateral) * slide;
        }
    }
    // Move the wrist under a hard reach while keeping planted fingers fixed.
    let mut shift = 0.;
    for (i, tip) in tips.iter().enumerate() {
        let dx = tip.x - tip.root;
        let limit = (Y[i] - tip.y).max(0.7) * [1.55, 0.52, 0.41, 0.43, 0.42][i];
        let correction = (dx - dx.clamp(-limit, limit)) * tip.weight;
        shift += correction;
    }
    // Keep the thumb visible at the side as it takes the weight under a passing finger.
    shift += (tips[0].x + 2.52 - 0.36 * flowing).max(0.) * tips[0].preparation;
    // Bring the palm over the thumb until the outer fingers need the span.
    let room = 2.22 - tips[4].x + 1.2 * (1. - tips[4].weight);
    shift -= (-tips[0].x - 2.85).min(room).max(0.) * tips[0].weight * 0.78;
    shift -= (shift - tips[0].x - 3.48).min(shift + room).max(0.) * tips[0].weight;
    shift = shift.clamp(-0.45, 0.45 + 0.63 * tips[0].weight);
    // If rolling the wrist would straighten a finger past its length,
    // bring the palm forward instead of pulling the pad off the key.
    let (mut forward, mut desired, mut slack) = (0_f64, 0_f64, 1_f64);
    for (i, tip) in tips.iter().enumerate() {
        let dx = tip.x - tip.root - shift * tip.weight;
        let room = (LENGTH[i].powi(2) - dx * dx - 0.78).max(0.).sqrt();
        let reach = Y[i] - tip.y;
        forward = forward.max((reach - room) * tip.weight);
        desired = desired.max((reach - [1.78, 2.02, 2.17, 2.01, 1.57][i]) * tip.weight);
        // A finger on a white key between two black keys must still have room to curl.
        slack = slack.min((reach - 0.93).max(0.) + 1.8 * (1. - tip.weight));
    }
    forward = forward.max(desired.min(slack));
    x += side * scale * (c * shift + s * forward);
    y += scale * (s * shift - c * forward);
    for tip in &mut tips {
        tip.x -= shift * tip.weight;
        tip.y += forward * tip.weight;
    }
    couple(&mut tips, open);
    separate(&mut tips);
    for (f, tip) in tips.iter_mut().enumerate() {
        // Only free digits may yield to a neighbor. A short attack remains
        // visible even as the hand begins its next gesture.
        let limit = [2.0, 1.05, 0.92, 0.90, 1.12][f];
        let dx = (tip.x - tip.root).clamp(-limit, limit);
        let (near, far) = reach(f, dx);
        tip.x = mix(tip.root + dx, tip.x, tip.weight);
        let back = (0.62 - y / scale - s * tip.x) / c;
        let free = Y[f] - (Y[f] - tip.y).clamp(near, far);
        tip.y = mix(free.max(back), tip.y, tip.weight);
    }
    // Add only the lag from movement here. The heel and forearm share
    // the actual elbow direction when the joints are solved.
    let arm = (distance * side * 0.075).clamp(-0.48, 0.48) * arc + 0.84 * g.sweep
        - 0.36 * settle
        - 0.37 * g.phrase
        - 0.072 * g.rock
        - 0.84 * crossing;
    Pose {
        x,
        y,
        turn,
        lift,
        rest,
        tips,
        wrist: -0.06 - 0.09 * arm,
        roll: g.roll + 0.06 * g.sweep,
    }
}

// Center the motion filter on score time so seeking and exporting never need a warm-up.
pub fn sample(
    events: &[Event],
    other: &[Event],
    side: f64,
    t: f64,
    (h, focus, slope): (f64, f64, f64),
    above: bool,
) -> Pose {
    let events = window(events, t, PREPARATION, true);
    let other = window(other, t, CLEARANCE + COAST, false);
    // All 15 filter samples share a camera projection and usually just a few grips.
    let mut grips = [None; 8];
    let scale = size(slope);
    let mut shape = |e: &Event| {
        for slot in &mut grips {
            let (position, center, run, cached) = slot.get_or_insert_with(|| {
                (
                    e.position,
                    e.center,
                    e.touch.run,
                    grip(e, side, h, focus, slope),
                )
            });
            if *position == e.position && *center == e.center && *run == e.touch.run {
                return *cached;
            }
        }
        grip(e, side, h, focus, slope)
    };
    let mut at = |time| {
        target(
            events,
            other,
            side,
            time,
            (h, focus, slope),
            above,
            &mut shape,
        )
    };
    let keyframe = at(t);
    if keyframe.rest == 1. {
        return fit_fingers(keyframe, side, (h, focus, slope));
    }
    // Narrow only the lateral filter for runs where two landings fit in its window.
    let (a, b, p, _) = interval(events, t);
    let speed = mix(a.touch.speed, b.touch.speed, p);
    let running = mix(f64::from(a.touch.run), f64::from(b.touch.run), p);
    let rebound = mix(a.touch.rebound, b.touch.rebound, p);
    // Four samples for smoothing plus three for contact correction on either side.
    // Shrink the filter into the resting pose before taking the idle fast path.
    let step = STEP * ease((1. - keyframe.rest) / 0.20);
    let frames: [Pose; 15] = std::array::from_fn(|i| {
        if i == 7 {
            keyframe
        } else {
            at(t + (i as f64 - 7.) * step)
        }
    });
    let smooth = |k: usize| {
        let a = frames[k];
        let mut pose = a;
        let mut variance = 0.;
        for (j, w) in [0.202, 0.121, 0.05, 0.012].into_iter().enumerate() {
            for b in [&frames[k - j - 1], &frames[k + j + 1]] {
                let lateral = mix(w, [0.234, 0.084, 0.015, 0.001][j], speed);
                pose.x += lateral * (b.x - a.x);
                variance += lateral * (b.x - a.x).powi(2);
                pose.y += w * (b.y - a.y);
                pose.turn += w * (b.turn - a.turn);
                pose.roll += w * (b.roll - a.roll);
                pose.wrist += w * (b.wrist - a.wrist);
                pose.lift += w * (b.lift - a.lift);
                for (i, tip) in pose.tips.iter_mut().enumerate() {
                    let (a, b) = (a.tips[i], b.tips[i]);
                    tip.root += w * (b.root - a.root);
                    tip.x += w * (b.x - a.x);
                    tip.y += w * (b.y - a.y);
                    tip.curl += w * (b.curl - a.curl);
                    tip.hover += w * (b.hover - a.hover);
                }
            }
        }
        // Let the palm coast only as far as the outside finger can reach.
        let spare = if (pose.x - a.x) * side > 0. {
            3.36 + a.tips[0].x
        } else {
            2.16 - a.tips[4].x
        };
        let radius = 0.54 + 2.65 * spare.max(0.) + 3.1 * running;
        // The heel can carry some momentum even as the fingers hold the chord.
        let dx = pose.x - a.x;
        // Limit wrist lag on wide jumps so the thumb can land without stretching.
        let drift = dx / (1. + variance * (1. + 0.035 * variance) / radius.powi(2)).sqrt();
        let flex = (dx - drift) * side / scale;
        pose.wrist += flex / (1. + flex * flex + 0.10 * variance).sqrt();
        pose.x = a.x + drift;
        pose
    };
    let pose = smooth(7);
    let (s, c) = pose.turn.sin_cos();
    let mut fixed = pose;
    // Distribute the pad correction over the approach and release to avoid a snap at contact.
    for k in 4..=10 {
        let a = frames[k];
        if a.tips.iter().all(|tip| tip.weight == 0.) {
            continue;
        }
        let b = if k == 7 { pose } else { smooth(k) };
        let (sa, ca) = (b.turn - a.turn).sin_cos();
        let (sb, cb) = b.turn.sin_cos();
        let dx = (b.x - a.x) * side / scale;
        let dy = (b.y - a.y) / scale;
        for (i, tip) in fixed.tips.iter_mut().enumerate() {
            let p = a.tips[i];
            let w = [0.28, 0.217, 0.107, 0.036][k.abs_diff(7)]
                * p.weight.powi(2)
                * (1. + (running * 0.96 + 0.64 * rebound) * p.weight.powi(4));
            tip.x += w * (p.x * ca + p.y * sa - dx * cb - dy * sb - b.tips[i].x);
            tip.y += w * (p.y * ca - p.x * sa - dy * cb + dx * sb - b.tips[i].y);
        }
    }
    let (sa, ca) = keyframe.turn.sin_cos();
    let travel = (frames[10].x - frames[7].x).abs() + (frames[4].x - frames[7].x).abs();
    let dx = (pose.x - keyframe.x) * side / scale;
    let dy = (pose.y - keyframe.y) / scale;
    // Allow a landing anywhere within the key face during a leap, then anchor the pad.
    let moving = ease((travel - 0.11) / 0.33);
    for (tip, pad) in fixed.tips.iter_mut().zip(keyframe.tips) {
        if tip.weight == 0. {
            continue;
        }
        tip.hover = mix(tip.hover, pad.hover, tip.weight.powi(2));
        let lock = tip.weight.powi(6);
        let x = ca * pad.x - sa * pad.y - dx - c * tip.x + s * tip.y;
        let y = sa * pad.x + ca * pad.y - dy - s * tip.x - c * tip.y;
        let k = key(pad.pitch);
        let depth = (pose.y + scale * (s * tip.x + c * tip.y)) / h;
        // The rear of a white key narrows between the two raised black keys.
        let room = if k.fract() == 0. {
            0.09
        } else {
            0.09 + 0.105 * ease((depth - 0.68) / 0.10)
        };
        let err = (k + (k - focus) * slope * depth - pose.x) * side / scale - c * tip.x + s * tip.y;
        let x = x - x.clamp(-room, room) * moving;
        let x = x * (1. - moving * ease(-x * err / 0.06));
        let y = y - y.clamp(-0.245, 0.245) * moving;
        tip.x += lock * (c * x + s * y);
        tip.y += lock * (c * y - s * x);
    }
    fit_fingers(fixed, side, (h, focus, slope))
}

fn fit_fingers(mut fixed: Pose, side: f64, (h, focus, slope): (f64, f64, f64)) -> Pose {
    let scale = size(slope);
    let (s, c) = fixed.turn.sin_cos();
    // Use the available key depth before straightening a finger. This is
    // especially important when passing from a white key to a black key.
    for (i, tip) in fixed.tips.iter_mut().enumerate().skip(1) {
        let dx = tip.x - tip.root;
        let reach = dx.hypot(Y[i] - tip.y);
        let max =
            [0., 1.87, 2.01, 1.84, 1.53][i] + [0., 0.25, 0.30, 0.24, 0.16][i] * (1. - tip.weight);
        if reach <= max {
            continue;
        }
        let distance = reach - max;
        let k = key(tip.pitch);
        let lateral = (k - focus) * slope * side / h;
        let front = if k.fract() == 0. { 0.55 } else { 0.88 };
        let room = (front * h - fixed.y) / scale - s * tip.x - c * tip.y;
        let reserve = Y[i] - tip.y - 1.70 * dx.abs();
        let slide = distance.min(room.min(reserve).max(0.));
        tip.x += mix(
            -dx * distance / reach,
            (s + c * lateral) * slide,
            tip.weight,
        );
        tip.y += mix(
            (Y[i] - tip.y) * distance / reach,
            (c - s * lateral) * slide,
            tip.weight,
        );
    }
    separate(&mut fixed.tips);
    // Let free fingers yield to the palm. A key reach can cup the ridge
    // slightly but cannot drag the little knuckle away from the ring finger.
    for (i, tip) in fixed.tips.iter_mut().enumerate().skip(1) {
        let dy = (Y[i] - tip.y).max(0.55);
        let dx = tip.x - tip.root;
        let limit = dy * [0., 0.46, 0.37, 0.38, 0.43][i];
        let excess = dx - dx.clamp(-limit, limit);
        tip.root += (0.16 * excess).clamp(-0.04, 0.04);
        tip.x -= 0.57 * excess * (1. - tip.weight);
    }
    // The thumb also swings from its base to meet a wide reach.
    let thumb = &mut fixed.tips[0];
    let reach = (thumb.x - thumb.root).hypot(thumb.y - Y[0]);
    thumb.root -= 0.27 * ease((reach - 2.30) / 0.55);
    for (i, tip) in fixed.tips.iter_mut().enumerate() {
        let x = tip.x - tip.root;
        let y = tip.y - Y[i];
        let r = (LENGTH[i] * LENGTH[i] - 0.14).sqrt() / x.hypot(y).max(0.001);
        if r < 1. {
            let (dx, dy) = ((1. - r) * x, (1. - r) * y);
            tip.x -= dx;
            tip.y -= dy;
            fixed.x += side * scale * (c * dx - s * dy) * tip.weight;
            fixed.y += scale * (c * dy + s * dx) * tip.weight;
        }
    }
    // A reach by one finger can move the whole wrist. Lock every grounded
    // pad to the visible face of its own key after that last adjustment.
    for tip in fixed.tips.iter_mut().filter(|tip| tip.weight > 0.) {
        let k = key(tip.pitch);
        let black = k.fract() == 0.;
        let depth = (fixed.y + scale * (s * tip.x + c * tip.y)) / h;
        let edge = if black { 0.62 } else { 0.96 };
        let lock = tip.weight.powi(6);
        let slide = (depth - edge).max(0.) * lock;
        tip.x -= s * slide * h / scale;
        tip.y -= c * slide * h / scale;
        let depth = depth - slide;
        let room = if black {
            0.13
        } else {
            0.15 + 0.09 * ease((depth - 0.68) / 0.1)
        };
        let offset =
            side * (k + (k - focus) * slope * depth - fixed.x) - scale * (c * tip.x - s * tip.y);
        let clearance = tip.hover - if black { 0.25 } else { 0. };
        tip.hover -= clearance * lock;
        let offset = offset * ease(1. - clearance / 0.11) * tip.weight;
        let align = (offset - offset.clamp(-room, room)) / scale;
        tip.x += c * align;
        tip.y -= s * align;
    }
    fixed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Note;

    fn tap(pitch: u8, finger: usize, side: f64, start: f64, end: f64) -> Event {
        let mut keys = [None; 5];
        keys[finger] = Some(Note {
            pitch,
            start,
            end,
            velocity: 0.8,
        });
        Event {
            start,
            end,
            center: key(pitch) - side * REACH[finger],
            held: [0; 5],
            position: keys.map(|n| n.map_or(0, |note| note.pitch)),
            touch: Touch::new(&keys),
            keys,
        }
    }

    fn run(pitches: &[u8], side: f64, step: f64, velocity: f64) -> Vec<Event> {
        let notes: Vec<_> = pitches
            .iter()
            .cycle()
            .take(36)
            .enumerate()
            .map(|(i, &pitch)| {
                let start = i as f64 * step;
                Note {
                    pitch,
                    start,
                    end: start + step * 0.94,
                    velocity,
                }
            })
            .collect();
        crate::fingering::plan(&notes, side, &[])
    }

    #[test]
    fn elbows_share_a_seat_and_glide_through_register_changes() {
        let parts = [
            run(&[36, 38], -1., 0.085, 0.9),
            run(&[84, 86], 1., 0.085, 0.9),
        ];
        let [left, right] = elbows(&parts, 1.);
        assert!(parts[0][0].center < left && left < right && right < parts[1][0].center);
        let close = [vec![tap(60, 2, -1., 0., 1.)], vec![tap(65, 2, 1., 0., 1.)]];
        let [left, right] = elbows(&close, 0.5);
        assert!(right - left > 12.);
        let solo = [
            vec![],
            vec![tap(40, 2, 1., 0., 0.5), tap(92, 2, 1., 1., 2.)],
        ];
        let mut prev = elbows(&solo, 0.);
        let initial = prev;
        for i in 1..=120 {
            let now = elbows(&solo, f64::from(i) / 60.);
            assert!(now[0] < now[1]);
            for (a, b) in prev.into_iter().zip(now) {
                assert!((b - a).abs() < 0.24);
            }
            prev = now;
        }
        assert!(prev[0] > initial[0] && prev[1] > initial[1]);
    }

    #[test]
    fn elbows_follow_a_late_entry_and_relax_after_the_last_chord() {
        let parts = [
            vec![tap(24, 2, -1., 3., 4.8)],
            vec![tap(103, 2, 1., 3., 4.8)],
        ];
        let [left, right] = elbows(&parts, 4.);
        for t in [0., 8.] {
            let [bass, treble] = elbows(&parts, t);
            assert!(
                bass > left + 1.5 && treble < right - 1.5,
                "{t} {bass} {left} {treble} {right}"
            );
        }
        let mut last = elbows(&parts, 0.);
        for frame in 1..480 {
            let now = elbows(&parts, frame as f64 / 60.);
            assert!(now[1] - now[0] > 12.);
            for (a, b) in last.into_iter().zip(now) {
                assert!((a - b).abs() < 0.16, "frame {frame}, {a} {b}");
            }
            last = now;
        }
    }

    #[test]
    fn a_quiet_wrist_leaves_the_arm_direction_to_the_elbow() {
        for side in [-1., 1.] {
            let at = |pitch| {
                sample(
                    &[tap(pitch, 2, side, 0., 0.2)],
                    &[],
                    side,
                    5.,
                    (5., 26., 0.),
                    false,
                )
            };
            assert_eq!(at(24).wrist, at(96).wrist);
        }
    }

    #[test]
    fn a_nearby_entry_does_not_rush_the_free_hand_into_a_rest() {
        // After a short black-key attack a neighbouring voice enters just
        // outside the hand, then comes closer as the bass heads away.
        for side in [-1., 1.] {
            let mirror = |pitch| if side < 0. { pitch } else { 120 - pitch };
            let mut part = [
                tap(mirror(51), 4, side, 0., 0.095),
                tap(mirror(37), 4, side, 1.126, 1.19),
            ];
            let other = [
                tap(mirror(63), 2, -side, 0.111, 0.209),
                tap(mirror(56), 1, -side, 0.676, 0.697),
                tap(mirror(56), 2, -side, 0.789, 0.81),
                tap(mirror(56), 1, -side, 0.901, 0.921),
            ];
            handoffs(&mut part, &other);
            assert!(part[0].touch.handoff);
            let at = |t| sample(&part, &other, side, t, (5., 26., 0.), false);
            assert_eq!(at(0.09).tips[4].weight, 1.);
            let mut previous = at(part[0].end);
            let mut peak = 0.0_f64;
            let mut reverse = 0.;
            for frame in 1..=114 {
                let t = part[0].end + frame as f64 / 120.;
                let hand = at(t);
                let dx = hand.x - previous.x;
                peak = peak.max(dx.hypot(hand.y - previous.y));
                reverse += (-dx * side).max(0.);
                previous = hand;
            }
            assert!(peak < 0.18, "side {side}, peak {peak}, reversal {reverse}");
            assert!(reverse < 0.32, "side {side}, reversal {reverse}");
            assert!(at(0.35).rest < 0.4);
            assert_eq!(at(part[1].start).tips[4].weight, 1.);
        }
    }

    #[test]
    fn a_shared_key_is_released_before_the_other_hand_lands() {
        for (pitch, shared) in [(72, true), (92, false)] {
            let mut waiting = [tap(72, 2, -1., 0., 0.65)];
            let incoming = [tap(pitch, 2, 1., 0.18, 0.8)];
            handoffs(&mut waiting, &incoming);
            let at = |t| sample(&waiting, &incoming, -1., t, (5., 26., 0.), false);
            assert_eq!(at(0.01).tips[2].weight, 1.);
            assert_eq!(at(crate::FRAME).tips[2].weight, 1.);
            if shared {
                assert!(waiting[0].end < incoming[0].start);
                assert!(at(0.19).x < incoming[0].center - 4.);
            } else {
                assert_eq!(waiting[0].end, 0.65);
                assert_eq!(at(0.19).tips[2].weight, 1.);
            }
        }
    }

    #[test]
    fn a_handoff_releases_only_the_shared_key_even_across_a_later_grip() {
        for inner in [false, true] {
            let mut notes = [48, 55]
                .map(|pitch| Note {
                    start: 0.,
                    end: 1.7,
                    pitch,
                    velocity: 0.8,
                })
                .to_vec();
            if inner {
                notes.push(Note {
                    start: 0.2,
                    end: 0.34,
                    pitch: 52,
                    velocity: 0.7,
                });
            }
            let incoming = [tap(55, 1, 1., 0.6, 1.3)];
            let mut left = crate::fingering::plan(&notes, -1., &[]);
            handoffs(&mut left, &incoming);
            let h = sample(&left, &incoming, -1., 0.64, (5., 26., 0.), false);
            assert!(h.tips.iter().any(|tip| tip.pitch == 48 && tip.weight == 1.));
            assert!(!h.tips.iter().any(|tip| tip.pitch == 55 && tip.weight > 0.));
            assert_eq!(left.last().unwrap().end, 1.7);
        }
    }

    #[test]
    fn a_waiting_hand_prepares_its_own_register_independently_of_a_distant_run() {
        for side in [-1., 1.] {
            let mirror = |pitch| if side < 0. { pitch } else { 120 - pitch };
            let phrase = |pitches: [u8; 13]| {
                let mut i = 0;
                pitches.map(|pitch| {
                    i += 1;
                    let t = i as f64 * 0.30;
                    tap(mirror(pitch), 2, -side, t, t + 0.25)
                })
            };
            let run = phrase([71, 72, 74, 76, 74, 72, 71, 72, 74, 72, 71, 71, 72]);
            let repeated = phrase([72; 13]);
            for pitch in [36, 60] {
                let events = [
                    tap(mirror(36), 2, side, 0., 0.4),
                    tap(mirror(pitch), 2, side, 4., 4.5),
                ];
                let at = |other: &[Event], t| sample(&events, other, side, t, (5., 26., 0.), false);
                let mid = at(&run, 2.2);
                let travel = (mid.x - at(&run, 0.4).x).abs();
                if pitch == 60 {
                    assert!(
                        (7.0..12.5).contains(&travel),
                        "side {side}, travel {travel}"
                    );
                } else {
                    assert!(travel < 1.5, "side {side}, travel {travel}");
                }
                let mut extra = 0.;
                for frame in 90..180 {
                    let t = f64::from(frame) / 60.;
                    let delta = |other| at(other, t + 1. / 60.).x - at(other, t).x;
                    extra += (delta(&run) - delta(&repeated)).abs();
                    assert!(at(&run, t).tips.iter().all(|p| p.weight == 0.));
                }
                assert!(extra < 0.5, "side {side}, extra travel {extra}");
                // Check the entire release, preparation and final settle,
                // including both edges of the full-rest shortcut.
                let mut prev = at(&run, 0.4);
                for frame in 25..=360 {
                    let hand = at(&run, frame as f64 / 60.);
                    let travel = (hand.x - prev.x).hypot(hand.y - prev.y);
                    assert!(travel < 0.22, "side {side}, frame {frame}, travel {travel}");
                    assert!((hand.turn - prev.turn).abs() < 0.02);
                    // The accent immediately before contact rises faster
                    // than the wrist during a pause.
                    let lift_limit = if hand.rest > 0.15 { 0.055 } else { 0.10 };
                    assert!((hand.lift - prev.lift).abs() < lift_limit);
                    prev = hand;
                }
                assert_eq!(at(&run, 4.).tips[2].weight, 1.);
                assert_eq!(at(&run, 2.2), mid);
            }
        }
    }

    #[test]
    fn a_settled_wrist_is_stationary_in_keyboard_space_as_the_camera_moves() {
        for side in [-1., 1.] {
            let events = [tap(36, 2, side, 0., 0.4), tap(60, 2, side, 4., 4.5)];
            let fixed = sample(&events, &[], side, 2.2, (5., 26., 0.), false);
            for (h, focus, slope) in [(5., 16., 0.12), (4.1, 28., 0.085), (4.9, 37., 0.03)] {
                let moving = sample(&events, &[], side, 2.2, (h, focus, slope), false);
                let reference = fixed.x + (fixed.x - focus) * slope * 0.78;
                assert!(
                    (moving.x - reference).abs() < 1e-6,
                    "offset {}",
                    moving.x - reference
                );
            }
        }
    }

    #[test]
    fn a_crossed_phrase_outside_the_resting_hand_never_drags_it_along() {
        for (side, low, high) in [(-1., 33, 36), (1., 87, 84)] {
            let resting = [tap(60, 2, side, 0., 0.2), tap(60, 2, side, 5., 5.4)];
            let run = [
                tap(low, 2, -side, 1.5, 2.),
                tap(high, 2, -side, 2., 2.6),
                tap(low, 2, -side, 2.65, 3.),
            ];
            for camera in [(5., 26., 0.), (4.6, 20., 0.12)] {
                for frame in 80..200 {
                    let at = |other: &[Event]| {
                        sample(&resting, other, side, frame as f64 / 60., camera, false)
                    };
                    let distance = (at(&run).x - at(&[]).x).abs();
                    assert!(
                        distance < 0.01,
                        "side {side}, frame {frame}, distance {distance}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_resting_palm_clears_a_neighbor_on_either_side_and_shares_a_rest() {
        for side in [-1., 1.] {
            let waiting = [tap(60, 2, side, 0., 0.2), tap(60, 2, side, 4., 4.2)];
            let camera = (5., 26., 0.);
            for pitch in 48..=72 {
                let playing = [tap(pitch, 2, -side, 2., 2.5)];
                let a = sample(&waiting, &playing, side, 2.25, camera, false);
                let b = sample(&playing, &waiting, -side, 2.25, camera, true);
                let gap = (a.x - b.x).hypot(a.y - b.y) / size(0.);
                assert!(gap > 2.9, "side {side}, pitch {pitch}, gap {gap}");
                assert_eq!(b.tips[2].weight, 1.);
            }
            let other = [tap(60, 2, -side, 0., 0.2), tap(60, 2, -side, 4., 4.2)];
            let a = sample(&waiting, &other, side, 2., camera, false);
            let b = sample(&other, &waiting, -side, 2., camera, true);
            assert!((a.x - b.x) * side > 4.8);
        }
    }

    #[test]
    fn a_held_neighbor_does_not_snap_the_waiting_hand_when_a_grip_leaves_the_window() {
        let wait = [tap(60, 2, -1., 0., 0.15), tap(60, 2, -1., 4., 4.5)];
        let mut other = [
            tap(60, 0, 1., 0., 2.9),
            tap(67, 3, 1., 0.30, 2.9),
            tap(72, 4, 1., 0.45, 2.9),
        ];
        for (i, event) in other.iter_mut().enumerate().skip(1) {
            event.position[0] = 60;
            event.held[0] = i as u32;
        }
        for camera in [(5., 26., 0.), (4.6, 22., 0.12)] {
            let at = |t| sample(&wait, &other, -1., t, camera, false);
            for event in &other[1..] {
                let t = event.start + 7. * STEP + FOLLOW_THROUGH;
                let (a, b) = (at(t - 1e-6), at(t + 1e-6));
                let travel = (a.x - b.x).hypot(a.y - b.y);
                assert!(travel < 0.001, "t={t}, travel {travel}");
                assert!((a.lift - b.lift).abs() + (a.turn - b.turn).abs() < 0.001);
                for (l, r) in a.tips.iter().zip(b.tips) {
                    assert!((l.x - r.x).hypot(l.y - r.y) < 0.001);
                    assert_eq!((l.weight, r.weight), (0., 0.));
                }
            }
        }
    }

    #[test]
    fn a_waiting_wrist_coasts_as_the_other_hand_plays_past_it() {
        let resting = [tap(60, 2, -1., 0., 0.2), tap(60, 2, -1., 4., 4.2)];
        let run = [
            tap(45, 2, 1., 2., 2.12),
            tap(55, 2, 1., 2.15, 2.24),
            tap(62, 2, 1., 2.3, 2.4),
        ];
        let at = |t| sample(&resting, &run, -1., t, (5., 26., 0.), false);
        let home = at(1.2);
        let close = at(2.3);
        assert!(close.y - home.y > 0.55);
        assert!(
            (1.0..5.0).contains(&(home.x - close.x)),
            "{home:?} {close:?}"
        );
        assert!((at(3.25).x - home.x).abs() < 0.05);
        let xs: Vec<_> = (0..120)
            .map(|i| {
                let hand = at(1.2 + f64::from(i) / 60.);
                assert!(hand.tips.iter().all(|p| p.weight == 0.));
                hand.x
            })
            .collect();
        let path: f64 = xs.windows(2).map(|p| (p[1] - p[0]).abs()).sum();
        assert!(path < 2. * (home.x - close.x) + 0.15, "path {path}");
        for p in xs.windows(3) {
            assert!((p[0] - 2. * p[1] + p[2]).abs() < 0.13, "{p:?}");
        }
    }

    #[test]
    fn rapid_trills_transfer_weight_without_losing_the_key() {
        for side in [-1., 1.] {
            let roll = |velocity| {
                let events = run(&[60, 62], side, 0.08, velocity);
                let mut turns = Vec::new();
                for e in &events[6..14] {
                    let p = sample(&events, &[], side, e.start, (5., 26., 0.), false);
                    let (s, c) = p.turn.sin_cos();
                    let pad = p.tips.iter().find(|tip| tip.weight == 1.).unwrap();
                    let x = p.x + side * size(0.) * (c * pad.x - s * pad.y);
                    assert_eq!(pad.pitch, e.keys.iter().flatten().next().unwrap().pitch);
                    assert!((x - key(pad.pitch)).abs() < 0.10);
                    turns.push(p.turn);
                }
                turns.windows(2).map(|t| (t[1] - t[0]).abs()).sum::<f64>() / 7.
            };
            let (soft, loud) = (roll(0.3), roll(0.9));
            assert!(
                soft > 0.01 && loud > soft * 1.3 && loud < 0.14,
                "{soft} {loud}"
            );
        }
    }

    #[test]
    fn substituted_fingers_clear_the_key_between_attacks() {
        for side in [-1., 1.] {
            for gap in [0.05, 0.08] {
                let events = run(&[65], side, gap, 0.78);
                let at = |t| sample(&events, &[], side, t, (5., 26., 0.), false);
                for e in &events {
                    let down = at(e.start);
                    assert_eq!(down.tips.iter().filter(|tip| tip.weight >= 0.5).count(), 1);
                }
                for pair in events.windows(2) {
                    let up = at((pair[0].end + pair[1].start) * 0.5);
                    assert!(up.tips.iter().all(|tip| tip.weight < 0.05));
                }
            }
        }
    }

    #[test]
    fn repeated_dyads_rebound_together() {
        let notes: Vec<_> = (0..8)
            .flat_map(|i| {
                let start = i as f64 * 0.125;
                [60, 64].map(|pitch| Note {
                    pitch,
                    start,
                    end: start + 0.12,
                    velocity: 0.8,
                })
            })
            .collect();
        let events = crate::fingering::plan(&notes, 1., &[]);
        let at = |t| sample(&events, &[], 1., t, (5., 26., 0.), false);
        let (a, b) = (&events[3], &events[4]);
        let (down, up, next) = (at(a.start), at((a.end + b.start) * 0.5), at(b.start));
        let thumb_depth = |pose: Pose| {
            let (s, c) = pose.turn.sin_cos();
            let thumb = pose.tips[0];
            pose.y + size(0.) * (s * thumb.x + c * thumb.y)
        };
        for p in [down, next] {
            assert!((thumb_depth(p) - thumb_depth(up)).abs() < 0.10);
            assert_eq!(p.tips.iter().filter(|t| t.weight == 1.).count(), 2);
            assert!(up.lift > p.lift + 0.05);
        }
        assert!(up.tips.iter().all(|t| t.weight < 0.05));
    }

    #[test]
    fn arpeggios_sweep_through_the_turn_and_lead_the_thumb() {
        let arc = run(&[60, 64, 67, 72, 67, 64], 1., 0.125, 0.75);
        let at = |i: usize| sample(&arc, &[], 1., arc[i].start, (5., 26., 0.), false);
        assert!(at(15).x > at(12).x + 0.75);
        assert!(at(17).y > at(13).y + 0.14);
        let run = run(
            &[60, 64, 67, 72, 76, 79, 84, 79, 76, 72, 67, 64],
            1.,
            0.1,
            0.75,
        );
        let x = |i: usize| sample(&run, &[], 1., run[i].start, (5., 26., 0.), false).x;
        assert!(x(14) - x(13) > 0.65 && x(16) - x(15) > 0.65);
        assert!(x(15) - x(14) < 5.3);
    }

    #[test]
    fn fast_arpeggios_keep_thumb_clear_and_carry_the_hand_across_the_keys() {
        for side in [-1., 1.] {
            let events = run(
                &[60, 64, 67, 72, 76, 79, 84, 79, 76, 72, 67, 64],
                side,
                0.072,
                0.75,
            );
            let at = |t| sample(&events, &[], side, t, (5.12, 26., 0.), false);
            for e in &events {
                let p = at(e.start);
                let (s, c) = p.turn.sin_cos();
                let pad = p.tips.iter().find(|tip| tip.weight == 1.).unwrap();
                let x = p.x + side * size(0.) * (c * pad.x - s * pad.y);
                assert!((x - key(pad.pitch)).abs() < 0.445);
                if e.keys[0].is_some() {
                    assert!(p.tips[0].x < -1.53, "thumb at {}: {}", e.start, p.tips[0].x);
                }
            }
            let mut prev = at(0.);
            for frame in 1..150 {
                let p = at(f64::from(frame) / 60.);
                assert!((p.x - prev.x).abs() < 1.12);
                for (a, b) in p.tips.iter().zip(prev.tips) {
                    assert!(
                        (a.x - b.x).hypot(a.y - b.y) < 0.49,
                        "{side} frame {frame}: {a:?} {b:?}"
                    );
                }
                prev = p;
            }
        }
    }

    #[test]
    fn local_window_matches_full_score_at_both_filter_edges() {
        let events: Vec<_> = (0..100)
            .map(|i| {
                let t = f64::from(i) * 0.045;
                tap(60 + i % 12, 2, 1., t, t + 0.021)
            })
            .collect();
        for t in [-1., 0., 2., 4.55, 6.] {
            for time in [t - 7. * STEP, t, t + 7. * STEP] {
                let at = |notes: &[Event]| {
                    target(notes, &[], 1., time, (5., 26., 0.), false, |e| {
                        grip(e, 1., 5., 26., 0.)
                    })
                };
                assert_eq!(at(window(&events, t, PREPARATION, true)), at(&events));
            }
        }
    }

    #[test]
    fn contact_stays_on_projected_keys_in_both_hands() {
        for side in [-1., 1.] {
            for pitch in [60, 61] {
                let events = [tap(pitch, 2, side, 0., 1.)];
                for (focus, slope) in [(26., 0.), (17., 0.12), (31., 0.09)] {
                    let p = sample(&events, &[], side, 0.1, (5., focus, slope), false);
                    let pad = p.tips[2];
                    let (sin, cos) = p.turn.sin_cos();
                    let x = p.x + side * size(slope) * (cos * pad.x - sin * pad.y);
                    let y = p.y + size(slope) * (sin * pad.x + cos * pad.y);
                    let projected = key(pitch) + (key(pitch) - focus) * slope * y / 5.;
                    assert!((x - projected).abs() < 1e-8);
                    assert_eq!(pad.weight, 1.);
                }
            }
        }
    }

    #[test]
    fn a_wrist_shift_keeps_a_grounded_thumb_on_its_black_key() {
        let events = [tap(51, 0, -1., 0., 1.)];
        let view = (5., 26., 0.);
        let mut moving = sample(&events, &[], -1., 0.1, view, false);
        moving.y += 1.5;
        moving.tips[0].hover += 0.1;
        let fixed = fit_fingers(moving, -1., view);
        let thumb = fixed.tips[0];
        let (s, c) = fixed.turn.sin_cos();
        let depth = (fixed.y + size(0.) * (s * thumb.x + c * thumb.y)) / view.0;
        assert!(depth <= 0.63);
        assert!((thumb.hover - 0.25).abs() < 1e-8);
    }

    #[test]
    fn rolled_chords_land_inside_the_projected_key_faces() {
        for (side, pitches) in [
            (-1., [45, 46, 52, 54, 57]),
            (-1., [80, 84, 89, 90, 92]),
            (1., [87, 93, 96, 97, 99]),
        ] {
            let mut notes = pitches.map(|pitch| Note {
                start: 0.,
                end: 1.,
                pitch,
                velocity: 0.8,
            });
            crate::fingering::roll(&mut notes, side);
            let events = crate::fingering::plan(&notes, side, &[]);
            for note in notes {
                let p = sample(&events, &[], side, note.start, (5., 26., 0.09), false);
                let pad = p
                    .tips
                    .iter()
                    .find(|tip| tip.pitch == note.pitch && tip.weight == 1.)
                    .unwrap();
                let (sin, cos) = p.turn.sin_cos();
                let x = p.x + side * size(0.09) * (cos * pad.x - sin * pad.y);
                let depth = (p.y + size(0.09) * (sin * pad.x + cos * pad.y)) / 5.;
                let k = key(note.pitch);
                let miss = (x - k - (k - 26.) * 0.09 * depth).abs();
                let room = if k.fract() == 0. || depth < 0.68 {
                    0.18
                } else {
                    0.28
                };
                assert!(miss <= room, "key {} off by {miss}", note.pitch);
            }
        }
    }

    #[test]
    fn fast_turn_lands_inside_the_narrow_part_of_a_white_key() {
        let step = 0.055;
        let notes = [68, 60, 54]
            .into_iter()
            .enumerate()
            .map(|(i, pitch)| Note {
                pitch,
                start: i as f64 * step,
                end: (i as f64 + 0.95) * step,
                velocity: 0.85,
            })
            .collect::<Vec<_>>();
        let events = crate::fingering::plan(&notes, 1., &[]);
        let h = sample(&events, &[], 1., step, (5.12, 26., 0.), false);
        let tip = h
            .tips
            .iter()
            .find(|p| p.pitch == 60 && p.weight == 1.)
            .unwrap();
        let (s, c) = h.turn.sin_cos();
        let x = h.x + size(0.) * (c * tip.x - s * tip.y);
        let y = h.y + size(0.) * (s * tip.x + c * tip.y);
        assert!(y > 5.12 * 0.67 || x < key(61) - 0.29);
    }

    #[test]
    fn raised_fingers_clear_the_fallboard_on_a_black_key_thumb_strike() {
        for side in [-1., 1.] {
            let notes = [tap(61, 0, side, 0., 1.)];
            let h = sample(&notes, &[], side, 0., (4.9, 24., 0.12), false);
            let (s, c) = h.turn.sin_cos();
            assert_eq!(h.tips[0].weight, 1.);
            for finger in &h.tips[1..] {
                let y = h.y / size(0.12) + finger.x * s + finger.y * c;
                assert!(y > 0.55);
            }
        }
    }

    #[test]
    fn thumb_reaches_the_white_key_under_a_crossing_hand() {
        let left = [tap(64, 0, -1., 0., 1.)];
        let right = [tap(54, 1, 1., 0., 1.)];
        let hand = sample(&left, &right, -1., 0.12, (4.6, 22., 0.12), false);
        let thumb = hand.tips[0];
        let (sin, cos) = hand.turn.sin_cos();
        let x = hand.x - size(0.12) * (cos * thumb.x - sin * thumb.y);
        let depth = (hand.y + size(0.12) * (sin * thumb.x + cos * thumb.y)) / 4.6;
        assert!((0.7..0.94).contains(&depth));
        assert!((x - (key(64) + (key(64) - 22.) * 0.12 * depth)).abs() < 0.1);
    }

    #[test]
    fn even_dynamics_build_and_settle_within_each_phrase_without_changing_the_strikes() {
        let line = |start: f64, velocity: f64| {
            (0..9).map(move |i| {
                let time = start + 0.34 * f64::from(i);
                Note {
                    pitch: 62,
                    start: time,
                    end: time + 0.24,
                    velocity,
                }
            })
        };
        let notes: Vec<_> = line(0., 0.63).chain(line(4., 0.16)).collect();
        let events = crate::fingering::plan(&notes, 1., &[]);
        let strike = |i: usize| {
            let p = sample(&events, &[], 1., notes[i].start, (5., 26., 0.), false);
            assert!(p.tips.iter().any(|tip| tip.pitch == 62 && tip.weight == 1.));
            p.lift
        };
        for i in [1, 7] {
            assert!(
                strike(i) > strike(4) + 0.02,
                "level {i}: {} vs {}",
                strike(i),
                strike(4)
            );
            assert!(strike(i + 9) > strike(4) + 0.07);
        }
        assert!((strike(13) - strike(10)).abs() < 0.03);
    }

    #[test]
    fn a_quiet_scale_keeps_the_free_fingers_close_to_the_keys() {
        for side in [-1., 1.] {
            let height = |velocity| {
                let events = run(
                    &[60, 62, 64, 65, 67, 69, 71, 72, 71, 69, 67, 65, 64, 62],
                    side,
                    0.09,
                    velocity,
                );
                let mut total = 0.;
                let mut count = 0;
                for e in &events[5..30] {
                    let hand = sample(&events, &[], side, e.start, (5., 26., 0.), false);
                    assert_eq!(hand.tips.iter().filter(|t| t.weight == 1.).count(), 1);
                    for tip in hand.tips.iter().filter(|t| t.weight == 0.) {
                        total += tip.hover;
                        count += 1;
                    }
                }
                total / f64::from(count)
            };
            let (quiet, loud) = (height(0.16), height(0.96));
            assert!(
                quiet < 0.60 && quiet + 0.22 < loud,
                "quiet {quiet}, loud {loud}"
            );
        }
    }

    #[test]
    fn accents_staccato_and_run_direction_shape_the_wrist() {
        let held = tap(64, 2, 1., 0., 1.);
        let mut soft = held.clone();
        soft.keys[2].as_mut().unwrap().velocity = 0.25;
        soft.touch = Touch::new(&soft.keys);
        let lift = |note, t| sample(&[note], &[], 1., t, (5., 26., 0.), false).lift;
        assert!(lift(held.clone(), 0.) + 0.07 < lift(soft, 0.));
        assert!(lift(tap(64, 2, 1., 0., 0.08), 0.32) > lift(held.clone(), 0.32) + 0.04);
        let sweep = |pitch| gesture(&[held.clone(), tap(pitch, 2, 1., 0.26, 0.42)], 0.12, 1.).sweep;
        assert!(sweep(72) > 0.5 && sweep(55) < -0.5);
    }

    #[test]
    fn detached_chords_rebound_higher_even_with_the_same_planned_release() {
        let bounce = |duration| {
            let notes: Vec<_> = (0..10)
                .flat_map(|i| {
                    let start = f64::from(i) * 0.22;
                    [60, 64, 67].map(|pitch| Note {
                        start,
                        end: start + duration,
                        pitch,
                        velocity: 0.75,
                    })
                })
                .collect();
            let events = crate::fingering::plan(&notes, 1., &[]);
            let down = events[5].start;
            let at = |dt| sample(&events, &[], 1., down + dt, (5., 26., 0.), false);
            assert_eq!(at(0.).tips.iter().filter(|p| p.weight == 1.).count(), 3);
            (events[5].end, at(0.10).lift - at(0.).lift)
        };
        let (short, staccato) = bounce(0.068);
        let (long, legato) = bounce(0.215);
        assert_eq!(short, long);
        assert!(staccato > legato + 0.07, "{staccato} {legato}");
    }

    #[test]
    fn wrist_settles_without_sliding_the_held_pad() {
        let events = [tap(64, 2, 1., 0., 2.)];
        let at = |t| sample(&events, &[], 1., t, (5., 26., 0.), false);
        let (held, lifting) = (at(1.), at(1.95));
        assert!(held.y < lifting.y - 0.1);
        for p in [held, lifting] {
            let (s, c) = p.turn.sin_cos();
            let tip = p.tips[2];
            assert_eq!(tip.weight, 1.);
            assert!((p.x + size(0.) * (c * tip.x - s * tip.y) - key(64)).abs() < 0.001);
        }
    }

    #[test]
    fn a_sustained_chord_moves_at_the_wrist_while_the_pads_stay_planted() {
        let notes = [60, 64, 67].map(|pitch| Note {
            pitch,
            start: 0.,
            end: 2.6,
            velocity: 0.8,
        });
        for side in [-1., 1.] {
            let events = crate::fingering::plan(&notes, side, &[]);
            let at = |t| sample(&events, &[], side, t, (5., 26., 0.), false);
            let (a, b) = (at(1.1), at(1.92));
            assert!((a.turn - b.turn).abs() > 0.04, "{} {}", a.turn, b.turn);
            for p in [a, b] {
                let (s, c) = p.turn.sin_cos();
                for note in notes {
                    let tip = p.tips.iter().find(|tip| tip.pitch == note.pitch).unwrap();
                    assert_eq!(tip.weight, 1.);
                    let x = p.x + side * size(0.) * (c * tip.x - s * tip.y);
                    assert!((x - key(note.pitch)).abs() < 0.1);
                }
            }
        }
    }

    #[test]
    fn a_flying_wrist_is_not_tugged_between_two_staggered_chords() {
        let mut part = [
            tap(35, 4, -1., 0., 0.0224),
            tap(40, 3, -1., 0.0016, 0.0224),
            tap(71, 0, -1., 0.1172, 0.26),
            tap(68, 1, -1., 0.1188, 0.26),
            tap(62, 3, -1., 0.1276, 0.26),
        ];
        part[2].keys[2] = tap(64, 2, -1., 0.1172, 0.26).keys[2];
        part[1].held[4] = 1;
        part[3].held = [1, 0, 1, 0, 0];
        part[4].held = [2, 1, 2, 0, 0];
        for event in &mut part[..2] {
            event.center = 11.73;
            event.position = [0, 0, 0, 40, 35];
        }
        for event in &mut part[2..] {
            event.center = 25.29;
            event.position = [71, 68, 64, 62, 0];
        }
        phrase(&mut part, -1.);
        let at = |t| sample(&part, &[], -1., t, (5., 26., 0.), false);
        for event in &part {
            let hand = at(event.start);
            let (s, c) = hand.turn.sin_cos();
            for note in event.keys.iter().flatten() {
                let pad = hand.tips.iter().find(|p| p.pitch == note.pitch).unwrap();
                let x = hand.x - size(0.) * (c * pad.x - s * pad.y);
                assert_eq!(pad.weight, 1.);
                assert!((x - key(note.pitch)).abs() <= 0.24 + 1e-6);
            }
        }
        let mut peak = 0.0_f64;
        for frame in 10..=27 {
            let t = frame as f64 / 240.;
            peak = peak.max((at(t).x - at(t - 1. / 120.).x).abs());
        }
        assert!(peak < 2.2, "peak {peak}");
    }

    #[test]
    fn fast_octave_jumps_use_the_whole_gap_between_contacts() {
        let notes: Vec<_> = [39, 87, 39, 87, 39]
            .into_iter()
            .enumerate()
            .flat_map(|(i, root)| {
                let start = i as f64 * 0.1065;
                [root, root + 12].map(|pitch| Note {
                    pitch,
                    start,
                    end: start + 0.1,
                    velocity: 0.78,
                })
            })
            .collect();
        for side in [-1., 1.] {
            let events = crate::fingering::plan(&notes, side, &[]);
            let at = |t| sample(&events, &[], side, t, (5., 26., 0.), false);
            for e in &events {
                let p = at(e.start);
                for f in [0, 4] {
                    assert_eq!(p.tips[f].weight, 1.);
                    assert_eq!(p.tips[f].pitch, e.keys[f].unwrap().pitch);
                }
            }
            for i in 0..50 {
                let t = f64::from(i) / 120.;
                let step = (at(t + 1. / 60.).x - at(t).x).abs();
                assert!(step < 7., "side {side}, t {t}, step {step}");
            }
        }
    }

    #[test]
    fn octave_leap_blends_through_the_attack() {
        let events = [tap(60, 2, 1., 0., 0.034), tap(72, 2, 1., 0.18, 0.5)];
        let x: [f64; 22] = std::array::from_fn(|i| {
            sample(
                &events,
                &[],
                1.,
                (i as f64 - 5.) / 60.,
                (5., 26., 0.),
                false,
            )
            .x
        });
        for p in x.windows(4) {
            let jerk = p[3] - 3. * p[2] + 3. * p[1] - p[0];
            assert!(jerk.abs() < 0.3, "{p:?}");
        }
    }

    #[test]
    fn a_pivot_preserves_the_first_frame_of_a_short_attack() {
        let mut a = tap(60, 2, 1., 0., 0.0131);
        a.position[0] = 53;
        a.keys[0] = tap(53, 0, 1., 0., a.end).keys[0];
        a.center = 22.95;
        let mut b = tap(72, 4, 1., 0.0177, 0.04);
        b.center = 27.27;
        let events = [a, b];
        for t in [0., 0.005, 0.013] {
            let hand = sample(&events, &[], 1., t, (5., 26., 0.), false);
            let (s, c) = hand.turn.sin_cos();
            for f in [0, 2] {
                let tip = hand.tips[f];
                let x = hand.x + size(0.) * (c * tip.x - s * tip.y);
                assert_eq!(tip.weight, 1.);
                assert!(
                    (x - key(tip.pitch)).abs() <= 0.24 + 1e-6,
                    "t={t}, finger {f}, x={x}"
                );
                assert!(tip.hover < 1e-6);
            }
        }
    }

    #[test]
    fn a_legato_change_of_grip_has_time_to_pivot_even_at_one_tick_of_clearance() {
        // A sustained inside voice ends at, or one MIDI tick before, the
        // next attack. Neither the held key nor the new attack can move.
        for gap in [0., 1. / 1920., 0.008] {
            let hit = 0.0974;
            let mut a = tap(44, 1, -1., 0., hit - gap);
            a.position = [0, 44, 43, 0, 37];
            a.center = 12.744;
            let mut b = tap(40, 2, -1., hit, 0.31);
            b.position = [0, 0, 40, 37, 32];
            b.center = 10.23;
            let events = [a, b];
            let at = |t| sample(&events, &[], -1., t, (5., 26., 0.), false);
            let mut previous = at(hit - 0.04);
            let mut peak = 0.0_f64;
            for step in -159..=80 {
                let t = hit + step as f64 / 4000.;
                let hand = at(t);
                peak = peak.max((hand.x - previous.x).hypot(hand.y - previous.y));
                if t <= hit - gap || t >= hit {
                    let finger = if t < hit { 1 } else { 2 };
                    let pad = hand.tips[finger];
                    let (s, c) = hand.turn.sin_cos();
                    let x = hand.x - size(0.) * (c * pad.x - s * pad.y);
                    assert_eq!(pad.weight, 1.);
                    assert!((x - key(pad.pitch)).abs() <= 0.24 + 1e-6);
                }
                previous = hand;
            }
            assert!(peak < 0.035, "gap {gap}, peak {peak}");
        }
    }

    #[test]
    fn connected_fingers_prepare_and_release_independently() {
        let mut events = [tap(60, 1, 1., 0., 0.37), tap(63, 2, 1., 0.40, 0.8)];
        events[0].position[2] = 63;
        events[1].position = events[0].position;
        events[1].center = events[0].center;
        let at = |t| sample(&events, &[], 1., t, (5., 26., 0.), false).tips;
        let (early, ready, hit, after) = (at(0.16), at(0.33), at(0.40), at(0.53));
        assert_eq!(ready[1].weight, 1.);
        assert!(ready[2].hover > early[2].hover && ready[2].curl < early[2].curl);
        assert_eq!(hit[2].weight, 1.);
        assert!(hit[1].weight > 0. && hit[1].weight < 1.);
        assert!(after[1].curl > hit[1].curl && after[2].weight == 1.);
        for frame in 12..32 {
            let t = frame as f64 / 60.;
            let (a, b) = (at(t), at(t + 1. / 60.));
            for (a, b) in a.iter().zip(b) {
                assert!((a.x - b.x).hypot(a.y - b.y) < 0.28, "frame {frame}");
            }
        }
    }

    #[test]
    fn repeated_key_folds_between_strikes() {
        let events = [tap(61, 1, 1., 0., 0.1), tap(61, 1, 1., 0.26, 0.45)];
        let at = |t| sample(&events, &[], 1., t, (5., 26., 0.), false).tips[1];
        let (first, up, next) = (at(0.1), at(0.18), at(0.26));
        assert_eq!((first.weight, next.weight), (1., 1.));
        assert!(up.weight < 1e-12);
        assert!(up.curl > 0.3 && up.y > first.y + 0.15 && up.y > next.y + 0.15);
    }

    #[test]
    fn repeated_finger_lifts_and_lands_without_a_cut() {
        let events = [tap(60, 2, 1., 0., 0.1), tap(62, 2, 1., 0.16, 0.4)];
        let at = |t| sample(&events, &[], 1., t, (5., 26., 0.), false);
        assert_eq!(at(0.1).tips[2].weight, 1.);
        assert_eq!(at(0.13).tips[2].weight, 0.);
        assert_eq!(at(0.16).tips[2].weight, 1.);
        for t in [0.1, 0.16] {
            let (a, b) = (at(t - 1e-6), at(t + 1e-6));
            assert!((a.x - b.x).abs() + (a.y - b.y).abs() < 0.001);
            for (l, r) in a.tips.iter().zip(b.tips) {
                assert!((l.x - r.x).abs() + (l.y - r.y).abs() < 0.001);
            }
        }
    }

    #[test]
    fn the_return_from_a_rest_keeps_moving_toward_the_new_register() {
        for side in [-1., 1.] {
            for pitch in [36, 48, 55, 67, 72, 84] {
                let events = [tap(60, 2, side, 0., 0.4), tap(pitch, 2, side, 4., 4.5)];
                let pose = |t| sample(&events, &[], side, t, (5., 26., 0.), false);
                let goal = pose(4.).x;
                let mut distance = (goal - pose(2.5).x).abs();
                for frame in 1..=180 {
                    let hand = pose(2.5 + f64::from(frame) / 120.);
                    let next = (goal - hand.x).abs();
                    assert!(
                        next <= distance + 0.005,
                        "return to {pitch} at frame {frame}, {distance} -> {next}"
                    );
                    distance = next;
                }
                assert_eq!(pose(4.).tips[2].weight, 1.);
            }
        }
    }

    #[test]
    fn a_final_release_keeps_the_idle_gesture_in_place_without_a_camera_pull() {
        for (side, pitch) in [(-1., 24), (1., 103)] {
            let events = [tap(pitch, 2, side, 0., 1.7)];
            let at = |t, focus| sample(&events, &[], side, t, (5., focus, 0.), false);
            let held = at(1.68, 26.);
            let rebound = at(1.94, 26.);
            let settled = at(4., 26.);
            assert_eq!(held.tips[2].weight, 1.);
            assert!(rebound.lift > settled.lift + 0.23);
            let later = at(6.1, 26.);
            assert_eq!(settled.x, later.x);
            assert!((settled.turn - later.turn).abs() > 0.004);
            assert_eq!(settled, at(4., 16.));
            assert!((held.x - settled.x) * side > 8.);
            assert!(settled.y > 5.1);
            assert!((-2.3..-1.9).contains(&settled.tips[0].x));
            for hand in [settled, later] {
                assert!(hand.tips[1..]
                    .iter()
                    .all(|tip| tip.curl > 0.25 && tip.weight == 0.));
            }
        }
    }

    #[test]
    fn idle_motion_rolls_the_wrist_and_flexes_the_fingers_without_chasing_notes() {
        for side in [-1., 1.] {
            let events = [tap(60, 2, side, 0., 0.4), tap(60, 2, side, 7., 7.5)];
            let at = |t| sample(&events, &[], side, t, (5., 26., 0.), false);
            let start = at(2.);
            let (mut wrist, mut fingers, mut curl) = (0_f64, 0_f64, 0_f64);
            for frame in 120..=300 {
                let p = at(frame as f64 / 60.);
                assert_eq!(p.x, start.x);
                assert!(p.tips.iter().all(|tip| tip.weight == 0.));
                wrist = wrist.max((p.turn - start.turn).abs());
                fingers = fingers.max((p.tips[1].y - start.tips[1].y).abs());
                curl = curl.max((p.tips[4].curl - start.tips[4].curl).abs());
            }
            assert!((0.025..0.095).contains(&wrist), "wrist {wrist}");
            assert!((0.06..0.32).contains(&fingers), "fingers {fingers}");
            assert!(curl > 0.1, "curl {curl}");
            assert_eq!(at(2.), start);
            assert_eq!(at(7.).tips[2].weight, 1.);
        }
    }

    #[test]
    fn a_late_entrance_leads_with_the_wrist_before_opening_the_playing_finger() {
        for (side, pitch) in [(-1., 36), (1., 84)] {
            let at = |pitch, t| {
                sample(
                    &[tap(pitch, 2, side, 4., 4.5)],
                    &[],
                    side,
                    t,
                    (5., 26., 0.),
                    false,
                )
            };
            let idle = at(pitch, 1.5);
            let ready = at(pitch, 3.18);
            let black = at(pitch + 1, 3.18);
            assert!((ready.x - idle.x) * side > 0.4);
            assert!(ready.y - black.y > 0.1, "{ready:?} {black:?}");
            assert!(ready.tips.iter().all(|tip| tip.weight == 0.));
            let opened = at(pitch, 3.9);
            assert!(opened.tips[2].curl < idle.tips[2].curl);
            assert_eq!(at(pitch, 4.).tips[2].weight, 1.);
        }
    }

    #[test]
    fn resting_wrist_and_fingers_move_gently_without_false_attacks() {
        let events = [tap(60, 2, 1., 0., 0.4), tap(67, 4, 1., 4., 4.5)];
        let pose = |t| sample(&events, &[], 1., t, (5., 26., 0.), false);
        let idle = pose(1.5);
        let crossing = [tap(60, 2, -1., 2.9, 3.2)];
        let later = sample(&events, &crossing, 1., 3., (5., 26., 0.), true);
        assert_eq!(idle.rest, 1.);
        assert_eq!(idle, pose(1.5));
        assert!(later.x > pose(3.).x);
        let preparing = sample(&events, &crossing, 1., 2.65, (5., 26., 0.), true);
        assert!(preparing.x > pose(2.65).x && preparing.x < later.x);
        assert!(later.y - idle.y > 0.4);
        assert!((idle.turn - later.turn).abs() > 0.005);
        assert!(later.tips[1].curl > idle.tips[1].curl);
        for (a, b) in idle.tips.iter().zip(later.tips) {
            assert!((a.x - b.x).hypot(a.y - b.y) < 0.30, "{a:?} {b:?}");
            assert_eq!(b.weight, 0.);
        }
        // The idle fast path must meet the moving pose on both sides of a rest.
        for t in [1.18, 3.31] {
            let (a, b) = (pose(t - 1e-6), pose(t + 1e-6));
            assert!((a.x - b.x).hypot(a.y - b.y) < 0.001);
            assert!((a.turn - b.turn).abs() < 0.001);
            for (l, r) in a.tips.iter().zip(b.tips) {
                assert!((l.x - r.x).hypot(l.y - r.y) < 0.001);
                assert_eq!((l.weight, r.weight), (0., 0.));
            }
        }
        assert!(pose(3.9).rest < 0.1);
        assert_eq!(pose(4.).tips[4].weight, 1.);
    }

    #[test]
    fn unused_fingers_relax_between_the_playing_fingers_on_a_wide_chord() {
        for (side, pitches, free) in [(-1., &[59, 63, 68, 71][..], 2), (1., &[63, 71, 75][..], 1)] {
            let notes: Vec<_> = pitches
                .iter()
                .map(|&pitch| Note {
                    pitch,
                    start: 0.,
                    end: 1.7,
                    velocity: 0.8,
                })
                .collect();
            let events = crate::fingering::plan(&notes, side, &[]);
            let tips = sample(&events, &[], side, 0.45, (5.12, 26., 0.), false).tips;
            let (left, idle, right) = (tips[free - 1], tips[free], tips[free + 1]);
            assert_eq!((left.weight, idle.weight, right.weight), (1., 0., 1.));
            assert!(
                (idle.x - (left.x + right.x) / 2.).abs() < 0.25,
                "{side}: {left:?}, {idle:?}, {right:?}"
            );
            assert!(idle.y > left.y.min(right.y) - 0.25);
        }
    }

    #[test]
    fn wide_chords_reach_each_key_without_flattening_the_little_finger() {
        for side in [-1., 1.] {
            for (root, third) in (48..60).flat_map(|r| [(r, 3), (r, 4)]) {
                let notes = [0, third, 7, 12].map(|offset| Note {
                    start: 0.,
                    end: 1.,
                    velocity: 0.8,
                    pitch: root + offset,
                });
                let events = crate::fingering::plan(&notes, side, &[]);
                assert_eq!(
                    events[0].keys.iter().flatten().count(),
                    4,
                    "{side} {root} {third}"
                );
                for (h, focus, slope) in [(5.12, 26., 0.), (4.55, 20., 0.13)] {
                    let pose = sample(&events, &[], side, 0., (h, focus, slope), false);
                    let (sin, cos) = pose.turn.sin_cos();
                    let pinky = pose.tips[4];
                    assert!((pinky.x - pinky.root).abs() < 0.7 * (Y[4] - pinky.y));
                    for (tip, note) in pose.tips.iter().zip(events[0].keys) {
                        let Some(n) = note else { continue };
                        let x = pose.x + side * size(slope) * (cos * tip.x - sin * tip.y);
                        let depth = (pose.y + size(slope) * (sin * tip.x + cos * tip.y)) / h;
                        let k = key(n.pitch);
                        assert_eq!(tip.weight, 1.);
                        assert!((x - k - (k - focus) * slope * depth).abs() < 0.2);
                        assert!(if k.fract() == 0. {
                            (0.15..0.62).contains(&depth)
                        } else {
                            (0.30..0.96).contains(&depth)
                        });
                    }
                }
            }
        }
    }

    #[test]
    fn crossing_and_thumb_pass_keep_joints_bounded() {
        let events = [tap(60, 2, 1., 0., 0.08), tap(62, 0, 1., 0.25, 0.5)];
        let other = [tap(62, 2, -1., 0., 0.6)];
        let mid = sample(&events, &other, 1., 0.125, (5., 26., 0.), true);
        assert!(mid.lift > sample(&events, &[], 1., 0.125, (5., 26., 0.), false).lift);
        for frame in -60..120 {
            let p = sample(
                &events,
                &other,
                1.,
                frame as f64 / 100.,
                (5., 26., 0.),
                true,
            );
            for (i, tip) in p.tips.iter().enumerate() {
                assert!(tip.y < Y[i]);
                assert!((tip.x - tip.root).hypot(tip.y - Y[i]) <= LENGTH[i] + 0.03);
            }
        }
    }
}
