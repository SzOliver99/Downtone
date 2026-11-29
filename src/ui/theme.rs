use gpui_kit::{
    component::theme::{Theme, ThemeMode},
    *,
};

use crate::core::config::ThemePreference;

/// Detect the effective system appearance (`Dark` vs `Light`), including WSL2/WSLg where
/// Wayland/XDG portals normally default to `Light` regardless of Windows' dark mode setting.
pub fn detect_system_theme_mode(window: Option<&Window>, cx: &App) -> ThemeMode {
    #[cfg(target_os = "linux")]
    {
        if is_wsl() {
            if let Some(mode) = detect_wsl_windows_theme() {
                return mode;
            }
        }

        let appearance = window
            .map(|w| w.appearance())
            .unwrap_or_else(|| cx.window_appearance());
        let native_mode = ThemeMode::from(appearance);
        if native_mode.is_dark() {
            return ThemeMode::Dark;
        }

        if let Some(mode) = detect_linux_desktop_theme_hint() {
            return mode;
        }

        native_mode
    }

    #[cfg(not(target_os = "linux"))]
    {
        let appearance = window
            .map(|w| w.appearance())
            .unwrap_or_else(|| cx.window_appearance());
        ThemeMode::from(appearance)
    }
}

#[cfg(target_os = "linux")]
fn is_wsl() -> bool {
    if std::env::var_os("WSL_DISTRO_NAME").is_some() || std::env::var_os("WSL_INTEROP").is_some() {
        return true;
    }
    std::fs::read_to_string("/proc/version")
        .map(|v| v.to_ascii_lowercase().contains("microsoft"))
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn run_command_with_timeout(
    program: &std::ffi::OsStr,
    args: &[&str],
    timeout: std::time::Duration,
) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let mut out = String::new();
                if let Some(mut stdout) = child.stdout.take() {
                    let _ = stdout.read_to_string(&mut out);
                }
                return Some(out);
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn detect_wsl_windows_theme() -> Option<ThemeMode> {
    let reg_path = which::which("reg.exe")
        .ok()
        .or_else(|| {
            let fallback = std::path::PathBuf::from("/mnt/c/Windows/System32/reg.exe");
            fallback.exists().then_some(fallback)
        })?;

    let output = run_command_with_timeout(
        reg_path.as_os_str(),
        &[
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "/v",
            "AppsUseLightTheme",
        ],
        std::time::Duration::from_millis(800),
    )?;

    parse_windows_apps_use_light_theme(&output)
}

#[cfg(target_os = "linux")]
fn detect_linux_desktop_theme_hint() -> Option<ThemeMode> {
    if let Ok(gtk_theme) = std::env::var("GTK_THEME") {
        if let Some(mode) = parse_gtk_theme_hint(&gtk_theme) {
            return Some(mode);
        }
    }

    if let Ok(gsettings) = which::which("gsettings") {
        if let Some(out) = run_command_with_timeout(
            gsettings.as_os_str(),
            &["get", "org.gnome.desktop.interface", "color-scheme"],
            std::time::Duration::from_millis(400),
        ) {
            if let Some(mode) = parse_gsettings_color_scheme(&out) {
                return Some(mode);
            }
        }
    }

    None
}

#[cfg(any(target_os = "linux", test))]
fn parse_windows_apps_use_light_theme(output: &str) -> Option<ThemeMode> {
    for line in output.lines() {
        if line.to_ascii_lowercase().contains("appsuselighttheme") {
            let token = line.split_whitespace().last()?.trim().to_ascii_lowercase();
            return match token.as_str() {
                "0x0" | "0" => Some(ThemeMode::Dark),
                "0x1" | "1" => Some(ThemeMode::Light),
                _ => None,
            };
        }
    }
    None
}

#[cfg(any(target_os = "linux", test))]
fn parse_gtk_theme_hint(gtk_theme: &str) -> Option<ThemeMode> {
    let lower = gtk_theme.trim().to_ascii_lowercase();
    if lower.ends_with(":dark") || lower.ends_with("-dark") {
        Some(ThemeMode::Dark)
    } else if lower.ends_with(":light") || lower.ends_with("-light") {
        Some(ThemeMode::Light)
    } else {
        None
    }
}

#[cfg(any(target_os = "linux", test))]
fn parse_gsettings_color_scheme(output: &str) -> Option<ThemeMode> {
    let lower = output.trim().to_ascii_lowercase();
    if lower.contains("prefer-dark") {
        Some(ThemeMode::Dark)
    } else if lower.contains("prefer-light") {
        Some(ThemeMode::Light)
    } else {
        None
    }
}

/// Apply the cURLFetch-inspired neutral minimalist theme tokens (OKLCH neutral surfaces,
/// clean crisp borders, 10px radius, subtle indigo accent in dark sidebar) on top of
/// `gpui-component`'s theme system.
pub fn apply_theme(pref: ThemePreference, window: Option<&mut Window>, cx: &mut App) {
    let target_mode = match pref {
        ThemePreference::System => detect_system_theme_mode(window.as_deref(), cx),
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::Dark => ThemeMode::Dark,
    };

    Theme::change(target_mode, window, cx);

    // Apply cURLFetch palette refinements in a second `Theme::update` pass so they
    // layer cleanly over the freshly loaded light/dark mode tokens.
    Theme::update(cx, |theme| {
        theme.radius = px(10.0);
        theme.radius_lg = px(14.0);
        theme.shadow = true;

        if theme.is_dark() {
            // cURLFetch dark palette (zinc/neutral deep charcoal + crisp subtle borders + indigo sidebar accent)
            theme.colors.background = rgb(0x0b0b0d).into();
            theme.colors.foreground = rgb(0xfafafa).into();
            theme.colors.sidebar = rgb(0x121216).into();
            theme.colors.sidebar_foreground = rgb(0xf4f4f5).into();
            theme.colors.sidebar_border = rgb(0x232329).into();
            theme.colors.sidebar_accent = rgb(0x1e1e24).into();
            theme.colors.sidebar_accent_foreground = rgb(0xfafafa).into();
            theme.colors.sidebar_primary = rgb(0x6366f1).into();
            theme.colors.sidebar_primary_foreground = rgb(0xffffff).into();
            theme.colors.border = rgb(0x27272a).into();
            theme.colors.muted = rgb(0x18181b).into();
            theme.colors.muted_foreground = rgb(0xa1a1aa).into();
            theme.colors.secondary = rgb(0x1f1f24).into();
            theme.colors.secondary_foreground = rgb(0xf4f4f5).into();
            theme.colors.primary = rgb(0xf4f4f5).into();
            theme.colors.primary_foreground = rgb(0x09090b).into();
            theme.colors.table = rgb(0x111114).into();
            theme.colors.table_head = rgb(0x16161a).into();
            theme.colors.table_head_foreground = rgb(0xa1a1aa).into();
            theme.colors.table_hover = rgb(0x1a1a20).into();
            theme.colors.table_row_border = rgb(0x222228).into();
            theme.colors.progress_bar = rgb(0x6366f1).into();
        } else {
            // cURLFetch light palette (pure white canvas, soft neutral sidebar, charcoal primary CTA)
            theme.colors.background = rgb(0xffffff).into();
            theme.colors.foreground = rgb(0x09090b).into();
            theme.colors.sidebar = rgb(0xfafafa).into();
            theme.colors.sidebar_foreground = rgb(0x09090b).into();
            theme.colors.sidebar_border = rgb(0xe4e4e7).into();
            theme.colors.sidebar_accent = rgb(0xf4f4f5).into();
            theme.colors.sidebar_accent_foreground = rgb(0x09090b).into();
            theme.colors.sidebar_primary = rgb(0x18181b).into();
            theme.colors.sidebar_primary_foreground = rgb(0xfafafa).into();
            theme.colors.border = rgb(0xe4e4e7).into();
            theme.colors.muted = rgb(0xf4f4f5).into();
            theme.colors.muted_foreground = rgb(0x71717a).into();
            theme.colors.secondary = rgb(0xf4f4f5).into();
            theme.colors.secondary_foreground = rgb(0x18181b).into();
            theme.colors.primary = rgb(0x18181b).into();
            theme.colors.primary_foreground = rgb(0xfafafa).into();
            theme.colors.table = rgb(0xffffff).into();
            theme.colors.table_head = rgb(0xfafafa).into();
            theme.colors.table_head_foreground = rgb(0x71717a).into();
            theme.colors.table_hover = rgb(0xf4f4f5).into();
            theme.colors.table_row_border = rgb(0xe4e4e7).into();
            theme.colors.progress_bar = rgb(0x18181b).into();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        ThemeMode, parse_gsettings_color_scheme, parse_gtk_theme_hint,
        parse_windows_apps_use_light_theme,
    };

    #[test]
    fn parses_windows_registry_apps_use_light_theme() {
        let dark_out = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\r\n    AppsUseLightTheme    REG_DWORD    0x0\r\n";
        assert_eq!(parse_windows_apps_use_light_theme(dark_out), Some(ThemeMode::Dark));

        let light_out = "    AppsUseLightTheme    REG_DWORD    0x1\n";
        assert_eq!(parse_windows_apps_use_light_theme(light_out), Some(ThemeMode::Light));

        assert_eq!(parse_windows_apps_use_light_theme("ERROR: not found"), None);
    }

    #[test]
    fn parses_linux_theme_hints() {
        assert_eq!(parse_gtk_theme_hint("Adwaita:dark"), Some(ThemeMode::Dark));
        assert_eq!(parse_gtk_theme_hint("Yaru-dark"), Some(ThemeMode::Dark));
        assert_eq!(parse_gtk_theme_hint("Adwaita:light"), Some(ThemeMode::Light));
        assert_eq!(parse_gtk_theme_hint("Adwaita"), None);

        assert_eq!(parse_gsettings_color_scheme("'prefer-dark'\n"), Some(ThemeMode::Dark));
        assert_eq!(parse_gsettings_color_scheme("'prefer-light'\n"), Some(ThemeMode::Light));
        assert_eq!(parse_gsettings_color_scheme("'default'\n"), None);
    }
}
