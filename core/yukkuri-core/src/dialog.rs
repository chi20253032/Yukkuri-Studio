//! Native file dialogs (Windows 10/11 Common Item Dialog via `rfd`).
//! Other platforms return `Err` so the UI falls back to its own picker.

#[allow(unused_imports)]
use serde_json::{json, Value};

/// `cmd`: {"mode":"open"|"save"|"folder", "title":..., "extensions":[...], "default_name":...}
pub fn pick(cmd: &Value) -> Result<Value, String> {
    #[cfg(windows)]
    {
        let title = cmd["title"].as_str().unwrap_or("ファイルを選択");
        let exts: Vec<String> = cmd["extensions"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        let mut d = rfd::FileDialog::new().set_title(title);
        if !exts.is_empty() {
            let refs: Vec<&str> = exts.iter().map(|s| s.as_str()).collect();
            d = d.add_filter(&format!("対応ファイル ({})", exts.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";")), &refs);
            d = d.add_filter("すべてのファイル", &["*"]);
        }
        if let Some(dir) = cmd["dir"].as_str() {
            d = d.set_directory(dir);
        }
        let r = match cmd["mode"].as_str().unwrap_or("open") {
            "save" => {
                if let Some(n) = cmd["default_name"].as_str() {
                    d = d.set_file_name(n);
                }
                d.save_file()
            }
            "folder" => d.pick_folder(),
            _ => d.pick_file(),
        };
        Ok(json!({"path": r.map(|p| p.to_string_lossy().to_string())}))
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
        Err("native dialog not available".into())
    }
}
