use rc_core::{workspace, Level, Store};
use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = "rc-cli validate <空间或项目目录>\nrc-cli migrate <旧工作区目录或 workspace.json> <默认空间目录>\nrc-cli upgrade <项目目录>\nrc-cli import-rc <项目目录>\nrc-cli demo <演示空间目录>\nrc-cli export-weekly <项目目录> <输出.md> [空间目录]\nrc-cli export-paper <项目目录> <输出目录> [空间目录]\nrc-cli review-submissions <项目目录> [空间目录]\nrc-cli refresh-materials <项目目录>";

fn load_for_export(path: &str, space: bool) -> Result<rc_core::Db, String> {
    let (db, mut issues) = Store::new(path).load().map_err(|e| e.to_string())?;
    if (space && db.space.is_none()) || (!space && db.project.is_none()) {
        return Err(format!("目录缺少预期的空间或项目清单：{path}"));
    }
    issues.extend(rc_core::validate::validate(&db));
    let errors: Vec<_> = issues
        .iter()
        .filter(|i| i.level == Level::Error)
        .map(ToString::to_string)
        .collect();
    if !errors.is_empty() {
        return Err(format!("导出终止：{}", &errors.join("\n")));
    }
    Ok(db)
}

fn validate(root: &Path) -> Result<bool, String> {
    let (db, mut issues) = Store::new(root).load().map_err(|e| e.to_string())?;
    issues.extend(rc_core::validate::validate(&db));
    if let Some(space) = &db.space {
        let mut children = BTreeMap::new();
        for item in &space.projects {
            let path = root.join(&item.path);
            match Store::new(&path).load() {
                Ok((project, mut nested)) => {
                    if project.project.as_ref().is_none_or(|p| p.id != item.id) {
                        issues.push(rc_core::Issue::error(
                            &item.path,
                            "项目 ID 与空间登记不一致",
                        ));
                    }
                    nested.extend(rc_core::validate::validate(&project));
                    if children.insert(item.id.as_str(), project).is_some() {
                        issues.push(rc_core::Issue::error(&item.id, "空间中多次登记同一项目 ID"));
                    }
                    for mut issue in nested {
                        issue.at = format!("{} / {}", item.path, issue.at);
                        issues.push(issue);
                    }
                }
                Err(e) => issues.push(rc_core::Issue::error(&item.path, e.to_string())),
            }
        }
        for link in db.links.iter() {
            for endpoint in [&link.from, &link.to] {
                if let Some((project, local)) = endpoint.split_once('/') {
                    if project == "space" {
                        if !db.contains(local) {
                            issues.push(rc_core::Issue::error(endpoint, "空间共享端点不存在"));
                        }
                    } else if !children.get(project).is_some_and(|pdb| pdb.contains(local)) {
                        issues.push(rc_core::Issue::error(endpoint, "跨项目关系端点不存在"));
                    }
                }
            }
        }
    }
    for issue in &issues {
        println!("{issue}");
    }
    let errors = issues.iter().filter(|i| i.level == Level::Error).count();
    println!(
        "校验完成：{errors} 个错误，{} 个警告",
        issues.len() - errors
    );
    Ok(errors == 0)
}

fn resolved(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        return path.canonicalize().map_err(|e| e.to_string());
    }
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    let parent = path.parent().ok_or("无效目标路径")?;
    Ok(resolved(parent)?.join(path.file_name().ok_or("无效目标路径")?))
}

fn run(args: &[String]) -> Result<bool, String> {
    let open_space = |path: &str, name: &str| {
        let store = Store::new(path);
        if !store.root().join(rc_core::store::SPACE_FILE).exists() {
            Store::init_space(path, name).map_err(|e| e.to_string())?;
        }
        Ok::<_, String>(store)
    };
    match args {
        [cmd, root] if cmd == "validate" => validate(Path::new(root)),
        [cmd, old, root] if cmd == "migrate" => {
            let input = Path::new(old).canonicalize().map_err(|e| e.to_string())?;
            let folder = if input.is_file() {
                input.parent().ok_or("无效旧快照路径")?
            } else {
                input.as_path()
            };
            if resolved(Path::new(root))?.starts_with(folder) {
                return Err("请选择旧工作区目录以外的目标空间".into());
            }
            let store = open_space(root, "默认空间")?;
            let first =
                workspace::migrate_workspace(&store, Path::new(old)).map_err(|e| e.to_string())?;
            println!(
                "已登记到 {}，首个项目位于 {}",
                store.root().display(),
                store.root().join(first.path).display()
            );
            Ok(true)
        }
        [cmd, root] if cmd == "upgrade" => {
            let store = Store::new(root);
            let migrated =
                workspace::upgrade_project_v1_to_v2(&store).map_err(|e| e.to_string())?;
            println!("升级完成：迁移 {migrated} 条旧错误模式为现象");
            let (db, _) = store.load().map_err(|e| e.to_string())?;
            let claims = workspace::legacy_graph_claims(&store, &db);
            if !claims.is_empty() {
                println!("需认领：{} 张旧卡片计算图保留原件，未归入基线结构快照", claims.len());
                for c in &claims {
                    let trace = if c.has_grad_trace { "，含旧 grad_trace" } else { "" };
                    println!("  {}（卡片 {}{trace}）", c.graph_id, c.card_id);
                }
            }
            validate(Path::new(root))
        }
        [cmd, root] if cmd == "import-rc" => {
            let store = Store::new(root);
            let (mut db, _) = store.load().map_err(|e| e.to_string())?;
            let ids = store.import_rc_runs(&mut db).map_err(|e| e.to_string())?;
            println!("导入 {} 条 rc 运行：{ids:?}", ids.len());
            validate(Path::new(root))
        }
        [cmd, root] if cmd == "demo" => {
            let space = open_space(root, "演示空间")?;
            let (project, _) = workspace::create_demo(&space).map_err(|e| e.to_string())?;
            println!("长文本推理演示：{}", project.root().display());
            validate(space.root())
        }
        [cmd, proj, out_md, rest @ ..] if cmd == "export-weekly" => {
            let db = load_for_export(proj, false)?;
            let sdb = rest
                .first()
                .map(|path| load_for_export(path, true))
                .transpose()?;
            let md = rc_core::export::export_weekly_report_md(&db, sdb.as_ref());
            if let Some(parent) = Path::new(out_md).parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(out_md, md).map_err(|e| e.to_string())?;
            println!("已导出周报：{out_md}");
            Ok(true)
        }
        [cmd, proj, out_dir, rest @ ..] if cmd == "export-paper" => {
            let db = load_for_export(proj, false)?;
            let sdb = rest
                .first()
                .map(|path| load_for_export(path, true))
                .transpose()?;
            let bundle = rc_core::export::write_all_exports(&db, sdb.as_ref(), Path::new(out_dir))
                .map_err(|e| e.to_string())?;
            println!("已导出周报：{}", bundle.weekly_md.display());
            println!("已导出论文结果表 (MD)：{}", bundle.paper_md.display());
            println!("已导出论文结果表 (LaTeX)：{}", bundle.paper_tex.display());
            println!("已导出证据附录：{}", bundle.appendix_md.display());
            Ok(true)
        }
        [cmd, proj, rest @ ..] if cmd == "review-submissions" => {
            let store = Store::new(proj);
            let (db, _) = store.load().map_err(|e| e.to_string())?;
            let sdb = rest
                .first()
                .and_then(|s| Store::new(s).load().ok().map(|v| v.0));
            let scan = rc_core::submission::scan_submissions(&store, &db, sdb.as_ref())
                .map_err(|e| e.to_string())?;
            println!(
                "待审提交：{}｜跳过重复：{}｜新拒绝：{}",
                scan.pending.len(),
                scan.duplicates_skipped.len(),
                scan.newly_rejected.len()
            );
            for p in &scan.pending {
                println!(
                    "  [待审] {}（操作 {} 条，冲突 {} 条）",
                    p.submission.submission_id,
                    p.ops.len(),
                    p.conflict_count()
                );
            }
            for (fname, rep) in &scan.newly_rejected {
                println!("  [已拒绝] {fname}：{}", rep.errors.join("；"));
            }
            Ok(true)
        }
        [cmd, proj] if cmd == "refresh-materials" => {
            let store = Store::new(proj);
            let (mut db, _) = store.load().map_err(|e| e.to_string())?;
            let ids: Vec<String> = db.materials.keys().cloned().collect();
            for id in ids {
                let rep = rc_core::materials::refresh_material(&store, &mut db, &id)
                    .map_err(|e| e.to_string())?;
                println!(
                    "材料 {}：新增 {}，修改 {}，删除 {}，受影响字段 {}",
                    rep.material_id,
                    rep.added.len(),
                    rep.modified.len(),
                    rep.removed.len(),
                    rep.affected_fields.len()
                );
            }
            Ok(true)
        }
        [cmd] if cmd == "--help" || cmd == "-h" => {
            println!("{USAGE}");
            Ok(true)
        }
        _ => Err(USAGE.to_owned()),
    }
}

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
