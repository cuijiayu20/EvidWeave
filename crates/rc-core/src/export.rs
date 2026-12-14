//! M3 · 研究输出（设计.md §10）：
//! - Markdown 组会周报（含结论、适用范围、反证、待排除竞争解释、决策日志与下一步）
//! - Markdown / LaTeX 论文结果表（严格对齐 eval_id，区分完整实现与消融变体，标注现实约束越界，保留原始 LaTeX 判据公式）
//! - 证据附录（每条结论逐级追到人工判定、eval_id、Run、ModelVersion、Baseline、CodeRef 与当时引用的领域卡摘录）

use crate::derive::{
    baseline_of_version, capability_diagnostics, evidence_to_run, experiment_status,
    hypothesis_baseline_coverage, unexcluded_competing_hypotheses,
};
use crate::evolution::{EvidenceRole, RecordPin, Revision, RevisionAction, SourcePin};
use crate::model::{
    CardRole, Claim, Criterion, Decision, ModelKind, Verdict, VerdictKind, FIVE_QUESTIONS,
};
use crate::store::{Db, StoreError};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ExportBundle {
    pub weekly_md: PathBuf,
    pub paper_md: PathBuf,
    pub paper_tex: PathBuf,
    pub appendix_md: PathBuf,
}

// The threshold for MaxDrop applies to the drop relative to its own baseline.
fn constraint_measure(check: &crate::derive::ConstraintCheck) -> f64 {
    if check.criterion.direction == crate::ThresholdDir::MaxDrop {
        check
            .eval
            .delta
            .expect("a violated max-drop criterion has a matched control")
    } else {
        check.eval.value
    }
}

struct ClaimReview<'a> {
    claim: &'a Claim,
    revision: Option<&'a Revision>,
    pin: Option<&'a RecordPin>,
    status: &'static str,
    current: bool,
}

impl<'a> ClaimReview<'a> {
    fn text(&self) -> &str {
        self.pin.map_or(&self.claim.statement, |p| &p.text)
    }

    fn scope(&self) -> &str {
        self.pin.map_or(&self.claim.scope, |p| &p.scope)
    }

    // A correction can be the first time a legacy claim was captured.
    // Keep the verdict text and evidence in the order reviewed at that time.
    fn verdicts(&self, db: &'a Db) -> Vec<&'a Verdict> {
        if let Some(pin) = self.pin {
            pin.evidence.iter().filter_map(|(_, source)| match source {
                SourcePin::Verdict(v) => Some(v),
                _ => None,
            }).collect()
        } else {
            self.claim.verdict_ids.iter().filter_map(|id| db.verdicts.get(id)).collect()
        }
    }

    fn write_revision(&self, out: &mut String, db: &Db, technical: bool) {
        if let Some(r) = self.revision {
            if let Some(old) = &r.previous {
                out.push_str(&format!("- {}，原文为「{}」\n", r.action.label(), old.text));
            }
            if !r.reason.trim().is_empty() {
                out.push_str(&format!("- 理由 · {}\n", r.reason));
            }
        }
        let Some(pin) = self.pin else { return };
        for (role, source) in &pin.evidence {
            let mut description = match source {
                SourcePin::Verdict(_) if *role == EvidenceRole::Context => continue,
                SourcePin::Verdict(v) => {
                    let name = db.experiments.get(&v.experiment_id)
                        .map_or("未命名实验", |e| e.title.as_str());
                    format!("实验「{name}」的判定（{}）{}", v.verdict.label(), v.note)
                }
                SourcePin::Observation(o) => {
                    let mut text = format!("观察「{}」", o.text);
                    if !o.source.is_empty() { text.push_str(&format!("，见{}", o.source)); }
                    if !o.conditions.is_empty() { text.push_str(&format!("（{}）", o.conditions)); }
                    text
                }
                SourcePin::Comparison(c) => format!("比较「{}」 {}", c.title, c.coverage),
            };
            if technical {
                description.push_str(&format!(" `{}`", source.id()));
            }
            for id in source.evidence() {
                if let Some((_, ev)) = db.find_eval(id) {
                    match ev.metric.as_str() {
                        "latency_ms" => description.push_str(&format!(" · 延迟 {} 毫秒", ev.value)),
                        "recall@5" => description.push_str(&format!(" · 前五项召回率 {}", ev.value)),
                        metric => description.push_str(&format!(" · {metric} {}", ev.value)),
                    }
                    if technical { description.push_str(&format!("（{}）", ev.protocol)); }
                } else if let Some(c) = db.comparisons.get(id) {
                    description.push_str(&format!(" · 比较「{}」", c.title));
                } else if let Some(run) = db.runs.get(id) {
                    description.push_str(&format!(" · 随机种子为 {} 的运行", run.seed));
                }
                if technical { description.push_str(&format!(" `{id}`")); }
            }
            out.push_str(&format!("- **{}** · {description}\n", role.label()));
        }
    }
}

fn claim_reviews(db: &Db) -> Vec<ClaimReview<'_>> {
    use RevisionAction::{Challenge, Correct, Supplement};
    let mut claims = db.claims.values().collect::<Vec<_>>();
    claims.sort_by_key(|c| c.seq);
    let revisions = db.revisions.values()
        .filter(|r| r.action.is_claim() && db.claims.contains_key(&r.current.id))
        .collect::<Vec<_>>();
    claims.into_iter().map(|claim| {
        let revision = revisions.iter().copied().find(|r| r.current.id == claim.id);
        let later = revisions.iter().copied()
            .filter(|r| r.previous.as_ref().is_some_and(|p| p.id == claim.id));
        let pin = revision.map(|r| &r.current).or_else(|| {
            later.clone().min_by_key(|r| r.recorded_at).and_then(|r| r.previous.as_ref())
        });
        let has = |action| later.clone().any(|r| r.action == action);
        let (status, current) = match revision.map(|r| r.action) {
            _ if has(Correct) => ("修订前", false),
            Some(Challenge) => ("质疑记录", false),
            Some(Supplement) => ("补充记录", false),
            _ if has(Challenge) && has(Supplement) => ("当前结论，已有质疑和补充", true),
            _ if has(Challenge) => ("当前结论，已有质疑", true),
            _ if has(Supplement) => ("当前结论，已有补充", true),
            _ => ("当前结论", true),
        };
        ClaimReview { claim, revision, pin, status, current }
    }).collect()
}

/// 生成 Markdown 组会周报。
pub fn export_weekly_report_md(db: &Db, space_db: Option<&Db>) -> String {
    let now = crate::now_ms();
    const DAY: i64 = 86_400_000;
    let day = now.div_euclid(DAY);
    let start = (day - (day + 3).rem_euclid(7)) * DAY;
    let this_week = |t: i64| (start..=now).contains(&t);
    let proj_name = db
        .project
        .as_ref()
        .map(|p| p.name.as_str())
        .unwrap_or("未命名项目");
    let mut out = String::new();
    out.push_str(&format!("# 组会周报 · {proj_name}\n\n"));

    out.push_str("## 1. 本周新增记录（周一 00:00 UTC 起）\n\n");
    out.push_str(&format!(
        "- 基线数：{} · 版本数：{} · 运行（Run）：{} · 实验：{} · 人工判定：{} · 结论：{} · 决策记录：{}\n\n",
        db.baselines.values().filter(|x|this_week(x.created_at)).count(),
        db.versions.values().filter(|x|this_week(x.created_at)).count(),
        db.runs.values().filter(|x|this_week(x.started_at)).count(),
        db.experiments.values().filter(|x|this_week(x.updated_at)).count(),
        db.verdicts.values().filter(|x|this_week(x.created_at)).count(),
        db.claims.values().filter(|x|this_week(x.created_at)).count(),
        db.decisions.values().filter(|x|this_week(x.created_at)).count()
    ));

    out.push_str("## 2. 结论与修订\n\n### 当前结论\n\n");
    let reviews = claim_reviews(db);
    if !reviews.iter().any(|r| r.current) {
        out.push_str("_暂无正式结论。_\n\n");
    }
    for r in reviews.iter().filter(|r| r.current) {
        out.push_str(&format!("- **{}** · {}\n", r.status, r.text()));
        if !r.scope().is_empty() {
            out.push_str(&format!("  - 适用范围与代价 · {}\n", r.scope()));
        }
        let verdicts = r.verdicts(db);
        let runs = verdicts.iter().flat_map(|v| &v.evidence)
            .filter_map(|id| evidence_to_run(db, id))
            .map(|r| &r.id).collect::<std::collections::BTreeSet<_>>();
        out.push_str(&format!("  - 依据 {} 条人工判定，涉及 {} 次运行。\n", verdicts.len(), runs.len()));
        for v in verdicts {
            let name = db.experiments.get(&v.experiment_id)
                .map_or("未命名实验", |e| e.title.as_str());
            out.push_str(&format!("  - 实验「{name}」的判定为{}。{}", v.verdict.label(), v.note));
            if !v.conditions.is_empty() {
                out.push_str(&format!("（{}）", v.conditions));
            }
            out.push('\n');
        }
        out.push('\n');
    }
    if reviews.iter().any(|r| r.revision.is_some()) {
        out.push_str("### 结论审阅记录\n\n仅明确修正的结论转入历史。质疑与补充保留原结论。\n\n");
        for r in &reviews {
            out.push_str(&format!("#### {} · {}\n\n", r.status, r.text()));
            if !r.current && !r.scope().is_empty() {
                out.push_str(&format!("- 适用范围与代价 · {}\n", r.scope()));
            }
            r.write_revision(&mut out, db, false);
            out.push('\n');
        }
    }

    // 反证、约束越界与未排除竞争解释
    out.push_str("## 3. 反证、现实约束越界与未排除竞争解释\n\n");
    let mut weak_verdicts: Vec<&Verdict> = db
        .verdicts
        .values()
        .filter(|v| matches!(v.verdict, VerdictKind::Weakens | VerdictKind::Indistinct))
        .collect();
    weak_verdicts.sort_by_key(|v| v.created_at);
    for v in &weak_verdicts {
        let h_lbl = db
            .hypotheses
            .get(&v.hypothesis_id)
            .map(|h| format!("H{} {}", h.seq, h.statement))
            .unwrap_or_else(|| v.hypothesis_id.clone());
        out.push_str(&format!(
            "- **[{}]** `{}` → {}：{}（证据：{}）\n",
            v.verdict.label(),
            v.id,
            h_lbl,
            v.note,
            v.evidence.join(", ")
        ));
    }
    let im = db.model_of_kind(ModelKind::Ideal).map(|m| m.id.as_str());
    for c in db.cards.values().filter(|c| {
        c.parent_id.is_some()
            && Some(c.model_id.as_str()) == im
            && c.role == Some(CardRole::Capability)
    }) {
        if let Some(diag) = capability_diagnostics(db, space_db, &c.id) {
            for cc in diag.constraint_checks.iter().filter(|x| x.violated) {
                out.push_str(&format!(
                    "- **[约束越界]** 能力「{}」关联约束「{}」：{} (`{}`) 实测 `{:.2}`，要求 `{}{:.2}`（`{}`）\n",
                    c.title,
                    cc.constraint_title,
                    cc.eval.baseline_name,
                    cc.eval.version_id,
                    constraint_measure(&cc),
                    cc.criterion.direction.symbol(),
                    cc.criterion.target,
                    cc.eval.eval_id
                ));
            }
        }
    }
    for q in db.questions.values() {
        let unexcl = unexcluded_competing_hypotheses(db, &q.id);
        if !unexcl.is_empty() {
            let names = unexcl
                .iter()
                .map(|h| format!("H{} ({})", h.seq, h.statement))
                .collect::<Vec<_>>()
                .join("；");
            out.push_str(&format!(
                "- **[未排除竞争解释]** Q{} {}：仍需核对适用范围 {names}\n",
                q.seq, q.title
            ));
        }
    }
    out.push('\n');

    // 假设按基线验证覆盖
    out.push_str("## 4. 假设 × 基线验证状态\n\n");
    let mut hyps: Vec<_> = db.hypotheses.values().collect();
    hyps.sort_by_key(|h| h.seq);
    for h in hyps {
        let cov = hypothesis_baseline_coverage(db, &h.id);
        let cov_str = cov
            .iter()
            .map(|c| c.status.label(&c.baseline_name))
            .collect::<Vec<_>>()
            .join("；");
        out.push_str(&format!(
            "- **H{}**（{}）：{} —— {}\n",
            h.seq,
            h.kind.label(),
            h.statement,
            cov_str
        ));
    }
    out.push('\n');

    // 实验进展
    out.push_str("## 5. 本周更新的实验\n\n");
    let mut exps: Vec<_> = db
        .experiments
        .values()
        .filter(|e| this_week(e.updated_at))
        .collect();
    exps.sort_by_key(|e| e.seq);
    for e in exps {
        out.push_str(&format!(
            "- **E{}** `{}`（{} · {}）：{}\n",
            e.seq,
            e.title,
            e.purpose_kind.label(),
            experiment_status(db, &e.id).label(),
            e.purpose
        ));
    }
    out.push('\n');

    // 决策日志
    out.push_str("## 6. 研究决策日志\n\n");
    let mut decs: Vec<&Decision> = db
        .decisions
        .values()
        .filter(|d| this_week(d.created_at))
        .collect();
    decs.sort_by_key(|d| d.created_at);
    if decs.is_empty() {
        out.push_str("_本周暂无新增决策记录。_\n\n");
    } else {
        for d in decs {
            let rej = if d.rejected.is_empty() {
                "无".into()
            } else {
                d.rejected.join("、")
            };
            out.push_str(&format!(
                "- **`{}` 选择**：{}｜**放弃**：{}｜**理由**：{}\n",
                d.id, d.chose, rej, d.reason
            ));
        }
        out.push('\n');
    }

    out.push_str("## 本周新增问题与计划\n\n");
    for q in db.questions.values().filter(|q| this_week(q.created_at)) {
        out.push_str(&format!("- Q{} {}\n", q.seq, q.title));
    }
    for v in db.versions.values().filter(|v| this_week(v.created_at)) {
        for plan in &v.planned_changes {
            out.push_str(&format!("- {}：{}\n", v.id, plan.description));
        }
    }
    // 研究判据与公式（原样保留 LaTeX 源码）
    if !db.criteria.is_empty() {
        out.push_str("## 7. 关键判据与数学表达式\n\n");
        let mut crits: Vec<&Criterion> = db.criteria.values().collect();
        crits.sort_by_key(|c| c.created_at);
        for c in crits {
            out.push_str(&format!("### {}\n", c.title));
            if !c.phenomenon_layer.is_empty() {
                out.push_str(&format!("- 现象层：{}\n", c.phenomenon_layer));
            }
            if !c.math_layer.is_empty() {
                out.push_str(&format!("- 数学关系层：\n\n$$\n{}\n$$\n\n", c.math_layer));
            }
            if !c.abstract_layer.is_empty() {
                out.push_str(&format!("- 抽象表述层：{}\n", c.abstract_layer));
            }
            out.push('\n');
        }
    }

    out
}

#[derive(Debug)]
struct ResultRow<'a> {
    baseline: &'a str,
    version: &'a str,
    roles: String,
    commit: &'a str,
    run: &'a crate::Run,
    eval: &'a crate::EvalRecord,
}

fn collect_result_rows(db: &Db) -> Vec<ResultRow<'_>> {
    let mut rows = Vec::new();
    for run in db.runs.values() {
        let version = db.versions.get(&run.version_id);
        let baseline =
            baseline_of_version(db, &run.version_id).map_or("未归属基线", |b| b.name.as_str());
        let roles = crate::derive::version_solution_roles(db, &run.version_id);
        for eval in &run.evals {
            rows.push(ResultRow {
                baseline,
                version: version
                    .and_then(|v| v.label.as_deref())
                    .unwrap_or(&run.version_id),
                roles: roles.clone(),
                commit: version.map_or("", |v| v.commit.as_str()),
                run,
                eval,
            });
        }
    }
    rows.sort_by_key(|r| {
        (
            r.baseline,
            &r.run.version_id,
            &r.run.id,
            &r.eval.slice_id,
            r.eval.slice_version,
            &r.eval.metric,
            &r.eval.eval_id,
        )
    });
    rows
}

fn md_cell(s: &str) -> String {
    s.replace('|', r"\|").replace(['\r', '\n'], " ")
}

fn card_formula_blocks(db: &Db) -> impl Iterator<Item = (&crate::Card, &crate::Block)> {
    db.cards.values().flat_map(|card| {
        card.body
            .iter()
            .filter(|b| b.text.contains('$'))
            .map(move |block| (card, block))
    })
}

fn literal_md(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}\n{text}\n{fence}")
}

pub fn export_paper_table_md(db: &Db, _space_db: Option<&Db>) -> String {
    let name = db.project.as_ref().map_or("未命名项目", |p| &p.name);
    let mut out=format!("# 论文实验结果表 · {name}\n\n| 基线 | 版本 | 实现角色 | 切片 (版本) | 指标 | 实测值 | eval_id | Run | Seed | Commit | 数据集 (版本) | 指标口径 | 样本数 | 评测脚本 | 补跑范围 |\n|---|---|---|---|---|---:|---|---|---:|---|---|---|---:|---|---|\n");
    for r in collect_result_rows(db) {
        let e = r.eval;
        out.push_str(&format!("| {} | {} (`{}`) | {} | `{}` v{} | `{}` | {:.4} | `{}` | `{}` | {} | `{}` | {} ({}) | {} | {} | {} | {} |\n",
            md_cell(r.baseline),md_cell(r.version),md_cell(&r.run.version_id),md_cell(&r.roles),md_cell(&e.slice_id),e.slice_version,md_cell(&e.metric),e.value,
            md_cell(&e.eval_id),md_cell(&r.run.id),r.run.seed,md_cell(r.commit),md_cell(&e.dataset_id),md_cell(&e.dataset_version),md_cell(&e.protocol),
            e.sample_count,md_cell(&e.eval_script_version),md_cell(r.run.rerun_scope.as_deref().unwrap_or("—"))));
    }
    if !db.criteria.is_empty() {
        out.push_str("\n## 形式化判据与公式（原始 LaTeX 源码）\n\n");
        for c in db.criteria.values() {
            out.push_str(&format!("### {} (`{}`)\n", c.title, c.id));
            if !c.math_layer.is_empty() {
                out.push_str(&format!("$$\n{}\n$$\n\n", c.math_layer));
            }
            if !c.applicable_conditions.is_empty() {
                out.push_str(&format!("- 适用条件：{}\n", c.applicable_conditions));
            }
        }
    }
    for c in db.claims.values().filter(|c| !c.figure_ids.is_empty()) {
        out.push_str(&format!("\n### 结论附图 · {}\n\n", md_cell(&c.statement)));
        for e in db.experiments.values() {
            for f in e.figures.iter().filter(|f| c.figure_ids.contains(&f.id)) {
                out.push_str(&format!(
                    "- {} · {} · {}\n",
                    md_cell(&e.title),
                    md_cell(&f.title),
                    md_cell(&f.path)
                ));
            }
        }
    }
    let mut last_card = None;
    for (card, block) in card_formula_blocks(db) {
        if last_card != Some(&card.id) {
            out.push_str(&format!("\n### {} (`{}`)\n\n", card.title, card.id));
            last_card = Some(&card.id);
        }
        if block.kind == crate::BlockKind::Code {
            out.push_str(&literal_md(&block.text));
        } else {
            out.push_str(&block.text);
        }
        out.push_str("\n\n");
    }
    out
}

fn tex_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str(r"\textbackslash{}"),
            '~' => out.push_str(r"\textasciitilde{}"),
            '^' => out.push_str(r"\textasciicircum{}"),
            '_' | '%' | '&' | '#' | '{' | '}' | '$' => {
                out.push('\\');
                out.push(c);
            }
            '\n' | '\r' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

/// Check the small math subset accepted by the offline preview before placing it
/// inside an equation. Unfinished or unfamiliar source remains editable as text.
fn complete_math(source: &str) -> bool {
    fn argument(rest: &str) -> Option<&str> {
        let s = rest.trim_start();
        let first = s.chars().next()?;
        match first {
            '{' => {
                let mut depth = 0usize;
                let mut escaped = false;
                for (i, c) in s.char_indices() {
                    if escaped {
                        escaped = false;
                        continue;
                    }
                    match c {
                        '\\' => escaped = true,
                        '{' => depth += 1,
                        '}' => {
                            depth = depth.checked_sub(1)?;
                            if depth == 0 {
                                return Some(&s[i + 1..]);
                            }
                        }
                        _ => {}
                    }
                }
                None
            }
            '\\' => {
                let after = &s[1..];
                let n = after.bytes().take_while(u8::is_ascii_alphabetic).count();
                let width = if n > 0 {
                    n
                } else {
                    after.chars().next()?.len_utf8()
                };
                Some(&after[width..])
            }
            '}' | '_' | '^' | '$' => None,
            c => Some(&s[c.len_utf8()..]),
        }
    }
    let mut depth = 0usize;
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '{' => depth += 1,
            '}' => {
                let Some(next) = depth.checked_sub(1) else {
                    return false;
                };
                depth = next;
            }
            '_' | '^' if argument(rest).is_none() => return false,
            '$' | '%' | '&' | '#' => return false,
            '\\' => {
                let n = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
                if n == 0 {
                    let Some(literal) = rest.chars().next() else {
                        return false;
                    };
                    rest = &rest[literal.len_utf8()..];
                    continue;
                }
                let (command, after) = rest.split_at(n);
                let arity = match command {
                    "frac" | "tfrac" | "dfrac" | "binom" => 2,
                    "sqrt" | "mathrm" | "mathbf" | "mathit" | "mathcal" | "text"
                    | "operatorname" | "hat" | "bar" | "overline" | "vec" => 1,
                    "sum" | "prod" | "int" | "infty" | "times" | "cdot" | "pm" | "ldots"
                    | "dots" | "le" | "leq" | "ge" | "geq" | "neq" | "approx" | "propto" | "in"
                    | "notin" | "to" | "rightarrow" | "partial" | "nabla" | "log" | "ln"
                    | "exp" | "sin" | "cos" | "max" | "min" | "lim" | "quad" | "qquad"
                    | "alpha" | "beta" | "gamma" | "delta" | "epsilon" | "varepsilon" | "zeta"
                    | "eta" | "theta" | "vartheta" | "iota" | "kappa" | "lambda" | "mu" | "nu"
                    | "xi" | "pi" | "varpi" | "rho" | "sigma" | "tau" | "upsilon" | "phi"
                    | "varphi" | "chi" | "psi" | "omega" | "Gamma" | "Delta" | "Theta"
                    | "Lambda" | "Xi" | "Pi" | "Sigma" | "Upsilon" | "Phi" | "Psi" | "Omega" => 0,
                    _ => return false,
                };
                let mut args = after;
                for _ in 0..arity {
                    let Some(next) = argument(args) else {
                        return false;
                    };
                    args = next;
                }
                rest = after;
            }
            _ => {}
        }
    }
    depth == 0
}

fn literal_tex(text: &str) -> String {
    format!("\\begin{{verbatim}}\n{text}\n\\end{{verbatim}}\n")
}

/// Preserve raw mathematical source while escaping prose around matched delimiters.
fn tex_body(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('$') {
        out.push_str(&tex_escape(&rest[..start]));
        let math = &rest[start..];
        let delimiter = if math.starts_with("$$") { "$$" } else { "$" };
        let after = &math[delimiter.len()..];
        if let Some(end) = after.find(delimiter) {
            if !complete_math(&after[..end]) {
                return literal_tex(text);
            }
            let n = delimiter.len() * 2 + end;
            out.push_str(&math[..n]);
            rest = &math[n..];
        } else {
            return literal_tex(text);
        }
    }
    out.push_str(&tex_escape(rest));
    out
}

pub fn export_paper_table_latex(db: &Db, _space_db: Option<&Db>) -> String {
    let rows = collect_result_rows(db);
    let mut out =
        String::from("% Generated by EvidWeave\n% Requires booktabs. Use amsmath for mathematical expressions. One row per eval_id.\n");
    out.push_str("\\begin{table}[t]\n\\centering\n\\caption{Main Results and Ablations}\n\\begin{tabular}{lllllr}\n\\toprule\nBaseline & Version & Role & Slice & Metric & Value \\\\\n\\midrule\n");
    for r in &rows {
        let e = r.eval;
        out.push_str(&format!(
            "{} & {} & {} & {} (v{}) & {} & {:.4} \\\\ % {}\n",
            tex_escape(r.baseline),
            tex_escape(r.version),
            tex_escape(&r.roles),
            tex_escape(&e.slice_id),
            e.slice_version,
            tex_escape(&e.metric),
            e.value,
            e.eval_id.replace(['\r', '\n'], " ")
        ));
    }
    out.push_str("\\bottomrule\n\\end{tabular}\n\\end{table}\n");
    if !rows.is_empty() {
        out.push_str("\n\\begin{description}\n");
    }
    for r in &rows {
        let e = r.eval;
        let info=format!("Run {} · version {} · seed {} · commit {} · dataset {} ({}) · {} · n={} · script {} · scope {}",
            r.run.id,r.run.version_id,r.run.seed,r.commit,e.dataset_id,e.dataset_version,e.protocol,e.sample_count,e.eval_script_version,r.run.rerun_scope.as_deref().unwrap_or("—"));
        out.push_str(&format!(
            "\\item[{{{}}}] {}\n",
            tex_escape(&e.eval_id),
            tex_escape(&info)
        ));
    }
    if !rows.is_empty() {
        out.push_str("\\end{description}\n");
    }
    for c in db.criteria.values().filter(|c| !c.math_layer.is_empty()) {
        out.push_str(&format!("\n% {}\n", c.id.replace(['\r', '\n'], " ")));
        if complete_math(&c.math_layer) {
            out.push_str(&format!(
                "\\begin{{equation}}\n{}\n\\end{{equation}}\n",
                c.math_layer
            ));
        } else {
            out.push_str(&literal_tex(&c.math_layer));
        }
    }
    let mut last_card = None;
    for (card, block) in card_formula_blocks(db) {
        if last_card != Some(&card.id) {
            out.push_str(&format!("\n\\paragraph{{{}}}\n", tex_escape(&card.title)));
            last_card = Some(&card.id);
        }
        if block.kind == crate::BlockKind::Code {
            out.push_str(&format!(
                "\\begin{{verbatim}}\n{}\n\\end{{verbatim}}\n",
                block.text
            ));
        } else {
            out.push_str(&tex_body(&block.text));
            out.push_str("\n\n");
        }
    }
    out
}

fn other_evidence(db: &Db, verdict: &Verdict, id: &str) -> String {
    if let Some(o) = db.observations.get(id) {
        return format!(
            "- 观察 {} · {} · {}\n  - 适用条件 {} · 来源 {}\n",
            id,
            o.text,
            o.summary(),
            o.conditions,
            o.evidence.join("、")
        );
    }
    if let Some(c) = db.comparisons.get(id) {
        let a = c.analyze(db);
        let result = match a.delta {
            Some(delta) => format!("{delta:+.4} {}", a.delta_unit),
            None => format!("不可直接比较，{}", a.issues.join("、")),
        };
        return format!(
            "- 比较 {id} · {}\n  - 参照组 {} → 比较组 {}\n  - 共同样本范围 {} · {}\n  - 同时变化的条件 {}\n",
            c.title, c.left.join("、"), c.right.join("、"), c.coverage, result,
            if a.changes.is_empty() { "未记录".to_owned() } else { a.changes.join("、") }
        );
    }
    if let Some(run) = db.runs.get(id) {
        let version = db.versions.get(&run.version_id);
        let baseline =
            baseline_of_version(db, &run.version_id).map_or("未归属", |b| b.name.as_str());
        let mut text = format!(
            "- Run 证据 `{}` (seed={}) → Version `{}` (commit=`{}`) → Baseline {}\n",
            run.id,
            run.seed,
            run.version_id,
            version.map_or("未注明", |v| v.commit.as_str()),
            baseline
        );
        if let Some(s) = db.snapshot_of_version(&run.version_id) {
            for c in s.components.iter().filter_map(|c| c.code_ref.as_ref()) {
                text.push_str(&format!(
                    "  - `{}:{}` (`{}` @ `{}`)\n",
                    c.file, c.line, c.symbol, c.commit
                ));
            }
        }
        return text;
    }
    if let Some(figure) = db
        .experiments
        .get(&verdict.experiment_id)
        .and_then(|e| e.figures.iter().find(|f| f.id == id))
    {
        return format!(
            "- 图表证据 `{}` · {} · `{}`\n",
            figure.id, figure.title, figure.path
        );
    }
    format!("- 无法定位证据 `{id}`\n")
}

/// 生成完整可反查的证据附录：Claim → Verdict → eval_id → Run → Version → Baseline → CodeRef + DomainCardPin + 五问自检。
pub fn export_evidence_appendix_md(db: &Db, space_db: Option<&Db>) -> String {
    let proj_name = db
        .project
        .as_ref()
        .map(|p| p.name.as_str())
        .unwrap_or("未命名项目");
    let mut out = String::new();
    out.push_str(&format!("# 证据可追溯附录 · {proj_name}\n\n"));

    for r in claim_reviews(db) {
        out.push_str(&format!("## {} · {}\n\n", r.status, r.text()));
        out.push_str(&format!("- 结论索引 `{}`\n", r.claim.id));
        r.write_revision(&mut out, db, true);
        out.push_str(&format!(
            "- **适用范围与代价**：{}\n\n",
            if r.scope().is_empty() { "未注明" } else { r.scope() }
        ));
        for v in r.verdicts(db) {
            let exp_title = db
                .experiments
                .get(&v.experiment_id)
                .map(|e| format!("E{} {}", e.seq, e.title))
                .unwrap_or_else(|| v.experiment_id.clone());
            out.push_str(&format!(
                "### 人工判定 `{}`（{} · 作者：人）\n",
                v.id,
                v.verdict.label()
            ));
            out.push_str(&format!(
                "- 所属实验：`{}` ({exp_title})\n",
                v.experiment_id
            ));
            out.push_str(&format!("- 对应假设：`{}`\n", v.hypothesis_id));
            if !v.conditions.is_empty() {
                out.push_str(&format!("- 成立条件：{}\n", v.conditions));
            }
            if !v.note.is_empty() {
                out.push_str(&format!("- 判定理由：{}\n", v.note));
            }
            for pin in &v.domain_pins {
                out.push_str(&format!(
                    "- 引用领域卡摘录：`{}` r{}（{}）— {}\n",
                    pin.card_id, pin.rev, pin.title, pin.excerpt
                ));
                if let Some(scope) = &pin.failure_conditions {
                    out.push_str(&format!("  - 研究者判定该假设失效的条件为 {scope}\n"));
                }
            }
            for ev in &v.evidence {
                if let Some((run, er)) = db.find_eval(ev) {
                    let ver = db.versions.get(&run.version_id);
                    let bl = baseline_of_version(db, &run.version_id)
                        .map(|b| format!("{} (`{}`)", b.name, b.id))
                        .unwrap_or_else(|| "未归属基线".into());
                    let commit = ver.map(|x| x.commit.as_str()).unwrap_or("unknown");
                    let fp = ver.map(|x| x.fingerprint.as_str()).unwrap_or("");
                    out.push_str(&format!(
                        "- 证据 `{}` → Run `{}` (seed={}) → Version `{}` (commit=`{}`, fp=`{}`) → Baseline {bl}\n  - 切片：`{}` v{}｜指标：`{} = {:.4}`｜样本数：{}\n",
                        er.eval_id,
                        run.id,
                        run.seed,
                        run.version_id,
                        commit,
                        fp,
                        er.slice_id,
                        er.slice_version,
                        er.metric,
                        er.value,
                        er.sample_count
                    ));
                    out.push_str(&format!(
                        "  - 数据集 `{}` ({})；协议 `{}`；评分脚本 `{}`\n",
                        er.dataset_id, er.dataset_version, er.protocol, er.eval_script_version
                    ));
                    for trace in db.traces.values().filter(|t| t.run_id == run.id) {
                        out.push_str(&format!(
                            "  - 同一 Run 的 Trace `{}`：样本 `{}`，目标 `{}`，图 `{}`\n",
                            trace.id, trace.sample_key, trace.target, trace.graph_id
                        ));
                    }
                    // 列出该版本快照中的代码定位
                    if let Some(snap) = db.snapshot_of_version(&run.version_id) {
                        for comp in &snap.components {
                            if let Some(cr) = &comp.code_ref {
                                out.push_str(&format!(
                                    "  - 代码组件 `{}` ({})：`{}:{}` (`{}` @ `{}`)\n",
                                    comp.lineage_id,
                                    comp.title,
                                    cr.file,
                                    cr.line,
                                    cr.symbol,
                                    cr.commit
                                ));
                            }
                        }
                    }
                } else {
                    out.push_str(&other_evidence(db, v, ev));
                }
            }
            out.push('\n');
        }
    }

    // 反证汇总
    let counter: Vec<&Verdict> = db
        .verdicts
        .values()
        .filter(|v| matches!(v.verdict, VerdictKind::Weakens | VerdictKind::Indistinct))
        .collect();
    if !counter.is_empty() {
        out.push_str("## 反证与削弱记录\n\n");
        for v in counter {
            out.push_str(&format!(
                "- `{}` [{}]（实验 `{}` / 假设 `{}`）：{}｜证据：{}\n",
                v.id,
                v.verdict.label(),
                v.experiment_id,
                v.hypothesis_id,
                v.note,
                v.evidence.join(", ")
            ));
        }
        out.push('\n');
    }

    // 五问贡献自检
    out.push_str("## 贡献五问自检\n\n");
    for (idx, q) in FIVE_QUESTIONS.iter().enumerate() {
        let ans = &db.contribution_doc.answers[idx];
        out.push_str(&format!("**{q}**\n\n"));
        if ans.text.trim().is_empty() {
            out.push_str("_未填写_\n\n");
        } else {
            out.push_str(&format!("{}\n\n", ans.text.trim()));
        }
    }

    // 约束核查附录
    let im = db.model_of_kind(ModelKind::Ideal).map(|m| m.id.as_str());
    let mut violations = Vec::new();
    for c in db.cards.values().filter(|c| {
        c.parent_id.is_some()
            && Some(c.model_id.as_str()) == im
            && c.role == Some(CardRole::Capability)
    }) {
        if let Some(diag) = capability_diagnostics(db, space_db, &c.id) {
            for cc in diag.constraint_checks.into_iter().filter(|x| x.violated) {
                violations.push(format!(
                    "- 能力「{}」约束「{}」越界：{} (`{}`) `{:.2}` vs `{}{:.2}` (`{}`)",
                    c.title,
                    cc.constraint_title,
                    cc.eval.baseline_name,
                    cc.eval.version_id,
                    constraint_measure(&cc),
                    cc.criterion.direction.symbol(),
                    cc.criterion.target,
                    cc.eval.eval_id
                ));
            }
        }
    }
    if !violations.is_empty() {
        out.push_str("## 现实约束退化越界清单\n\n");
        for line in violations {
            out.push_str(&format!("{line}\n"));
        }
    }

    out
}

/// 一次性导出周报、Markdown 论文表、LaTeX 论文表及证据附录到指定目录。
pub fn write_all_exports(
    db: &Db,
    space_db: Option<&Db>,
    out_dir: &Path,
) -> Result<ExportBundle, StoreError> {
    for source in std::iter::once(db).chain(space_db) {
        if let Some(error) = crate::validate::validate(source)
            .into_iter()
            .find(|i| i.level == crate::Level::Error)
        {
            return Err(StoreError::Invalid(format!("证据校验失败：{error}")));
        }
    }
    fs::create_dir_all(out_dir).map_err(|e| StoreError::Io {
        path: out_dir.to_path_buf(),
        source: e,
    })?;
    let weekly_md = out_dir.join("weekly_report.md");
    let paper_md = out_dir.join("paper_table.md");
    let paper_tex = out_dir.join("paper_table.tex");
    let appendix_md = out_dir.join("evidence_appendix.md");

    let write = |p: &PathBuf, content: String| -> Result<(), StoreError> {
        fs::write(p, content).map_err(|e| StoreError::Io {
            path: p.clone(),
            source: e,
        })
    };
    write(&weekly_md, export_weekly_report_md(db, space_db))?;
    write(&paper_md, export_paper_table_md(db, space_db))?;
    write(&paper_tex, export_paper_table_latex(db, space_db))?;
    write(&appendix_md, export_evidence_appendix_md(db, space_db))?;

    Ok(ExportBundle {
        weekly_md,
        paper_md,
        paper_tex,
        appendix_md,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testutil::tmpdir, workspace, Store};

    #[test]
    fn exports_match_eval_id_values_preserve_raw_latex_and_trace_evidence() {
        let dir = tmpdir("m3-export");
        let (space, _) = Store::init_space(dir.join("space"), "空间").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let (space_db, _) = space.load().unwrap();

        // 在判据中写入验收指定公式并落盘重开
        let mut crit = db.criteria["crit_1"].clone();
        crit.math_layer = r"\frac{1}{N}\sum_{i=1}^{N} x_i".into();
        store.save(&crit).unwrap();
        db.put(crit);
        let (reopened, issues) = store.load().unwrap();
        assert!(issues.is_empty());
        assert_eq!(
            reopened.criteria["crit_1"].math_layer,
            r"\frac{1}{N}\sum_{i=1}^{N} x_i"
        );

        let out_dir = dir.join("exports");
        let bundle = write_all_exports(&reopened, Some(&space_db), &out_dir).unwrap();
        let weekly = fs::read_to_string(&bundle.weekly_md).unwrap();
        let pmd = fs::read_to_string(&bundle.paper_md).unwrap();
        let ptex = fs::read_to_string(&bundle.paper_tex).unwrap();
        let app = fs::read_to_string(&bundle.appendix_md).unwrap();

        // 核对数值与 eval_id 严格一致
        assert!(pmd.contains("eval_a2_v1") && pmd.contains("0.8800"));
        assert!(pmd.contains("eval_b1_v1") && pmd.contains("0.8600"));
        assert!(ptex.contains("0.8800") && ptex.contains("eval_a2_v1"));
        // 核对原始 LaTeX 源码完整保留
        assert!(weekly.contains(r"\frac{1}{N}\sum_{i=1}^{N} x_i"));
        assert!(pmd.contains(r"\frac{1}{N}\sum_{i=1}^{N} x_i"));
        assert!(ptex.contains(r"\frac{1}{N}\sum_{i=1}^{N} x_i"));
        // 核对证据附录能从结论追到人工判定、eval_id、Run、Version、代码与适用范围/反证
        assert!(app.contains("vd_sol_a") && app.contains("eval_a2_v1") && app.contains("run_a2"));
        assert!(app.contains("rag/semantic_chunker.py:42"));
        assert!(app.contains("vd_h2") && app.contains("268"));
    }
    fn research_fixture(label: &str) -> Db {
        let root = tmpdir(label);
        let (space, _) = Store::init_space(&root, "科研回归").unwrap();
        workspace::create_demo(&space).unwrap().1
    }

    #[test]
    fn export45_corrections_keep_review_order_and_pinned_counterexamples() {
        let mut db = research_fixture("export45-claims");
        let original = db.claims["clm_1"].clone();
        let verdict_note = db.verdicts["vd_sol_a"].note.clone();
        let observation = crate::Observation {
            id: "obs_delay".into(),
            text: "高分位延迟超过部署预算".into(),
            source: "线上复核记录的图三".into(),
            evidence: vec!["eval_a2_lat".into()],
            ..Default::default()
        };
        db.put(observation);
        let corrected = "召回改善只适用于跨界样本";
        for (seq, action, text, previous, reason) in [
            (2, RevisionAction::Correct, corrected, "clm_1", "延迟限制了部署条件"),
            (3, RevisionAction::Challenge, "换域后仍需验证", "clm_2", "缺乏其他语料"),
            (4, RevisionAction::Supplement, "另有短文本结果", "clm_2", "补充覆盖范围"),
        ] {
            let mut claim = original.clone();
            claim.id = format!("clm_{seq}");
            claim.seq = seq;
            claim.statement = text.into();
            claim.verdict_ids = vec!["vd_sol_a".into()];
            db.put(claim.clone());
            let evidence = if action == RevisionAction::Correct {
                vec![("obs_delay".into(), EvidenceRole::Counterexample)]
            } else {
                vec![]
            };
            let r = Revision::capture(&db, action, &claim.id, Some(previous), &evidence, reason)
                .unwrap();
            db.put(r);
        }
        db.claims.get_mut("clm_1").unwrap().statement = "后来改写的原文".into();
        db.verdicts.get_mut("vd_sol_a").unwrap().note = "后来改写的判定".into();
        db.observations.get_mut("obs_delay").unwrap().source = "后来改写的出处".into();

        let weekly = export_weekly_report_md(&db, None);
        let (current, history) = weekly.split_once("### 结论审阅记录").unwrap();
        assert!(current.contains(corrected) && current.contains("已有质疑和补充"));
        assert!(!current.contains(&original.statement) && !current.contains("换域后仍需验证"));
        assert!(!current.contains("另有短文本结果") && !current.contains("vd_sol_a"));
        assert!(current.contains(&verdict_note));
        let appendix = export_evidence_appendix_md(&db, None);
        for report in [history, appendix.as_str()] {
            assert!(report.contains("修订前") && report.contains("延迟限制了部署条件"));
            assert!(report.contains("反例") && report.contains("线上复核记录的图三"));
            assert!(!report.contains("后来改写"));
            let order = [&original.statement[..], corrected, "换域后仍需验证", "另有短文本结果"]
                .map(|text| report.find(text).unwrap());
            assert!(order.windows(2).all(|p| p[0] < p[1]));
        }
        assert!(appendix.contains("obs_delay") && appendix.contains("eval_a2_lat"));
        assert!(appendix.contains("vd_sol_b") && appendix.contains(&verdict_note));
    }

    #[test]
    fn warning45_new_protocol_keeps_existing_limits_and_uses_its_own_control() {
        let mut db = research_fixture("warning45-protocols");
        let mut p50 = db.find_eval("eval_a2_lat").unwrap().1.clone();
        p50.eval_id = "eval_a2_p50".into();
        p50.protocol = "p50_cpu_gpu".into();
        p50.value = 80.;
        db.runs.get_mut("run_a2").unwrap().evals.push(p50);

        let check = |db: &Db, id: &str| {
            capability_diagnostics(db, None, "card_i1")
                .unwrap()
                .constraint_checks
                .into_iter()
                .find(|c| c.eval.eval_id == id)
                .unwrap()
        };
        let p95 = check(&db, "eval_a2_lat");
        assert!(p95.violated && p95.eval.incomparable.is_none());
        assert_eq!(p95.eval.delta, Some(48.));
        let p50 = check(&db, "eval_a2_p50");
        assert!(!p50.violated && p50.eval.satisfied);
        assert!(p50.constraint_title.contains("p50_cpu_gpu"));
        assert!(crate::derive::today_summary(&db, None)
            .constraint_violations.iter().any(|(_, t)| t.contains("p95_cpu_gpu")));
        for report in [
            export_weekly_report_md(&db, None),
            export_evidence_appendix_md(&db, None),
        ] {
            assert!(report.lines().any(|l| l.contains("p95_cpu_gpu")
                && l.contains("eval_a2_lat") && l.contains("268.00") && l.contains("220.00")));
        }

        // A P95 control exists, but the P50 observation has no matching control.
        let crit = db.cards.get_mut("card_i_constraint").unwrap()
            .criterion_target.as_mut().unwrap();
        crit.direction = crate::ThresholdDir::MaxDrop;
        crit.target = 10.;
        let missing = check(&db, "eval_a2_p50");
        assert!(!missing.violated && missing.eval.incomparable.is_some());
        assert!(missing.eval.delta.is_none());
        let mut control = db.find_eval("eval_a2_p50").unwrap().1.clone();
        control.eval_id = "eval_a0_p50".into();
        control.value = 110.;
        db.runs.get_mut("run_a0").unwrap().evals.push(control);
        let matched = check(&db, "eval_a2_p50");
        assert!(matched.violated);
        assert_eq!(matched.eval.delta, Some(30.));
    }

    #[test]
    fn reports_keep_every_evaluation_protocol_and_raw_formula() {
        let mut db = research_fixture("m3-scopes");
        let mut rescore = db.runs["run_a2"].evals[0].clone();
        rescore.eval_id = "eval_recalc".into();
        rescore.dataset_version = "2.0".into();
        rescore.protocol = "per_question".into();
        rescore.sample_count = 5;
        rescore.value = 0.2;
        db.runs.get_mut("run_a2").unwrap().evals.push(rescore);
        let card = db.cards.get_mut("card_i1").unwrap();
        for (id, kind, text) in [
            ("math", crate::BlockKind::Paragraph, r"$\frac{x}{2}$"),
            ("code", crate::BlockKind::Code, "$literal$"),
        ] {
            card.body.push(crate::Block {
                id: id.into(),
                kind,
                text: text.into(),
            });
        }
        for output in [
            export_paper_table_md(&db, None),
            export_paper_table_latex(&db, None),
        ] {
            for expected in [
                "0.8800",
                "0.2000",
                "eval_a2_v1",
                "eval_recalc",
                r"\frac{x}{2}",
            ] {
                assert!(output.contains(expected), "{expected}");
            }
        }
        assert!(export_paper_table_md(&db, None).contains("```\n$literal$\n```"));
        assert!(export_paper_table_latex(&db, None).contains("\\begin{verbatim}\n$literal$"));
        let diag = capability_diagnostics(&db, None, "card_i1").unwrap();
        let m = diag
            .gap_matches
            .iter()
            .find(|m| m.eval_id == "eval_recalc")
            .unwrap();
        assert!(m.incomparable.is_some() && m.delta.is_none() && !m.satisfied);
    }

    #[test]
    fn mixed_solution_roles_and_unmapped_routes_do_not_claim_coverage() {
        let mut db = research_fixture("m3-routes");
        let mut route = db.cards["card_d1"].clone();
        route.id = "card_unused_route".into();
        db.put(route);
        db.links
            .insert(crate::Link::implemented_by(
                "mv_a2_abl",
                "sol_other",
                crate::ImplRole::Full,
                vec![],
            ))
            .unwrap();
        let matrix = crate::derive::capability_route_matrix(&db, None);
        let cell = &matrix.cells[&("card_i1".into(), "card_unused_route".into())];
        assert!(cell.measured_summary.is_empty() && cell.constraint_warnings.is_empty());
        let diag = capability_diagnostics(&db, None, "card_i1").unwrap();
        assert!(!diag.gap_matches.iter().any(|m| m.version_id == "mv_a2_abl"));
        let roles = crate::derive::version_solution_roles(&db, "mv_a2_abl");
        assert!(roles.contains("消融（sol_1）") && roles.contains("完整实现（sol_other）"));
    }

    #[test]
    fn relative_degradation_uses_the_matched_control_for_the_same_baseline() {
        let mut db = research_fixture("m3-drop");
        let criterion = db
            .cards
            .get_mut("card_i_constraint")
            .unwrap()
            .criterion_target
            .as_mut()
            .unwrap();
        criterion.metric = "recall@5".into();
        criterion.direction = crate::ThresholdDir::MaxDrop;
        criterion.target = 0.05;
        let lookup = |db: &Db| {
            capability_diagnostics(db, None, "card_i1")
                .unwrap()
                .constraint_checks
                .into_iter()
                .find(|c| c.eval.eval_id == "eval_b1_v1")
                .unwrap()
        };
        let before = lookup(&db);
        assert!(before.eval.incomparable.is_some() && !before.violated);
        let mut reference = db.runs["run_b1"].clone();
        reference.id = "run_b0_audit".into();
        reference.version_id = "mv_b0".into();
        reference.evals.truncate(1);
        reference.evals[0].value = 0.95;
        reference.evals[0].eval_id = "eval_b0_control".into();
        db.put(reference);
        let after = lookup(&db);
        assert!(after.violated);
        assert!((after.eval.delta.unwrap() - 0.09).abs() < 1e-10);
    }

    #[test]
    fn reports_include_run_figure_and_trace_evidence_and_filter_weekly_decisions() {
        let mut db = research_fixture("m3-evidence");
        db.experiments
            .get_mut("exp_verify")
            .unwrap()
            .figures
            .push(crate::Figure {
                id: "fig_exact".into(),
                title: "配对图".into(),
                path: "data/exact.pdf".into(),
            });
        db.verdicts.get_mut("vd_sol_b").unwrap().evidence =
            vec!["run_b1".into(), "fig_exact".into()];
        let out = export_evidence_appendix_md(&db, None);
        assert!(
            out.contains("Run 证据 `run_b1`")
                && out.contains("data/exact.pdf")
                && out.contains("tr_a2_042")
        );
        assert!(!export_weekly_report_md(&db, None).contains("**`dec_1` 选择"));
        db.decisions.get_mut("dec_1").unwrap().created_at = crate::now_ms();
        assert!(export_weekly_report_md(&db, None).contains("**`dec_1` 选择"));
    }

    #[test]
    fn rejects_duplicate_evidence_and_invalid_trace_graph_snapshot_keys() {
        let mut db = research_fixture("m3-identities");
        let alias = db.runs["run_a2_abl"].evals[0].clone();
        db.runs.get_mut("run_a2").unwrap().evals.push(alias);
        let tr = db.traces["tr_a0_042"].clone();
        let mut duplicate = tr.clone();
        duplicate.id = "tr_duplicate".into();
        db.put(duplicate);
        let mut wrong = tr.clone();
        wrong.id = "tr_wrong".into();
        wrong.run_id = "run_b1".into();
        db.put(wrong);
        let mut node = tr.clone();
        node.id = "tr_wrong_node".into();
        node.sample_key = "other".into();
        node.node_stats
            .insert("absent".into(), serde_json::Value::Null);
        db.put(node);
        db.snapshots.get_mut("snap_a0").unwrap().components[0].title = "altered".into();
        let issues = crate::validate::validate(&db)
            .into_iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        for message in [
            "重复的 eval_id",
            "已有 Trace",
            "版本快照不含图",
            "图中不存在的节点",
            "内容与摘要不一致",
        ] {
            assert!(issues.contains(message), "{issues}");
        }
        let dest = tmpdir("invalid-published").join("exports");
        assert!(write_all_exports(&db, None, &dest).is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn latex_empty_results_and_unfinished_formulas_remain_publishable() {
        let mut db = research_fixture("m3-latex-draft");
        db.runs.clear();
        let crit = db.criteria.get_mut("crit_1").unwrap();
        let draft = r"\frac{1}{N";
        crit.math_layer = draft.into();
        let tex = export_paper_table_latex(&db, None);
        assert!(!tex.contains(r"\begin{description}"));
        assert!(tex.contains(&literal_tex(draft)));
        assert!(!complete_math(r"\frac{x}"));
        assert!(!complete_math("x_"));
        assert!(complete_math(r"\frac{1}{N}\sum_{i=1}^{N}x_i"));
    }
}
