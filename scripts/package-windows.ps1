# Bundle the portable app. Add -Installer to also build the per-user setup EXE.
# Usage: pwsh/powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 [release|debug]
param(
    [ValidateSet("release", "debug")]
    [string]$Profile = "release",
    [switch]$Installer,
    [string]$MakeNSIS = ""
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
$CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $Version = $Matches[1]
} else {
    throw "Cargo.toml 缺少工作区版本号"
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

if (Test-Path -LiteralPath $BundleDir) {
    if ((Resolve-Path -LiteralPath $BundleDir).Path -ne [IO.Path]::GetFullPath($BundleDir) -or
        ((Get-Item -LiteralPath $BundleDir).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        (Get-ChildItem -LiteralPath $BundleDir -Force -Recurse -Attributes ReparsePoint)) { throw "Unexpected bundle path" }
    Remove-Item -LiteralPath $BundleDir -Recurse -Force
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
Remove-Item -LiteralPath $StageApp, $StageCli -Force
if (-not (Get-ChildItem -LiteralPath $StageDir -Force)) { Remove-Item -LiteralPath $StageDir }

# Include only the runner module, never local test or cache files.
$Recorder = Join-Path $BundleDir "resources\python\rc"
New-Item -ItemType Directory -Force -Path $Recorder | Out-Null
foreach ($file in @("__init__.py","recorder.py")) {
    Copy-Item -LiteralPath (Join-Path $RepoRoot "python\rc\$file") -Destination $Recorder
}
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

if ($Installer) {
    if (-not $MakeNSIS) {
        $compiler = Get-Command makensis.exe -ErrorAction SilentlyContinue
        if ($compiler) { $MakeNSIS = $compiler.Source }
        else { $MakeNSIS = Join-Path ${env:ProgramFiles(x86)} "NSIS\makensis.exe" }
    }
    if (-not (Test-Path -LiteralPath $MakeNSIS -PathType Leaf)) {
        throw "Install NSIS 3 or pass -MakeNSIS with the path to makensis.exe."
    }
    $Setup = Join-Path $OutRoot "$BundleName-Setup.exe"
    $AppIcon = Join-Path $RepoRoot "crates\rc-app\assets\EvidWeave.ico"
    & $MakeNSIS /V2 /INPUTCHARSET UTF8 "/DVERSION=$Version" "/DBUNDLE=$BundleDir" "/DOUTPUT=$Setup" "/DAPPICON=$AppIcon" (Join-Path $PSScriptRoot "windows-installer.nsi")
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $Setup -PathType Leaf)) { throw "NSIS failed: $LASTEXITCODE" }
    Write-Output "INSTALLER=$Setup"
    Write-Output "SETUP_SHA256=$((Get-FileHash -LiteralPath $Setup -Algorithm SHA256).Hash.ToLowerInvariant())"
}
