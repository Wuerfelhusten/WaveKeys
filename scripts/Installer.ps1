# Copyright (c) Modding Forge
#
# Builds the release executable and the Inno Setup installer:
#   <target>\installer\WaveKeys-<version>-setup.exe and its .sha256 file.
# <target> is $env:CARGO_TARGET_DIR, or .\target. Needs Inno Setup 6
# and the Visual Studio C++ build tools, whose vcruntime140.dll the installer ships.

param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }

if (-not $SkipBuild) {
    cargo build --release --locked -p wavekeys
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
}

$manifest = Get-Content (Join-Path $root 'Cargo.toml') -Raw
if ($manifest -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'workspace version not found' }
$version = $Matches[1]
$numeric = ($version -split '[-+]')[0] + '.0'

$binary = Join-Path $target 'release\wavekeys.exe'
$icon = Get-ChildItem (Join-Path $target 'release\build') -Filter wavekeys.ico -Recurse |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $icon) { throw 'wavekeys.ico not found; build the release first' }

$iscc = @(
    (Get-Command iscc -ErrorAction SilentlyContinue).Source,
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 (ISCC.exe) not found' }

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path $vswhere)) { throw 'Visual Studio or its build tools not found' }
$runtime = & $vswhere -latest -products * -find 'VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT\vcruntime140.dll' |
    Sort-Object { [version](Get-Item $_).VersionInfo.FileVersion } | Select-Object -Last 1
if (-not $runtime) { throw 'vcruntime140.dll not found in Visual Studio' }

$output = Join-Path $target 'installer'
& $iscc /Q "/O$output" "/DAppVersion=$version" "/DFileVersion=$numeric" `
    "/DBinary=$binary" "/DIcon=$($icon.FullName)" "/DRuntime=$runtime" `
    (Join-Path $root 'installer\WaveKeys.iss')
if ($LASTEXITCODE -ne 0) { throw 'ISCC failed' }

$setup = Join-Path $output "WaveKeys-$version-setup.exe"
$hash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $(Split-Path $setup -Leaf)" | Set-Content "$setup.sha256" -Encoding ascii
Write-Output $setup
