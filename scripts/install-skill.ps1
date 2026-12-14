# Install the evidweave-cli AI skill shipped with this checkout on Windows.
# Usage: powershell -ExecutionPolicy Bypass -File scripts/install-skill.ps1
$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Src = Join-Path $RepoRoot "skills\evidweave-cli"
$CodexHome = if ($env:CODEX_HOME) { $env:CODEX_HOME } else { Join-Path $env:USERPROFILE ".codex" }
$Dst = Join-Path $CodexHome "skills\evidweave-cli"

if (Test-Path $Dst) {
    $Item = Get-Item -LiteralPath $Dst -Force
    if ($Item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "技能目录是符号链接或联接点，请先确认安装目标：$Dst"
    }
}

$Files = @(
    "SKILL.md",
    "agents\openai.yaml",
    "references\build.md",
    "references\records.md",
    "references\plan.md",
    "references\flow.md",
    "references\analysis.md",
    "references\cards.md",
    "references\experiment-report.md",
    "references\canvas.md",
    "references\external-functions.md",
    "references\relations.md",
    "references\replay.md",
    "scripts\paired_labels.py"
)

foreach ($Rel in $Files) {
    $From = Join-Path $Src $Rel
    $To = Join-Path $Dst $Rel
    $Parent = Split-Path -Parent $To
    New-Item -ItemType Directory -Force -Path $Parent | Out-Null
    Copy-Item -LiteralPath $From -Destination $To -Force
}

Write-Output $Dst
