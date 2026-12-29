#Requires -Version 5.1
<#
.SYNOPSIS
    Automated release verification gate for ROAD THRASH: WGSL.
.DESCRIPTION
    Runs unit tests, builds the release binary, validates CLI switches
    (--version, --diag, --snapshot), inspects embedded Win32 PE metadata and icon
    resources, stages release artifacts into dist\, writes dist\SHA256SUMS.txt,
    and prints a structured PASS/FAIL summary table.
.PARAMETER SkipTests
    Skip running cargo test.
.PARAMETER SkipBuild
    Skip running cargo build --release.
.PARAMETER UseDebugTests
    Run `cargo test` instead of `cargo test --release`.
.PARAMETER DistDir
    Output distribution directory (defaults to <repo>\dist).
#>
[CmdletBinding()]
param(
    [switch]$SkipTests,
    [switch]$SkipBuild,
    [switch]$UseDebugTests,
    [string]$DistDir,
    [string]$SnapshotDir
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Drawing

$repoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($DistDir)) {
    $DistDir = Join-Path $repoRoot 'dist'
}

$exePath = Join-Path $repoRoot 'target\release\road_thrash_wgpu.exe'
$results = New-Object 'System.Collections.Generic.List[object]'
$failedCount = 0

function Add-GateResult {
    param(
        [string]$Gate,
        [ValidateSet('PASS', 'FAIL', 'SKIP')]
        [string]$Status,
        [string]$Details
    )
    if ($Status -eq 'FAIL') {
        $script:failedCount++
    }
    $script:results.Add([pscustomobject]@{
        Gate    = $Gate
        Status  = $Status
        Details = $Details
    })
}

# Win32 ExtractIconEx check to verify real embedded icon resource inside PE binary
$nativeTypeDef = @'
using System;
using System.Runtime.InteropServices;
public static class PeIconProbe {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    public static extern uint ExtractIconEx(string lpszFile, int nIconIndex, IntPtr[] phiconLarge, IntPtr[] phiconSmall, uint nIcons);
}
'@
if (-not ('PeIconProbe' -as [type])) {
    Add-Type -TypeDefinition $nativeTypeDef -Language CSharp | Out-Null
}

function Invoke-ProcessCapture {
    param(
        [string]$FilePath,
        [string[]]$Arguments,
        [string]$WorkingDirectory,
        [int]$TimeoutSeconds = 180
    )
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FilePath
    $psi.Arguments = ($Arguments -join ' ')
    $psi.WorkingDirectory = $WorkingDirectory
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    [void]$proc.Start()

    $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
    $stderrTask = $proc.StandardError.ReadToEndAsync()

    $finished = $proc.WaitForExit($TimeoutSeconds * 1000)
    if (-not $finished) {
        try { $proc.Kill() } catch { }
        return [pscustomobject]@{
            ExitCode = -1
            TimedOut = $true
            StdOut   = ''
            StdErr   = "Timed out after $TimeoutSeconds seconds"
        }
    }

    $proc.WaitForExit()
    return [pscustomobject]@{
        ExitCode = $proc.ExitCode
        TimedOut = $false
        StdOut   = $stdoutTask.Result.Trim()
        StdErr   = $stderrTask.Result.Trim()
    }
}

Push-Location -LiteralPath $repoRoot
$tempSnapDir = $null
$version = $null
try {
    # 1. Cargo tests
    if ($SkipTests) {
        Add-GateResult -Gate 'cargo test' -Status 'SKIP' -Details 'Skipped via -SkipTests'
    } else {
        $testArgs = if ($UseDebugTests) { @('test', '--locked') } else { @('test', '--release', '--locked') }
        $label = 'cargo ' + ($testArgs -join ' ')
        Write-Host "Running $label ..."
        & cargo @testArgs
        if ($LASTEXITCODE -eq 0) {
            Add-GateResult -Gate $label -Status 'PASS' -Details 'Exit code 0'
        } else {
            Add-GateResult -Gate $label -Status 'FAIL' -Details "Exit code $LASTEXITCODE"
        }
    }

    # 2. Release build
    if ($SkipBuild) {
        Add-GateResult -Gate 'cargo build --release' -Status 'SKIP' -Details 'Skipped via -SkipBuild'
    } else {
        Write-Host 'Running cargo build --release ...'
        & cargo build --release --locked
        if ($LASTEXITCODE -eq 0) {
            Add-GateResult -Gate 'cargo build --release' -Status 'PASS' -Details 'Exit code 0'
        } else {
            Add-GateResult -Gate 'cargo build --release' -Status 'FAIL' -Details "Exit code $LASTEXITCODE"
        }
    }

    # 3. Binary existence & size
    if (Test-Path -LiteralPath $exePath -PathType Leaf) {
        $exeSizeMb = [Math]::Round((Get-Item -LiteralPath $exePath).Length / 1MB, 2)
        Add-GateResult -Gate 'Release binary exists' -Status 'PASS' -Details "$exeSizeMb MB ($exePath)"
    } else {
        Add-GateResult -Gate 'Release binary exists' -Status 'FAIL' -Details "Missing $exePath"
    }

    if ($failedCount -eq 0 -and (Test-Path -LiteralPath $exePath -PathType Leaf)) {
        # 4. CLI: --version
        Write-Host 'Checking --version ...'
        $verRes = Invoke-ProcessCapture -FilePath $exePath -Arguments @('--version') -WorkingDirectory $repoRoot -TimeoutSeconds 15
        if (-not $verRes.TimedOut -and $verRes.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($verRes.StdOut)) {
            $firstLine = ($verRes.StdOut -split "`r?`n")[0]
            if ($firstLine -match '^ROAD THRASH: WGSL (\d+\.\d+\.\d+)$') {
                $version = $Matches[1]
                Add-GateResult -Gate 'CLI --version' -Status 'PASS' -Details $firstLine
            } else {
                Add-GateResult -Gate 'CLI --version' -Status 'FAIL' -Details $firstLine
            }
        } else {
            $err = if ($verRes.TimedOut) { 'Timed out (flag not handled before event loop?)' } elseif ($verRes.StdErr) { $verRes.StdErr } else { "Exit code $($verRes.ExitCode)" }
            Add-GateResult -Gate 'CLI --version' -Status 'FAIL' -Details $err
        }

        # 5. CLI: --diag
        Write-Host 'Checking --diag ...'
        $diagRes = Invoke-ProcessCapture -FilePath $exePath -Arguments @('--diag') -WorkingDirectory $repoRoot -TimeoutSeconds 30
        if (-not $diagRes.TimedOut -and $diagRes.ExitCode -eq 0 -and $diagRes.StdOut -match '(?m)^GPU: .+ \((VULKAN|DX12)\)') {
            $firstLine = ($diagRes.StdOut -split "`r?`n")[0]
            Add-GateResult -Gate 'CLI --diag' -Status 'PASS' -Details $firstLine
        } else {
            $err = if ($diagRes.TimedOut) { 'Timed out (flag not handled before event loop?)' } elseif ($diagRes.StdErr) { $diagRes.StdErr } else { "Exit code $($diagRes.ExitCode)" }
            Add-GateResult -Gate 'CLI --diag' -Status 'FAIL' -Details $err
        }

        # 6. CLI: --snapshot
        $tempSnapDir = Join-Path ([System.IO.Path]::GetTempPath()) ("road_thrash_verify_" + [Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $tempSnapDir -Force | Out-Null
        Write-Host "Checking --snapshot $tempSnapDir ..."
        $snapRes = Invoke-ProcessCapture -FilePath $exePath -Arguments @('--snapshot', "`"$tempSnapDir`"") -WorkingDirectory $repoRoot -TimeoutSeconds 180
        $expectedShots = @(
            '01_title.png', '02_tracks.png', '03_garage.png', '04_sierra_race.png',
            '05_metro_neon.png', '06_alpine_summit.png', '07_controls.png', '08_settings.png',
            '09_pause.png', '10_pacific_coast.png', '11_redwood_ridge.png', '12_stormfront_pass.png'
        )
        $invalidShots = @(
            foreach ($shot in $expectedShots) {
                $shotPath = Join-Path $tempSnapDir $shot
                if (-not (Test-Path -LiteralPath $shotPath -PathType Leaf)) {
                    "Missing $shot"
                    continue
                }
                $image = [Drawing.Image]::FromFile($shotPath)
                try {
                    if ($image.Width -ne 1920 -or $image.Height -ne 1080) {
                        "Unexpected size for $shot"
                    }
                } finally {
                    $image.Dispose()
                }
            }
        )
        if (-not $snapRes.TimedOut -and $snapRes.ExitCode -eq 0 -and $invalidShots.Count -eq 0 -and
            $snapRes.StdOut -match 'Frame times: p95') {
            Add-GateResult -Gate 'CLI --snapshot' -Status 'PASS' -Details "$($expectedShots.Count) Full HD renders"
            $snapRes.StdOut -split "\r?\n" | Where-Object { $_ -match 'BENCHMARK|Frame times' } | Write-Host
            if ($SnapshotDir) {
                New-Item -ItemType Directory -Path $SnapshotDir -Force | Out-Null
                foreach ($shot in $expectedShots) {
                    Copy-Item -LiteralPath (Join-Path $tempSnapDir $shot) -Destination $SnapshotDir -Force
                }
            }
        } else {
            Add-GateResult -Gate 'CLI --snapshot' -Status 'FAIL' -Details "Exit $($snapRes.ExitCode). $($invalidShots -join ', ') $($snapRes.StdErr)"
        }

        # 7. PE VERSIONINFO metadata
        $fvi = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($exePath)
        $metaIssues = New-Object 'System.Collections.Generic.List[string]'
        if ($fvi.CompanyName -ne 'Road Thrash Studios') { $metaIssues.Add("CompanyName='$($fvi.CompanyName)'") }
        if ([string]::IsNullOrWhiteSpace($fvi.FileDescription)) { $metaIssues.Add('FileDescription missing') }
        if ($fvi.ProductName -ne 'ROAD THRASH: WGSL') { $metaIssues.Add("ProductName='$($fvi.ProductName)'") }
        if ($fvi.OriginalFilename -ne 'road_thrash_wgpu.exe') { $metaIssues.Add("OriginalFilename='$($fvi.OriginalFilename)'") }
        if ($fvi.ProductVersion -ne $version -or $fvi.FileVersion -ne "$version.0") { $metaIssues.Add("Version mismatch for $version") }
        if ($metaIssues.Count -eq 0) {
            Add-GateResult -Gate 'PE VERSIONINFO metadata' -Status 'PASS' -Details "$($fvi.ProductName) v$($fvi.FileVersion) by $($fvi.CompanyName)"
        } else {
            Add-GateResult -Gate 'PE VERSIONINFO metadata' -Status 'FAIL' -Details ($metaIssues -join '; ')
        }

        # 8. Embedded icon resource
        $iconCount = [PeIconProbe]::ExtractIconEx($exePath, -1, $null, $null, 0)
        $assocIcon = $null
        try {
            $assocIcon = [System.Drawing.Icon]::ExtractAssociatedIcon($exePath)
            if ($iconCount -gt 0 -and $null -ne $assocIcon) {
                Add-GateResult -Gate 'Embedded PE icon' -Status 'PASS' -Details "$iconCount icon group(s) embedded ($($assocIcon.Width)x$($assocIcon.Height))"
            } else {
                Add-GateResult -Gate 'Embedded PE icon' -Status 'FAIL' -Details "ExtractIconEx count=$iconCount"
            }
        }
        finally {
            if ($assocIcon) { $assocIcon.Dispose() }
        }

        if ($failedCount -eq 0) {
            # 9. Stage release artifacts into dist\
            if (-not (Test-Path -LiteralPath $DistDir)) {
                New-Item -ItemType Directory -Path $DistDir -Force | Out-Null
            }

            $stagedFiles = New-Object 'System.Collections.Generic.List[string]'
            $distExe = Join-Path $DistDir 'road_thrash_wgpu.exe'
            Copy-Item -LiteralPath $exePath -Destination $distExe -Force
            $stagedFiles.Add('road_thrash_wgpu.exe')

            $artifactMap = @(
                'README.md',
                'ARCHITECTURE.md',
                'CHANGELOG.md',
                'SECURITY.md',
                'RELEASE.md',
                'LICENSE'
            )
            foreach ($rel in $artifactMap) {
                $src = Join-Path $repoRoot $rel
                if (Test-Path -LiteralPath $src -PathType Leaf) {
                    Copy-Item -LiteralPath $src -Destination (Join-Path $DistDir $rel) -Force
                    $stagedFiles.Add($rel)
                }
            }

            foreach ($sc in @('install.ps1', 'uninstall.ps1')) {
                $src = Join-Path $repoRoot "scripts\$sc"
                if (Test-Path -LiteralPath $src -PathType Leaf) {
                    Copy-Item -LiteralPath $src -Destination (Join-Path $DistDir $sc) -Force
                    $stagedFiles.Add($sc)
                }
            }

            Add-GateResult -Gate 'Stage dist\ artifacts' -Status 'PASS' -Details "$($stagedFiles.Count) file(s) copied to $DistDir"

            # 10. Generate SHA256SUMS.txt
            $sumLines = New-Object 'System.Collections.Generic.List[string]'
            foreach ($name in ($stagedFiles | Sort-Object)) {
                $file = Join-Path $DistDir $name
                $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
                $sumLines.Add("$hash  $name")
            }
            $sumPath = Join-Path $DistDir 'SHA256SUMS.txt'
            [System.IO.File]::WriteAllLines($sumPath, $sumLines, (New-Object System.Text.UTF8Encoding($false)))
            Add-GateResult -Gate 'SHA256SUMS.txt' -Status 'PASS' -Details "$($sumLines.Count) checksum(s) written to $sumPath"
            $archivePath = Join-Path $DistDir "RoadThrashWGSL-$version-windows-x64.zip"
            $archiveFiles = @($stagedFiles | ForEach-Object { Join-Path $DistDir $_ }) + @($sumPath)
            Compress-Archive -LiteralPath $archiveFiles -DestinationPath $archivePath -Force
            $archiveHash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant()
            [IO.File]::WriteAllText("$archivePath.sha256", "$archiveHash  $([IO.Path]::GetFileName($archivePath))" + [Environment]::NewLine)
            Add-GateResult -Gate 'Portable release ZIP' -Status 'PASS' -Details $archivePath
        }
    }
}
finally {
    if ($tempSnapDir -and (Test-Path -LiteralPath $tempSnapDir)) {
        $snapshotRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
        $snapshotPath = (Resolve-Path -LiteralPath $tempSnapDir).Path
        if ([IO.Path]::GetDirectoryName($snapshotPath) -eq $snapshotRoot -and
            [IO.Path]::GetFileName($snapshotPath) -like 'road_thrash_verify_*') {
            Remove-Item -LiteralPath $snapshotPath -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
    Pop-Location
}

Write-Host ''
Write-Host '=== RELEASE VERIFICATION SUMMARY ==='
$results | Format-Table -AutoSize
if ($failedCount -gt 0) {
    Write-Host "RESULT: FAILED ($failedCount gate(s) failed)" -ForegroundColor Red
    exit 1
}
Write-Host 'RESULT: ALL GATES PASSED' -ForegroundColor Green
exit 0
