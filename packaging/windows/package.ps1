# Build and package sshrr for Windows:
#
#   $Dist\sshrr-<version>-windows-<arch>.msi   per-user installer (see sshrr.wxs)
#   $Dist\sshrr-<version>-windows-<arch>.zip   portable: sshrr.exe, sshrr-cli.exe, portable.txt, readme, licences
#
# Usage: ./packaging/windows/package.ps1 [-Arch x64|arm64] [-SkipBuild] [-SkipMsi]
#
# Needs: cargo with the MSVC toolchain (the Windows SDK's rc.exe embeds the icon; the build fails
# without it here, see apps/sshrr/build.rs), and for the MSI WiX v5:
#   dotnet tool install --global wix --version 5.0.2
#   wix extension add -g WixToolset.UI.wixext/5.0.2 WixToolset.Util.wixext/5.0.2
# The files are not code-signed yet, so SmartScreen warns on first run.
[CmdletBinding()]
param(
    [ValidateSet('x64', 'arm64')]
    [string]$Arch = $(if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }),
    [switch]$SkipBuild,
    [switch]$SkipMsi
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path

# The version lives in one place: [workspace.package] version in the root Cargo.toml.
function Get-WorkspaceVersion {
    $inPackage = $false
    foreach ($line in Get-Content -LiteralPath (Join-Path $Root 'Cargo.toml')) {
        if ($line -match '^\[') { $inPackage = ($line.Trim() -eq '[workspace.package]'); continue }
        if ($inPackage -and $line -match '^\s*version\s*=\s*"([^"]+)"') { return $Matches[1] }
    }
    throw 'Could not read [workspace.package] version from Cargo.toml.'
}
$Version = if ($env:SSHRR_VERSION) { $env:SSHRR_VERSION.TrimStart('v') } else { Get-WorkspaceVersion }
if ($Version -notmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$') {
    throw "'$Version' is not a semantic version."
}

$Target = if ($Arch -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }
$Dist = if ($env:DIST) { $env:DIST } else { Join-Path $Root 'dist\release' }
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
if (-not $env:SSHRR_BUILD_SHA) {
    $sha = git -C $Root rev-parse HEAD 2>$null
    if ($LASTEXITCODE -eq 0) { $env:SSHRR_BUILD_SHA = $sha }
}

$BaseName = "sshrr-$Version-windows-$Arch"
Write-Host "==> sshrr $Version for Windows $Arch"

if (-not $SkipBuild) {
    # A release must carry its icon and version resources: fail instead of warning.
    $env:SSHRR_REQUIRE_WINRES = '1'
    Push-Location $Root
    try {
        cargo build --release --locked -p sshrr -p sshrr-cli --target $Target
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)." }
    } finally {
        Pop-Location
    }
}
$Bin = Join-Path $TargetDir "$Target\release"

$Work = Join-Path $TargetDir 'windows-package'
$Stage = Join-Path $Work $BaseName
if (Test-Path $Work) { Remove-Item -Recurse -Force $Work }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
foreach ($file in 'sshrr.exe', 'sshrr-cli.exe') {
    Copy-Item -LiteralPath (Join-Path $Bin $file) -Destination $Stage
}
foreach ($file in 'README.md', 'LICENSE-MIT', 'LICENSE-APACHE') {
    Copy-Item -LiteralPath (Join-Path $Root $file) -Destination $Stage
}

# Smoke test: the CLI runs on this machine (an arm64 build runs only on an arm64 runner).
$native = ($Arch -eq 'arm64') -eq ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64')
if ($native) {
    & (Join-Path $Stage 'sshrr-cli.exe') --version
    if ($LASTEXITCODE -ne 0) { throw 'sshrr-cli.exe --version failed.' }
}
$info = (Get-Item (Join-Path $Stage 'sshrr.exe')).VersionInfo
if ($info.ProductName -ne 'sshrr') { throw 'sshrr.exe has no version resource.' }

# ---- MSI ----------------------------------------------------------------------------------------
if (-not $SkipMsi) {
    if (-not (Get-Command wix -ErrorAction SilentlyContinue)) {
        throw 'wix not found: dotnet tool install --global wix --version 5.0.2 (or pass -SkipMsi).'
    }
    # MSI versions are numeric: 1.2.3-rc.1 installs as 1.2.3 and the wizard shows the full one.
    $MsiVersion = ($Version -split '-')[0]
    $Banner = Join-Path $Work 'installer-banner.bmp'
    $Dialog = Join-Path $Work 'installer-dialog.bmp'
    Push-Location $Root
    try {
        cargo xtask installer-art $Banner $Dialog
        if ($LASTEXITCODE -ne 0) { throw "cargo xtask installer-art failed ($LASTEXITCODE)." }
    } finally {
        Pop-Location
    }
    $Msi = Join-Path $Dist "$BaseName.msi"
    wix build (Join-Path $PSScriptRoot 'sshrr.wxs') -arch $Arch `
        -ext WixToolset.UI.wixext -ext WixToolset.Util.wixext `
        -culture en-US -loc (Join-Path $PSScriptRoot 'sshrr.en-us.wxl') `
        -d "Version=$MsiVersion" -d "DisplayVersion=$Version" -d "BinDir=$Stage" `
        -d "IconPath=$(Join-Path $Root 'assets\app-icon\sshrr.ico')" -d "BannerBmp=$Banner" -d "DialogBmp=$Dialog" `
        -o $Msi
    if ($LASTEXITCODE -ne 0) { throw "wix build failed ($LASTEXITCODE)." }
    # ICE validation (needs the Windows Installer service, which hosted runners have).
    wix msi validate $Msi -intermediateFolder (Join-Path $Work 'msi-validation')
    if ($LASTEXITCODE -ne 0) { throw "wix msi validate failed ($LASTEXITCODE)." }
    # wix writes debug symbols (.wixpdb) next to the MSI; keep them out of the release files.
    Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $Dist "$BaseName.wixpdb")
    Write-Host "wrote $Msi"
}

# ---- portable zip -------------------------------------------------------------------------------
# portable.txt marks an unpacked zip, which sshrr updates by unpacking the next zip over it; a copy
# the MSI installed is updated by the next MSI (crates/sshrr-update/src/kind.rs).
Set-Content -LiteralPath (Join-Path $Stage 'portable.txt') -Encoding ascii `
    -Value 'This copy of sshrr was unpacked from the zip. sshrr updates it by unpacking the next release''s zip here.'
$Zip = Join-Path $Dist "$BaseName.zip"
if (Test-Path $Zip) { Remove-Item -Force $Zip }
Compress-Archive -Path $Stage -DestinationPath $Zip -CompressionLevel Optimal
Write-Host "wrote $Zip"
if ($env:GITHUB_ACTIONS) { Write-Host '::warning::The Windows files are not code-signed yet.' }
Write-Host '==> done'
