use crate::{config::Profile, platform::key_supported, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub sequence: Vec<i8>,
    pub up: Option<u16>,
    pub down: Option<u16>,
    pub next_shortcut: Option<String>,
    pub previous_shortcut: Option<String>,
    pub pause_shortcut: Option<String>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            sequence: vec![0],
            up: None,
            down: None,
            next_shortcut: None,
            previous_shortcut: None,
            pause_shortcut: None,
        }
    }
}
impl Config {
    pub fn validate(&self, profile: &Profile) -> Result<()> {
        if self.sequence.is_empty()
            || self.sequence.len() > 512
            || self.sequence.iter().any(|v| !(-50..=50).contains(v))
        {
            return Err("Transpose sequence needs 1–512 values between −50 and 50.".into());
        }
        if self.up.is_some() && self.up == self.down {
            return Err("Transpose Up and Down must differ.".into());
        }
        for hid in self.up.into_iter().chain(self.down) {
            if !key_supported(hid)
                || (224..=231).contains(&hid)
                || profile
                    .qwerty
                    .iter()
                    .any(|b| b.hid == hid || b.modifiers.contains(&hid))
                || profile.sustain_hid == Some(hid)
                || profile.sostenuto_hid == Some(hid)
                || (profile.visual_pianos
                    && (1..=127).any(|v| crate::qwerty::velocity_hid(v) == hid))
            {
                return Err("Transpose controls must use supported keys separate from notes, pedals and velocity commands.".into());
            }
        }
        let mut seen = std::collections::HashSet::new();
        for shortcut in [
            &self.next_shortcut,
            &self.previous_shortcut,
            &self.pause_shortcut,
        ]
        .into_iter()
        .flatten()
        {
            if shortcut.is_empty() || shortcut.len() > 100 || !seen.insert(shortcut.to_lowercase())
            {
                return Err(
                    "Transpose shortcuts must be distinct and at most 100 characters.".into(),
                );
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub current: Option<i8>,
    pub selected: usize,
    pub armed: bool,
    pub busy: bool,
    pub detecting: bool,
    #[serde(skip)]
    pub auto_detect: bool,
    #[serde(skip)]
    pub checks: u8,
    pub target: Option<i8>,
    pub completed: u8,
    pub total: u8,
    pub editing: bool,
    pub error: Option<String>,
    #[serde(skip)]
    pub job: u64,
    #[serde(skip)]
    pub start: i8,
    #[serde(skip)]
    pub direction: i8,
}
impl Default for Status {
    fn default() -> Self {
        Self {
            current: Some(0),
            selected: 0,
            armed: false,
            busy: false,
            detecting: false,
            auto_detect: false,
            checks: 0,
            target: None,
            completed: 0,
            total: 0,
            editing: false,
            error: None,
            job: 0,
            start: 0,
            direction: 0,
        }
    }
}
impl Status {
    pub fn sync(&mut self, value: i8) -> Result<()> {
        if self.busy || !(-50..=50).contains(&value) {
            return Err("Stop transposing and enter the game’s current value (−50…50).".into());
        }
        self.current = Some(value);
        self.armed = false;
        self.error = None;
        Ok(())
    }
    pub fn arm(&mut self, enabled: bool, config: &Config) -> Result<()> {
        if enabled && (config.up.is_none() || config.down.is_none()) {
            return Err("Assign the game’s Up/Down keys in Transposer.".into());
        }
        if enabled && !self.auto_detect {
            self.current.get_or_insert(0);
        }
        self.armed = enabled;
        self.error = None;
        Ok(())
    }
    pub fn resume(&mut self, config: &Config) -> Result<Option<(u64, u16, u8)>> {
        if self.editing {
            return Err("Finish editing before resuming Transposer.".into());
        }
        self.arm(true, config)?;
        self.step(0, config)
    }
    pub fn select(&mut self, index: usize, config: &Config) -> Result<()> {
        if self.busy || index >= config.sequence.len() {
            return Err("Invalid sequence position.".into());
        }
        self.selected = index;
        Ok(())
    }
    pub(crate) fn load_sheet(&mut self, config: &Config) -> Result<Option<(u64, u16, u8)>> {
        if self.editing || (self.busy && !self.detecting) {
            return Err("Wait for the current transpose to finish.".into());
        }
        // A new sheet supersedes a pending read, including post-key verification.
        if self.detecting {
            self.detecting = false;
            self.busy = false;
            self.target = None;
        }
        self.select(0, config)?;
        self.step(0, config)
    }
    pub fn step(&mut self, delta: i8, config: &Config) -> Result<Option<(u64, u16, u8)>> {
        if !self.armed || self.editing {
            return Ok(None);
        }
        let next = (self.selected as isize + delta as isize)
            .rem_euclid(config.sequence.len() as isize) as usize;
        self.selected = next;
        let target = config.sequence[next];
        if self.busy {
            // Keep counting taps. The in-flight read or key release services the latest step.
            self.target = Some(target);
            return Ok(None);
        }
        if self.auto_detect {
            self.checks = 0;
            self.job += 1;
            self.busy = true;
            self.detecting = true;
            self.target = Some(target);
            self.current = None;
            self.error = None;
            return Ok(None);
        }
        self.move_to(target, config)
    }
    pub fn cancel_read(&mut self) {
        if self.detecting {
            self.detecting = false;
            self.armed = false;
            self.busy = false;
            self.target = None;
        }
    }
    pub(crate) fn finish_read(
        &mut self,
        job: u64,
        reading: Result<i8>,
        config: &Config,
    ) -> Result<Option<(u64, u16, u8)>> {
        if !self.detecting || job != self.job || !self.armed || self.editing {
            return Ok(None);
        }
        self.detecting = false;
        self.busy = false;
        self.target = None;
        match reading {
            Ok(value) if (-50..=50).contains(&value) => {
                self.current = Some(value);
                let target = config.sequence[self.selected];
                if self.checks > 0 && value == self.expected() {
                    // A later tap may already have selected a different target.
                    self.checks = 0;
                }
                if self.checks > 0 && value != target {
                    let moved = (value - self.start) * self.direction;
                    // Stop on a game limit, a manual change, or a stalled game.
                    if self.checks >= 16
                        || moved < 0
                        || moved > self.total as i8
                        || (moved == 0 && self.checks > 1)
                    {
                        self.armed = false;
                        return Ok(None);
                    }
                }
                self.move_to(target, config)
            }
            _ => {
                self.armed = false;
                self.error = None;
                Ok(None)
            }
        }
    }
    fn move_to(&mut self, target: i8, config: &Config) -> Result<Option<(u64, u16, u8)>> {
        let current = self.current.ok_or("Confirm the current game value.")?;
        let difference = target - current;
        if difference == 0 {
            return Ok(None);
        }
        self.job += 1;
        self.start = current;
        self.direction = difference.signum();
        self.completed = 0;
        self.total = difference.unsigned_abs();
        self.target = Some(target);
        self.busy = true;
        self.error = None;
        Ok(Some((
            self.job,
            if difference > 0 {
                config.up
            } else {
                config.down
            }
            .ok_or("Assign transpose controls.")?,
            self.total,
        )))
    }
    pub fn expected(&self) -> i8 {
        self.start + self.direction * self.total as i8
    }
    pub fn progress(&mut self, job: u64, completed: u8, finished: bool, error: Option<String>) {
        if job != self.job {
            return;
        }
        self.completed = completed.min(self.total);
        if self.auto_detect && self.armed && !self.editing && finished && error.is_none() {
            // OS delivery is not confirmation that the game processed the keys.
            self.checks += 1;
            self.job += 1;
            self.detecting = true;
            self.current = None;
            return;
        }
        self.current = Some(self.start + self.direction * self.completed as i8);
        if finished {
            self.busy = false;
            self.target = None;
        }
        if let Some(error) = error {
            self.error = Some(format!(
                "{error} Reset the game transpose to 0 before resuming."
            ));
            self.armed = false;
            // A game may act on key-down before a cancelled pulse's key-up.
            self.current = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sheet_pickup_preserves_pause_and_advances_only_idle_output() {
        let c = Config {
            sequence: vec![4, -3],
            up: Some(82),
            down: Some(81),
            ..Config::default()
        };
        let mut status = Status {
            selected: 1,
            ..Status::default()
        };
        assert_eq!(status.load_sheet(&c).unwrap(), None);
        assert_eq!(status.selected, 0);
        assert!(!status.armed);
        status.sync(7).unwrap();
        status.arm(true, &c).unwrap();
        assert_eq!(status.load_sheet(&c).unwrap(), Some((1, 81, 3)));
        assert!(status.armed);
        assert!(status.load_sheet(&c).is_err());
        status.progress(1, 3, true, None);
        assert_eq!(status.load_sheet(&c).unwrap(), None);
        status.editing = true;
        assert!(status.load_sheet(&c).is_err());
    }
    #[test]
    fn resume_aligns_selected_entry_and_clears_errors() {
        let c = Config {
            sequence: vec![4, -3, -3],
            up: Some(82),
            down: Some(81),
            ..Config::default()
        };
        let mut s = Status::default();
        assert!(s
            .resume(&Config::default())
            .unwrap_err()
            .contains("Up/Down"));
        assert_eq!(s.current, Some(0));
        assert!(!s.armed);
        s.error = Some("old failure".into());
        assert_eq!(s.resume(&c).unwrap(), Some((1, 82, 4)));
        assert_eq!(s.current, Some(0));
        assert_eq!(s.target, Some(4));
        assert!(s.error.is_none());
        s.progress(1, 4, true, None);
        assert_eq!(s.step(1, &c).unwrap(), Some((2, 81, 7)));
        s.progress(2, 7, true, None);
        assert_eq!(s.step(1, &c).unwrap(), None);
        assert_eq!(s.step(1, &c).unwrap(), Some((3, 82, 7)));
        s.progress(3, 7, true, None);
        s.armed = false;
        s.select(1, &c).unwrap();
        assert_eq!(s.resume(&c).unwrap(), Some((4, 81, 7)));
        s.progress(4, 7, true, None);
        s.editing = true;
        assert!(s.resume(&c).is_err());
    }
    #[test]
    fn detect_before_output_and_ignore_cancelled_or_unreadable_results() {
        let c = Config {
            sequence: vec![2, -3],
            up: Some(82),
            down: Some(81),
            ..Config::default()
        };
        let mut s = Status {
            auto_detect: true,
            ..Status::default()
        };
        assert_eq!(s.resume(&c).unwrap(), None);
        assert!(s.detecting && s.busy);
        assert_eq!(s.finish_read(s.job, Ok(-4), &c).unwrap(), Some((2, 82, 6)));
        s.progress(2, 6, true, None);
        assert!(s.detecting && s.busy);
        assert_eq!(s.finish_read(s.job, Ok(2), &c).unwrap(), None);
        assert_eq!(s.step(1, &c).unwrap(), None);
        let stale = s.job;
        s.cancel_read();
        s.resume(&c).unwrap();
        assert_eq!(s.finish_read(stale, Ok(-4), &c).unwrap(), None);
        assert!(s.detecting);
        assert_eq!(
            s.finish_read(s.job, Err("Hidden".into()), &c).unwrap(),
            None
        );
        assert!(!s.armed && !s.busy && s.current.is_none());
        assert_eq!(s.selected, 1);
        assert!(s.error.is_none());
    }
    #[test]
    fn rapid_taps_during_capture_delivery_and_verification_use_the_latest_step() {
        let cfg = Config {
            sequence: vec![9, 3, -9, 6, -4],
            up: Some(82),
            down: Some(81),
            ..Config::default()
        };
        let mut s = Status {
            auto_detect: true,
            ..Status::default()
        };
        s.resume(&cfg).unwrap();
        let first = s.job;
        for _ in 0..2 {
            assert_eq!(s.step(1, &cfg).unwrap(), None);
        }
        assert_eq!((s.job, s.selected, s.target), (first, 2, Some(-9)));
        let (job, key, count) = s.finish_read(first, Ok(9), &cfg).unwrap().unwrap();
        assert_eq!((key, count), (81, 18));
        s.step(1, &cfg).unwrap();
        s.progress(job, count, true, None);
        assert_eq!(s.expected(), -9);
        assert_eq!(s.target, Some(6));
        s.step(1, &cfg).unwrap();
        let (job, key, count) = s.finish_read(s.job, Ok(-9), &cfg).unwrap().unwrap();
        assert_eq!((key, count), (82, 5));
        s.progress(job, count, true, None);
        s.step(-1, &cfg).unwrap();
        let (job, key, count) = s.finish_read(s.job, Ok(-5), &cfg).unwrap().unwrap();
        assert_eq!((key, count), (82, 11));
        s.progress(job, count, true, None);
        assert!(s.finish_read(s.job, Ok(6), &cfg).unwrap().is_none());
        assert_eq!((s.selected, s.current, s.busy), (3, Some(6), false));
    }

    #[test]
    fn verifies_every_start_and_target_and_corrects_dropped_presses() {
        for start in -50i8..=50 {
            for target in -50i8..=50 {
                let c = Config {
                    sequence: vec![target],
                    up: Some(82),
                    down: Some(81),
                    ..Config::default()
                };
                let mut s = Status {
                    auto_detect: true,
                    ..Status::default()
                };
                s.resume(&c).unwrap();
                let mut game = start;
                while let Some((job, key, count)) = s.finish_read(s.job, Ok(game), &c).unwrap() {
                    assert_eq!(count, game.abs_diff(target));
                    let accepted = if s.checks == 0 {
                        count.saturating_sub(1)
                    } else {
                        count
                    };
                    game += if key == 82 {
                        accepted as i8
                    } else {
                        -(accepted as i8)
                    };
                    s.progress(job, count, true, None);
                    assert!(s.busy && s.detecting);
                }
                assert_eq!(game, target);
                assert_eq!(s.current, Some(target));
                assert!(s.armed && !s.busy);
            }
        }
    }

    #[test]
    fn nine_to_minus_three_sends_twelve_then_corrects_only_dropped_keys() {
        let mut c = Config {
            sequence: vec![-3],
            up: Some(82),
            down: Some(81),
            ..Config::default()
        };
        let mut s = Status {
            auto_detect: true,
            ..Status::default()
        };
        s.resume(&c).unwrap();
        let (job, key, count) = s.finish_read(s.job, Ok(9), &c).unwrap().unwrap();
        assert_eq!((key, count), (81, 12));
        s.progress(job, count, true, None);
        let (job, key, count) = s.finish_read(s.job, Ok(1), &c).unwrap().unwrap();
        assert_eq!((key, count), (81, 4));
        s.progress(job, count, true, None);
        assert!(s.finish_read(s.job, Ok(-3), &c).unwrap().is_none());
        assert_eq!(s.current, Some(-3));
        c.sequence = vec![30];
        s.load_sheet(&c).unwrap();
        for _ in 0..2 {
            let (job, _, count) = s.finish_read(s.job, Ok(24), &c).unwrap().unwrap();
            s.progress(job, count, true, None);
        }
        assert_eq!(s.finish_read(s.job, Ok(24), &c).unwrap(), None);
        assert!(!s.busy && !s.armed);
        assert_eq!(s.current, Some(24));
    }

    #[test]
    fn wrapping_delta_and_partial_completion() {
        let c = Config {
            sequence: vec![-2, 3, 3],
            up: Some(82),
            down: Some(81),
            ..Config::default()
        };
        let mut s = Status::default();
        s.sync(-2).unwrap();
        s.arm(true, &c).unwrap();
        assert_eq!(s.step(1, &c).unwrap(), Some((1, 82, 5)));
        s.progress(1, 2, true, Some("cancelled".into()));
        assert_eq!(s.current, None);
        assert!(!s.armed);
        assert!(s
            .error
            .as_ref()
            .unwrap()
            .contains("Reset the game transpose to 0"));
        s.arm(true, &c).unwrap();
        assert_eq!(s.current, Some(0));
        assert!(s.error.is_none());
        s.step(1, &c).unwrap();
        s.progress(2, 3, true, None);
        assert_eq!(s.current, Some(3));
        assert_eq!(s.step(-1, &c).unwrap(), None);
        assert_eq!(s.step(-1, &c).unwrap(), Some((3, 81, 5)));
        assert!(s.sync(4).is_err());
    }
}
