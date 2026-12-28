use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use crossbeam_channel::Sender;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const REPO_API: &str = "https://api.github.com/repos/dodiz/musync/releases/latest";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
    pub checksums_url: String,
}

#[derive(Clone, Debug)]
pub enum UpdateEvent {
    UpToDate,
    Available(ReleaseInfo),
    Downloading { received: u64, total: Option<u64> },
    ReadyToInstall(PathBuf),
    Error(String),
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

fn parse_version(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Some((major, minor, patch))
}

fn user_agent() -> String {
    format!("musync/{}", env!("CARGO_PKG_VERSION"))
}

pub fn spawn_check(tx: Sender<UpdateEvent>) {
    std::thread::spawn(move || {
        let result = (|| -> Result<UpdateEvent, String> {
            let mut resp = ureq::get(REPO_API)
                .header("User-Agent", &user_agent())
                .header("Accept", "application/vnd.github+json")
                .call()
                .map_err(|e| format!("Update check failed: {e}"))?;

            let rel: GhRelease = resp
                .body_mut()
                .read_json()
                .map_err(|e| format!("Invalid release data: {e}"))?;

            if rel.draft || rel.prerelease {
                return Ok(UpdateEvent::UpToDate);
            }

            let cur = parse_version(env!("CARGO_PKG_VERSION")).unwrap_or((0, 0, 0));
            let latest = parse_version(&rel.tag_name)
                .ok_or_else(|| format!("Invalid release tag: {}", rel.tag_name))?;

            if latest <= cur {
                return Ok(UpdateEvent::UpToDate);
            }

            let msi = rel
                .assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".msi"))
                .ok_or_else(|| "No Windows .msi installer found in release".to_string())?;

            let sums = rel
                .assets
                .iter()
                .find(|a| a.name == "SHA256SUMS")
                .ok_or_else(|| "Missing SHA256SUMS in release".to_string())?;

            Ok(UpdateEvent::Available(ReleaseInfo {
                tag: rel.tag_name,
                asset_name: msi.name.clone(),
                download_url: msi.browser_download_url.clone(),
                checksums_url: sums.browser_download_url.clone(),
            }))
        })();

        match result {
            Ok(ev) => {
                let _ = tx.send(ev);
            }
            Err(msg) => {
                let _ = tx.send(UpdateEvent::Error(msg));
            }
        }
    });
}

fn parse_expected_hash(sums_text: &str, filename: &str) -> Option<String> {
    for line in sums_text.lines() {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let path = parts.next()?;
        let base = Path::new(path).file_name().and_then(|s| s.to_str());
        if base == Some(filename) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn spawn_download_and_verify(info: ReleaseInfo, tx: Sender<UpdateEvent>) {
    std::thread::spawn(move || {
        let result = (|| -> Result<PathBuf, String> {
            let mut sums_resp = ureq::get(&info.checksums_url)
                .header("User-Agent", &user_agent())
                .call()
                .map_err(|e| format!("Failed to fetch checksums: {e}"))?;
            let sums_text = sums_resp
                .body_mut()
                .read_to_string()
                .map_err(|e| format!("Failed to read checksums: {e}"))?;

            let expected_hash = parse_expected_hash(&sums_text, &info.asset_name)
                .ok_or_else(|| "Installer checksum not found in SHA256SUMS".to_string())?;

            let mut resp = ureq::get(&info.download_url)
                .header("User-Agent", &user_agent())
                .call()
                .map_err(|e| format!("Download failed: {e}"))?;

            let total = resp
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());

            let safe_name = Path::new(&info.asset_name)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("musync-update.msi");
            let dest = std::env::temp_dir().join(safe_name);
            let mut file = std::fs::File::create(&dest)
                .map_err(|e| format!("Cannot create temp file: {e}"))?;

            let mut reader = resp.body_mut().as_reader();
            let mut hasher = Sha256::new();
            let mut buf = [0u8; 32 * 1024];
            let mut received: u64 = 0;

            loop {
                let n = reader.read(&mut buf).map_err(|e| {
                    let _ = std::fs::remove_file(&dest);
                    format!("Download interrupted: {e}")
                })?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n]).map_err(|e| {
                    let _ = std::fs::remove_file(&dest);
                    format!("Write failed: {e}")
                })?;
                hasher.update(&buf[..n]);
                received += n as u64;
                let _ = tx.send(UpdateEvent::Downloading { received, total });
            }
            file.flush().map_err(|e| format!("Flush failed: {e}"))?;
            drop(file);

            let actual_hash = format!("{:x}", hasher.finalize());
            if actual_hash != expected_hash {
                let _ = std::fs::remove_file(&dest);
                return Err("Checksum mismatch — download discarded".to_string());
            }

            Ok(dest)
        })();

        match result {
            Ok(path) => {
                let _ = tx.send(UpdateEvent::ReadyToInstall(path));
            }
            Err(msg) => {
                let _ = tx.send(UpdateEvent::Error(msg));
            }
        }
    });
}

pub fn launch_msi_installer(path: &Path) -> Result<(), String> {
    std::process::Command::new("msiexec")
        .arg("/i")
        .arg(path)
        .arg("/passive")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to launch installer: {e}"))?;
    Ok(())
}
