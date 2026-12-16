param([Parameter(Mandatory)][string]$Compare)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
$dir = Split-Path -Parent (Resolve-Path -LiteralPath $Compare).Path
$prefix = Join-Path $dir ([guid]::NewGuid().ToString('N'))
$a = "$prefix-a.png"
$b = "$prefix-b.png"
$log = "$prefix.log"
try {
    $image = New-Object System.Drawing.Bitmap(9,11)
    $graphics = [Drawing.Graphics]::FromImage($image)
    try {
        $graphics.Clear([Drawing.Color]::Black)
        $image.Save($a,[Drawing.Imaging.ImageFormat]::Png)
        $graphics.Clear([Drawing.Color]::White)
        $image.Save($b,[Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $graphics.Dispose()
        $image.Dispose()
    }
    $same = & $Compare $a $a
    $different = & $Compare $a $b
    if ($same -notmatch 'Luma_SSIM_8x8=1.00000000' -or $different -notmatch 'RGB_PSNR_dB=0.00000 Luma_SSIM_8x8=0.00009999') {
        throw "Capture metric regression. $same / $different"
    }
    @(
        '2026-01-01T00:00:00Z INFO start'
        '2026-01-01T00:00:02Z INFO startup queue drained made=9 skipped_with_blob=4'
        '2026-01-01T00:00:03Z INFO 99.0 fps, 10 ms/frame, 3 draws/frame'
        '2026-01-01T00:00:04Z INFO 30.0 fps, 33 ms/frame, 500 draws/frame; dropped per frame: 0 without a host pipeline'
        '2026-01-01T00:00:05Z INFO 20.0 fps, 50 ms/frame, 950 draws/frame; dropped per frame: 2 without a host pipeline'
        '2026-01-01T00:00:06Z INFO card memory summary card_mb=512 level=0'
    ) | Set-Content -LiteralPath $log -Encoding Ascii
    $r = & "$PSScriptRoot\..\measure-luffy.ps1" $log
    if ($r.StartupSeconds -ne 2 -or $r.BlobSkips -ne 4 -or $r.First500DrawSeconds -ne 4 -or
        $r.SampleCount -ne 2 -or $r.MeanSampleFPS -ne 25 -or $r.MinimumSampleFPS -ne 20 -or
        $r.SamplesBelow30 -ne 1 -or $r.MaxDroppedPerFrame -ne 2 -or $r.MaxTextureReduction -ne 0) {
        throw 'Log measurement regression'
    }
    'Image comparison and log metrics passed.'
} finally {
    Remove-Item -LiteralPath $a,$b,$log -ErrorAction SilentlyContinue
}
