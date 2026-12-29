#Requires -Version 5.1
<#
.SYNOPSIS
    Zero-admin per-user uninstaller for ROAD THRASH: WGSL.
.DESCRIPTION
    Removes program files from %LOCALAPPDATA%\Programs\RoadThrashWGSL, deletes Start Menu
    and Desktop shortcuts, and removes the HKCU Uninstall registry entry.
.PARAMETER PurgeData
    Also delete user save/log data under %LOCALAPPDATA%\RoadThrashWGSL.
.PARAMETER Silent
    Suppress non-error console output.
.PARAMETER InstallDir
    Optional override for the installation directory.
#>
[CmdletBinding()]
param(
    [switch]$PurgeData,
    [switch]$Silent,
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

$AppName      = 'ROAD THRASH: WGSL'
$UninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RoadThrashWGSL'
$ShortcutName = 'ROAD THRASH WGSL.lnk'
$DataDir      = Join-Path $env:LOCALAPPDATA 'RoadThrashWGSL'

$normalizedInstall = [IO.Path]::GetFullPath($InstallDir).TrimEnd('\')
$normalizedLocalApp = [IO.Path]::GetFullPath($env:LOCALAPPDATA).TrimEnd('\')
if (-not $normalizedInstall.StartsWith($normalizedLocalApp + '\', [StringComparison]::OrdinalIgnoreCase) -or
    -not [IO.Path]::GetFileName($normalizedInstall).Equals('RoadThrashWGSL', [StringComparison]::OrdinalIgnoreCase)) {
    throw "Unexpected installation directory: $normalizedInstall"
}
$registration = Get-ItemProperty -LiteralPath $UninstallKey -Name InstallLocation -ErrorAction SilentlyContinue
if ($registration -and $registration.InstallLocation -ne $normalizedInstall) {
    throw "The registered install is at $($registration.InstallLocation). Use its registered uninstall command."
}
$targetExe = Join-Path $normalizedInstall 'road_thrash_wgpu.exe'
if (Get-Process -Name 'road_thrash_wgpu' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $targetExe }) {
    throw 'Close Road Thrash before uninstalling.'
}

# Remove only files owned by this package.
foreach ($name in @('road_thrash_wgpu.exe', 'README.md', 'LICENSE', 'CHANGELOG.md', 'SECURITY.md', 'RELEASE.md', 'uninstall.ps1')) {
    $ownedFile = Join-Path $normalizedInstall $name
    if (Test-Path -LiteralPath $ownedFile -PathType Leaf) {
        Remove-Item -LiteralPath $ownedFile -Force
    }
}
if ((Test-Path -LiteralPath $normalizedInstall -PathType Container) -and
    -not (Get-ChildItem -LiteralPath $normalizedInstall -Force | Select-Object -First 1)) {
    [IO.Directory]::Delete($normalizedInstall, $false)
}

if ($registration) {
    $shortcuts = @(Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$ShortcutName")
    $desktop = [Environment]::GetFolderPath('Desktop')
    if ($desktop) { $shortcuts += Join-Path $desktop $ShortcutName }
    foreach ($shortcut in $shortcuts) {
        if (Test-Path -LiteralPath $shortcut -PathType Leaf) {
            Remove-Item -LiteralPath $shortcut -Force
        }
    }
    Remove-Item -LiteralPath $UninstallKey -Force
}

if ($PurgeData -and (Test-Path -LiteralPath $DataDir -PathType Container)) {
    $dataItem = Get-Item -LiteralPath $DataDir -Force
    $expected = Join-Path $normalizedLocalApp 'RoadThrashWGSL'
    if ($dataItem.FullName -ne $expected -or ($dataItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unexpected user data directory: $($dataItem.FullName)"
    }
    Remove-Item -LiteralPath $dataItem.FullName -Recurse -Force
    Write-Info 'Removed user data.'
} else {
    Write-Info 'User data preserved.'
}
Write-Info 'Road Thrash was uninstalled.'
