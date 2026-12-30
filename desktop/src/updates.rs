//! Only release builds with a pinned public key can install updates.
use crate::workspace::Workspace;
use anyhow::{Context as _, Result, ensure};
use gpui_kit::Context;
use reqwest::blocking::Client;
use ring::{digest, signature};
use semver::Version;
use serde::Deserialize;
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::TempDir;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

const REPO: &str = "mijelsma/MQTT-Monitor";
const PLATFORM: &str = std::env::consts::OS;
const MAX_SIZE: u64 = 512 * 1024 * 1024;
pub const VERSION: &str = match option_env!("MQTT_RELEASE_VERSION") {
    Some(v) => v,
    None => "2.0.0-dev.0",
};
const KEY: Option<&str> = option_env!("MQTT_UPDATE_PUBLIC_KEY");

pub fn enabled() -> bool {
    option_env!("MQTT_RELEASE_VERSION").is_some()
        && KEY.is_some_and(|k| k.len() == 64 && hex::decode(k).is_ok())
}

#[derive(Default)]
pub(crate) enum State {
    #[default]
    Idle,
    Checking,
    Current,
    Available(Version),
    Downloading,
    Ready(Version, Staged),
    Failed(String),
}
pub(crate) struct Staged {
    folder: TempDir,
    file: PathBuf,
    #[cfg(windows)]
    hash: String,
}
impl State {
    pub fn available(&self) -> bool {
        matches!(self, Self::Available(_) | Self::Ready(..))
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
}

fn latest(releases: Vec<Release>, current: &Version, beta: bool) -> Option<Version> {
    releases
        .into_iter()
        .filter_map(|release| {
            let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
            if release.draft
                || version.major < 2
                || !version.build.is_empty()
                || &version <= current
                || (!beta && (release.prerelease || !version.pre.is_empty()))
            {
                return None;
            }
            let suffix = if cfg!(windows) {
                "windows-setup.exe"
            } else {
                "macos.dmg"
            };
            let expected = [
                format!("release-{PLATFORM}.json"),
                format!("release-{PLATFORM}.sig"),
                format!("mqtt-monitor-{version}-{suffix}"),
            ];
            expected
                .iter()
                .all(|name| release.assets.iter().any(|a| &a.name == name))
                .then_some(version)
        })
        .max()
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent("MQTT-Monitor-Desktop")
        .https_only(true)
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(240))
        .build()?)
}
fn get(client: &Client, url: &str, max: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    client
        .get(url)
        .timeout(Duration::from_secs(30))
        .send()?
        .error_for_status()?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= max, "Release metadata too large");
    Ok(bytes)
}
fn check(beta: bool) -> Result<Option<Version>> {
    let url = format!("https://api.github.com/repos/{REPO}/releases?per_page=100");
    let releases = serde_json::from_slice(&get(&client()?, &url, 8 * 1024 * 1024)?)?;
    Ok(latest(releases, &Version::parse(VERSION)?, beta))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Descriptor {
    schema_version: u32,
    package_id: String,
    app_name: String,
    version: String,
    platform: String,
    channel: String,
    artifact: Artifact,
}
#[derive(Deserialize)]
struct Artifact {
    url: String,
    kind: String,
    length: u64,
    sha256: String,
}

fn release_url(version: &Version) -> String {
    format!("https://github.com/{REPO}/releases/download/v{version}")
}
fn verify_descriptor(version: &Version, bytes: &[u8], sig: &[u8], key: &[u8]) -> Result<Artifact> {
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(bytes, sig)
        .map_err(|_| anyhow::anyhow!("Invalid update signature"))?;
    let data: Descriptor = serde_json::from_slice(bytes)?;
    let (id, app, kind, suffix) = if cfg!(windows) {
        (
            "mqtt_monitor",
            "MQTT Monitor",
            "innoInstaller",
            "windows-setup.exe",
        )
    } else {
        (
            "com.micheljelsma.mqttmonitor",
            "MQTT Monitor.app",
            "dmg",
            "macos.dmg",
        )
    };
    ensure!(
        data.schema_version == 3
            && data.version == version.to_string()
            && data.platform == PLATFORM
            && data.package_id == id
            && data.app_name == app
            && data.channel
                == if version.pre.is_empty() {
                    "stable"
                } else {
                    "beta"
                },
        "Unexpected release identity"
    );
    let artifact = data.artifact;
    ensure!(
        artifact.kind == kind
            && artifact.url == format!("{}/mqtt-monitor-{version}-{suffix}", release_url(version)),
        "Unexpected update file"
    );
    ensure!(
        (1..=MAX_SIZE).contains(&artifact.length) && artifact.sha256.len() == 64,
        "Invalid package metadata"
    );
    Ok(artifact)
}

fn copy_verified(
    source: impl Read,
    mut destination: impl Write,
    artifact: &Artifact,
) -> Result<()> {
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut source = source.take(artifact.length + 1);
    let mut buffer = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        hash.update(&buffer[..n]);
        destination.write_all(&buffer[..n])?;
    }
    ensure!(
        total == artifact.length && hex::encode(hash.finish()) == artifact.sha256,
        "Update size or checksum mismatch"
    );
    Ok(())
}

fn download(version: Version) -> Result<Staged> {
    ensure!(
        enabled() && version > Version::parse(VERSION)?,
        "Update unavailable"
    );
    let key = hex::decode(KEY.context("Missing release key")?)?;
    let client = client()?;
    let base = format!("{}/release-{PLATFORM}", release_url(&version));
    let bytes = get(&client, &format!("{base}.json"), 32768)?;
    let signature = get(&client, &format!("{base}.sig"), 64)?;
    let artifact = verify_descriptor(&version, &bytes, &signature, &key)?;
    let response = client.get(&artifact.url).send()?.error_for_status()?;
    let folder = tempfile::tempdir()?;
    let file = folder.path().join(if cfg!(windows) {
        "update.exe"
    } else {
        "update.dmg"
    });
    let mut output = std::fs::File::create_new(&file)?;
    copy_verified(response, &mut output, &artifact)?;
    output.sync_all()?;
    drop(output);
    #[cfg(target_os = "macos")]
    return macos::prepare(&file, &version);
    #[cfg(windows)]
    Ok(Staged {
        folder,
        file,
        hash: artifact.sha256,
    })
}

impl Workspace {
    pub(crate) fn check_updates(&mut self, cx: &mut Context<Self>) {
        if !enabled() || matches!(self.update_state, State::Checking | State::Downloading) {
            return;
        }
        self.update_state = State::Checking;
        let beta = self.preferences.beta_updates;
        let task = cx.background_executor().spawn(async move { check(beta) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.update_state = match result {
                    Ok(Some(version)) => State::Available(version),
                    Ok(None) => State::Current,
                    Err(error) => State::Failed(error.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn download_update(&mut self, cx: &mut Context<Self>) {
        let State::Available(version) = &self.update_state else {
            return;
        };
        let version = version.clone();
        let target = version.clone();
        self.update_state = State::Downloading;
        let task = cx
            .background_executor()
            .spawn(async move { download(target) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.update_state = match result {
                    Ok(staged) => State::Ready(version, staged),
                    Err(error) => State::Failed(error.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn install_update(&mut self, cx: &mut Context<Self>) {
        let State::Ready(_, staged) = std::mem::take(&mut self.update_state) else {
            return;
        };
        #[cfg(target_os = "macos")]
        let result = macos::install(staged);
        #[cfg(windows)]
        let result = windows::install(staged);
        match result {
            Ok(()) => cx.quit(),
            Err(error) => {
                self.update_state = State::Failed(error.to_string());
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn release(version: &str) -> Release {
        let suffix = if cfg!(windows) {
            "windows-setup.exe"
        } else {
            "macos.dmg"
        };
        Release {
            tag_name: format!("v{version}"),
            draft: false,
            prerelease: version.contains('-'),
            assets: vec![
                Asset {
                    name: format!("release-{PLATFORM}.json"),
                },
                Asset {
                    name: format!("release-{PLATFORM}.sig"),
                },
                Asset {
                    name: format!("mqtt-monitor-{version}-{suffix}"),
                },
            ],
        }
    }

    #[test]
    fn only_complete_newer_releases_on_the_selected_channel() {
        let candidates = || {
            let mut draft = release("4.0.0");
            draft.draft = true;
            let mut incomplete = release("5.0.0");
            incomplete.assets.remove(1);
            vec![
                release("2.0.1"),
                release("2.0.9"),
                release("2.0.10"),
                release("3.0.0-beta.2"),
                draft,
                incomplete,
            ]
        };
        let current = Version::new(2, 0, 1);
        assert_eq!(
            latest(candidates(), &current, false),
            Some(Version::new(2, 0, 10))
        );
        assert_eq!(
            latest(candidates(), &current, true).unwrap().to_string(),
            "3.0.0-beta.2"
        );
        assert_eq!(latest(candidates(), &Version::new(3, 0, 0), true), None);
    }

    #[test]
    fn signed_package_must_match_expected_target_version_length_and_digest() {
        let version = Version::new(2, 0, 1);
        let (id, app, kind, suffix) = if cfg!(windows) {
            (
                "mqtt_monitor",
                "MQTT Monitor",
                "innoInstaller",
                "windows-setup.exe",
            )
        } else {
            (
                "com.micheljelsma.mqttmonitor",
                "MQTT Monitor.app",
                "dmg",
                "macos.dmg",
            )
        };
        let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let package = b"test payload";
        let mut data = serde_json::json!({"schemaVersion":3,"platform":PLATFORM,"version":"2.0.1","packageId":id,"appName":app,"channel":"stable",
            "artifact":{"length":package.len(),"kind":kind,"url":format!("{}/mqtt-monitor-2.0.1-{suffix}",release_url(&version)),
            "sha256":hex::encode(digest::digest(&digest::SHA256,package))}});
        let bytes = serde_json::to_vec(&data).unwrap();
        let pk = key.public_key().as_ref();
        let sig = key.sign(&bytes);
        let artifact = verify_descriptor(&version, &bytes, sig.as_ref(), pk).unwrap();
        let mut output = Vec::new();
        copy_verified(package.as_slice(), &mut output, &artifact).unwrap();
        assert_eq!(output, package);
        for bad in [b"bad".as_slice(), b"test payload!", b"Test payload"] {
            assert!(copy_verified(bad, std::io::sink(), &artifact).is_err());
        }
        assert!(verify_descriptor(&Version::new(2, 0, 2), &bytes, sig.as_ref(), pk).is_err());
        assert!(verify_descriptor(&version, &bytes, &[0; 64], pk).is_err());
        data["artifact"]["url"] = "https://example.com/file".into();
        let wrong = serde_json::to_vec(&data).unwrap();
        assert!(verify_descriptor(&version, &wrong, key.sign(&wrong).as_ref(), pk).is_err());
    }

    #[test]
    fn github_client_initializes_without_network() {
        client().unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn app_swap_is_reversible() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("MQTT Monitor.app");
        let b = dir.path().join("Staged.app");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        std::fs::write(a.join("old"), b"1").unwrap();
        macos::swap(&a, &b).unwrap();
        assert!(b.join("old").exists());
        macos::swap(&a, &b).unwrap();
        assert!(a.join("old").exists());
    }
}
