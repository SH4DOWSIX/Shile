//! Newer versions of Shile (Phase 7 task 7): where they're published, reading what's said about the
//! newest one, and whether it's newer than this one. Nothing here goes online: `platform::web` does,
//! only after the user asks (safety rule S7).
//!
//! Versions are releases on Shile's GitHub page, tagged `v1.2.3`, with the installer from
//! `installer/package.ps1` attached. From GitHub's answer only the version, what changed (as plain
//! words), and the installer's size and fingerprint are used; every address is made here, so an answer can't point elsewhere.

use std::fmt;

use serde::Deserialize;

use crate::whats_new::{self, Line};

/// Shile's page, where versions are published.
const PAGE: &str = "https://github.com/SH4DOWSIX/shile";
/// Where GitHub says what the newest version is (never a draft or a trial version).
const NEWEST: &str = "https://api.github.com/repos/SH4DOWSIX/shile/releases/latest";

/// The most an installer may weigh: more is not Shile's.
const MAX_INSTALLER: u64 = 500 * 1024 * 1024;

/// A version's number, like 1.2.3.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);

impl Version {
    /// Reads exactly three numbers with dots between.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            part.parse().ok().filter(|_| digits)
        });
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Where versions are published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// Asked for the newest version.
    pub newest: String,
    page: String,
}

impl Source {
    /// Shile's GitHub page.
    pub fn github() -> Self {
        Self {
            newest: NEWEST.to_owned(),
            page: PAGE.to_owned(),
        }
    }

    /// A pretend page at `address`, for trying updates out (debug builds only).
    #[cfg(debug_assertions)]
    pub fn pretend(address: &str) -> Self {
        Self {
            newest: format!("{address}/newest"),
            page: address.to_owned(),
        }
    }

    /// The web page about `version`.
    pub fn about(&self, version: Version) -> String {
        format!("{}/releases/tag/v{version}", self.page)
    }

    /// The installer of `version`.
    pub fn installer(&self, version: Version) -> String {
        let name = installer_name(version);
        format!("{}/releases/download/v{version}/{name}", self.page)
    }
}

/// The installer's name on GitHub, which puts dots for the spaces in the name `package.ps1` gives.
fn installer_name(version: Version) -> String {
    format!("Shile.{version}.Setup.exe")
}

/// A version's installer, as it must arrive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installer {
    pub size: u64,
    /// Its SHA-256, as 64 lowercase hex digits.
    pub sha256: String,
}

/// The newest version published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// What changed, if it says.
    pub changes: Vec<Line>,
    /// `None` if there's none Shile could check after downloading.
    pub installer: Option<Installer>,
}

#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    /// `sha256:` and the digits, worked out by GitHub when the file was put there.
    digest: Option<String>,
}

impl Release {
    /// Reads GitHub's answer. `None` if it isn't one, or its tag isn't a version of Shile.
    pub fn read(answer: &[u8]) -> Option<Self> {
        let answer: Answer = serde_json::from_slice(answer).ok()?;
        let version = Version::parse(answer.tag_name.strip_prefix('v')?)?;
        let name = installer_name(version);
        let installer = answer
            .assets
            .into_iter()
            .find(|asset| asset.name == name)
            .and_then(|asset| {
                let sha256 = asset.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
                let proper = sha256.len() == 64
                    && sha256.bytes().all(|b| b.is_ascii_hexdigit())
                    && (1..=MAX_INSTALLER).contains(&asset.size);
                proper.then_some(Installer {
                    size: asset.size,
                    sha256,
                })
            });
        Some(Self {
            version,
            changes: whats_new::read(answer.body.as_deref().unwrap_or_default()),
            installer,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).expect("a version")
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(version("0.10.0") > version("0.9.9"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert_eq!(version("1.2.3").to_string(), "1.2.3");
        for wrong in [
            "", "1", "1.2", "1.2.3.4", "1.2.x", "+1.2.3", "1..3", "v1.2.3",
        ] {
            assert_eq!(Version::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn this_shile_has_a_version_that_can_be_compared() {
        assert!(Version::parse(env!("CARGO_PKG_VERSION")).is_some());
    }

    fn answer(tag: &str, name: &str, size: u64, digest: &str) -> Vec<u8> {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"https://elsewhere.example",
                "body":"- Faster","assets":[
                {{"name":"Shile.0.2.0.Portable.zip","size":5,"digest":null}},
                {{"name":"{name}","size":{size},"digest":{digest},
                  "browser_download_url":"https://elsewhere.example/x.exe"}}]}}"#
        )
        .into_bytes()
    }

    #[test]
    fn a_release_and_its_installer_are_read() {
        let digits = "AB".repeat(32);
        let digest = format!("\"sha256:{digits}\"");
        let read = Release::read(&answer("v0.2.0", "Shile.0.2.0.Setup.exe", 9, &digest));
        assert_eq!(
            read,
            Some(Release {
                version: version("0.2.0"),
                changes: vec![Line::Point("Faster".to_owned())],
                installer: Some(Installer {
                    size: 9,
                    sha256: "ab".repeat(32),
                }),
            })
        );
    }

    #[test]
    fn an_installer_that_could_not_be_checked_is_not_offered() {
        let good = format!("\"sha256:{}\"", "ab".repeat(32));
        let name = "Shile.0.2.0.Setup.exe";
        for (name, size, digest) in [
            (name, 9, "null"),
            (name, 9, "\"sha256:abc\""),
            (name, 9, "\"md5:abc\""),
            (name, 0, good.as_str()),
            (name, MAX_INSTALLER + 1, good.as_str()),
            ("Other.exe", 9, good.as_str()),
            ("Shile.0.1.0.Setup.exe", 9, good.as_str()),
        ] {
            let read = Release::read(&answer("v0.2.0", name, size, digest)).expect("a release");
            assert_eq!(read.installer, None, "{name} {size} {digest}");
        }
    }

    #[test]
    fn other_answers_are_refused() {
        assert_eq!(Release::read(b"<html>"), None);
        assert_eq!(Release::read(b"{}"), None);
        assert_eq!(Release::read(&answer("phase-7", "x", 1, "null")), None);
        assert_eq!(Release::read(&answer("v0.2.0/../x", "x", 1, "null")), None);
    }

    #[test]
    fn every_address_is_on_shiles_own_page() {
        let source = Source::github();
        let version = version("0.2.0");
        assert_eq!(
            source.installer(version),
            "https://github.com/SH4DOWSIX/shile/releases/download/v0.2.0/Shile.0.2.0.Setup.exe"
        );
        assert_eq!(
            source.about(version),
            "https://github.com/SH4DOWSIX/shile/releases/tag/v0.2.0"
        );
    }
}
