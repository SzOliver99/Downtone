use anyhow::{Context, Result, anyhow};
use regex::Regex;
use std::process::Stdio;
use std::sync::OnceLock;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use url::Url;

use crate::core::config::AppConfig;
use crate::core::installer::configure_background_command;
use crate::core::models::ResolvedTrack;
use crate::core::updater::CURRENT_VERSION;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotifyResourceKind {
    Track,
    Album,
    Playlist,
}

impl SpotifyResourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Playlist => "playlist",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotifyResource {
    pub kind: SpotifyResourceKind,
    pub id: String,
}

impl SpotifyResource {
    pub fn canonical_url(&self) -> String {
        format!("https://open.spotify.com/{}/{}", self.kind.as_str(), self.id)
    }

    pub fn embed_url(&self) -> String {
        format!(
            "https://open.spotify.com/embed/{}/{}",
            self.kind.as_str(),
            self.id
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeezerResourceKind {
    Track,
    Album,
    Playlist,
}

impl DeezerResourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Playlist => "playlist",
        }
    }
}

/// Streaming-music URLs that cannot be downloaded directly by `yt-dlp` (DRM-protected or catalog links)
/// and are resolved natively via public metadata + matched to YouTube audio without any API keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalMusicResource {
    Spotify(SpotifyResource),
    SpotifyShortLink(String),
    AppleMusicTrack {
        id: String,
        canonical_url: String,
    },
    AppleMusicAlbum {
        id: String,
        canonical_url: String,
    },
    Deezer {
        kind: DeezerResourceKind,
        id: String,
    },
}

impl ExternalMusicResource {
    pub fn is_collection(&self) -> bool {
        matches!(
            self,
            Self::Spotify(SpotifyResource {
                kind: SpotifyResourceKind::Album | SpotifyResourceKind::Playlist,
                ..
            }) | Self::AppleMusicAlbum { .. }
                | Self::Deezer {
                    kind: DeezerResourceKind::Album | DeezerResourceKind::Playlist,
                    ..
                }
        )
    }
}

fn is_valid_spotify_id(id: &str) -> bool {
    (10..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn is_valid_numeric_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_digit())
}

/// Normalize Spotify URIs (`spotify:track:...`) into canonical HTTPS URLs.
pub fn normalize_spotify_uri(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let rest = trimmed.strip_prefix("spotify:")?;
    let mut parts = rest.split(':');
    let first = parts.next()?;
    let (kind_str, id) = match first {
        "track" | "album" | "playlist" => (first, parts.next()?),
        "user" => {
            let _user = parts.next()?;
            let kind = parts.next()?;
            let id = parts.next()?;
            (kind, id)
        }
        _ => return None,
    };
    if !is_valid_spotify_id(id) {
        return None;
    }
    match kind_str {
        "track" | "album" | "playlist" => Some(format!("https://open.spotify.com/{kind_str}/{id}")),
        _ => None,
    }
}

/// Parse a Spotify track, album, or playlist URL / URI.
pub fn parse_spotify_url(raw: &str) -> Option<SpotifyResource> {
    let normalized = normalize_spotify_uri(raw).unwrap_or_else(|| raw.trim().to_string());
    let parsed = Url::parse(&normalized).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "open.spotify.com" && host != "play.spotify.com" {
        return None;
    }

    let segments: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
    for (idx, seg) in segments.iter().enumerate() {
        let kind = match *seg {
            "track" => SpotifyResourceKind::Track,
            "album" => SpotifyResourceKind::Album,
            "playlist" => SpotifyResourceKind::Playlist,
            _ => continue,
        };
        if let Some(id) = segments.get(idx + 1)
            && is_valid_spotify_id(id)
        {
            return Some(SpotifyResource {
                kind,
                id: (*id).to_string(),
            });
        }
    }
    None
}

/// Parse a Spotify, Apple Music, or Deezer URL into an [`ExternalMusicResource`].
pub fn parse_external_music_url(raw: &str) -> Option<ExternalMusicResource> {
    if let Some(sp) = parse_spotify_url(raw) {
        return Some(ExternalMusicResource::Spotify(sp));
    }

    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();

    if host == "spotify.link" || host == "spotify.app.link" {
        return Some(ExternalMusicResource::SpotifyShortLink(trimmed.to_string()));
    }

    if host == "music.apple.com" || host == "geo.music.apple.com" {
        if let Some((_, track_id)) = parsed.query_pairs().find(|(k, _)| k == "i")
            && is_valid_numeric_id(&track_id)
        {
            return Some(ExternalMusicResource::AppleMusicTrack {
                id: track_id.to_string(),
                canonical_url: format!("https://music.apple.com/song/{track_id}"),
            });
        }
        let segments: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
        if let Some(last) = segments.last()
            && is_valid_numeric_id(last)
        {
            if segments.iter().any(|s| *s == "song") {
                return Some(ExternalMusicResource::AppleMusicTrack {
                    id: (*last).to_string(),
                    canonical_url: format!("https://music.apple.com/song/{last}"),
                });
            }
            if segments.iter().any(|s| *s == "album") {
                return Some(ExternalMusicResource::AppleMusicAlbum {
                    id: (*last).to_string(),
                    canonical_url: format!("https://music.apple.com/album/{last}"),
                });
            }
        }
    }

    if host == "deezer.com" || host == "www.deezer.com" {
        let segments: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
        for (idx, seg) in segments.iter().enumerate() {
            let kind = match *seg {
                "track" => DeezerResourceKind::Track,
                "album" => DeezerResourceKind::Album,
                "playlist" => DeezerResourceKind::Playlist,
                _ => continue,
            };
            if let Some(id) = segments.get(idx + 1)
                && is_valid_numeric_id(id)
            {
                return Some(ExternalMusicResource::Deezer {
                    kind,
                    id: (*id).to_string(),
                });
            }
        }
    }

    None
}

pub fn is_external_music_url(url: &str) -> bool {
    parse_external_music_url(url).is_some()
}

/// Sanitize artist + title into a clean cross-platform filename stem (without extension).
pub fn sanitize_track_filename(artist: Option<&str>, title: &str) -> String {
    let raw = match artist.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) if !title.to_ascii_lowercase().starts_with(&a.to_ascii_lowercase()) => {
            format!("{a} - {title}")
        }
        _ => title.to_string(),
    };
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let c = if ch == '\u{00a0}' { ' ' } else { ch };
        if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
            cleaned.push(' ');
        } else {
            cleaned.push(c);
        }
    }
    let collapsed: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim().trim_end_matches('.').trim();
    if trimmed.is_empty() {
        "track".to_string()
    } else if trimmed.len() > 160 {
        trimmed.chars().take(160).collect::<String>().trim().to_string()
    } else {
        trimmed.to_string()
    }
}

/// Build the YouTube search query string for a resolved music track.
pub fn build_youtube_search_query(artist: Option<&str>, title: &str) -> String {
    let clean_title = normalize_spaces(title);
    let clean_artist = artist.map(normalize_spaces).filter(|a| !a.is_empty());
    match clean_artist {
        Some(a) if !clean_title.to_ascii_lowercase().contains(&a.to_ascii_lowercase()) => {
            format!("{a} - {clean_title} audio")
        }
        _ => format!("{clean_title} audio"),
    }
}

fn normalize_spaces(raw: &str) -> String {
    raw.replace('\u{00a0}', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Candidate returned by `yt-dlp -J --flat-playlist ytsearch5:...` for duration/title scoring.
#[derive(Debug, Clone)]
pub struct YouTubeCandidate {
    pub url: String,
    pub title: String,
    pub channel: Option<String>,
    pub duration_secs: Option<u64>,
}

/// Score a YouTube search candidate against a target track's metadata so we pick the closest studio audio.
pub fn score_youtube_candidate(
    candidate: &YouTubeCandidate,
    target_title: &str,
    target_artist: Option<&str>,
    target_duration_secs: Option<u64>,
) -> i64 {
    let mut score: i64 = 0;
    let cand_title = candidate.title.to_ascii_lowercase();
    let cand_chan = candidate
        .channel
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let orig_title = target_title.to_ascii_lowercase();

    if let (Some(target_d), Some(cand_d)) = (target_duration_secs, candidate.duration_secs) {
        let diff = target_d.abs_diff(cand_d);
        if diff <= 3 {
            score += 60;
        } else if diff <= 8 {
            score += 45;
        } else if diff <= 15 {
            score += 25;
        } else if diff <= 35 {
            score += 5;
        } else if diff <= 90 {
            score -= 35;
        } else {
            score -= 100;
        }
    }

    if cand_chan.ends_with("- topic") {
        score += 35;
    } else if cand_chan.contains("vevo") || cand_chan.contains("official") {
        score += 18;
    }
    if cand_title.contains("official audio") || cand_title.contains("provided to youtube") {
        score += 22;
    } else if cand_title.contains("official video") || cand_title.contains("official music video") {
        score += 10;
    }

    if let Some(artist) = target_artist {
        let first_artist = artist
            .split([',', '&'])
            .next()
            .unwrap_or(artist)
            .trim()
            .to_ascii_lowercase();
        if first_artist.len() >= 2
            && (cand_title.contains(&first_artist) || cand_chan.contains(&first_artist))
        {
            score += 20;
        }
    }
    let matched_words = orig_title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 3)
        .filter(|w| cand_title.contains(w))
        .count();
    score += (matched_words.min(6) as i64) * 5;

    for unwanted in [
        "karaoke",
        "instrumental",
        "nightcore",
        "slowed",
        "reverb",
        "8d audio",
        "cover",
        "live",
        "remix",
        "sped up",
        "1 hour",
        "10 hours",
        "reaction",
        "tutorial",
    ] {
        if cand_title.contains(unwanted) && !orig_title.contains(unwanted) {
            score -= 45;
        }
    }

    score
}

pub fn select_best_youtube_match(
    candidates: &[YouTubeCandidate],
    target_title: &str,
    target_artist: Option<&str>,
    target_duration_secs: Option<u64>,
) -> Option<String> {
    candidates
        .iter()
        .max_by_key(|c| {
            score_youtube_candidate(c, target_title, target_artist, target_duration_secs)
        })
        .map(|c| c.url.clone())
}

/// Resolve any supported external music URL (Spotify, Apple Music, Deezer) into `ResolvedTrack` items.
pub async fn resolve_external_music_url(
    url: &str,
    config: &AppConfig,
) -> Result<Vec<ResolvedTrack>> {
    let Some(resource) = parse_external_music_url(url) else {
        return Err(anyhow!("Unsupported external music URL: {url}"));
    };

    let proxy = config.proxy_url.as_deref();
    match resource {
        ExternalMusicResource::SpotifyShortLink(short_url) => {
            let expanded = resolve_redirect_url(&short_url, proxy).await?;
            let sp = parse_spotify_url(&expanded).ok_or_else(|| {
                anyhow!(
                    "Spotify short link did not resolve to a track, album, or playlist: {expanded}"
                )
            })?;
            resolve_spotify_resource(&sp, proxy).await
        }
        ExternalMusicResource::Spotify(sp) => resolve_spotify_resource(&sp, proxy).await,
        ExternalMusicResource::AppleMusicTrack { id, canonical_url } => {
            resolve_apple_music(&id, false, &canonical_url, proxy).await
        }
        ExternalMusicResource::AppleMusicAlbum { id, canonical_url } => {
            resolve_apple_music(&id, true, &canonical_url, proxy).await
        }
        ExternalMusicResource::Deezer { kind, id } => resolve_deezer(kind, &id, proxy).await,
    }
}

async fn resolve_spotify_resource(
    resource: &SpotifyResource,
    proxy: Option<&str>,
) -> Result<Vec<ResolvedTrack>> {
    match fetch_spotify_embed(resource, proxy).await {
        Ok(tracks) if !tracks.is_empty() => Ok(tracks),
        Ok(_) => Err(anyhow!(
            "No tracks found at Spotify URL {}",
            resource.canonical_url()
        )),
        Err(embed_err) => {
            if resource.kind == SpotifyResourceKind::Track
                && let Ok(track) = fetch_spotify_oembed(resource, proxy).await
            {
                return Ok(vec![track]);
            }
            if resource.kind == SpotifyResourceKind::Playlist {
                return Err(anyhow!(
                    "Could not read Spotify playlist ({embed_err}). Make sure the playlist is public."
                ));
            }
            Err(embed_err)
        }
    }
}

// ============================================================================
// Public Spotify Embed (__NEXT_DATA__) + oEmbed fallback (no API key required)
// ============================================================================

async fn fetch_spotify_embed(
    resource: &SpotifyResource,
    proxy: Option<&str>,
) -> Result<Vec<ResolvedTrack>> {
    let resp = http_request(
        "GET",
        &resource.embed_url(),
        &[("Accept", "text/html,application/xhtml+xml")],
        None,
        proxy,
    )
    .await?;

    if resp.status >= 400 {
        return Err(anyhow!(
            "Spotify embed returned HTTP {} for {}",
            resp.status,
            resource.canonical_url()
        ));
    }

    parse_spotify_embed_html(&resp.body, resource)
}

/// Extract track metadata from Spotify's `/embed/{kind}/{id}` HTML (`__NEXT_DATA__` script block).
pub fn parse_spotify_embed_html(
    html: &str,
    resource: &SpotifyResource,
) -> Result<Vec<ResolvedTrack>> {
    static NEXT_DATA_RE: OnceLock<Regex> = OnceLock::new();
    let re = NEXT_DATA_RE.get_or_init(|| {
        Regex::new(r#"(?s)<script[^>]*id="__NEXT_DATA__"[^>]*>(.*?)</script>"#)
            .expect("valid regex")
    });

    let caps = re
        .captures(html)
        .ok_or_else(|| anyhow!("Spotify embed page did not contain track metadata"))?;
    let json_raw = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
    let root: serde_json::Value =
        serde_json::from_str(json_raw).context("failed to parse Spotify embed JSON")?;

    let entity = root
        .pointer("/props/pageProps/state/data/entity")
        .ok_or_else(|| anyhow!("Spotify embed payload missing entity object"))?;

    let cover_url = extract_embed_image(entity);

    if let Some(track_list) = entity.get("trackList").and_then(|v| v.as_array())
        && !track_list.is_empty()
    {
        let mut tracks = Vec::with_capacity(track_list.len());
        for item in track_list {
            let uri = item.get("uri").and_then(|v| v.as_str()).unwrap_or_default();
            let track_url = normalize_spotify_uri(uri).unwrap_or_else(|| resource.canonical_url());
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .map(normalize_spaces)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| track_url.clone());
            let uploader = item
                .get("subtitle")
                .and_then(|v| v.as_str())
                .map(normalize_spaces)
                .filter(|s| !s.is_empty());
            let duration_secs = item
                .get("duration")
                .and_then(|v| v.as_u64())
                .filter(|ms| *ms > 0)
                .map(|ms| ms / 1000);

            tracks.push(ResolvedTrack {
                url: track_url,
                title,
                uploader,
                thumbnail: cover_url.clone(),
                duration_secs,
                filesize_approx: None,
            });
        }
        return Ok(tracks);
    }

    let title = entity
        .get("title")
        .or_else(|| entity.get("name"))
        .and_then(|v| v.as_str())
        .map(normalize_spaces)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("Spotify track embed missing title"))?;

    let artists_joined = entity
        .get("artists")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                .map(normalize_spaces)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty())
        .or_else(|| {
            entity
                .get("subtitle")
                .and_then(|v| v.as_str())
                .map(normalize_spaces)
                .filter(|s| !s.is_empty())
        });

    let duration_secs = entity
        .get("duration")
        .and_then(|v| v.as_u64())
        .filter(|ms| *ms > 0)
        .map(|ms| ms / 1000);

    Ok(vec![ResolvedTrack {
        url: resource.canonical_url(),
        title,
        uploader: artists_joined,
        thumbnail: cover_url,
        duration_secs,
        filesize_approx: None,
    }])
}

fn extract_embed_image(entity: &serde_json::Value) -> Option<String> {
    entity
        .pointer("/visualIdentity/image/0/url")
        .or_else(|| entity.pointer("/coverArt/sources/0/url"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

async fn fetch_spotify_oembed(
    resource: &SpotifyResource,
    proxy: Option<&str>,
) -> Result<ResolvedTrack> {
    let mut url = Url::parse("https://open.spotify.com/oembed")?;
    url.query_pairs_mut()
        .append_pair("url", &resource.canonical_url());
    let resp = http_request(
        "GET",
        url.as_str(),
        &[("Accept", "application/json")],
        None,
        proxy,
    )
    .await?;
    if resp.status >= 400 {
        return Err(anyhow!("Spotify oEmbed returned HTTP {}", resp.status));
    }
    let val: serde_json::Value = serde_json::from_str(&resp.body)?;
    let title = val
        .get("title")
        .and_then(|v| v.as_str())
        .map(normalize_spaces)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("Spotify oEmbed missing title"))?;
    let thumbnail = val
        .get("thumbnail_url")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    Ok(ResolvedTrack {
        url: resource.canonical_url(),
        title,
        uploader: None,
        thumbnail,
        duration_secs: None,
        filesize_approx: None,
    })
}

// ============================================================================
// Apple Music (iTunes Public Lookup API — zero API key)
// ============================================================================

async fn resolve_apple_music(
    id: &str,
    is_album: bool,
    canonical_url: &str,
    proxy: Option<&str>,
) -> Result<Vec<ResolvedTrack>> {
    let lookup_url = if is_album {
        format!("https://itunes.apple.com/lookup?id={id}&entity=song")
    } else {
        format!("https://itunes.apple.com/lookup?id={id}")
    };
    let resp = http_request(
        "GET",
        &lookup_url,
        &[("Accept", "application/json")],
        None,
        proxy,
    )
    .await?;
    if resp.status >= 400 {
        return Err(anyhow!("Apple Music lookup returned HTTP {}", resp.status));
    }

    let root: serde_json::Value =
        serde_json::from_str(&resp.body).context("failed to parse Apple Music lookup JSON")?;
    let results = root
        .get("results")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("Apple Music lookup returned no results"))?;

    let mut tracks = Vec::new();
    for item in results {
        let wrapper_type = item
            .get("wrapperType")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        if is_album && wrapper_type != "track" {
            continue;
        }
        let Some(title) = item
            .get("trackName")
            .and_then(|v| v.as_str())
            .map(normalize_spaces)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let track_id = item
            .get("trackId")
            .and_then(|v| v.as_u64())
            .map(|n| n.to_string());
        let track_url = track_id
            .map(|tid| format!("https://music.apple.com/song/{tid}"))
            .unwrap_or_else(|| canonical_url.to_string());
        let uploader = item
            .get("artistName")
            .and_then(|v| v.as_str())
            .map(normalize_spaces)
            .filter(|s| !s.is_empty());
        let thumbnail = item
            .get("artworkUrl100")
            .and_then(|v| v.as_str())
            .map(|s| s.replace("100x100bb", "600x600bb"));
        let duration_secs = item
            .get("trackTimeMillis")
            .and_then(|v| v.as_u64())
            .filter(|ms| *ms > 0)
            .map(|ms| ms / 1000);

        tracks.push(ResolvedTrack {
            url: track_url,
            title,
            uploader,
            thumbnail,
            duration_secs,
            filesize_approx: None,
        });
    }

    if tracks.is_empty() {
        return Err(anyhow!("No tracks found for Apple Music URL {canonical_url}"));
    }
    Ok(tracks)
}

// ============================================================================
// Deezer (Open Public API — zero API key)
// ============================================================================

async fn resolve_deezer(
    kind: DeezerResourceKind,
    id: &str,
    proxy: Option<&str>,
) -> Result<Vec<ResolvedTrack>> {
    let api_url = format!("https://api.deezer.com/{}/{id}", kind.as_str());
    let resp = http_request(
        "GET",
        &api_url,
        &[("Accept", "application/json")],
        None,
        proxy,
    )
    .await?;
    if resp.status >= 400 {
        return Err(anyhow!("Deezer API returned HTTP {}", resp.status));
    }
    let root: serde_json::Value =
        serde_json::from_str(&resp.body).context("failed to parse Deezer API JSON")?;
    if let Some(err_msg) = root.pointer("/error/message").and_then(|v| v.as_str()) {
        return Err(anyhow!("Deezer API error: {err_msg}"));
    }

    match kind {
        DeezerResourceKind::Track => parse_deezer_track(&root, None)
            .map(|t| vec![t])
            .ok_or_else(|| anyhow!("Deezer track metadata missing title")),
        DeezerResourceKind::Album | DeezerResourceKind::Playlist => {
            let fallback_cover = root
                .get("cover_big")
                .or_else(|| root.get("picture_big"))
                .and_then(|v| v.as_str());
            let items = root
                .pointer("/tracks/data")
                .and_then(|v| v.as_array())
                .ok_or_else(|| anyhow!("Deezer collection returned no tracks"))?;
            let tracks: Vec<ResolvedTrack> = items
                .iter()
                .filter_map(|item| parse_deezer_track(item, fallback_cover))
                .collect();
            if tracks.is_empty() {
                return Err(anyhow!("No tracks found in Deezer {}", kind.as_str()));
            }
            Ok(tracks)
        }
    }
}

fn parse_deezer_track(
    obj: &serde_json::Value,
    fallback_cover: Option<&str>,
) -> Option<ResolvedTrack> {
    let title = obj
        .get("title")
        .and_then(|v| v.as_str())
        .map(normalize_spaces)
        .filter(|s| !s.is_empty())?;
    let id = obj.get("id").and_then(|v| v.as_u64())?;
    let uploader = obj
        .pointer("/artist/name")
        .and_then(|v| v.as_str())
        .map(normalize_spaces)
        .filter(|s| !s.is_empty());
    let thumbnail = obj
        .pointer("/album/cover_big")
        .or_else(|| obj.pointer("/album/cover_medium"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| fallback_cover.map(str::to_string));
    let duration_secs = obj.get("duration").and_then(|v| v.as_u64()).filter(|d| *d > 0);

    Some(ResolvedTrack {
        url: format!("https://www.deezer.com/track/{id}"),
        title,
        uploader,
        thumbnail,
        duration_secs,
        filesize_approx: None,
    })
}

/// Search the official music catalog (Deezer open API with iTunes Search fallback — zero API key).
pub async fn search_music_catalog(
    query: &str,
    limit: usize,
    config: &AppConfig,
) -> Result<Vec<ResolvedTrack>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let limit = limit.clamp(1, 20);
    let proxy = config.proxy_url.as_deref();

    match search_deezer_tracks(trimmed, limit, proxy).await {
        Ok(tracks) if !tracks.is_empty() => Ok(tracks),
        deezer_res => match search_itunes_tracks(trimmed, limit, proxy).await {
            Ok(tracks) if !tracks.is_empty() => Ok(tracks),
            itunes_res => match (deezer_res, itunes_res) {
                (Ok(v), _) | (_, Ok(v)) => Ok(v),
                (Err(e), _) => Err(e),
            },
        },
    }
}

async fn search_deezer_tracks(
    query: &str,
    limit: usize,
    proxy: Option<&str>,
) -> Result<Vec<ResolvedTrack>> {
    let mut url = Url::parse("https://api.deezer.com/search")?;
    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("limit", &limit.to_string());
    let resp = http_request(
        "GET",
        url.as_str(),
        &[("Accept", "application/json")],
        None,
        proxy,
    )
    .await?;
    if resp.status >= 400 {
        return Err(anyhow!("Deezer search returned HTTP {}", resp.status));
    }
    parse_deezer_search_json(&resp.body)
}

pub fn parse_deezer_search_json(raw: &str) -> Result<Vec<ResolvedTrack>> {
    let root: serde_json::Value =
        serde_json::from_str(raw).context("failed to parse Deezer search JSON")?;
    if let Some(err_msg) = root.pointer("/error/message").and_then(|v| v.as_str()) {
        return Err(anyhow!("Deezer search error: {err_msg}"));
    }
    let items = root
        .get("data")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    Ok(items
        .iter()
        .filter_map(|item| parse_deezer_track(item, None))
        .collect())
}

async fn search_itunes_tracks(
    query: &str,
    limit: usize,
    proxy: Option<&str>,
) -> Result<Vec<ResolvedTrack>> {
    let mut url = Url::parse("https://itunes.apple.com/search")?;
    url.query_pairs_mut()
        .append_pair("term", query)
        .append_pair("media", "music")
        .append_pair("entity", "song")
        .append_pair("limit", &limit.to_string());
    let resp = http_request(
        "GET",
        url.as_str(),
        &[("Accept", "application/json")],
        None,
        proxy,
    )
    .await?;
    if resp.status >= 400 {
        return Err(anyhow!("iTunes search returned HTTP {}", resp.status));
    }
    parse_itunes_search_json(&resp.body)
}

pub fn parse_itunes_search_json(raw: &str) -> Result<Vec<ResolvedTrack>> {
    let root: serde_json::Value =
        serde_json::from_str(raw).context("failed to parse iTunes search JSON")?;
    let items = root
        .get("results")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut tracks = Vec::new();
    for item in items {
        let Some(title) = item
            .get("trackName")
            .and_then(|v| v.as_str())
            .map(normalize_spaces)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(track_id) = item.get("trackId").and_then(|v| v.as_u64()) else {
            continue;
        };
        let uploader = item
            .get("artistName")
            .and_then(|v| v.as_str())
            .map(normalize_spaces)
            .filter(|s| !s.is_empty());
        let thumbnail = item
            .get("artworkUrl100")
            .and_then(|v| v.as_str())
            .map(|s| s.replace("100x100bb", "600x600bb"));
        let duration_secs = item
            .get("trackTimeMillis")
            .and_then(|v| v.as_u64())
            .filter(|ms| *ms > 0)
            .map(|ms| ms / 1000);
        tracks.push(ResolvedTrack {
            url: format!("https://music.apple.com/song/{track_id}"),
            title,
            uploader,
            thumbnail,
            duration_secs,
            filesize_approx: None,
        });
    }
    Ok(tracks)
}

// ============================================================================
// Secure Curl HTTP Helpers
// ============================================================================

struct HttpResponse {
    status: u16,
    body: String,
}

fn curl_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', "")
        .replace('\n', "")
}

async fn http_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
    proxy: Option<&str>,
) -> Result<HttpResponse> {
    let curl_bin = which::which("curl")
        .or_else(|_| which::which("curl.exe"))
        .map_err(|_| anyhow!("curl is required to resolve music links"))?;

    let user_agent = format!("Downtone/{CURRENT_VERSION}");
    let mut cfg = String::new();
    cfg.push_str(&format!("url = \"{}\"\n", curl_escape(url)));
    cfg.push_str(&format!("request = \"{}\"\n", curl_escape(method)));
    cfg.push_str(&format!(
        "header = \"User-Agent: {}\"\n",
        curl_escape(&user_agent)
    ));
    for (k, v) in headers {
        cfg.push_str(&format!("header = \"{}: {}\"\n", curl_escape(k), curl_escape(v)));
    }
    if let Some(p) = proxy.map(str::trim).filter(|s| !s.is_empty()) {
        cfg.push_str(&format!("proxy = \"{}\"\n", curl_escape(p)));
    }
    if let Some(payload) = body {
        cfg.push_str(&format!("data-raw = \"{}\"\n", curl_escape(payload)));
    }

    let mut cmd = Command::new(curl_bin);
    cmd.args([
        "-sSL",
        "--connect-timeout",
        "10",
        "--max-time",
        "25",
        "-w",
        "\n%{http_code}",
        "--config",
        "-",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    configure_background_command(&mut cmd);

    let mut child = cmd.spawn().context("failed to spawn curl")?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(cfg.as_bytes())
            .await
            .context("failed to write curl config to stdin")?;
        stdin.flush().await?;
    }

    let output = child
        .wait_with_output()
        .await
        .context("failed waiting for curl")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("HTTP request failed: {}", stderr.trim()));
    }

    let full = String::from_utf8(output.stdout).context("HTTP response was not valid UTF-8")?;
    let (resp_body, code_str) = full
        .rsplit_once('\n')
        .ok_or_else(|| anyhow!("Malformed curl response"))?;
    let status = code_str.trim().parse::<u16>().unwrap_or(0);

    Ok(HttpResponse {
        status,
        body: resp_body.to_string(),
    })
}

async fn resolve_redirect_url(url: &str, proxy: Option<&str>) -> Result<String> {
    let curl_bin = which::which("curl")
        .or_else(|_| which::which("curl.exe"))
        .map_err(|_| anyhow!("curl is required to expand short links"))?;

    let mut cmd = Command::new(curl_bin);
    cmd.args([
        "-sSL",
        "--connect-timeout",
        "10",
        "--max-time",
        "15",
        "-o",
        if cfg!(target_os = "windows") {
            "NUL"
        } else {
            "/dev/null"
        },
        "-w",
        "%{url_effective}",
    ]);
    if let Some(p) = proxy.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--proxy", p]);
    }
    cmd.arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_background_command(&mut cmd);

    let output = cmd.output().await.context("failed to expand short link")?;
    if !output.status.success() {
        return Err(anyhow!("Failed to follow redirect for {url}"));
    }
    let effective = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if effective.is_empty() {
        Err(anyhow!("Empty redirect target for {url}"))
    } else {
        Ok(effective)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spotify_urls_and_uris() {
        assert_eq!(
            parse_spotify_url("https://open.spotify.com/track/4PTG3Z6ehGkBFwjybzWkR8?si=abc123"),
            Some(SpotifyResource {
                kind: SpotifyResourceKind::Track,
                id: "4PTG3Z6ehGkBFwjybzWkR8".to_string(),
            })
        );
        assert_eq!(
            parse_spotify_url("https://open.spotify.com/intl-hu/album/4aawyAB9vmqN3uQ7FjRGTy"),
            Some(SpotifyResource {
                kind: SpotifyResourceKind::Album,
                id: "4aawyAB9vmqN3uQ7FjRGTy".to_string(),
            })
        );
        assert_eq!(
            parse_spotify_url("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M"),
            Some(SpotifyResource {
                kind: SpotifyResourceKind::Playlist,
                id: "37i9dQZF1DXcBWIGoYBM5M".to_string(),
            })
        );
        assert_eq!(
            parse_spotify_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
            None
        );
    }

    #[test]
    fn parses_apple_music_and_deezer_urls() {
        assert_eq!(
            parse_external_music_url(
                "https://music.apple.com/us/album/whenever-you-need-somebody/1559523357?i=1559523359"
            ),
            Some(ExternalMusicResource::AppleMusicTrack {
                id: "1559523359".to_string(),
                canonical_url: "https://music.apple.com/song/1559523359".to_string(),
            })
        );
        assert_eq!(
            parse_external_music_url("https://music.apple.com/us/album/global-warming/573105926"),
            Some(ExternalMusicResource::AppleMusicAlbum {
                id: "573105926".to_string(),
                canonical_url: "https://music.apple.com/album/573105926".to_string(),
            })
        );
        assert_eq!(
            parse_external_music_url("https://www.deezer.com/en/playlist/908622995"),
            Some(ExternalMusicResource::Deezer {
                kind: DeezerResourceKind::Playlist,
                id: "908622995".to_string(),
            })
        );
    }

    #[test]
    fn parses_spotify_embed_track_and_playlist_html() {
        let track_html = r#"<html><body><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"type":"track","title":"Never Gonna Give You Up","artists":[{"name":"Rick Astley"}],"duration":213573,"visualIdentity":{"image":[{"url":"https://img.example/cover.jpg"}]}}}}}}}</script></body></html>"#;
        let res = SpotifyResource {
            kind: SpotifyResourceKind::Track,
            id: "4PTG3Z6ehGkBFwjybzWkR8".to_string(),
        };
        let tracks = parse_spotify_embed_html(track_html, &res).expect("parse track");
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].title, "Never Gonna Give You Up");
        assert_eq!(tracks[0].uploader.as_deref(), Some("Rick Astley"));
        assert_eq!(tracks[0].duration_secs, Some(213));
        assert_eq!(
            tracks[0].thumbnail.as_deref(),
            Some("https://img.example/cover.jpg")
        );

        let pl_html = r#"<html><body><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"type":"playlist","title":"Top Hits","coverArt":{"sources":[{"url":"https://img.example/pl.jpg"}]},"trackList":[{"uri":"spotify:track:0KZi2EIPlUGzm75Mcp9MGo","title":"VOGUE","subtitle":"Don Toliver,\u00a0Tame Impala","duration":187906}]}}}}}}</script></body></html>"#;
        let pl_res = SpotifyResource {
            kind: SpotifyResourceKind::Playlist,
            id: "37i9dQZF1DXcBWIGoYBM5M".to_string(),
        };
        let pl_tracks = parse_spotify_embed_html(pl_html, &pl_res).expect("parse playlist");
        assert_eq!(pl_tracks.len(), 1);
        assert_eq!(
            pl_tracks[0].url,
            "https://open.spotify.com/track/0KZi2EIPlUGzm75Mcp9MGo"
        );
        assert_eq!(
            pl_tracks[0].uploader.as_deref(),
            Some("Don Toliver, Tame Impala")
        );
        assert_eq!(pl_tracks[0].duration_secs, Some(187));
    }

    #[test]
    fn scores_and_selects_best_youtube_match() {
        let candidates = vec![
            YouTubeCandidate {
                url: "https://www.youtube.com/watch?v=loop1234567".to_string(),
                title: "Never Gonna Give You Up 1 hour loop".to_string(),
                channel: Some("RandomChannel".to_string()),
                duration_secs: Some(3600),
            },
            YouTubeCandidate {
                url: "https://www.youtube.com/watch?v=karaoke1234".to_string(),
                title: "Rick Astley - Never Gonna Give You Up (Karaoke)".to_string(),
                channel: Some("KaraokeHits".to_string()),
                duration_secs: Some(213),
            },
            YouTubeCandidate {
                url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
                title: "Never Gonna Give You Up".to_string(),
                channel: Some("Rick Astley - Topic".to_string()),
                duration_secs: Some(213),
            },
        ];

        let picked = select_best_youtube_match(
            &candidates,
            "Never Gonna Give You Up",
            Some("Rick Astley"),
            Some(213),
        );
        assert_eq!(
            picked.as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        );
    }

    #[test]
    fn sanitizes_filenames() {
        assert_eq!(
            sanitize_track_filename(Some("AC/DC"), "Back: In *Black*?"),
            "AC DC - Back In Black"
        );
    }

    #[test]
    fn parses_deezer_and_itunes_search_payloads() {
        let deezer_json = r#"{"data":[{"id":4420483701,"title":"Mennyország","duration":151,"artist":{"name":"Lil Frakk"},"album":{"cover_big":"https://img.example/dz.jpg"}}]}"#;
        let dz = parse_deezer_search_json(deezer_json).expect("deezer parse");
        assert_eq!(dz.len(), 1);
        assert_eq!(dz[0].url, "https://www.deezer.com/track/4420483701");
        assert_eq!(dz[0].title, "Mennyország");
        assert_eq!(dz[0].uploader.as_deref(), Some("Lil Frakk"));
        assert_eq!(dz[0].duration_secs, Some(151));

        let itunes_json = r#"{"results":[{"trackId":1559523359,"trackName":"Never Gonna Give You Up","artistName":"Rick Astley","trackTimeMillis":213573,"artworkUrl100":"https://img.example/100x100bb.jpg"}]}"#;
        let it = parse_itunes_search_json(itunes_json).expect("itunes parse");
        assert_eq!(it.len(), 1);
        assert_eq!(it[0].url, "https://music.apple.com/song/1559523359");
        assert_eq!(it[0].uploader.as_deref(), Some("Rick Astley"));
        assert_eq!(it[0].duration_secs, Some(213));
    }
}
