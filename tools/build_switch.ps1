#requires -Version 7
<# Build a Switch artifact from the pinned toolchain on Linux or native Windows. #>
param(
    [string]$TargetDir = $env:CARGO_TARGET_DIR,
    [switch]$Diagnostic
)

$ErrorActionPreference = 'Stop'
$tree = Split-Path -Parent $PSScriptRoot
if (-not $TargetDir) { $TargetDir = Join-Path $tree 'target' }
$target = [IO.Path]::GetFullPath($TargetDir)
$source = Join-Path $PSScriptRoot 'switch_rustc.rs'
$digest = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash.ToLowerInvariant()
$buildDir = Join-Path $target "normalized-$digest"
$wrapper = Join-Path $buildDir $(if ($IsWindows) { 'rustc-wrapper.exe' } else { 'rustc-wrapper' })
$previous = @{
    CARGO_TARGET_DIR = $env:CARGO_TARGET_DIR
    CARGO_BUILD_BUILD_DIR = $env:CARGO_BUILD_BUILD_DIR
    RUSTC_WRAPPER = $env:RUSTC_WRAPPER
}

New-Item -ItemType Directory -Force -Path $buildDir | Out-Null
Push-Location -LiteralPath $tree
try {
    & rustup run skyline-v3 rustc --edition=2024 -D warnings $source -o $wrapper
    if ($LASTEXITCODE) { throw "Could not build the Switch rustc wrapper (exit $LASTEXITCODE)" }
    $env:CARGO_TARGET_DIR = $target
    $env:CARGO_BUILD_BUILD_DIR = $buildDir
    $env:RUSTC_WRAPPER = $wrapper
    $flags = if ($Diagnostic) { @('--features', 'diag') } else { @() }
    & cargo skyline build --release @flags
    if ($LASTEXITCODE) { throw "Switch build failed (exit $LASTEXITCODE)" }
    Get-Item -LiteralPath (Join-Path $target 'aarch64-skyline-switch/release/libtraining_rooms.nro')
} finally {
    foreach ($name in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
    }
    Pop-Location
}
