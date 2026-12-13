// Copyright (c) Modding Forge

//! The changelog shipped with this build (`CHANGELOG.md`), split into the
//! lines the "What's new" dialog shows.

use super::version::Version;

const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// Kind of a changelog line, as the dialog styles it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `## 2.1.0`
    Version,
    /// `### New`
    Section,
    /// `- ...`
    Bullet,
    Paragraph,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub text: String,
}

/// Changelog entries newer than `previous` up to `current`, newest first.
pub fn since(previous: &Version, current: &Version) -> Vec<Line> {
    lines(CHANGELOG, previous, current)
}

fn lines(changelog: &str, previous: &Version, current: &Version) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut include = false;
    for raw in changelog.lines() {
        if let Some(heading) = raw.strip_prefix("## ") {
            include = heading
                .trim()
                .parse::<Version>()
                .is_ok_and(|version| version > *previous && version <= *current);
            if include {
                lines.push(line(Kind::Version, heading));
            }
            continue;
        }
        if !include {
            continue;
        }
        if let Some(section) = raw.strip_prefix("### ") {
            lines.push(line(Kind::Section, section));
        } else if let Some(bullet) = raw.strip_prefix("- ").or_else(|| raw.strip_prefix("* ")) {
            lines.push(line(Kind::Bullet, bullet));
        } else if raw.trim().is_empty() {
            // Paragraph break: the next text starts a new line.
            if lines
                .last()
                .is_some_and(|last| last.kind == Kind::Paragraph)
            {
                lines.push(line(Kind::Paragraph, ""));
            }
        } else if let Some(last) = lines
            .last_mut()
            .filter(|last| {
                matches!(last.kind, Kind::Bullet | Kind::Paragraph) && !last.text.is_empty()
            })
            .filter(|_| raw.starts_with(' '))
        {
            // Continuation of a wrapped bullet or paragraph.
            last.text.push(' ');
            last.text.push_str(&plain(raw.trim()));
        } else {
            lines.push(line(Kind::Paragraph, raw));
        }
    }
    lines.retain(|line| !line.text.is_empty());
    lines
}

fn line(kind: Kind, text: &str) -> Line {
    Line {
        kind,
        text: plain(text.trim()),
    }
}

/// Markdown emphasis and code markers removed; links shown as their text.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let Some(close) = rest[start..].find("](") else {
            break;
        };
        let Some(end) = rest[start + close..].find(')') else {
            break;
        };
        out.push_str(&rest[..start]);
        out.push_str(&rest[start + 1..start + close]);
        rest = &rest[start + close + end + 1..];
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Changelog

## 2.1.0

Intro text.

### New

- **Bold** feature with `code`,
  wrapped onto a second line.
- Link to [the docs](https://example.invalid).

## 2.0.0

### Fixed

- Old fix.

## 1.4.0

- Ancient.
";

    fn v(text: &str) -> Version {
        text.parse().unwrap()
    }

    #[test]
    fn only_versions_after_the_previous_one() {
        let lines = lines(SAMPLE, &v("2.0.0"), &v("2.1.0"));
        let texts: Vec<_> = lines
            .iter()
            .map(|line| (line.kind, line.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            [
                (Kind::Version, "2.1.0"),
                (Kind::Paragraph, "Intro text."),
                (Kind::Section, "New"),
                (
                    Kind::Bullet,
                    "Bold feature with code, wrapped onto a second line."
                ),
                (Kind::Bullet, "Link to the docs."),
            ]
        );
    }

    #[test]
    fn several_versions_newest_first() {
        let lines = lines(SAMPLE, &v("1.4.0"), &v("2.1.0"));
        let versions: Vec<_> = lines
            .iter()
            .filter(|line| line.kind == Kind::Version)
            .map(|line| line.text.as_str())
            .collect();
        assert_eq!(versions, ["2.1.0", "2.0.0"]);
    }

    #[test]
    fn the_shipped_changelog_has_this_version() {
        let current = Version::current();
        let previous = v("0.0.1");
        let lines = since(&previous, &current);
        assert!(lines.iter().any(|line| {
            line.kind == Kind::Version
                && line
                    .text
                    .parse::<Version>()
                    .is_ok_and(|version| version == current)
        }));
    }
}
