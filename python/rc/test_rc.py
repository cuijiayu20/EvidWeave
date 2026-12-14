import json
import tempfile
import unittest
from pathlib import Path

import rc


class TestRecorder(unittest.TestCase):
    def test_recording_does_not_overwrite_or_reuse_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            run = rc.start(project=str(root))
            self.assertEqual(run.run_dir.parent, (root / "runs").resolve())
            args = dict(dataset_id="ds_a", slice_id="sl_a", metric="acc", value=0.75, eval_id="eval_fixed")
            run.log_eval(**args)
            with self.assertRaises(ValueError):
                run.log_eval(**{**args, "value": 0.5})
            before = (run.run_dir / "rc_run.json").read_bytes()
            with self.assertRaises(FileExistsError):
                rc.start(run_dir=run.run_dir)
            self.assertEqual((run.run_dir / "rc_run.json").read_bytes(), before)
            run.finish()
            with self.assertRaises(ValueError):
                run.log(score=0.0)

    def test_start_log_eval_finish(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ckpt = root / "best.pt"
            ckpt.write_bytes(b"fake-weights-bytes")
            run = rc.start(
                project=str(root / "proj"),
                params={"top_k": 5, "lr": 1e-4},
                run_dir=root / "run_01",
                seed=42,
                version_id="mv_a0",
                baseline_id="bl_dense",
            )
            run.log(step=1, loss=0.42, recall_32k=0.71)
            eid = run.log_eval(
                dataset_id="ds_longqa",
                dataset_version="1.0",
                slice_id="sl_cross_boundary",
                slice_version=1,
                metric="recall@5",
                value=0.88,
                sample_count=200,
                protocol="exact_span_match",
            )
            out = run.finish(artifacts=[ckpt])
            data = json.loads(out.read_text(encoding="utf-8"))
            self.assertTrue(data["run_id"].startswith("run_"))
            self.assertTrue(eid.startswith("eval_"))
            self.assertTrue(data["finished"])
            self.assertEqual(data["seed"], 42)
            self.assertEqual(data["evals"][0]["eval_id"], eid)
            self.assertEqual(len(data["artifacts"]), 1)
            self.assertNotEqual(data["artifacts"][0]["hash"], "missing")

    def test_new_source_is_part_of_version_and_run_outputs_are_not(self) -> None:
        import subprocess
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            for args in (["init"], ["-c", "user.name=Demo", "-c", "user.email=demo@example.org",
                                    "commit", "--allow-empty", "-m", "baseline"]):
                subprocess.run(["git", *args], cwd=repo, capture_output=True, check=True)
            code = repo / "模块" / "new layer.py"
            code.parent.mkdir()
            (repo / ".env").write_text("not part of code")
            (repo / ".gitignore").write_text("ignored.py\n")
            (repo / "ignored.py").write_text("ignore")
            def record(n):
                code.write_text(f"scale = {n}\n", encoding="utf-8")
                run = rc.start(project=str(repo), repo_dir=code.parent)
                data = json.loads(run.finish().read_text(encoding="utf-8"))
                self.assertEqual(data["source_files"], ["模块/new layer.py"])
                self.assertIn(f"+scale = {n}", (run.run_dir / "uncommitted.diff").read_text(encoding="utf-8"))
                return run.diff_hash
            first = record(2)
            self.assertEqual(first, record(2))
            self.assertNotEqual(first, record(3))

    def test_utf8_git_diff_and_chinese_paths_on_windows(self) -> None:
        import subprocess

        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "中文 仓库"
            repo.mkdir()
            git = lambda *args: subprocess.run(
                ["git", *args],
                cwd=str(repo),
                capture_output=True,
                text=True,
                encoding="utf-8",
                check=True,
            )
            git("init")
            git("config", "user.email", "test@example.com")
            git("config", "user.name", "Tester")
            tracked = repo / "说明.txt"
            tracked.write_text("初始内容\n", encoding="utf-8")
            git("add", "说明.txt")
            git("commit", "-m", "init")
            tracked.write_text("修改后的中文差异内容 🚀\n", encoding="utf-8")

            run = rc.start(
                project=str(repo / "项目 目录"),
                repo_dir=repo,
                params={"note": "中文参数"},
            )
            self.assertTrue(run.dirty)
            self.assertIsNotNone(run.diff_hash)
            diff_file = run.run_dir / "uncommitted.diff"
            self.assertTrue(diff_file.is_file())
            self.assertIn("修改后的中文差异内容", diff_file.read_text(encoding="utf-8"))
            run.finish()


if __name__ == "__main__":
    unittest.main()
