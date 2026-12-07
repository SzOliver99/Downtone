use anyhow::{Context, Result, anyhow};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use tokio::process::Command;

pub const GITHUB_OWNER: &str = "szoliver99";
pub const GITHUB_REPO: &str = "downtone";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Parsed semantic version supporting optional pre-release identifiers (e.g. `0.2.0-beta.1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl AppVersion {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_start_matches('v').trim_start_matches('V');
        if trimmed.is_empty() {
            return None;
        }
        // Strip optional build metadata (`+...`)
        let without_build = trimmed.split('+').next().unwrap_or(trimmed);
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
            _ => (without_build, None),
        };

        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
        let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }

        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        self.pre.is_some()
    }
}

impl Ord for AppVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl PartialOrd for AppVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut a_parts = a.split('.');
    let mut b_parts = b.split('.');
    loop {
        match (a_parts.next(), b_parts.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ap), Some(bp)) => {
                let ord = match (ap.parse::<u64>(), bp.parse::<u64>()) {
                    (Ok(an), Ok(bn)) => an.cmp(&bn),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => ap.cmp(bp),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateAssetKind {
    WindowsInstaller,
    WindowsPortableZip,
    ReleasePageOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub prerelease: bool,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub checksums_url: Option<String>,
    pub asset_kind: UpdateAssetKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateApplyOutcome {
    RestartingViaUpdater,
    OpenedReleasePage,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct InstallLayout {
    is_inno_installed: bool,
    has_bundled_tools: bool,
}

fn detect_install_layout(exe_path: &Path) -> InstallLayout {
    let Some(dir) = exe_path.parent() else {
        return InstallLayout {
            is_inno_installed: false,
            has_bundled_tools: false,
        };
    };
    let is_inno_installed = dir.join("unins000.exe").exists();
    let has_bundled_tools = dir.join("bin").join("yt-dlp.exe").exists();
    InstallLayout {
        is_inno_installed,
        has_bundled_tools,
    }
}

fn select_windows_asset(
    assets: &[GitHubAsset],
    layout: InstallLayout,
) -> (Option<&GitHubAsset>, UpdateAssetKind) {
    let find_exe = |want_full: bool| {
        assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.starts_with("downtone-setup-")
                && lower.ends_with(".exe")
                && lower.contains("-full") == want_full
        })
    };
    let find_zip = |want_full: bool| {
        assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with(".zip")
                && lower.contains("windows")
                && lower.contains("-full") == want_full
        })
    };

    if layout.is_inno_installed {
        if let Some(a) =
            find_exe(layout.has_bundled_tools).or_else(|| find_exe(!layout.has_bundled_tools))
        {
            return (Some(a), UpdateAssetKind::WindowsInstaller);
        }
        if let Some(a) =
            find_zip(layout.has_bundled_tools).or_else(|| find_zip(!layout.has_bundled_tools))
        {
            return (Some(a), UpdateAssetKind::WindowsPortableZip);
        }
    } else {
        if let Some(a) =
            find_zip(layout.has_bundled_tools).or_else(|| find_zip(!layout.has_bundled_tools))
        {
            return (Some(a), UpdateAssetKind::WindowsPortableZip);
        }
        if let Some(a) =
            find_exe(layout.has_bundled_tools).or_else(|| find_exe(!layout.has_bundled_tools))
        {
            return (Some(a), UpdateAssetKind::WindowsInstaller);
        }
    }

    (None, UpdateAssetKind::ReleasePageOnly)
}

fn select_latest_update(
    releases: &[GitHubRelease],
    current_version_str: &str,
    layout: InstallLayout,
    windows_platform: bool,
) -> Option<UpdateInfo> {
    let current = AppVersion::parse(current_version_str)?;
    let published: Vec<&GitHubRelease> = releases.iter().filter(|r| !r.draft).collect();
    if published.is_empty() {
        return None;
    }

    // Stable builds follow stable releases once any stable release exists;
    // prerelease builds (or repos with only prereleases published) also receive prereleases.
    let has_stable_release = published.iter().any(|r| {
        !r.prerelease
            && AppVersion::parse(&r.tag_name)
                .map(|v| !v.is_prerelease())
                .unwrap_or(false)
    });
    let allow_prerelease = current.is_prerelease() || !has_stable_release;

    let mut best: Option<(AppVersion, &GitHubRelease)> = None;
    for release in published {
        let Some(ver) = AppVersion::parse(&release.tag_name) else {
            continue;
        };
        let is_pre = release.prerelease || ver.is_prerelease();
        if is_pre && !allow_prerelease {
            continue;
        }
        if ver <= current {
            continue;
        }
        let replace = match &best {
            None => true,
            Some((best_ver, _)) => ver > *best_ver,
        };
        if replace {
            best = Some((ver, release));
        }
    }

    let (_, release) = best?;
    let clean_version = release
        .tag_name
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string();

    let checksums_url = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|a| a.browser_download_url.clone());

    let (asset, asset_kind) = if windows_platform {
        select_windows_asset(&release.assets, layout)
    } else {
        (None, UpdateAssetKind::ReleasePageOnly)
    };

    Some(UpdateInfo {
        version: clean_version,
        tag_name: release.tag_name.clone(),
        html_url: release.html_url.clone(),
        prerelease: release.prerelease,
        asset_name: asset.map(|a| a.name.clone()),
        download_url: asset.map(|a| a.browser_download_url.clone()),
        checksums_url,
        asset_kind,
    })
}

/// Checks GitHub Releases for a version newer than [`CURRENT_VERSION`].
pub async fn check_for_update() -> Result<Option<UpdateInfo>> {
    let url =
        format!("https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases?per_page=15");
    let raw = http_get_text(&url).await?;
    let releases: Vec<GitHubRelease> =
        serde_json::from_str(&raw).context("failed to parse GitHub releases JSON")?;

    let layout = std::env::current_exe()
        .map(|p| detect_install_layout(&p))
        .unwrap_or(InstallLayout {
            is_inno_installed: false,
            has_bundled_tools: false,
        });

    Ok(select_latest_update(
        &releases,
        CURRENT_VERSION,
        layout,
        cfg!(target_os = "windows"),
    ))
}

/// Downloads, verifies (`SHA256SUMS.txt` when available), and launches the self-update on Windows.
/// On non-Windows or if no direct asset is attached, opens the GitHub release page.
pub async fn download_and_apply_update(info: &UpdateInfo) -> Result<UpdateApplyOutcome> {
    #[cfg(target_os = "windows")]
    {
        if let (Some(download_url), Some(asset_name)) = (&info.download_url, &info.asset_name)
            && matches!(
                info.asset_kind,
                UpdateAssetKind::WindowsInstaller | UpdateAssetKind::WindowsPortableZip
            )
        {
            let update_dir = std::env::temp_dir().join("downtone-update");
            tokio::fs::create_dir_all(&update_dir)
                .await
                .context("failed to create temporary update directory")?;

            let asset_path = update_dir.join(asset_name);
            http_download_file(download_url, &asset_path)
                .await
                .with_context(|| format!("failed to download update asset {asset_name}"))?;

            if let Some(checksums_url) = &info.checksums_url {
                let sums_text = http_get_text(checksums_url)
                    .await
                    .context("failed to download SHA256SUMS.txt")?;
                if let Some(expected_hash) = parse_sha256sums(&sums_text, asset_name) {
                    let asset_path_clone = asset_path.clone();
                    let verify_res = tokio::task::spawn_blocking(move || {
                        verify_sha256(&asset_path_clone, &expected_hash)
                    })
                    .await
                    .context("SHA256 verification task panicked")?;
                    if let Err(err) = verify_res {
                        let _ = tokio::fs::remove_file(&asset_path).await;
                        return Err(err);
                    }
                }
            }

            let current_exe =
                std::env::current_exe().context("failed to determine current executable path")?;
            let current_pid = std::process::id();

            let script_path = update_dir.join("apply-update.ps1");
            let script_body = build_windows_updater_script(
                current_pid,
                &current_exe,
                &asset_path,
                info.asset_kind,
            );
            tokio::fs::write(&script_path, script_body)
                .await
                .context("failed to write Windows updater helper script")?;

            spawn_detached_powershell(&script_path)?;
            return Ok(UpdateApplyOutcome::RestartingViaUpdater);
        }
    }

    open::that(&info.html_url).context("failed to open GitHub release page")?;
    Ok(UpdateApplyOutcome::OpenedReleasePage)
}

/// Parses a `SHA256SUMS.txt` file and returns the expected lowercase hex SHA-256 digest for `filename`.
pub fn parse_sha256sums(contents: &str, filename: &str) -> Option<String> {
    let clean = contents.trim_start_matches('\u{feff}');
    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut split = trimmed.splitn(2, char::is_whitespace);
        let hash = split.next()?.trim();
        let name = split.next()?.trim().trim_start_matches('*');
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && name.eq_ignore_ascii_case(filename)
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Verifies that the SHA-256 hash of `file_path` matches `expected_hex`.
pub fn verify_sha256(file_path: &Path, expected_hex: &str) -> Result<()> {
    let mut file = std::fs::File::open(file_path).with_context(|| {
        format!(
            "failed to open {} for SHA256 verification",
            file_path.display()
        )
    })?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let actual_hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    if actual_hex.eq_ignore_ascii_case(expected_hex.trim()) {
        Ok(())
    } else {
        Err(anyhow!(
            "SHA256 checksum mismatch for {} (expected {}, got {})",
            file_path.display(),
            expected_hex.trim(),
            actual_hex
        ))
    }
}

#[cfg(any(target_os = "windows", test))]
fn ps_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

#[cfg(any(target_os = "windows", test))]
fn build_windows_updater_script(
    pid: u32,
    current_exe: &Path,
    asset_path: &Path,
    kind: UpdateAssetKind,
) -> String {
    let exe_q = ps_single_quote(&current_exe.to_string_lossy());
    let asset_q = ps_single_quote(&asset_path.to_string_lossy());
    let exe_dir = current_exe
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let exe_dir_q = ps_single_quote(&exe_dir);

    let install_block = match kind {
        UpdateAssetKind::WindowsInstaller => format!(
            r#"Write-UpdateLog "Running installer: $assetPath"
$proc = Start-Process -FilePath $assetPath -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CLOSEAPPLICATIONS','/FORCECLOSEAPPLICATIONS' -Wait -PassThru
Write-UpdateLog "Installer exited with code $($proc.ExitCode)"
Start-Sleep -Milliseconds 500
$launchTarget = if (Test-Path $exePath) {{ $exePath }} else {{ Join-Path $env:LOCALAPPDATA 'Programs\Downtone\downtone.exe' }}
if (Test-Path $launchTarget) {{
    Write-UpdateLog "Relaunching: $launchTarget"
    Start-Process -FilePath $launchTarget -WorkingDirectory (Split-Path -Parent $launchTarget)
}}"#
        ),
        UpdateAssetKind::WindowsPortableZip => format!(
            r#"Write-UpdateLog "Extracting portable zip: $assetPath"
$extractDir = Join-Path ([System.IO.Path]::GetDirectoryName($assetPath)) ('extract-' + [System.Guid]::NewGuid().ToString('N'))
Expand-Archive -Path $assetPath -DestinationPath $extractDir -Force
Copy-Item -Path (Join-Path $extractDir '*') -Destination {exe_dir_q} -Recurse -Force
Remove-Item -Recurse -Force $extractDir -ErrorAction SilentlyContinue
if (Test-Path $exePath) {{
    Write-UpdateLog "Relaunching: $exePath"
    Start-Process -FilePath $exePath -WorkingDirectory (Split-Path -Parent $exePath)
}}"#
        ),
        UpdateAssetKind::ReleasePageOnly => String::new(),
    };

    format!(
        r#"$ErrorActionPreference = 'Stop'
$appPid = {pid}
$exePath = {exe_q}
$assetPath = {asset_q}
$logPath = Join-Path ([System.IO.Path]::GetDirectoryName($assetPath)) 'update.log'

function Write-UpdateLog([string]$msg) {{
    $ts = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')
    Add-Content -Path $logPath -Value "[$ts] $msg" -ErrorAction SilentlyContinue
}}

try {{
    Write-UpdateLog "Updater started (waiting for PID $appPid)"
    for ($i = 0; $i -lt 60; $i++) {{
        if (-not (Get-Process -Id $appPid -ErrorAction SilentlyContinue)) {{
            break
        }}
        Start-Sleep -Milliseconds 500
    }}

    {install_block}
}} catch {{
    Write-UpdateLog "Update failed: $($_.Exception.Message)"
}} finally {{
    Remove-Item -Force $assetPath -ErrorAction SilentlyContinue
    Remove-Item -Force $MyInvocation.MyCommand.Path -ErrorAction SilentlyContinue
}}
"#
    )
}

#[cfg(target_os = "windows")]
fn spawn_detached_powershell(script_path: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    // Note: Do NOT combine CREATE_NO_WINDOW with DETACHED_PROCESS — Windows PowerShell 5.1
    // exits immediately without running the script when both flags are set together.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .context("failed to launch detached PowerShell updater")?;
    Ok(())
}

fn configure_background_command(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

async fn http_get_text(url: &str) -> Result<String> {
    let user_agent = format!("Downtone/{CURRENT_VERSION}");

    if which::which("curl").is_ok() {
        let mut cmd = Command::new("curl");
        cmd.args([
            "-fsSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "20",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &format!("User-Agent: {user_agent}"),
            url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        configure_background_command(&mut cmd);
        let out = cmd.output().await.context("failed to run curl")?;
        if out.status.success() {
            return String::from_utf8(out.stdout).context("response was not valid UTF-8");
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("HTTP request failed: {}", stderr.trim()));
    }

    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("powershell");
        cmd.env("DOWNTONE_UPD_URL", url)
            .env("DOWNTONE_UPD_UA", &user_agent)
            .args([
                "-NoProfile",
                "-Command",
                "(Invoke-WebRequest -UseBasicParsing -Uri $env:DOWNTONE_UPD_URL -Headers @{'User-Agent'=$env:DOWNTONE_UPD_UA;'Accept'='application/vnd.github+json'}).Content",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_background_command(&mut cmd);
        let out = cmd
            .output()
            .await
            .context("failed to run PowerShell Invoke-WebRequest")?;
        if out.status.success() {
            return String::from_utf8(out.stdout).context("response was not valid UTF-8");
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("HTTP request failed: {}", stderr.trim()));
    }

    #[cfg(not(target_os = "windows"))]
    Err(anyhow!("curl is required to check for updates"))
}

#[cfg(target_os = "windows")]
async fn http_download_file(url: &str, dest: &Path) -> Result<()> {
    let user_agent = format!("Downtone/{CURRENT_VERSION}");

    if which::which("curl").is_ok() {
        let mut cmd = Command::new("curl");
        cmd.args([
            "-fsSL",
            "--connect-timeout",
            "15",
            "-H",
            &format!("User-Agent: {user_agent}"),
            "-o",
        ])
        .arg(dest)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
        configure_background_command(&mut cmd);
        let out = cmd.output().await.context("failed to run curl download")?;
        if out.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("download failed: {}", stderr.trim()));
    }

    let mut cmd = Command::new("powershell");
    cmd.env("DOWNTONE_UPD_URL", url)
        .env("DOWNTONE_UPD_OUT", dest)
        .env("DOWNTONE_UPD_UA", &user_agent)
        .args([
            "-NoProfile",
            "-Command",
            "Invoke-WebRequest -UseBasicParsing -Uri $env:DOWNTONE_UPD_URL -Headers @{'User-Agent'=$env:DOWNTONE_UPD_UA} -OutFile $env:DOWNTONE_UPD_OUT",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    configure_background_command(&mut cmd);
    let out = cmd
        .output()
        .await
        .context("failed to download update with PowerShell")?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(anyhow!("download failed: {}", stderr.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_assets() -> Vec<GitHubAsset> {
        vec![
            GitHubAsset {
                name: "Downtone-Setup-0.2.0-x64.exe".to_string(),
                browser_download_url: "https://example.com/Downtone-Setup-0.2.0-x64.exe"
                    .to_string(),
            },
            GitHubAsset {
                name: "Downtone-Setup-0.2.0-x64-full.exe".to_string(),
                browser_download_url: "https://example.com/Downtone-Setup-0.2.0-x64-full.exe"
                    .to_string(),
            },
            GitHubAsset {
                name: "Downtone-0.2.0-windows-x64-portable.zip".to_string(),
                browser_download_url: "https://example.com/Downtone-0.2.0-windows-x64-portable.zip"
                    .to_string(),
            },
            GitHubAsset {
                name: "Downtone-0.2.0-windows-x64-full.zip".to_string(),
                browser_download_url: "https://example.com/Downtone-0.2.0-windows-x64-full.zip"
                    .to_string(),
            },
            GitHubAsset {
                name: "SHA256SUMS.txt".to_string(),
                browser_download_url: "https://example.com/SHA256SUMS.txt".to_string(),
            },
        ]
    }

    #[test]
    fn parses_and_orders_semver_and_prereleases() {
        let v010 = AppVersion::parse("0.1.0").unwrap();
        let v020_alpha = AppVersion::parse("v0.2.0-alpha.1").unwrap();
        let v020_beta2 = AppVersion::parse("v0.2.0-beta.2").unwrap();
        let v020_beta10 = AppVersion::parse("v0.2.0-beta.10").unwrap();
        let v020 = AppVersion::parse("v0.2.0").unwrap();

        assert!(v010 < v020_alpha);
        assert!(v020_alpha < v020_beta2);
        assert!(v020_beta2 < v020_beta10);
        assert!(v020_beta10 < v020);
        assert_eq!(AppVersion::parse("0.2.0"), Some(v020));
    }

    #[test]
    fn selects_appropriate_release_and_matching_asset() {
        let releases = vec![
            GitHubRelease {
                tag_name: "v0.3.0-beta.1".to_string(),
                html_url: "https://github.com/szoliver99/downtone/releases/tag/v0.3.0-beta.1"
                    .to_string(),
                draft: false,
                prerelease: true,
                assets: sample_assets(),
            },
            GitHubRelease {
                tag_name: "v0.2.0".to_string(),
                html_url: "https://github.com/szoliver99/downtone/releases/tag/v0.2.0".to_string(),
                draft: false,
                prerelease: false,
                assets: sample_assets(),
            },
            GitHubRelease {
                tag_name: "v0.9.0".to_string(),
                html_url: "https://github.com/szoliver99/downtone/releases/tag/v0.9.0".to_string(),
                draft: true,
                prerelease: false,
                assets: sample_assets(),
            },
        ];

        // Stable user gets v0.2.0 (ignores draft v0.9.0 and prerelease v0.3.0-beta.1)
        let inno_light = InstallLayout {
            is_inno_installed: true,
            has_bundled_tools: false,
        };
        let upd = select_latest_update(&releases, "0.1.0", inno_light, true).unwrap();
        assert_eq!(upd.version, "0.2.0");
        assert_eq!(upd.asset_kind, UpdateAssetKind::WindowsInstaller);
        assert_eq!(
            upd.asset_name.as_deref(),
            Some("Downtone-Setup-0.2.0-x64.exe")
        );
        assert!(upd.checksums_url.is_some());

        // Inno full install picks `-full.exe`
        let inno_full = InstallLayout {
            is_inno_installed: true,
            has_bundled_tools: true,
        };
        let upd_full = select_latest_update(&releases, "0.1.0", inno_full, true).unwrap();
        assert_eq!(
            upd_full.asset_name.as_deref(),
            Some("Downtone-Setup-0.2.0-x64-full.exe")
        );

        // Portable install picks portable `.zip`
        let portable = InstallLayout {
            is_inno_installed: false,
            has_bundled_tools: false,
        };
        let upd_zip = select_latest_update(&releases, "0.1.0", portable, true).unwrap();
        assert_eq!(upd_zip.asset_kind, UpdateAssetKind::WindowsPortableZip);
        assert_eq!(
            upd_zip.asset_name.as_deref(),
            Some("Downtone-0.2.0-windows-x64-portable.zip")
        );

        // Prerelease user receives v0.3.0-beta.1
        let upd_pre = select_latest_update(&releases, "0.2.0-beta.1", inno_light, true).unwrap();
        assert_eq!(upd_pre.version, "0.3.0-beta.1");

        // Already up to date -> None
        assert!(select_latest_update(&releases, "0.2.0", inno_light, true).is_none());
    }

    #[test]
    fn falls_back_to_prerelease_when_no_stable_release_exists() {
        let releases = vec![GitHubRelease {
            tag_name: "v0.2.0-beta.1".to_string(),
            html_url: "https://github.com/szoliver99/downtone/releases/tag/v0.2.0-beta.1"
                .to_string(),
            draft: false,
            prerelease: true,
            assets: sample_assets(),
        }];
        let upd = select_latest_update(
            &releases,
            "0.1.0",
            InstallLayout {
                is_inno_installed: true,
                has_bundled_tools: false,
            },
            true,
        )
        .unwrap();
        assert_eq!(upd.version, "0.2.0-beta.1");
        assert!(upd.prerelease);
    }

    #[test]
    fn parses_and_verifies_sha256sums() {
        let tmp = std::env::temp_dir().join("downtone_sha256_test.bin");
        std::fs::write(&tmp, b"downtone-update-payload").unwrap();

        // sha256("downtone-update-payload")
        let mut hasher = Sha256::new();
        hasher.update(b"downtone-update-payload");
        let expected: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        let sums = format!("\u{feff}{expected}  Downtone-Setup-0.2.0-x64.exe\n");
        let parsed = parse_sha256sums(&sums, "downtone-setup-0.2.0-x64.exe").unwrap();
        assert_eq!(parsed, expected);
        assert!(verify_sha256(&tmp, &parsed).is_ok());
        assert!(verify_sha256(&tmp, &"0".repeat(64)).is_err());

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn builds_safe_windows_updater_script() {
        let script = build_windows_updater_script(
            4242,
            Path::new(r"C:\Users\O'Connor\AppData\Local\Programs\Downtone\downtone.exe"),
            Path::new(r"C:\Temp\Downtone-Setup-0.2.0-x64.exe"),
            UpdateAssetKind::WindowsInstaller,
        );
        assert!(script.contains("$appPid = 4242"));
        assert!(script.contains("O''Connor"));
        assert!(script.contains("/VERYSILENT"));
        assert!(script.contains("update.log"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn spawns_detached_powershell_and_runs_script() {
        let dir = std::env::temp_dir().join(format!("downtone_ps_spawn_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("marker.txt");
        let script = dir.join("run.ps1");
        let marker_q = ps_single_quote(&marker.to_string_lossy());
        std::fs::write(
            &script,
            format!("Set-Content -Path {marker_q} -Value 'ran-ok' -NoNewline\r\n"),
        )
        .unwrap();

        spawn_detached_powershell(&script).unwrap();

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut content = String::new();
        while std::time::Instant::now() < deadline {
            if let Ok(s) = std::fs::read_to_string(&marker)
                && !s.is_empty()
            {
                content = s;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }

        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(content, "ran-ok");
    }
}
