//! Ручная проверка версии. Ссылки из ответа GitHub не открываем.

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use semver::Version;
use serde_json::Value;
use ureq::config::IpFamily;

use crate::{i18n::tr, net};

pub const RELEASES: &str = "https://github.com/qqqflame/netpulse-desktop/releases";
const API: &str = "https://api.github.com/repos/qqqflame/netpulse-desktop/releases";

/// Open only the compiled-in repository, never a URL returned by the API.
#[cfg(windows)]
pub fn open_releases() -> bool {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let url: Vec<u16> = RELEASES.encode_utf16().chain([0]).collect();
    // SAFETY: nul-terminated URL lives for the duration of the call. No shell arguments.
    let result = unsafe {
        ShellExecuteW(null_mut(), windows_sys::w!("open"), url.as_ptr(), null(), null(), SW_SHOWNORMAL)
    };
    result as isize > 32
}

#[cfg(not(windows))]
pub fn open_releases() -> bool {
    let opener = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
    std::process::Command::new(opener).arg(RELEASES).status().is_ok_and(|s| s.success())
}

pub fn check() -> Receiver<Result<Option<String>, String>> {
    let (tx, rx) = mpsc::channel();
    let result = tx.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("netpulse-updates".into())
        .spawn(move || {
            let _ = result.send(fetch());
        })
    {
        let _ = tx.send(Err(e.to_string()));
    }
    rx
}

fn fetch() -> Result<Option<String>, String> {
    let current = Version::parse(env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())?;
    let timeout = Duration::from_secs(15);
    let started = Instant::now();
    let agent = net::agent(IpFamily::Any, Some(timeout));
    let mut best = None;
    for page in 1..=10 {
        let remaining = timeout
            .checked_sub(started.elapsed())
            .ok_or_else(|| tr("Время ожидания истекло", "Request timed out"))?;
        let mut response = agent
            .get(API)
            .query("per_page", "100")
            .query("page", page.to_string())
            .header("Accept", "application/vnd.github+json")
            .config()
            .https_only(true)
            .max_redirects(0)
            .timeout_global(Some(remaining))
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(format!("GitHub: HTTP {}", response.status()));
        }
        // Link сообщает только о наличии следующей страницы, URL строим сами.
        let more = response
            .headers()
            .get("link")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|link| link.contains("rel=\"next\""));
        let bytes = response
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        select(&current, &bytes, &mut best)?;
        if !more {
            return Ok(best.map(|v: Version| v.to_string()));
        }
    }
    Err(tr("Слишком много страниц релизов", "Too many release pages").into())
}

fn select(current: &Version, bytes: &[u8], best: &mut Option<Version>) -> Result<(), String> {
    let invalid = tr(
        "Неизвестный формат ответа GitHub",
        "Invalid GitHub response",
    );
    let releases: Vec<Value> = serde_json::from_slice(bytes).map_err(|_| invalid)?;
    let stable = current.pre.is_empty();
    for release in releases {
        if release["draft"].as_bool().ok_or(invalid)? {
            continue;
        }
        if release["prerelease"].as_bool().ok_or(invalid)? && stable {
            continue;
        }
        let tag = release["tag_name"].as_str().ok_or(invalid)?;
        let Ok(version) = Version::parse(tag.strip_prefix('v').unwrap_or(tag)) else {
            continue;
        };
        if stable && !version.pre.is_empty() {
            continue;
        }
        // В SemVer суффикс +build не влияет на старшинство.
        if version
            .cmp_precedence(best.as_ref().unwrap_or(current))
            .is_gt()
        {
            *best = Some(version);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn latest(current: &str, json: &str) -> Result<Option<String>, String> {
        let mut best = None;
        select(
            &Version::parse(current).unwrap(),
            json.as_bytes(),
            &mut best,
        )?;
        Ok(best.map(|v| v.to_string()))
    }

    #[test]
    fn stable_uses_semver_not_order_and_skips_both_kinds_of_prerelease() {
        let json = r#"[
            {"tag_name":"v1.9.0", "draft":false, "prerelease":false},
            {"tag_name":"v9.0.0", "draft":true, "prerelease":false},
            {"tag_name":"v2.0.0-beta.1", "draft":false, "prerelease":false},
            {"tag_name":"v2.0.0", "draft":false, "prerelease":true},
            {"tag_name":"1.10.0", "draft":false, "prerelease":false},
            {"tag_name":"nightly", "draft":false, "prerelease":false}
        ]"#;
        assert_eq!(latest("1.0.0", json).unwrap().as_deref(), Some("1.10.0"));
        assert_eq!(latest("1.10.0", json).unwrap(), None);
        assert_eq!(
            latest("1.10.0-beta.2", json).unwrap().as_deref(),
            Some("2.0.0")
        );
    }

    #[test]
    fn beta_accepts_newer_betas_and_the_final_version() {
        let beta = r#"[{"tag_name":"v1.2.3-beta.10", "draft":false, "prerelease":true}]"#;
        assert_eq!(
            latest("1.2.3-beta.2", beta).unwrap().as_deref(),
            Some("1.2.3-beta.10")
        );
        assert_eq!(latest("1.2.3-beta.10", beta).unwrap(), None);
        let final_release = r#"[{"tag_name":"v1.2.3", "draft":false, "prerelease":false}]"#;
        assert_eq!(
            latest("1.2.3-beta.10", final_release).unwrap().as_deref(),
            Some("1.2.3")
        );
    }

    #[test]
    fn build_metadata_is_not_an_update_and_invalid_responses_are_not_success() {
        let json = r#"[{"tag_name":"v1.2.3+xyz", "draft":false, "prerelease":false}]"#;
        assert_eq!(latest("1.2.3+abc", json).unwrap(), None);
        assert_eq!(latest("1.2.3", "[]").unwrap(), None);
        assert!(latest("1.2.3", r#"{"message":"rate limit"}"#).is_err());
        assert!(latest("1.2.3", "<html>").is_err());
        assert!(latest("1.2.3", r#"[{"tag_name":"v9.9.9"}]"#).is_err());
    }
}
