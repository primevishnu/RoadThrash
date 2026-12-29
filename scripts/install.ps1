#Requires -Version 5.1
<#
.SYNOPSIS
    Zero-admin per-user installer for ROAD THRASH: WGSL.
.DESCRIPTION
    Deploys road_thrash_wgpu.exe, README.md, LICENSE (and supporting metadata/uninstaller)
    into %LOCALAPPDATA%\Programs\RoadThrashWGSL, creates a Start Menu shortcut and optional
    Desktop shortcut, and registers a per-user HKCU Uninstall entry.
.PARAMETER Desktop
    Also create a Desktop shortcut.
.PARAMETER Silent
    Suppress non-error console output for automated deployments.
.PARAMETER SourceDir
    Optional explicit directory containing road_thrash_wgpu.exe.
.PARAMETER InstallDir
    Optional override for the installation directory (defaults to %LOCALAPPDATA%\Programs\RoadThrashWGSL).
#>
[CmdletBinding()]
param(
    [switch]$Desktop,
    [switch]$Silent,
    [string]$SourceDir,
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\RoadThrashWGSL')
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Write-Info {
    param([string]$Message)
    if (-not $Silent) {
        Write-Host $Message
    }
}

$AppName        = 'ROAD THRASH: WGSL'
$ExeName        = 'road_thrash_wgpu.exe'
$DisplayVersion = '1.0.0'
$Publisher      = 'Road Thrash Studios'
$UninstallKey   = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RoadThrashWGSL'
$ShortcutName   = 'ROAD THRASH WGSL.lnk'

$repoRoot = Split-Path -Parent $PSScriptRoot

# Resolve source executable
$exeCandidates = New-Object 'System.Collections.Generic.List[string]'
if (-not [string]::IsNullOrWhiteSpace($SourceDir)) {
    $exeCandidates.Add((Join-Path $SourceDir $ExeName))
} else {
    $exeCandidates.Add((Join-Path $PSScriptRoot $ExeName))
    $exeCandidates.Add((Join-Path $repoRoot "dist\$ExeName"))
    $exeCandidates.Add((Join-Path $repoRoot "target\release\$ExeName"))
}

$sourceExe = $null
foreach ($cand in $exeCandidates) {
    if (Test-Path -LiteralPath $cand -PathType Leaf) {
        $sourceExe = (Resolve-Path -LiteralPath $cand).Path
        break
    }
}

if (-not $sourceExe) {
    throw "Could not locate $ExeName. Checked: $($exeCandidates -join '; ')"
}

$resolvedSourceDir = Split-Path -Parent $sourceExe

# Copy uninstaller script alongside installed app
$uninstallSrc = Join-Path $PSScriptRoot 'uninstall.ps1'
if (-not (Test-Path -LiteralPath $uninstallSrc -PathType Leaf)) {
    $uninstallSrc = Join-Path $resolvedSourceDir 'uninstall.ps1'
}
if (-not (Test-Path -LiteralPath $uninstallSrc -PathType Leaf)) {
    throw 'The release is missing uninstall.ps1. Extract the full package and try again.'
}

$InstallDir = [IO.Path]::GetFullPath($InstallDir).TrimEnd('\')
$localAppData = [IO.Path]::GetFullPath($env:LOCALAPPDATA).TrimEnd('\')
if (-not $InstallDir.StartsWith($localAppData + '\', [StringComparison]::OrdinalIgnoreCase) -or
    -not [IO.Path]::GetFileName($InstallDir).Equals('RoadThrashWGSL', [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Use a RoadThrashWGSL directory within LocalAppData.'
}
$targetExe = Join-Path $InstallDir $ExeName
$installed = Get-ItemProperty -LiteralPath $UninstallKey -Name InstallLocation -ErrorAction SilentlyContinue
if ($installed -and $installed.InstallLocation -ne $InstallDir) {
    throw "Road Thrash is already installed at $($installed.InstallLocation). Uninstall it before changing the location."
}
if (Get-Process -Name 'road_thrash_wgpu' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $targetExe }) {
    throw 'Close the installed copy of Road Thrash before updating.'
}
if ($sourceExe -eq $targetExe) {
    throw 'Choose a release folder outside the installation directory as the source.'
}

Write-Info "Installing $AppName v$DisplayVersion to $InstallDir ..."
if (-not (Test-Path -LiteralPath $InstallDir)) {
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
}

$stagedExe = Join-Path $InstallDir ('.staging-' + [Guid]::NewGuid().ToString('N') + '.exe')
try {
    Copy-Item -LiteralPath $sourceExe -Destination $stagedExe
    if (Test-Path -LiteralPath $targetExe) {
        [IO.File]::Replace($stagedExe, $targetExe, [NullString]::Value)
    } else {
        [IO.File]::Move($stagedExe, $targetExe)
    }
} finally {
    if (Test-Path -LiteralPath $stagedExe) {
        Remove-Item -LiteralPath $stagedExe -Force
    }
}

# Copy companion docs if present alongside binary or in repo root
$docFiles = @('README.md', 'LICENSE', 'CHANGELOG.md', 'SECURITY.md', 'RELEASE.md')
foreach ($doc in $docFiles) {
    $docSrc = Join-Path $resolvedSourceDir $doc
    if (-not (Test-Path -LiteralPath $docSrc -PathType Leaf)) {
        $docSrc = Join-Path $repoRoot $doc
    }
    if (Test-Path -LiteralPath $docSrc -PathType Leaf) {
        Copy-Item -LiteralPath $docSrc -Destination (Join-Path $InstallDir $doc) -Force
    }
}

# Copy uninstaller script alongside installed app.
$targetUninstall = Join-Path $InstallDir 'uninstall.ps1'
if (Test-Path -LiteralPath $uninstallSrc -PathType Leaf) {
    if ($uninstallSrc -ne $targetUninstall) {
        Copy-Item -LiteralPath $uninstallSrc -Destination $targetUninstall -Force
    }
}

# Create Start Menu shortcut
$startMenuDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
if (-not (Test-Path -LiteralPath $startMenuDir)) {
    New-Item -ItemType Directory -Path $startMenuDir -Force | Out-Null
}
$startMenuLink = Join-Path $startMenuDir $ShortcutName

$wsh = New-Object -ComObject WScript.Shell
try {
    $sc = $wsh.CreateShortcut($startMenuLink)
    $sc.TargetPath = $targetExe
    $sc.WorkingDirectory = $InstallDir
    $sc.Description = "$AppName - 3D motorcycle racing"
    $sc.IconLocation = "$targetExe,0"
    $sc.Save()
    Write-Info "Created Start Menu shortcut: $startMenuLink"

    if ($Desktop) {
        $desktopDir = [Environment]::GetFolderPath('Desktop')
        if (-not [string]::IsNullOrWhiteSpace($desktopDir) -and (Test-Path -LiteralPath $desktopDir)) {
            $desktopLink = Join-Path $desktopDir $ShortcutName
            $dsc = $wsh.CreateShortcut($desktopLink)
            $dsc.TargetPath = $targetExe
            $dsc.WorkingDirectory = $InstallDir
            $dsc.Description = "$AppName - 3D motorcycle racing"
            $dsc.IconLocation = "$targetExe,0"
            $dsc.Save()
            Write-Info "Created Desktop shortcut: $desktopLink"
        }
    }
}
finally {
    [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($wsh)
}

# Compute estimated installed size in KB
$totalBytes = (Get-ChildItem -LiteralPath $InstallDir -File -Recurse | Measure-Object -Property Length -Sum).Sum
if (-not $totalBytes) { $totalBytes = 0 }
$estimatedSizeKb = [int][Math]::Ceiling($totalBytes / 1024.0)

# Extract version from PE metadata if available
try {
    $fvi = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($targetExe)
    if (-not [string]::IsNullOrWhiteSpace($fvi.ProductVersion)) {
        $DisplayVersion = $fvi.ProductVersion.Trim()
    }
}
catch {
    # Keep default DisplayVersion
}

# Register per-user HKCU Uninstall entry (zero admin required)
if (-not (Test-Path -LiteralPath $UninstallKey)) {
    New-Item -Path $UninstallKey -Force | Out-Null
}

$uninstallCmd = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$targetUninstall`" -InstallDir `"$InstallDir`""
$quietUninstallCmd = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$targetUninstall`" -InstallDir `"$InstallDir`" -Silent"

Set-ItemProperty -Path $UninstallKey -Name 'DisplayName' -Value $AppName -Type String
Set-ItemProperty -Path $UninstallKey -Name 'DisplayVersion' -Value $DisplayVersion -Type String
Set-ItemProperty -Path $UninstallKey -Name 'Publisher' -Value $Publisher -Type String
Set-ItemProperty -Path $UninstallKey -Name 'InstallLocation' -Value $InstallDir -Type String
Set-ItemProperty -Path $UninstallKey -Name 'DisplayIcon' -Value "$targetExe,0" -Type String
Set-ItemProperty -Path $UninstallKey -Name 'UninstallString' -Value $uninstallCmd -Type String
Set-ItemProperty -Path $UninstallKey -Name 'QuietUninstallString' -Value $quietUninstallCmd -Type String
Set-ItemProperty -Path $UninstallKey -Name 'InstallDate' -Value (Get-Date -Format 'yyyyMMdd') -Type String
Set-ItemProperty -Path $UninstallKey -Name 'EstimatedSize' -Value $estimatedSizeKb -Type DWord
Set-ItemProperty -Path $UninstallKey -Name 'NoModify' -Value 1 -Type DWord
Set-ItemProperty -Path $UninstallKey -Name 'NoRepair' -Value 1 -Type DWord

Write-Info "Registered per-user uninstall entry: $UninstallKey"
Write-Info "Installation complete. Launch '$AppName' from the Start Menu or run:"
Write-Info "  $targetExe"
