#!/bin/sh
# Install the version shipped with this checkout; leave other skills alone.
set -eu
cd "$(dirname "$0")/.."
src=skills/evidweave-cli
dst="${CODEX_HOME:-$HOME/.codex}/skills/evidweave-cli"
if [ -L "$dst" ]; then
    printf '%s\n' "技能目录是符号链接，请先确认安装目标：$dst" >&2
    exit 1
fi
mkdir -p "$dst/agents" "$dst/references" "$dst/scripts"
for file in SKILL.md agents/openai.yaml references/build.md references/records.md \
            references/plan.md references/flow.md references/analysis.md references/cards.md references/experiment-report.md references/canvas.md references/external-functions.md references/relations.md references/replay.md scripts/paired_labels.py; do
    install -m 644 "$src/$file" "$dst/$file"
done
printf '%s\n' "$dst"
