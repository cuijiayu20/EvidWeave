//! AI 友好全量直读写与查询子命令（设计响应：任何外部 AI/脚本均可直接用 rc-cli 操控所有实体与关系）。

use rc_core::derive::{version_diff, version_research_chain};
use rc_core::fingerprint::fingerprint;
use rc_core::map_rules::{check_map_title, has_parent};
use rc_core::{
    format_timestamp_ms, new_id, now_ms, Anomaly, Author, Baseline, BaselineComponent, Card, Claim,
    CodeRef, ComputeGraph, Criterion, Dataset, Db, Decision, Edge, ErrorPattern, Experiment,
    ExperimentKind, ExperimentPurpose, Gap, Hypothesis, Id, ImplMapping, ImplRole, ImplTarget,
    InboxItem, Kind, Layer, LineageMeta, Link, Material, MethodEdge, MethodMap, MethodMapKind,
    MethodNode, MethodNodeKind, Model, ModelVersion, Paper, Phenomenon, Pos, ProvenanceOrigin,
    Question, Role, Run, RunRole, Slice, Solution, Store, StructureSnapshot, Trace, Verdict,
    VerdictKind,
};
use rc_core::{Comparison, Observation, Prediction, Revision, RunContext};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const AI_GUIDE: &str = r#"# 研脉 EvidWeave CLI (`rc-cli`) — 项目操作指南

查询和实体操作支持 --json。校验、演示、导入、审阅和导出命令输出文本。更多用法见 rc-cli --help。
可使用 $evidweave-cli 让助手了解项目结构、构建方法和证据引用规则。

## 1. 查询与探索
  rc-cli inspect <项目或空间目录> [--json]
  rc-cli list <项目或空间目录> <kind> [--json]
      kind: card|baseline|version|snapshot|lineage|method_map|phenomenon|hypothesis|
            question|solution|experiment|run|verdict|claim|decision|criterion|slice|
            dataset|paper|anomaly|trace|material|link|observation|prediction|comparison|revision|run_context
  rc-cli get <项目或空间目录> <entity_id 或 eval_id> [--space 空间目录] [--json]
  rc-cli search <项目或空间目录> <关键词> [--json]

## 2. 实体读写与关联
  rc-cli put <项目或空间目录> <kind> '<json>'|@file.json [--json]
  rc-cli delete <项目或空间目录> <kind> <entity_id> [--json]
  rc-cli link <项目或空间目录> <from_id> <role> <to_id> [--run-role control|treatment|reference] [--impl-role full|ablation] [--author human|ai] [--json]
  rc-cli unlink <项目或空间目录> <from_id> <role> <to_id> [--json]

## 3. 常用快捷建模命令（自动填时间/指纹/关联）
  rc-cli add-baseline <项目> <名称> [--summary 简述] [--paper-only] [--commit C] [--code file:line:symbol] [--json]
  rc-cli derive-version <项目> <父版本ID> <新版本名> [--change-type tuning|framework] [--note 改动说明] [--change 改动条目]
         [--commit C] [--param k=v] [--add-comp 组件名] [--parent-lin 父lin_] [--code file:line:sym]
         [--method-map mm_id] [--json]
  rc-cli add-method-map <项目> <标题> (--version mv_id | --baseline bl_id | --solution sol_id) [--kind architecture|flowchart|hybrid] [--json]
      至少指定一个已存在的归属。尚无模型时可先创建方案，用 --solution 关联。已有版本主图会保留。
      图名要说明对象与用途，例如「检索器候选重排流程」。不能只写数字或使用占位名，项目内去除空白后不得重名。
      用 put method_map 补齐旧图归属时请保留原 ID 和节点，可填写 version_id、baseline_id 或 solution_ids。
  rc-cli add-method-node <项目> <mm_id> <标题> [--parent 父节点ID] [--kind module|step|decision|start|end]
         [--summary 简述] [--code file:line:sym] [--x 40] [--y 80] [--json]
  rc-cli add-method-edge <项目> <mm_id> <from_node> <to_node> [--label 标签] [--condition 条件] [--loop] [--exit 退出条件] [--json]
  rc-cli map-node <项目> <mm_id> <mn_id> <bl_id> <mv_id> <lin_id|code:file:line:sym|script:path> [--note 说明] [--json]
  rc-cli add-experiment <项目> <标题> [--purpose 目的] [--kind distinguish|compare|ablation|robustness|measure|diagnose]
         [--tests h_id] [--plans mv_id] [--json]
  rc-cli add-verdict <项目> <exp_id> <h_id> <supports|weakens|indistinct> <ev1,ev2> [--note 理由] [--conditions 条件] [--space 空间目录] [--json]
  rc-cli add-claim <项目> <结论陈述> <vd1,vd2> [--scope 适用范围] [--answers q_id] [--json]

源码定位
  add-baseline、derive-version、add-method-node、map-node、put、get、inspect 支持 --source-root <源码根目录>。
  默认相对研究项目目录。外部代码仓库需在相关命令中指定同一根目录，同时在应用设置中选择它。
  --code 'src/model.py:42:Encoder.forward' 表示相对路径、从 1 起的行号和符号。派生时与 --add-comp 一起使用。
  map-node 的目标可用 'code:src/model.py:42:Encoder.forward' 或 'script:scripts/eval.py'。
  get 方法图、版本或快照后，查看 source_root 和 source_locations。仅保存相对路径，不把本机根目录写入项目。

## 4. 研究关联与分析
  rc-cli put <项目> anomaly '{"description":"训练发散","issue":{"experiment_id":"exp_1","kind":"loss","step":"epoch 8","actual":"NaN"}}'
      issue.kind 支持 text、data、number、loss、other。version_id 可选。图像请用桌面端导入。
  rc-cli put <项目> prediction '{"hypothesis_id":"h_1","expected":"提高召回","conditions":"同一批样本","target":"召回率"}'
  rc-cli put <项目> observation '{"text":"雨天远处漏检","source":"论文第 6 页","findings":[{"phenomenon_id":"phen_1","relation":"discovery"}]}'
  rc-cli put <项目> comparison '{"title":"调整锚点","left":["eval_0"],"right":["eval_1"],"coverage":"同一批目标","unit":"fraction","paired":true}'
  rc-cli put <项目> run_context '{"run_id":"run_1","training":"训练集 r1","inference":"测试集 r1","weights":"w1","environment":"实验机 A"}'
  以上为格式示例，ID 换成项目内相应对象。评测使用 eval_id，left 为参照，right 为比较对象。
  comparison 可用 experiment_id 指定实际使用两组全部运行的实验。未指定时按两组运行共同所属的实验查找。
  get 返回 references，比较另含 analysis 和 experiment_ids，实验另含 comparison_ids。inspect 的 comparison_counts 按评测与运行分别去重。
  observation 可追加 experiment_ids、prediction_ids、evidence 数组，count / total / unit 记录发生比例。
  prediction_matches 可按已关联的预测 ID 分别记录 consistent、contrary 或 inconclusive，未判断就留空。
  关联用途 discovery、unexpected、support、counterexample、boundary、retest 在 findings 内逐项标明。
  用 link 建立 addresses（实验回应问题）、retests（计划复测现象）、competes_with（竞争解释）、coexists_with（可能共同作用）、motivated_by（版本改动动机）。
  项目内可用 link <项目> exp_1 investigates lin_1 标记实验研究的组件，不代表该实验已有实测。
  研究者可用 link <项目> lin_1 related_component lin_2 标注双向关联。只需保存一次，可从任一端解除。
  get 组件返回 related_component_ids 和 investigating_experiment_ids，get 实验返回 investigated_component_ids。
  get 的 related_ids 为直接邻居，references 为字段反查。外部项目用 --space 指定已登记的空间。
  只用 prediction 保存新预测。原有 predicts 及假设里的预测原文保留只读。retests 表示计划，实际复测来自观察。
  项目内使用 based_on、anticipates、triggered_by、replicates、extends、observed_at 记录已确认的联系。
  on_slice 可用 --slice-version N 绑定历史规则。决策 about 可带 --action continue|pause|abandon|resume 和 --reason 理由。
  空间中的论文可用 cites、compares_with、improves_on、introduces、inspires。跨项目端点用项目编号限定。
  AI 建立有依据的联系使用 --author ai，不能替研究者确认解释或取舍。修订历史用 list / get revision 回看。
  add-verdict 引用比较时自动保留两侧评测，直接写入判定需显式包含两侧。引用观察需检查所属实验和证据循环。
  run_context.conditions 支持 datasets、repeats、reports。只有同一编号体系下的两份样本清单才能核对标识交集。
"#;

pub fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

pub fn opt_val(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

pub fn opt_vals(args: &[String], flag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i] == flag {
            out.push(args[i + 1].clone());
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

pub fn parse_kind(s: &str) -> Result<Kind, String> {
    match s.to_lowercase().as_str() {
        "model" => Ok(Kind::Model),
        "card" => Ok(Kind::Card),
        "edge" => Ok(Kind::Edge),
        "compute_graph" | "graph" => Ok(Kind::ComputeGraph),
        "gap" => Ok(Kind::Gap),
        "version" | "model_version" | "mv" => Ok(Kind::Version),
        "run" => Ok(Kind::Run),
        "experiment" | "exp" => Ok(Kind::Experiment),
        "verdict" | "vd" => Ok(Kind::Verdict),
        "claim" | "clm" => Ok(Kind::Claim),
        "question" | "q" => Ok(Kind::Question),
        "hypothesis" | "hyp" | "h" => Ok(Kind::Hypothesis),
        "anomaly" | "an" => Ok(Kind::Anomaly),
        "error_pattern" | "pattern" => Ok(Kind::ErrorPattern),
        "decision" | "dec" => Ok(Kind::Decision),
        "inbox" => Ok(Kind::Inbox),
        "material" | "mat" => Ok(Kind::Material),
        "method_map" | "mm" => Ok(Kind::MethodMap),
        "baseline" | "bl" => Ok(Kind::Baseline),
        "snapshot" | "snap" => Ok(Kind::Snapshot),
        "lineage" | "lin" => Ok(Kind::Lineage),
        "trace" | "tr" => Ok(Kind::Trace),
        "paper" => Ok(Kind::Paper),
        "domain_rev" | "drev" => Ok(Kind::DomainRev),
        "phenomenon" | "phen" => Ok(Kind::Phenomenon),
        "solution" | "sol" => Ok(Kind::Solution),
        "criterion" | "crit" => Ok(Kind::Criterion),
        "dataset" | "ds" => Ok(Kind::Dataset),
        "slice" | "sl" => Ok(Kind::Slice),
        "comparison" | "cmp" => Ok(Kind::Comparison),
        "observation" | "obs" => Ok(Kind::Observation),
        "prediction" | "pred" => Ok(Kind::Prediction),
        "revision" | "rev" => Ok(Kind::Revision),
        "run_context" | "ctx" => Ok(Kind::RunContext),
        _ => Err(format!("未知实体类型：{s}")),
    }
}

pub fn parse_role(s: &str) -> Result<Role, String> {
    let quoted = format!("\"{}\"", s.trim().to_lowercase());
    serde_json::from_str::<Role>(&quoted).map_err(|_| format!("未知关系类型：{s}"))
}

// Resolve existing parents even when a referenced file only exists in another checkout.
fn relative_source(root: &Path, raw: &str) -> Result<String, String> {
    use std::path::Component;
    let path = Path::new(raw);
    if raw.trim().is_empty()
        || raw.contains(['\\', '\0'])
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err("请用源码根目录内的文件路径，不要使用上级目录".into());
    }
    let base = root
        .canonicalize()
        .map_err(|e| format!("源码根目录不可用：{e}"))?;
    let file = if path.is_absolute() {
        path.to_owned()
    } else {
        base.join(path)
    };
    let mut ancestor = file.as_path();
    while let Err(err) = ancestor.symlink_metadata() {
        if err.kind() != std::io::ErrorKind::NotFound {
            return Err(err.to_string());
        }
        ancestor = ancestor.parent().ok_or("无效源码路径")?;
    }
    let resolved = ancestor
        .canonicalize()
        .map_err(|e| format!("无法解析源码路径：{e}"))?;
    if !resolved.starts_with(&base)
        || (ancestor == file && !resolved.is_file())
        || (ancestor != file && !resolved.is_dir())
    {
        return Err("请选择源码根目录内的文件，外部仓库请用 --source-root 指定".into());
    }
    let normalized = resolved.join(file.strip_prefix(ancestor).map_err(|e| e.to_string())?);
    let relative = normalized.strip_prefix(&base).map_err(|e| e.to_string())?;
    let result = relative.components().collect::<std::path::PathBuf>();
    result
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "源码路径需使用 UTF-8".to_owned())
}

fn parse_code_ref(root: &Path, spec: &str, commit: &str) -> Result<CodeRef, String> {
    let mut parts = spec.splitn(3, ':');
    let file = relative_source(root, parts.next().unwrap_or_default().trim())?;
    let line = parts
        .next()
        .unwrap_or("1")
        .parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("行号必须是从 1 开始的整数")?;
    Ok(CodeRef {
        repo: "local".into(),
        commit: commit.to_owned(),
        file,
        symbol: parts.next().unwrap_or_default().trim().to_owned(),
        line,
    })
}

fn code_option(root: &Path, extra: &[String], commit: &str) -> Result<Option<CodeRef>, String> {
    if !has_flag(extra, "--code") {
        return Ok(None);
    }
    let spec = opt_val(extra, "--code")
        .filter(|s| !s.starts_with("--"))
        .ok_or("--code 需要文件路径，可附带行号和符号")?;
    parse_code_ref(root, &spec, commit).map(Some)
}

fn normalize_code(root: &Path, code: &mut Option<CodeRef>) -> Result<(), String> {
    if let Some(cr) = code {
        if cr.line == 0 {
            return Err("源码行号从 1 开始".into());
        }
        cr.file = relative_source(root, &cr.file)?;
    }
    Ok(())
}

fn normalize_target(root: &Path, target: &mut ImplTarget) -> Result<(), String> {
    match target {
        ImplTarget::Code { code_ref } => {
            if code_ref.line == 0 {
                return Err("源码行号从 1 开始".into());
            }
            code_ref.file = relative_source(root, &code_ref.file)?;
        }
        ImplTarget::Script { path, .. } => *path = relative_source(root, path)?,
        _ => {}
    }
    Ok(())
}

fn source_locations(db: &Db, root: &Path, id: &str) -> Vec<Value> {
    let mut rows = Vec::new();
    let mut add = |location: Value, code: &CodeRef| {
        let mut row = location;
        row["relative_path"] = json!(relative_source(root, &code.file).ok());
        row["line"] = json!(code.line);
        row["symbol"] = json!(code.symbol);
        row["commit"] = json!(code.commit);
        rows.push(row);
    };
    if let Some(map) = db.method_maps.get(id) {
        for n in &map.nodes {
            if let Some(cr) = &n.code_ref {
                add(json!({"node_id":n.id,"title":n.title}), cr);
            }
        }
        for m in &map.mappings {
            let mut info = json!({"mapping_id":m.id,"node_id":m.node_id,"version_id":m.version_id});
            match &m.target {
                ImplTarget::Code { code_ref } => add(info, code_ref),
                ImplTarget::Component { lineage_id } => {
                    if let Some(cr) = db
                        .snapshot_of_version(&m.version_id)
                        .and_then(|s| s.components.iter().find(|c| &c.lineage_id == lineage_id))
                        .and_then(|c| c.code_ref.as_ref())
                    {
                        info["lineage_id"] = json!(lineage_id);
                        add(info, cr);
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(s) = db
        .snapshot_of_version(id)
        .or_else(|| db.snapshots.get(id))
        .or_else(|| db.resolve_lineage(id).map(|(s, _)| s))
    {
        for c in &s.components {
            if db.lineages.contains_key(id) && c.lineage_id != id {
                continue;
            }
            if let Some(cr) = &c.code_ref {
                add(
                    json!({"snapshot_id":s.id,"lineage_id":c.lineage_id,"title":c.title}),
                    cr,
                );
            }
        }
        for g in &s.graphs {
            if db.lineages.contains_key(id) && g.lineage_id != id {
                continue;
            }
            for n in &g.nodes {
                if let Some(cr) = &n.code_ref {
                    add(
                        json!({"snapshot_id":s.id,"lineage_id":g.lineage_id,"graph_id":g.id,"node_id":n.id}),
                        cr,
                    );
                }
            }
        }
    }
    if let Some(map) = db.method_maps.get(id) {
        for m in &map.mappings {
            if let ImplTarget::Script { path, .. } = &m.target {
                rows.push(
                    json!({"mapping_id":m.id, "node_id":m.node_id, "version_id":m.version_id,
                    "relative_path":relative_source(root,path).ok()}),
                );
            }
        }
    }
    rows
}

fn print_val(v: &Value, as_json: bool) {
    if as_json {
        println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
    } else {
        println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
    }
}

pub fn cmd_inspect(root: &Path, source_root: &Path, as_json: bool) -> Result<bool, String> {
    let (db, issues) = Store::new(root).load().map_err(|e| e.to_string())?;
    let versions: Vec<Value> = db
        .versions
        .values()
        .map(|v| {
            let chain = version_research_chain(&db, &v.id);
            let diff = version_diff(&db, &v.id, None);
            json!({
                "id": v.id,
                "label": v.label,
                "baseline_id": v.baseline_id,
                "parent_id": v.parent_id,
                "created_at": v.created_at,
                "time": format_timestamp_ms(v.created_at),
                "note": v.note,
                "changes_summary": v.changes_summary,
                "method_map_id": v.method_map_id,
                "linked_method_maps": chain.method_map_ids,
                "experiments": chain.experiments.iter().map(|(id, t, r)| json!({"id": id, "title": t, "role": r})).collect::<Vec<_>>(),
                "hypotheses": chain.hypotheses.iter().map(|(id, seq, s, st)| json!({"id": id, "seq": seq, "statement": s, "status": st})).collect::<Vec<_>>(),
                "diff_summary": diff.map(|d| json!({
                    "reused_snapshot": d.reused_snapshot,
                    "added_lineages": d.added_lineages,
                    "modified_count": d.modified_components.len(),
                    "removed_count": d.removed_lineages.len(),
                    "param_diffs": d.param_diffs.len(),
                })),
            })
        })
        .collect();
    let out = json!({
        "comparison_counts": rc_core::comparison::ComparisonCounts::for_db(&db),
        "root": root.display().to_string(),
        "source_root": source_root.canonicalize().map_err(|e|e.to_string())?,
        "space": db.space.as_ref().map(|s| json!({"id": s.id, "name": s.name, "projects": s.projects})),
        "project": db.project.as_ref().map(|p| json!({"id": p.id, "name": p.name, "schema_version": p.schema_version})),
        "counts": {
            "cards": db.cards.len(),
            "method_maps": db.method_maps.len(),
            "baselines": db.baselines.len(),
            "versions": db.versions.len(),
            "snapshots": db.snapshots.len(),
            "runs": db.runs.len(),
            "traces": db.traces.len(),
            "phenomena": db.phenomena.len(),
            "hypotheses": db.hypotheses.len(),
            "questions": db.questions.len(),
            "solutions": db.solutions.len(),
            "experiments": db.experiments.len(),
            "verdicts": db.verdicts.len(),
            "claims": db.claims.len(),
            "decisions": db.decisions.len(),
            "criteria": db.criteria.len(),
            "comparisons": db.comparisons.len(),
            "observations": db.observations.len(),
            "predictions": db.predictions.len(),
            "revisions": db.revisions.len(),
            "run_contexts": db.run_contexts.len(),
            "links": db.links.len(),
        },
        "baselines": db.baselines.values().map(|b| json!({"id": b.id, "name": b.name, "root_version_id": b.root_version_id})).collect::<Vec<_>>(),
        "versions": versions,
        "method_maps": db.method_maps.values().map(|m| json!({"id": m.id, "title": m.title, "kind": m.kind, "baseline_id": m.baseline_id, "version_id": m.version_id, "nodes": m.nodes.len(), "mappings": m.mappings.len()})).collect::<Vec<_>>(),
        "load_issues": issues.iter().map(ToString::to_string).collect::<Vec<_>>(),
    });
    print_val(&out, as_json);
    Ok(true)
}

pub fn cmd_list(root: &Path, kind_str: &str, as_json: bool) -> Result<bool, String> {
    let (db, _) = Store::new(root).load().map_err(|e| e.to_string())?;
    if kind_str.eq_ignore_ascii_case("link") || kind_str.eq_ignore_ascii_case("links") {
        let arr: Vec<&Link> = db.links.iter().collect();
        print_val(
            &serde_json::to_value(arr).map_err(|e| e.to_string())?,
            as_json,
        );
        return Ok(true);
    }
    let kind = parse_kind(kind_str)?;
    macro_rules! dump {
        ($table:ident) => {
            serde_json::to_value(db.$table.values().collect::<Vec<_>>())
                .map_err(|e| e.to_string())?
        };
    }
    let val = match kind {
        Kind::Model => dump!(models),
        Kind::Card => dump!(cards),
        Kind::Edge => dump!(edges),
        Kind::ComputeGraph => dump!(graphs),
        Kind::Gap => dump!(gaps),
        Kind::Version => dump!(versions),
        Kind::Run => dump!(runs),
        Kind::Experiment => dump!(experiments),
        Kind::Verdict => dump!(verdicts),
        Kind::Claim => dump!(claims),
        Kind::Question => dump!(questions),
        Kind::Hypothesis => dump!(hypotheses),
        Kind::Anomaly => dump!(anomalies),
        Kind::ErrorPattern => dump!(patterns),
        Kind::Decision => dump!(decisions),
        Kind::Inbox => dump!(inbox),
        Kind::Material => dump!(materials),
        Kind::MethodMap => dump!(method_maps),
        Kind::Baseline => dump!(baselines),
        Kind::Snapshot => dump!(snapshots),
        Kind::Lineage => dump!(lineages),
        Kind::Trace => dump!(traces),
        Kind::Paper => dump!(papers),
        Kind::DomainRev => dump!(domain_revs),
        Kind::Phenomenon => dump!(phenomena),
        Kind::Solution => dump!(solutions),
        Kind::Criterion => dump!(criteria),
        Kind::Dataset => dump!(datasets),
        Kind::Slice => dump!(slices),
        Kind::Comparison => dump!(comparisons),
        Kind::Observation => dump!(observations),
        Kind::Prediction => dump!(predictions),
        Kind::Revision => dump!(revisions),
        Kind::RunContext => dump!(run_contexts),
        _ => return Err(format!("不支持列出类型：{kind_str}")),
    };
    print_val(&val, as_json);
    Ok(true)
}

fn find_entity_json(db: &Db, id: &str) -> Option<(Kind, Value)> {
    macro_rules! check {
        ($k:expr, $t:ident) => {
            if let Some(e) = db.$t.get(id) {
                return Some(($k, serde_json::to_value(e).ok()?));
            }
        };
    }
    check!(Kind::Model, models);
    check!(Kind::Card, cards);
    check!(Kind::Edge, edges);
    check!(Kind::ComputeGraph, graphs);
    check!(Kind::Gap, gaps);
    check!(Kind::Version, versions);
    check!(Kind::Run, runs);
    check!(Kind::Experiment, experiments);
    check!(Kind::Verdict, verdicts);
    check!(Kind::Claim, claims);
    check!(Kind::Question, questions);
    check!(Kind::Hypothesis, hypotheses);
    check!(Kind::Anomaly, anomalies);
    check!(Kind::ErrorPattern, patterns);
    check!(Kind::Decision, decisions);
    check!(Kind::Inbox, inbox);
    check!(Kind::Material, materials);
    check!(Kind::MethodMap, method_maps);
    check!(Kind::Baseline, baselines);
    check!(Kind::Snapshot, snapshots);
    check!(Kind::Lineage, lineages);
    check!(Kind::Trace, traces);
    check!(Kind::Paper, papers);
    check!(Kind::DomainRev, domain_revs);
    check!(Kind::Phenomenon, phenomena);
    check!(Kind::Solution, solutions);
    check!(Kind::Criterion, criteria);
    check!(Kind::Dataset, datasets);
    check!(Kind::Slice, slices);
    check!(Kind::Comparison, comparisons);
    check!(Kind::Observation, observations);
    check!(Kind::Prediction, predictions);
    check!(Kind::Revision, revisions);
    check!(Kind::RunContext, run_contexts);
    None
}

fn registered_space(root: &Path, db: &Db, explicit: Option<&Path>) -> Result<Option<Db>, String> {
    if db.project.is_none() {
        return Ok(None);
    }
    let project_path = root.canonicalize().map_err(|e| e.to_string())?;
    let owner = explicit.or_else(|| {
        project_path
            .ancestors()
            .skip(1)
            .find(|p| Store::new(p).layer() == Some(Layer::Space))
    });
    let mut shared = None;
    if let Some(owner) = owner {
        let (space, _) = Store::new(owner).load().map_err(|e| e.to_string())?;
        let registered = space.space.as_ref().is_some_and(|s| {
            s.projects.iter().any(|p| {
                db.project.as_ref().is_some_and(|proj| proj.id == p.id)
                    && owner.join(&p.path).canonicalize().ok().as_ref() == Some(&project_path)
            })
        });
        if registered {
            shared = Some(space);
        } else if explicit.is_some() {
            return Err("这个空间没有登记当前项目".into());
        }
    }
    Ok(shared)
}

pub fn cmd_get(
    root: &Path,
    source_root: &Path,
    id: &str,
    explicit: Option<&Path>,
    as_json: bool,
) -> Result<bool, String> {
    let (db, _) = Store::new(root).load().map_err(|e| e.to_string())?;
    let shared = registered_space(root, &db, explicit)?;
    let graph = rc_core::card_library::CardLibrary::build_in(&db, shared.as_ref().unwrap_or(&db));
    let mut related = graph.neighbours.get(id).cloned().unwrap_or_default();
    if db.space.is_some() {
        for link in db.links.iter() {
            if link.from.strip_prefix("space/").unwrap_or(&link.from) == id {
                related.insert(link.to.clone());
            }
            if link.to.strip_prefix("space/").unwrap_or(&link.to) == id {
                related.insert(link.from.clone());
            }
        }
    }
    if let Some((run, eval)) = db.find_eval(id) {
        print_val(
            &json!({
                "kind": "evaluation", "entity": eval, "run_id": run.id, "related_ids":related,
                "version_id": run.version_id, "references": rc_core::evidence::references(&db, id),
            }),
            as_json,
        );
        return Ok(true);
    }
    let (kind, entity) = find_entity_json(&db, id).ok_or_else(|| format!("找不到实体：{id}"))?;
    let outgoing: Vec<&Link> = db.links.iter().filter(|l| l.from == id).collect();
    let incoming: Vec<&Link> = db.links.iter().filter(|l| l.to == id).collect();
    let mut payload = json!({
        "kind": kind,
        "entity": entity,
        "outgoing_links": outgoing,
        "incoming_links": incoming,
    });
    payload["related_ids"] = json!(related);
    payload["references"] = json!(rc_core::evidence::references(&db, id));
    if matches!(
        kind,
        Kind::MethodMap | Kind::Version | Kind::Snapshot | Kind::Lineage
    ) {
        payload["source_root"] = json!(source_root.canonicalize().map_err(|e| e.to_string())?);
        payload["source_locations"] = json!(source_locations(&db, source_root, id));
    }
    if let Some(c) = db.comparisons.get(id) {
        payload["analysis"] = json!(c.analyze(&db));
        payload["experiment_ids"] = json!(c.experiment_ids(&db));
    }
    if let Some(a) = db.anomalies.get(id) {
        payload["experiment_ids"] = json!(a.owners(&db));
        payload["version_id"] = json!(a.issue_version(&db));
    }
    if kind == Kind::Experiment {
        let rows = rc_core::issues::for_experiment(&db, id);
        payload["error_card"] = json!({
            "count": rows.len(), "summary": rc_core::issues::summary(&rows),
            "record_ids": rows.iter().map(|a| &a.id).collect::<Vec<_>>(),
        });
        let comparisons: Vec<_> = db.comparisons.values()
            .filter(|c| c.experiment_ids(&db).iter().any(|exp| exp == id))
            .map(|c| &c.id)
            .collect();
        payload["comparison_ids"] = json!(comparisons);
        payload["investigated_component_ids"] =
            json!(db.links.targets(id, Role::Investigates).collect::<Vec<_>>());
    }
    if kind == Kind::Lineage {
        payload["related_component_ids"] =
            json!(db.links.targets(id, Role::RelatedComponent).collect::<Vec<_>>());
        payload["investigating_experiment_ids"] =
            json!(db.links.sources(id, Role::Investigates).collect::<Vec<_>>());
        // Only explicit mappings count. The same component can change names between
        // snapshots or appear in another version without a mapping there.
        let mut mappings = Vec::new();
        for map in db.method_maps.values() {
            for m in &map.mappings {
                let ImplTarget::Component { lineage_id } = &m.target else { continue };
                if lineage_id != id {
                    continue;
                }
                let node = map.nodes.iter().find(|n| n.id == m.node_id);
                let version = db.versions.get(&m.version_id);
                let snapshot = db.snapshot_of_version(&m.version_id);
                let component = snapshot.and_then(|s| s.components.iter().find(|c| c.lineage_id == id));
                mappings.push(json!({
                    "mapping_id": m.id, "method_map_id": map.id, "method_map_title": map.title,
                    "node_id": m.node_id, "node_title": node.map(|n| &n.title),
                    "baseline_id": m.baseline_id,
                    "baseline_name": db.baselines.get(&m.baseline_id).map(|b| &b.name),
                    "version_id": m.version_id, "version_label": version.and_then(|v| v.label.as_deref()),
                    "snapshot_id": snapshot.map(|s| &s.id),
                    "lineage_id": id, "component_title": component.map(|c| &c.title),
                    "note": m.note,
                }));
            }
        }
        payload["method_mappings"] = Value::Array(mappings);
    }
    if kind == Kind::Version {
        let chain = version_research_chain(&db, id);
        let diff = version_diff(&db, id, None);
        payload["research_chain"] = json!({
            "method_map_ids": chain.method_map_ids,
            "solutions": chain.solutions,
            "run_ids": chain.run_ids,
            "experiments": chain.experiments,
            "hypotheses": chain.hypotheses,
            "verdicts": chain.verdicts,
            "claims": chain.claims,
        });
        payload["diff_vs_parent"] = serde_json::to_value(diff.map(|d| json!({
            "base_version_id": d.base_version_id,
            "reused_snapshot": d.reused_snapshot,
            "added_lineages": d.added_lineages,
            "removed_lineages": d.removed_lineages,
            "modified_components": d.modified_components.iter().map(|m| json!({"lineage_id": m.lineage_id, "title": m.title, "code_changed": m.code_changed, "param_keys_changed": m.param_keys_changed})).collect::<Vec<_>>(),
            "param_diffs": d.param_diffs,
        }))).unwrap_or(Value::Null);
    }
    print_val(&payload, as_json);
    Ok(true)
}

pub fn cmd_search(root: &Path, query: &str, as_json: bool) -> Result<bool, String> {
    let (db, _) = Store::new(root).load().map_err(|e| e.to_string())?;
    let q = query.to_lowercase();
    let mut hits = Vec::new();
    macro_rules! scan {
        ($kind:expr, $table:ident) => {
            for (id, item) in &db.$table {
                let s = serde_json::to_string(item).unwrap_or_default();
                if id.to_lowercase().contains(&q) || s.to_lowercase().contains(&q) {
                    hits.push(json!({"kind": $kind, "id": id, "entity": item}));
                }
            }
        };
    }
    scan!(Kind::Card, cards);
    scan!(Kind::MethodMap, method_maps);
    scan!(Kind::Baseline, baselines);
    scan!(Kind::Version, versions);
    scan!(Kind::Phenomenon, phenomena);
    scan!(Kind::Hypothesis, hypotheses);
    scan!(Kind::Question, questions);
    scan!(Kind::Solution, solutions);
    scan!(Kind::Experiment, experiments);
    scan!(Kind::Run, runs);
    scan!(Kind::Verdict, verdicts);
    scan!(Kind::Claim, claims);
    scan!(Kind::Decision, decisions);
    scan!(Kind::Criterion, criteria);
    scan!(Kind::Comparison, comparisons);
    scan!(Kind::Anomaly, anomalies);
    scan!(Kind::Observation, observations);
    scan!(Kind::Prediction, predictions);
    scan!(Kind::Revision, revisions);
    scan!(Kind::RunContext, run_contexts);
    scan!(Kind::Paper, papers);
    print_val(
        &json!({"query": query, "count": hits.len(), "hits": hits}),
        as_json,
    );
    Ok(true)
}

// Work on the command's in-memory copy before writing any files. Only maps
// losing their final owner block an edit; unrelated legacy maps are untouched.
fn protect_map_parents(db: &mut Db, edit: impl FnOnce(&mut Db)) -> Result<(), String> {
    let bound: Vec<_> = db.method_maps.values()
        .filter(|m| has_parent(db, m))
        .map(|m| m.id.clone())
        .collect();
    edit(db);
    for id in bound {
        let map = &db.method_maps[&id];
        if !has_parent(db, map) {
            return Err(format!("请先为「{}」补充其他归属，再解除当前关联。", map.title));
        }
    }
    Ok(())
}

pub fn cmd_put(
    root: &Path,
    source_root: &Path,
    kind_str: &str,
    raw_arg: &str,
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (mut db, _) = store.load().map_err(|e| e.to_string())?;
    let kind = parse_kind(kind_str)?;
    let raw = if let Some(path) = raw_arg.strip_prefix('@') {
        fs::read_to_string(path).map_err(|e| format!("读取 {path} 失败：{e}"))?
    } else {
        raw_arg.to_owned()
    };
    let mut val: Value = serde_json::from_str(&raw).map_err(|e| format!("JSON 格式错误：{e}"))?;
    if let Some(obj) = val.as_object_mut() {
        if kind == Kind::Anomaly {
            if let Some(issue) = obj.get_mut("issue").and_then(Value::as_object_mut) {
                issue.entry("created_at").or_insert_with(|| Value::from(now_ms()));
                obj.entry("run_id").or_insert_with(|| json!(""));
                obj.entry("sample_key").or_insert_with(|| json!(""));
            }
        }
        if !obj.contains_key("id") {
            obj.insert("id".into(), Value::String(new_id(kind)));
        }
        if !obj.contains_key("created_at")
            && matches!(
                kind,
                Kind::MethodMap
                    | Kind::Baseline
                    | Kind::Snapshot
                    | Kind::Version
                    | Kind::Verdict
                    | Kind::Claim
                    | Kind::Question
                    | Kind::Hypothesis
                    | Kind::Solution
                    | Kind::Phenomenon
                    | Kind::Criterion
                    | Kind::Decision
                    | Kind::Inbox
                    | Kind::Paper
                    | Kind::Trace
                    | Kind::Comparison
                    | Kind::Observation
                    | Kind::Prediction
                    | Kind::Revision
                    | Kind::RunContext
            )
        {
            obj.insert("created_at".into(), Value::from(now_ms()));
        }
        if !obj.contains_key("updated_at") && matches!(kind, Kind::Experiment | Kind::MethodMap) {
            obj.insert("updated_at".into(), Value::from(now_ms()));
        }
        if !obj.contains_key("seq")
            && matches!(
                kind,
                Kind::Experiment | Kind::Claim | Kind::Question | Kind::Hypothesis | Kind::Solution
            )
        {
            obj.insert("seq".into(), Value::from(db.next_seq(kind)));
        }
    }

    match kind {
        Kind::Version => {
            let v: ModelVersion = serde_json::from_value(val.clone()).map_err(|e| e.to_string())?;
            if let Some(old) = db.versions.get(&v.id) {
                if db.runs.values().any(|run| run.version_id == v.id) {
                    // Allow display metadata only. New version fields are protected by default.
                    let editable = ModelVersion {
                        label: v.label.clone(),
                        note: v.note.clone(),
                        method_map_id: v.method_map_id.clone(),
                        ..old.clone()
                    };
                    if editable != v {
                        return Err(format!(
                            "已有运行引用版本 {}。仅可修改名称、备注和默认图。调整代码、结构或参数请用 derive-version 派生新版本。",
                            v.id
                        ));
                    }
                }
                if old.method_map_id != v.method_map_id {
                    if let Some(id) = &v.method_map_id {
                        if !db.method_maps.contains_key(id) {
                            return Err(format!("找不到默认图 {id}"));
                        }
                    }
                    protect_map_parents(&mut db, |db| {
                        db.put(v);
                    })?;
                }
            }
        }
        Kind::MethodMap => {
            if db.project.is_none() {
                return Err("请在项目内保存方法图。".into());
            }
            let mut mm: MethodMap = serde_json::from_value(val).map_err(|e| e.to_string())?;
            let old = db.method_maps.get(&mm.id);
            if old.is_none_or(|m| m.title != mm.title) {
                mm.title = mm.title.trim().to_owned();
                check_map_title(&db, &mm.title, old.map(|m| m.id.as_str()))?;
            }
            // Older maps can be repaired without forcing a rename or migration.
            if old.is_none_or(|m| has_parent(&db, m)) && !has_parent(&db, &mm) {
                return Err("请为图保留一个已有的版本、基线、方案或文献归属。".into());
            }
            for node in &mut mm.nodes {
                normalize_code(source_root, &mut node.code_ref)?;
            }
            for m in &mut mm.mappings {
                normalize_target(source_root, &mut m.target)?;
            }
            val = json!(mm);
        }
        Kind::Snapshot => {
            let mut snap: StructureSnapshot =
                serde_json::from_value(val).map_err(|e| e.to_string())?;
            for comp in &mut snap.components {
                normalize_code(source_root, &mut comp.code_ref)?;
            }
            for graph in &mut snap.graphs {
                for node in &mut graph.nodes {
                    normalize_code(source_root, &mut node.code_ref)?;
                }
            }
            snap.hash = snap.compute_hash();
            if db.snapshots.get(&snap.id).is_some_and(|old| old != &snap) {
                return Err("旧结构快照只读，请派生新版本保存代码改动".into());
            }
            val = json!(snap);
        }
        Kind::ComputeGraph => {
            let mut graph: ComputeGraph = serde_json::from_value(val).map_err(|e| e.to_string())?;
            for node in &mut graph.nodes {
                normalize_code(source_root, &mut node.code_ref)?;
            }
            val = json!(graph);
        }
        _ => {}
    }
    let id = val.get("id").and_then(Value::as_str).ok_or("缺少记录 ID")?;
    rc_core::evidence::check_id(id, kind)?;
    macro_rules! record {
        ($t:ty) => {{
            let ent: $t = serde_json::from_value(val.clone()).map_err(|e| e.to_string())?;
            if db.project.is_none() {return Err("请在项目内保存研究记录".into());}
            if db.get::<$t>(&ent.id).is_some_and(|old|old!=&ent) {
                return Err("该记录已保留，请使用新 ID 追加，避免改写历史依据".into());
            }
            ent.validate(&db)?;
            store.save(&ent).map_err(|e|e.to_string())?;
            ent.id
        }};
    }
    if kind == Kind::Hypothesis {
        let h: Hypothesis = serde_json::from_value(val.clone()).map_err(|e| e.to_string())?;
        rc_core::evidence::check_legacy_predictions(&db, &h)?;
    }
    if kind == Kind::Observation {
        let row: Observation = serde_json::from_value(val.clone()).map_err(|e| e.to_string())?;
        if db.project.is_none() {
            return Err("请在项目内保存观察".into());
        }
        if let Some(old) = db.observations.get(id) {
            let mut updated = old.clone();
            updated.findings = row.findings.clone();
            updated.evidence = row.evidence.clone();
            updated.experiment_ids = row.experiment_ids.clone();
            updated.prediction_ids = row.prediction_ids.clone();
            if old.prediction_matches.iter().any(|(id, value)| row.prediction_matches.get(id) != Some(value)) {
                return Err("请保留原来对各条预测的判断，新的观察可另行补充。".into());
            }
            updated.prediction_matches = row.prediction_matches.clone();
            if updated != row
                || !old.findings.iter().all(|f| row.findings.contains(f))
                || !old.evidence.iter().all(|e| row.evidence.contains(e))
                || !old
                    .experiment_ids
                    .iter()
                    .all(|e| row.experiment_ids.contains(e))
                || !old
                    .prediction_ids
                    .iter()
                    .all(|e| row.prediction_ids.contains(e))
            {
                return Err("原观察仅可追加关联，请保留正文、统计值、时间和原有来源".into());
            }
        }
        row.validate(&db)?;
    }
    if kind == Kind::Anomaly {
        let a: Anomaly = serde_json::from_value(val.clone()).map_err(|e| e.to_string())?;
        let existing = db.anomalies.get(&a.id);
        if let Some(issue) = &a.issue {
            if issue.kind == rc_core::issues::IssueKind::Image && existing != Some(&a) {
                return Err("请通过桌面端导入原图和标注".into());
            }
            if issue.kind != rc_core::issues::IssueKind::Image && (!a.sample_ref.is_empty() || !a.sample_key.is_empty()) {
                return Err("文本、数据和数值记录请在 note 中保留出处".into());
            }
            if a.description.trim().is_empty() { return Err("请写明错误标题".into()); }
            if existing != Some(&a) { issue.validate_source(&db, &a.run_id)?; }
        }
        if existing.is_some_and(|old| old != &a && (old.issue.is_some() || a.issue.is_some())) {
            return Err("请追加新记录，保留原来的错误依据".into());
        }
    }
    if kind == Kind::Run {
        let new: Run = serde_json::from_value(val.clone()).map_err(|e| e.to_string())?;
        if let Some(old) = db.runs.get(id) {
            let mut original = new.clone();
            original.evals = old.evals.clone();
            if original != *old || !new.evals.starts_with(&old.evals) {
                return Err(
                    "请保留原运行条件和已记录评测，仅追加新评测。补充条件可使用 run_context".into(),
                );
            }
        }
        let mut ids = std::collections::BTreeSet::new();
        for ev in &new.evals {
            if ev.eval_id.is_empty()
                || !ids.insert(&ev.eval_id)
                || db
                    .runs
                    .values()
                    .any(|r| r.id != id && r.evals.iter().any(|other| other.eval_id == ev.eval_id))
            {
                return Err("请为每条评测指定唯一的 eval_id".into());
            }
        }
    }
    if kind == Kind::Verdict {
        let v: Verdict = serde_json::from_value(val.clone()).map_err(|e| e.to_string())?;
        check_verdict(&db, &v)?;
    }
    if kind == Kind::Claim {
        let c: Claim = serde_json::from_value(val.clone()).map_err(|e| e.to_string())?;
        check_claim(&db, &c)?;
    }
    if matches!(kind, Kind::Claim | Kind::Decision | Kind::Verdict)
        && db.contains(id)
        && !rc_core::evidence::references(&db, id).is_empty()
    {
        return Err("该记录已被引用，请单独追加新判断或修订".into());
    }
    macro_rules! save_one {
        ($t:ty) => {{
            let ent: $t = serde_json::from_value(val.clone()).map_err(|e| e.to_string())?;
            let id = ent.id.clone();
            store.save(&ent).map_err(|e| e.to_string())?;
            db.put(ent);
            id
        }};
    }
    let saved_id = match kind {
        Kind::Model => save_one!(Model),
        Kind::Card => save_one!(Card),
        Kind::Edge => save_one!(Edge),
        Kind::ComputeGraph => save_one!(ComputeGraph),
        Kind::Gap => save_one!(Gap),
        Kind::Version => save_one!(ModelVersion),
        Kind::Run => save_one!(Run),
        Kind::Experiment => save_one!(Experiment),
        Kind::Verdict => save_one!(Verdict),
        Kind::Claim => save_one!(Claim),
        Kind::Question => save_one!(Question),
        Kind::Hypothesis => save_one!(Hypothesis),
        Kind::Anomaly => save_one!(Anomaly),
        Kind::ErrorPattern => save_one!(ErrorPattern),
        Kind::Decision => save_one!(Decision),
        Kind::Inbox => save_one!(InboxItem),
        Kind::Material => save_one!(Material),
        Kind::MethodMap => save_one!(MethodMap),
        Kind::Baseline => save_one!(Baseline),
        Kind::Snapshot => save_one!(StructureSnapshot),
        Kind::Lineage => save_one!(LineageMeta),
        Kind::Trace => save_one!(Trace),
        Kind::Paper => save_one!(Paper),
        Kind::Phenomenon => save_one!(Phenomenon),
        Kind::Solution => save_one!(Solution),
        Kind::Criterion => save_one!(Criterion),
        Kind::Dataset => save_one!(Dataset),
        Kind::Slice => save_one!(Slice),
        Kind::Comparison => record!(Comparison),
        Kind::Observation => save_one!(Observation),
        Kind::Prediction => record!(Prediction),
        Kind::Revision => record!(Revision),
        Kind::RunContext => record!(RunContext),
        _ => return Err(format!("不支持直接写入类型：{kind_str}")),
    };
    print_val(&json!({"ok": true, "kind": kind, "id": saved_id}), as_json);
    Ok(true)
}

pub fn cmd_delete(
    root: &Path,
    kind_str: &str,
    id: &str,
    explicit: Option<&Path>,
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (mut db, _) = store.load().map_err(|e| e.to_string())?;
    let kind = parse_kind(kind_str)?;
    rc_core::evidence::check_id(id, kind)?;
    if kind == Kind::Version && db.runs.values().any(|run| run.version_id == id) {
        return Err("已有运行引用该版本，不能删除。需要调整时请用 derive-version 派生新版本。".into());
    }
    let refs = rc_core::evidence::references(&db, id);
    if !refs.is_empty() {
        return Err(format!("该记录仍被引用，请先检查 {}", refs.join("、")));
    }
    if db
        .links
        .iter()
        .any(|l| (l.to == id || l.from == id) && (l.choice.is_some() || l.role == Role::Predicts))
    {
        return Err("原记录包含历史预测或决策取舍，请保留原卡并追加修订".into());
    }
    if let (Some(project), Some(owner)) = (&db.project, registered_space(root, &db, explicit)?) {
        let target = format!("{}/{}", project.id, id);
        if owner
            .links
            .iter()
            .any(|l| l.to == target || l.from == target)
        {
            return Err("这张卡片仍有关联的空间记录，请先核对空间中的引用".into());
        }
    }
    if matches!(kind, Kind::Baseline | Kind::Version | Kind::Solution | Kind::Paper) {
        protect_map_parents(&mut db, |db| match kind {
            Kind::Baseline => { db.baselines.remove(id); }
            Kind::Version => { db.versions.remove(id); }
            Kind::Solution => { db.solutions.remove(id); }
            Kind::Paper => { db.papers.remove(id); }
            _ => unreachable!(),
        })?;
    }
    store.delete(kind, id).map_err(|e| e.to_string())?;
    let removed_links = db.links.remove_touching(id).len();
    if removed_links > 0 {
        store.save_links(&db.links).map_err(|e| e.to_string())?;
    }
    print_val(
        &json!({"ok": true, "deleted": id, "removed_links": removed_links}),
        as_json,
    );
    Ok(true)
}

pub fn cmd_link(
    root: &Path,
    from: &str,
    role_str: &str,
    to: &str,
    extra: &[String],
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (mut db, _) = store.load().map_err(|e| e.to_string())?;
    let role = parse_role(role_str)?;
    let author = match opt_val(extra, "--author").as_deref() {
        None | Some("human") => Author::Human,
        Some("ai" | "codex") => Author::Codex,
        _ => return Err("请标明来源 human 或 ai".into()),
    };
    let mut link = Link::new(from, role, to).by(author);
    if role == Role::OnSlice {
        link.target_rev = opt_val(extra, "--slice-version")
            .map(|s| s.parse::<u32>().map_err(|_| "切片版本应为正整数"))
            .transpose()?
            .or_else(|| db.slices.get(to).map(|s| s.version));
    }
    if let Some(action) = opt_val(extra, "--action") {
        use rc_core::evolution::{Choice, RevisionAction as A};
        let action = match action.as_str() {
            "continue" => A::Continue,
            "pause" => A::Pause,
            "abandon" => A::Abandon,
            "resume" => A::Resume,
            _ => return Err("取舍请用 continue、pause、abandon 或 resume".into()),
        };
        let title = rc_core::card_library::CardLibrary::build(&db)
            .nodes
            .get(to)
            .ok_or("请先选择已有决策对象")?
            .title
            .clone();
        link.choice = Some(Choice {
            title,
            action,
            reason: opt_val(extra, "--reason").unwrap_or_default(),
        });
    }
    rc_core::research::check_link(&db, &link)?;
    if let Some(rr) = opt_val(extra, "--run-role") {
        link.run_role = Some(match rr.as_str() {
            "control" => RunRole::Control,
            "treatment" => RunRole::Treatment,
            "reference" => RunRole::Reference,
            _ => return Err("--run-role 需要 control、treatment 或 reference".into()),
        });
    }
    if let Some(ir) = opt_val(extra, "--impl-role") {
        link.impl_role = Some(match ir.as_str() {
            "full" => ImplRole::Full,
            "ablation" => ImplRole::Ablation,
            _ => return Err("--impl-role 需要 full 或 ablation".into()),
        });
    }
    let layer = store.layer().unwrap_or(Layer::Project);
    for id in [from, to] {
        if !rc_core::is_qualified(id) && !db.contains(id) {
            return Err(format!("无法关联不存在的记录 {id}"));
        }
    }
    db.links
        .insert_checked(link.clone(), layer)
        .map_err(|e| e.to_string())?;
    store.save_links(&db.links).map_err(|e| e.to_string())?;
    print_val(&json!({"ok": true, "link": link}), as_json);
    Ok(true)
}

pub fn cmd_unlink(
    root: &Path,
    from: &str,
    role_str: &str,
    to: &str,
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (mut db, _) = store.load().map_err(|e| e.to_string())?;
    let role = parse_role(role_str)?;
    if role == Role::Predicts
        || db
            .links
            .find(from, role, to)
            .is_some_and(|l| l.choice.is_some())
    {
        return Err("历史预言和决策取舍只读，请追加新的记录".into());
    }
    if role == Role::Uses && db.links.find(from, role, to).is_some() {
        let cites_run = |id: &str| {
            id == to || db.find_eval(id).is_some_and(|(run, _)| run.id == to)
        };
        if db.comparisons.values().any(|c| {
            c.experiment_id.as_deref() == Some(from) && c.eval_ids().any(|id| cites_run(id))
        }) || db.verdicts.values().any(|v| {
            v.experiment_id == from && v.evidence.iter().any(|id| cites_run(id))
        }) {
            return Err("该实验的比较或判定正在引用这次运行，不能解除关联".into());
        }
    }
    let removed = db.links.remove(from, role, to);
    store.save_links(&db.links).map_err(|e| e.to_string())?;
    print_val(&json!({"ok": true, "removed": removed}), as_json);
    Ok(true)
}

pub fn cmd_add_baseline(
    root: &Path,
    source_root: &Path,
    name: &str,
    extra: &[String],
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (mut db, _) = store.load().map_err(|e| e.to_string())?;
    let summary = opt_val(extra, "--summary").unwrap_or_default();
    let paper_only = has_flag(extra, "--paper-only");
    let commit = opt_val(extra, "--commit").unwrap_or_else(|| "init".into());
    let code_ref = code_option(source_root, extra, &commit)?;
    let now = now_ms();
    let bl_id = new_id(Kind::Baseline);
    let lin_id = new_id(Kind::Lineage);
    let snap_id = new_id(Kind::Snapshot);
    let mv_id = new_id(Kind::Version);
    let mm_id = new_id(Kind::MethodMap);

    let mut snap = StructureSnapshot {
        id: snap_id.clone(),
        baseline_id: bl_id.clone(),
        hash: String::new(),
        components: vec![BaselineComponent {
            lineage_id: lin_id.clone(),
            parent_lineage_id: None,
            title: format!("{name} 主干模块"),
            component_type: Some("主干".into()),
            ports: vec![],
            params: BTreeMap::new(),
            code_ref: code_ref.clone(),
            static_graph_id: None,
            default_pos: Pos::new(40., 60.),
        }],
        edges: vec![],
        graphs: vec![],
        created_at: now,
    };
    snap.hash = snap.compute_hash();
    let mm = MethodMap {
        id: mm_id.clone(),
        title: format!("{name} 抽象架构与流程"),
        kind: MethodMapKind::Hybrid,
        baseline_id: Some(bl_id.clone()),
        version_id: Some(mv_id.clone()),
        paper_ids: vec![],
        solution_ids: vec![],
        nodes: vec![MethodNode {
            id: format!("mn_{}", now % 100000),
            parent_id: None,
            title: format!("{name} 核心流程"),
            kind: MethodNodeKind::Module,
            summary: summary.clone(),
            origin: ProvenanceOrigin::PaperExplicit,
            source_ref: None,
            code_ref,
            exit_condition: None,
            pos: Pos::new(60., 80.),
        }],
        edges: vec![],
        mappings: vec![],
        created_at: now,
        updated_at: now,
    };
    let mv = ModelVersion {
        id: mv_id.clone(),
        parent_id: None,
        label: Some(format!("{name} v0")),
        commit: commit.clone(),
        params: json!({}),
        diff_hash: None,
        dirty: false,
        fingerprint: fingerprint(&commit, None, &json!({})),
        note: if summary.is_empty() {
            "基线初版".into()
        } else {
            summary.clone()
        },
        created_at: now,
        baseline_id: Some(bl_id.clone()),
        snapshot_id: Some(snap_id.clone()),
        method_map_id: Some(mm_id.clone()),
        changes_summary: vec!["创建基线初始版本".into()],
        borrows_from: vec![],
        planned_changes: vec![],
    };
    let bl = Baseline {
        id: bl_id.clone(),
        name: name.to_owned(),
        summary,
        paper_only,
        reported_metrics: vec![],
        root_version_id: Some(mv_id.clone()),
        created_at: now,
    };
    let lm = LineageMeta {
        id: lin_id.clone(),
        baseline_id: bl_id.clone(),
        pos: Pos::new(40., 60.),
        note: String::new(),
        body: vec![],
    };
    store.save(&bl).map_err(|e| e.to_string())?;
    store.save(&snap).map_err(|e| e.to_string())?;
    store.save(&lm).map_err(|e| e.to_string())?;
    store.save(&mm).map_err(|e| e.to_string())?;
    store.save(&mv).map_err(|e| e.to_string())?;
    db.put(bl);
    db.put(snap);
    db.put(lm);
    db.put(mm);
    db.put(mv);
    print_val(
        &json!({
            "ok": true,
            "baseline_id": bl_id,
            "version_id": mv_id,
            "snapshot_id": snap_id,
            "method_map_id": mm_id,
            "lineage_id": lin_id,
            "time": format_timestamp_ms(now),
        }),
        as_json,
    );
    Ok(true)
}

pub fn cmd_derive_version(
    root: &Path,
    source_root: &Path,
    parent_id: &str,
    label: &str,
    extra: &[String],
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (mut db, _) = store.load().map_err(|e| e.to_string())?;
    let parent = db
        .versions
        .get(parent_id)
        .cloned()
        .ok_or_else(|| format!("找不到父版本：{parent_id}"))?;
    let now = now_ms();
    let commit = opt_val(extra, "--commit").unwrap_or_else(|| parent.commit.clone());
    let note = opt_val(extra, "--note").unwrap_or_default();
    let mut changes_summary = opt_vals(extra, "--change");
    let label = if extra.iter().any(|s|s == "--change-type") {
        let tuning = match opt_val(extra, "--change-type").as_deref() {
            Some("tuning") => true, Some("framework") => false,
            _ => return Err("请选择 tuning 或 framework".into()),
        };
        let model = parent.baseline_id.as_deref().ok_or("版本没有所属模型")?;
        if label.trim().is_empty() { return Err("请说明改动内容".into()); }
        if changes_summary.is_empty() { changes_summary.push(label.trim().to_string()); }
        rc_core::version_numbers::change_label(&db,model,parent_id,tuning,label)?
    } else { label.to_owned() };

    let mut params = if parent.params.is_object() {
        parent.params.clone()
    } else {
        json!({})
    };
    for kv in opt_vals(extra, "--param") {
        if let Some((k, v)) = kv.split_once('=') {
            let parsed = v
                .trim()
                .parse::<f64>()
                .map(|n| json!(n))
                .or_else(|_| v.trim().parse::<bool>().map(|b| json!(b)))
                .unwrap_or_else(|_| json!(v.trim()));
            if let Some(obj) = params.as_object_mut() {
                obj.insert(k.trim().to_owned(), parsed);
                changes_summary.push(format!("参数调整：{k}={v}"));
            }
        }
    }

    let add_comp = opt_val(extra, "--add-comp");
    let parent_lin = opt_val(extra, "--parent-lin");
    let code_ref = code_option(source_root, extra, &commit)?;
    if code_ref.is_some() && add_comp.is_none() {
        return Err("请用 --add-comp 指定新增组件，再为其登记 --code".into());
    }

    let mut new_lin_id: Option<Id> = None;
    let snapshot_id = if let Some(comp_title) = add_comp {
        let mut snap = parent
            .snapshot_id
            .as_deref()
            .and_then(|sid| db.snapshots.get(sid))
            .cloned()
            .unwrap_or(StructureSnapshot {
                id: new_id(Kind::Snapshot),
                baseline_id: parent.baseline_id.clone().unwrap_or_default(),
                hash: String::new(),
                components: vec![],
                edges: vec![],
                graphs: vec![],
                created_at: now,
            });
        snap.id = new_id(Kind::Snapshot);
        snap.created_at = now;
        let lin_id = new_id(Kind::Lineage);
        let pos = Pos::new(40. + (snap.components.len() as f32) * 190.0, 120.0);
        let comp = BaselineComponent {
            lineage_id: lin_id.clone(),
            parent_lineage_id: parent_lin.clone(),
            title: comp_title.clone(),
            component_type: Some(
                if parent_lin.is_some() {
                    "子模块"
                } else {
                    "模块"
                }
                .into(),
            ),
            ports: vec![],
            params: BTreeMap::new(),
            code_ref,
            static_graph_id: None,
            default_pos: pos,
        };
        snap.components.push(comp);
        snap.hash = snap.compute_hash();
        let sid = snap.id.clone();
        store.save(&snap).map_err(|e| e.to_string())?;
        let lm = LineageMeta {
            id: lin_id.clone(),
            baseline_id: snap.baseline_id.clone(),
            pos,
            note: String::new(),
            body: vec![],
        };
        store.save(&lm).map_err(|e| e.to_string())?;
        db.put(snap);
        db.put(lm);
        changes_summary.push(format!("新增组件：{comp_title} ({lin_id})"));
        new_lin_id = Some(lin_id);
        Some(sid)
    } else {
        parent.snapshot_id.clone()
    };

    let method_map_id = opt_val(extra, "--method-map").or(parent.method_map_id.clone());
    let mv_id = new_id(Kind::Version);
    let mv = ModelVersion {
        id: mv_id.clone(),
        parent_id: Some(parent.id.clone()),
        label: Some(label.to_owned()),
        commit: commit.clone(),
        fingerprint: fingerprint(&commit, None, &params),
        params,
        diff_hash: None,
        dirty: false,
        note: if note.is_empty() {
            changes_summary.join("；")
        } else {
            note
        },
        created_at: now,
        baseline_id: parent.baseline_id.clone(),
        snapshot_id: snapshot_id.clone(),
        method_map_id: method_map_id.clone(),
        changes_summary,
        borrows_from: vec![],
        planned_changes: vec![],
    };
    store.save(&mv).map_err(|e| e.to_string())?;
    db.put(mv);

    print_val(
        &json!({
            "ok": true,
            "version_id": mv_id,
            "label": label,
            "parent_id": parent.id,
            "snapshot_id": snapshot_id,
            "new_lineage_id": new_lin_id,
            "method_map_id": method_map_id,
            "time": format_timestamp_ms(now),
        }),
        as_json,
    );
    Ok(true)
}

pub fn cmd_add_method_map(
    root: &Path,
    title: &str,
    extra: &[String],
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (db, _) = store.load().map_err(|e| e.to_string())?;
    if db.project.is_none() {
        return Err("请在项目内创建方法图。".into());
    }
    check_map_title(&db, title, None)?;
    let kind = match opt_val(extra, "--kind").as_deref() {
        Some("architecture") => MethodMapKind::Architecture,
        Some("flowchart") => MethodMapKind::Flowchart,
        _ => MethodMapKind::Hybrid,
    };
    let baseline_id = opt_val(extra, "--baseline");
    let version_id = opt_val(extra, "--version");
    let solution_ids = opt_vals(extra, "--solution");
    if let Some(id) = &baseline_id {
        if !db.baselines.contains_key(id) {
            return Err(format!("找不到基线 {id}"));
        }
    }
    if let Some(id) = &version_id {
        let version = db.versions.get(id).ok_or_else(|| format!("找不到版本 {id}"))?;
        if baseline_id.is_some() && version.baseline_id != baseline_id {
            return Err("指定版本不属于该基线。".into());
        }
    }
    for id in &solution_ids {
        if !db.solutions.contains_key(id) {
            return Err(format!("找不到方案 {id}"));
        }
    }
    let now = now_ms();
    let mm_id = new_id(Kind::MethodMap);
    let mm = MethodMap {
        id: mm_id.clone(),
        title: title.trim().to_owned(),
        kind,
        baseline_id,
        version_id: version_id.clone(),
        paper_ids: vec![],
        solution_ids,
        nodes: vec![],
        edges: vec![],
        mappings: vec![],
        created_at: now,
        updated_at: now,
    };
    if !has_parent(&db, &mm) {
        return Err("请用 --version、--baseline 或 --solution 指定图的归属。".into());
    }
    store.save(&mm).map_err(|e| e.to_string())?;
    if let Some(v) = version_id.as_ref().and_then(|id| db.versions.get(id)) {
        if v.method_map_id.is_none() {
            let mut updated = v.clone();
            updated.method_map_id = Some(mm_id.clone());
            store.save(&updated).map_err(|e| e.to_string())?;
        }
    }
    print_val(&json!({"ok": true, "method_map_id": mm_id}), as_json);
    Ok(true)
}

pub fn cmd_add_method_node(
    root: &Path,
    source_root: &Path,
    mm_id: &str,
    title: &str,
    extra: &[String],
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (db, _) = store.load().map_err(|e| e.to_string())?;
    let mut mm = db
        .method_maps
        .get(mm_id)
        .cloned()
        .ok_or_else(|| format!("找不到方法图：{mm_id}"))?;
    let kind = match opt_val(extra, "--kind").as_deref() {
        Some("module") => MethodNodeKind::Module,
        Some("decision") => MethodNodeKind::Decision,
        Some("start") => MethodNodeKind::Start,
        Some("end") => MethodNodeKind::End,
        _ => MethodNodeKind::Step,
    };
    let parent_id = opt_val(extra, "--parent");
    let summary = opt_val(extra, "--summary").unwrap_or_default();
    let commit = mm
        .version_id
        .as_ref()
        .and_then(|v| db.versions.get(v))
        .map_or("HEAD", |v| v.commit.as_str());
    let code_ref = code_option(source_root, extra, commit)?;
    let siblings = mm.nodes.iter().filter(|n| n.parent_id == parent_id).count();
    let x = opt_val(extra, "--x")
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(40.0 + siblings as f32 * 210.0);
    let y = opt_val(extra, "--y")
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(80.0);
    let node_id = format!("mn_{}", new_id(Kind::MethodMap).trim_start_matches("mm_"));
    mm.nodes.push(MethodNode {
        id: node_id.clone(),
        parent_id: parent_id.clone(),
        title: title.to_owned(),
        kind,
        summary,
        origin: ProvenanceOrigin::PaperExplicit,
        source_ref: None,
        code_ref,
        exit_condition: None,
        pos: Pos::new(x, y),
    });
    mm.updated_at = now_ms();
    store.save(&mm).map_err(|e| e.to_string())?;
    print_val(
        &json!({"ok": true, "method_map_id": mm_id, "node_id": node_id, "parent_id": parent_id}),
        as_json,
    );
    Ok(true)
}

pub fn cmd_add_method_edge(
    root: &Path,
    mm_id: &str,
    from_node: &str,
    to_node: &str,
    extra: &[String],
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (db, _) = store.load().map_err(|e| e.to_string())?;
    let mut mm = db
        .method_maps
        .get(mm_id)
        .cloned()
        .ok_or_else(|| format!("找不到方法图：{mm_id}"))?;
    let edge_id = format!("me_{}", new_id(Kind::MethodMap).trim_start_matches("mm_"));
    mm.edges.push(MethodEdge {
        id: edge_id.clone(),
        from: from_node.to_owned(),
        to: to_node.to_owned(),
        label: opt_val(extra, "--label"),
        condition: opt_val(extra, "--condition"),
        is_loop: has_flag(extra, "--loop"),
        exit_condition: opt_val(extra, "--exit"),
        origin: ProvenanceOrigin::PaperExplicit,
    });
    mm.updated_at = now_ms();
    store.save(&mm).map_err(|e| e.to_string())?;
    print_val(&json!({"ok": true, "edge_id": edge_id}), as_json);
    Ok(true)
}

pub fn cmd_map_node(
    root: &Path,
    source_root: &Path,
    mm_id: &str,
    mn_id: &str,
    bl_id: &str,
    mv_id: &str,
    target_spec: &str,
    extra: &[String],
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (db, _) = store.load().map_err(|e| e.to_string())?;
    let mut mm = db
        .method_maps
        .get(mm_id)
        .cloned()
        .ok_or_else(|| format!("找不到方法图：{mm_id}"))?;
    let version = db.versions.get(mv_id).ok_or("找不到要映射的版本")?;
    if version.baseline_id.as_deref() != Some(bl_id)
        || !mm.nodes.iter().any(|node| node.id == mn_id)
    {
        return Err("请核对方法节点、基线与版本的归属".into());
    }
    let target = if let Some(rest) = target_spec.strip_prefix("code:") {
        ImplTarget::Code {
            code_ref: parse_code_ref(source_root, rest, &version.commit)?,
        }
    } else if let Some(rest) = target_spec.strip_prefix("script:") {
        ImplTarget::Script {
            path: relative_source(source_root, rest)?,
            detail: opt_val(extra, "--note").unwrap_or_default(),
        }
    } else {
        if !db
            .snapshot_of_version(mv_id)
            .is_some_and(|s| s.components.iter().any(|c| c.lineage_id == target_spec))
        {
            return Err("所选版本的结构快照中没有该组件".into());
        }
        ImplTarget::Component {
            lineage_id: target_spec.to_owned(),
        }
    };
    let map_id = format!("im_{}", new_id(Kind::MethodMap).trim_start_matches("mm_"));
    mm.mappings.push(ImplMapping {
        id: map_id.clone(),
        node_id: mn_id.to_owned(),
        baseline_id: bl_id.to_owned(),
        version_id: mv_id.to_owned(),
        target,
        note: opt_val(extra, "--note").unwrap_or_default(),
    });
    mm.updated_at = now_ms();
    store.save(&mm).map_err(|e| e.to_string())?;
    print_val(&json!({"ok": true, "mapping_id": map_id}), as_json);
    Ok(true)
}

pub fn cmd_add_experiment(
    root: &Path,
    title: &str,
    extra: &[String],
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (mut db, _) = store.load().map_err(|e| e.to_string())?;
    let purpose_kind = match opt_val(extra, "--kind").as_deref() {
        Some("measure") => ExperimentPurpose::Measure,
        Some("reproduce") => ExperimentPurpose::Reproduce,
        Some("diagnose") => ExperimentPurpose::Diagnose,
        Some("distinguish") => ExperimentPurpose::Distinguish,
        Some("ablation") => ExperimentPurpose::Ablation,
        Some("robustness") => ExperimentPurpose::Robustness,
        _ => ExperimentPurpose::Compare,
    };
    let eid = new_id(Kind::Experiment);
    let exp = Experiment {
        id: eid.clone(),
        seq: db.next_seq(Kind::Experiment),
        kind: ExperimentKind::Comparison,
        title: title.to_owned(),
        purpose: opt_val(extra, "--purpose").unwrap_or_default(),
        purpose_kind,
        design: vec![],
        result: vec![],
        figures: vec![],
        updated_at: now_ms(),
    };
    store.save(&exp).map_err(|e| e.to_string())?;
    db.put(exp);
    let mut linked = 0;
    for hid in opt_vals(extra, "--tests") {
        db.links
            .insert_checked(Link::new(&eid, Role::Tests, hid), Layer::Project)
            .map_err(|e| e.to_string())?;
        linked += 1;
    }
    for vid in opt_vals(extra, "--plans") {
        db.links
            .insert_checked(Link::new(&eid, Role::Plans, vid), Layer::Project)
            .map_err(|e| e.to_string())?;
        linked += 1;
    }
    if linked > 0 {
        store.save_links(&db.links).map_err(|e| e.to_string())?;
    }
    print_val(
        &json!({"ok": true, "experiment_id": eid, "links_added": linked}),
        as_json,
    );
    Ok(true)
}

pub fn cmd_add_verdict(
    root: &Path,
    exp_id: &str,
    hyp_id: &str,
    kind_str: &str,
    evidence_csv: &str,
    extra: &[String],
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (db, _) = store.load().map_err(|e| e.to_string())?;
    let verdict = match kind_str.to_lowercase().as_str() {
        "supports" | "support" => VerdictKind::Supports,
        "weakens" | "weaken" => VerdictKind::Weakens,
        "indistinct" => VerdictKind::Indistinct,
        _ => return Err("verdict 需要 supports|weakens|indistinct".into()),
    };
    let mut evidence = Vec::new();
    for id in evidence_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        rc_core::evidence::include_evidence(&db, &mut evidence, id);
    }
    if evidence.is_empty() {
        return Err("请选择评测、运行、比较、观察或图表".into());
    }
    if opt_val(extra, "--author").is_some_and(|a| a != "human") {
        return Err("假设判定请由研究者确认。".into());
    }
    let explicit = opt_val(extra, "--space").map(std::path::PathBuf::from);
    let shared = registered_space(root, &db, explicit.as_deref())?;
    let pins = rc_core::evidence::challenged_cards(&db, shared.as_ref(), hyp_id);
    let vid = new_id(Kind::Verdict);
    let vd = Verdict {
        id: vid.clone(),
        experiment_id: exp_id.to_owned(),
        hypothesis_id: hyp_id.to_owned(),
        verdict,
        evidence,
        conditions: opt_val(extra, "--conditions").unwrap_or_default(),
        note: opt_val(extra, "--note").unwrap_or_default(),
        author: Author::Human,
        domain_pins: pins,
        created_at: now_ms(),
    };
    check_verdict(&db, &vd)?;
    store.save(&vd).map_err(|e| e.to_string())?;
    print_val(&json!({"ok": true, "verdict_id": vid}), as_json);
    Ok(true)
}

pub fn cmd_add_claim(
    root: &Path,
    statement: &str,
    verdicts_csv: &str,
    extra: &[String],
    as_json: bool,
) -> Result<bool, String> {
    let store = Store::new(root);
    let (mut db, _) = store.load().map_err(|e| e.to_string())?;
    let verdict_ids: Vec<Id> = verdicts_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let cid = new_id(Kind::Claim);
    let claim = Claim {
        figure_ids: vec![],
        id: cid.clone(),
        seq: db.next_seq(Kind::Claim),
        statement: statement.to_owned(),
        scope: opt_val(extra, "--scope").unwrap_or_default(),
        verdict_ids,
        created_at: now_ms(),
    };
    check_claim(&db, &claim)?;
    store.save(&claim).map_err(|e| e.to_string())?;
    db.put(claim);
    for qid in opt_vals(extra, "--answers") {
        db.links
            .insert_checked(Link::new(&cid, Role::Answers, qid), Layer::Project)
            .map_err(|e| e.to_string())?;
        store.save_links(&db.links).map_err(|e| e.to_string())?;
    }
    print_val(&json!({"ok": true, "claim_id": cid}), as_json);
    Ok(true)
}

fn check_verdict(db: &Db, v: &Verdict) -> Result<(), String> {
    let issues = rc_core::validate::verdict_issues(db, v);
    if let Some(issue) = issues.first() {
        return Err(issue.to_string());
    }
    Ok(())
}
fn check_claim(db: &Db, c: &Claim) -> Result<(), String> {
    rc_core::evidence::check_figures(db, c)?;
    if c.statement.trim().is_empty()
        || c.verdict_ids.is_empty()
        || c.verdict_ids.iter().any(|v| !db.verdicts.contains_key(v))
    {
        return Err("请填写结论并引用有效的判定".into());
    }
    Ok(())
}
