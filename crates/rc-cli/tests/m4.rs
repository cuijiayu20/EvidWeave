//! Every operation runs in a new process so references must survive reopening.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Demo(PathBuf);

impl Drop for Demo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn invoke(root: &Path, command: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rc-cli"))
        .arg(command)
        .arg(root)
        .args(args)
        .arg("--json")
        .output()
        .unwrap()
}

fn ok(root: &Path, command: &str, args: &[&str]) -> Vec<u8> {
    let out = invoke(root, command, args);
    assert!(
        out.status.success(),
        "{command} {args:?}: {} {}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    out.stdout
}

fn get(project: &Path, id: &str) -> Value {
    serde_json::from_slice(&ok(project, "get", &[id])).unwrap()
}

fn put(project: &Path, kind: &str, entity: Value) -> String {
    let data = ok(project, "put", &[kind, &entity.to_string()]);
    let saved: Value = serde_json::from_slice(&data).unwrap();
    saved["id"].as_str().unwrap().to_owned()
}

#[test]
fn observations_comparisons_and_source_evaluations_survive_reopening() {
    let temp = std::env::temp_dir().join(rc_core::new_id(rc_core::Kind::Project));
    std::fs::create_dir(&temp).unwrap();
    let space = Demo(temp);
    ok(&space.0, "demo", &[]);
    let root = space.0.join("projects/long-context-demo");
    let project = root.as_path();

    let paper = put(
        project,
        "observation",
        json!({"text":"论文指出跨段问题召回偏低", "source":"论文 A 第 6 页表 2"}),
    );
    let original = get(project, &paper);
    assert_eq!(original["entity"]["source"], "论文 A 第 6 页表 2");
    assert_eq!(original["entity"]["evidence"], json!([]));

    // Swap reference and treatment relative to the demo without cloning a run.
    let cmp = put(
        project,
        "comparison",
        json!({
            "title":"减少检索预算的影响",
            "left":["eval_a1_v1"], "right":["eval_a0_v1"],
            "unit":"fraction", "coverage":"相同的 200 道跨段问题", "paired":true
        }),
    );
    let obs = put(
        project,
        "observation",
        json!({
            "text":"减少预算后召回率降低 3 个百分点",
            "evidence":[cmp], "prediction_ids":["pred_budget_0"],
            "experiment_ids":["exp_distinguish"],
            "findings":[{"phenomenon_id":"phen_own", "relation":"retest"}]
        }),
    );
    let eval = get(project, "eval_a0_v1");
    assert_eq!(eval["kind"], "evaluation");
    assert_eq!(eval["run_id"], "run_a0");
    assert_eq!(eval["version_id"], "mv_a0");
    assert!(eval["references"].as_array().unwrap().contains(&json!(cmp)));
    assert!(!invoke(
        project,
        "link",
        &["h_cause_budget", "explains", "phen_unknown"]
    )
    .status
    .success());
    let comparison = get(project, &cmp);
    let analysis = &comparison["analysis"];
    assert!((analysis["delta"].as_f64().unwrap() + 3.0).abs() < 1e-9);
    assert_eq!(analysis["run_ids"].as_array().unwrap().len(), 2);
    assert_eq!(comparison["references"], json!([obs]));
    for id in ["pred_budget_0", "exp_distinguish", "phen_own"] {
        assert!(get(project, id)["references"]
            .as_array()
            .unwrap()
            .contains(&json!(obs)));
    }
    assert!(!invoke(project, "delete", &["comparison", &cmp])
        .status
        .success());
    assert!(!invoke(project, "delete", &["run", "run_a0"])
        .status
        .success());

    let mut run = get(project, "run_a0")["entity"].clone();
    let mut extra = run["evals"][0].clone();
    extra["eval_id"] = json!("eval_a0_repeat");
    extra["value"] = json!(0.99);
    run["evals"].as_array_mut().unwrap().push(extra);
    put(project, "run", run.clone());
    let mut rewritten = run.clone();
    rewritten["evals"][0]["value"] = json!(1.0);
    assert!(!invoke(project, "put", &["run", &rewritten.to_string()])
        .status
        .success());
    assert_eq!(get(project, "run_a0")["entity"], run);
    assert_eq!(get(project, &cmp)["analysis"], *analysis);
    assert_eq!(get(project, &paper), original);
    let mut expanded = original["entity"].clone();
    expanded["evidence"] = json!([cmp]);
    put(project, "observation", expanded.clone());
    assert_eq!(get(project, &paper)["entity"], expanded);
    let new_verdict: Value = serde_json::from_slice(&ok(
        project,
        "add-verdict",
        &[
            "exp_distinguish",
            "h_cause_boundary",
            "indistinct",
            "eval_a0_v1",
            "--note",
            "验收测试",
        ],
    ))
    .unwrap();
    let v = get(project, new_verdict["verdict_id"].as_str().unwrap());
    assert_eq!(
        v["entity"]["domain_pins"][0]["card_id"],
        "card_dom_assump_1"
    );
    ok(&space.0, "validate", &[]);
}

#[test]
fn module_paths_are_portable_across_checkouts_and_checked_before_writes() {
    let temp = std::env::temp_dir().join(rc_core::new_id(rc_core::Kind::Project));
    std::fs::create_dir(&temp).unwrap();
    let sandbox = Demo(temp);
    let project = sandbox.0.join("研究项目");
    rc_core::Store::init_project(&project, "研究项目").unwrap();
    let root = sandbox.0.join("源码 仓库");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("src/model.py"),
        "class Encoder:\n    def forward(self): pass\n",
    )
    .unwrap();
    let abs = format!("{}/src/model.py:2:Encoder.forward", root.display());
    let invoke_json = |cmd: &str, args: &[&str]| -> Value {
        let mut args = args.to_vec();
        args.extend(["--source-root", root.to_str().unwrap()]);
        serde_json::from_slice(&ok(&project, cmd, &args)).unwrap()
    };
    let b = invoke_json(
        "add-baseline",
        &["编码器", "--code", &abs, "--commit", "abc"],
    );
    let bl = b["baseline_id"].as_str().unwrap();
    let mv = b["version_id"].as_str().unwrap();
    let mm = b["method_map_id"].as_str().unwrap();
    let lin = b["lineage_id"].as_str().unwrap();
    for id in [mv, lin, mm, b["snapshot_id"].as_str().unwrap()] {
        let got = invoke_json("get", &[id]);
        let loc = &got["source_locations"][0];
        assert_eq!(loc["relative_path"], "src/model.py");
        assert_eq!(loc["symbol"], "Encoder.forward");
        assert_eq!(loc["line"], 2);
        assert_eq!(loc["commit"], "abc");
        assert_eq!(got["source_root"], json!(root.canonicalize().unwrap()));
        assert!(!got["entity"].to_string().contains("源码 仓库"));
    }
    let v = invoke_json(
        "derive-version",
        &[
            mv,
            "v2",
            "--add-comp",
            "激活",
            "--code",
            "src/activation.rs:8:nn::relu",
        ],
    );
    let vv = invoke_json("get", &[v["version_id"].as_str().unwrap()]);
    assert_eq!(vv["source_locations"][1]["symbol"], "nn::relu");
    let node = invoke_json("add-method-node", &[mm, "编码", "--code", &abs]);
    let mn = node["node_id"].as_str().unwrap();
    for target in [
        format!("code:{abs}"),
        format!("script:{}/scripts/evaluate.py", root.display()),
        lin.to_owned(),
    ] {
        invoke_json("map-node", &[mm, mn, bl, mv, &target]);
    }
    let data = invoke_json("get", &[mm]);
    assert_eq!(data["source_locations"].as_array().unwrap().len(), 5);
    assert_eq!(
        data["entity"]["mappings"][1]["target"]["path"],
        "scripts/evaluate.py"
    );
    assert_eq!(
        get(&project, mm)["source_root"],
        json!(project.canonicalize().unwrap())
    );
    let mut changed = data["entity"].clone();
    changed["nodes"][0]["code_ref"]["file"] = json!("../other.py");
    assert!(
        !invoke(&project, "put", &["method_map", &changed.to_string()])
            .status
            .success()
    );
    for spec in [
        "../else.py:10:f",
        "/outside/model.py:2:f",
        "src/test.py:0:f",
        "src/test.py:-5:f",
    ] {
        assert!(
            !invoke(&project, "add-method-node", &[mm, "无效", "--code", spec])
                .status
                .success()
        );
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&root, project.join("other")).unwrap();
        assert!(!invoke(
            &project,
            "map-node",
            &[mm, mn, bl, mv, "script:other/src/eval.py"]
        )
        .status
        .success());
    }
    assert_eq!(data, invoke_json("get", &[mm]));
    ok(&project, "validate", &[]);
}
