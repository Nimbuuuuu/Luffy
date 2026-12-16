[CmdletBinding()]
param([Parameter(Mandatory)][string[]]$Path)
$ErrorActionPreference = 'Stop'
foreach ($file in Get-ChildItem -Path $Path -File) {
    $start = $drain = $made = $peak = $level = $worst = $wait = $request = $null
    $hitches = $samples = $sum = $below = 0
    $firstWorld = $minimum = $blobHits = $maxDrops = $null
    foreach ($line in [IO.File]::ReadLines($file.FullName)) {
        if ($line.StartsWith('Requested:')) { $request = $line.Substring(10).Trim() }
        if (!$start -and $line -match '^(\S+Z)\s+') { $start = [DateTimeOffset]::Parse($Matches[1]) }
        if ($line -match '^(\S+Z).*startup queue drained.*\bmade=(\d+)' -and $null -eq $drain) {
            $made = [int]$Matches[2]
            $drain = [Math]::Round(([DateTimeOffset]::Parse($Matches[1]) - $start).TotalSeconds, 3)
        }
        if ($line.Contains('startup queue drained') -and $line -match '\bskipped_with_blob=(\d+)') {
            $blobHits = [int]$Matches[1]
        }
        if ($line.Contains('draws/frame') -and $line -match '^(\S+Z).*? ([\d.]+) fps, .*? (\d+) draws/frame' -and [int]$Matches[3] -ge 500) {
            $fps = [double]$Matches[2]
            if (!$samples) {
                $firstWorld = [Math]::Round(([DateTimeOffset]::Parse($Matches[1]) - $start).TotalSeconds, 3)
                $minimum = $fps
            }
            $samples++
            $sum += $fps
            if ($fps -lt 30) { $below++ }
            if ($fps -lt $minimum) { $minimum = $fps }
            if ($line -match 'dropped per frame: (\d+) without a host pipeline' -and [int]$Matches[1] -gt $maxDrops) {
                $maxDrops = [int]$Matches[1]
            }
        }
        if ($line.Contains('hitch: frame interval') -and $line -match '\bdt_ms=([\d.]+)') {
            $hitches++
            $dt = [double]$Matches[1]
            if ($dt -gt $worst) {
                $worst = $dt
                $wait = if ($line -match '\bpso_wait_ms=([\d.]+)') { [double]$Matches[1] }
            }
        }
        if ($line.Contains('card memory summary') -or $line.Contains('streaming pressure:')) {
            if ($line -match '\blevel=(\d+)' -and [int]$Matches[1] -gt $level) { $level = [int]$Matches[1] }
            if ($line -match '\bcard_mb=(\d+)' -and [int]$Matches[1] -gt $peak) { $peak = [int]$Matches[1] }
        }
    }
    [pscustomobject]@{
        Session = $file.Name
        StartupSeconds = $drain
        Made = $made
        BlobSkips = $blobHits
        First500DrawSeconds = $firstWorld
        SampleCount = $samples
        MeanSampleFPS = $(if ($samples) { [Math]::Round($sum / $samples, 2) })
        MinimumSampleFPS = $minimum
        SamplesBelow30 = $below
        MaxDroppedPerFrame = $maxDrops
        Hitches = $hitches
        WorstLoggedMs = $worst
        PsoWaitAtWorstMs = $wait
        MaxSampledCardMB = $peak
        MaxTextureReduction = $level
        Requested = $request
    }
}
