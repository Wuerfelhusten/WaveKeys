// Copyright (c) Modding Forge

//! How a key press changes the resolved targets.

use crate::{Icon, Resolved, Target};

/// What the user asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Net number of volume steps: positive is up, negative is down. Several
    /// queued key presses are combined into one action.
    Step(i32),
    /// Toggle mute.
    ToggleMute,
}

/// New state for one target.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// What to change.
    pub target: Target,
    /// New level, `0.0..=1.0`.
    pub level: f32,
    /// New mute state.
    pub muted: bool,
}

/// What the overlay shows after a change: the first target.
#[derive(Clone, Debug, PartialEq)]
pub struct Feedback {
    /// Display name.
    pub name: String,
    /// Icon.
    pub icon: Icon,
    /// Level in percent, `0.0..=100.0`.
    pub percent: f32,
    /// Mute state.
    pub muted: bool,
}

impl Action {
    /// Computes the new state of every target.
    ///
    /// Steps change each level by `step_percent` per step, clamped to 0–100 %.
    /// Mute applies to all targets together: if any is audible, all are muted;
    /// only when all are muted, all are unmuted.
    #[must_use]
    pub fn plan(self, step_percent: f32, targets: &[Resolved]) -> Vec<Change> {
        match self {
            Self::Step(steps) => {
                let delta = step_percent * steps as f32 / 100.0;
                targets
                    .iter()
                    .map(|resolved| Change {
                        target: resolved.target.clone(),
                        level: (resolved.level + delta).clamp(0.0, 1.0),
                        muted: resolved.muted,
                    })
                    .collect()
            }
            Self::ToggleMute => {
                let muted = targets.iter().any(|resolved| !resolved.muted);
                targets
                    .iter()
                    .map(|resolved| Change {
                        target: resolved.target.clone(),
                        level: resolved.level,
                        muted,
                    })
                    .collect()
            }
        }
    }
}

impl Feedback {
    /// Overlay content for the first target after `changes` were applied.
    #[must_use]
    pub fn of(targets: &[Resolved], changes: &[Change]) -> Option<Self> {
        let (resolved, change) = targets.first().zip(changes.first())?;
        Some(Self {
            name: resolved.name.clone(),
            icon: resolved.icon.clone(),
            percent: (change.level * 100.0).round(),
            muted: change.muted,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: &str, level: f32, muted: bool) -> Resolved {
        Resolved {
            target: Target::Mix(id.into()),
            name: id.into(),
            icon: Icon::App,
            level,
            muted,
        }
    }

    #[test]
    fn steps_change_every_target_and_clamp() {
        let targets = [target("a", 0.5, false), target("b", 0.99, true)];
        let changes = Action::Step(2).plan(3.0, &targets);
        assert!((changes[0].level - 0.56).abs() < 1e-6);
        assert_eq!(changes[1].level, 1.0);
        assert!(changes[1].muted, "volume steps keep the mute state");
        let changes = Action::Step(-50).plan(3.0, &targets);
        assert_eq!(changes[0].level, 0.0);
    }

    #[test]
    fn mute_mutes_all_when_any_is_audible() {
        let targets = [target("a", 0.5, true), target("b", 0.5, false)];
        let changes = Action::ToggleMute.plan(3.0, &targets);
        assert!(changes.iter().all(|change| change.muted));
    }

    #[test]
    fn mute_unmutes_all_when_all_are_muted() {
        let targets = [target("a", 0.5, true), target("b", 0.2, true)];
        let changes = Action::ToggleMute.plan(3.0, &targets);
        assert!(changes.iter().all(|change| !change.muted));
        assert_eq!(changes[1].level, 0.2);
    }

    #[test]
    fn feedback_describes_the_first_target() {
        let targets = [target("a", 0.5, false), target("b", 0.2, false)];
        let changes = Action::Step(1).plan(3.0, &targets);
        let feedback = Feedback::of(&targets, &changes).unwrap();
        assert_eq!(feedback.name, "a");
        assert_eq!(feedback.percent, 53.0);
        assert_eq!(Feedback::of(&[], &[]), None);
    }
}
