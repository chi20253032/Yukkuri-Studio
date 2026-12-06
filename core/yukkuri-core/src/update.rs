//! Update check against the GitHub releases of the project.

use serde::Serialize;

pub const REPO: &str = "chi20253032/Yukkuri-Studio";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub available: bool,
    pub notes: String,
    pub url: String,
    /// Download for this platform (Setup.exe on Windows, APK on Android).
    pub asset: Option<String>,
}

/// "1.10.2" > "1.9.0"; non-numeric parts compare as 0.
pub fn newer(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> { s.trim().trim_start_matches('v').split(['.', '-']).map(|x| x.parse().unwrap_or(0)).collect() };
    let (a, b) = (parse(latest), parse(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

pub fn from_release(json: &serde_json::Value, current: &str, platform: &str) -> Option<UpdateInfo> {
    let tag = json["tag_name"].as_str()?;
    let latest = tag.trim_start_matches('v').to_string();
    let want = if platform == "android" { ".apk" } else { ".exe" };
    let asset = json["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str().is_some_and(|n| n.ends_with(want)))).and_then(|x| x["browser_download_url"].as_str()).map(String::from);
    Some(UpdateInfo {
        current: current.into(),
        available: newer(&latest, current),
        latest,
        notes: json["body"].as_str().unwrap_or_default().chars().take(4000).collect(),
        url: json["html_url"].as_str().unwrap_or_default().into(),
        asset,
    })
}

pub fn check(current: &str, platform: &str) -> Result<UpdateInfo, String> {
    let v: serde_json::Value = ureq::get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .set("User-Agent", "YukkuriStudio-update-check")
        .set("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(10))
        .call()
        .map_err(|e| format!("更新を確認できませんでした: {e}"))?
        .into_json()
        .map_err(|e| e.to_string())?;
    from_release(&v, current, platform).ok_or_else(|| "リリース情報を読めませんでした".into())
}

/// Download the installer to `dest` (Windows setup is then started by the app).
pub fn download(url: &str, dest: &str, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    if !url.starts_with(&format!("https://github.com/{REPO}/")) {
        return Err("不正なダウンロード先です".into());
    }
    let r = ureq::get(url).set("User-Agent", "YukkuriStudio-update").timeout(std::time::Duration::from_secs(600)).call().map_err(|e| e.to_string())?;
    let total: u64 = r.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut rd = r.into_reader();
    let tmp = format!("{dest}.part");
    let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = std::io::Read::read(&mut rd, &mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut f, &buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        progress(done, total);
    }
    drop(f);
    if total > 0 && done != total {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("ダウンロードが途中で切れました（{done} / {total} バイト）"));
    }
    // Windows: rename fails when the target exists (e.g. a previous update attempt)
    if std::path::Path::new(dest).exists() {
        std::fs::remove_file(dest).map_err(|e| format!("前回のインストーラーを削除できません: {e}"))?;
    }
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(newer("2.0.0", "1.2.0"));
        assert!(newer("v1.10.0", "1.9.9"));
        assert!(!newer("1.2.0", "1.2.0"));
        assert!(!newer("1.1.9", "1.2"));
    }

    #[test]
    fn picks_platform_asset() {
        let j = serde_json::json!({
            "tag_name": "v2.0.0", "body": "notes", "html_url": "https://github.com/x",
            "assets": [{"name": "a.apk", "browser_download_url": "u-apk"}, {"name": "YukkuriStudio-Setup-2.0.0.exe", "browser_download_url": "u-exe"}]
        });
        let w = from_release(&j, "1.2.0", "windows").unwrap();
        assert!(w.available);
        assert_eq!(w.asset.as_deref(), Some("u-exe"));
        assert_eq!(from_release(&j, "2.0.0", "android").unwrap().asset.as_deref(), Some("u-apk"));
        assert!(!from_release(&j, "2.0.0", "android").unwrap().available);
    }
}
