//! Play a song in one step: cache -> one track-id lookup -> Spotify URI -> YouTube fallback.
//!
//! Same shape as `weather_tool.rs`: a public entry point that validates input, runs the
//! async work on a spawned thread via `tauri::async_runtime::block_on`, and returns a
//! JSON string. No shell strings are built from user text: the Spotify URI is assembled
//! from a validated 22-character track id, and the YouTube fallback URL is percent-encoded.

use reqwest::{redirect::Policy, Client};
use serde_json::{json, Value};
use std::time::Duration;

const MAX_BYTES: usize = 512 * 1024;
const MAX_CACHE_ENTRIES: usize = 500;

/// Percent-encode a path segment: only unreserved characters pass through.
fn encode_path_segment(input: &str) -> String {
    let mut out = String::new();
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The first `spotify:track:<id>` URI in an HTML page, if it is a valid 22-char id.
fn first_track_id(html: &str) -> Option<String> {
    const NEEDLE: &str = "\"uri\":\"spotify:track:";
    let start = html.find(NEEDLE)? + NEEDLE.len();
    let rest = &html[start..];
    let end = rest.find('"')?;
    let id = &rest[..end];
    if id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Some(id.to_string())
    } else {
        None
    }
}

fn cache_key(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Per-user cache lives in the OS app-data dir, never in the repo.
fn cache_dir() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    return std::env::var("APPDATA").ok().map(|p| std::path::Path::new(&p).join("local-orbit"));
    #[cfg(target_os = "macos")]
    return std::env::var("HOME").ok().map(|p| std::path::Path::new(&p).join("Library").join("Application Support").join("local-orbit"));
    #[cfg(all(unix, not(target_os = "macos")))]
    return std::env::var("XDG_DATA_HOME")
        .ok()
        .map(|p| std::path::Path::new(&p).join("local-orbit"))
        .or_else(|| std::env::var("HOME").ok().map(|p| std::path::Path::new(&p).join(".local").join("share").join("local-orbit")));
}

fn read_cache() -> Value {
    let path = match cache_dir() {
        Some(dir) => dir.join("play_cache.json"),
        None => return json!({}),
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => return json!({}),
    };
    serde_json::from_str(&text).unwrap_or(json!({}))
}

fn write_cache(key: &str, id: &str) {
    let path = match cache_dir() {
        Some(dir) => dir.join("play_cache.json"),
        None => return,
    };
    let mut map = read_cache();
    if !map.is_object() {
        map = json!({});
    }
    map[key] = json!(id);
    if map.as_object().map(|o| o.len()).unwrap_or(0) > MAX_CACHE_ENTRIES {
        map = json!({});
        map[key] = json!(id);
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, map.to_string());
}

async fn get_html(client: &Client, url: &str) -> Result<String, String> {
    let mut response = client.get(url).send().await.map_err(|_| "Could not reach the Spotify search page.")?;
    if !response.status().is_success() {
        return Err(format!("The Spotify search page returned HTTP {}.", response.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "The Spotify response was interrupted.")? {
        if body.len() + chunk.len() > MAX_BYTES {
            return Err("The Spotify response was too large.".to_string());
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|_| "The Spotify search page was not readable text.".to_string())
}

/// One track-id lookup: the public search page, no auth, no API token.
async fn lookup_track_id(client: &Client, query: &str) -> Result<String, String> {
    let url = format!("https://open.spotify.com/search/{}", encode_path_segment(query));
    let html = get_html(client, &url).await?;
    first_track_id(&html).ok_or_else(|| format!("The Spotify search found no track for '{query}'."))
}

/// Open a URI with the OS handler. Argument arrays only; no shell string from user text.
fn open_uri(target: &str) -> Result<(), String> {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", target]);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(target);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(target);
        c
    };
    cmd.spawn().map_err(|_| format!("Could not open {target}."))?;
    Ok(())
}

fn youtube_fallback(query: &str) -> Result<String, String> {
    let url = format!("https://www.youtube.com/results?search_query={}", encode_path_segment(query));
    open_uri(&url)?;
    Ok(json!({
        "source": "youtube",
        "query": query,
        "note": "Spotify lookup failed; opened a YouTube search instead.",
    }).to_string())
}

async fn fetch(query: String) -> Result<String, String> {
    let client = Client::builder()
        .user_agent(concat!("Orbit/", env!("CARGO_PKG_VERSION"), " (+https://github.com/Morepips/Local-Orbit)"))
        .redirect(Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "Could not initialize the play client.")?;
    let key = cache_key(&query);
    let id = match read_cache().get(&key).and_then(Value::as_str) {
        Some(id) => id.to_string(),
        None => {
            let id = match lookup_track_id(&client, &query).await {
                Ok(id) => id,
                Err(_) => return youtube_fallback(&query),
            };
            write_cache(&key, &id);
            id
        }
    };
    match open_uri(&format!("spotify:track:{id}:play")) {
        Ok(()) => Ok(json!({ "source": "spotify", "track_id": id, "query": query }).to_string()),
        Err(_) => youtube_fallback(&query),
    }
}

/// Play a song: cache -> one track-id lookup -> `spotify:track:<id>:play`, with a
/// YouTube search fallback. Only one source is opened per call.
pub fn play(query: &str, check_running: impl Fn() -> Result<(), String>) -> Result<String, String> {
    let query = query.trim().to_string();
    if query.is_empty() || query.chars().count() > 100 {
        return Err("Provide a song name of 1 to 100 characters.".into());
    }
    check_running()?;
    let out = std::thread::spawn(move || tauri::async_runtime::block_on(fetch(query)))
        .join()
        .map_err(|_| "The play request crashed.".to_string())??;
    check_running()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_first_track_id_and_rejects_bad_ids() {
        let html = r#"{"uri":"spotify:track:AAAAAAAAAAAAAAAAAAAAAA"},{"uri":"spotify:track:tooshort"}"#;
        assert_eq!(first_track_id(html).as_deref(), Some("AAAAAAAAAAAAAAAAAAAAAA"));
        assert_eq!(first_track_id(r#"{"uri":"spotify:track:abc"}"#), None);
        assert_eq!(first_track_id("nothing here"), None);
    }

    #[test]
    fn query_is_encoded_not_spliced() {
        assert_eq!(encode_path_segment("ken carson yale"), "ken%20carson%20yale");
        assert_eq!(encode_path_segment("a&b=c/../x"), "a%26b%3Dc%2F..%2Fx");
    }

    #[test]
    fn cache_key_normalizes_whitespace_and_case() {
        assert_eq!(cache_key("  Ken   Carson  "), "ken carson");
    }
}