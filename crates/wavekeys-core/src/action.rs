// Copyright (c) Modding Forge

//! How a key press changes the resolved target.

use crate::{Icon, Resolved, Target};

/// What the user asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Net number of volume steps: positive is up, negative is down. Several
    /// queued key presses are combined into one action.
    Step(i32),
    /// Toggle mute.
    ToggleMute,
    /// Set the level directly, `0.0..=1.0`, e.g. by dragging the overlay slider.
    Set(f32),
}

/// New state for the target.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// What to change.
    pub target: Target,
    /// New level, `0.0..=1.0`.
    pub level: f32,
    /// New mute state.
    pub muted: bool,
}

/// What the overlay shows after a change.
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
    /// Computes the new state: steps change the level by `step_percent` each,
    /// clamped to 0–100 %, and keep the mute state; mute toggles it; set
    /// replaces the level.
    #[must_use]
    pub fn plan(self, step_percent: f32, resolved: &Resolved) -> Change {
        let (level, muted) = match self {
            Self::Step(steps) => (
                (resolved.level + step_percent * steps as f32 / 100.0).clamp(0.0, 1.0),
                resolved.muted,
            ),
            Self::ToggleMute => (resolved.level, !resolved.muted),
            Self::Set(level) => (level.clamp(0.0, 1.0), resolved.muted),
        };
        Change {
            target: resolved.target.clone(),
            level,
            muted,
        }
    }
}

impl Feedback {
    /// Overlay content after `change` was applied to `resolved`.
    #[must_use]
    pub fn of(resolved: &Resolved, change: &Change) -> Self {
        Self {
            name: resolved.name.clone(),
            icon: resolved.icon.clone(),
            percent: (change.level * 100.0).round(),
            muted: change.muted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(level: f32, muted: bool) -> Resolved {
        Resolved {
            target: Target::Mix("mix".into()),
            name: "Mix".into(),
            icon: Icon::Speaker,
            level,
            muted,
        }
    }

    #[test]
    fn steps_change_the_level_and_clamp() {
        let change = Action::Step(2).plan(3.0, &target(0.5, false));
        assert!((change.level - 0.56).abs() < 1e-6);
        assert_eq!(Action::Step(5).plan(3.0, &target(0.99, false)).level, 1.0);
        assert_eq!(Action::Step(-50).plan(3.0, &target(0.5, false)).level, 0.0);
    }

    #[test]
    fn steps_keep_the_mute_state() {
        assert!(Action::Step(1).plan(3.0, &target(0.5, true)).muted);
    }

    #[test]
    fn mute_toggles_and_keeps_the_level() {
        let change = Action::ToggleMute.plan(3.0, &target(0.2, false));
        assert!(change.muted);
        assert_eq!(change.level, 0.2);
        assert!(!Action::ToggleMute.plan(3.0, &target(0.2, true)).muted);
    }

    #[test]
    fn set_replaces_the_level_within_range() {
        assert_eq!(Action::Set(0.42).plan(3.0, &target(0.9, true)).level, 0.42);
        assert!(Action::Set(0.42).plan(3.0, &target(0.9, true)).muted);
        assert_eq!(Action::Set(1.5).plan(3.0, &target(0.9, false)).level, 1.0);
    }

    #[test]
    fn feedback_rounds_to_whole_percent() {
        let resolved = target(0.5, false);
        let feedback = Feedback::of(&resolved, &Action::Step(1).plan(3.0, &resolved));
        assert_eq!(feedback.percent, 53.0);
        assert_eq!(feedback.name, "Mix");
    }
}
