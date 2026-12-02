# Draws Woop's icon and writes it where the program and the installer read
# it: `woop.ico` (Windows), `woop-64.rgba` (the window's icon, raw pixels)
# and `woop-512.png` (the packages of macOS and Linux).
# Only needed when the drawing changes; its results are in the repository.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$assets = Join-Path $PSScriptRoot '..\crates\woop-app\icons'
New-Item -ItemType Directory -Force $assets | Out-Null

function New-Icon([int]$size) {
    $bitmap = New-Object System.Drawing.Bitmap $size, $size
    $g = [System.Drawing.Graphics]::FromImage($bitmap)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    # Drawn on a grid of 64 by 64.
    $g.ScaleTransform($size / 64.0, $size / 64.0)
    $tile = New-Object System.Drawing.Drawing2D.GraphicsPath
    $tile.AddArc(0, 0, 30, 30, 180, 90)
    $tile.AddArc(34, 0, 30, 30, 270, 90)
    $tile.AddArc(34, 34, 30, 30, 0, 90)
    $tile.AddArc(0, 34, 30, 30, 90, 90)
    $tile.CloseFigure()
    $dark = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(0x16, 0x18, 0x1b))
    $g.FillPath($dark, $tile)
    # Thicker in small sizes, where it would otherwise blur away.
    $width = if ($size -le 24) { 7 } elseif ($size -le 32) { 6 } else { 5 }
    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(0xf2, 0xf3, 0xf5)), $width
    $pen.StartCap = 'Round'; $pen.EndCap = 'Round'; $pen.LineJoin = 'Round'
    $points = @(13, 21), @(21, 43), @(29, 26), @(37, 43), @(45, 21) |
        ForEach-Object { New-Object System.Drawing.PointF $_[0], $_[1] }
    $g.DrawLines($pen, [System.Drawing.PointF[]]$points)
    $teal = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(0x3d, 0xdb, 0xd9))
    $g.FillRectangle($teal, 47, 38, 8, 8)
    $g.Dispose()
    $bitmap
}

# The image of one size: PNG for the largest, and the older bitmap format,
# which everything reads, for the rest.
function Get-IconBytes($bitmap) {
    $stream = New-Object System.IO.MemoryStream
    $size = $bitmap.Width
    if ($size -ge 256) {
        $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
        return ,$stream.ToArray()
    }
    $out = New-Object System.IO.BinaryWriter $stream
    $out.Write([uint32]40); $out.Write([int32]$size); $out.Write([int32](2 * $size))
    $out.Write([uint16]1); $out.Write([uint16]32)
    foreach ($unused in 1..6) { $out.Write([uint32]0) }
    # Rows from the bottom up, and then an empty mask.
    for ($y = $size - 1; $y -ge 0; $y--) {
        for ($x = 0; $x -lt $size; $x++) {
            $color = $bitmap.GetPixel($x, $y)
            $out.Write([byte[]]($color.B, $color.G, $color.R, $color.A))
        }
    }
    $row = 4 * [math]::Ceiling($size / 32)
    $out.Write((New-Object byte[] ($row * $size)))
    $out.Flush()
    return ,$stream.ToArray()
}

# An .ico file: a header, an entry for each size, and their images.
$images = foreach ($size in 16, 20, 24, 32, 40, 48, 64, 128, 256) {
    $bitmap = New-Icon $size
    $bytes = Get-IconBytes $bitmap
    $bitmap.Dispose()
    [pscustomobject]@{ Size = $size; Bytes = $bytes }
}
$file = New-Object System.IO.MemoryStream
$writer = New-Object System.IO.BinaryWriter $file
$writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]$images.Count)
$offset = 6 + 16 * $images.Count
foreach ($image in $images) {
    $side = [byte]($image.Size % 256)
    $writer.Write($side); $writer.Write($side); $writer.Write([uint16]0)
    $writer.Write([uint16]1); $writer.Write([uint16]32)
    $writer.Write([uint32]$image.Bytes.Length); $writer.Write([uint32]$offset)
    $offset += $image.Bytes.Length
}
foreach ($image in $images) { $writer.Write([byte[]]$image.Bytes) }
$writer.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $assets 'woop.ico'), $file.ToArray())

$bitmap = New-Icon 64
$pixels = New-Object byte[] (64 * 64 * 4)
for ($y = 0; $y -lt 64; $y++) {
    for ($x = 0; $x -lt 64; $x++) {
        $color = $bitmap.GetPixel($x, $y)
        $at = 4 * (64 * $y + $x)
        $pixels[$at] = $color.R; $pixels[$at + 1] = $color.G
        $pixels[$at + 2] = $color.B; $pixels[$at + 3] = $color.A
    }
}
[System.IO.File]::WriteAllBytes((Join-Path $assets 'woop-64.rgba'), $pixels)
$bitmap.Dispose()

# For the packages of macOS and Linux, which make their sizes from it.
$bitmap = New-Icon 512
$bitmap.Save((Join-Path $assets 'woop-512.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$bitmap.Dispose()
