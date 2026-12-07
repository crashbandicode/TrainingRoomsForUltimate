#requires -Version 7
<#
.SYNOPSIS
Build the native Windows release with the same compiler inputs as Linux.
.PARAMETER TargetDir
A new output directory for this build, outside the source checkout.
.PARAMETER PrepareOnly
Return the compiler environment for a build runner that already owns this target directory.
#>
param(
    [Parameter(Mandatory)]
    [string]$TargetDir,
    [switch]$PrepareOnly
)

$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'Use cargo skyline build --release on Linux.' }
$target = [IO.Path]::GetFullPath($TargetDir)
if (Test-Path -LiteralPath $target) { throw "Choose a new output directory: $target" }
$tree = Split-Path -Parent $PSScriptRoot
$wrapper = Join-Path $target 'native-release-rustc.exe'
$prior = @{
    CARGO_TARGET_DIR = $env:CARGO_TARGET_DIR
    RUSTC_WRAPPER = $env:RUSTC_WRAPPER
    TR_NATIVE_RELEASE_UNITS = $env:TR_NATIVE_RELEASE_UNITS
}
New-Item -ItemType Directory -Path $target | Out-Null
Push-Location -LiteralPath $tree
try {
    & rustup run skyline-v3 rustc --edition=2024 -D warnings "$PSScriptRoot/native_release_rustc.rs" -o $wrapper
    if ($LASTEXITCODE) { throw "Could not build the native rustc wrapper (exit $LASTEXITCODE)" }
    $buildEnvironment = @{
        CARGO_TARGET_DIR = $target
        RUSTC_WRAPPER = $wrapper
        TR_NATIVE_RELEASE_UNITS = Join-Path $PSScriptRoot 'native_release_units.tsv'
    }
    if ($PrepareOnly) { return $buildEnvironment }
    foreach ($name in $buildEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($name, $buildEnvironment[$name], 'Process')
    }
    & cargo skyline build --release
    if ($LASTEXITCODE) { throw "Switch release build failed (exit $LASTEXITCODE)" }
    Get-Item -LiteralPath (Join-Path $target 'aarch64-skyline-switch/release/libtraining_rooms.nro')
} finally {
    foreach ($name in $prior.Keys) {
        [Environment]::SetEnvironmentVariable($name, $prior[$name], 'Process')
    }
    Pop-Location
}
