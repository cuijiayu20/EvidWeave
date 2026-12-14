"""EvidWeave 外部运行记录器：在训练/评测脚本中记录 commit、diff、参数、指标与 eval_id。"""

from __future__ import annotations

import errno
import hashlib
import json
import math
import os
import platform
import subprocess
import sys
import time
import tempfile
import uuid
from pathlib import Path
from typing import Any


def _now_ms() -> int:
    return int(time.time() * 1000)


def _short_id(prefix: str, seed_text: str) -> str:
    digest = hashlib.blake2b(seed_text.encode("utf-8"), digest_size=8).hexdigest()[:10]
    return f"{prefix}_{digest}"


# Untracked model code is absent from "git diff HEAD". Capture only source
# files, never arbitrary datasets, credentials, ignored files or run outputs.
_SOURCE = ("py", "pyi", "cpp", "hpp", "c", "h", "cu", "cuh", "rs", "jl", "r",
           "sh", "ps1", "js", "ts", "tsx", "m", "java", "go")
_MAX_EXTRA = 8 * 1024 * 1024


def _snapshot(cwd: Path) -> tuple[str, bool, str | None, str | None, list[str]]:
    def git(args: list[str], *, new_file: bool = False) -> str:
        kwargs: dict[str, Any] = {}
        if os.name == "nt":
            kwargs["creationflags"] = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        res = subprocess.run(
            ["git", *args], cwd=str(cwd), capture_output=True, timeout=8,
            check=False, **kwargs,
        )
        if res.returncode != (1 if new_file else 0):
            raise ValueError("Git snapshot unavailable")
        return res.stdout.decode("utf-8")

    commit = "unknown"
    files: list[str] = []
    try:
        cwd = Path(git(["rev-parse", "--show-toplevel"]).rstrip("\r\n"))
        commit = git(["rev-parse", "--verify", "HEAD"]).strip()
        names = git(["diff", "--no-ext-diff", "--name-only", "-z", "HEAD", "--"])
        files = [s for s in names.split("\0") if s]
        others = git(["ls-files", "--others", "--exclude-standard", "-z", "--",
                      *(f"*.{s}" for s in _SOURCE)])
        extra = sorted(s for s in others.split("\0") if s)
        files.extend(extra)
        if not files:
            return commit, False, None, None, []
        flags = ["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--full-index"]
        patches = [git([*flags, "HEAD", "--"])] if names else []
        if len(extra) > 128:
            raise ValueError("Too many untracked files")
        budget = _MAX_EXTRA
        for rel in extra:
            path = cwd / rel
            if path.is_symlink() or not path.is_file() or not path.resolve().is_relative_to(cwd.resolve()):
                raise ValueError("Unsafe source path")
            budget -= path.stat().st_size
            if budget < 0:
                raise ValueError("Untracked code exceeds snapshot limit")
            patches.append(git([*flags, "--no-index", "--", "/dev/null", rel], new_file=True))
        diff = "".join(patches)
        if not diff or any(line.startswith(("Binary files ", "Subproject commit "))
                           for line in diff.splitlines()):
            raise ValueError("Incomplete patch")
        digest = hashlib.blake2b(diff.encode("utf-8"), digest_size=8).hexdigest()
        return commit, True, digest, diff, files
    except (OSError, ValueError, subprocess.SubprocessError):
        # Never let an empty or partial patch certify that two sources matched.
        return commit, True, None, None, files


def _git_info(cwd: Path) -> tuple[str, bool, str | None, str | None]:
    return _snapshot(cwd)[:4]


def _hash_file(path: Path) -> str:
    h = hashlib.blake2b(digest_size=8)
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


class RunRecorder:
    def __init__(
        self,
        run_dir: Path,
        *,
        project: str | None = None,
        params: dict[str, Any] | None = None,
        seed: int = 0,
        version_id: str | None = None,
        baseline_id: str | None = None,
        repo_dir: str | Path | None = None,
        parent_run_id: str | None = None,
        rerun_scope: str | None = None,
    ) -> None:
        self.run_dir = Path(run_dir).expanduser().resolve()
        self.run_dir.mkdir(parents=True, exist_ok=True)
        self.started_at = _now_ms()
        self.run_id = f"run_{uuid.uuid4().hex}"
        self.project = str(Path(project).expanduser()) if project else None
        self.params = dict(params or {})
        self.seed = int(seed)
        self.version_id = version_id
        self.baseline_id = baseline_id
        self.parent_run_id = parent_run_id
        self.rerun_scope = rerun_scope

        cwd = Path(repo_dir).expanduser().resolve() if repo_dir else Path.cwd()
        self.commit, self.dirty, self.diff_hash, diff_text, self.source_files = _snapshot(cwd)

        self.metrics: dict[str, float] = {}
        self.evals: list[dict[str, Any]] = []
        self.artifacts: list[dict[str, str]] = []
        self.finished = False
        self.curves_path = self.run_dir / "curves.jsonl"
        self._has_curves = False
        self._env = {
            "python": sys.version.split()[0],
            "platform": platform.platform(),
        }
        if self.curves_path.exists():
            raise FileExistsError(f"目录已包含运行曲线：{self.curves_path}")
        if diff_text:
            with (self.run_dir / "uncommitted.diff").open("xb") as patch:
                patch.write(diff_text.encode("utf-8"))
        self._flush(create=True)

    def _require_active(self) -> None:
        if self.finished:
            raise ValueError("运行已结束，请为后续记录新建 Run")

    def log(self, step: int | None = None, **metrics: float) -> None:
        self._require_active()
        converted = {k: float(v) for k, v in metrics.items()}
        if "ts" in converted or not all(math.isfinite(v) for v in converted.values()):
            raise ValueError("指标必须为有限数值，且不能使用时间戳保留键 ts")
        row: dict[str, Any] = {"ts": _now_ms()}
        if step is not None:
            row["step"] = step
        row.update(converted)
        self.metrics.update(converted)
        with self.curves_path.open("a", encoding="utf-8") as f:
            f.write(json.dumps(row, ensure_ascii=False) + "\n")
        self._has_curves = True
        self._flush()

    def log_eval(
        self,
        *,
        dataset_id: str,
        slice_id: str,
        metric: str,
        value: float,
        dataset_version: str = "1.0",
        slice_version: int = 1,
        protocol: str = "",
        sample_count: int = 0,
        eval_script_version: str = "v1",
        eval_id: str | None = None,
    ) -> str:
        self._require_active()
        if not dataset_id or not slice_id or not metric:
            raise ValueError("dataset_id、slice_id 和 metric 不能为空")
        if not math.isfinite(float(value)) or int(sample_count) < 0 or int(slice_version) < 1:
            raise ValueError("评测数值、样本数或切片版本无效")
        ts = _now_ms()
        eid = eval_id if eval_id is not None else _short_id(
            "eval", f"{self.run_id}:{slice_id}:{slice_version}:{metric}:{len(self.evals)}:{ts}"
        )
        if not isinstance(eid, str) or not eid.strip() or any(e["eval_id"] == eid for e in self.evals):
            raise ValueError(f"无效或重复的 eval_id：{eid}")
        self.evals.append(
            {
                "eval_id": eid,
                "dataset_id": dataset_id,
                "dataset_version": dataset_version,
                "slice_id": slice_id,
                "slice_version": int(slice_version),
                "metric": metric,
                "protocol": protocol,
                "value": float(value),
                "sample_count": int(sample_count),
                "eval_script_version": eval_script_version,
                "created_at": ts,
            }
        )
        self.metrics[metric] = float(value)
        self._flush()
        return eid

    def finish(self, artifacts: list[str | Path] | None = None) -> Path:
        if self.finished and not artifacts:
            return self.run_dir / "rc_run.json"
        self._require_active()
        for item in artifacts or []:
            p = Path(item).expanduser()
            h = _hash_file(p) if p.is_file() else "missing"
            self.artifacts.append({"path": str(item), "hash": h})
        self.finished = True
        return self._flush()

    def _flush(self, *, create: bool = False) -> Path:
        payload = {
            "run_id": self.run_id,
            "project": self.project,
            "version_id": self.version_id,
            "baseline_id": self.baseline_id,
            "commit": self.commit,
            "dirty": self.dirty,
            "diff_hash": self.diff_hash,
            "source_files": self.source_files,
            "seed": self.seed,
            "params": self.params,
            "metrics": self.metrics,
            "curves_ref": str(self.curves_path) if self._has_curves else None,
            "artifacts": self.artifacts,
            "evals": self.evals,
            "parent_run_id": self.parent_run_id,
            "rerun_scope": self.rerun_scope,
            "finished": self.finished,
            "started_at": self.started_at,
            "env": self._env,
        }
        target = self.run_dir / "rc_run.json"
        content = json.dumps(payload, ensure_ascii=False, indent=2, allow_nan=False) + "\n"
        with tempfile.NamedTemporaryFile(dir=self.run_dir, prefix=".rc_run.", suffix=".tmp", delete=False) as f:
            tmp = Path(f.name)
        try:
            tmp.write_text(content, encoding="utf-8")
            if create:
                try:
                    os.link(tmp, target)
                except OSError as exc:
                    if exc.errno in (errno.EEXIST,) or getattr(exc, "winerror", None) == 183:
                        raise FileExistsError(f"运行记录已存在：{target}") from exc
                    if exc.errno in (errno.EXDEV, errno.EPERM, errno.ENOTSUP, errno.EACCES) or getattr(exc, "winerror", None) in (1, 5, 50):
                        fd = os.open(target, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
                        try:
                            os.write(fd, content.encode("utf-8"))
                        finally:
                            os.close(fd)
                    else:
                        raise
            else:
                os.replace(tmp, target)
        finally:
            tmp.unlink(missing_ok=True)
        return target


def start(
    project: str | None = None,
    params: dict[str, Any] | None = None,
    *,
    run_dir: str | Path | None = None,
    seed: int = 0,
    version_id: str | None = None,
    baseline_id: str | None = None,
    repo_dir: str | Path | None = None,
    parent_run_id: str | None = None,
    rerun_scope: str | None = None,
) -> RunRecorder:
    if run_dir is None:
        base = Path(project).expanduser() / "runs" if project else Path.cwd() / "rc_runs"
        run_dir = base / f"run_{uuid.uuid4().hex}"
    return RunRecorder(
        Path(run_dir),
        project=project,
        params=params,
        seed=seed,
        version_id=version_id,
        baseline_id=baseline_id,
        repo_dir=repo_dir,
        parent_run_id=parent_run_id,
        rerun_scope=rerun_scope,
    )
