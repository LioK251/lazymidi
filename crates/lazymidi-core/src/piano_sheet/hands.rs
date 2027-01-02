use super::{notes_and_marks, Change, EventKind, Played, Smf, Track};
use crate::smf::Event;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Hand {
    Right,
    Left,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct HandSettings {
    pub split: u8,
    pub overrides: BTreeMap<String, Hand>,
    pub revision: u64,
}

impl Default for HandSettings {
    fn default() -> Self {
        Self {
            split: 60,
            overrides: BTreeMap::new(),
            revision: 0,
        }
    }
}

fn named(name: &str) -> Option<usize> {
    let normalized = name
        .to_lowercase()
        .replace("l.h", "lh")
        .replace("r.h", "rh");
    let mut words = normalized.split(|c: char| !c.is_alphanumeric());
    let left = words
        .clone()
        .any(|w| matches!(w, "left" | "lefthand" | "lh"));
    let right = words.any(|w| matches!(w, "right" | "righthand" | "rh"));
    (left != right).then_some(usize::from(left))
}

// Every history tries the same proposed grip. Compute its pitch and timing
// once, then combine it with each history's fingers still on the keyboard.
#[derive(Default)]
struct Attack {
    keys: [(u8, f64); 5],
    size: usize,
    high: u8,
    start: f64,
    release: f64,
    duration: f64,
    center: f64,
    register: f64,
}

impl Attack {
    fn new(pitches: &[&Played], side: usize, crossed_dyads: bool) -> Self {
        let mut attack = Self::default();
        let Some(first) = pitches.first() else {
            return attack;
        };
        attack.start = first.start;
        attack.release = first.end;
        attack.size = pitches.len();
        let mut end = first.end;
        for (i, n) in pitches.iter().enumerate() {
            if i < attack.keys.len() {
                attack.keys[i] = (n.pitch, n.end);
            }
            attack.high = n.pitch;
            attack.start = attack.start.min(n.start);
            attack.release = attack.release.min(n.end);
            end = end.max(n.end);
            let pitch = f64::from(n.pitch);
            attack.center += pitch;
            let distance = if side == 0 { 60. - pitch } else { pitch - 60. };
            attack.register += (distance - 2.).max(0.) * 0.45 + (distance - 10.).max(0.) * 1.1;
        }
        attack.center /= attack.size as f64;
        let length = end - attack.start;
        if end - attack.release <= length * 0.2 {
            attack.duration = length;
        } else if crossed_dyads {
            // When one finger stays down, the other can still mark the
            // rhythm of a pair moving across the opposite hand.
            attack.duration = attack.release - attack.start;
        }
        attack
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Position {
    center: f64,
    last: f64,
    step: f64,
    interval: f64,
    duration: f64,
    release: f64,
    chord_size: usize,
    chord: [u8; 5],
    // Previous half of a broken chord and its interval in seconds.
    turn: Option<([u8; 2], f64)>,
    octave_top: Option<u8>,
    arpeggio_start: Option<u8>,
    held: [(u8, f64); 5],
}

impl Position {
    fn new(center: f64) -> Self {
        Self {
            center,
            last: -10.,
            step: 0.,
            interval: 0.,
            duration: 0.,
            release: 0.,
            chord_size: 0,
            chord: [0; 5],
            turn: None,
            octave_top: None,
            arpeggio_start: None,
            held: [(0, 0.); 5],
        }
    }

    fn repeats(&self, attack: &Attack) -> bool {
        attack.size == self.chord_size
            && (2..=5).contains(&attack.size)
            && self.chord == attack.keys.map(|(p, _)| p)
    }

    // A steady line can continue through another hand's chord.
    // Compare the pulse in seconds, and written lengths and releases in beats.
    fn continues_pulse(&self, attack: &Attack, other: &Self, dt: f64) -> bool {
        self.chord_size == 1
            && dt <= 0.32
            && (dt - self.interval).abs() < 0.15 * self.interval
            && (self.duration - attack.duration).abs() < 0.1 * attack.duration
            && other.duration >= 1.5 * self.duration
    }

    fn broken_chord(&self, attack: &Attack, side: usize) -> bool {
        // The outside fingers take a dyad, then the thumb fills in one
        // more note towards the other hand. Allow thirds and fourths.
        let (a, b, c) = match (self.chord_size, attack.size) {
            (2, 1) => (self.chord[0], self.chord[1], attack.high),
            (1, 2) => (attack.keys[0].0, attack.high, self.chord[0]),
            _ => return false,
        };
        let gap = if side == 1 {
            c.saturating_sub(b)
        } else {
            a.saturating_sub(c)
        };
        (3..=5).contains(&(b - a)) && (3..=5).contains(&gap)
    }

    // Reaching between fingers of the other hand is awkward even when
    // the centers of the two hands are still in the usual order.
    fn surrounds(&self, attack: &Attack) -> bool {
        if attack.size == 0 {
            return false;
        }
        let middle = (attack.start + attack.release) * 0.5;
        let (mut low, mut high) = (127, 0);
        for (pitch, end) in self.held {
            if end > middle {
                low = low.min(pitch);
                high = high.max(pitch);
            }
        }
        attack.keys.iter().any(|&(p, _)| low < p && p < high)
    }

    // A legato overlap can be a finger changing keys, not another
    // simultaneous contact. Keep the original release in the MIDI.
    fn lift_cost(&self, attack: &Attack, pitch: u8, remaining: f64, dt: f64) -> Option<f64> {
        let leap = attack.size == 1 && attack.high.abs_diff(pitch) > 12;
        let grace = if leap { 0.15 } else { 0.125 };
        if remaining <= grace && dt >= 0.8 {
            return Some(0.);
        }
        let step = (self.center - attack.center).abs();
        if leap {
            // Pivot off the far finger of an octave or continue a line
            // that has already moved away from an older held note.
            if remaining <= 0.125
                && self.chord_size == 2
                && self.chord[1] - self.chord[0] == 12
                && self.chord[..2].iter().any(|p| p.abs_diff(attack.high) <= 4)
            {
                return Some(4.);
            }
            if dt <= 0.3 && step <= 7. && remaining <= 0.5 && 3. * remaining <= attack.duration {
                return Some(8.);
            }
        }
        let low = attack.keys[0].0;
        if attack.high - low != 12 {
            return None;
        }
        let nearby = pitch.abs_diff(low).min(pitch.abs_diff(attack.high)) <= 4;
        let parallel = self.chord_size == attack.size
            && attack.size <= self.chord.len()
            && self.chord[attack.size - 1] - self.chord[0] == 12;
        // Two octave grips can overlap briefly even on a leap. Only lift
        // fingers from the moving pair, leaving an older bass key alone.
        if parallel
            && remaining <= 0.2 + 1e-9
            && ((nearby && step <= 4.) || (attack.size == 2 && self.chord[..2].contains(&pitch)))
        {
            return Some(4.);
        }
        if nearby && attack.size == 2 && remaining <= 0.125 {
            // A fresh stretch needs more preparation than sliding the same grip.
            return Some(4. + (0.2 - dt).clamp(0., 0.1) * 100.);
        }
        None
    }

    fn figure_cost(
        &mut self,
        attack: &Attack,
        side: usize,
        step: f64,
        dt: f64,
        supports_melody: bool,
    ) -> f64 {
        let octave = self.octave_top.take();
        let arpeggio = self.arpeggio_start.take();
        if self.chord_size != 1 || attack.size != 1 || !(0.07..=0.3).contains(&dt) {
            return 0.;
        }
        // Two thirds or fourths followed by a return to the root.
        if self.interval <= 0.3
            && (3.0..=5.0).contains(&self.step.abs())
            && (3.0..=5.0).contains(&step.abs())
            && (7.0..=9.0).contains(&(self.step + step).abs())
        {
            self.arpeggio_start = Some((self.center - self.step) as u8);
        }
        // If the arpeggio turns back under a melody, the next note
        // still belongs to the same run down to the starting pitch.
        if supports_melody
            && arpeggio.is_some()
            && self.step == -step
            && step.abs() <= 4.
            && (dt - self.interval).abs() <= self.interval * 0.35
        {
            self.arpeggio_start = arpeggio;
            return -16.;
        }
        // Walking bass alternates the outer finger and thumb. Retain
        // the thumb note for one outward step to recognize the next pair.
        let inward = if side == 1 { step } else { -step };
        if (10.0..=12.0).contains(&inward) {
            self.octave_top = (inward == 12.).then_some(attack.high);
            if octave.is_some_and(|p| (1..=4).contains(&attack.high.abs_diff(p))) {
                return -22.;
            }
        } else if inward < 0. && octave == Some(self.chord[0]) {
            self.octave_top = octave;
        }
        if arpeggio == Some(attack.high) {
            // Beyond a fifth the usual continuity discount disappears.
            // A return to the root still carries some of that voice across registers.
            let relief = if step.abs() > 7. {
                (0.5 * attack.register).min(10.)
            } else {
                0.
            };
            // A quick inward return can finish the figure in the other
            // hand's register without handing off the last note.
            let fast_return = inward > 0. && attack.register > 0. && dt.max(self.interval) <= 0.2;
            -16. - relief - if fast_return { 6. } else { 0. }
        } else {
            0.
        }
    }

    fn move_to(
        &mut self,
        attack: &Attack,
        seconds: f64,
        side: usize,
        follows_voices: bool,
        supports_melody: bool,
        had_hold: bool,
    ) -> (usize, f64) {
        let mut held = attack.keys;
        let (mut low, mut high, mut count) = (held[0].0, attack.high, attack.size);
        let mut cost = 0.;
        let mut moving = false;
        let dt = seconds - self.last;
        let similar_length =
            self.duration.max(attack.duration) <= 1.5 * self.duration.min(attack.duration);
        let paired = supports_melody && attack.size == 1 && self.chord_size == 1 && dt <= 0.32;
        if had_hold {
            for (p, end) in self.held {
                if end <= attack.start {
                    continue;
                }
                if let Some(lift) = self.lift_cost(attack, p, end - attack.start, dt) {
                    cost += lift;
                    continue;
                }
                low = low.min(p);
                high = high.max(p);
                if count < held.len() {
                    held[count] = (p, end);
                } else if attack.size < held.len() {
                    // An impossible sixth contact must not make the search
                    // forget a longer bass hold on the very next attack.
                    let first = held[attack.size..]
                        .iter_mut()
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .unwrap();
                    if first.1 < end {
                        *first = (p, end);
                    }
                }
                count += 1;
                moving |= end != attack.release;
                // A short moving voice above a sustained chord usually belongs
                // to the free hand. Notes released together can roll into a grip.
                if attack.release < end {
                    // Two moving lines can continue above a held finger.
                    let weight = if paired && similar_length { 1.5 } else { 5. };
                    cost += weight * (end - attack.release) / (end - attack.start);
                }
            }
        }
        let width = key(high) - key(low);
        let span = (width - 7.).max(0.);
        // Charge the full stretch here, then allow an unreachable finger
        // to lift in its last eighth note or after a pause. Charging for
        // the same held key at every new attack can reverse a whole phrase.
        // Only the grip changes. Keep the original note duration in playback.
        if span > 0. && attack.size < held.len() {
            for (pitch, end) in &mut held[attack.size..] {
                let remaining = *end - attack.start;
                if remaining > 0.
                    && (remaining <= 0.5 || dt >= 0.8)
                    && (key(attack.high) - key(*pitch) > 7.
                        || key(*pitch) - key(attack.keys[0].0) > 7.)
                {
                    // Preserve the longer voice when either hand could lift.
                    cost += 12. * remaining.min(12.);
                    (*pitch, *end) = (0, 0.);
                }
            }
        }
        let stretched = span > 0. || ((3..=5).contains(&count) && !fits(&mut held[..count], side));
        self.held = held;
        let excess = count.saturating_sub(5).max(usize::from(stretched));
        cost += span * (6. + 6. * span);
        // An octave is playable, but stretching repeatedly around a held
        // finger is harder than passing a nearby group to the other hand.
        if moving {
            let stretch = (width - 4.).max(0.);
            cost += 0.5 * stretch * stretch;
        }
        // In a rapid octave tremolo the wrist can stay over both keys.
        let octave = self.chord_size == 1
            && attack.size == 1
            && dt <= 0.15
            && self.chord[0].abs_diff(attack.high) == 12;
        let rocking = octave && self.turn.is_some_and(|(keys, _)| keys == [attack.high, 0]);
        // A repeated dyad alternating with a single note can lose that
        // note to the melody if we only reward unchanged chord sizes.
        // A held accompaniment can also establish the second voice.
        self.turn = if octave {
            Some(([self.chord[0], 0], dt))
        } else if dt <= 0.25 && self.broken_chord(attack, side) {
            let repeats = self.turn.is_some_and(|(return_to, interval)| {
                (dt - interval).abs() <= interval * 0.25
                    && return_to == [attack.keys[0].0, attack.keys[1].0]
            });
            if repeats {
                cost -= 10.;
            }
            (supports_melody || had_hold || repeats).then_some(([self.chord[0], self.chord[1]], dt))
        } else {
            None
        };
        let step = attack.center - self.center;
        let jump = if rocking { 0. } else { step.abs() };
        cost += self.figure_cost(attack, side, step, dt, supports_melody);
        let rush = (jump - 8. - 45. * dt - 130. * dt * dt).max(0.);
        cost += jump * (0.1 + 0.5 / (1. + dt)) + rush * rush;
        // Let phrase continuity fade after a short gap. A small tempo change
        // should not suddenly split a crossing line at middle C.
        let continuity = if jump <= 7. {
            ((0.8 - dt) / 0.48).clamp(0., 1.)
        } else {
            0.
        };
        let same_shape = continuity > 0. && attack.size == self.chord_size;
        if !follows_voices {
            cost += attack.register * (1. - 0.96 * continuity);
        }
        if continuity > 0. {
            if same_shape {
                cost -= 3.5 * continuity;
                if self.interval > 0. {
                    cost += 3. * continuity * (dt - self.interval).abs() / dt.max(self.interval);
                }
            }
            if self.step != 0. && attack.size == 1 {
                // An even alternating figure under a held note reverses
                // on every beat without requiring a change of hand.
                if had_hold
                    && same_shape
                    && step == -self.step
                    && jump >= 2.
                    && (dt < 0.25 || paired)
                    && (dt - self.interval).abs() <= self.interval * 0.25
                    && similar_length
                {
                    cost -= 1.;
                } else {
                    cost += continuity * (step - self.step).abs().min(7.) * 0.75;
                }
            }
        }
        self.step = if !rocking && same_shape && attack.size == 1 {
            step
        } else {
            0.
        };
        self.interval = if same_shape { dt } else { 0. };
        self.chord_size = attack.size;
        self.chord = attack.keys.map(|(p, _)| p);
        self.duration = attack.duration;
        self.release = attack.release;
        self.center = attack.center;
        self.last = seconds;
        // A late chord tone must not pull the free hand several octaves
        // in a few milliseconds just to avoid one stretched finger.
        (excess.max(usize::from(rush > 18.)), cost)
    }
}

#[derive(Clone, Copy, Default)]
struct Choice {
    parent: u8,
    cut: u8,
    crossed: bool,
    // Pitch plus one for an inner voice. Zero uses the ordinary pitch cut.
    inner: u8,
}

impl Choice {
    fn side(self, pitch: u8) -> usize {
        usize::from((pitch < self.cut) ^ self.crossed ^ (pitch + 1 == self.inner))
    }

    fn continues_inner(self, hands: &[Position; 2], attacks: &[Attack; 2], seconds: f64) -> bool {
        let outer = usize::from(self.crossed);
        let line = &hands[1 - outer];
        hands[outer].repeats(&attacks[outer])
            && attacks[1 - outer].size == 1
            && line.chord_size == 1
            && seconds - line.last <= 0.6
            && seconds - hands[outer].last <= 0.6
            && (line.center - f64::from(self.inner - 1)).abs() <= 7.
    }

    fn extend(
        self,
        beam: &[State],
        attacks: &[Attack; 2],
        seconds: f64,
        solo: bool,
        candidates: &mut Vec<State>,
    ) {
        // Distinct articulations help follow two voices across a crossing.
        // Compare their lengths in beats so a tempo change preserves them.
        let [r, l] = attacks.each_ref().map(|a| a.duration);
        let distinct = r > 0. && l > 0. && r.min(l) * 1.5 <= r.max(l);
        let chords = attacks.iter().all(|a| (2..=5).contains(&a.size));
        let unplayable = attacks
            .iter()
            .filter(|a| a.size > 5 || (a.size > 1 && key(a.high) - key(a.keys[0].0) > 7.))
            .count();
        for (parent, old) in beam.iter().enumerate() {
            // Histories are sorted by excess. Even a perfect transition
            // from here cannot beat the last retained candidate.
            if candidates.len() == WIDTH && old.excess + unplayable > candidates[WIDTH - 1].excess {
                break;
            }
            if self.inner != 0 && !self.continues_inner(&old.hands, attacks, seconds) {
                continue;
            }
            let mut next = *old;
            next.choice = Choice {
                parent: parent as u8,
                ..self
            };
            if self.inner != 0 {
                next.cost -= 2.;
            }
            let before = (old.hands[1].center - old.hands[0].center).max(0.);
            let continuing =
                before >= 8. && seconds - old.hands[0].last.min(old.hands[1].last) < 0.6;
            let together = old.hands[0].last == old.hands[1].last;
            let follows = distinct
                // A short note or a staggered release under a held key
                // gives little evidence for crossing the two voices.
                && (!self.crossed || (r.min(l) >= 0.2 && (!old.has_hold || together || continuing)))
                && old.hands.iter().zip(attacks).all(|(hand, a)| {
                    seconds - hand.last <= 0.8
                        && (hand.duration - a.duration).abs() <= a.duration * 0.2
                });
            if follows {
                next.cost -= 10.;
            } else if old.has_hold
                && self.inner == 0
                && (old.hands[0].surrounds(&attacks[1]) || old.hands[1].surrounds(&attacks[0]))
            {
                next.cost += 8.;
            }
            let mut overload = 0;
            for (side, attack) in attacks.iter().enumerate() {
                let hand = &mut next.hands[side];
                // An arpeggio cannot skip a whole intervening chord.
                let other_size = attacks[1 - side].size;
                if other_size > 1 && attack.size + other_size >= 3 {
                    hand.arpeggio_start = None;
                }
                if attack.size == 0 {
                    continue;
                }
                let other = &old.hands[1 - side];
                if other.chord_size > 1 {
                    hand.octave_top = None;
                }
                // Overlapping thirds and fifths can move as one grip
                // without bringing a resting hand across the keyboard.
                if old.has_hold
                    && attack.size == 2
                    && attack.high - attack.keys[0].0 <= 7
                    && other_size == 0
                    && seconds - other.last >= 2.
                    && attack.register == 0.
                    && hand.chord_size == 2
                    && seconds - hand.last <= 0.5
                {
                    next.cost -= 5.;
                }
                if attack.size == 1 && hand.continues_pulse(attack, other, seconds - hand.last) {
                    let gap = (hand.center - attack.center).abs();
                    if other_size == 0
                        && gap <= 7.
                        && (together
                            || (other.release - attack.start).abs() <= 0.1 * attack.duration)
                    {
                        next.cost -= 12.;
                    } else if distinct
                        && !self.crossed
                        && gap <= 12.
                        && hand.last > other.last
                        && attack.duration < attacks[1 - side].duration
                    {
                        // A short return in the moving voice can coincide
                        // with the next long accompaniment chord.
                        next.cost -= 4.;
                    }
                }
                // The free hand can repeat its held key while the moving
                // voice settles on a longer note above or below it.
                if distinct
                    && other_size == 1
                    && attack.size == 1
                    && attack.duration < attacks[1 - side].duration
                    && hand.chord_size == 1
                    && hand.chord[0] == attack.high
                    && hand.duration >= 1.
                    && seconds - hand.last <= 2.5
                {
                    next.cost -= 2.;
                }
                if solo {
                    let direction = if side == 0 { 1. } else { -1. };
                    // A long scale can change hands before the next wide chord.
                    if seconds - other.last >= 2.
                        && hand.step.abs() <= 2.
                        && (attack.center - hand.center).abs() <= 2.
                    {
                        next.cost += 2. * (direction * (60. - attack.center) - 8.).max(0.);
                    }
                    if hand.last < other.last {
                        // A fast run can pass through the position of the waiting hand.
                        let handoff = (0.25..=0.8).contains(&(seconds - hand.last))
                            && seconds - other.last <= 0.15
                            && hand.chord_size == 1
                            && (hand.center - attack.center).abs() <= 2.
                            && direction * other.step >= 2.
                            && direction * (attack.center - other.center) >= 4.;
                        // The resting hand can catch a second outward step
                        // that carries the line beyond the playing hand.
                        let leap = seconds - hand.last >= 0.6
                            && seconds - other.last <= 0.32
                            && direction * other.step >= 4.
                            && direction * (attack.center - other.center) > 7.;
                        if !handoff && !leap {
                            next.cost += 8.;
                        }
                    }
                }
                // If both hands play chords, keep a common boundary note
                // on its previous hand when the grip allows it.
                if chords
                    && seconds - hand.last <= 0.4
                    && attack.size == hand.chord_size
                    && (hand.chord[0] == attack.keys[0].0
                        || hand.chord[attack.size - 1] == attack.high)
                {
                    next.cost -= 1.;
                }
                let supports_melody = other_size != 0 && together;
                // A sustained bass or melody sets the boundary for a moving
                // octave even when both hands are on the same side of C4.
                let anchored = old.has_hold
                    && other_size == 0
                    && attack.size == 2
                    && attack.high - attack.keys[0].0 == 12
                    && other.duration >= 1.
                    && other.held.iter().any(|&(pitch, end)| {
                        end >= attack.release
                            && if side == 0 {
                                pitch < attack.keys[0].0
                            } else {
                                pitch > attack.high
                            }
                    });
                let (excess, cost) = hand.move_to(
                    attack,
                    seconds,
                    side,
                    follows || anchored,
                    supports_melody,
                    old.has_hold,
                );
                overload = overload.max(excess);
                next.cost += cost;
            }
            // A fresh chord must fit even if a lingering bass note needs
            // to lift. Charge once for breaking that grip, then per hand.
            next.excess += overload + unplayable + usize::from(unplayable > 0);
            let [r, l] = &next.hands;
            if follows {
                // A short crossing in one register is natural. Keeping
                // both hands in opposite registers is less comfortable.
                next.cost += (l.center - 60.).min(60. - r.center).max(0.) * 2.;
            } else if seconds - l.last < 0.6 && seconds - r.last < 0.6 {
                // Passing by a key or two is easier than reaching farther
                // over a stationary arm. Two lines moving together can
                // continue their crossing without paying for it again.
                let crossed = l.center - r.center;
                // Check the outer notes as well as the palms. An abrupt
                // swap can otherwise look easier than releasing a held key.
                let chord = l.chord_size > 1 || r.chord_size > 1;
                let abrupt = l.last == r.last
                    && attacks[1].high.saturating_sub(attacks[0].keys[0].0) >= 8
                    && (chord
                        || !together
                        || (l.center - old.hands[1].center).abs() > 7.
                        || (r.center - old.hands[0].center).abs() > 7.);
                let held = old.has_hold
                    && crossed >= 8.
                    && (before == 0. || (before < 12. && (l.last - r.last).abs() <= 0.08));
                if (crossed > 24. && chord) || (!continuing && (abrupt || held)) {
                    next.excess += 1;
                    next.cost += crossed * crossed;
                }
                if crossed > 0. && l.last == r.last && before < 4. && !together {
                    next.cost += 5.;
                }
                if before == 0. || l.last != r.last {
                    next.cost += (l.center - r.center - before).max(0.) * 0.5;
                }
            }
            next.consider(candidates);
        }
    }
}

#[derive(Clone, Copy)]
struct State {
    hands: [Position; 2],
    excess: usize,
    cost: f64,
    choice: Choice,
    has_hold: bool,
}

const WIDTH: usize = 8;

impl State {
    fn better_than(&self, other: &Self) -> bool {
        self.excess < other.excess || (self.excess == other.excess && self.cost < other.cost)
    }

    // Keep distinct histories as we go. Most chord splits can be discarded
    // without sorting or copying the full set of candidate hand positions.
    fn consider(self, beam: &mut Vec<Self>) {
        if beam.len() == WIDTH && !self.better_than(&beam[WIDTH - 1]) {
            return;
        }
        if let Some(i) = beam.iter().position(|s| s.hands == self.hands) {
            if !self.better_than(&beam[i]) {
                return;
            }
            beam.remove(i);
        } else if beam.len() == WIDTH {
            beam.pop();
        }
        let index = beam.partition_point(|s| !self.better_than(s));
        beam.insert(index, self);
    }
}

fn note_id(note: &Played, tracks: &[Track]) -> String {
    format!("{}:{}", tracks[note.track].source.0, note.on)
}

// White-key widths, matching the motion planner. Black keys sit between white keys.
fn key(pitch: u8) -> f64 {
    const OCTAVE: [f64; 12] = [0.5, 1., 1.5, 2., 2.5, 3.5, 4., 4.5, 5., 5.5, 6., 6.5];
    f64::from(pitch / 12) * 7. + OCTAVE[usize::from(pitch % 12)]
}

fn fits(chord: &mut [(u8, f64)], side: usize) -> bool {
    // Thumb to little finger. These are REACH minus/plus the motion planner's bounds.
    const INNER: [f64; 5] = [-4.21, -2.81, -1.63, -0.29, 0.27];
    const OUTER: [f64; 5] = [-1.55, 0.08, 0.96, 1.86, 3.38];
    chord.sort_unstable_by_key(|&(p, _)| if side == 0 { p } else { 127 - p });
    let (mut low, mut high) = (f64::NEG_INFINITY, f64::INFINITY);
    let spare = 5 - chord.len();
    for (i, &(pitch, _)) in chord.iter().enumerate() {
        let x = if side == 0 { key(pitch) } else { -key(pitch) };
        low = low.max(x - OUTER[i + spare]);
        high = high.min(x - INNER[i]);
    }
    low <= high
}

struct Staff {
    starts: Vec<(f64, f64, f64)>,
    median: f64,
    oversized: Vec<(usize, f64)>,
}

impl Staff {
    fn share_oversized(&self, other: &Staff, notes: &[Played], fixed: &mut [bool]) {
        for &(i, end) in &self.oversized {
            let next = other.starts.partition_point(|s| s.1 <= notes[i].start);
            if other.starts.get(next).is_none_or(|s| s.0 >= end) {
                fixed[i] = false;
            }
        }
    }
}

fn staff(notes: &[Played], part: &[usize]) -> Option<Staff> {
    let mut voice: Vec<_> = notes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.piano && part.contains(&n.track))
        .collect();
    voice
        .sort_unstable_by(|(_, a), (_, b)| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
    let mut starts = Vec::<(f64, f64, f64)>::new();
    let mut active = Vec::<&Played>::new();
    let mut oversized = Vec::new();
    let mut wide = 0;
    for chord in voice.chunk_by(|a, b| a.1.start == b.1.start) {
        let at = chord[0].1.start;
        active.retain(|n| n.end > at);
        for &(_, n) in chord {
            if let Some(key) = active.iter_mut().find(|p| p.pitch == n.pitch) {
                if n.start > key.start || n.end > key.end {
                    *key = n;
                }
            } else {
                active.push(n);
            }
        }
        let (low, high, end) = active.iter().fold((127, 0, 0_f64), |(lo, hi, end), n| {
            (lo.min(n.pitch), hi.max(n.pitch), end.max(n.end))
        });
        if active.len() > 5 || key(high) - key(low) > 7. {
            wide += 1;
            // A rolled chord or duplicate pitch alone is not evidence that
            // the staff contains a simultaneous two-hand attack.
            if key(chord.last().unwrap().1.pitch) - key(chord[0].1.pitch) > 7.
                || chord.chunk_by(|a, b| a.1.pitch == b.1.pitch).count() > 5
            {
                oversized.extend(chord.iter().map(|&(i, _)| (i, end)));
            }
        }
        if let Some(prev) = starts.last_mut() {
            prev.1 = prev.1.min(at);
        }
        starts.push((at, end, f64::from(low + high) * 0.5));
    }
    // A few rolled chords are common. Repeated two-hand spans suggest a merged part.
    if starts.is_empty() || wide * 4 > starts.len() {
        return None;
    }
    voice.sort_unstable_by_key(|(_, n)| n.pitch);
    let median = (f64::from(voice[(voice.len() - 1) / 2].1.pitch)
        + f64::from(voice[voice.len() / 2].1.pitch))
        * 0.5;
    Some(Staff {
        starts,
        median,
        oversized,
    })
}

fn upper(a: &Staff, b: &Staff, names: [&str; 2]) -> Option<usize> {
    // Compare the parts while both are playing. Close medians can hide a clear upper line.
    let mut higher = [0, 0];
    let (mut i, mut j) = (0, 0);
    while let (Some(&(start, end, pitch)), Some(&(other, release, center))) =
        (a.starts.get(i), b.starts.get(j))
    {
        if start < release && other < end && pitch != center {
            higher[usize::from(pitch < center)] += 1;
        }
        i += usize::from(end <= release);
        j += usize::from(release <= end);
    }
    let first = usize::from(higher[0] < higher[1]);
    if higher[first] >= 2 && higher[first] >= 2 * higher[1 - first] {
        Some(first)
    } else if higher[0] + higher[1] <= 1 && (a.median - b.median).abs() >= 3. {
        Some(usize::from(a.median < b.median))
    } else if higher[0] > 0 && higher[1] > 0 {
        // LilyPond often appends a voice name after a colon. Staff names
        // only break a tie between two plausible parts that actually cross.
        let [a, b] = names.map(|name| {
            name.split(':')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        });
        match (a.as_str(), b.as_str()) {
            ("up", "down") | ("upper", "lower") => Some(0),
            ("down", "up") | ("lower", "upper") => Some(1),
            _ => None,
        }
    } else {
        None
    }
}

// A score can put several voices on one staff, or both staves on the
// same MIDI channel. Keep those parts together even when the hands cross.
fn source_hands(
    notes: &[Played],
    tracks: &[Track],
    split: u8,
    fixed: &mut [bool],
) -> Vec<Option<usize>> {
    let mut labels: Vec<_> = tracks.iter().map(|t| named(&t.name)).collect();
    if split != 60 {
        return labels;
    }
    let mut staves = BTreeMap::<usize, Vec<usize>>::new();
    for (i, track) in tracks.iter().enumerate().filter(|(_, t)| t.piano) {
        staves.entry(track.source.0).or_default().push(i);
    }
    let mut pair = |a: &[usize], b: &[usize]| {
        if labels[a[0]].is_some() && labels[b[0]].is_some() {
            return;
        }
        let (Some(x), Some(y)) = (staff(notes, a), staff(notes, b)) else {
            return;
        };
        if x.starts[0].0 >= y.starts.last().unwrap().1
            || y.starts[0].0 >= x.starts.last().unwrap().1
        {
            return;
        }
        let Some(first) = labels[a[0]]
            .or_else(|| labels[b[0]].map(|hand| 1 - hand))
            .or_else(|| upper(&x, &y, [&tracks[a[0]].name, &tracks[b[0]].name]))
        else {
            return;
        };
        // Some engravers put the entire closing chord on one staff. Relax
        // only inferred notes, and only while the other staff is resting.
        if labels[a[0]].is_none() {
            x.share_oversized(&y, notes, fixed);
        }
        if labels[b[0]].is_none() {
            y.share_oversized(&x, notes, fixed);
        }
        for &i in a {
            labels[i] = Some(first);
        }
        for &i in b {
            labels[i] = Some(1 - first);
        }
    };
    let staves: Vec<_> = staves.into_values().collect();
    match staves.as_slice() {
        // A type-0 file can carry the two hands on separate channels.
        [parts] if parts.len() == 2 => pair(&parts[..1], &parts[1..]),
        [top, bottom] => pair(top, bottom),
        _ => {
            // Multi-piano scores commonly use a channel per pair of staves.
            let mut channels = [const { Vec::new() }; 16];
            for &i in staves.iter().flatten() {
                channels[tracks[i].source.1 as usize].push(i);
            }
            for parts in channels.iter().filter(|parts| parts.len() == 2) {
                pair(&parts[..1], &parts[1..]);
            }
        }
    }
    labels
}

pub(super) fn assign(
    notes: &mut [Played],
    tracks: &[Track],
    changes: &BTreeMap<u64, Change>,
    division: i16,
    settings: &HandSettings,
) -> Result<bool, String> {
    let split = settings.split;
    if !(21..=108).contains(&split) {
        return Err("Invalid piano split.".into());
    }
    if notes.len() > 250_000 && notes.iter().filter(|n| n.piano).count() > 250_000 {
        return Err(
            "Choose a shorter MIDI for hand analysis (250,000 piano notes maximum).".into(),
        );
    }
    let mut fixed = vec![true; notes.len()];
    let labels = source_hands(notes, tracks, split, &mut fixed);
    let mut has_source = false;
    let mut missing = false;
    for (i, note) in notes.iter_mut().enumerate() {
        let label = labels[note.track];
        note.hand = label.unwrap_or(usize::from(note.pitch < split));
        if note.piano {
            has_source |= label.is_some();
            fixed[i] &= label.is_some();
            if !settings.overrides.is_empty() {
                if let Some(&hand) = settings.overrides.get(&note_id(note, tracks)) {
                    note.hand = hand as usize;
                    fixed[i] = true;
                }
            }
            missing |= !fixed[i];
        }
    }
    if missing && split == 60 {
        estimate(notes, &mut fixed, changes, division);
    }
    Ok(has_source)
}

// In an unaccompanied run of wide broken chords, the hands trade pairs
// of notes. The two thumbs can take turns on the same middle key.
fn paired_line(notes: &mut [Played], order: &[usize], fixed: &[bool]) -> bool {
    let (figures, tail) = order.as_chunks::<4>();
    if figures.len() < 4 || tail.len() > 1 {
        return false;
    }
    let pulse = notes[order[1]].start - notes[order[0]].start;
    if pulse > 0.5
        || order.windows(2).any(|pair| {
            let (a, b) = (&notes[pair[0]], &notes[pair[1]]);
            a.end > b.start || (b.start - a.start - pulse).abs() > pulse * 0.25
        })
    {
        return false;
    }
    let left_first = notes[order[0]].pitch < notes[order[1]].pitch;
    let pitch = |i: usize| {
        if left_first {
            notes[i].pitch
        } else {
            127 - notes[i].pitch
        }
    };
    let mut wide = 0;
    let mut thumb = 127;
    for figure in figures {
        let [a, b, c, d] = figure.map(pitch);
        if a > thumb || a >= b || b >= c || b > d || b - a > 12 || c - b > 12 || c.abs_diff(d) > 12
        {
            return false;
        }
        wide += usize::from(c.max(d) - a > 12);
        thumb = b;
    }
    if wide * 3 < figures.len() || tail.first().is_some_and(|&i| pitch(i) > thumb) {
        return false;
    }
    for (step, &i) in order.iter().enumerate() {
        if !fixed[i] {
            notes[i].hand = usize::from((step % 4 < 2) == left_first);
        }
    }
    true
}

struct Onset {
    end: usize,
    seconds: f64,
    release_before: f64,
    solo: bool,
    unaccompanied: bool,
    free: bool,
    octave: Option<u8>,
}

fn onsets(
    notes: &[Played],
    fixed: &[bool],
    order: &mut [usize],
    changes: &BTreeMap<u64, Change>,
    division: i16,
) -> Vec<Onset> {
    let mut tempos = changes
        .iter()
        .filter_map(|(&tick, m)| m.tempo.map(|bpm| (tick as f64 / f64::from(division), bpm)))
        .peekable();
    let (mut prev, mut seconds, mut bpm) = (0., 0., 120.);
    let mut start = 0;
    let mut events = Vec::new();
    let mut last_single = None::<(u8, f64)>;
    let mut release = 0_f64;
    while start < order.len() {
        let at = notes[order[start]].start;
        while let Some(&(beat, tempo)) = tempos.peek().filter(|&&(beat, _)| beat <= at) {
            seconds += (beat - prev) * 60. / bpm;
            prev = beat;
            bpm = tempo;
            tempos.next();
        }
        seconds += (at - prev) * 60. / bpm;
        prev = at;
        // Performed chords rarely arrive on one tick. Require a shared
        // sounding interval and anchor the window to the first attack, so
        // neither an arpeggio nor a repeated key can chain into one grip.
        let until = at + 0.035 * bpm / 60.;
        let tempo_change = tempos.peek().map_or(f64::INFINITY, |t| t.0);
        let mut common_end = f64::INFINITY;
        let mut struck = [false; 128];
        let mut end = start;
        for onset in order[start..].chunk_by(|&a, &b| notes[a].start == notes[b].start) {
            let time = notes[onset[0]].start;
            if time > until
                || time >= tempo_change
                || time >= common_end
                || onset.iter().any(|&i| struck[usize::from(notes[i].pitch)])
            {
                break;
            }
            for &i in onset {
                struck[usize::from(notes[i].pitch)] = true;
                common_end = common_end.min(notes[i].end);
            }
            end += onset.len();
        }
        if notes[order[end - 1]].start != at {
            order[start..end].sort_unstable_by_key(|&i| notes[i].pitch);
        }
        let group = &order[start..end];
        // Keep a connected solo line together through changes of direction.
        // Overlapping parts and leaps can still alternate freely.
        let note = &notes[group[0]];
        let release_before = at + 0.018 * bpm / 60.;
        let single = group.len() == 1 && release <= at;
        let solo = single
            && last_single.is_some_and(|(pitch, time)| {
                seconds - time <= 0.8 && pitch.abs_diff(note.pitch) <= 10
            });
        last_single = single.then_some((note.pitch, seconds));
        let octave = match group {
            &[low, high]
                if !fixed[low]
                    && !fixed[high]
                    && notes[high].pitch - note.pitch == 12
                    && release <= at + 0.65 * bpm / 60. =>
            {
                Some(note.pitch)
            }
            _ => None,
        };
        let free = release <= release_before;
        for &i in group {
            release = release.max(notes[i].end);
        }
        events.push(Onset {
            end,
            seconds,
            release_before,
            solo,
            unaccompanied: single
                && !fixed[group[0]]
                && order.get(end).is_none_or(|&i| note.end <= notes[i].start),
            free,
            octave,
        });
        start = end;
    }
    events
}

// An octave can be two parallel voices, a one-hand fill, or a pattern that
// alternates between registers. Leave ambiguous runs to the grip search.
fn assign_parallel_octaves(
    notes: &mut [Played],
    fixed: &mut [bool],
    order: &[usize],
    events: &[Onset],
) {
    let mut cursor = 0;
    for run in events.chunk_by(|a, b| {
        a.octave
            .zip(b.octave)
            .is_some_and(|(x, y)| x.abs_diff(y) <= 36 && b.seconds - a.seconds <= 0.6)
    }) {
        let first = cursor;
        cursor += run.len();
        if run.len() < 7 {
            continue;
        }
        // An isolated octave over two octaves away can belong to another part.
        let distant = |a: &Onset, b: &Onset| a.octave.unwrap().abs_diff(b.octave.unwrap()) > 24;
        let begin = first + usize::from(distant(&run[0], &run[1]));
        let end = cursor - usize::from(distant(&run[run.len() - 1], &run[run.len() - 2]));
        let run = &events[begin..end];
        if run.len() < 7 || !run[0].free {
            continue;
        }
        let (mut low, mut high) = (127, 0);
        let mut distinct = 0u128;
        let (mut steps, mut leaps) = (0, 0);
        let pairs = order[run[0].end - 2..run.last().unwrap().end]
            .as_chunks::<2>()
            .0;
        let mut last = notes[pairs[0][0]].pitch;
        for &[key, _] in pairs {
            let pitch = notes[key].pitch;
            low = low.min(pitch);
            high = high.max(pitch);
            match pitch.abs_diff(last) {
                0 => {}
                1..=7 => steps += 1,
                _ => leaps += 1,
            }
            distinct |= 1 << pitch;
            last = pitch;
        }
        if high - low < 12 || distinct.count_ones() < 5 {
            continue;
        }
        let pivot = low + (high - low) / 2;
        let alternating = leaps >= 3
            && run.windows(2).all(|pair| {
                let a = pair[0].octave.unwrap();
                let b = pair[1].octave.unwrap();
                if (a <= pivot) == (b <= pivot) {
                    a.abs_diff(b) <= 7
                } else {
                    a.abs_diff(b) >= 10
                }
            });
        // An arpeggio can jump back to its root. Require mostly small
        // steps and no gap of seven empty semitones between registers.
        if !alternating
            && (steps < 3 * leaps || (low + 1..high - 6).any(|p| (distinct >> p) & 0x7f == 0))
        {
            continue;
        }
        // A matching octave beside a distant chord at both ends is a
        // one-hand fill. Keep the other hand near its returning chord.
        let flank = |i: usize, edge: &Onset| {
            let event = events.get(i)?;
            let start = i.checked_sub(1).map_or(0, |j| events[j].end);
            let chord = &order[start..event.end];
            if chord.len() < 3 || (edge.seconds - event.seconds).abs() > 0.35 {
                return None;
            }
            let root = edge.octave?;
            let has = |p| chord.iter().any(|&key| notes[key].pitch.abs_diff(p) <= 3);
            if !has(root) || !has(root + 12) {
                return None;
            }
            if notes[chord[0]].pitch.saturating_add(12) < low {
                Some(0)
            } else if notes[chord[chord.len() - 1]].pitch > high.saturating_add(24) {
                Some(1)
            } else {
                None
            }
        };
        let before = begin.checked_sub(1).and_then(|i| flank(i, &run[0]));
        let after = flank(end, run.last().unwrap());
        let fill = match (before, after) {
            (Some(a), Some(b)) if a == b => Some(a),
            (None, None) if run.len() >= 8 => None,
            _ => continue,
        };
        for pair in pairs {
            let side =
                fill.or_else(|| alternating.then(|| usize::from(notes[pair[0]].pitch <= pivot)));
            for (i, &key) in pair.iter().enumerate() {
                notes[key].hand = side.unwrap_or(1 - i);
                fixed[key] = true;
            }
        }
    }
}

// Keep two alternating voices together only if both move in parallel
// across an octave, changing from close intervals to wide stretches.
fn assign_alternating(notes: &mut [Played], order: &[usize], events: &[Onset]) {
    for run in events
        .chunk_by(|a, b| a.unaccompanied && b.unaccompanied && b.seconds - a.seconds <= 0.3)
        .filter(|run| run.len() >= 24)
    {
        let keys = &order[run[0].end - 1..run.last().unwrap().end];
        let pairs = keys.as_chunks::<2>().0;
        let mut last = pairs[0].map(|i| notes[i].pitch);
        let direction = last[0].cmp(&last[1]);
        let (mut low, mut high) = (last, last);
        let (mut close, mut wide) = (false, false);
        let (mut count, mut together) = (0, 0);
        for pair in pairs {
            let p = pair.map(|i| notes[i].pitch);
            if p[0].cmp(&p[1]) != direction
                || p[0].cmp(&last[1]) != direction
                || (0..2).any(|i| p[i].abs_diff(last[i]) > 7)
            {
                break;
            }
            for i in 0..2 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
            close |= p[0].abs_diff(p[1]) <= 9;
            wide |= p[0].abs_diff(p[1]) >= 12;
            together += usize::from(p[0] != last[0] && p[0].cmp(&last[0]) == p[1].cmp(&last[1]));
            count += 1;
            last = p;
        }
        if count < 12 || !close || !wide {
            continue;
        }
        let pulse = (run[count * 2 - 1].seconds - run[0].seconds) / (count * 2 - 1) as f64;
        if together * 4 >= (count - 1) * 3
            && (0..2).all(|i| high[i] - low[i] >= 12)
            && run[..count * 2]
                .windows(2)
                .all(|w| (w[1].seconds - w[0].seconds - pulse).abs() <= pulse * 0.25)
        {
            for (j, &key) in keys[..count * 2].iter().enumerate() {
                notes[key].hand = usize::from((j % 2 == 0) == direction.is_lt());
            }
        }
    }
}

// A broken chord can repeat over a moving bass, with one finger still down.
// Require the entire figure to repeat so a bass octave can stay together.
fn assign_held_arpeggios(
    notes: &mut [Played],
    fixed: &mut [bool],
    order: &[usize],
    events: &[Onset],
) {
    let mut previous = None;
    let mut start = 0;
    for event in events {
        let at = std::mem::replace(&mut start, event.end);
        if event.end - at != 2 {
            continue;
        }
        let Some(before) = previous.replace(at) else {
            continue;
        };
        let size = at - before;
        if !(5..=9).contains(&size) || at + size > order.len() {
            continue;
        }
        let (first, second) = order[before..at + size].split_at(size);
        let held = usize::from(notes[first[0]].pitch != notes[second[0]].pitch);
        let side = 1 - held;
        let root = &notes[first[held]];
        let pulse = (root.end - root.start) / (size - 1) as f64;
        let tolerance = pulse * 0.1;
        if root.pitch != notes[second[held]].pitch
            || notes[first[side]].pitch == notes[second[side]].pitch
            || (root.end - notes[second[held]].start).abs() > tolerance
            || !first[2..]
                .iter()
                .zip(&second[2..])
                .all(|(&a, &b)| notes[a].pitch == notes[b].pitch)
        {
            continue;
        }
        let matches = [first, second].iter().all(|group| {
            let anchor = &notes[group[held]];
            let bass = &notes[group[side]];
            bass.end + tolerance >= anchor.end
                && (anchor.end - anchor.start - pulse * (size - 1) as f64).abs() <= tolerance
                && group[2..].iter().enumerate().all(|(j, &i)| {
                    let n = &notes[i];
                    n.pitch.abs_diff(anchor.pitch) <= 12
                        && n.pitch.cmp(&bass.pitch) == anchor.pitch.cmp(&bass.pitch)
                        && (n.start - anchor.start - (j + 1) as f64 * pulse).abs() <= tolerance
                        && (n.end - n.start - pulse).abs() <= tolerance
                })
        });
        if matches {
            for group in [first, second] {
                for &i in std::iter::once(&group[held]).chain(&group[2..]) {
                    if !fixed[i] {
                        notes[i].hand = side;
                        fixed[i] = true;
                    }
                }
            }
        }
    }
}

fn estimate(
    notes: &mut [Played],
    fixed: &mut [bool],
    changes: &BTreeMap<u64, Change>,
    division: i16,
) {
    let mut order: Vec<_> = (0..notes.len()).filter(|&i| notes[i].piano).collect();
    order.sort_unstable_by(|&a, &b| {
        notes[a]
            .start
            .total_cmp(&notes[b].start)
            .then(notes[a].pitch.cmp(&notes[b].pitch))
    });
    if paired_line(notes, &order, fixed) {
        return;
    }
    // A solo part already on one hand with no overlap or step beyond a
    // fifth needs no redistribution. Searching can split even a simple
    // broken chord because a reversal looks like a new voice.
    if order.windows(2).all(|pair| {
        let (a, b) = (&notes[pair[0]], &notes[pair[1]]);
        a.hand == b.hand && a.end <= b.start && a.pitch.abs_diff(b.pitch) <= 7
    }) {
        return;
    }
    let events = onsets(notes, fixed, &mut order, changes, division);
    assign_parallel_octaves(notes, fixed, &order, &events);
    assign_held_arpeggios(notes, fixed, &order, &events);
    if order.iter().all(|&i| fixed[i]) {
        return;
    }
    let mut beam = vec![State {
        hands: [Position::new(67.), Position::new(48.)],
        excess: 0,
        cost: 0.,
        choice: Choice::default(),
        has_hold: false,
    }];
    let mut candidates = Vec::with_capacity(WIDTH);
    let mut parts: [Vec<&Played>; 2] = Default::default();
    let mut cuts = Vec::new();
    let mut options = Vec::new();
    let mut path = Vec::with_capacity(events.len());
    let mut start = 0;
    for &Onset {
        end,
        seconds,
        release_before,
        solo,
        ..
    } in &events
    {
        let group = &order[start..end];
        let mut struck = [false; 128];
        // Each distinct unassigned pitch can be a boundary, in either hand order.
        cuts.clear();
        cuts.push(0);
        for &i in group {
            struck[usize::from(notes[i].pitch)] = true;
            let cut = notes[i].pitch + 1;
            if !fixed[i] && cuts.last() != Some(&cut) {
                cuts.push(cut);
            }
        }
        // A restrike releases the old finger even when the other hand takes the key.
        // A few milliseconds of note-off overlap can be legato or recording
        // jitter. Keep it in playback, but allow the finger to change position.
        for state in &mut beam {
            state.has_hold = false;
            for hand in &mut state.hands {
                for key in &mut hand.held {
                    if key.1 <= release_before || struck[usize::from(key.0)] {
                        *key = (0, 0.);
                    } else {
                        state.has_hold = true;
                    }
                }
            }
        }
        candidates.clear();
        options.clear();
        for (k, &cut) in cuts.iter().enumerate() {
            // For larger clusters retain the playable outer grips and a balanced split.
            if k > 5 && cuts.len() - 1 - k > 5 && k != cuts.len() / 2 {
                continue;
            }
            for crossed in [false, true] {
                // The two end cuts put every free pitch on one hand.
                // A sixth distinct pitch would be missing from its grip.
                if (crossed || cuts.len() > 6) && (k == 0 || k + 1 == cuts.len()) {
                    continue;
                }
                options.push(Choice {
                    cut,
                    crossed,
                    ..Choice::default()
                });
            }
        }
        // Also let a single line move between the notes of a repeated grip.
        // Two to five outer keys and one inner note bound the extra search.
        if (4..=7).contains(&cuts.len()) && key(cuts[cuts.len() - 1] - 1) - key(cuts[1] - 1) <= 7. {
            for &inner in &cuts[2..cuts.len() - 1] {
                options.extend([false, true].map(|crossed| Choice {
                    inner,
                    crossed,
                    ..Choice::default()
                }));
            }
        }
        for &choice in &options {
            parts[0].clear();
            parts[1].clear();
            for &i in group {
                let n = &notes[i];
                let side = if fixed[i] {
                    n.hand
                } else {
                    choice.side(n.pitch)
                };
                let hand = &mut parts[side];
                if let Some(prev) = hand.last_mut().filter(|m| m.pitch == n.pitch) {
                    if n.end > prev.end {
                        *prev = n;
                    }
                } else {
                    hand.push(n);
                }
            }
            let crossed_dyads = choice.crossed && parts.iter().all(|hand| hand.len() == 2);
            let attacks = [0, 1].map(|side| Attack::new(&parts[side], side, crossed_dyads));
            choice.extend(&beam, &attacks, seconds, solo, &mut candidates);
        }
        std::mem::swap(&mut beam, &mut candidates);
        let mut choices = [Choice::default(); WIDTH];
        for (choice, state) in choices.iter_mut().zip(&beam) {
            *choice = state.choice;
        }
        path.push((start, choices));
        start = end;
    }
    let mut best = 0;
    let mut end = order.len();
    for (start, choices) in path.into_iter().rev() {
        let choice = choices[best];
        for &i in &order[start..end] {
            if !fixed[i] {
                notes[i].hand = choice.side(notes[i].pitch);
            }
        }
        best = usize::from(choice.parent);
        end = start;
    }
    assign_alternating(notes, &order, &events);
}

// Match Tone's normalized tracks by events. Its track indices change after filtering.
type Assignment = (String, u8, u8, u64, u64, Hand);
pub(super) fn assignments(notes: &[Played], tracks: &[Track], smf: &Smf) -> Vec<Assignment> {
    notes
        .iter()
        .filter(|n| n.piano)
        .map(|n| {
            let (track, channel) = tracks[n.track].source;
            let events = &smf.tracks[track];
            (
                note_id(n, tracks),
                channel,
                n.pitch,
                events[n.on].tick,
                events[n.off].tick,
                if n.hand == 0 { Hand::Right } else { Hand::Left },
            )
        })
        .collect()
}

fn prepared(
    bytes: &[u8],
    settings: &HandSettings,
) -> Result<(Smf, Vec<Track>, Vec<Played>, bool), String> {
    let smf = Smf::parse(bytes)?;
    if smf.division <= 0 || smf.format > 1 {
        return Err("Hand detection requires beat-based type 0 or 1 MIDI.".into());
    }
    let (tracks, mut notes, changes) = notes_and_marks(&smf)?;
    let source = assign(&mut notes, &tracks, &changes, smf.division, settings)?;
    Ok((smf, tracks, notes, source))
}

pub fn analyze(bytes: &[u8], settings: &HandSettings) -> Result<serde_json::Value, String> {
    Ok(analyze_with_source(bytes, settings)?.0)
}

pub fn analyze_with_source(
    bytes: &[u8],
    settings: &HandSettings,
) -> Result<(serde_json::Value, bool), String> {
    let (smf, tracks, notes, source) = prepared(bytes, settings)?;
    Ok((
        serde_json::json!(assignments(&notes, &tracks, &smf)),
        source,
    ))
}

pub fn split_midi(bytes: &[u8], settings: &HandSettings) -> Result<Vec<u8>, String> {
    let (mut smf, tracks, notes, _) = prepared(bytes, settings)?;
    if !notes.iter().any(|n| n.piano) {
        return Err("This MIDI has no piano notes to split.".into());
    }
    let mut sides: Vec<_> = smf.tracks.iter().map(|t| vec![None; t.len()]).collect();
    let mut controllers = vec![[None; 16]; smf.tracks.len()];
    for n in notes.iter().filter(|n| n.piano) {
        let (track, channel) = tracks[n.track].source;
        let t = &mut sides[track];
        t[n.on] = Some(n.hand as u8);
        t[n.off] = Some(n.hand as u8);
        // Tone discards the first track if it has no notes. Give channel controls to one playing hand.
        controllers[track][usize::from(channel)].get_or_insert(n.hand as u8);
    }
    // On a mixed channel the original track still needs its program changes.
    for n in notes.iter().filter(|n| !n.piano) {
        let (track, channel) = tracks[n.track].source;
        controllers[track][usize::from(channel)] = None;
    }
    let mut output = Vec::new();
    for ((events, side), channels) in smf.tracks.into_iter().zip(sides).zip(controllers) {
        let mut parts = [Vec::new(), Vec::new()];
        let mut other = Vec::new();
        for (e, h) in events.into_iter().zip(side) {
            let hand = match e.kind {
                EventKind::Channel { status, .. } if status >= 0xb0 => {
                    channels[usize::from(status & 15)]
                }
                _ => h,
            };
            if let Some(h) = hand {
                parts[usize::from(h)].push(e);
            } else {
                other.push(e);
            }
        }
        // Keep shared channel controllers and metadata exactly once at their source ticks.
        output.push(other);
        for (mut part, name) in parts.into_iter().zip(["Right Hand", "Left Hand"]) {
            if part.is_empty() {
                continue;
            }
            part.insert(
                0,
                Event {
                    tick: 0,
                    kind: EventKind::Meta {
                        kind: 3,
                        data: name.as_bytes().to_vec(),
                    },
                },
            );
            part.push(Event {
                tick: part.last().unwrap().tick,
                kind: EventKind::Meta {
                    kind: 0x2f,
                    data: vec![],
                },
            });
            output.push(part);
        }
    }
    smf.format = 1;
    smf.tracks = output;
    smf.write()
}
