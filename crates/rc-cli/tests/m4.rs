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

#[test]
fn home45_method_maps_have_real_parents_and_distinct_names_without_breaking_legacy_maps() {
    let temp = std::env::temp_dir().join(rc_core::new_id(rc_core::Kind::Project));
    std::fs::create_dir(&temp).unwrap();
    let sandbox = Demo(temp);
    let root = sandbox.0.join("图归属");
    let project = root.as_path();
    let (store, _) = rc_core::Store::init_project(project, "图归属").unwrap();
    let rejected = |cmd: &str, args: &[&str]| {
        assert!(!invoke(project, cmd, args).status.success(), "{cmd} {args:?}");
    };
    let add = |args: &[&str]| -> Value {
        serde_json::from_slice(&ok(project, "add-method-map", args)).unwrap()
    };

    rejected("add-method-map", &["候选重排流程"]);
    rejected("add-method-map", &["候选重排流程", "--version", "mv_missing"]);
    rejected("put", &["method_map", r#"{"title":"候选重排流程","solution_ids":["sol_missing"]}"#]);

    // A design can be recorded against a solution before there is any model.
    let sol = put(project, "solution", json!({"title":"交叉重排"}));
    for name in [" ", "123", "新检索流程图", "新架构与流程图"] {
        rejected("add-method-map", &[name, "--solution", &sol]);
    }
    let added = add(&["候选重排流程", "--solution", &sol]);
    let mm = added["method_map_id"].as_str().unwrap();
    let mut map = get(project, mm)["entity"].clone();
    assert_eq!(map["solution_ids"], json!([sol]));
    rejected("add-method-map", &[" 候选 重排流程 ", "--solution", &sol]);
    rejected("delete", &["solution", &sol]);
    map["solution_ids"] = json!([]);
    rejected("put", &["method_map", &map.to_string()]);
    assert_eq!(get(project, mm)["entity"]["solution_ids"], json!([sol]));

    let baseline: Value = serde_json::from_slice(&ok(project, "add-baseline", &["编码器"])).unwrap();
    let version = baseline["version_id"].as_str().unwrap();
    let primary = baseline["method_map_id"].as_str().unwrap();
    let _ = add(&["编码器输入归一化", "--version", version]);
    let mut v = get(project, version)["entity"].clone();
    assert_eq!(v["method_map_id"], primary);
    let mut main = get(project, primary)["entity"].clone();
    main["version_id"] = Value::Null;
    main["baseline_id"] = Value::Null;
    put(project, "method_map", main); // the version still points to this map
    v["method_map_id"] = Value::Null;
    rejected("put", &["version", &v.to_string()]);

    // Simulate an existing draft created before the ownership requirement.
    let draft: rc_core::MethodMap = serde_json::from_value(json!({
        "id":"mm_legacy", "title":"新检索流程图", "created_at":1
    })).unwrap();
    store.save(&draft).unwrap();
    ok(project, "validate", &[]);
    let mut legacy = get(project, "mm_legacy")["entity"].clone();
    legacy["baseline_id"] = baseline["baseline_id"].clone();
    put(project, "method_map", legacy.clone());
    legacy["title"] = json!("候选 重排流程");
    rejected("put", &["method_map", &legacy.to_string()]);
    legacy["title"] = json!("编码器遮罩策略");
    assert_eq!(put(project, "method_map", legacy), "mm_legacy");
}

#[test]
fn mapping45_component_lists_only_explicit_method_nodes_across_versions() {
    let temp = std::env::temp_dir().join(rc_core::new_id(rc_core::Kind::Project));
    std::fs::create_dir(&temp).unwrap();
    let space = Demo(temp);
    ok(&space.0, "demo", &[]);
    let root = space.0.join("projects/long-context-demo");
    let before = get(&root, "lin_a_ret");
    let original = before["method_mappings"].as_array().unwrap();
    assert_eq!(original.len(), 1);
    assert_eq!(original[0]["node_title"], "检索候选片段");
    assert_eq!(original[0]["version_id"], "mv_a0");
    assert_eq!(original[0]["component_title"], "稠密检索器");
    // The two versions share a snapshot. The second link must not appear until saved.
    ok(&root, "map-node", &["mm_retrieval_flow", "mn_ret_ann", "bl_dense", "mv_a1", "lin_a_ret"]);
    let reverse = get(&root, "lin_a_ret");
    let rows = reverse["method_mappings"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let flow = get(&root, "mm_retrieval_flow");
    let links = flow["entity"]["mappings"].as_array().unwrap();
    for row in rows {
        assert_eq!(row["method_map_id"], flow["entity"]["id"]);
        assert_eq!(row["method_map_title"], flow["entity"]["title"]);
        assert!(links.iter().any(|m| m["id"] == row["mapping_id"]
            && m["target"]["lineage_id"] == "lin_a_ret"
            && m["version_id"] == row["version_id"] && m["node_id"] == row["node_id"]));
    }
    assert!(rows.iter().any(|m| m["version_id"] == "mv_a1" && m["node_title"] == "向量相似度打分"));
}

#[test]
fn history45_reopening_keeps_recorded_run_versions_immutable_except_display_metadata() {
    let temp = std::env::temp_dir().join(rc_core::new_id(rc_core::Kind::Project));
    std::fs::create_dir(&temp).unwrap();
    let space = Demo(temp);
    ok(&space.0, "demo", &[]);
    let root = space.0.join("projects/long-context-demo");
    let project = root.as_path();

    let run = get(project, "run_a1")["entity"].clone();
    let id = run["version_id"].as_str().unwrap();
    let original = get(project, id)["entity"].clone();
    for (field, value) in [
        ("commit", json!("b000009")),
        ("snapshot_id", json!("snap_a2")),
        ("parent_id", Value::Null),
        ("baseline_id", json!("bl_hybrid")),
        ("params", json!({"top_k": 999})),
        ("fingerprint", json!("rewritten")),
        ("diff_hash", json!("different")),
        ("dirty", json!(true)),
        ("created_at", json!(1)),
    ] {
        let mut changed = original.clone();
        changed[field] = value;
        let out = invoke(project, "put", &["version", &changed.to_string()]);
        assert!(!out.status.success(), "unexpected change to {field}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("derive-version"));
    }
    assert!(!invoke(project, "delete", &["version", id]).status.success());
    assert_eq!(get(project, id)["entity"], original);

    let map = put(
        project,
        "method_map",
        json!({"title":"检索预算对照流程", "version_id":id}),
    );
    let mut edited = original.clone();
    edited["label"] = json!("检索预算对照版");
    edited["note"] = json!("与基线对照时只提高候选数量");
    edited["method_map_id"] = json!(map);
    put(project, "version", edited.clone());
    let child: Value = serde_json::from_slice(&ok(
        project,
        "derive-version",
        &[id, "重排改动", "--commit", "b000009"],
    ))
    .unwrap();
    let next = get(project, child["version_id"].as_str().unwrap());
    assert_eq!(next["entity"]["parent_id"], id);
    assert_eq!(next["entity"]["commit"], "b000009");
    assert_eq!(get(project, id)["entity"], edited);
    assert_eq!(get(project, "run_a1")["entity"], run);
}

#[test]
fn typed_experiment_errors_and_minor_versions_round_trip() {
    let temp = std::env::temp_dir().join(rc_core::new_id(rc_core::Kind::Project));
    std::fs::create_dir(&temp).unwrap();
    let space = Demo(temp);
    ok(&space.0, "demo", &[]);
    let project = space.0.join("projects/long-context-demo");
    let p = project.as_path();
    let id = put(p, "anomaly", json!({
        "description":"分类损失异常",
        "issue":{"experiment_id":"exp_verify","kind":"loss","step":"epoch 8","actual":"NaN"}
    }));
    let saved = get(p, &id);
    assert_eq!(saved["experiment_ids"], json!(["exp_verify"]));
    assert_eq!(saved["entity"]["issue"]["actual"], "NaN");
    assert_eq!(get(p, "exp_verify")["error_card"]["count"], 2);
    assert_eq!(get(p, "exp_distinguish")["error_card"]["count"], 1);
    for (kind, value, run) in [("text","日志","run_a1"),("number","-","")] {
        let wrong = json!({"run_id":run,"description":"异常",
            "issue":{"experiment_id":"exp_verify","kind":kind,"actual":value}});
        assert!(!invoke(p, "put", &["anomaly",&wrong.to_string()]).status.success());
    }
    assert_eq!(get(p, "exp_verify")["error_card"]["count"], 2);
    for (kind, prefix) in [("tuning","v1.1"),("framework","v4"),("tuning","v1.2")] {
        let out:Value=serde_json::from_slice(&ok(p, "derive-version",
            &["mv_a1","试验改动","--change-type",kind,"--param","lr=0.0001"])).unwrap();
        let result = get(p, out["version_id"].as_str().unwrap());
        assert_eq!(result["entity"]["parent_id"],"mv_a1");
        assert_eq!(result["entity"]["label"],format!("{prefix} · 试验改动"));
        assert_eq!(result["entity"]["params"]["lr"],0.0001);
    }
    ok(p,"validate",&[]);
}

#[test]
fn demo_archived_cards_and_code_trace_survive_reopening() {
    let temp = std::env::temp_dir().join(rc_core::new_id(rc_core::Kind::Project));
    std::fs::create_dir(&temp).unwrap();
    let space = Demo(temp);
    ok(&space.0, "demo", &[]);
    let project = space.0.join("projects/long-context-demo");
    let ai = |args: &[&str]| -> Value {
        serde_json::from_slice(&ok(&project, "ai", args)).unwrap()
    };
    let example = ai(&["example"]);
    let path = space.0.join("plan.json");
    let plan = format!("@{}", path.display());
    std::fs::write(&path, example.to_string()).unwrap();
    assert_eq!(ai(&["preview", &plan])["saved"], false);
    assert_eq!(ai(&["list"])["revision"], example["revision"]);
    ai(&["apply", &plan]);
    let index = ai(&["list"]);
    let cards = index["cards"].as_array().unwrap();
    let find = |kind: &str| {
        cards.iter().find(|c| c["type"] == kind).unwrap()["id"].as_str().unwrap()
    };
    let review = find("自定 · 证据复核");
    assert_eq!(index["categories"]["自定 · 证据复核"], 1);
    assert!(index["mixed"].get(review).is_none());
    assert_eq!(ai(&["get", review])["sources"], json!(["cmp_budget","obs_budget"]));
    assert!(ai(&["get","obs_budget"])["related"].get(review).is_some());
    let errors = ai(&["get", find("失败样例汇总")]);
    for id in ["exp_distinguish","exp_verify"] {
        assert!(errors["related"].get(id).is_some());
    }
    let exp = ai(&["get","exp_distinguish"]);
    assert!(exp["report"].as_array().unwrap().iter().any(|r|r.get("metrics").is_some()));
    assert!(exp["traceability"].as_array().unwrap().len() >= 6);
    let article=exp["report"].as_array().unwrap();
    assert!(article.iter().any(|r|r["table"][0][0]=="版本、轮次与切片"));
    assert!(!article.iter().any(|r|r.get("details").is_some()));
    assert!(ai(&["get","cmp_budget"])["body"].as_str().unwrap().contains("来源实验"));
    let update = json!({"revision":index["revision"],"steps":[
        {"op":"place","scene":"lab","id":review},
        {"op":"record","id":"exp_distinguish","original":exp["doc"],"doc":{
            "properties":[["GitHub 编号","example/model#42"],["改动说明","修改预算"]],
            "blocks":[{"paragraph":"只比较固定切片。"}]
        }}
    ]});
    std::fs::write(&path, update.to_string()).unwrap();
    ai(&["apply", &plan]);
    let updated = ai(&["list"]);
    assert!(updated["lab"].get(review).is_some());
    assert_eq!(updated["cards"].as_array().unwrap().len(), cards.len());
    assert!(ai(&["get","exp_distinguish"])["traceability"].to_string().contains("example/model#42"));
    assert!(!invoke(&project, "ai", &["apply", &plan]).status.success());
}
