use anyhow::{Context, Result, anyhow};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::process::Stdio;
#[cfg(target_os = "linux")]
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::core::config::AppConfig;
use crate::core::updater::CURRENT_VERSION;

/// Prevent flashing console windows when spawning background CLI tools (`yt-dlp`, `ffmpeg`,
/// `winget`, `powershell`) from a Windows GUI (`windows_subsystem = "windows"`) process.
pub(crate) fn configure_background_command(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

/// Returns true for `winget install` / `winget upgrade` exit codes indicating the package was
/// installed/upgraded or is already up to date.
#[cfg(any(target_os = "windows", test))]
fn is_winget_installed_exit_code(code: Option<i32>) -> bool {
    const UPDATE_NOT_APPLICABLE: i32 = 0x8A15_002B_u32 as i32;
    const PACKAGE_ALREADY_INSTALLED: i32 = 0x8A15_0061_u32 as i32;
    matches!(
        code,
        Some(0 | UPDATE_NOT_APPLICABLE | PACKAGE_ALREADY_INSTALLED)
    )
}

/// Returns true for the `winget upgrade` exit code indicating the package is not installed via winget.
#[cfg(any(target_os = "windows", test))]
fn is_winget_not_found_exit_code(code: Option<i32>) -> bool {
    const NO_APPLICATIONS_FOUND: i32 = 0x8A15_0014_u32 as i32;
    matches!(code, Some(NO_APPLICATIONS_FOUND))
}

/// External binary dependencies required for downloading, extracting, and muxing media.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExternalTool {
    YtDlp,
    Ffmpeg,
}

impl ExternalTool {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "ffmpeg",
        }
    }

    pub fn binary_name(&self) -> &'static str {
        #[cfg(target_os = "windows")]
        {
            match self {
                Self::YtDlp => "yt-dlp.exe",
                Self::Ffmpeg => "ffmpeg.exe",
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            match self {
                Self::YtDlp => "yt-dlp",
                Self::Ffmpeg => "ffmpeg",
            }
        }
    }
}

/// Supported Linux system package managers for installing or upgrading `ffmpeg`.
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxPackageManager {
    Apt,
    Dnf,
    Pacman,
    Zypper,
    Apk,
}

#[cfg(any(target_os = "linux", test))]
impl LinuxPackageManager {
    #[cfg(target_os = "linux")]
    pub fn detect() -> Option<Self> {
        if which::which("apt-get").is_ok() {
            Some(Self::Apt)
        } else if which::which("dnf").is_ok() {
            Some(Self::Dnf)
        } else if which::which("pacman").is_ok() {
            Some(Self::Pacman)
        } else if which::which("zypper").is_ok() {
            Some(Self::Zypper)
        } else if which::which("apk").is_ok() {
            Some(Self::Apk)
        } else {
            None
        }
    }

    /// Human-readable install command shown in the sudo confirmation popup.
    pub fn display_command(&self) -> &'static str {
        match self {
            Self::Apt => "sudo apt-get update && sudo apt-get install -y ffmpeg",
            Self::Dnf => "sudo dnf install -y ffmpeg",
            Self::Pacman => "sudo pacman -S --noconfirm ffmpeg",
            Self::Zypper => "sudo zypper --non-interactive install ffmpeg",
            Self::Apk => "sudo apk add ffmpeg",
        }
    }

    /// Human-readable upgrade command shown in the sudo confirmation popup.
    pub fn display_upgrade_command(&self) -> &'static str {
        match self {
            Self::Apt => "sudo apt-get update && sudo apt-get install -y ffmpeg",
            Self::Dnf => "sudo dnf upgrade -y ffmpeg",
            Self::Pacman => "sudo pacman -S --noconfirm ffmpeg",
            Self::Zypper => "sudo zypper --non-interactive update ffmpeg",
            Self::Apk => "sudo apk upgrade ffmpeg",
        }
    }

    /// Non-interactive install shell snippet executed under `sudo -S -k -p "" sh -c <script>`.
    pub fn shell_install_script(&self) -> &'static str {
        match self {
            Self::Apt => {
                "DEBIAN_FRONTEND=noninteractive apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y ffmpeg"
            }
            Self::Dnf => "dnf install -y ffmpeg",
            Self::Pacman => "pacman -S --noconfirm ffmpeg",
            Self::Zypper => "zypper --non-interactive install ffmpeg",
            Self::Apk => "apk add ffmpeg",
        }
    }

    /// Non-interactive upgrade shell snippet executed under `sudo -S -k -p "" sh -c <script>`.
    pub fn shell_upgrade_script(&self) -> &'static str {
        match self {
            Self::Apt => {
                "DEBIAN_FRONTEND=noninteractive apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y ffmpeg"
            }
            Self::Dnf => "dnf upgrade -y ffmpeg",
            Self::Pacman => "pacman -S --noconfirm ffmpeg",
            Self::Zypper => "zypper --non-interactive update ffmpeg",
            Self::Apk => "apk upgrade ffmpeg",
        }
    }
}

/// Detection status for an external binary dependency.
#[derive(Debug, Clone)]
pub struct ToolStatus {
    pub tool: ExternalTool,
    pub installed: bool,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub hint: Option<String>,
}

/// Cross-platform dependency detection and provisioning trait.
#[async_trait]
pub trait DependencyProvisioner: Send + Sync {
    fn resolve_binary(&self, tool: ExternalTool, config: &AppConfig) -> Option<PathBuf>;
    async fn check_tool(&self, tool: ExternalTool, config: &AppConfig) -> ToolStatus;
    async fn check_all(&self, config: &AppConfig) -> Vec<ToolStatus> {
        let (yt, ff) = tokio::join!(
            self.check_tool(ExternalTool::YtDlp, config),
            self.check_tool(ExternalTool::Ffmpeg, config),
        );
        vec![yt, ff]
    }
    async fn install_or_update(
        &self,
        tool: ExternalTool,
        config: &AppConfig,
        sudo_password: Option<&str>,
    ) -> Result<ToolStatus>;
}

/// Default cross-platform provisioner (Linux, macOS, Windows).
#[derive(Debug, Clone)]
pub struct SystemProvisioner {
    managed_bin_dir: PathBuf,
}

impl SystemProvisioner {
    pub fn new(managed_bin_dir: PathBuf) -> Self {
        Self { managed_bin_dir }
    }

    pub fn default_location() -> Self {
        Self::new(AppConfig::managed_bin_dir())
    }

    /// Returns true if installing `tool` on the current platform should prompt for a sudo password.
    pub fn requires_sudo_password(tool: ExternalTool) -> bool {
        #[cfg(target_os = "linux")]
        {
            if tool != ExternalTool::Ffmpeg {
                return false;
            }
            let is_root = std::env::var("USER").as_deref() == Ok("root");
            !is_root && which::which("sudo").is_ok() && LinuxPackageManager::detect().is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = tool;
            false
        }
    }

    /// Returns the detected Linux package manager command for installing or updating `ffmpeg`.
    pub fn linux_ffmpeg_command(is_update: bool) -> Option<&'static str> {
        #[cfg(target_os = "linux")]
        {
            LinuxPackageManager::detect().map(|pm| {
                if is_update {
                    pm.display_upgrade_command()
                } else {
                    pm.display_command()
                }
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = is_update;
            None
        }
    }

    async fn read_version(&self, tool: ExternalTool, binary: &Path) -> Option<String> {
        let arg = match tool {
            ExternalTool::YtDlp => "--version",
            ExternalTool::Ffmpeg => "-version",
        };
        let mut cmd = Command::new(binary);
        cmd.arg(arg);
        configure_background_command(&mut cmd);
        let output = cmd.output().await.ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let first_line = stdout.lines().next()?.trim();
        if tool == ExternalTool::Ffmpeg {
            // e.g. "ffmpeg version 7.0.2 Copyright ..."
            let parts: Vec<&str> = first_line.split_whitespace().collect();
            if parts.len() >= 3 && parts[0] == "ffmpeg" && parts[1] == "version" {
                return Some(parts[2].to_string());
            }
        }
        Some(first_line.to_string())
    }

    fn install_hint(tool: ExternalTool) -> String {
        #[cfg(target_os = "linux")]
        {
            match tool {
                ExternalTool::YtDlp => {
                    "Click Install to download the latest standalone yt-dlp binary into Downtone's local bin folder.".to_string()
                }
                ExternalTool::Ffmpeg => {
                    if let Some(cmd) = Self::linux_ffmpeg_command(false) {
                        format!("Click Install to run: {cmd}")
                    } else {
                        "Install via your package manager: sudo apt install ffmpeg / sudo pacman -S ffmpeg / sudo dnf install ffmpeg".to_string()
                    }
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            match tool {
                ExternalTool::YtDlp => "Click Install or run: brew install yt-dlp".to_string(),
                ExternalTool::Ffmpeg => "Run: brew install ffmpeg".to_string(),
            }
        }
        #[cfg(target_os = "windows")]
        {
            match tool {
                ExternalTool::YtDlp => {
                    "Click Install or run: winget install yt-dlp.yt-dlp (restart Downtone if installed via winget)".to_string()
                }
                ExternalTool::Ffmpeg => {
                    "Click Install or run: winget install Gyan.FFmpeg (restart Downtone after installing to use ffmpeg)".to_string()
                }
            }
        }
    }

    async fn download_yt_dlp_binary(&self) -> Result<PathBuf> {
        tokio::fs::create_dir_all(&self.managed_bin_dir)
            .await
            .with_context(|| {
                format!(
                    "failed to create managed bin directory {}",
                    self.managed_bin_dir.display()
                )
            })?;

        let target_path = self.managed_bin_dir.join(ExternalTool::YtDlp.binary_name());

        #[cfg(target_os = "linux")]
        let download_url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp";
        #[cfg(target_os = "macos")]
        let download_url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos";
        #[cfg(target_os = "windows")]
        let download_url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";

        #[cfg(not(target_os = "windows"))]
        {
            let status = if which::which("curl").is_ok() {
                Command::new("curl")
                    .args(["-fsSL", download_url, "-o", &target_path.to_string_lossy()])
                    .status()
                    .await
                    .context("failed to spawn curl to download yt-dlp")?
            } else if which::which("wget").is_ok() {
                Command::new("wget")
                    .args(["-q", "-O", &target_path.to_string_lossy(), download_url])
                    .status()
                    .await
                    .context("failed to spawn wget to download yt-dlp")?
            } else {
                return Err(anyhow!(
                    "Neither curl nor wget is installed. Please install yt-dlp manually."
                ));
            };

            if !status.success() {
                return Err(anyhow!(
                    "Failed to download yt-dlp from {download_url} (exit code {:?})",
                    status.code()
                ));
            }

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let perms = std::fs::Permissions::from_mode(0o755);
                tokio::fs::set_permissions(&target_path, perms).await?;
            }
        }

        #[cfg(target_os = "windows")]
        {
            if which::which("winget").is_ok() {
                let mut cmd = Command::new("winget");
                cmd.args([
                    "install",
                    "-e",
                    "--id",
                    "yt-dlp.yt-dlp",
                    "--accept-package-agreements",
                    "--accept-source-agreements",
                ]);
                configure_background_command(&mut cmd);
                let status = cmd.status().await?;
                if status.success() {
                    return Ok(which::which("yt-dlp").unwrap_or(target_path));
                }
            }
            let mut cmd = Command::new("powershell");
            cmd.args([
                "-NoProfile",
                "-Command",
                &format!(
                    "Invoke-WebRequest -Uri '{download_url}' -OutFile '{}'",
                    target_path.to_string_lossy()
                ),
            ]);
            configure_background_command(&mut cmd);
            let status = cmd
                .status()
                .await
                .context("failed to run PowerShell Invoke-WebRequest")?;
            if !status.success() {
                return Err(anyhow!("Failed to download yt-dlp.exe"));
            }
        }

        Ok(target_path)
    }

    async fn install_ffmpeg_platform(
        &self,
        is_update: bool,
        sudo_password: Option<&str>,
    ) -> Result<()> {
        #[cfg(target_os = "windows")]
        {
            let _ = sudo_password;
            if which::which("winget").is_ok() {
                let subcmd = if is_update { "upgrade" } else { "install" };
                let mut cmd = Command::new("winget");
                cmd.args([
                    subcmd,
                    "-e",
                    "--id",
                    "Gyan.FFmpeg",
                    "--accept-package-agreements",
                    "--accept-source-agreements",
                ]);
                configure_background_command(&mut cmd);
                let status = cmd
                    .status()
                    .await
                    .context("failed to run winget for ffmpeg")?;
                if status.success() || is_winget_installed_exit_code(status.code()) {
                    return Ok(());
                }
                if is_update && is_winget_not_found_exit_code(status.code()) {
                    return Err(anyhow!(
                        "ffmpeg is not managed by winget. Update it using the tool you installed it with (or run: winget install Gyan.FFmpeg)."
                    ));
                }
            }
            if is_update {
                Err(anyhow!(
                    "Automatic ffmpeg update requires winget. Run: winget upgrade Gyan.FFmpeg"
                ))
            } else {
                Err(anyhow!(
                    "Automatic ffmpeg install requires winget. Run: winget install Gyan.FFmpeg (then restart Downtone)"
                ))
            }
        }

        #[cfg(target_os = "macos")]
        {
            let _ = sudo_password;
            let subcmd = if is_update { "upgrade" } else { "install" };
            if which::which("brew").is_ok() {
                let status = Command::new("brew")
                    .args([subcmd, "ffmpeg"])
                    .status()
                    .await
                    .with_context(|| format!("failed to run brew {subcmd} ffmpeg"))?;
                if status.success() {
                    return Ok(());
                }
            }
            Err(anyhow!(
                "Homebrew not found or failed. Run: brew {subcmd} ffmpeg"
            ))
        }

        #[cfg(target_os = "linux")]
        {
            let Some(pm) = LinuxPackageManager::detect() else {
                return Err(anyhow!(
                    "No supported package manager found (apt-get, dnf, pacman, zypper, apk). Please install ffmpeg manually and click Re-check."
                ));
            };

            let script = if is_update {
                pm.shell_upgrade_script()
            } else {
                pm.shell_install_script()
            };
            let is_root = std::env::var("USER").as_deref() == Ok("root");

            let output = if is_root {
                Command::new("sh")
                    .args(["-c", script])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .output()
                    .await
                    .context("failed to execute package manager as root")?
            } else if let Some(password) = sudo_password {
                let mut child = Command::new("sudo")
                    .args(["-S", "-k", "-p", "", "sh", "-c", script])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .context("failed to spawn sudo")?;

                if let Some(mut stdin) = child.stdin.take() {
                    let mut payload = format!("{password}\n");
                    let write_res = stdin.write_all(payload.as_bytes()).await;
                    let flush_res = stdin.flush().await;
                    // Best-effort clear temporary payload buffer before dropping
                    unsafe {
                        payload.as_bytes_mut().fill(0);
                    }
                    drop(stdin);
                    write_res.context("failed to pass password to sudo stdin")?;
                    flush_res.context("failed to flush sudo stdin")?;
                }

                child
                    .wait_with_output()
                    .await
                    .context("failed to wait for sudo ffmpeg installation")?
            } else {
                // Attempt non-interactive sudo (succeeds if NOPASSWD is configured)
                Command::new("sudo")
                    .args(["-n", "sh", "-c", script])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .output()
                    .await
                    .context("failed to run sudo -n")?
            };

            if output.status.success() {
                return Ok(());
            }

            let stderr = String::from_utf8_lossy(&output.stderr);
            let stderr_lower = stderr.to_ascii_lowercase();
            if stderr_lower.contains("incorrect password")
                || stderr_lower.contains("sorry, try again")
                || stderr_lower.contains("authentication failure")
                || stderr_lower.contains("a password is required")
            {
                return Err(anyhow!(
                    "Incorrect sudo password or authentication failed. Please try again."
                ));
            }

            let detail = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().to_string())
                .unwrap_or_else(|| format!("exit code {:?}", output.status.code()));

            Err(anyhow!("Package manager failed ({detail})"))
        }
    }
}

#[async_trait]
impl DependencyProvisioner for SystemProvisioner {
    fn resolve_binary(&self, tool: ExternalTool, config: &AppConfig) -> Option<PathBuf> {
        let override_path = match tool {
            ExternalTool::YtDlp => config.yt_dlp_path_override.as_ref(),
            ExternalTool::Ffmpeg => config.ffmpeg_path_override.as_ref(),
        };
        if let Some(path) = override_path
            && path.exists()
        {
            return Some(path.clone());
        }

        // Prefer tools bundled alongside the installed executable (e.g. `{app}\bin\yt-dlp.exe`)
        if let Ok(exe_path) = std::env::current_exe()
            && let Some(exe_dir) = exe_path.parent()
        {
            for candidate in [
                exe_dir.join("bin").join(tool.binary_name()),
                exe_dir.join(tool.binary_name()),
            ] {
                if candidate.exists() {
                    return Some(candidate);
                }
            }
        }

        let managed = self.managed_bin_dir.join(tool.binary_name());
        if managed.exists() {
            return Some(managed);
        }

        which::which(tool.binary_name())
            .or_else(|_| which::which(tool.display_name()))
            .ok()
    }

    async fn check_tool(&self, tool: ExternalTool, config: &AppConfig) -> ToolStatus {
        if let Some(path) = self.resolve_binary(tool, config) {
            let (version, latest_version) = tokio::join!(
                self.read_version(tool, &path),
                fetch_latest_stable_version(tool, config.proxy_url.as_deref()),
            );
            let update_available = match (version.as_deref(), latest_version.as_deref()) {
                (Some(inst), Some(lat)) => is_newer_version(inst, lat),
                _ => false,
            };
            ToolStatus {
                tool,
                installed: true,
                path: Some(path),
                version,
                latest_version,
                update_available,
                hint: None,
            }
        } else {
            ToolStatus {
                tool,
                installed: false,
                path: None,
                version: None,
                latest_version: None,
                update_available: false,
                hint: Some(Self::install_hint(tool)),
            }
        }
    }

    async fn install_or_update(
        &self,
        tool: ExternalTool,
        config: &AppConfig,
        sudo_password: Option<&str>,
    ) -> Result<ToolStatus> {
        match tool {
            ExternalTool::YtDlp => {
                // If already installed in managed bin, update in-place via self-update or re-download
                let managed = self.managed_bin_dir.join(tool.binary_name());
                if managed.exists() {
                    let mut cmd = Command::new(&managed);
                    cmd.arg("-U");
                    configure_background_command(&mut cmd);
                    let _ = cmd.status().await;
                } else {
                    self.download_yt_dlp_binary().await?;
                }
            }
            ExternalTool::Ffmpeg => {
                let is_update = self.resolve_binary(ExternalTool::Ffmpeg, config).is_some();
                self.install_ffmpeg_platform(is_update, sudo_password)
                    .await?;
            }
        }
        Ok(self.check_tool(tool, config).await)
    }
}

/// Extract leading dot-separated numeric version components (e.g. `2026.12.06` -> `[2026, 12, 6]`,
/// `9.1-full_build-www.gyan.dev` -> `[9, 1]`, `n8.0.1` -> `[8, 0, 1]`).
/// Returns `None` for nightly/git snapshot builds like `N-118234-g...` or `git-...`.
fn parse_numeric_version(raw: &str) -> Option<Vec<u64>> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("N-")
        || trimmed.to_ascii_lowercase().starts_with("git-")
    {
        return None;
    }
    let stripped = trimmed
        .trim_start_matches(['v', 'V', 'n', 'N'])
        .split(['-', '+', ' '])
        .next()?;
    let mut parts = Vec::new();
    for seg in stripped.split('.') {
        if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_digit()) {
            break;
        }
        parts.push(seg.parse::<u64>().ok()?);
    }
    if parts.len() >= 2 { Some(parts) } else { None }
}

/// Returns `true` when `latest` is strictly newer than `installed` by numeric version components.
pub fn is_newer_version(installed: &str, latest: &str) -> bool {
    let (Some(mut inst), Some(mut lat)) = (
        parse_numeric_version(installed),
        parse_numeric_version(latest),
    ) else {
        return false;
    };
    let len = inst.len().max(lat.len());
    inst.resize(len, 0);
    lat.resize(len, 0);
    lat > inst
}

async fn curl_get_text(url: &str, accept: &str, proxy: Option<&str>) -> Option<String> {
    let curl_bin = which::which("curl")
        .or_else(|_| which::which("curl.exe"))
        .ok()?;
    let user_agent = format!("Downtone/{CURRENT_VERSION}");
    let mut cmd = Command::new(curl_bin);
    cmd.args([
        "-fsSL",
        "--connect-timeout",
        "4",
        "--max-time",
        "6",
        "-H",
        &format!("Accept: {accept}"),
        "-H",
        &format!("User-Agent: {user_agent}"),
    ]);
    if let Some(p) = proxy.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--proxy", p]);
    }
    cmd.arg(url).stdout(Stdio::piped()).stderr(Stdio::null());
    configure_background_command(&mut cmd);
    let out = cmd.output().await.ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

async fn fetch_github_latest_tag(owner: &str, repo: &str, proxy: Option<&str>) -> Option<String> {
    let url = format!("https://api.github.com/repos/{owner}/{repo}/releases/latest");
    let raw = curl_get_text(&url, "application/vnd.github+json", proxy).await?;
    let json: serde_json::Value = serde_json::from_str(&raw).ok()?;
    json.get("tag_name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().trim_start_matches(['v', 'V']).to_string())
        .filter(|s| !s.is_empty())
}

async fn fetch_latest_stable_version(tool: ExternalTool, proxy: Option<&str>) -> Option<String> {
    match tool {
        ExternalTool::YtDlp => fetch_github_latest_tag("yt-dlp", "yt-dlp", proxy).await,
        ExternalTool::Ffmpeg => {
            if let Some(ver) = curl_get_text(
                "https://www.gyan.dev/ffmpeg/builds/release-version",
                "text/plain",
                proxy,
            )
            .await
                && parse_numeric_version(&ver).is_some()
            {
                return Some(ver);
            }
            fetch_github_latest_tag("GyanD", "codexffmpeg", proxy).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_non_interactive_linux_install_commands() {
        assert!(
            LinuxPackageManager::Apt
                .display_command()
                .contains("apt-get install -y ffmpeg")
        );
        assert!(
            LinuxPackageManager::Apt
                .shell_install_script()
                .contains("DEBIAN_FRONTEND=noninteractive")
        );
        assert_eq!(
            LinuxPackageManager::Pacman.shell_install_script(),
            "pacman -S --noconfirm ffmpeg"
        );
        assert_eq!(
            LinuxPackageManager::Dnf.shell_install_script(),
            "dnf install -y ffmpeg"
        );
    }

    #[test]
    fn builds_non_interactive_linux_upgrade_commands() {
        assert!(
            LinuxPackageManager::Apt
                .display_upgrade_command()
                .contains("apt-get install -y ffmpeg")
        );
        assert!(
            LinuxPackageManager::Apt
                .shell_upgrade_script()
                .contains("DEBIAN_FRONTEND=noninteractive")
        );
        assert_eq!(
            LinuxPackageManager::Dnf.display_upgrade_command(),
            "sudo dnf upgrade -y ffmpeg"
        );
        assert_eq!(
            LinuxPackageManager::Dnf.shell_upgrade_script(),
            "dnf upgrade -y ffmpeg"
        );
        assert_eq!(
            LinuxPackageManager::Zypper.shell_upgrade_script(),
            "zypper --non-interactive update ffmpeg"
        );
        assert_eq!(
            LinuxPackageManager::Apk.shell_upgrade_script(),
            "apk upgrade ffmpeg"
        );
    }

    #[test]
    fn recognizes_winget_installed_exit_codes() {
        assert!(is_winget_installed_exit_code(Some(0)));
        assert!(is_winget_installed_exit_code(Some(0x8A15_002B_u32 as i32)));
        assert!(is_winget_installed_exit_code(Some(0x8A15_0061_u32 as i32)));
        assert!(!is_winget_installed_exit_code(Some(1)));
        assert!(!is_winget_installed_exit_code(None));
    }

    #[test]
    fn recognizes_winget_not_found_exit_code() {
        assert!(is_winget_not_found_exit_code(Some(0x8A15_0014_u32 as i32)));
        assert!(!is_winget_not_found_exit_code(Some(0)));
        assert!(!is_winget_not_found_exit_code(Some(0x8A15_002B_u32 as i32)));
        assert!(!is_winget_not_found_exit_code(None));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_ffmpeg_hint_mentions_restart() {
        let hint = SystemProvisioner::install_hint(ExternalTool::Ffmpeg);
        assert!(hint.contains("winget install Gyan.FFmpeg"));
        assert!(hint.to_ascii_lowercase().contains("restart"));
    }

    #[test]
    fn compares_tool_stable_versions_accurately() {
        assert!(is_newer_version("2026.12.06", "2026.12.12"));
        assert!(!is_newer_version("2026.12.12", "2026.12.12"));
        assert!(!is_newer_version("2026.12.15", "2026.12.12"));

        assert!(!is_newer_version("9.1-full_build-www.gyan.dev", "9.1"));
        assert!(is_newer_version("8.0.1-full_build-www.gyan.dev", "9.1"));
        assert!(is_newer_version("7.0.2", "7.1"));
        assert!(!is_newer_version("N-118234-g1234567", "9.1"));
    }
}
