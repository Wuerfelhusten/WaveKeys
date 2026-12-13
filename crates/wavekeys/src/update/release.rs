// Copyright (c) Modding Forge

//! Picks the update from the GitHub release list.

use super::version::Version;
use serde::Deserialize;

/// GitHub API endpoint with the newest releases first.
pub const RELEASES_URL: &str =
    "https://api.github.com/repos/Wuerfelhusten/WaveKeys/releases?per_page=30";

/// A release newer than the running version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// Release page on GitHub.
    pub page: String,
    /// `None` for releases without installer; they can only be opened on GitHub.
    pub installer: Option<Installer>,
}

/// The setup program of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installer {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// SHA-256 in lowercase hex, from the asset digest GitHub computes.
    pub sha256: Option<String>,
    /// The `<installer>.sha256` file, used when GitHub reports no digest.
    pub checksum_url: Option<String>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// The newest release in the GitHub API response `json` that is newer than
/// `current`. Pre-releases count only while a pre-release is running, so a
/// tester on `2.0.0-rc.1` gets `rc.2` and `2.0.0`, everyone else only final
/// versions. Tags that are not versions are skipped.
pub fn newest(json: &str, current: &Version) -> serde_json::Result<Option<Release>> {
    let releases: Vec<ApiRelease> = serde_json::from_str(json)?;
    let newest = releases
        .into_iter()
        .filter(|release| !release.draft)
        .filter_map(|release| Some((release.tag_name.parse::<Version>().ok()?, release)))
        .filter(|(version, _)| current.is_prerelease() || !version.is_prerelease())
        .filter(|(version, _)| version > current)
        .max_by(|(a, _), (b, _)| a.cmp(b));
    Ok(newest.map(|(version, release)| Release {
        version,
        page: release.html_url,
        installer: installer(&release.assets),
    }))
}

fn installer(assets: &[ApiAsset]) -> Option<Installer> {
    let setup = assets
        .iter()
        .find(|asset| asset.name.to_ascii_lowercase().ends_with("-setup.exe"))?;
    let checksum_name = format!("{}.sha256", setup.name);
    Some(Installer {
        name: setup.name.clone(),
        url: setup.browser_download_url.clone(),
        size: setup.size,
        sha256: setup
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .map(str::to_ascii_lowercase),
        checksum_url: assets
            .iter()
            .find(|asset| asset.name.eq_ignore_ascii_case(&checksum_name))
            .map(|asset| asset.browser_download_url.clone()),
    })
}

/// The hash in a `sha256sum`-style line: `<hex>  <file name>`.
pub fn parse_checksum(text: &str) -> Option<String> {
    let hash = text.split_whitespace().next()?;
    (hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| hash.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, draft: bool) -> String {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"https://example.invalid/{tag}","draft":{draft},
                "assets":[
                  {{"name":"WaveKeys-{tag}-setup.exe","browser_download_url":"https://example.invalid/{tag}/setup.exe",
                    "size":7000000,"digest":"sha256:ABCDEF"}},
                  {{"name":"WaveKeys-{tag}-setup.exe.sha256","browser_download_url":"https://example.invalid/{tag}/setup.exe.sha256","size":97}}
                ]}}"#
        )
    }

    fn list(entries: &[(&str, bool)]) -> String {
        let items: Vec<String> = entries.iter().map(|(t, d)| release(t, *d)).collect();
        format!("[{}]", items.join(","))
    }

    fn newest_for(current: &str, entries: &[(&str, bool)]) -> Option<String> {
        newest(&list(entries), &current.parse().unwrap())
            .unwrap()
            .map(|release| release.version.to_string())
    }

    #[test]
    fn stable_users_get_only_final_versions() {
        let entries = [("v2.1.0-rc.1", false), ("v2.0.1", false), ("v2.0.0", false)];
        assert_eq!(newest_for("2.0.0", &entries).as_deref(), Some("2.0.1"));
    }

    #[test]
    fn testers_get_prereleases_and_finals() {
        let entries = [("v2.0.0-rc.2", false), ("v2.0.0-rc.1", false)];
        assert_eq!(
            newest_for("2.0.0-rc.1", &entries).as_deref(),
            Some("2.0.0-rc.2")
        );
        let entries = [("v2.0.0", false), ("v2.0.0-rc.2", false)];
        assert_eq!(newest_for("2.0.0-rc.1", &entries).as_deref(), Some("2.0.0"));
    }

    #[test]
    fn nothing_newer_or_only_drafts() {
        assert_eq!(
            newest_for("2.0.0", &[("v2.0.0", false), ("v1.4.0", false)]),
            None
        );
        assert_eq!(newest_for("2.0.0", &[("v2.1.0", true)]), None);
        assert_eq!(newest_for("2.0.0", &[("nightly", false)]), None);
    }

    #[test]
    fn installer_and_checksums_are_found() {
        let found = newest(&list(&[("v2.1.0", false)]), &"2.0.0".parse().unwrap())
            .unwrap()
            .unwrap();
        let installer = found.installer.unwrap();
        assert_eq!(installer.name, "WaveKeys-v2.1.0-setup.exe");
        assert_eq!(installer.sha256.as_deref(), Some("abcdef"));
        assert_eq!(
            installer.checksum_url.as_deref(),
            Some("https://example.invalid/v2.1.0/setup.exe.sha256")
        );
    }

    #[test]
    fn release_without_installer_has_none() {
        let json = r#"[{"tag_name":"v2.1.0","html_url":"https://example.invalid","assets":[
            {"name":"WaveKeys-v2.1.0-windows-x64.zip","browser_download_url":"https://example.invalid/zip"}]}]"#;
        let found = newest(json, &"2.0.0".parse().unwrap()).unwrap().unwrap();
        assert_eq!(found.installer, None);
    }

    #[test]
    fn checksum_lines() {
        let hash = "a".repeat(64);
        assert_eq!(parse_checksum(&format!("{hash}  file.exe\n")), Some(hash));
        assert_eq!(parse_checksum("not a hash"), None);
    }
}
