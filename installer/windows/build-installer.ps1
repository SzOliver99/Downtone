<#
.SYNOPSIS
    Builds Downtone (release) and packages a native Windows .exe installer and portable ZIP using Inno Setup 6.

.PARAMETER SkipCargoBuild
    Reuses an existing target\release\downtone.exe instead of running `cargo build --release`.

.PARAMETER Version
    Optional version override (e.g. 0.1.1 or v0.1.1). Defaults to the version in Cargo.toml.

.EXAMPLE
    .\installer\windows\build-installer.ps1
#>
[CmdletBinding()]
param(
    [switch]$SkipCargoBuild,
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

function New-FastZip {
    param(
        [Parameter(Mandatory = $true)][string]$SourceDir,
        [Parameter(Mandatory = $true)][string]$DestinationZip
    )
    if (Test-Path $DestinationZip) {
        Remove-Item -Force $DestinationZip
    }
    $sevenZip = Get-Command 7z -ErrorAction SilentlyContinue
    if ($sevenZip) {
        Push-Location $SourceDir
        try {
            & $sevenZip.Source a -tzip -mx=5 -mmt=on $DestinationZip "*" | Out-Null
            if ($LASTEXITCODE -ne 0) {
                throw "7z failed to create $DestinationZip (exit code $LASTEXITCODE)"
            }
        } finally {
            Pop-Location
        }
    } elseif (Get-Command tar.exe -ErrorAction SilentlyContinue) {
        Push-Location $SourceDir
        try {
            & tar.exe -a -c -f $DestinationZip *
            if ($LASTEXITCODE -ne 0) {
                throw "tar.exe failed to create $DestinationZip (exit code $LASTEXITCODE)"
            }
        } finally {
            Pop-Location
        }
    } else {
        Compress-Archive -Path (Join-Path $SourceDir "*") -DestinationPath $DestinationZip -CompressionLevel Fastest
    }
}

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Push-Location $RepoRoot

try {
    # 1. Resolve package version (CLI override or Cargo.toml)
    if ($Version.Trim()) {
        $Version = $Version.Trim().TrimStart('v', 'V')
    } else {
        $CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
        if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
            $Version = $Matches[1]
        } else {
            throw "Could not parse package version from Cargo.toml"
        }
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

    # 3. Locate Inno Setup Compiler (ISCC.exe)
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

    # 4. Compile installer
    $DistDir = Join-Path $RepoRoot "dist"
    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

    $IssFile = Join-Path $PSScriptRoot "downtone.iss"
    $IsccArgs = @(
        "/DAppVersion=$Version",
        "/DSourceBinary=$ExePath",
        "/DOutputDir=$DistDir",
        $IssFile
    )

    Write-Host "==> Compiling installer with Inno Setup: $IsccPath" -ForegroundColor Cyan
    & $IsccPath @IsccArgs
    if ($LASTEXITCODE -ne 0) {
        throw "ISCC.exe failed with exit code $LASTEXITCODE"
    }

    # 5. Also create a portable ZIP archive alongside the installer
    $StagingDir = Join-Path $PSScriptRoot "staging"
    if (Test-Path $StagingDir) {
        Remove-Item -Recurse -Force $StagingDir
    }
    $PortableName = "Downtone-$Version-windows-x64-portable.zip"
    $PortableDir = Join-Path $StagingDir "portable"
    New-Item -ItemType Directory -Force -Path $PortableDir | Out-Null
    Copy-Item $ExePath (Join-Path $PortableDir "downtone.exe")
    $PortableZip = Join-Path $DistDir $PortableName
    New-FastZip -SourceDir $PortableDir -DestinationZip $PortableZip

    Write-Host ""
    Write-Host "==> Build complete! Output files in ${DistDir}:" -ForegroundColor Green
    Get-ChildItem $DistDir | Format-Table Name, @{Name="Size (MB)"; Expression={[math]::Round($_.Length / 1MB, 2)}} -AutoSize
}
finally {
    Pop-Location
}
