# Build a standalone portable Windows x64 bundle for EvidWeave (rc-app + rc-cli + skill).
# Usage: pwsh/powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 [release|debug]
param(
    [ValidateSet("release", "debug")]
    [string]$Profile = "release"
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot

# Ensure user-installed Rust / MinGW tools are visible without shadowing system tools.
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($UserPath) {
    $env:PATH = "$env:PATH;$UserPath"
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "未找到 cargo，请先安装 Rust 工具链（https://rustup.rs/）。"
}

# Read workspace version from Cargo.toml.
$Version = "2.0.10"
$CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $Version = $Matches[1]
}

# GNU binutils ld.exe on Windows can fail when output paths contain non-ASCII characters.
# Automatically route CARGO_TARGET_DIR to an ASCII path if the checkout path is non-ASCII.
$HasNonAscii = ($RepoRoot.ToCharArray() | Where-Object { [int]$_ -gt 127 }).Count -gt 0
if (-not $env:CARGO_TARGET_DIR -and $HasNonAscii) {
    $env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA "evidweave-target"
}
$BuildTargetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $RepoRoot "target" }

$CargoArgs = @("build", "--locked", "-p", "rc-app", "-p", "rc-cli")
if ($Profile -eq "release") {
    $CargoArgs += "--release"
}

Write-Host "[EvidWeave] Building ($Profile) with CARGO_TARGET_DIR=$BuildTargetRoot ..."
& cargo @CargoArgs
if ($LASTEXITCODE -ne 0) {
    throw "cargo build 失败（退出码 $LASTEXITCODE）"
}

$BuildDir = Join-Path $BuildTargetRoot $Profile
$OutRoot = Join-Path $RepoRoot (Join-Path "target" $Profile)
$BundleName = "EvidWeave-$Version-Windows-x64"
$BundleDir = Join-Path $OutRoot $BundleName
$ZipPath = Join-Path $OutRoot "$BundleName.zip"

if (Test-Path $BundleDir) {
    Remove-Item -Recurse -Force $BundleDir
}
New-Item -ItemType Directory -Force -Path $BundleDir | Out-Null

$AppExe = Join-Path $BundleDir "EvidWeave.exe"
$CliExe = Join-Path $BundleDir "rc-cli.exe"
$StageDir = Join-Path $BuildDir "pkg-stage"
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
$StageApp = Join-Path $StageDir "EvidWeave.exe"
$StageCli = Join-Path $StageDir "rc-cli.exe"
Copy-Item (Join-Path $BuildDir "rc-app.exe") $StageApp -Force
Copy-Item (Join-Path $BuildDir "rc-cli.exe") $StageCli -Force

$IsGnuToolchain = ((& rustc -vV) -join "`n") -match 'host:\s*\S+-gnu'
if ($Profile -eq "release" -and $IsGnuToolchain -and (Get-Command strip.exe -ErrorAction SilentlyContinue)) {
    & strip.exe --strip-unneeded $StageApp $StageCli
    if ($LASTEXITCODE -ne 0) {
        Write-Warning "strip.exe 返回退出码 $LASTEXITCODE，保留未裁剪二进制继续打包"
        Copy-Item (Join-Path $BuildDir "rc-app.exe") $StageApp -Force
        Copy-Item (Join-Path $BuildDir "rc-cli.exe") $StageCli -Force
    }
}

Copy-Item $StageApp $AppExe -Force
Copy-Item $StageCli $CliExe -Force
Remove-Item -Recurse -Force $StageDir -ErrorAction SilentlyContinue

# Bundle matching AI skill and docs.
$SkillDst = Join-Path $BundleDir "skills\evidweave-cli"
New-Item -ItemType Directory -Force -Path $SkillDst | Out-Null
Copy-Item (Join-Path $RepoRoot "skills\evidweave-cli\*") $SkillDst -Recurse -Force
Copy-Item (Join-Path $RepoRoot "README.md") (Join-Path $BundleDir "README.md") -Force
Copy-Item (Join-Path $RepoRoot "LICENSE") (Join-Path $BundleDir "LICENSE") -Force

if (Test-Path $ZipPath) {
    Remove-Item -Force $ZipPath
}
Compress-Archive -Path $BundleDir -DestinationPath $ZipPath -CompressionLevel Optimal

$Hash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Output "BUNDLE=$BundleDir"
Write-Output "ZIP=$ZipPath"
Write-Output "SHA256=$Hash"
