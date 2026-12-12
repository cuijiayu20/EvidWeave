//! Human-readable tables for offline analysis. Only the archive is restorable.
use super::archive::checked_db;
use crate::views::tree_names::version_title;
use rc_core::{Role, RunRole};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

fn row(out: &mut impl Write, fields: &[&str]) -> io::Result<()> {
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        // Text copied from notes must not be executed as a spreadsheet formula.
        let escape =
            field.trim_start().starts_with(['=', '+', '-', '@']) && field.parse::<f64>().is_err();
        write!(
            out,
            "\"{}{}\"",
            if escape { "'" } else { "" },
            field.replace('"', "\"\"")
        )?;
    }
    out.write_all(b"\r\n")
}

fn table(path: PathBuf, columns: &[&str]) -> io::Result<BufWriter<File>> {
    let mut out = BufWriter::new(File::create_new(path)?);
    out.write_all(b"\xef\xbb\xbf")?;
    row(&mut out, columns)?;
    Ok(out)
}

pub(super) fn export(
    space: &Path,
    parent: &Path,
) -> Result<(PathBuf, usize, usize), Box<dyn std::error::Error + Send + Sync>> {
    let space_db = checked_db(space)?;
    let root = space_db.space.as_ref().ok_or("请先打开空间")?;
    let dir = tempfile::Builder::new()
        .prefix("研脉实验表-")
        .tempdir_in(parent)?;
    let mut overview = table(
        dir.path().join("实验清单.csv"),
        &[
            "项目",
            "实验",
            "研究问题",
            "目的",
            "设计",
            "结果摘要",
            "运行数",
            "评测数",
        ],
    )?;
    let mut data = table(
        dir.path().join("评测明细.csv"),
        &[
            "项目",
            "关联实验与角色",
            "模型与版本",
            "运行",
            "种子",
            "数据集",
            "数据版本",
            "切片",
            "切片版本",
            "口径",
            "样本数",
            "指标",
            "原始值",
            "评测脚本版本",
            "记录时间（北京时间）",
        ],
    )?;
    let mut errors = table(
        dir.path().join("错误明细.csv"),
        &[
            "项目",
            "实验",
            "版本",
            "来源",
            "类型",
            "标题",
            "实测",
            "预期",
            "单位",
            "步数或轮次",
            "说明",
            "图像位置",
            "记录时间（北京时间）",
        ],
    )?;
    let mut total = 0;
    let mut results = 0;
    let mut evidence = table(
        dir.path().join("卡片联系.csv"),
        &["项目", "类型", "卡片", "联系", "目标类型", "目标卡片"],
    )?;
    for project in &root.projects {
        let db = checked_db(&space.join(&project.path))?;
        let info = db
            .project
            .as_ref()
            .filter(|p| p.id == project.id)
            .ok_or("登记项目与目录不符")?;
        let graph = rc_core::card_library::CardLibrary::build_in(&db, &space_db);
        for ((a, b), labels) in &graph.edges {
            let (a, b) = (&graph.nodes[a], &graph.nodes[b]);
            row(
                &mut evidence,
                &[
                    &info.name,
                    a.label,
                    &a.title,
                    &labels.join("、"),
                    b.label,
                    &b.title,
                ],
            )?;
        }
        // One row per source record even if several experiments share a historical run.
        for a in db.anomalies.values() {
            let i = a.issue.as_ref();
            let names = a
                .owners(&db)
                .into_iter()
                .map(|e| crate::views::experiment_scope::experiment_name(&db, e))
                .collect::<Vec<_>>()
                .join("、");
            let version = a
                .issue_version(&db)
                .map(|v| version_title(&db, v))
                .unwrap_or_default();
            let source = db
                .runs
                .get(&a.run_id)
                .map(|r| {
                    format!(
                        "{} · 种子 {}",
                        rc_core::format_timestamp_ms(r.started_at),
                        r.seed
                    )
                })
                .unwrap_or_default();
            row(
                &mut errors,
                &[
                    &info.name,
                    &names,
                    &version,
                    &source,
                    a.issue_kind().label(),
                    &a.headline(),
                    i.map_or("", |i| &i.actual),
                    i.map_or("", |i| &i.expected),
                    i.map_or("", |i| &i.unit),
                    i.map_or("", |i| &i.step),
                    i.map_or(&a.conditions, |i| &i.note),
                    &a.sample_ref,
                    &i.map(|i| rc_core::format_timestamp_ms(i.created_at))
                        .unwrap_or_default(),
                ],
            )?;
        }
        let mut exps = db.experiments.values().collect::<Vec<_>>();
        exps.sort_by_key(|e| (e.seq, &e.id));
        let mut owners = std::collections::BTreeMap::<_, Vec<String>>::new();
        for e in exps {
            let questions = db
                .links
                .targets(&e.id, Role::Addresses)
                .filter_map(|q| db.questions.get(q))
                .map(|q| q.title.as_str())
                .collect::<Vec<_>>()
                .join("、");
            let mut runs = 0;
            let mut count = 0;
            for (run, role) in db.links.runs_of(&e.id) {
                let label = match role {
                    RunRole::Control => "对照",
                    RunRole::Treatment => "实验",
                    RunRole::Reference => "参考",
                };
                owners
                    .entry(run)
                    .or_default()
                    .push(format!("{}（{label}）", e.title));
                if role == RunRole::Reference {
                    continue;
                }
                runs += 1;
                count += db.runs[run].evals.len();
            }
            let plain = |blocks: &[rc_core::Block]| {
                blocks
                    .iter()
                    .map(|b| b.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            row(
                &mut overview,
                &[
                    &info.name,
                    &e.title,
                    &questions,
                    &e.purpose,
                    &plain(&e.design),
                    &plain(&e.result),
                    &runs.to_string(),
                    &count.to_string(),
                ],
            )?;
            total += 1;
        }
        // Count each measurement once, even when several experiments reuse it.
        for run in db.runs.values() {
            let experiments = owners
                .get(&run.id)
                .map(|v| v.join("、"))
                .unwrap_or_default();
            let version = version_title(&db, &run.version_id);
            let name = run
                .params
                .get("record_title")
                .and_then(|s| s.as_str())
                .unwrap_or("");
            let seed = if run.params.get("seed_recorded").and_then(|s| s.as_bool()) == Some(false) {
                String::new()
            } else {
                run.seed.to_string()
            };
            for ev in &run.evals {
                let dataset = db
                    .datasets
                    .get(&ev.dataset_id)
                    .map_or("", |d| d.name.as_str());
                let slice = db.slices.get(&ev.slice_id).map_or("", |s| s.name.as_str());
                row(
                    &mut data,
                    &[
                        &info.name,
                        &experiments,
                        &version,
                        name,
                        &seed,
                        dataset,
                        &ev.dataset_version,
                        slice,
                        &ev.slice_version.to_string(),
                        &ev.protocol,
                        &ev.sample_count.to_string(),
                        &ev.metric,
                        &ev.value.to_string(),
                        &ev.eval_script_version,
                        &rc_core::format_timestamp_ms(ev.created_at),
                    ],
                )?;
                results += 1;
            }
        }
    }
    for file in [&mut data, &mut overview, &mut errors, &mut evidence] {
        file.flush()?;
        file.get_ref().sync_all()?;
    }
    Ok((dir.keep(), total, results))
}

#[cfg(test)]
mod tests {
    #[test]
    fn quoted_cells_keep_line_breaks_and_numeric_signs() {
        let mut out = vec![];
        super::row(&mut out, &["  =2+2", "x,\"y\"\nz", "-0.042"]).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\"'  =2+2\",\"x,\"\"y\"\"\nz\",\"-0.042\"\r\n"
        );
    }
}
