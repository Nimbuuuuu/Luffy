[CmdletBinding()]
param(
    [string]$Destination = 'dist\Luffy-win64',
    [string]$SourceRevision,
    [switch]$Validate,
    [switch]$SkipRuntimes
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
Push-Location -LiteralPath $root

function Invoke-Checked([string]$Exe, [string[]]$Arguments) {
    Write-Host ">> $Exe $($Arguments -join ' ')" -ForegroundColor Cyan
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "Command failed ($LASTEXITCODE): $Exe $($Arguments -join ' ')"
    }
}

try {
    $dest = Join-Path $root $Destination
    $gitCommit = (& git rev-parse --short=12 HEAD 2>$null | Select-Object -First 1)
    if (-not $gitCommit) { $gitCommit = 'unknown' }
    if ($SourceRevision) {
        if ($SourceRevision -notmatch '^[0-9a-f]{40}$') { throw 'Invalid source revision' }
        $gitCommit = $SourceRevision.Substring(0,12)
    }
    $gitBranch = (& git rev-parse --abbrev-ref HEAD 2>$null | Select-Object -First 1)
    if (-not $gitBranch) { $gitBranch = 'unknown' }
    $buildStamp = (Get-Date).ToUniversalTime().ToString('yyyyMMddHHmmss')
    $env:VODKA_BUILD_ID = "$gitCommit-$buildStamp"
    $env:LUFFY_BUILD_ID = "$gitCommit-$buildStamp"

    if ($Validate) {
        Invoke-Checked 'cargo' @('test', '--workspace')
        Invoke-Checked 'pnpm.cmd' @('--dir', 'launcher', 'test')
    }

    # Build WaveLauncher frontend & Tauri release host
    Invoke-Checked 'pnpm.cmd' @('--dir', 'launcher', 'build')
    if ($Validate) {
        Invoke-Checked 'cargo' @('test', '--manifest-path', 'launcher\src-tauri\Cargo.toml')
    }
    Invoke-Checked 'cargo' @('build', '--release', '--manifest-path', 'launcher\src-tauri\Cargo.toml')

    # Build workspace release binaries + diagnostics runtime
    Invoke-Checked 'cargo' @('build', '--release', '-p', 'larp', '-p', 'luffy-validator', '-p', 'luffy-gpu-check', '-p', 'luffy-vision')
    Invoke-Checked 'cargo' @('build', '--profile', 'diag', '-p', 'larp', '--features', 'diagnostics')

    # Ensure destination preserves existing verified runtimes before cleaning binaries
    $tempRuntimes = Join-Path $root 'target\_preserved_runtimes'
    if (Test-Path $tempRuntimes) { Remove-Item -Recurse -Force $tempRuntimes }
    New-Item -ItemType Directory -Force $tempRuntimes | Out-Null
    foreach ($rel in @('D3D12', 'SDL3.dll')) {
        $existing = Join-Path $dest $rel
        if (Test-Path $existing) {
            Copy-Item -LiteralPath $existing -Destination (Join-Path $tempRuntimes $rel) -Recurse -Force
        }
    }

    if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
    New-Item -ItemType Directory -Force $dest | Out-Null

    foreach ($rel in @('D3D12', 'SDL3.dll')) {
        $saved = Join-Path $tempRuntimes $rel
        if (Test-Path $saved) {
            Copy-Item -LiteralPath $saved -Destination (Join-Path $dest $rel) -Recurse -Force
        }
    }
    Remove-Item -Recurse -Force $tempRuntimes -ErrorAction SilentlyContinue

    if (-not $SkipRuntimes) {
        if (-not (Test-Path (Join-Path $dest 'D3D12\D3D12Core.dll')) -or -not (Test-Path (Join-Path $dest 'SDL3.dll'))) {
            Write-Host ">> get-runtimes.ps1 -Destination $dest -Components D3D12,SDL3" -ForegroundColor Cyan
            & (Join-Path $PSScriptRoot 'get-runtimes.ps1') -Destination $dest -Components @('D3D12', 'SDL3') -Confirm:$false
            if ($LASTEXITCODE -ne 0) {
                throw "get-runtimes.ps1 failed ($LASTEXITCODE)"
            }
        }
    }

    # Copy built executables cleanly
    $cargoTarget = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    Copy-Item -LiteralPath (Join-Path $cargoTarget 'release\vodka.exe') -Destination (Join-Path $dest 'Luffy.exe') -Force
    Copy-Item -LiteralPath (Join-Path $cargoTarget 'diag\vodka.exe') -Destination (Join-Path $dest 'Luffy.Dev.exe') -Force
    Copy-Item -LiteralPath (Join-Path $cargoTarget 'release\luffy-validator.exe') -Destination (Join-Path $dest 'luffy-validator.exe') -Force
    Copy-Item -LiteralPath (Join-Path $cargoTarget 'release\luffy-vision.exe') -Destination (Join-Path $dest 'luffy-vision.exe') -Force
    Copy-Item -LiteralPath (Join-Path $cargoTarget 'release\luffy-gpu-check.exe') -Destination (Join-Path $dest 'luffy-gpu-check.exe') -Force
    Copy-Item -LiteralPath (Join-Path $root 'launcher\src-tauri\target\release\larp-launcher.exe') -Destination (Join-Path $dest 'Luffy.Launcher.exe') -Force

    # Copy compiled shader replacements
    $shaderSrc = Join-Path $cargoTarget 'shader-replace'
    if (-not (Get-ChildItem -LiteralPath $shaderSrc -File -Filter '*.dxil' -ErrorAction SilentlyContinue)) {
        throw "Compiled shader replacements missing under $shaderSrc"
    }
    Copy-Item -LiteralPath $shaderSrc -Destination (Join-Path $dest 'shader-replace') -Recurse -Force

    # Copy public testing docs and license notices
    foreach ($doc in @('LICENSE', 'THIRD_PARTY_NOTICES.md', 'README.md', 'BUILD_GUIDE.md', 'KNOWN_ISSUES.md', 'Z3_MCP_SETUP.md', 'Z3_VISION_ARCHITECTURE.md')) {
        if (Test-Path (Join-Path $root $doc)) {
            Copy-Item -LiteralPath (Join-Path $root $doc) -Destination (Join-Path $dest $doc) -Force
        }
    }

    # Security/cleanliness audit: ensure no game files or saves leaked in
    $forbidden = Get-ChildItem -LiteralPath $dest -Recurse -File | Where-Object {
        $_.Extension -in @('.rpf', '.xvd', '.xs', '.pdb') -or $_.Name -ieq 'game_scarlett_master.exe' -or $_.Name -ieq 'settings.ini'
    }
    if ($forbidden) {
        $forbidden | Remove-Item -Force
    }

    $utcNow = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    @"
Product       : Luffy Public Testing Release (Windows x64 + NVIDIA RTX)
Branch        : $gitBranch
Commit        : $gitCommit
Build ID      : $($env:LUFFY_BUILD_ID)
Built UTC     : $utcNow
"@ | Set-Content -LiteralPath (Join-Path $dest 'BUILD_INFO.txt') -Encoding Ascii

    # Generate SHA-256 checksums for all distributed executables and DLLs
    $hashTargets = Get-ChildItem -LiteralPath $dest -Recurse -File | Where-Object {
        $_.Extension -in @('.exe', '.dll') -and $_.Name -ne 'CHECKSUMS.sha256'
    } | Sort-Object FullName
    $lines = foreach ($f in $hashTargets) {
        $h = (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $rel = $f.FullName.Substring($dest.Length).TrimStart('\', '/').Replace('\', '/')
        "{0}  {1}" -f $h, $rel
    }
    $lines | Set-Content -LiteralPath (Join-Path $dest 'CHECKSUMS.sha256') -Encoding Ascii

    Write-Host "`nPackaged Luffy release bundle cleanly into: $dest" -ForegroundColor Green
    $lines | ForEach-Object { Write-Host "  $_" }
} finally {
    Pop-Location
}
