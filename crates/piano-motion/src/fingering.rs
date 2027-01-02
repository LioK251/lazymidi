use crate::{key, Event, Note, FRAME};

// Thumb to little finger, in white-key widths relative to the palm.
pub(crate) const REACH: [f64; 5] = [-2.65, -1.17, -0.26, 0.68, 1.68];

struct Grip {
    mask: u8,
    carried: bool,
    pitches: [u8; 5],
    occupied: [(u8, f64); 5],
    until: f64,
    previous: [u8; 5],
    earlier: [u8; 5],
    center: f64,
    low: f64,
    high: f64,
    cost: f64,
}

fn fingers(mask: u8) -> impl Iterator<Item = usize> {
    (0..5).filter(move |f| mask & (1 << f) != 0)
}

// At full extension the outer pads can land inside their keys. The index
// opens toward the thumb more easily than the ring opens toward the pinky.
fn bounds(home: f64, f: usize, side: f64) -> (f64, f64) {
    let inner = [1.56, 1.64, 1.37, 0.97, 1.41][f];
    let outer = [1.10, 1.25, 1.22, 1.18, 1.70][f];
    if side > 0. {
        (home - outer, home + inner)
    } else {
        (home - inner, home + outer)
    }
}

// A held finger must stay on the correct side of each new strike and share
// a reachable wrist interval with it.
fn can_hold(pitches: [u8; 5], side: f64, f: usize, pitch: u8) -> bool {
    if pitches[f] != 0 {
        return false;
    }
    let x = key(pitch);
    let (low, high) = bounds(x - side * REACH[f], f, side);
    for (j, note) in pitches.into_iter().enumerate() {
        if note == 0 {
            continue;
        }
        let y = key(note);
        let distance = (y - x) * side * if j > f { 1. } else { -1. };
        if distance < 0.5 * j.abs_diff(f) as f64 || distance > 7. {
            return false;
        }
        let (a, b) = bounds(y - side * REACH[j], j, side);
        if low > b || high < a {
            return false;
        }
    }
    true
}

fn wrist_range(chord: &[Note], mask: u8, side: f64) -> Option<(f64, f64, f64)> {
    let mut low = f64::NEG_INFINITY;
    let mut high = f64::INFINITY;
    let mut sum = 0.;
    for (n, f) in chord.iter().zip(fingers(mask)) {
        let home = key(n.pitch) - side * REACH[f];
        let (min, max) = bounds(home, f, side);
        low = low.max(min);
        high = high.min(max);
        if low > high {
            return None;
        }
        sum += home;
    }
    Some((low, high, (sum / chord.len() as f64).clamp(low, high)))
}

fn grip(chord: &[Note], mask: u8, side: f64) -> Option<Grip> {
    let (low, high, center) = wrist_range(chord, mask, side)?;
    let mut cost = 0.;
    let mut pitches = [0; 5];
    let mut occupied = [(0, 0.); 5];
    let mut until = 0_f64;
    let mut previous: Option<(usize, f64)> = None;
    for (n, f) in chord.iter().zip(fingers(mask)) {
        pitches[f] = n.pitch;
        occupied[f] = (n.pitch, n.end);
        until = until.max(n.end);
        let x = key(n.pitch);
        cost += [0.06, 0., 0.02, 0.10, 0.18][f];
        if x.fract() == 0. {
            cost += [1.12, 0.05, 0., 0.03, 0.61][f];
        }
        if let Some((prev, prev_x)) = previous {
            // Skipping a digit inside a close third crowds the unused fingertip.
            let space = (x - prev_x).abs();
            cost += ((f - prev) as f64 * 1.24 - space).max(0.).powi(2) * 1.9;
            // Reserve a wide split for the thumb. The outer fingers share
            // a much smaller range, especially the ring and little finger.
            if prev == 0 {
                let span = 2.85 + 1.55 * (f - 1) as f64;
                cost += (space - span).max(0.).powi(2) * 4.;
            } else {
                let span = if f == 4 { 1.75 } else { 2.1 } + 1.36 * (f - prev - 1) as f64;
                cost += (space - span).max(0.).powi(2) * 3.;
            }
        }
        previous = Some((f, x));
        cost += ((x - center) * side - REACH[f]).powi(2) * 0.45;
    }
    Some(Grip {
        mask,
        carried: false,
        pitches,
        occupied,
        until,
        previous: [0; 5],
        earlier: [0; 5],
        center,
        low,
        high,
        cost,
    })
}

fn masks(count: usize) -> impl Iterator<Item = u8> {
    (1u8..32).filter(move |m| m.count_ones() as usize == count)
}

fn grips(chord: &[Note], side: f64) -> impl Iterator<Item = Grip> + '_ {
    masks(chord.len()).filter_map(move |m| grip(chord, m, side))
}

fn travel_limit(elapsed: f64) -> f64 {
    (elapsed - 1. / 60.).max(0.012) * 320.
}

fn travel(a: &Grip, b: &Grip, elapsed: f64) -> Option<f64> {
    // Prefer a short leap over skipping a playable octave. Reserve rejection
    // for teleports, e.g. from one end of the instrument to the other in 40 ms.
    let required = (a.low - b.high).max(b.low - a.high);
    (required <= travel_limit(elapsed)).then_some(required)
}

fn transition(a: &Grip, b: &Grip, step: f64, elapsed: f64) -> f64 {
    let Some(required) = travel(a, b, elapsed) else {
        return f64::INFINITY;
    };
    let distance = (a.center - b.center).abs();
    let urgency = (0.39 / (elapsed + 0.12)).clamp(0.12, 1.85);
    let mut cost = distance * 0.63 + (required - 34. * elapsed).max(0.) * 1.35;
    // Spread travel across several strokes instead of one large lurch.
    let sprint = (distance - 2.2 - elapsed * 12.).max(0.);
    cost += 0.2 * sprint.powi(2);
    // Remember the most recent finger in two- and three-note patterns.
    if elapsed <= 0.42 {
        for f in fingers(b.mask) {
            let pitch = b.pitches[f];
            if !a.pitches.contains(&pitch) {
                let prior = if a.previous.contains(&pitch) {
                    &a.previous
                } else {
                    &a.earlier
                };
                if prior[f] != pitch && prior.contains(&pitch) {
                    cost += 0.9;
                }
            }
        }
    }
    if a.mask.count_ones() == 1 && b.mask.count_ones() == 1 {
        let (mut i, mut j) = (a.mask.trailing_zeros(), b.mask.trailing_zeros());
        if step < 0. {
            std::mem::swap(&mut i, &mut j);
        }
        if step == 0. {
            // Rotate fingers on very fast repetitions, settle on slower ones.
            if i == j {
                cost += 1.6 * ((0.155 - elapsed) / 0.04).clamp(0., 1.);
            }
        } else if step.abs() <= 3.5 {
            // Leave white keys for the thumb when a scale turns on a black key.
            let (low, high) = if step < 0. { (b, a) } else { (a, b) };
            if step.abs() <= 1.
                && ((j == 4 && key(high.pitches[4]).fract() == 0.)
                    || (i == 0 && key(low.pitches[0]).fract() == 0.))
            {
                cost += 0.9;
            }
            if i == j {
                cost += 5.;
            } else if i > j {
                // Thumb passes under the middle or ring finger in a scale.
                cost += if j == 0 && (2..=3).contains(&i) {
                    if key(high.pitches[0]).fract() == 0. {
                        2.2
                    } else if high.pitches[0].abs_diff(low.pitches[i as usize]) == 1 {
                        0.
                    } else {
                        0.38
                    }
                } else {
                    5.
                };
            } else {
                let spacing = if step.abs() >= 2. { 1.75 } else { 1. };
                cost += (step.abs() - f64::from(j - i) * spacing).abs() * 0.47;
            }
        } else if elapsed < 0.11 {
            // On a fast, wide broken chord, open across the interval before
            // moving the palm. A 5-2-1 or 1-2-5 turn lets the arm flow through.
            let span = REACH[j as usize] - REACH[i as usize];
            cost += (step.abs().min(7.) - span * 1.7).max(0.).powi(2) * 0.4;
        }
    } else {
        // Pivot about common notes in broken or changing chords. Penalize
        // substitutions and slides, while allowing a new grip after a leap.
        for f in fingers(b.mask) {
            let pitch = b.pitches[f];
            if pitch != a.pitches[f] {
                if a.pitches.contains(&pitch) {
                    cost += 1.35;
                } else if a.pitches[f] != 0 && a.pitches[f].abs_diff(pitch) <= 2 {
                    cost += 0.22;
                }
            }
        }
    }
    cost * urgency
}

// Look ahead at either end of a run too, so the first attack prepares the
// same digits as the interior. A grip can override the hint at a hard jump.
fn finger_hint(notes: &[Note], i: usize, side: f64) -> Option<usize> {
    let here = notes[i].pitch;
    // A shift between two trills can look like four steps of a chromatic scale.
    let mut hint = None;
    for run in notes[i.saturating_sub(3)..(i + 4).min(notes.len())].windows(4) {
        if !run
            .windows(2)
            .all(|p| (0.022..=0.38).contains(&(p[1].start - p[0].start)))
        {
            continue;
        }
        let low = run[0].pitch.min(run[1].pitch);
        let high = run[0].pitch.max(run[1].pitch);
        if run[0].pitch == run[2].pitch
            && run[1].pitch == run[3].pitch
            && (1..=2).contains(&(high - low))
        {
            return Some(if (here == low) == (side > 0.) { 1 } else { 2 });
        }
        if run[0].pitch.abs_diff(run[3].pitch) == 3
            && run.windows(2).all(|p| p[0].pitch.abs_diff(p[1].pitch) == 1)
        {
            // Play black keys with the middle finger. Use the index to bridge
            // adjacent white keys where there is no black key between them.
            hint = Some(if key(here).fract() == 0. {
                2
            } else if key(here.saturating_add_signed(-side as i8)).fract() != 0. {
                1
            } else {
                0
            });
        }
    }
    hint
}

fn smooth(center: f64, neighbor: f64, gap: f64) -> f64 {
    center + (neighbor - center) * (0.64 - 1.2 * gap).max(0.)
}

// Paths sharing a later strike can lose the only finger that allows a
// pivot. Reserve enough digits on either side before those paths merge.
fn prepare_pivots(chord: &[Note], ahead: &[Note], side: f64, choices: &mut [Grip]) {
    let ahead = &ahead[..ahead.len().min(12)];
    for n in chord {
        if ahead[0].start + 0.09 >= n.end {
            continue;
        }
        let (mut lower, mut higher) = (0, 0);
        let mut until = n.end;
        for group in ahead.chunk_by(|a, b| a.start == b.start) {
            if group[0].start >= until || group.iter().any(|a| a.pitch == n.pitch) {
                break;
            }
            if lower + higher == 0 && group.iter().all(|a| a.end == n.end) {
                continue;
            }
            let below = group.iter().filter(|a| a.pitch < n.pitch).count();
            lower = lower.max(below);
            higher = higher.max(group.len() - below);
            until = n.end + 0.09;
        }
        if lower + higher == 0 || lower + higher >= 5 {
            continue;
        }
        if side < 0. {
            std::mem::swap(&mut lower, &mut higher);
        }
        for choice in &mut *choices {
            if !choice.pitches[lower..5 - higher].contains(&n.pitch) {
                choice.cost += 24.;
            }
        }
    }
}

// A chord has at most ten ordered fingerings. Keep the best path to
// each, so later attacks can affect which finger starts a phrase.
fn extend(
    group: &[Note],
    side: f64,
    previous: &[Grip],
    (step, elapsed): (f64, f64),
    margin: f64,
    hint: Option<usize>,
    options: &mut Vec<Grip>,
) -> (f64, [u8; 32]) {
    let mut links = [0u8; 32];
    let mut best = f64::INFINITY;
    options.clear();
    let start = group.iter().map(|n| n.start).fold(f64::INFINITY, f64::min);
    for mut candidate in grips(group, side) {
        let mask = candidate.mask;
        candidate.cost += 3.35 * (margin - candidate.center * side).max(0.).powi(2);
        if hint.is_some_and(|f| mask != 1 << f) {
            // Yield the preferred fingering when it would crowd the other palm.
            candidate.cost += if key(group[0].pitch) * side < margin {
                3.
            } else {
                5.5
            };
        }
        if !previous.is_empty() {
            let mut cost = f64::INFINITY;
            let mut parent = None;
            // A carried voice can release before, after or with the next chord.
            // A shared release alone should not force a scale into one grip.
            let sustains = |prior: &Grip| {
                prior.carried
                    || prior.until > candidate.until
                    || (prior.until > start + 0.09 && prior.until != candidate.until)
            };
            'parents: for prior in previous {
                let mut path = prior.cost;
                if path >= cost {
                    continue;
                }
                if sustains(prior) {
                    for (f, &(pitch, release)) in prior.occupied.iter().enumerate() {
                        if pitch == 0 {
                            continue;
                        }
                        let overlap =
                            release - start + if prior.pitches[f] == 0 { 0.09 } else { -0.03 };
                        if overlap > 0.
                            && !candidate.pitches.contains(&pitch)
                            && !can_hold(candidate.pitches, side, f, pitch)
                        {
                            path += 24. * (overlap / 0.09).min(4.);
                            if path >= cost {
                                continue 'parents;
                            }
                        }
                    }
                }
                path += transition(prior, &candidate, step, elapsed);
                if path < cost {
                    cost = path;
                    parent = Some(prior);
                }
            }
            let Some(prior) = parent else { continue };
            links[mask as usize] = prior.mask;
            if elapsed <= 0.42 {
                candidate.previous = prior.pitches;
                candidate.earlier = prior.previous;
            }
            if sustains(prior) {
                for (f, &(pitch, release)) in prior.occupied.iter().enumerate() {
                    if release > start + 0.03 && can_hold(candidate.pitches, side, f, pitch) {
                        candidate.occupied[f] = (pitch, release);
                        candidate.until = candidate.until.max(release);
                        candidate.carried = true;
                    }
                }
            }
            candidate.cost += cost;
        }
        best = best.min(candidate.cost);
        options.push(candidate);
    }
    let loudness: f64 = group.iter().map(|n| n.velocity).sum();
    (best - loudness, links)
}

// Match the onset window used to assign the two hands.
const CHORD_WINDOW: f64 = 0.035;
const ROLL_GAP: f64 = 0.045;

// Keep runs and trills with similarly spaced attacks separate.
fn grip_end(start: f64, last: f64) -> f64 {
    (start + CHORD_WINDOW).max(last + (2. * (last - start)).min(CHORD_WINDOW))
}

fn staggered_chord(
    notes: &[Note],
    first: usize,
    end: usize,
    side: f64,
    chord: &mut Vec<Note>,
) -> bool {
    let group = &notes[first..end];
    let (start, last) = (group[0].start, notes[end - 1].start);
    if start == last
        || (first > 0 && start <= notes[first - 1].start + CHORD_WINDOW)
        || notes
            .get(end)
            .is_some_and(|n| n.start <= grip_end(start, last))
        || group.iter().any(|n| n.end <= last)
    {
        return false;
    }
    sort_chord(group, side, chord);
    chord.len() == group.len()
}

fn fits(part: &[Note], side: f64) -> bool {
    part.len() <= 5
        && (key(part[0].pitch) - key(part[part.len() - 1].pitch)).abs() <= 7.
        && (part.len() <= 2 || masks(part.len()).any(|m| wrist_range(part, m, side).is_some()))
}

// Keep the first grip at the recorded times, delaying only an outer
// note that requires a second grip. Reserve time for the following attack.
fn roll_outlier(
    notes: &mut [Note],
    end: usize,
    side: f64,
    room: f64,
    chord: &mut Vec<Note>,
) -> Option<usize> {
    if room < 2. * ROLL_GAP {
        return None;
    }
    let t = notes[end - 1].start;
    let count = notes[..end]
        .iter()
        .rev()
        .take(7)
        .take_while(|n| t <= n.start + CHORD_WINDOW)
        .count();
    let first = end - count;
    // Two distinct taps are a leap. Roll only sustained dyads within one frame.
    if !(2..=6).contains(&count)
        || (count == 2
            && (t - notes[first].start > 1. / 60.
                || notes[first..end].iter().any(|n| n.end < t + 2. * ROLL_GAP)))
        || !staggered_chord(notes, first, end, side, chord)
        || fits(chord, side)
    {
        return None;
    }
    let last = count - 1;
    if (key(chord[last].pitch) - key(chord[0].pitch)).abs() > 14. {
        return None;
    }
    let (before, after) = notes.split_at_mut(end);
    let group = &mut before[first..];
    let reachable = |note: &Note, delay: f64| {
        after
            .iter()
            .take_while(|n| n.start <= after[0].start + CHORD_WINDOW)
            .all(|n| (key(n.pitch) - key(note.pitch)).abs() <= travel_limit(room - delay))
    };
    // When both outer notes land together, prefer to keep the bass on the beat.
    let (note, rest) = [(&chord[0], &chord[1..]), (&chord[last], &chord[..last])]
        .into_iter()
        .filter(|(note, rest)| {
            note.start >= group[1].start && fits(rest, side) && reachable(note, ROLL_GAP)
        })
        .max_by(|a, b| {
            let can_wait = |n: &Note| n.end >= t + ROLL_GAP;
            can_wait(a.0)
                .cmp(&can_wait(b.0))
                .then(a.0.start.total_cmp(&b.0.start))
                .then(a.0.pitch.cmp(&b.0.pitch))
        })?;
    let j = group.iter().position(|n| n.pitch == note.pitch)?;
    group[j..].rotate_left(1);
    let attack = group[last - 1].start;
    // Shorten the roll to catch a staccato note while it still sounds.
    let minimum = (grip_end(group[0].start, attack).next_up() - attack).min(ROLL_GAP);
    let mut gap = (room * 0.5).min((note.end - attack - FRAME).clamp(minimum, 0.081));
    if !reachable(note, gap) {
        gap = ROLL_GAP;
    } else if gap < ROLL_GAP {
        // A tight roll must leave the first grip intact and the outer note reachable.
        let latest = (note.end.next_down() - attack).clamp(gap, ROLL_GAP);
        gap = [gap, (gap + latest) * 0.5, latest]
            .into_iter()
            .find(|&delay| {
                grips(rest, side).any(|a| {
                    grips(std::slice::from_ref(note), side)
                        .any(|b| travel(&a, &b, attack + delay - group[0].start).is_some())
                })
            })
            .unwrap_or(ROLL_GAP);
    }
    group[last].start = attack + gap;
    group[last].end = group[last].end.max(group[last].start);
    Some(first)
}

// Roll from bass to treble. Only the animation receives staggered times.
pub(super) fn roll(notes: &mut [Note], side: f64) {
    let mut i = notes.len();
    let mut chord = Vec::new();
    let mut neighbor = Vec::new();
    let mut entries = Vec::new();
    // Work backwards so the next chord already has its actual first grip.
    while i > 0 {
        let end = i;
        let t = notes[end - 1].start;
        let room = notes.get(end).map_or(1., |n| n.start - t);
        if let Some(first) = roll_outlier(notes, end, side, room, &mut chord) {
            i = first;
            continue;
        }
        i -= notes[..end]
            .iter()
            .rev()
            .take_while(|n| n.start == t)
            .count();
        let (before, rest) = notes.split_at_mut(i);
        let (group, after) = rest.split_at_mut(end - i);
        if group.len() < 2
            || room < 2. * ROLL_GAP
            || (group.len() == 2 && (key(group[1].pitch) - key(group[0].pitch)).abs() <= 7.)
        {
            continue;
        }
        chord_at(group, side, &mut chord);
        let count = chord.len();
        let span = (key(chord[count - 1].pitch) - key(chord[0].pitch)).abs();
        if count > 15 || span > 21. {
            continue;
        }
        if fits(&chord, side) {
            continue;
        }
        // A short roll fits at most three grips. Prefer fewer grips, then
        // balance their sizes so one finger is not left to make a solo leap.
        let mut path = [(4, 0, 0); 16];
        path[0].0 = 0;
        for end in 1..=count {
            for start in end.saturating_sub(5)..end {
                let (steps, cost, _) = path[start];
                if steps < 3 && fits(&chord[start..end], side) {
                    path[end] = path[end].min((steps + 1, cost + (end - start).pow(2), start));
                }
            }
        }
        let steps = path[count].0;
        let mut gap = (room / steps as f64).min(0.081);
        if steps > 3 || gap < ROLL_GAP {
            continue;
        }
        // A sustained chord beyond two octaves needs a separate bass grip
        // and enough time to lift, travel and settle before either neighbor.
        if span > 14. {
            gap = span / 140.;
            if steps != 2
                || count < 3
                || room < 2. * gap
                || before.last().is_some_and(|n| t - n.start < gap)
                || group.iter().any(|n| n.end < t + 2. * gap)
            {
                continue;
            }
        }
        if steps == 2
            && room < 0.20
            && (room < 0.115
                || after
                    .iter()
                    .take_while(|n| n.start == after[0].start)
                    .any(|n| {
                        (key(n.pitch) - key(chord[0].pitch.max(chord[count - 1].pitch))).abs() > 7.
                    }))
        {
            // The same upper grip must be reachable from the bass and
            // leave enough time for the following attack.
            let (a, b) = chord.split_at(path[count].2);
            let (low, high) = if side > 0. { (a, b) } else { (b, a) };
            entries.clear();
            entries.extend(grips(low, side));
            if let Some(prev) = before.last().filter(|n| t - n.start < 0.20) {
                let first = before.partition_point(|n| n.start < prev.start);
                chord_at(&before[first..], side, &mut neighbor);
                if fits(&neighbor, side) {
                    entries.retain(|p| {
                        grips(&neighbor, side).any(|g| travel(&g, p, t - prev.start).is_some())
                    });
                }
            }
            chord_at(after, side, &mut neighbor);
            let reachable = |delay| {
                grips(high, side).any(|g| {
                    entries.iter().any(|p| travel(p, &g, delay).is_some())
                        && grips(&neighbor, side).any(|n| travel(&g, &n, room - delay).is_some())
                })
            };
            if entries.is_empty() || !fits(&neighbor, side) {
                // Keep the conservative wide-roll limit when a neighboring grip cannot fit.
                if span > 7. && room < 0.115 {
                    continue;
                }
            } else if !reachable(gap) {
                if !reachable(ROLL_GAP) {
                    continue;
                }
                gap = ROLL_GAP;
            }
        }
        let mut cut = [u8::MAX; 2];
        let mut end = count;
        for pitch in &mut cut[..steps - 1] {
            end = path[end].2;
            *pitch = chord[end - 1].pitch.max(chord[end].pitch);
        }
        group.sort_unstable_by_key(|n| n.pitch);
        for n in group {
            let delay = cut.iter().filter(|&&pitch| n.pitch >= pitch).count();
            n.start = t + gap * delay as f64;
            n.end = n.end.max(n.start);
        }
    }
}

fn chord_at(notes: &[Note], side: f64, chord: &mut Vec<Note>) -> usize {
    let count = notes
        .iter()
        .take_while(|n| n.start == notes[0].start)
        .count();
    sort_chord(&notes[..count], side, chord);
    count
}

fn sort_chord(notes: &[Note], side: f64, chord: &mut Vec<Note>) {
    chord.clear();
    chord.extend_from_slice(notes);
    chord.sort_unstable_by_key(|n| n.pitch);
    chord.dedup_by(|copy, strike| {
        if copy.pitch != strike.pitch {
            return false;
        }
        strike.end = strike.end.max(copy.end);
        strike.velocity = strike.velocity.max(copy.velocity);
        true
    });
    if side < 0. {
        chord.reverse();
    }
}

// A pianist can land a chord a few milliseconds apart. Choose its fingering
// together only if the attacks overlap and are separate from a run or trill.
fn grip_at(
    notes: &[Note],
    first: usize,
    side: f64,
    previous: &[Grip],
    elapsed: f64,
    chord: &mut Vec<Note>,
) -> usize {
    let start = notes[first].start;
    let tail = &notes[first..];
    let count = tail
        .iter()
        .take(6)
        .take_while(|n| n.start <= start + CHORD_WINDOW)
        .count();
    // An overlapping chord may finish just beyond the first window,
    // yet still land together at 24 fps. Keep distinct two-note leaps intact.
    let extended = if (2..5).contains(&count)
        && tail.get(count).is_some_and(|n| n.start <= start + FRAME)
        && tail[..=count].iter().all(|n| n.end >= start + 2. * FRAME)
    {
        count + 1
    } else {
        count
    };
    for count in (count..=extended).rev() {
        if count <= 5
            && staggered_chord(notes, first, first + count, side, chord)
            && (key(chord[0].pitch) - key(chord[count - 1].pitch)).abs() <= 7.
            && grips(chord, side).any(|g| {
                previous.is_empty() || previous.iter().any(|p| travel(p, &g, elapsed).is_some())
            })
        {
            return count;
        }
    }
    chord_at(tail, side, chord)
}

// Restore the individual onsets after choosing the wrist path. Each held
// finger now points back to its own strike, including those in this grip.
fn separate_attacks(groups: Vec<Event>) -> Vec<Event> {
    // Reuse the space reserved for every onset when expanding the grouped chords.
    let mut events = std::collections::VecDeque::from(groups);
    let mut written = 0;
    let mut origins = [0; 5];
    for _ in 0..events.len() {
        let group = events.pop_front().unwrap();
        let mut start = group.start;
        while start.is_finite() {
            let mut event = group.clone();
            event.start = start;
            start = f64::INFINITY;
            for (f, slot) in event.keys.iter_mut().enumerate() {
                match slot {
                    Some(n) if n.start == event.start => {
                        origins[f] = written;
                        continue;
                    }
                    Some(n) if n.start > event.start => start = start.min(n.start),
                    None if event.held[f] == 0 => continue,
                    _ => event.held[f] = (written - origins[f]) as u32,
                }
                *slot = None;
            }
            events.push_back(event);
            written += 1;
        }
    }
    events.into()
}

/// Plan one hand's sorted attacks. Only the animation may omit a key on
/// impossible chords or jumps. Each MIDI note keeps its original duration.
pub fn plan(notes: &[Note], side: f64, other: &[Note]) -> Vec<Event> {
    let count = notes.chunk_by(|a, b| a.start == b.start).count();
    let mut events: Vec<Event> = Vec::with_capacity(count);
    let mut links = Vec::with_capacity(count);
    let (mut beam, mut next) = (Vec::<Grip>::with_capacity(10), Vec::with_capacity(10));
    let mut options = Vec::with_capacity(10);
    let mut chord = Vec::with_capacity(5);
    let mut following = Vec::new();
    let mut landings = Vec::new();
    let mut cursor = 0;
    let mut staggered = false;
    while cursor < notes.len() {
        let start = notes[cursor].start;
        let first = cursor;
        let elapsed = events.last().map_or(0., |last| start - last.start);
        cursor += grip_at(notes, first, side, &beam, elapsed, &mut chord);
        staggered |= notes[cursor - 1].start != start;
        // Keep both palms outside the midpoint of simultaneous neighbouring notes.
        // A written crossover keeps its original direction.
        let inner = key(chord[0].pitch) * side;
        let first_other = other.partition_point(|n| n.start < start - 0.022);
        let edge = other[first_other..]
            .iter()
            .take_while(|n| n.start < start + 0.022)
            .map(|n| key(n.pitch) * side)
            .fold(f64::NEG_INFINITY, f64::max);
        let margin = if inner >= edge {
            0.5 * (inner + edge) + 2.93
        } else {
            f64::NEG_INFINITY
        };
        let hint = if cursor == first + 1 {
            finger_hint(notes, first, side)
        } else {
            None
        };

        // For an impossible chord, count both this grip and the next landing.
        // Break ties by preserving the next attack, then by ease of playing.
        let mut parents = [0u8; 32];
        let mut chosen = &chord[..];
        landings.clear();
        let mut coverage = (0, false);
        let mut best = f64::INFINITY;
        for count in (1..=chord.len().min(5)).rev() {
            if count == (chord.len() - 1).min(5)
                && notes.get(cursor).is_some_and(|n| n.start - start < 0.20)
            {
                chord_at(&notes[cursor..], side, &mut following);
                landings.extend(grips(&following, side));
            }
            let future = if landings.is_empty() {
                0
            } else {
                following.len()
            };
            for group in chord.windows(count) {
                if (key(group[0].pitch) - key(group[count - 1].pitch)).abs() > 7. {
                    continue;
                }
                let step = events.last().map_or(0., |last| {
                    (key(group[0].pitch) - key(last.keys[0].unwrap().pitch)) * side
                });
                let (score, group_links) = extend(
                    group,
                    side,
                    &beam,
                    (step, elapsed),
                    margin,
                    hint,
                    &mut options,
                );
                if options.is_empty() {
                    continue;
                }
                let reachable = landings.is_empty()
                    || landings.iter().any(|g| {
                        options
                            .iter()
                            .any(|p| travel(p, g, following[0].start - start).is_some())
                    });
                let contacts = (count + if reachable { future } else { 0 }, reachable);
                if contacts > coverage || (contacts == coverage && score < best) {
                    chosen = group;
                    best = score;
                    coverage = contacts;
                    std::mem::swap(&mut next, &mut options);
                    parents = group_links;
                }
            }
            if coverage.1 || count + future <= coverage.0 {
                break;
            }
        }
        if next.is_empty() {
            continue;
        }
        std::mem::swap(&mut beam, &mut next);
        next.clear();
        if beam.len() > 1 && cursor < notes.len() {
            prepare_pivots(chosen, &notes[cursor..], side, &mut beam);
        }
        // Keep the pitches in order until backtracking chooses the fingers.
        let mut keys = [None; 5];
        for (slot, n) in keys.iter_mut().zip(chosen) {
            *slot = Some(*n);
        }
        events.push(Event {
            start,
            end: start,
            center: 0.,
            keys,
            held: [0; 5],
            position: [0; 5],
            touch: Default::default(),
        });
        links.push(parents);
    }
    let Some(last) = beam.iter().min_by(|a, b| a.cost.total_cmp(&b.cost)) else {
        return events;
    };
    let mut mask = last.mask;
    let mut following: Option<&Event> = None;
    for (event, parents) in events.iter_mut().zip(links).rev() {
        chord.clear();
        chord.extend(event.keys.iter().flatten().copied());
        let shape = grip(&chord, mask, side).unwrap();
        event.center = shape.center;
        if let Some(after) = following {
            let gap = after.start - event.start;
            event.center = smooth(shape.center, after.center, gap).clamp(shape.low, shape.high);
        }
        event.keys = [None; 5];
        for (mut n, f) in chord.iter().copied().zip(fingers(mask)) {
            // Show at least one contact frame for a staccato note at 30 fps when time permits.
            n.end = n.end.max(n.start + 0.034);
            event.end = event.end.max(n.end);
            event.keys[f] = Some(n);
            event.position[f] = n.pitch;
        }
        mask = parents[mask as usize];
        following = Some(event);
    }

    // Smooth in both directions, keeping the current grip reachable. This
    // avoids the wrist seesawing between every pair of notes in a tremolo.
    for i in 1..events.len() {
        let (before, after) = events.split_at_mut(i);
        let previous = &before[i - 1];
        let event = &mut after[0];
        let gap = event.start - previous.start;
        event.center = smooth(event.center, previous.center, gap);
        for (f, &back) in previous.held.iter().enumerate() {
            let origin = i - 1 - back as usize;
            if let Some(n) = before[origin].keys[f] {
                if n.end > event.start && can_hold(event.position, side, f, n.pitch) {
                    event.held[f] = back + 1;
                    event.position[f] = n.pitch;
                }
            }
            let pitch = event.position[f];
            if pitch != 0 {
                let home = key(pitch) - side * REACH[f];
                let (low, high) = bounds(home, f, side);
                event.center = event.center.clamp(low, high);
            }
        }
    }
    // Keep one reachable wrist position across a run, including connected
    // notes at moderate tempos. A gap in the phrase frees the hand.
    let mut first = 0;
    while first < events.len() {
        let mut end = first + 1;
        let mut position = events[first].position;
        let mut limits = (f64::NEG_INFINITY, f64::INFINITY);
        while end < events.len() {
            let previous = &events[end - 1];
            let gap = events[end].start - previous.start;
            if gap > 0.26 && (gap > 0.45 || events[end].start - previous.end > 0.06) {
                break;
            }
            // Fixing the first two notes of a rapid broken chord in place
            // leaves the entire leap to the last finger.
            if gap < 0.19
                && ((events[end].center - previous.center).abs() > 0.65
                    || events[end].held != [0; 5]
                        && events.get(end + 1).is_some_and(|next| {
                            next.start - events[end].start < 0.19
                                && next.keys.iter().flatten().any(|n| {
                                    previous
                                        .keys
                                        .iter()
                                        .flatten()
                                        .any(|p| (key(p.pitch) - key(n.pitch)).abs() > 7.)
                                })
                        }))
                && previous.keys.iter().flatten().all(|a| {
                    events[end]
                        .keys
                        .iter()
                        .flatten()
                        .all(|b| a.pitch.abs_diff(b.pitch) > 2)
                })
            {
                break;
            }
            let next = events[end].position;
            if position
                .iter()
                .zip(next)
                .any(|(&a, b)| a != 0 && b != 0 && a != b)
            {
                break;
            }
            let proposed = std::array::from_fn(|f| position[f].max(next[f]));
            let (mut lo, mut hi, mut last) = (f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
            let mut prev = 0;
            for (f, &pitch) in proposed.iter().enumerate() {
                if pitch == 0 {
                    continue;
                }
                let x = key(pitch) * side;
                // A passing thumb can tuck underneath, but these fingers
                // cannot hover side by side in a single fixed position.
                if x - last < (f - prev) as f64 * 0.5 {
                    lo = f64::INFINITY;
                    break;
                }
                prev = f;
                last = x;
                let (l, r) = bounds(x - REACH[f], f, 1.);
                lo = lo.max(l);
                hi = hi.min(r);
            }
            if lo > hi {
                break;
            }
            limits = if side > 0. { (lo, hi) } else { (-hi, -lo) };
            position = proposed;
            end += 1;
        }
        if end > first + 1 {
            let center =
                events[first..end].iter().map(|e| e.center).sum::<f64>() / (end - first) as f64;
            for e in &mut events[first..end] {
                e.position = position;
                e.center = center.clamp(limits.0, limits.1);
            }
        }
        first = end;
    }
    if staggered {
        events = separate_attacks(events);
    }
    crate::pose::phrase(&mut events, side);
    // Schedule contact after the final wrist path is known. A soft entrance
    // gets a longer approach. A free finger can connect notes in place.
    for i in 1..events.len() {
        let (before, after) = events.split_at_mut(i);
        let event = &before[i - 1];
        let next = &after[0];
        let gap = next.start - event.start;
        let connected = event.position == next.position
            && event
                .keys
                .iter()
                .zip(&next.keys)
                .all(|(a, b)| a.is_none() || b.is_none());
        let lead = if connected {
            // Give the fingers room to trade places in fast legato passages.
            0.030 + 0.035 * ((0.215 - gap) / 0.10).clamp(0., 1.)
        } else {
            let velocity = next
                .keys
                .iter()
                .flatten()
                .map(|n| n.velocity)
                .fold(0., f64::max);
            let soft = (1. - 1.7 * velocity).max(0.) * ((gap - 0.2) * 2.).clamp(0., 1.);
            (0.16 + 0.026 * (event.center - next.center).abs() + 0.08 * soft).min(0.55)
        };
        // At low frame rates neighbouring attacks can fall in one frame.
        // Leave room to lift a repeated key even if its finger struck two attacks ago.
        let contact = if connected
            && gap < FRAME
            && event
                .held
                .iter()
                .zip(&next.keys)
                .all(|(&back, n)| back == 0 || n.is_none())
        {
            FRAME.min(gap + 1. / 60.)
        } else {
            (gap * 0.74).min(1. / 60.)
        };
        let release = (next.start - lead.min(gap * 0.82)).max(event.start + contact);
        // Only the animation releases early. MIDI, pedal and key lighting
        // keep the unmodified source durations.
        let held = event.held;
        let polyphonic = held != [0; 5] || event.keys.iter().flatten().nth(1).is_some();
        for (f, back) in held.into_iter().enumerate() {
            if next.held[f] != 0 {
                continue;
            }
            let Some(n) = &mut before[i - 1 - back as usize].keys[f] else {
                continue;
            };
            if polyphonic && n.end > release && n.end <= next.start {
                // A sustained voice can finish independently of the moving fingers.
                // A later attack in a staggered grip may already need this finger.
                let incoming = next.keys.map(|key| key.map_or(0, |note| note.pitch));
                let free = next.position[f] == 0 || next.position[f] == n.pitch;
                if (back != 0 && n.end <= next.start - 0.09)
                    || (free && can_hold(incoming, side, f, n.pitch))
                {
                    continue;
                }
            }
            n.end = n.end.min(release.max(n.start));
        }
    }
    for i in 0..events.len() {
        events[i].end = contact_end(&events, i);
    }
    events
}

pub(super) fn contacts(events: &[Event], i: usize) -> impl Iterator<Item = Note> + '_ {
    events[i]
        .held
        .iter()
        .enumerate()
        .filter_map(move |(f, &back)| events[i - back as usize].keys[f])
}

pub(super) fn contact_end(events: &[Event], i: usize) -> f64 {
    contacts(events, i)
        .map(|n| n.end)
        .fold(events[i].start, f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attacks(pitches: &[u8], spacing: f64) -> Vec<Note> {
        pitches
            .iter()
            .enumerate()
            .map(|(i, &pitch)| Note {
                start: i as f64 * spacing,
                end: 6.,
                pitch,
                velocity: 0.8,
            })
            .collect()
    }

    fn chord(pitches: &[u8], start: f64, end: f64) -> Vec<Note> {
        pitches
            .iter()
            .map(|&pitch| Note {
                pitch,
                start,
                end,
                velocity: 0.8,
            })
            .collect()
    }

    fn assert_pressed(events: &[Event], side: f64, t: f64, pitches: &[u8]) {
        let hand = crate::pose::sample(events, &[], side, t, (5., 26., 0.09), false);
        let (s, c) = hand.turn.sin_cos();
        for &pitch in pitches {
            let tip = hand
                .tips
                .iter()
                .find(|p| p.pitch == pitch && p.weight == 1.)
                .unwrap_or_else(|| panic!("side {side} missing {pitch} at {t}"));
            let x = hand.x + side * crate::pose::size(0.09) * (c * tip.x - s * tip.y);
            let depth = (hand.y + crate::pose::size(0.09) * (s * tip.x + c * tip.y)) / 5.;
            let k = key(pitch);
            let room = if k.fract() == 0. || depth < 0.68 {
                0.18
            } else {
                0.28
            };
            assert!(
                (x - k - (k - 26.) * 0.09 * depth).abs() <= room,
                "side {side} pitch {pitch} at {t}"
            );
        }
    }

    fn digits(events: &[Event]) -> Vec<usize> {
        events
            .iter()
            .map(|e| 1 + e.keys.iter().position(Option::is_some).unwrap())
            .collect()
    }

    #[test]
    fn plan_ahead_for_scales_and_broken_chords() {
        let scale = attacks(&[60, 62, 64, 65, 67, 69, 71, 72], 0.16);
        assert_eq!(digits(&plan(&scale, 1., &[])), [1, 2, 3, 1, 2, 3, 4, 5]);
        assert_eq!(digits(&plan(&scale, -1., &[])), [5, 4, 3, 2, 1, 3, 2, 1]);
        let arpeggio = attacks(&[60, 64, 67, 72, 76, 79, 84], 0.1);
        assert_eq!(digits(&plan(&arpeggio, 1., &[])), [1, 2, 3, 1, 2, 3, 5]);
    }

    #[test]
    fn neighbouring_parts_leave_space_for_both_palms() {
        let lower = attacks(&[75, 74, 73, 72], 0.15);
        let upper = attacks(&[77, 76, 75, 74], 0.15);
        let left = plan(&lower, -1., &upper);
        let right = plan(&upper, 1., &lower);
        assert_eq!((left.len(), right.len()), (4, 4));
        for (l, r) in left.iter().zip(&right) {
            assert!(r.center - l.center > 4.5, "{} {}", l.center, r.center);
        }
    }

    #[test]
    fn repeating_patterns_keep_their_fingering_through_the_last_note() {
        for side in [-1., 1.] {
            for gap in [0.06, 0.1, 0.12] {
                let pattern = attacks(&[60, 64, 67].repeat(4), gap);
                let fingers = digits(&plan(&pattern, side, &[]));
                assert_eq!(fingers.len(), pattern.len());
                assert!(fingers.windows(4).all(|w| w[0] == w[3]), "{fingers:?}");
                let repeats = digits(&plan(&attacks(&[65; 12], gap), side, &[]));
                assert!(repeats.windows(2).all(|w| w[0] != w[1]), "{repeats:?}");
            }
        }
    }

    #[test]
    fn wide_broken_chord_moves_through_the_middle_note() {
        for (side, pitches) in [(-1., [51, 61, 67]), (1., [73, 63, 57])] {
            let events = plan(&attacks(&pitches, 0.04), side, &[]);
            assert_eq!(digits(&events), [5, 2, 1]);
            assert!(events.windows(2).all(|w| w[0].position != w[1].position));
        }
    }

    #[test]
    fn close_grace_notes_stay_under_one_hand() {
        let events = plan(&attacks(&[79, 80, 82], 0.028), 1., &[]);
        assert_eq!(events[0].position, events[1].position);
    }

    #[test]
    fn staggered_chords_land_in_one_grip_at_the_recorded_times() {
        let mut notes = chord(&[60], 0., 0.045);
        notes.extend(chord(&[57], 0.009, 0.056));
        notes.extend(chord(&[64], 0.0095, 0.062));
        notes.extend(chord(&[53], 0.010, 0.058));
        notes.extend(chord(&[50], 0.134, 0.69));
        for side in [-1., 1.] {
            let events = plan(&notes, side, &[]);
            assert_eq!(events.len(), notes.len());
            for (i, n) in notes[..4].iter().enumerate() {
                assert_eq!(events[i].start, n.start);
                assert_eq!(events[i].position, events[0].position);
                assert_eq!(events[i].center, events[0].center);
                assert_pressed(&events, side, n.start, &[n.pitch]);
            }
            assert_pressed(&events, side, 0.022, &[53, 57, 60, 64]);
        }
    }

    #[test]
    fn a_wide_staggered_chord_rolls_only_the_distant_tone() {
        for side in [-1., 1.] {
            let mut notes = chord(&[74, 81], 0., 0.037);
            notes.extend(chord(&[77], 0.001, 0.036));
            notes.extend(chord(&[72], 0.002, 0.034));
            notes.extend(chord(&[86], 0.009, 0.0365));
            notes.extend(chord(&[60, 62, 65, 69], 0.267, 0.4));
            roll(&mut notes, side);
            assert_eq!(
                notes[..4].iter().map(|n| n.start).collect::<Vec<_>>(),
                [0., 0., 0.001, 0.002]
            );
            assert!((0.035..0.0365).contains(&notes[4].start));
            let events = plan(&notes, side, &[]);
            assert_pressed(&events, side, 0.01, &[72, 74, 77, 81]);
            assert_pressed(&events, side, notes[4].start, &[86]);
            assert_pressed(&events, side, 0.267, &[60, 62, 65, 69]);

            let mut notes = chord(&[48, 63], 0., 0.42);
            notes.extend(chord(&[55], 0.001, 0.21));
            notes.extend(chord(&[51], 0.029, 0.24));
            roll(&mut notes, side);
            let events = plan(&notes, side, &[]);
            assert_pressed(&events, side, 0.035, &[48, 51, 55]);
            assert_pressed(&events, side, notes[3].start, &[63]);

            let mut notes = attacks(&[37, 52, 40], 0.0005);
            roll(&mut notes, side);
            assert_eq!((notes[1].pitch, notes[1].start), (40, 0.001));
            assert_eq!(notes[2].pitch, 52);
            let events = plan(&notes, side, &[]);
            assert_pressed(&events, side, 0.01, &[37, 40]);
            assert_pressed(&events, side, notes[2].start, &[52]);
        }
    }

    #[test]
    fn a_short_roll_reaches_the_outer_note_before_it_releases() {
        let mut notes = chord(&[55], 0., 0.049);
        notes.extend(chord(&[59], 0.0026, 0.049));
        notes.extend(chord(&[77], 0.0036, 0.0485));
        notes.extend(chord(&[65], 0.0062, 0.047));
        roll(&mut notes, 1.);
        let events = plan(&notes, 1., &[]);
        assert_eq!(events.len(), 4);
        assert_pressed(&events, 1., 0.01, &[55, 59, 65]);
        assert!(events[3].start < 0.0485);
        assert_pressed(&events, 1., events[3].start, &[77]);
    }

    #[test]
    fn a_rolled_chromatic_neighbor_keeps_the_initial_octave_together() {
        let mut notes = chord(&[41], 0., 0.040);
        notes.extend(chord(&[28], 0.017, 0.060));
        notes.extend(chord(&[29], 0.0177, 0.063));
        roll(&mut notes, -1.);
        let events = plan(&notes, -1., &[]);
        assert_eq!(events[0].position, events[1].position);
        assert_pressed(&events, -1., 0.02, &[29, 41]);
        assert!(events[2].start < 0.060);
        assert_pressed(&events, -1., events[2].start, &[28]);
    }

    #[test]
    fn a_staggered_roll_leaves_room_for_the_return_leap() {
        for side in [-1., 1.] {
            let mut notes = chord(&[57], 0., 0.044);
            notes.extend(chord(&[53, 60], 0.003, 0.045));
            notes.extend(chord(&[72], 0.02, 0.118));
            notes.extend(chord(&[21, 25, 28, 33], 0.12, 0.4));
            roll(&mut notes, side);
            assert_eq!(notes[3].start, 0.02);
            let events = plan(&notes, side, &[]);
            assert_pressed(&events, side, 0.12, &[21, 25, 28, 33]);
        }
    }

    #[test]
    fn a_staggered_chord_keeps_the_bass_and_its_own_releases() {
        let mut notes = chord(&[60], 0., 1.6);
        for start in [0.2, 0.7] {
            notes.extend(chord(&[67], start, start + 0.22));
            notes.extend(chord(&[64, 72], start + 0.004, start + 0.14));
        }
        for side in [-1., 1.] {
            let events = plan(&notes, side, &[]);
            assert_eq!(events.len(), 5);
            for start in [0.2, 0.7] {
                assert_pressed(&events, side, start + 0.013, &[60, 64, 67, 72]);
                assert_pressed(&events, side, start + 0.21, &[60, 67]);
            }
            assert_pressed(&events, side, 1.5, &[60]);
        }
    }

    #[test]
    fn a_fast_trill_releases_each_held_key_before_its_next_attack() {
        for side in [-1., 1.] {
            let notes = attacks(&[60, 61, 60, 61, 60, 61], 0.024);
            let events = plan(&notes, side, &[]);
            assert_eq!(events.len(), notes.len());
            for w in events.windows(3) {
                let f = w[0].keys.iter().position(Option::is_some).unwrap();
                let release = w[0].keys[f].unwrap().end;
                assert!(release < w[2].start);
                let up = crate::pose::sample(
                    &events,
                    &[],
                    side,
                    (release + w[2].start) * 0.5,
                    (5., 26., 0.),
                    false,
                );
                assert!(up.tips[f].weight < 0.05, "{:?}", up.tips[f]);
            }
        }
    }

    #[test]
    fn close_attacks_are_distinct_but_simultaneous_copies_share_one_strike() {
        let mut input = attacks(&[60, 60, 62], 0.017);
        for n in &mut input {
            n.end = n.start + 0.008;
        }
        input.push(Note {
            velocity: 0.2,
            end: 1.,
            ..input[2]
        });
        for side in [-1., 1.] {
            let events = plan(&input, side, &[]);
            let strikes: Vec<_> = events
                .iter()
                .flat_map(|e| e.keys.iter().flatten())
                .collect();
            assert_eq!(strikes.len(), 3);
            assert_eq!(strikes[0].start, 0.);
            assert!(strikes[0].end < strikes[1].start);
            let rebound = (strikes[0].end + strikes[1].start) * 0.5;
            let up = crate::pose::sample(&events, &[], side, rebound, (5., 26., 0.), false);
            for e in &events[..2] {
                let f = e.keys.iter().position(Option::is_some).unwrap();
                assert!(
                    up.tips[f].weight < 0.05 && up.tips[f].hover > 0.01,
                    "{:?}",
                    up.tips[f]
                );
            }
            assert_eq!(strikes[2].end, 1.);
            assert_eq!(strikes[2].velocity, 0.8);
            for note in &input[..3] {
                let hand =
                    crate::pose::sample(&events, &[], side, note.start, (5., 26., 0.), false);
                assert!(hand
                    .tips
                    .iter()
                    .any(|tip| tip.weight == 1. && tip.pitch == note.pitch));
            }
        }
    }

    #[test]
    fn black_key_scale_pivots_on_white_keys_in_both_directions() {
        let mut scale = [61, 63, 65, 66, 68, 70, 72, 73];
        assert_eq!(
            digits(&plan(&attacks(&scale, 0.1), 1., &[])),
            [2, 3, 1, 2, 3, 4, 1, 2]
        );
        scale.reverse();
        assert_eq!(
            digits(&plan(&attacks(&scale, 0.1), 1., &[])),
            [2, 1, 4, 3, 2, 1, 3, 2]
        );
    }

    #[test]
    fn chromatic_runs_and_trills_prepare_their_first_note() {
        let chromatic = attacks(&(60..=72).collect::<Vec<_>>(), 0.12);
        assert_eq!(
            digits(&plan(&chromatic, 1., &[])),
            [2, 3, 1, 3, 1, 2, 3, 1, 3, 1, 3, 1, 2]
        );
        assert_eq!(
            digits(&plan(&chromatic, -1., &[])),
            [1, 3, 1, 3, 2, 1, 3, 1, 3, 1, 3, 2, 1]
        );
        for side in [-1., 1.] {
            let trill = plan(&attacks(&[60, 61, 60, 61, 60, 61], 0.09), side, &[]);
            assert_eq!(
                digits(&trill),
                if side > 0. {
                    [2, 3, 2, 3, 2, 3]
                } else {
                    [3, 2, 3, 2, 3, 2]
                }
            );
            assert!(trill
                .iter()
                .all(|e| e.position == trill[0].position && e.center == trill[0].center));
            assert!((trill[0].center - key(60)).abs() < 2.);
        }
    }

    #[test]
    fn shifting_a_trill_keeps_the_pair_instead_of_passing_the_thumb() {
        let mut pitches = [60, 61, 60, 61, 62, 63, 62, 63, 64, 65, 64, 65];
        for _ in 0..2 {
            let notes = attacks(&pitches, 0.068);
            for side in [-1., 1.] {
                let played = digits(&plan(&notes, side, &[]));
                assert_eq!(played.len(), pitches.len());
                assert!(
                    played.windows(2).all(|f| f == [2, 3] || f == [3, 2]),
                    "{played:?}"
                );
            }
            pitches.reverse();
        }
    }

    #[test]
    fn spread_a_wide_chord_across_the_hand() {
        let octave = plan(&attacks(&[46, 51, 58], 0.), -1., &[]);
        assert_eq!(octave[0].position, [58, 0, 51, 0, 46]);
        // The jump back to the low note shouldn't force a sixth onto fingers 3 and 5.
        let mut leap = attacks(&[63, 75, 83, 63], 0.12);
        leap[2].start = 0.12;
        leap[3].start = 0.24;
        let phrase = plan(&leap, 1., &[]);
        assert_eq!(phrase[1].position, [0, 75, 0, 0, 83]);
    }

    #[test]
    fn octave_voicings_keep_their_inner_notes() {
        for (side, pitches) in [(-1., [40, 44, 48, 50, 52]), (1., [72, 74, 76, 80, 84])] {
            let events = plan(&attacks(&pitches, 0.), side, &[]);
            assert_eq!(events[0].keys.iter().flatten().count(), 5);
        }
        for side in [-1., 1.] {
            for root in 48..60 {
                for intervals in [[0, 3, 7, 10, 12], [0, 4, 7, 9, 12], [0, 3, 5, 7, 12]] {
                    let chord = intervals.map(|n| root + n);
                    let events = plan(&attacks(&chord, 0.), side, &[]);
                    assert_eq!(
                        events[0].keys.iter().flatten().count(),
                        5,
                        "{side} {chord:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn prepare_leaps_early_and_play_connected_notes_from_one_position() {
        let mut input = attacks(&[48, 72], 0.9);
        let loud = plan(&input, 1., &[]);
        input[1].velocity = 0.15;
        let soft = plan(&input, 1., &[]);
        let duration = soft[1].start - soft[0].end;
        assert!((0.38..=0.55).contains(&duration));
        assert!(loud[0].end - soft[0].end > 0.04);
        let mut connected = attacks(&[60, 62, 64, 65, 67], 0.375);
        for n in &mut connected {
            n.end = n.start + 0.375;
        }
        let phrase = plan(&connected, 1., &[]);
        for pair in phrase.windows(2) {
            assert_eq!(pair[0].position, pair[1].position);
            assert_eq!(pair[0].center, pair[1].center);
            assert!((pair[1].start - pair[0].end - 0.03).abs() < 1e-8);
        }
    }

    #[test]
    fn moving_inner_voices_leave_held_outer_fingers_on_their_keys() {
        let mut input = attacks(&[60, 72], 0.);
        input[0].end = 2.65;
        input[1].end = 1.65;
        for (i, pitch) in [64, 65, 67, 64, 67, 65, 64, 67, 65, 64, 62]
            .into_iter()
            .enumerate()
        {
            let start = i as f64 * 0.2;
            input.push(Note {
                pitch,
                start,
                end: start + 0.13,
                velocity: 0.64,
            });
        }
        for side in [-1., 1.] {
            let events = plan(&input, side, &[]);
            assert_eq!(
                events
                    .iter()
                    .map(|e| e.keys.iter().flatten().count())
                    .sum::<usize>(),
                input.len()
            );
            for n in &input[..2] {
                let f = events[0]
                    .keys
                    .iter()
                    .position(|k| k.is_some_and(|k| k.pitch == n.pitch))
                    .unwrap();
                assert_eq!(events[0].keys[f].unwrap().end, n.end);
                for k in (0..=(n.end * 60.) as usize).rev() {
                    let t = k as f64 / 60.;
                    let h = crate::pose::sample(&events, &[], side, t, (5., 22., 0.11), false);
                    let tip = h.tips[f];
                    assert_eq!((tip.pitch, tip.weight), (n.pitch, 1.), "side {side} t {t}");
                    let (s, c) = h.turn.sin_cos();
                    let x = h.x + side * crate::pose::size(0.11) * (c * tip.x - s * tip.y);
                    let y = h.y + crate::pose::size(0.11) * (s * tip.x + c * tip.y);
                    let goal = key(n.pitch) + (key(n.pitch) - 22.) * 0.11 * y / 5.;
                    assert!((x - goal).abs() < 0.22, "{side} {t} {tip:?} {x} {goal}");
                }
            }
        }
    }

    #[test]
    fn the_thumb_prepares_for_the_second_note_of_a_staggered_octave() {
        let mut input = chord(&[57, 67], 0., 0.155);
        input.extend(chord(&[61], 0.16, 0.30));
        input.extend(chord(&[73], 0.184, 0.25));
        let events = plan(&input, -1., &[]);
        assert_pressed(&events, -1., 0., &[57, 67]);
        assert_pressed(&events, -1., 0.184, &[61, 73]);
        let thumb = events[0].keys[0].unwrap();
        assert_eq!(thumb.pitch, 67);
        assert!(thumb.end <= input[2].start - FRAME);
    }

    #[test]
    fn moving_fingers_leave_a_held_bass_down_through_its_own_release() {
        let landing = &[50, 53, 55, 60][..];
        for (end, pitches) in [
            (0.58, &[52][..]),
            (0.58, landing),
            (0.75, landing),
            (1.2, landing),
        ] {
            let mut notes = chord(&[48], 0., end);
            for mut n in attacks(&[55, 53, 55], 0.2) {
                n.end = n.start + 0.13;
                notes.push(n);
            }
            notes.extend(chord(pitches, 0.6, 1.2));
            for side in [-1., 1.] {
                let events = plan(&notes, side, &[]);
                assert_pressed(&events, side, 0.6, pitches);
                assert_pressed(&events, side, end, &[48]);
                let up = crate::pose::sample(&events, &[], side, end + 0.1, (5., 26., 0.), false);
                assert!(up.tips.iter().all(|p| p.pitch != 48 || p.weight == 0.));
            }
        }
    }

    #[test]
    fn repeating_the_bass_leaves_the_other_chord_tone_planted() {
        let mut notes = attacks(&[60, 64, 60, 64], 0.);
        for (i, n) in notes.iter_mut().enumerate() {
            let bar = (i / 2) as f64 * 2.;
            n.start = bar + (i % 2) as f64 * 0.25;
            n.end = bar + 2.;
        }
        for side in [-1., 1.] {
            let events = plan(&notes, side, &[]);
            let lift = events[0].end;
            assert!(lift < 2.);
            assert_eq!(events[1].end, 2.);
            let up =
                crate::pose::sample(&events, &[], side, (lift + 2.) / 2., (5., 26., 0.), false);
            assert!(up.tips.iter().all(|p| p.pitch != 60 || p.weight < 0.05));
            assert!(up.tips.iter().any(|p| p.pitch == 64 && p.weight == 1.));
        }
    }

    #[test]
    fn a_broken_chord_can_pass_a_held_note_on_both_sides() {
        let mut notes = attacks(&[48, 52, 55, 60], 0.2);
        for n in &mut notes {
            n.end = n.start + 0.14;
        }
        notes.insert(
            0,
            Note {
                pitch: 57,
                end: 1.1,
                ..notes[0]
            },
        );
        for side in [-1., 1.] {
            let events = plan(&notes, side, &[]);
            for n in &notes[1..] {
                assert_pressed(&events, side, n.start, &[57, n.pitch]);
            }
        }
    }

    #[test]
    fn a_late_inner_turn_does_not_borrow_a_busy_thumb() {
        for (side, bass, line) in [
            (-1., 47, [56, 55, 52, 49, 54, 49, 53, 56, 54, 53]),
            (-1., 60, [62, 65, 63, 62, 63, 62, 67, 64, 67, 66]),
            (1., 77, [80, 85, 81, 80, 83, 86, 84, 82, 80, 81]),
        ] {
            let mut notes = attacks(&[bass, bass + 12], 0.);
            notes[0].end = 2.25;
            notes[1].end = 1.95;
            for mut n in attacks(&line, 0.2) {
                n.end = n.start + 0.14;
                notes.push(n);
            }
            let events = plan(&notes, side, &[]);
            let h = crate::pose::sample(&events, &[], side, 1.80, (5., 26., 0.), false);
            for pitch in [bass, bass + 12, line[9]] {
                assert!(h
                    .tips
                    .iter()
                    .any(|tip| tip.pitch == pitch && tip.weight == 1.));
            }
        }
    }

    #[test]
    fn changing_chords_keep_their_pivot() {
        let mut notes = Vec::new();
        for (i, chord) in [[60, 64, 67], [60, 65, 69], [60, 64, 67]]
            .iter()
            .enumerate()
        {
            let mut group = attacks(chord, 0.);
            for n in &mut group {
                n.start = i as f64 * 0.18;
            }
            notes.extend(group);
        }
        for side in [-1., 1.] {
            let events = plan(&notes, side, &[]);
            let pivot = |e: &Event| e.keys.iter().position(|n| n.is_some_and(|n| n.pitch == 60));
            assert!(events.iter().all(|e| pivot(e) == pivot(&events[0])));
            assert_eq!(events[0].position, events[2].position);
        }
    }

    #[test]
    fn long_chords_lift_before_next_attack_without_shortening_playback() {
        let mut input = attacks(&[48, 52, 55, 60], 0.);
        input.push(Note {
            start: 0.35,
            pitch: 76,
            ..input[0]
        });
        let events = plan(&input, 1., &[]);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].keys.iter().flatten().count(), 4);
        assert!(events[0].end < 0.30);
        for n in events[0].keys.iter().flatten() {
            assert!(n.start < n.end && n.end <= events[0].end);
        }
        assert_eq!(events[1].keys.iter().flatten().next().unwrap().pitch, 76);
        assert_eq!(events[1].end, 6.);
        assert!(input.iter().all(|n| n.end == 6.));
    }

    #[test]
    fn repeated_keys_rearticulate_and_octaves_keep_a_steady_wrist() {
        let repeated = plan(&attacks(&[61; 6], 0.09), 1., &[]);
        assert!(digits(&repeated).iter().all(|f| (2..=4).contains(f)));
        assert!(digits(&repeated).windows(2).all(|d| d[0] != d[1]));
        assert!(repeated.windows(2).all(|p| p[0].end < p[1].start));
        let octave = plan(&attacks(&[60, 72, 60, 72, 60, 72], 0.1), 1., &[]);
        assert_eq!(digits(&octave), [1, 5, 1, 5, 1, 5]);
        assert!(octave
            .windows(2)
            .all(|p| (p[0].center - p[1].center).abs() < 0.8));
    }

    #[test]
    fn six_keys_roll_into_reachable_grips_before_the_following_attack() {
        for side in [-1., 1.] {
            for pitches in [[60, 62, 64, 65, 67, 69], [48, 50, 54, 59, 62, 65]] {
                let mut notes = attacks(&pitches, 0.);
                notes.push(Note {
                    start: 0.16,
                    pitch: 62,
                    ..notes[0]
                });
                roll(&mut notes, side);
                let events = plan(&notes, side, &[]);
                assert_eq!(events.len(), 3);
                assert_eq!(events[0].start, 0.);
                assert!((0.04..0.10).contains(&events[1].start));
                assert_eq!(events[2].start, 0.16);
                let mut pitches_played = Vec::new();
                for e in &events[..2] {
                    let h = crate::pose::sample(&events, &[], side, e.start, (5., 26., 0.), false);
                    for (f, n) in e.keys.iter().enumerate() {
                        if let Some(n) = n {
                            let tip = h.tips[f];
                            assert_eq!((tip.weight, tip.pitch), (1., n.pitch));
                            let (s, c) = h.turn.sin_cos();
                            let x = h.x + side * crate::pose::size(0.) * (c * tip.x - s * tip.y);
                            assert!((x - key(n.pitch)).abs() < 0.3, "{side} {n:?} {x}");
                            pitches_played.push(n.pitch);
                        }
                    }
                }
                pitches_played.sort_unstable();
                assert_eq!(pitches_played, pitches);
            }
        }
    }

    #[test]
    fn consecutive_fast_rolls_leave_room_to_repeat_the_upper_chord() {
        for side in [-1., 1.] {
            let pitches = &[48, 52, 55, 60, 64, 67];
            let mut notes = chord(pitches, 0., 0.09);
            notes.extend(chord(pitches, 0.1, 0.19));
            notes.extend(chord(&[55, 60, 64, 67], 0.2, 0.28));
            roll(&mut notes, side);
            let events = plan(&notes, side, &[]);
            assert_eq!(
                events.iter().flat_map(|e| e.keys.iter().flatten()).count(),
                16
            );
            assert_eq!(
                [events[0].start, events[2].start, events[4].start],
                [0., 0.1, 0.2]
            );
            for note in &notes {
                assert_pressed(&events, side, note.start, &[note.pitch]);
            }
            let rebound = (events[3].end + 0.2) / 2.;
            let up = crate::pose::sample(&events, &[], side, rebound, (5., 26., 0.), false);
            assert!(up.tips.iter().all(|p| p.pitch < 60 || p.weight < 0.05));
        }
    }

    #[test]
    fn a_shorter_roll_can_leave_time_for_the_whole_return_chord() {
        for side in [-1., 1.] {
            let mut notes = chord(&[60, 64, 67, 72, 76, 84], 0., 0.11);
            notes.extend(chord(&[48, 52, 55, 60], 0.115, 0.25));
            roll(&mut notes, side);
            let events = plan(&notes, side, &[]);
            assert_eq!(
                events.iter().flat_map(|e| e.keys.iter().flatten()).count(),
                10
            );
            assert_eq!(events[2].start, 0.115);
            for note in &notes {
                assert_pressed(&events, side, note.start, &[note.pitch]);
            }
        }
    }

    #[test]
    fn an_impossible_roll_preserves_both_neighboring_chords() {
        let mut notes = chord(&[40, 44, 47], 0., 0.032);
        notes.extend(chord(&[60, 76], 0.04, 0.121));
        notes.extend(chord(&[90, 94, 97, 102], 0.13, 0.38));
        roll(&mut notes, 1.);
        let events = plan(&notes, 1., &[]);
        assert_pressed(&events, 1., 0., &[40, 44, 47]);
        assert_pressed(&events, 1., 0.13, &[90, 94, 97, 102]);
        for side in [-1., 1.] {
            let mut notes = chord(&[48, 52, 55, 60, 64, 67], 0., 0.09);
            notes.extend(chord(&[88, 92, 95], 0.095, 0.18));
            roll(&mut notes, side);
            let events = plan(&notes, side, &[]);
            assert_pressed(&events, side, 0.095, &[88, 92, 95]);
        }
    }

    #[test]
    fn a_compact_roll_can_use_a_third_grip_without_splitting_unisons() {
        for side in [-1., 1.] {
            let mut notes = attacks(&(60..=70).collect::<Vec<_>>(), 0.);
            notes.push(notes[5]);
            notes.push(Note {
                start: 0.21,
                pitch: 72,
                ..notes[0]
            });
            roll(&mut notes, side);
            let events = plan(&notes, side, &[]);
            assert_eq!(events.len(), 4);
            assert_eq!(events[3].start, 0.21);
            let played: Vec<_> = events
                .iter()
                .flat_map(|e| e.keys.iter().flatten().map(|n| n.pitch))
                .collect();
            assert_eq!(played.len(), 12);
            for pitch in 60..=70 {
                assert_eq!(played.iter().filter(|&&p| p == pitch).count(), 1);
            }
        }
    }

    #[test]
    fn rolls_a_wide_chord_and_retains_short_attacks() {
        let mut notes = attacks(&[64, 48, 55], 0.);
        roll(&mut notes, -1.);
        assert_eq!(notes[0].start, 0.);
        assert_eq!(notes[1].start, 0.);
        assert!(notes[2].start > 0.06 && notes[2].start < 0.10);
        let events = plan(&notes, -1., &[]);
        assert_eq!(
            events.iter().flat_map(|e| e.keys.iter().flatten()).count(),
            3
        );
        let mut grace = attacks(&[60, 64, 67], 0.028);
        for n in &mut grace {
            n.end = n.start + 0.002;
        }
        let events = plan(&grace, 1., &[]);
        assert_eq!(events.len(), 3);
        assert!(events.iter().all(|e| e.end - e.start >= 0.0166));
    }

    #[test]
    fn a_sustained_bass_octave_can_roll_into_a_distant_chord() {
        for side in [-1., 1.] {
            for keys in [[28, 40, 52, 55, 59], [25, 37, 49, 52, 56]] {
                let mut notes = chord(&keys, 0., 0.48);
                notes.extend(chord(&[51, 54, 58], 0.48, 0.8));
                roll(&mut notes, side);
                let events = plan(&notes, side, &[]);
                assert_pressed(&events, side, 0., &keys[..2]);
                assert_pressed(&events, side, 0.16, &keys[2..]);
                assert_pressed(&events, side, 0.48, &[51, 54, 58]);

                let mut short = chord(&keys, 0., 0.08);
                roll(&mut short, side);
                assert!(short.iter().all(|n| n.start == 0.));
            }
        }
    }

    #[test]
    fn an_impossible_cluster_leaves_the_next_attack_in_reach() {
        for side in [-1., 1.] {
            for pitch in [38, 86] {
                let mut input = attacks(&[36, 40, 43, 84, 88, 91], 0.);
                input.push(Note {
                    pitch,
                    start: 0.034,
                    end: 0.2,
                    velocity: 0.7,
                });
                roll(&mut input, side);
                let events = plan(&input, side, &[]);
                assert_eq!(events.len(), 2);
                assert_eq!(events[0].keys.iter().flatten().count(), 3);
                let h = crate::pose::sample(&events, &[], side, 0.034, (5., 26., 0.), false);
                assert!(h.tips.iter().any(|p| p.weight == 1. && p.pitch == pitch));
            }
        }
    }

    #[test]
    fn coverage_includes_the_next_chord_when_only_one_cluster_is_reachable() {
        let mut notes = attacks(&[36, 40, 43, 48, 84, 88, 91], 0.);
        for mut note in attacks(&[85, 89, 92], 0.) {
            note.start = 0.034;
            notes.push(note);
        }
        for side in [-1., 1.] {
            let events = plan(&notes, side, &[]);
            assert_eq!(events.len(), 2);
            assert!(events.iter().all(|e| e.keys.iter().flatten().count() == 3));
            assert!(events[0].keys.iter().flatten().all(|n| n.pitch >= 84));
        }
    }

    #[test]
    fn skip_unreachable_attacks_without_losing_the_phrase() {
        let mut notes = attacks(&[48, 50, 52, 53, 55, 57, 83], 0.);
        notes.push(Note {
            start: 0.04,
            pitch: 96,
            ..notes[0]
        });
        notes.push(Note {
            start: 0.11,
            pitch: 52,
            ..notes[0]
        });
        let events = plan(&notes, -1., &[]);
        assert_eq!(events.len(), 2);
        let pitches: Vec<_> = events[0].keys.iter().flatten().map(|n| n.pitch).collect();
        assert_eq!(pitches.len(), 5);
        assert!(pitches.windows(2).all(|p| p[0] > p[1]));
        assert!(!pitches.contains(&83));
        assert_eq!(events[1].start, 0.11);
    }
}
