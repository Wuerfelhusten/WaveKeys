// Copyright (c) Modding Forge

//! Release versions as WaveKeys tags them: `2.0.0`, `2.0.0-rc.1`, `2.0.0rc1`,
//! `v2.1.0-beta2`. Ordered alpha < beta < rc < final, numbers compared as
//! numbers (`rc.10` is newer than `rc.9`).

use std::{cmp::Ordering, fmt, str::FromStr};

/// A parsed version. Equal versions may have been written differently, e.g.
/// `2.0.0-rc.1` and `v2.0.0rc1`; it is always shown in the first form.
#[derive(Clone, Debug)]
pub struct Version {
    core: [u32; 3],
    stage: Stage,
}

/// Pre-release stage; the derived order is the release order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Alpha(u32),
    Beta(u32),
    Rc(u32),
    Final,
}

impl Version {
    /// The version of this build.
    pub fn current() -> Self {
        env!("CARGO_PKG_VERSION")
            .parse()
            .expect("the package version is valid")
    }

    /// Whether this is an alpha, beta or release candidate.
    pub fn is_prerelease(&self) -> bool {
        self.stage != Stage::Final
    }
}

/// The version text is not a WaveKeys version.
#[derive(Debug, thiserror::Error)]
#[error("invalid version {0:?}")]
pub struct InvalidVersion(String);

impl FromStr for Version {
    type Err = InvalidVersion;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidVersion(input.to_owned());
        let text = input.trim();
        let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
        // Build metadata does not take part in the order.
        let text = text.split('+').next().unwrap_or_default();
        let split = text
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(text.len());
        let (core_text, suffix) = text.split_at(split);

        let mut core = [0; 3];
        let parts: Vec<&str> = core_text.trim_end_matches('.').split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return Err(invalid());
        }
        for (slot, part) in core.iter_mut().zip(&parts) {
            *slot = part.parse().map_err(|_| invalid())?;
        }

        let suffix = suffix
            .trim_start_matches(['-', '.', '_'])
            .to_ascii_lowercase();
        let stage = if suffix.is_empty() {
            Stage::Final
        } else {
            let (name, number) = suffix
                .find(|c: char| !c.is_ascii_alphabetic())
                .map_or((suffix.as_str(), ""), |at| suffix.split_at(at));
            let number = number.trim_start_matches(['-', '.', '_']);
            let number = if number.is_empty() {
                0
            } else {
                number.parse().map_err(|_| invalid())?
            };
            match name {
                "alpha" | "a" => Stage::Alpha(number),
                "beta" | "b" => Stage::Beta(number),
                "rc" | "pre" => Stage::Rc(number),
                _ => return Err(invalid()),
            }
        };
        Ok(Self { core, stage })
    }
}

impl fmt::Display for Version {
    /// `2.0.0`, `2.0.0-rc.5`, `2.1.0-beta` (a stage without number).
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.core;
        write!(formatter, "{major}.{minor}.{patch}")?;
        let (name, number) = match self.stage {
            Stage::Alpha(number) => ("alpha", number),
            Stage::Beta(number) => ("beta", number),
            Stage::Rc(number) => ("rc", number),
            Stage::Final => return Ok(()),
        };
        write!(formatter, "-{name}")?;
        if number > 0 {
            write!(formatter, ".{number}")?;
        }
        Ok(())
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core
            .cmp(&other.core)
            .then(self.stage.cmp(&other.stage))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        text.parse().unwrap()
    }

    #[test]
    fn stages_are_ordered_alpha_beta_rc_final() {
        let ordered = [
            "1.9.9",
            "2.0.0-alpha.1",
            "2.0.0alpha2",
            "2.0.0-beta",
            "2.0.0-beta.3",
            "2.0.0-rc.1",
            "2.0.0rc2",
            "2.0.0-rc.10",
            "2.0.0",
            "2.0.1-alpha.1",
            "2.0.1",
            "2.1.0",
            "10.0.0",
        ];
        for pair in ordered.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
        }
    }

    #[test]
    fn spellings_of_the_same_version_are_equal() {
        assert_eq!(v("v2.0.0-rc.1"), v("2.0.0rc1"));
        assert_eq!(v("2.0.0-RC-1"), v("2.0.0_rc.1"));
        assert_eq!(v("2.0"), v("2.0.0"));
        assert_eq!(v("2.0.0+build.5"), v("2.0.0"));
    }

    #[test]
    fn versions_are_shown_in_one_spelling() {
        for (tag, shown) in [
            ("v2.0.0-rc.1", "2.0.0-rc.1"),
            ("v2.0.0rc5", "2.0.0-rc.5"),
            ("2.1.0_BETA2", "2.1.0-beta.2"),
            ("v2.1.0-alpha", "2.1.0-alpha"),
            ("2.0", "2.0.0"),
            ("v2.0.0+build.7", "2.0.0"),
        ] {
            assert_eq!(v(tag).to_string(), shown, "{tag}");
        }
    }

    #[test]
    fn prerelease_flag() {
        assert!(v("2.0.0-beta.1").is_prerelease());
        assert!(!v("2.0.0").is_prerelease());
    }

    #[test]
    fn invalid_versions_are_rejected() {
        for text in [
            "",
            "latest",
            "2.x",
            "2.0.0-nightly",
            "1.2.3.4",
            "2.0.0-rc.x",
        ] {
            assert!(text.parse::<Version>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn current_version_parses() {
        let _ = Version::current();
    }
}
