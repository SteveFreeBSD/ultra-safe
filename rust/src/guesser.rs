use rand::Rng;
use clap::ValueEnum;
use serde::Deserialize;
use std::{collections::HashSet, fmt, str::FromStr};

/// Strategy selector for the guesser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum StrategyKind {
    Binary,
    Sequential,
    Random,
}

impl FromStr for StrategyKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "binary" => Ok(Self::Binary),
            "sequential" | "bruteforce" | "brute" => Ok(Self::Sequential),
            "random" => Ok(Self::Random),
            other => Err(format!("unknown strategy '{other}'")),
        }
    }
}

/// Server response payload when higher/lower feedback is enabled.
#[allow(dead_code)]
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "snake_case")]
pub struct GuessResponse {
    pub ok: bool,
    pub msg: String,
    pub round: u64,
    pub cracked: bool,
    pub locked: bool,
    #[serde(default)]
    pub too_low: Option<bool>,
    #[serde(default)]
    pub too_high: Option<bool>,
    #[serde(default)]
    pub bulls: Option<u8>,
    #[serde(default)]
    pub cows: Option<u8>,
}

#[derive(Debug, Clone)]
pub struct HigherLowerHint {
    pub too_low: Option<bool>,
    pub too_high: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct BullsCowsHint {
    pub bulls: Option<u8>,
    pub cows: Option<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct Feedback {
    pub ok: bool,
    pub locked: bool,
    pub higher_lower: Option<HigherLowerHint>,
    pub bulls_cows: Option<BullsCowsHint>,
}

impl Feedback {
    pub fn legacy() -> Self {
        Self::default()
    }

    pub fn from_response(resp: GuessResponse) -> Self {
        let higher_lower = if resp.too_low.is_some() || resp.too_high.is_some() {
            Some(HigherLowerHint {
                too_low: resp.too_low,
                too_high: resp.too_high,
            })
        } else {
            None
        };

        let bulls_cows = if resp.bulls.is_some() || resp.cows.is_some() {
            Some(BullsCowsHint {
                bulls: resp.bulls,
                cows: resp.cows,
            })
        } else {
            None
        };

        Self {
            ok: resp.ok,
            locked: resp.locked,
            higher_lower,
            bulls_cows,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HintMode {
    Unknown,
    HigherLower,
    Legacy,
}

#[derive(Debug)]
pub struct CandidateSpace {
    pin_len: usize,
    strategy: StrategyKind,
    possible: Vec<bool>,
    remaining: u32,
    low: u32,
    high: u32,
    hint_mode: HintMode,
    last_guess: Option<u32>,
}

impl CandidateSpace {
    pub fn new(pin_len: usize, strategy: StrategyKind, traps: HashSet<u32>) -> Self {
        assert!(
            pin_len > 0 && pin_len <= 9,
            "PIN length must be between 1 and 9"
        );
        let max = 10_u32.pow(pin_len as u32);
        let mut possible = vec![true; max as usize];
        let mut remaining = max;
        for trap in traps {
            if (trap as usize) < possible.len() && possible[trap as usize] {
                possible[trap as usize] = false;
                remaining = remaining.saturating_sub(1);
            }
        }

        let mut space = Self {
            pin_len,
            strategy,
            possible,
            remaining,
            low: 0,
            high: max.saturating_sub(1),
            hint_mode: HintMode::Unknown,
            last_guess: None,
        };
        space.sync_bounds();
        space
    }

    pub fn count(&self) -> u32 {
        self.remaining
    }

    pub fn using_higher_lower(&self) -> bool {
        self.hint_mode == HintMode::HigherLower
    }

    pub fn select_next(&mut self) -> Option<String> {
        let candidate = match self.strategy {
            StrategyKind::Sequential => self.pick_sequential(),
            StrategyKind::Random => self.pick_random(),
            StrategyKind::Binary => self.pick_binary(),
        }?;

        self.remove_candidate(candidate);
        self.last_guess = Some(candidate);
        Some(format!("{:0width$}", candidate, width = self.pin_len))
    }

    pub fn apply_feedback(&mut self, guess: u32, feedback: &Feedback) {
        if feedback.locked {
            return;
        }

        if let Some(last) = self.last_guess {
            if last != guess {
                self.remove_candidate(guess);
            }
        } else {
            self.remove_candidate(guess);
        }

        if let Some(ref higher_lower) = feedback.higher_lower {
            self.hint_mode = HintMode::HigherLower;
            if higher_lower.too_low.unwrap_or(false) {
                self.eliminate_leq(guess);
            }
            if higher_lower.too_high.unwrap_or(false) {
                self.eliminate_geq(guess);
            }
        } else if self.hint_mode == HintMode::Unknown {
            self.hint_mode = HintMode::Legacy;
        }

        if let Some(ref bulls_cows) = feedback.bulls_cows {
            let guess_digits = format!("{:0width$}", guess, width = self.pin_len);
            self.filter_bulls_cows(&guess_digits, bulls_cows.bulls, bulls_cows.cows);
        }
    }

    fn pick_binary(&mut self) -> Option<u32> {
        match self.hint_mode {
            HintMode::HigherLower | HintMode::Unknown => {
                self.pick_midpoint().or_else(|| self.pick_sequential())
            }
            HintMode::Legacy => self.pick_sequential(),
        }
    }

    fn pick_midpoint(&self) -> Option<u32> {
        if self.low > self.high {
            return None;
        }
        let mid = (self.low + self.high) / 2;
        if let Some(val) = self.find_nearest(mid) {
            return Some(val);
        }
        None
    }

    fn pick_sequential(&self) -> Option<u32> {
        self.find_from(self.low)
    }

    fn pick_random(&self) -> Option<u32> {
        if self.remaining == 0 {
            return None;
        }
        let mut rng = rand::thread_rng();
        for _ in 0..64 {
            let candidate = rng.gen_range(self.low..=self.high.max(self.low));
            if self.is_available(candidate) {
                return Some(candidate);
            }
        }
        self.find_from(self.low)
    }

    fn find_from(&self, start: u32) -> Option<u32> {
        if start > self.high {
            return None;
        }
        for val in start..=self.high {
            if self.is_available(val) {
                return Some(val);
            }
        }
        None
    }

    fn find_nearest(&self, target: u32) -> Option<u32> {
        if self.is_available(target) {
            return Some(target);
        }
        let span = self.high.saturating_sub(self.low);
        for offset in 1..=span {
            if let Some(val) = target.checked_add(offset) {
                if val <= self.high && self.is_available(val) {
                    return Some(val);
                }
            }
            if let Some(val) = target.checked_sub(offset) {
                if val >= self.low && self.is_available(val) {
                    return Some(val);
                }
            }
        }
        None
    }

    fn eliminate_leq(&mut self, value: u32) {
        if self.low > value {
            return;
        }
        for idx in self.low..=value.min(self.high) {
            self.remove_candidate(idx);
        }
        if value >= self.low {
            self.low = value.saturating_add(1);
        }
        self.sync_bounds();
    }

    fn eliminate_geq(&mut self, value: u32) {
        if self.high < value {
            return;
        }
        for idx in value.max(self.low)..=self.high {
            self.remove_candidate(idx);
        }
        if value <= self.high {
            self.high = value.saturating_sub(1);
        }
        self.sync_bounds();
    }

    fn remove_candidate(&mut self, candidate: u32) {
        if (candidate as usize) >= self.possible.len() {
            return;
        }
        if self.possible[candidate as usize] {
            self.possible[candidate as usize] = false;
            self.remaining = self.remaining.saturating_sub(1);
        }
        if candidate == self.low {
            self.sync_bounds();
        }
        if candidate == self.high && self.high > 0 {
            self.sync_bounds();
        }
    }

    fn filter_bulls_cows(&mut self, guess_digits: &str, bulls: Option<u8>, cows: Option<u8>) {
        if bulls.is_none() && cows.is_none() {
            return;
        }

        for idx in 0..self.possible.len() {
            if !self.possible[idx] {
                continue;
            }
            let candidate = format!("{:0width$}", idx, width = self.pin_len);
            let (cb, cc) = calc_bulls_cows(&candidate, guess_digits);
            if bulls.map(|b| b != cb).unwrap_or(false) || cows.map(|c| c != cc).unwrap_or(false) {
                self.possible[idx] = false;
                self.remaining = self.remaining.saturating_sub(1);
            }
        }

        self.sync_bounds();
    }

    fn is_available(&self, candidate: u32) -> bool {
        (candidate as usize) < self.possible.len() && self.possible[candidate as usize]
    }

    fn sync_bounds(&mut self) {
        while self.low <= self.high {
            if self.is_available(self.low) {
                break;
            }
            if self.low == u32::MAX {
                break;
            }
            self.low += 1;
        }

        while self.high >= self.low {
            if self.is_available(self.high) {
                break;
            }
            if self.high == 0 {
                break;
            }
            self.high = self.high.saturating_sub(1);
        }
    }
}

/// Minimal projection of /stats for the guesser.
#[allow(dead_code)]
#[derive(Debug, Deserialize)]
pub struct StatsSnapshot {
    #[serde(default)]
    pub pin_len: Option<usize>,
    #[serde(default)]
    pub round: Option<u64>,
}

impl fmt::Display for StrategyKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StrategyKind::Binary => write!(f, "binary"),
            StrategyKind::Sequential => write!(f, "sequential"),
            StrategyKind::Random => write!(f, "random"),
        }
    }
}

fn calc_bulls_cows(secret: &str, guess: &str) -> (u8, u8) {
    let mut bulls = 0u8;
    let mut secret_counts = [0u8; 10];
    let mut guess_counts = [0u8; 10];

    for (s, g) in secret.bytes().zip(guess.bytes()) {
        if s == g {
            bulls = bulls.saturating_add(1);
        } else {
            secret_counts[(s - b'0') as usize] =
                secret_counts[(s - b'0') as usize].saturating_add(1);
            guess_counts[(g - b'0') as usize] = guess_counts[(g - b'0') as usize].saturating_add(1);
        }
    }

    let cows = (0..10)
        .map(|idx| secret_counts[idx].min(guess_counts[idx]))
        .fold(0u8, |acc, c| acc.saturating_add(c));

    (bulls, cows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_feedback_clamps_space() {
        let mut space = CandidateSpace::new(6, StrategyKind::Binary, HashSet::new());
        assert!(!space.using_higher_lower());
        let first = space.select_next().unwrap();
        let guess_val = first.parse::<u32>().unwrap();
        space.apply_feedback(
            guess_val,
            &Feedback {
                ok: false,
                locked: false,
                higher_lower: Some(HigherLowerHint {
                    too_low: Some(true),
                    too_high: Some(false),
                }),
                bulls_cows: None,
            },
        );
        assert!(space.using_higher_lower());
        assert!(space.count() <= 600_000);

        let second = space.select_next().unwrap();
        let guess_val = second.parse::<u32>().unwrap();
        space.apply_feedback(
            guess_val,
            &Feedback {
                ok: false,
                locked: false,
                higher_lower: Some(HigherLowerHint {
                    too_low: Some(false),
                    too_high: Some(true),
                }),
                bulls_cows: None,
            },
        );
        assert!(space.count() <= 300_000);

        let third = space.select_next().unwrap();
        let guess_val = third.parse::<u32>().unwrap();
        space.apply_feedback(
            guess_val,
            &Feedback {
                ok: false,
                locked: false,
                higher_lower: Some(HigherLowerHint {
                    too_low: Some(false),
                    too_high: Some(true),
                }),
                bulls_cows: None,
            },
        );
        assert!(space.count() <= 150_000);
    }

    #[test]
    fn sequential_strategy_advances() {
        let mut traps = HashSet::new();
        traps.insert(0);
        let mut space = CandidateSpace::new(4, StrategyKind::Sequential, traps);
        let first = space.select_next().unwrap();
        assert_eq!(first, "0001");
        let second = space.select_next().unwrap();
        assert_eq!(second, "0002");
    }

    #[test]
    fn bulls_cows_feedback_constricts_space() {
        let mut space = CandidateSpace::new(6, StrategyKind::Random, HashSet::new());
        let secret = "123456";
        let guesses = ["012345", "123999", "563412"];

        for guess in guesses {
            let guess_val = guess.parse::<u32>().unwrap();
            let (bulls, cows) = calc_bulls_cows(secret, guess);
            space.apply_feedback(
                guess_val,
                &Feedback {
                    ok: guess == secret,
                    locked: false,
                    higher_lower: None,
                    bulls_cows: Some(BullsCowsHint {
                        bulls: Some(bulls),
                        cows: Some(cows),
                    }),
                },
            );
        }

        assert!(space.count() < 100);
    }
}
