//! Steam achievement photos: resolves the official Steam CDN image for an
//! achievement, caches it under %APPDATA%\Sager, and decodes it for the
//! in-game popup and the glass window. No Steam API key is needed: the public
//! Steam community achievements page carries the icon URLs.

use crate::config::get_config_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

static SCHEMA_FETCH_LOCK: Mutex<()> = Mutex::new(());

const STEAM_ICON_CDN: &str = "https://shared.fastly.steamstatic.com/community_assets/images/apps";
const STEAM_PUBLIC_CDN: &str =
    "https://cdn.akamai.steamstatic.com/steamcommunity/public/images/apps";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SteamDef {
    pub api_name: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub icon_achieved: String,
    #[serde(default)]
    pub icon_unachieved: String,
}

pub fn icons_dir() -> PathBuf {
    get_config_dir().join("achievement_icons")
}

fn schema_dir() -> PathBuf {
    get_config_dir().join("steam_cache")
}

fn schema_path(app_id: &str) -> PathBuf {
    schema_dir().join(format!("{}.json", safe_name(app_id)))
}

/// Only allow plain file names for AppIDs and icon names.
fn safe_name(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || *c == '.')
        .collect()
}

pub fn icon_url(app_id: &str, icon_file: &str) -> String {
    if icon_file.starts_with("http://") || icon_file.starts_with("https://") {
        return icon_file.to_string();
    }
    let clean = icon_file.replace('\\', "/");
    let file = clean.rsplit('/').next().unwrap_or(&clean);
    format!("{STEAM_ICON_CDN}/{}/{}", safe_name(app_id), safe_name(file))
}

fn alt_icon_url(app_id: &str, icon_file: &str) -> String {
    let clean = icon_file.replace('\\', "/");
    let file = clean.rsplit('/').next().unwrap_or(&clean);
    format!(
        "{STEAM_PUBLIC_CDN}/{}/{}",
        safe_name(app_id),
        safe_name(file)
    )
}

/// Loads the cached Steam achievement definitions for an AppID (no network).
pub fn load_cached_schema(app_id: &str) -> Vec<SteamDef> {
    let path = schema_path(app_id);
    if !path.exists() {
        return Vec::new();
    }
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<SteamDef>>(&s).ok())
        .unwrap_or_default()
}

/// Downloads the public Steam achievements page and caches its definitions.
pub fn fetch_schema(app_id: &str) -> Vec<SteamDef> {
    let app_id = safe_name(app_id);
    if app_id.is_empty() {
        return Vec::new();
    }
    let cached = load_cached_schema(&app_id);
    if !cached.is_empty() {
        return cached;
    }
    // Several achievements from the same game can arrive together. Serialize
    // schema fetches and re-check the cache so Steam gets one page request.
    let _guard = SCHEMA_FETCH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cached = load_cached_schema(&app_id);
    if !cached.is_empty() {
        return cached;
    }
    let url = format!(
        "https://steamcommunity.com/stats/{}/achievements/?l=english",
        app_id
    );
    let Some(html) = http_get_text(&url) else {
        return Vec::new();
    };
    let defs = parse_steam_page(&html);
    if !defs.is_empty() {
        let _ = fs::create_dir_all(schema_dir());
        if let Ok(json) = serde_json::to_string_pretty(&defs) {
            let _ = fs::write(schema_path(&app_id), json);
        }
    }
    defs
}

/// Steam embeds its achievement list in a React Query JSON blob with escaped
/// quotes. Unescape and pick out each object that has an `icon_achieved`.
pub fn parse_steam_page(html: &str) -> Vec<SteamDef> {
    let unescaped = html.replace(r#"\""#, "\"").replace(r#"\\"#, "\\");
    let mut defs = Vec::new();
    let bytes = unescaped.as_bytes();
    let mut search = 0usize;

    while let Some(rel) = unescaped[search..].find("\"icon_achieved\"") {
        let pos = search + rel;
        // Find the opening brace of this achievement object.
        let Some(start) = unescaped[..pos].rfind('{') else {
            search = pos + 15;
            continue;
        };
        // Find the matching closing brace, respecting quoted strings.
        let mut depth = 0i32;
        let mut in_str = false;
        let mut escaped = false;
        let mut end = None;
        for (i, &b) in bytes[start..].iter().enumerate() {
            if escaped {
                escaped = false;
                continue;
            }
            match b {
                b'\\' if in_str => escaped = true,
                b'"' => in_str = !in_str,
                b'{' if !in_str => depth += 1,
                b'}' if !in_str => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(start + i + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end else {
            search = pos + 15;
            continue;
        };
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&unescaped[start..end]) {
            let str_field = |key: &str| {
                v.get(key)
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let icon = str_field("icon_achieved");
            if !icon.is_empty() {
                defs.push(SteamDef {
                    api_name: str_field("api_name"),
                    name: str_field("name"),
                    description: str_field("description"),
                    icon_achieved: icon,
                    icon_unachieved: str_field("icon_unachieved"),
                });
            }
        }
        search = end;
    }

    if defs.is_empty() {
        defs = parse_classic_steam_html(html);
    }
    defs
}

/// Fallback parser for Steam's classic global achievements HTML layout.
fn parse_classic_steam_html(html: &str) -> Vec<SteamDef> {
    let mut defs = Vec::new();
    let mut search = 0usize;
    while let Some(rel) = html[search..].find("achieveRow") {
        let row_start = search + rel;
        let next_row = html[row_start + 10..]
            .find("achieveRow")
            .map(|r| row_start + 10 + r)
            .unwrap_or_else(|| (row_start + 4096).min(html.len()));
        let chunk = &html[row_start..next_row];

        let icon = extract_attr(chunk, "<img", "src")
            .unwrap_or_default()
            .trim()
            .to_string();
        let name = extract_tag_text(chunk, "<h3>", "</h3>")
            .map(strip_html)
            .unwrap_or_default();
        let desc = extract_tag_text(chunk, "<h5>", "</h5>")
            .map(strip_html)
            .unwrap_or_default();

        if !icon.is_empty() && !name.is_empty() && icon.contains("/images/apps/") {
            let file = icon.rsplit('/').next().unwrap_or(&icon).to_string();
            defs.push(SteamDef {
                api_name: name.clone(),
                name,
                description: desc,
                icon_achieved: file,
                icon_unachieved: String::new(),
            });
        }
        search = next_row;
    }
    defs
}

fn extract_attr(chunk: &str, tag: &str, attr: &str) -> Option<String> {
    let tag_pos = chunk.find(tag)?;
    let rest = &chunk[tag_pos..];
    let needle = format!("{attr}=\"");
    let attr_pos = rest.find(&needle)? + needle.len();
    let after = &rest[attr_pos..];
    let end = after.find('"')?;
    Some(after[..end].to_string())
}

fn extract_tag_text<'a>(chunk: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = chunk.find(open)? + open.len();
    let end = chunk[start..].find(close)? + start;
    Some(&chunk[start..end])
}

fn strip_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_string()
}

pub fn find_def<'a>(defs: &'a [SteamDef], key: &str) -> Option<&'a SteamDef> {
    let k = key.to_lowercase();
    defs.iter()
        .find(|d| d.api_name.to_lowercase() == k || d.name.to_lowercase() == k)
        .or_else(|| defs.iter().find(|d| d.api_name.to_lowercase().contains(&k)))
        .or_else(|| defs.iter().find(|d| d.name.to_lowercase().contains(&k)))
}

/// Downloads a Steam achievement photo into the local cache and returns its path.
pub fn ensure_icon(app_id: &str, icon_file: &str) -> Option<PathBuf> {
    let app_id = safe_name(app_id);
    let clean_file = icon_file.replace('\\', "/");
    let base = clean_file.rsplit('/').next().unwrap_or(&clean_file);
    let file = safe_name(base);
    if app_id.is_empty() || file.is_empty() {
        return None;
    }
    let local = icons_dir().join(&app_id).join(&file);
    if local.exists() && fs::metadata(&local).map_or(false, |m| m.len() > 64) {
        return Some(local);
    }
    let _ = fs::create_dir_all(local.parent()?);
    let url = icon_url(&app_id, icon_file);
    if http_get_file(&url, &local) {
        return Some(local);
    }
    if !icon_file.starts_with("http://") && !icon_file.starts_with("https://") {
        let fallback = alt_icon_url(&app_id, icon_file);
        if http_get_file(&fallback, &local) {
            return Some(local);
        }
    }
    let _ = fs::remove_file(&local);
    None
}

/// Checks if a local Goldberg/Steam settings image exists beside the game's
/// achievement file before reaching out to Steam's CDN.
pub fn find_local_icon(base_dir: &Path, icon_name: &str) -> Option<PathBuf> {
    if icon_name.is_empty() {
        return None;
    }
    let p = Path::new(icon_name);
    if p.is_absolute() && p.is_file() {
        return Some(p.to_path_buf());
    }
    let candidates = [
        base_dir.join(icon_name),
        base_dir.join("steam_settings").join(icon_name),
        base_dir
            .join("steam_settings")
            .join("images")
            .join(icon_name),
        base_dir.join("images").join(icon_name),
    ];
    candidates.into_iter().find(|c| c.is_file())
}

/// Resolves the photo for an achievement ID/title, using the cache first.
/// `network` controls whether Steam may be queried if the cache misses.
pub fn resolve_icon(
    app_id: Option<&str>,
    key: &str,
    unlocked: bool,
    network: bool,
) -> Option<PathBuf> {
    let app_id = app_id?;
    let defs = if network {
        fetch_schema(app_id)
    } else {
        load_cached_schema(app_id)
    };
    let def = find_def(&defs, key)?;
    let icon = if unlocked {
        if def.icon_achieved.is_empty() {
            &def.icon_unachieved
        } else {
            &def.icon_achieved
        }
    } else if !def.icon_unachieved.is_empty() {
        &def.icon_unachieved
    } else {
        &def.icon_achieved
    };
    ensure_icon(app_id, icon)
}

/// Reads a cached icon's bytes and content type for the local API.
pub fn icon_bytes(path: &Path) -> Option<(Vec<u8>, &'static str)> {
    let bytes = fs::read(path).ok()?;
    let mime = match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    Some((bytes, mime))
}

/// Decodes a cached icon into RGBA8, shrinking it to at most `max_dim`.
pub fn load_rgba(path: &Path, max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::open(path).ok()?.to_rgba8();
    let (mut w, mut h) = (img.width(), img.height());
    let img = if w > max_dim || h > max_dim {
        let scale = max_dim as f32 / w.max(h) as f32;
        w = (w as f32 * scale).round().max(1.0) as u32;
        h = (h as f32 * scale).round().max(1.0) as u32;
        image::imageops::resize(&img, w, h, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    Some((w, h, img.into_raw()))
}

fn http_get_text(url: &str) -> Option<String> {
    let out = Command::new("curl.exe")
        .args([
            "-sS",
            "-L",
            "--max-time",
            "8",
            "--connect-timeout",
            "4",
            url,
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn http_get_file(url: &str, dest: &Path) -> bool {
    let out = Command::new("curl.exe")
        .args([
            "-sS",
            "-L",
            "--max-time",
            "8",
            "--connect-timeout",
            "4",
            "-o",
        ])
        .arg(dest)
        .arg(url)
        .output();
    match out {
        Ok(o) => o.status.success() && fs::metadata(dest).map_or(false, |m| m.len() > 64),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steam_community_achievement_json() {
        let html = r#"data:{"groups":[{"achievements":[{\"api_name\":\"ACH.WAKE_UP\",\"name\":\"You Monster\",\"description\":\"Reunite with GLaDOS\",\"icon_achieved\":\"WAKE_UP.jpg\",\"icon_unachieved\":\"WAKE_UP_BW.jpg\"}]}]}"#;
        let defs = parse_steam_page(html);
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].api_name, "ACH.WAKE_UP");
        assert_eq!(defs[0].icon_achieved, "WAKE_UP.jpg");
    }

    #[test]
    fn parses_classic_steam_html_rows() {
        let html = r#"
        <div class="achieveRow">
          <div class="achieveImgHolder"><img src="https://cdn.akamai.steamstatic.com/steamcommunity/public/images/apps/620/WAKE_UP.jpg"></div>
          <div class="achieveTxt"><h3>You Monster</h3><h5>Reunite with GLaDOS</h5></div>
        </div>
        "#;
        let defs = parse_steam_page(html);
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].name, "You Monster");
        assert_eq!(defs[0].icon_achieved, "WAKE_UP.jpg");
    }

    #[test]
    fn builds_steam_icon_url() {
        assert_eq!(
            icon_url("620", "WAKE_UP.jpg"),
            "https://shared.fastly.steamstatic.com/community_assets/images/apps/620/WAKE_UP.jpg"
        );
    }
}
