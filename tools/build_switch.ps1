#requires -Version 7
<# Build a Switch artifact from the pinned toolchain on Linux or native Windows. #>
param(
    [string]$TargetDir = $env:CARGO_TARGET_DIR,
    [switch]$Diagnostic,
    [switch]$PrepareOnly,
    [string]$AuditDir
)

$ErrorActionPreference = 'Stop'
$tree = Split-Path -Parent $PSScriptRoot
if (-not $TargetDir) { $TargetDir = Join-Path $tree 'target' }
$target = [IO.Path]::GetFullPath($TargetDir)
$source = Join-Path $PSScriptRoot 'switch_rustc.rs'
$digest = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash.ToLowerInvariant()
$buildDir = Join-Path $target "normalized-$digest"
$wrapper = Join-Path $buildDir $(if ($IsWindows) { 'rustc-wrapper.exe' } else { 'rustc-wrapper' })

New-Item -ItemType Directory -Force -Path $buildDir | Out-Null
$timer = [Diagnostics.Stopwatch]::StartNew()
& rustup run skyline-v3 rustc --edition=2024 -D warnings $source -o $wrapper
if ($LASTEXITCODE) { throw "Could not build the Switch rustc wrapper (exit $LASTEXITCODE)" }
Write-Host "Switch wrapper compile: $($timer.ElapsedMilliseconds) ms"
$environment = @{
    CARGO_TARGET_DIR = $target
    CARGO_BUILD_BUILD_DIR = $buildDir
    RUSTC_WRAPPER = $wrapper
}
if ($AuditDir) {
    $audit = [IO.Path]::GetFullPath($AuditDir)
    New-Item -ItemType Directory -Force -Path $audit | Out-Null
    $environment.TR_SWITCH_AUDIT = $audit
}
if ($PrepareOnly) { return $environment }

$previous = @{}
Push-Location -LiteralPath $tree
try {
    foreach ($name in $environment.Keys) {
        $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        [Environment]::SetEnvironmentVariable($name, $environment[$name], 'Process')
    }
    $flags = if ($Diagnostic) { @('--features', 'diag') } else { @() }
    & cargo skyline build --release @flags
    if ($LASTEXITCODE) { throw "Switch build failed (exit $LASTEXITCODE)" }
    $releaseDir = Join-Path $target 'aarch64-skyline-switch/release'
    if (-not $Diagnostic) {
        $python = if ($IsWindows) { 'python' } else { '/usr/bin/python3' }
        & $python -I -B (Join-Path $PSScriptRoot 'check_exports.py') (Join-Path $releaseDir 'libtraining_rooms.so')
        if ($LASTEXITCODE) { throw 'TrainingRooms release export check failed' }
    }
    Get-Item -LiteralPath (Join-Path $releaseDir 'libtraining_rooms.nro')
} finally {
    foreach ($name in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
    }
    Pop-Location
}
