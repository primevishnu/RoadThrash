#Requires -Version 5.1
<#
.SYNOPSIS
    Generates the multi-resolution Windows application icon (.ico) and 256x256 PNG
    for ROAD THRASH: WGSL using pure System.Drawing anti-aliased vector graphics.
.DESCRIPTION
    Produces:
      - assets\road_thrash_256.png
      - assets\road_thrash.ico (PNG-compressed frames: 256, 128, 64, 48, 32, 16)
#>
[CmdletBinding()]
param(
    [string]$OutputDir
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Drawing

if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $repoRoot = Split-Path -Parent $PSScriptRoot
    $OutputDir = Join-Path $repoRoot 'assets'
}

if (-not (Test-Path -LiteralPath $OutputDir)) {
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
}

function New-RoundedRectPath {
    param(
        [float]$X,
        [float]$Y,
        [float]$W,
        [float]$H,
        [float]$R
    )
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = [Math]::Min($R * 2.0, [Math]::Min($W, $H))
    if ($d -le 0.0) {
        $path.AddRectangle([System.Drawing.RectangleF]::new($X, $Y, $W, $H))
        return $path
    }
    $path.AddArc($X, $Y, $d, $d, 180, 90)
    $path.AddArc($X + $W - $d, $Y, $d, $d, 270, 90)
    $path.AddArc($X + $W - $d, $Y + $H - $d, $d, $d, 0, 90)
    $path.AddArc($X, $Y + $H - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-ShieldPath {
    param(
        [float]$S
    )
    # Bold rounded dark racing shield slightly tapered at the bottom
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $pts = [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($S * 0.50, $S * 0.045),
        [System.Drawing.PointF]::new($S * 0.87, $S * 0.13),
        [System.Drawing.PointF]::new($S * 0.935, $S * 0.25),
        [System.Drawing.PointF]::new($S * 0.91, $S * 0.59),
        [System.Drawing.PointF]::new($S * 0.77, $S * 0.82),
        [System.Drawing.PointF]::new($S * 0.50, $S * 0.96),
        [System.Drawing.PointF]::new($S * 0.23, $S * 0.82),
        [System.Drawing.PointF]::new($S * 0.09, $S * 0.59),
        [System.Drawing.PointF]::new($S * 0.065, $S * 0.25),
        [System.Drawing.PointF]::new($S * 0.13, $S * 0.13)
    )
    # Closed cardinal spline gives smooth rounded corners with shield authority
    $path.AddClosedCurve($pts, 0.22)
    return $path
}

function Render-IconBitmap {
    param([int]$Size)

    $bmp = New-Object System.Drawing.Bitmap(
        $Size,
        $Size,
        [System.Drawing.Imaging.PixelFormat]::Format32bppArgb
    )
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $s = [float]$Size
    $isSmall = ($Size -le 24)
    $isMedium = ($Size -le 48)

    # Outer subtle cyan/orange glow halo (skip heavy blur on 16x16 to preserve edge sharpness)
    if ($Size -ge 32) {
        $glowPath = New-ShieldPath -S $s
        $glowPenWidth = [Math]::Max(1.5, $s * 0.048)
        $glowBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
            [System.Drawing.PointF]::new(0, 0),
            [System.Drawing.PointF]::new($s, $s),
            [System.Drawing.Color]::FromArgb(145, 0, 229, 255),
            [System.Drawing.Color]::FromArgb(145, 255, 106, 26)
        )
        $glowPen = New-Object System.Drawing.Pen($glowBrush, $glowPenWidth)
        $glowPen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
        $g.DrawPath($glowPen, $glowPath)
        $glowPen.Dispose()
        $glowBrush.Dispose()
        $glowPath.Dispose()
    }

    # Main shield base — dark carbon navy gradient
    $shield = New-ShieldPath -S $s
    $baseBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        [System.Drawing.PointF]::new(0, $s * 0.04),
        [System.Drawing.PointF]::new($s, $s * 0.96),
        [System.Drawing.Color]::FromArgb(255, 18, 28, 46),
        [System.Drawing.Color]::FromArgb(255, 7, 10, 18)
    )
    $g.FillPath($baseBrush, $shield)
    $baseBrush.Dispose()

    # Clip interior layers to shield
    $savedState = $g.Save()
    $g.SetClip($shield)

    # Subtle carbon-fiber diagonal texture on larger sizes
    if ($Size -ge 64) {
        $carbonPen = New-Object System.Drawing.Pen(
            [System.Drawing.Color]::FromArgb(22, 255, 255, 255),
            [Math]::Max(1.0, $s * 0.008)
        )
        $step = $s * 0.065
        for ($i = -$s; $i -lt $s * 2.0; $i += $step) {
            $g.DrawLine($carbonPen, $i, 0, $i - $s * 0.5, $s)
        }
        $carbonPen.Dispose()
    }

    # Radial top-center atmospheric sheen inside shield
    $sheenRect = [System.Drawing.RectangleF]::new(-$s * 0.1, -$s * 0.15, $s * 1.2, $s * 0.72)
    $sheenPath = New-Object System.Drawing.Drawing2D.GraphicsPath
    $sheenPath.AddEllipse($sheenRect)
    $sheenBrush = New-Object System.Drawing.Drawing2D.PathGradientBrush($sheenPath)
    $sheenBrush.CenterColor = [System.Drawing.Color]::FromArgb(75, 0, 210, 255)
    $sheenBrush.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 12, 20, 36))
    $g.FillEllipse($sheenBrush, $sheenRect)
    $sheenBrush.Dispose()
    $sheenPath.Dispose()

    # Diagonal metallic cyan-to-orange racing stripes (bottom-left to top-right sweep)
    $stripeGrad = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        [System.Drawing.PointF]::new($s * 0.08, $s * 0.88),
        [System.Drawing.PointF]::new($s * 0.92, $s * 0.12),
        [System.Drawing.Color]::FromArgb(255, 0, 229, 255),
        [System.Drawing.Color]::FromArgb(255, 255, 110, 24)
    )
    $blend = New-Object System.Drawing.Drawing2D.ColorBlend(4)
    $blend.Colors = @(
        [System.Drawing.Color]::FromArgb(245, 0, 229, 255),
        [System.Drawing.Color]::FromArgb(250, 14, 165, 233),
        [System.Drawing.Color]::FromArgb(250, 255, 140, 38),
        [System.Drawing.Color]::FromArgb(245, 255, 82, 24)
    )
    $blend.Positions = @(0.0, 0.38, 0.68, 1.0)
    $stripeGrad.InterpolationColors = $blend

    # Primary wide racing stripe
    $stripe1 = [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($s * -0.05, $s * 0.72),
        [System.Drawing.PointF]::new($s * 0.72, $s * -0.05),
        [System.Drawing.PointF]::new($s * 0.90, $s * -0.05),
        [System.Drawing.PointF]::new($s * -0.05, $s * 0.90)
    )
    $g.FillPolygon($stripeGrad, $stripe1)

    # Secondary crisp parallel racing stripe
    $stripe2 = [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($s * 0.10, $s * 1.02),
        [System.Drawing.PointF]::new($s * 1.02, $s * 0.10),
        [System.Drawing.PointF]::new($s * 1.08, $s * 0.18),
        [System.Drawing.PointF]::new($s * 0.18, $s * 1.08)
    )
    $g.FillPolygon($stripeGrad, $stripe2)
    $stripeGrad.Dispose()

    # Dark inner speed contrast band so the motorcycle fairing chevron pops cleanly
    $centerShadow = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        [System.Drawing.PointF]::new($s * 0.5, $s * 0.16),
        [System.Drawing.PointF]::new($s * 0.5, $s * 0.88),
        [System.Drawing.Color]::FromArgb(225, 8, 12, 22),
        [System.Drawing.Color]::FromArgb(235, 10, 15, 28)
    )
    $corePoly = [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($s * 0.50, $s * 0.19),
        [System.Drawing.PointF]::new($s * 0.84, $s * 0.50),
        [System.Drawing.PointF]::new($s * 0.50, $s * 0.84),
        [System.Drawing.PointF]::new($s * 0.16, $s * 0.50)
    )
    $g.FillPolygon($centerShadow, $corePoly)
    $centerShadow.Dispose()

    # Stylized motorcycle fairing / speed chevron emblem
    # Drop shadow behind chevron for depth
    $shadowOffset = [Math]::Max(1.0, $s * 0.024)
    $chevShadow = [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($s * 0.50, $s * 0.21 + $shadowOffset),
        [System.Drawing.PointF]::new($s * 0.80, $s * 0.56 + $shadowOffset),
        [System.Drawing.PointF]::new($s * 0.68, $s * 0.65 + $shadowOffset),
        [System.Drawing.PointF]::new($s * 0.50, $s * 0.44 + $shadowOffset),
        [System.Drawing.PointF]::new($s * 0.32, $s * 0.65 + $shadowOffset),
        [System.Drawing.PointF]::new($s * 0.20, $s * 0.56 + $shadowOffset)
    )
    $shadowBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(170, 0, 0, 0))
    $g.FillPolygon($shadowBrush, $chevShadow)
    $shadowBrush.Dispose()

    # Upper sleek fairing wing / speed chevron (crisp metallic white-silver)
    $chevUpper = [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($s * 0.50, $s * 0.20),
        [System.Drawing.PointF]::new($s * 0.81, $s * 0.55),
        [System.Drawing.PointF]::new($s * 0.68, $s * 0.64),
        [System.Drawing.PointF]::new($s * 0.50, $s * 0.42),
        [System.Drawing.PointF]::new($s * 0.32, $s * 0.64),
        [System.Drawing.PointF]::new($s * 0.19, $s * 0.55)
    )
    $chevBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        [System.Drawing.PointF]::new($s * 0.50, $s * 0.20),
        [System.Drawing.PointF]::new($s * 0.50, $s * 0.66),
        [System.Drawing.Color]::FromArgb(255, 255, 255, 255),
        [System.Drawing.Color]::FromArgb(255, 198, 218, 240)
    )
    $g.FillPolygon($chevBrush, $chevUpper)
    $chevBrush.Dispose()

    # Lower fairing visor / twin blade accent (cyan left + orange right)
    $leftBlade = [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($s * 0.50, $s * 0.50),
        [System.Drawing.PointF]::new($s * 0.49, $s * 0.78),
        [System.Drawing.PointF]::new($s * 0.33, $s * 0.68)
    )
    $leftBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 0, 229, 255))
    $g.FillPolygon($leftBrush, $leftBlade)
    $leftBrush.Dispose()

    $rightBlade = [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($s * 0.50, $s * 0.50),
        [System.Drawing.PointF]::new($s * 0.67, $s * 0.68),
        [System.Drawing.PointF]::new($s * 0.51, $s * 0.78)
    )
    $rightBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 255, 118, 28))
    $g.FillPolygon($rightBrush, $rightBlade)
    $rightBrush.Dispose()

    # Central headlight slit / nose core on the fairing
    if (-not $isSmall) {
        $nose = [System.Drawing.PointF[]]@(
            [System.Drawing.PointF]::new($s * 0.50, $s * 0.55),
            [System.Drawing.PointF]::new($s * 0.545, $s * 0.69),
            [System.Drawing.PointF]::new($s * 0.50, $s * 0.80),
            [System.Drawing.PointF]::new($s * 0.455, $s * 0.69)
        )
        $noseBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 248, 252, 255))
        $g.FillPolygon($noseBrush, $nose)
        $noseBrush.Dispose()
    }

    # Subtle glossy upper-edge specular reflection inside shield
    $glossRect = [System.Drawing.RectangleF]::new($s * 0.05, $s * 0.02, $s * 0.90, $s * 0.34)
    $glossBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        [System.Drawing.PointF]::new(0, $s * 0.02),
        [System.Drawing.PointF]::new(0, $s * 0.36),
        [System.Drawing.Color]::FromArgb(52, 255, 255, 255),
        [System.Drawing.Color]::FromArgb(0, 255, 255, 255)
    )
    $g.FillRectangle($glossBrush, $glossRect)
    $glossBrush.Dispose()

    $g.Restore($savedState)

    # Crisp metallic glowing rim highlight (cyan top-left -> orange bottom-right)
    $rimWidth = if ($isSmall) { [Math]::Max(1.2, $s * 0.075) } elseif ($isMedium) { [Math]::Max(1.6, $s * 0.05) } else { $s * 0.036 }
    $rimBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        [System.Drawing.PointF]::new($s * 0.08, $s * 0.08),
        [System.Drawing.PointF]::new($s * 0.92, $s * 0.92),
        [System.Drawing.Color]::FromArgb(255, 56, 238, 255),
        [System.Drawing.Color]::FromArgb(255, 255, 118, 28)
    )
    $rimPen = New-Object System.Drawing.Pen($rimBrush, $rimWidth)
    $rimPen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    $g.DrawPath($rimPen, $shield)
    $rimPen.Dispose()
    $rimBrush.Dispose()

    # Fine inner crisp highlight bevel for large/medium icons
    if ($Size -ge 48) {
        $innerPen = New-Object System.Drawing.Pen(
            [System.Drawing.Color]::FromArgb(110, 255, 255, 255),
            [Math]::Max(1.0, $s * 0.01)
        )
        $g.DrawPath($innerPen, $shield)
        $innerPen.Dispose()
    }

    $shield.Dispose()
    $g.Dispose()
    return $bmp
}

function Convert-BitmapToPngBytes {
    param([System.Drawing.Bitmap]$Bitmap)
    $ms = New-Object System.IO.MemoryStream
    try {
        $Bitmap.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        return $ms.ToArray()
    }
    finally {
        $ms.Dispose()
    }
}

$sizes = @(256, 128, 64, 48, 32, 16)
$pngFrames = New-Object 'System.Collections.Generic.List[byte[]]'
$png256Path = Join-Path $OutputDir 'road_thrash_256.png'
$icoPath = Join-Path $OutputDir 'road_thrash.ico'

foreach ($sz in $sizes) {
    $bmp = Render-IconBitmap -Size $sz
    try {
        $bytes = Convert-BitmapToPngBytes -Bitmap $bmp
        $pngFrames.Add($bytes)
        if ($sz -eq 256) {
            [System.IO.File]::WriteAllBytes($png256Path, $bytes)
        }
    }
    finally {
        $bmp.Dispose()
    }
}

# Write valid multi-resolution PNG-compressed Windows .ico file
$fs = [System.IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter($fs)
try {
    # ICONDIR header (6 bytes)
    $bw.Write([uint16]0)                 # idReserved
    $bw.Write([uint16]1)                 # idType (1 = icon)
    $bw.Write([uint16]$sizes.Count)      # idCount

    # ICONDIRENTRY array (16 bytes * count)
    $offset = [uint32](6 + (16 * $sizes.Count))
    for ($i = 0; $i -lt $sizes.Count; $i++) {
        $sz = $sizes[$i]
        $frameBytes = $pngFrames[$i]
        $dimByte = if ($sz -ge 256) { [byte]0 } else { [byte]$sz }

        $bw.Write($dimByte)                          # bWidth (0 = 256)
        $bw.Write($dimByte)                          # bHeight (0 = 256)
        $bw.Write([byte]0)                           # bColorCount
        $bw.Write([byte]0)                           # bReserved
        $bw.Write([uint16]1)                         # wPlanes
        $bw.Write([uint16]32)                        # wBitCount
        $bw.Write([uint32]$frameBytes.Length)        # dwBytesInRes
        $bw.Write([uint32]$offset)                   # dwImageOffset

        $offset += [uint32]$frameBytes.Length
    }

    # Image payloads
    for ($i = 0; $i -lt $pngFrames.Count; $i++) {
        $bw.Write($pngFrames[$i])
    }
}
finally {
    $bw.Dispose()
    $fs.Dispose()
}

Write-Host "Generated: $png256Path ($((Get-Item -LiteralPath $png256Path).Length) bytes)"
Write-Host "Generated: $icoPath ($((Get-Item -LiteralPath $icoPath).Length) bytes, $($sizes.Count) PNG frames: $($sizes -join ', '))"
