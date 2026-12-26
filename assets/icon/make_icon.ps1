# Generates assets/icon/e-reader.png (256 px) and assets/icon/e-reader.ico (multi-size).
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File assets/icon/make_icon.ps1
param(
    [string]$OutDir = $PSScriptRoot
)
Add-Type -AssemblyName System.Drawing

function New-RoundedRectPath([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function New-IconBitmap([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    $scale = $size / 256.0
    $g.ScaleTransform($scale, $scale)

    # Background: rounded square with a calm teal gradient.
    $bg = New-RoundedRectPath 14 14 228 228 50
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.PointF 0, 0),
        (New-Object System.Drawing.PointF 256, 256),
        ([System.Drawing.Color]::FromArgb(255, 46, 132, 138)),
        ([System.Drawing.Color]::FromArgb(255, 23, 84, 92)))
    $g.FillPath($brush, $bg)

    # Open book: two cream pages with a soft curve.
    $cream = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 247, 242, 230))
    $left = New-Object System.Drawing.Drawing2D.GraphicsPath
    $left.StartFigure()
    $left.AddBezier(128, 98, 108, 82, 78, 78, 50, 90)
    $left.AddLine(50, 90, 50, 184)
    $left.AddBezier(50, 184, 78, 172, 106, 176, 128, 192)
    $left.CloseFigure()
    $g.FillPath($cream, $left)

    $right = New-Object System.Drawing.Drawing2D.GraphicsPath
    $right.StartFigure()
    $right.AddBezier(128, 98, 148, 82, 178, 78, 206, 90)
    $right.AddLine(206, 90, 206, 184)
    $right.AddBezier(206, 184, 178, 172, 150, 176, 128, 192)
    $right.CloseFigure()
    $g.FillPath($cream, $right)

    # Page shading near the spine.
    $shade = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(30, 20, 70, 78))
    $g.FillPolygon($shade, @(
        (New-Object System.Drawing.PointF 128, 98),
        (New-Object System.Drawing.PointF 128, 192),
        (New-Object System.Drawing.PointF 112, 183),
        (New-Object System.Drawing.PointF 112, 86)))
    $g.FillPolygon($shade, @(
        (New-Object System.Drawing.PointF 128, 98),
        (New-Object System.Drawing.PointF 128, 192),
        (New-Object System.Drawing.PointF 144, 183),
        (New-Object System.Drawing.PointF 144, 86)))

    # Spine line.
    $spinePen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 31, 101, 108)), 4
    $spinePen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $spinePen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $g.DrawLine($spinePen, 128, 100, 128, 192)

    # Text lines on the pages.
    $linePen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(150, 36, 103, 110)), 6
    $linePen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $linePen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $leftLines = @(
        @(66, 111, 108, 111), @(66, 128, 112, 128), @(66, 145, 100, 145), @(66, 162, 112, 162)
    )
    foreach ($l in $leftLines) { $g.DrawLine($linePen, $l[0], $l[1], $l[2], $l[3]) }
    $rightLines = @(
        @(148, 111, 190, 111), @(148, 128, 190, 128), @(148, 145, 178, 145), @(148, 162, 190, 162)
    )
    foreach ($l in $rightLines) { $g.DrawLine($linePen, $l[0], $l[1], $l[2], $l[3]) }

    # Amber bookmark ribbon on the right page.
    $ribbon = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 232, 163, 61))
    $g.FillPolygon($ribbon, @(
        (New-Object System.Drawing.PointF 172, 84),
        (New-Object System.Drawing.PointF 194, 86),
        (New-Object System.Drawing.PointF 194, 136),
        (New-Object System.Drawing.PointF 183, 124),
        (New-Object System.Drawing.PointF 172, 134)))

    $g.Dispose()
    return $bmp
}

function Resize-Bitmap([System.Drawing.Bitmap]$src, [int]$size) {
    $dst = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($dst)
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    $attr = New-Object System.Drawing.Imaging.ImageAttributes
    $attr.SetWrapMode([System.Drawing.Drawing2D.WrapMode]::TileFlipXY)
    $g.DrawImage($src, (New-Object System.Drawing.Rectangle 0, 0, $size, $size), 0, 0, $src.Width, $src.Height, [System.Drawing.GraphicsUnit]::Pixel, $attr)
    $g.Dispose()
    return $dst
}

$sizes = @(256, 128, 64, 48, 32, 24, 16)
$master = New-IconBitmap 256
$pngs = @{}
foreach ($s in $sizes) {
    $bmp = if ($s -eq 256) { $master } else { Resize-Bitmap $master $s }
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $pngs[$s] = $ms.ToArray()
    $ms.Dispose()
    if ($s -ne 256) { $bmp.Dispose() }
}
$master.Save((Join-Path $OutDir 'e-reader.png'), [System.Drawing.Imaging.ImageFormat]::Png)

# ICO container with PNG-compressed entries (supported since Windows Vista).
$fs = [System.IO.File]::Create((Join-Path $OutDir 'e-reader.ico'))
$bw = New-Object System.IO.BinaryWriter $fs
$bw.Write([uint16]0)            # reserved
$bw.Write([uint16]1)            # type: icon
$bw.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
foreach ($s in $sizes) {
    $data = $pngs[$s]
    $dim = 0
    if ($s -lt 256) { $dim = $s }
    $bw.Write([byte]$dim)
    $bw.Write([byte]$dim)
    $bw.Write([byte]0)          # palette
    $bw.Write([byte]0)          # reserved
    $bw.Write([uint16]1)        # planes
    $bw.Write([uint16]32)       # bits per pixel
    $bw.Write([uint32]$data.Length)
    $bw.Write([uint32]$offset)
    $offset += $data.Length
}
foreach ($s in $sizes) { $bw.Write($pngs[$s]) }
$bw.Dispose()
$fs.Dispose()
Get-ChildItem $OutDir -Filter 'e-reader.*' | Select-Object Name, Length
