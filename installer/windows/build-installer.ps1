<#
.SYNOPSIS
    Builds Downtone (release) and packages a native Windows .exe installer using Inno Setup 6.

.PARAMETER BundleTools
    Downloads the latest official yt-dlp.exe and ffmpeg.exe (Gyan essentials) and bundles them
    into {app}\bin so Downtone works immediately offline after installation.

.PARAMETER SkipCargoBuild
    Reuses an existing target\release\downtone.exe instead of running `cargo build --release`.

.EXAMPLE
    .\installer\windows\build-installer.ps1
.EXAMPLE
    .\installer\windows\build-installer.ps1 -BundleTools
#>
[CmdletBinding()]
param(
    [switch]$BundleTools,
    [switch]$SkipCargoBuild
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Push-Location $RepoRoot

try {
    # 1. Read package version from Cargo.toml
    $CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
    if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        throw "Could not parse package version from Cargo.toml"
    }
    Write-Host "==> Building Downtone v$Version for Windows (x64)" -ForegroundColor Cyan

    # 2. Build release binary
    $ExePath = Join-Path $RepoRoot "target\release\downtone.exe"
    if (-not $SkipCargoBuild) {
        Write-Host "==> Running cargo build --release..." -ForegroundColor Cyan
        cargo build --release
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release failed with exit code $LASTEXITCODE"
        }
    }
    if (-not (Test-Path $ExePath)) {
        throw "Expected release binary at $ExePath"
    }

    # 3. Optionally download and stage yt-dlp.exe + ffmpeg.exe
    $StagingDir = Join-Path $PSScriptRoot "staging"
    $StagingBinDir = Join-Path $StagingDir "bin"
    if (Test-Path $StagingDir) {
        Remove-Item -Recurse -Force $StagingDir
    }

    if ($BundleTools) {
        New-Item -ItemType Directory -Force -Path $StagingBinDir | Out-Null

        $YtDlpDest = Join-Path $StagingBinDir "yt-dlp.exe"
        Write-Host "==> Downloading latest yt-dlp.exe..." -ForegroundColor Cyan
        Invoke-WebRequest `
            -Uri "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" `
            -OutFile $YtDlpDest

        $FfmpegZip = Join-Path $StagingDir "ffmpeg-release-essentials.zip"
        $FfmpegExtract = Join-Path $StagingDir "ffmpeg-extract"
        Write-Host "==> Downloading latest ffmpeg essentials (Windows x64)..." -ForegroundColor Cyan
        Invoke-WebRequest `
            -Uri "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip" `
            -OutFile $FfmpegZip

        Expand-Archive -Path $FfmpegZip -DestinationPath $FfmpegExtract -Force
        $FfmpegExe = Get-ChildItem -Path $FfmpegExtract -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
        $FfprobeExe = Get-ChildItem -Path $FfmpegExtract -Recurse -Filter "ffprobe.exe" | Select-Object -First 1
        if (-not $FfmpegExe) {
            throw "ffmpeg.exe not found inside downloaded archive"
        }
        Copy-Item $FfmpegExe.FullName (Join-Path $StagingBinDir "ffmpeg.exe")
        if ($FfprobeExe) {
            Copy-Item $FfprobeExe.FullName (Join-Path $StagingBinDir "ffprobe.exe")
        }
        Remove-Item -Force $FfmpegZip
        Remove-Item -Recurse -Force $FfmpegExtract
    }

    # 4. Locate Inno Setup Compiler (ISCC.exe)
    $IsccCandidates = @(
        (Get-Command iscc -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles}\Inno Setup 6\ISCC.exe",
        "${env:LOCALAPPDATA}\Programs\Inno Setup 6\ISCC.exe"
    ) | Where-Object { $_ -and (Test-Path $_) }

    $IsccPath = $IsccCandidates | Select-Object -First 1
    if (-not $IsccPath) {
        throw "Inno Setup 6 (ISCC.exe) not found. Install it with: winget install -e --id JRSoftware.InnoSetup"
    }

    # 5. Compile installer
    $DistDir = Join-Path $RepoRoot "dist"
    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

    $IssFile = Join-Path $PSScriptRoot "downtone.iss"
    $IsccArgs = @(
        "/DAppVersion=$Version",
        "/DSourceBinary=$ExePath",
        "/DOutputDir=$DistDir"
    )
    if ($BundleTools) {
        $IsccArgs += "/DBundleTools=1"
    }
    $IsccArgs += $IssFile

    Write-Host "==> Compiling installer with Inno Setup: $IsccPath" -ForegroundColor Cyan
    & $IsccPath @IsccArgs
    if ($LASTEXITCODE -ne 0) {
        throw "ISCC.exe failed with exit code $LASTEXITCODE"
    }

    # 6. Also create a portable ZIP archive alongside the installer
    $PortableName = if ($BundleTools) { "Downtone-$Version-windows-x64-full.zip" } else { "Downtone-$Version-windows-x64-portable.zip" }
    $PortableDir = Join-Path $StagingDir "portable"
    New-Item -ItemType Directory -Force -Path $PortableDir | Out-Null
    Copy-Item $ExePath (Join-Path $PortableDir "downtone.exe")
    if ($BundleTools -and (Test-Path $StagingBinDir)) {
        Copy-Item -Recurse $StagingBinDir (Join-Path $PortableDir "bin")
    }
    $PortableZip = Join-Path $DistDir $PortableName
    if (Test-Path $PortableZip) {
        Remove-Item -Force $PortableZip
    }
    Compress-Archive -Path (Join-Path $PortableDir "*") -DestinationPath $PortableZip -CompressionLevel Optimal

    Write-Host ""
    Write-Host "==> Build complete! Output files in ${DistDir}:" -ForegroundColor Green
    Get-ChildItem $DistDir | Format-Table Name, @{Name="Size (MB)"; Expression={[math]::Round($_.Length / 1MB, 2)}} -AutoSize
}
finally {
    Pop-Location
}
