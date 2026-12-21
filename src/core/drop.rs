use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

use crate::core::models::{DefaultUrlNormalizer, MediaUrlNormalizer};

/// Maximum file size read when scanning a dropped `.url` / `.desktop` / `.webloc` / `.txt` file.
const MAX_DROPPED_FILE_BYTES: u64 = 512 * 1024;

/// Extract and deduplicate valid media URLs (or bare YouTube IDs) from arbitrary dropped or
/// pasted text, including browser `UniformResourceLocator`, `text/uri-list`, Spotify URIs,
/// and plain text containing one or more URLs.
pub fn extract_urls_from_text(raw: &str) -> Vec<String> {
    let cleaned = raw.trim_matches('\0').trim();
    if cleaned.is_empty() {
        return Vec::new();
    }

    static URL_RE: OnceLock<Regex> = OnceLock::new();
    let re = URL_RE.get_or_init(|| {
        Regex::new(
            r#"(?i)\b(?:https?://[^\s<>"'`\)\]]+|spotify:(?:track|album|playlist):[A-Za-z0-9]+)"#,
        )
        .expect("valid URL extraction regex")
    });

    let normalizer = DefaultUrlNormalizer;
    let mut seen = HashSet::new();
    let mut urls = Vec::new();

    let mut push_candidate = |candidate: &str| -> bool {
        if let Some(normalized) = normalizer.normalize(candidate) {
            if seen.insert(normalized.clone()) {
                urls.push(normalized);
            }
            true
        } else {
            false
        }
    };

    // Scan line-by-line and token-by-token in document order.
    // Ignore `#` comment lines from `text/uri-list` / `.m3u` files.
    for line in cleaned.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        for token in trimmed.split_whitespace() {
            let stripped = strip_surrounding_punctuation(token);
            if !push_candidate(stripped) {
                // Fallback regex scan for URLs embedded inside prose, HTML, or markdown (`[title](https://...)`).
                for mat in re.find_iter(token) {
                    let inner = strip_surrounding_punctuation(mat.as_str());
                    push_candidate(inner);
                }
            }
        }
    }

    urls
}

/// Extract valid media URLs from dropped local shortcut or list files
/// (`.url`, `.desktop`, `.webloc`, `.txt`, `.m3u`, `.m3u8`, `.list`).
pub fn extract_urls_from_paths(paths: &[PathBuf]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut urls = Vec::new();

    for path in paths {
        for url in extract_urls_from_path(path) {
            if seen.insert(url.clone()) {
                urls.push(url);
            }
        }
    }

    urls
}

fn extract_urls_from_path(path: &Path) -> Vec<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if !matches!(
        ext.as_str(),
        "url" | "desktop" | "webloc" | "txt" | "m3u" | "m3u8" | "list"
    ) {
        return Vec::new();
    }

    let Ok(meta) = std::fs::metadata(path) else {
        return Vec::new();
    };
    if !meta.is_file() || meta.len() > MAX_DROPPED_FILE_BYTES {
        return Vec::new();
    }

    let Ok(content) = std::fs::read_to_string(path) else {
        return Vec::new();
    };

    match ext.as_str() {
        "url" | "desktop" => extract_urls_from_ini_shortcut(&content),
        "webloc" => extract_urls_from_webloc(&content),
        _ => extract_urls_from_text(&content),
    }
}

/// Parse Windows `.url` (`[InternetShortcut]`) or Linux `.desktop` (`Type=Link`) files.
pub fn extract_urls_from_ini_shortcut(content: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some((key, value)) = trimmed.split_once('=')
            && key.trim().eq_ignore_ascii_case("url")
        {
            for url in extract_urls_from_text(value) {
                if seen.insert(url.clone()) {
                    urls.push(url);
                }
            }
        }
    }
    urls
}

/// Parse macOS `.webloc` XML property list files.
pub fn extract_urls_from_webloc(content: &str) -> Vec<String> {
    static WEBLOC_RE: OnceLock<Regex> = OnceLock::new();
    let re = WEBLOC_RE.get_or_init(|| {
        Regex::new(r"(?is)<key>\s*URL\s*</key>\s*<string>\s*([^<]+?)\s*</string>")
            .expect("valid webloc regex")
    });

    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    for caps in re.captures_iter(content) {
        if let Some(m) = caps.get(1) {
            let unescaped = m.as_str().replace("&amp;", "&");
            for url in extract_urls_from_text(&unescaped) {
                if seen.insert(url.clone()) {
                    urls.push(url);
                }
            }
        }
    }
    urls
}

fn strip_surrounding_punctuation(raw: &str) -> &str {
    let s = raw.trim_start_matches(|c: char| matches!(c, '<' | '(' | '[' | '{' | '"' | '\''));
    s.trim_end_matches(|c: char| {
        matches!(
            c,
            '>' | ')' | ']' | '}' | '"' | '\'' | ',' | ';' | '.' | '!'
        )
    })
}

/// Short human-readable preview label for the drag-and-drop overlay.
pub fn format_drop_preview(urls: &[String]) -> String {
    match urls.len() {
        0 => String::new(),
        1 => truncate_preview(&urls[0], 72),
        n => format!("{} (+{} more)", truncate_preview(&urls[0], 56), n - 1),
    }
}

fn truncate_preview(url: &str, max_chars: usize) -> String {
    let trimmed = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let trimmed = trimmed.strip_prefix("www.").unwrap_or(trimmed);
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = chars
            .into_iter()
            .take(max_chars.saturating_sub(1))
            .collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_single_and_multiple_urls_from_text() {
        assert_eq!(
            extract_urls_from_text("https://www.youtube.com/watch?v=dQw4w9WgXcQ\0\0"),
            vec!["https://www.youtube.com/watch?v=dQw4w9WgXcQ"]
        );

        let uri_list = "# Browser drag comment\r\nhttps://youtu.be/dQw4w9WgXcQ\r\nhttps://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT\r\nhttps://youtu.be/dQw4w9WgXcQ\r\n";
        assert_eq!(
            extract_urls_from_text(uri_list),
            vec![
                "https://youtu.be/dQw4w9WgXcQ",
                "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT",
            ]
        );
    }

    #[test]
    fn extracts_embedded_urls_and_spotify_uris() {
        let markdown = "Check out [this song](https://soundcloud.com/artist/track-name) and spotify:track:4cOdK2wGLETKBW3PvgPWqT.";
        assert_eq!(
            extract_urls_from_text(markdown),
            vec![
                "https://soundcloud.com/artist/track-name",
                "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT",
            ]
        );
    }

    #[test]
    fn parses_url_desktop_and_webloc_shortcuts() {
        let win_url = "[InternetShortcut]\r\nURL=https://www.youtube.com/watch?v=dQw4w9WgXcQ\r\n";
        assert_eq!(
            extract_urls_from_ini_shortcut(win_url),
            vec!["https://www.youtube.com/watch?v=dQw4w9WgXcQ"]
        );

        let desktop = "[Desktop Entry]\nType=Link\nName=Track\nURL=https://youtu.be/dQw4w9WgXcQ\n";
        assert_eq!(
            extract_urls_from_ini_shortcut(desktop),
            vec!["https://youtu.be/dQw4w9WgXcQ"]
        );

        let webloc = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>URL</key>
  <string>https://www.youtube.com/watch?v=dQw4w9WgXcQ&amp;list=PL123</string>
</dict></plist>"#;
        assert_eq!(
            extract_urls_from_webloc(webloc),
            vec!["https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL123"]
        );
    }

    #[test]
    fn rejects_plain_non_url_text() {
        assert!(extract_urls_from_text("hello world just some text").is_empty());
        assert!(extract_urls_from_text("file:///home/user/video.mp4").is_empty());
    }
}
