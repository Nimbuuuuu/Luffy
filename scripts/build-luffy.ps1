[CmdletBinding()]
param(
    [string]$OutputDirectory,
    [switch]$Validate,
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $root 'target\luffy-tauri' }
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'

function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program exited with code $LASTEXITCODE" }
}

Push-Location -LiteralPath $root
try {
    if (Test-Path -LiteralPath (Join-Path $output 'shader-replace')) {
        throw "Choose a fresh output directory to preserve the existing shader files in $output."
    }
    $launcherRoot = Join-Path $root 'launcher'
    $launcherTarget = Join-Path $launcherRoot 'src-tauri\target'
    Push-Location -LiteralPath $launcherRoot
    try {
        $pnpm = (Get-Command pnpm.cmd -ErrorAction Stop).Source
        $installArgs = @('install', '--frozen-lockfile')
        if ($Offline) { $installArgs += '--offline' }
        Invoke-Checked $pnpm $installArgs
        if ($Validate) { Invoke-Checked $pnpm @('test') }
        Invoke-Checked $pnpm @('run', 'build')
    } finally {
        Pop-Location
    }
    $tauriArgs = @('--locked', '--manifest-path', (Join-Path $launcherRoot 'src-tauri\Cargo.toml'), '--target-dir', $launcherTarget)
    if ($Offline) { $tauriArgs += '--offline' }
    if ($Validate) { Invoke-Checked 'cargo' (@('test') + $tauriArgs) }
    Invoke-Checked 'cargo' (@('build', '--release') + $tauriArgs)
    $launcher = Join-Path $launcherTarget 'release\larp-launcher.exe'

    $cargoArgs = @('build', '--locked', '-p', 'larp')
    if ($Offline) { $cargoArgs += '--offline' }
    if ($Validate) {
        $suite = @('test','--locked','--lib','-p','larp-gpu','-p','larp-shader','-p','larp-pipeline')
        if ($Offline) { $suite += '--offline' }
        Invoke-Checked 'cargo' $suite
    }
    Invoke-Checked 'cargo' ($cargoArgs + '--release')
    Invoke-Checked 'cargo' ($cargoArgs + @('--profile', 'diag', '--features', 'diagnostics'))
    $testDir = Join-Path $root ('target\luffy-check-' + [guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $testDir
    $compare = Join-Path $testDir 'Luffy.Compare.exe'
    Invoke-Checked $compiler @('/nologo','/optimize+',"/out:$compare",'/r:System.Drawing.dll','scripts\CompareFrames.cs')
    Invoke-Checked 'powershell.exe' @('-NoProfile','-File','scripts\tests\check-luffy.ps1','-Compare',$compare)
    $shaderSource = Join-Path $root 'target\shader-replace'
    if (-not (Get-ChildItem -LiteralPath $shaderSource -File -Filter '*.dxil' -ErrorAction SilentlyContinue)) {
        throw "Replacement shaders are missing from $shaderSource."
    }
    $null = New-Item -ItemType Directory -Path $output -Force
    $cargoTarget = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    Copy-Item -LiteralPath $launcher -Destination (Join-Path $output 'Luffy.Launcher.exe') -Force
    Copy-Item -LiteralPath (Join-Path $cargoTarget 'release\vodka.exe') -Destination (Join-Path $output 'vodka.exe') -Force
    Copy-Item -LiteralPath (Join-Path $cargoTarget 'diag\vodka.exe') -Destination (Join-Path $output 'vodka-dev.exe') -Force
    Copy-Item -LiteralPath $compare,'scripts\measure-luffy.ps1','LICENSE','LUFFY.md' -Destination $output -Force
    Copy-Item -LiteralPath $shaderSource -Destination (Join-Path $output 'shader-replace') -Recurse
    $paths = @('Luffy.Launcher.exe','vodka.exe','vodka-dev.exe','Luffy.Compare.exe','measure-luffy.ps1') | ForEach-Object { Join-Path $output $_ }
    $hashes = Get-FileHash -LiteralPath $paths
    $hashes | ForEach-Object { '{0}  {1}' -f $_.Hash.ToLowerInvariant(), [IO.Path]::GetFileName($_.Path) } |
        Set-Content -LiteralPath (Join-Path $output 'SHA256SUMS.txt') -Encoding Ascii
    $hashes
    $fixture = Get-Item -LiteralPath $testDir
    if ($fixture.Parent.FullName -eq (Join-Path $root 'target') -and
        $fixture.Name -match '^luffy-check-[0-9a-f]{32}$' -and
        -not ($fixture.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
        -not ($fixture.Parent.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
        -not (Get-ChildItem -LiteralPath $fixture.FullName -Recurse -Force -Attributes ReparsePoint)) {
        Remove-Item -LiteralPath $fixture.FullName -Recurse -Force
    }
} finally {
    Pop-Location
}
