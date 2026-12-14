mod ai_ops;

use rc_core::{workspace, Level, Store};
use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
    process::ExitCode,
};

/// 读取计划或 JSON 文件：兼容 Windows PowerShell 5.1 常见的 UTF-8 BOM 与 UTF-16 LE/BE BOM。
pub(crate) fn read_text_file_strip_bom(path: &str) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取 {path} 失败：{e}"))?;
    let text = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8(rest.to_vec()).map_err(|e| format!("文件不是有效 UTF-8：{e}"))?
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        if rest.len() % 2 != 0 {
            return Err("UTF-16 LE 文件长度无效".into());
        }
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).map_err(|e| format!("UTF-16 LE 解码失败：{e}"))?
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        if rest.len() % 2 != 0 {
            return Err("UTF-16 BE 文件长度无效".into());
        }
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).map_err(|e| format!("UTF-16 BE 解码失败：{e}"))?
    } else {
        String::from_utf8(bytes).map_err(|e| format!("文件不是有效 UTF-8：{e}"))?
    };
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

const USAGE: &str = "rc-cli ai --help                               # 卡片、外部功能卡、计算图与项目总览
rc-cli ai <项目> list|get <ID>|defs|task <卡片ID>|overview|preview @plan.json|apply @plan.json [--json]
rc-cli guide                                    # 查看项目操作示例和命令说明
rc-cli canvas <项目> list|get <卡片ID>|preview @plan.json|apply @plan.json [--space 空间目录] [--json]
rc-cli inspect <项目或空间目录> [--json]         # 导出项目概览、版本研究链与差异摘要
rc-cli list <项目或空间目录> <kind> [--json]     # 列出指定类型全部实体或 link
rc-cli get <项目或空间目录> <id> [--space 空间目录] [--json]  # 读取实体、入出关系（版本附带研究链与父版本 diff）
rc-cli search <项目或空间目录> <关键词> [--json] # 全局搜索实体
rc-cli put <项目或空间目录> <kind> '<json>'|@file.json [--json]
rc-cli delete <项目或空间目录> <kind> <id> [--space 空间目录] [--json]
rc-cli link <项目或空间目录> <from> <role> <to> [--run-role control|treatment|reference] [--impl-role full|ablation] [--slice-version N] [--action continue|pause|abandon|resume] [--author human|ai] [--json]
rc-cli unlink <项目或空间目录> <from> <role> <to> [--json]
rc-cli add-baseline <项目> <名称> [--summary 简述] [--paper-only] [--commit C] [--code file:line:symbol] [--json]
rc-cli derive-version <项目> <父版本ID> <新版本名> [--change-type tuning|framework] [--note 改动说明] [--change 改动条目] [--commit C] [--param k=v] [--add-comp 组件名] [--parent-lin 父lin_] [--code file:line:sym] [--method-map mm_id] [--json]
rc-cli add-method-map <项目> <标题> (--version mv_id | --baseline bl_id | --solution sol_id) [--kind architecture|flowchart|hybrid] [--json]
rc-cli add-method-node <项目> <mm_id> <标题> [--parent 父节点ID] [--kind module|step|decision|start|end] [--summary 简述] [--code file:line:sym] [--x 40] [--y 80] [--json]
rc-cli add-method-edge <项目> <mm_id> <from_node> <to_node> [--label 标签] [--condition 条件] [--loop] [--exit 退出条件] [--json]
rc-cli map-node <项目> <mm_id> <mn_id> <bl_id> <mv_id> <lin_id|code:file:line:sym|script:path> [--note 说明] [--json]
rc-cli add-experiment <项目> <标题> [--purpose 目的] [--kind distinguish|compare|ablation|robustness|measure|diagnose] [--tests h_id] [--plans mv_id] [--json]
rc-cli add-verdict <项目> <exp_id> <h_id> <supports|weakens|indistinct> <ev1,ev2> [--note 理由] [--conditions 条件] [--space 空间目录] [--json]
rc-cli add-claim <项目> <结论陈述> <vd1,vd2> [--scope 适用范围] [--answers q_id] [--json]
rc-cli validate <空间或项目目录>
rc-cli migrate <旧工作区目录或 workspace.json> <默认空间目录>
rc-cli upgrade <项目目录>
rc-cli import-rc <项目目录>
rc-cli demo <演示空间目录>
rc-cli export-weekly <项目目录> <输出.md> [空间目录]
rc-cli export-paper <项目目录> <输出目录> [空间目录]
rc-cli review-submissions <项目目录> [空间目录]
rc-cli refresh-materials <项目目录>
源码定位：add-baseline、derive-version、add-method-node、map-node、put、get、inspect 可加 --source-root <源码目录>。
默认相对项目目录。路径示例 src/model.py:42:Encoder.forward，行号从 1 起。";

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

const AI_HELP:&str=r#"研脉 · 卡片、画布、外部功能卡与项目总览
  rc-cli ai <项目> list [--search 关键词]  查找卡片与分类
  rc-cli ai <项目> get <ID>                查看报告、正文、来源、关系、计算图、外部功能卡与梯度
  rc-cli ai <项目> defs                    查看当前项目已注册的外部功能卡定义
  rc-cli ai <项目> task <卡片ID>           生成外部功能卡计算任务与 input_digest
  rc-cli ai <项目> overview                获取项目总览及配置
  rc-cli ai <项目> example --json           预览示例计划，空白演示项目另含三种画布和分类归档
  rc-cli ai <项目> preview @plan.json      预览，校验后不写入
  rc-cli ai <项目> apply @plan.json        按 revision 原子提交
  rc-cli overview <项目>                   查看总览
可加 --json 读取完整数据。ai 子命令可加 --space <目录>。
计划字段为 revision 和 steps。允许 card、record、computation、overview、reset_overview、register_function、create_external、set_external_params、upgrade_external、external_result。
画布支持 create、place、connect、label、group、synthesize、spread、remove。顶层 scene 选 mixed、reasoning 或 lab，子层指定 parent。
示例见 skills/evidweave-cli/references/plan.md 与 external-functions.md。"#;
fn show_ai(v:&serde_json::Value,json:bool){
    if json {println!("{}",serde_json::to_string_pretty(v).unwrap());return}
    if let Some(stats)=v.get("stats"){
        println!("{}   {} 项实验 · 已测 {} · 未测 {}",v["config"]["title"].as_str().unwrap_or_default(),stats["experiments"],stats["measured"],stats["todo"]);
        if let Some(items)=v["config"]["panels"].as_array(){for p in items{
            let name=p["title"].as_str().filter(|s|!s.is_empty()).or_else(||p["kind"].as_str()).unwrap_or("");
            println!("  {name}");
        }}
    }else if let Some(changes)=v["changes"].as_array(){
        println!("{}",if v["saved"]==true{"已保存"}else{"仅预览"});
        for c in changes{println!("{}  {}",c["action"].as_str().unwrap_or(""),c["id"].as_str().unwrap_or("")); }
    }else if let Some(cards)=v["cards"].as_array(){
        for c in cards{println!("{}  {}  {}",c["id"].as_str().unwrap_or(""),c["type"].as_str().unwrap_or(""),c["title"].as_str().unwrap_or("")); }
    }else{println!("{}",serde_json::to_string_pretty(v).unwrap());return}
    if let Some(rev)=v["revision"].as_str(){println!("revision  {rev}");}
}

fn run(args: &[String]) -> Result<bool, String> {
    let as_json = args.iter().any(|a| a == "--json");
    let mut clean: Vec<String> = args
        .iter()
        .filter(|a| a.as_str() != "--json")
        .cloned()
        .collect();
    let mut source_root = None;
    if matches!(clean.first().map(String::as_str), Some("get" | "inspect" | "put" | "add-baseline" | "derive-version" | "add-method-node" | "map-node")) {
        if let Some(index) = clean.iter().position(|arg| arg == "--source-root") {
            let dir = clean.get(index + 1).filter(|v| !v.is_empty() && !v.starts_with("--"))
                .ok_or("--source-root 需要源码根目录")?;
            let path = Path::new(dir);
            if !path.is_dir() { return Err(format!("找不到源码根目录 {dir}")); }
            source_root = Some(path.to_owned());
            clean.drain(index..index + 2);
            if clean.iter().any(|arg| arg == "--source-root") {
                return Err("请只指定一个源码根目录".into());
            }
        }
    }
    let mut context = None;
    if matches!(clean.first().map(String::as_str), Some("get" | "delete" | "canvas" | "ai" | "overview")) {
        if let Some(index) = clean.iter().position(|arg| arg == "--space") {
            let dir = clean
                .get(index + 1)
                .filter(|v| !v.is_empty() && !v.starts_with("--"))
                .ok_or("--space 需要空间目录")?;
            context = Some(PathBuf::from(dir));
            clean.drain(index..index + 2);
        }
    }
    let source = |project: &str| source_root.clone().unwrap_or_else(|| PathBuf::from(project));
    let open_space = |path: &str, name: &str| {
        let store = Store::new(path);
        if !store.root().join(rc_core::store::SPACE_FILE).exists() {
            Store::init_space(path, name).map_err(|e| e.to_string())?;
        }
        Ok::<_, String>(store)
    };
    match clean.as_slice() {
        [cmd] if cmd == "--version" || cmd == "-V" => {
            println!("rc-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(true)
        }
        [cmd] if cmd == "guide" => {
            println!("{}", ai_ops::AI_GUIDE);
            Ok(true)
        }
        [cmd] if cmd=="ai" || cmd=="overview"=>{println!("{AI_HELP}");Ok(true)}
        [cmd,flag] if matches!(cmd.as_str(),"ai"|"overview") && matches!(flag.as_str(),"-h"|"--help")=>{println!("{AI_HELP}");Ok(true)}
        [cmd,root] if cmd=="overview"=>{
            let db=load_for_export(root,false)?;
            let st=&db.project.as_ref().ok_or("请选择项目")?.studio;
            let g=rc_core::studio::Library::new(&db,&Default::default(),st);
            let data=rc_core::studio::plan::dashboard(&db,&g,st);
            show_ai(&data,as_json);
            Ok(true)
        }
        [cmd,root,action,rest @ ..] if cmd=="canvas"||cmd=="ai"=>{
            let store=Store::new(root);
            let mut db=load_for_export(root,false)?;
            let space=if let Some(path)=context.as_deref(){
                let data=load_for_export(&path.to_string_lossy(),true)?;
                if !data.space.as_ref().unwrap().projects.iter().any(|p|p.id==db.project.as_ref().unwrap().id && path.join(&p.path).canonicalize().is_ok_and(|p| Some(p)==store.root().canonicalize().ok())){return Err("当前项目未在该空间登记".into());}
                data
            }else{Default::default()};
            use rc_core::studio::plan;
            let st=&db.project.as_ref().unwrap().studio;
            let result=match (action.as_str(),rest){
                ("example",[])=>plan::example(&db,st)?,
                ("defs",[])=>plan::external_defs(&db,st),
                ("task",[id])=>plan::external_task(&db,&space,st,id)?,
                ("overview",[])=>plan::dashboard(&db,&rc_core::studio::Library::new(&db,&space,st),st),
                ("list",[])=>plan::inspect(&db,&space,st,None)?,
                ("list", [flag,term]) if flag=="--search"=>{
                    let mut data=plan::inspect(&db,&space,st,None)?;
                    let q=term.to_lowercase();
                    if let Some(cards)=data["cards"].as_array_mut(){
                        cards.retain(|c|format!("{} {}",c["title"],c["type"]).to_lowercase().contains(&q));
                    }
                    data
                }
                ("get",[id])=>plan::inspect(&db,&space,st,Some(id))?,
                ("preview"|"apply",[arg])=>{
                    let file=arg.strip_prefix('@').ok_or("请使用 @plan.json")?;
                    let raw=read_text_file_strip_bom(file)?;
                    if cmd=="ai"{plan::execute_ai(&store,&mut db,&space,&raw,action=="apply")?}
                    else{plan::execute(&store,&mut db,&space,&raw,action=="apply")?}
                }
                _=>return Err(if cmd=="ai"{AI_HELP}else{"用法见 rc-cli guide 中的 canvas"}.into())
            };
            show_ai(&result,as_json||cmd=="canvas");Ok(true)
        }
        [cmd, root] if cmd == "inspect" => ai_ops::cmd_inspect(Path::new(root), &source(root), as_json),
        [cmd, root, kind] if cmd == "list" => ai_ops::cmd_list(Path::new(root), kind, as_json),
        [cmd, root, id] if cmd == "get" => ai_ops::cmd_get(
            Path::new(root),
            &source(root),
            id,
            context.as_deref(),
            as_json,
        ),
        [cmd, root, query] if cmd == "search" => {
            ai_ops::cmd_search(Path::new(root), query, as_json)
        }
        [cmd, root, kind, raw] if cmd == "put" => {
            ai_ops::cmd_put(Path::new(root), &source(root), kind, raw, as_json)
        }
        [cmd, root, kind, id] if cmd == "delete" => {
            ai_ops::cmd_delete(Path::new(root), kind, id, context.as_deref(), as_json)
        }
        [cmd, root, from, role, to, extra @ ..] if cmd == "link" => {
            ai_ops::cmd_link(Path::new(root), from, role, to, extra, as_json)
        }
        [cmd, root, from, role, to] if cmd == "unlink" => {
            ai_ops::cmd_unlink(Path::new(root), from, role, to, as_json)
        }
        [cmd, root, name, extra @ ..] if cmd == "add-baseline" => {
            ai_ops::cmd_add_baseline(Path::new(root), &source(root), name, extra, as_json)
        }
        [cmd, root, parent, label, extra @ ..] if cmd == "derive-version" => {
            ai_ops::cmd_derive_version(Path::new(root), &source(root), parent, label, extra, as_json)
        }
        [cmd, root, title, extra @ ..] if cmd == "add-method-map" => {
            ai_ops::cmd_add_method_map(Path::new(root), title, extra, as_json)
        }
        [cmd, root, mm_id, title, extra @ ..] if cmd == "add-method-node" => {
            ai_ops::cmd_add_method_node(Path::new(root), &source(root), mm_id, title, extra, as_json)
        }
        [cmd, root, mm_id, from, to, extra @ ..] if cmd == "add-method-edge" => {
            ai_ops::cmd_add_method_edge(Path::new(root), mm_id, from, to, extra, as_json)
        }
        [cmd, root, mm_id, mn_id, bl_id, mv_id, target, extra @ ..] if cmd == "map-node" => {
            ai_ops::cmd_map_node(
                Path::new(root),
                &source(root),
                mm_id,
                mn_id,
                bl_id,
                mv_id,
                target,
                extra,
                as_json,
            )
        }
        [cmd, root, title, extra @ ..] if cmd == "add-experiment" => {
            ai_ops::cmd_add_experiment(Path::new(root), title, extra, as_json)
        }
        [cmd, root, exp_id, hyp_id, verdict, ev_csv, extra @ ..] if cmd == "add-verdict" => {
            ai_ops::cmd_add_verdict(
                Path::new(root),
                exp_id,
                hyp_id,
                verdict,
                ev_csv,
                extra,
                as_json,
            )
        }
        [cmd, root, stmt, vds_csv, extra @ ..] if cmd == "add-claim" => {
            ai_ops::cmd_add_claim(Path::new(root), stmt, vds_csv, extra, as_json)
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::{new_id, Kind};

    fn args(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn ai_cli_full_read_write_workflow_roundtrip() {
        let root = std::env::temp_dir().join(new_id(Kind::Space));
        let (space, _) = Store::init_space(&root, "CLI 测试空间").unwrap();
        let (proj_store, _) = workspace::create_demo(&space).unwrap();
        let proj = proj_store.root().to_str().unwrap();

        // 1. guide / inspect / list / get / search
        assert!(run(&args(&["guide"])).unwrap());
        assert!(run(&args(&["inspect", proj, "--json"])).unwrap());
        assert!(run(&args(&["list", proj, "version", "--json"])).unwrap());
        assert!(run(&args(&["get", proj, "mv_a2", "--json"])).unwrap());
        assert!(run(&args(&["search", proj, "重排", "--json"])).unwrap());

        // 2. add-baseline -> derive-version (带改动记录、参数与新增子组件)
        assert!(run(&args(&[
            "add-baseline",
            proj,
            "GraphRAG",
            "--summary",
            "图谱检索基线",
            "--json"
        ]))
        .unwrap());
        let (db, _) = proj_store.load().unwrap();
        let graph_bl = db
            .baselines
            .values()
            .find(|b| b.name == "GraphRAG")
            .expect("应新建 GraphRAG 基线");
        let root_ver_id = graph_bl.root_version_id.clone().unwrap();
        let root_mm_id = db.versions[&root_ver_id].method_map_id.clone().unwrap();

        assert!(run(&args(&[
            "derive-version",
            proj,
            &root_ver_id,
            "GraphRAG v1",
            "--note",
            "加入局部子图重排",
            "--change",
            "新增子图重排模块",
            "--param",
            "hops=2",
            "--add-comp",
            "子图重排器",
            "--code",
            "graph/rerank.py:42:rerank_subgraph",
            "--json"
        ]))
        .unwrap());

        // 3. 在抽象架构图下添加父节点与嵌套子节点并映射代码
        assert!(run(&args(&[
            "add-method-node",
            proj,
            &root_mm_id,
            "子图检索层",
            "--kind",
            "module",
            "--code",
            "graph/search.py:18:retrieve",
            "--json"
        ]))
        .unwrap());
        let (db, _) = proj_store.load().unwrap();
        let parent_mn_id = db.method_maps[&root_mm_id]
            .nodes
            .iter()
            .find(|n| n.title == "子图检索层")
            .unwrap()
            .id
            .clone();
        assert!(run(&args(&[
            "add-method-node",
            proj,
            &root_mm_id,
            "实体邻居扩展",
            "--parent",
            &parent_mn_id,
            "--code",
            "graph/search.py:55:expand_neighbors",
            "--json"
        ]))
        .unwrap());

        // 4. 新建实验并关联假设、版本，并直接写入 Verdict 与 Claim（全量直写权限）
        let (db, _) = proj_store.load().unwrap();
        let v1_id = db
            .versions
            .values()
            .find(|v| v.label.as_deref() == Some("GraphRAG v1"))
            .unwrap()
            .id
            .clone();
        assert!(run(&args(&[
            "add-experiment",
            proj,
            "GraphRAG 子图重排对比",
            "--kind",
            "compare",
            "--tests",
            "h_sol_1",
            "--plans",
            &v1_id,
            "--json"
        ]))
        .unwrap());
        let (db, _) = proj_store.load().unwrap();
        let new_exp = db
            .experiments
            .values()
            .find(|e| e.title == "GraphRAG 子图重排对比")
            .unwrap()
            .id
            .clone();
        assert!(run(&args(&[
            "link",
            proj,
            &new_exp,
            "uses",
            "run_a2",
            "--run-role",
            "treatment",
            "--json"
        ]))
        .unwrap());
        assert!(run(&args(&[
            "add-verdict",
            proj,
            &new_exp,
            "h_sol_1",
            "supports",
            "eval_a2_v1",
            "--note",
            "AI CLI 直接写入验证判定",
            "--json"
        ]))
        .unwrap());
        let (db, _) = proj_store.load().unwrap();
        let new_vd = db
            .verdicts
            .values()
            .find(|v| v.experiment_id == new_exp)
            .unwrap()
            .id
            .clone();
        assert!(run(&args(&[
            "add-claim",
            proj,
            "GraphRAG 子图重排在跨段多跳任务上保持稳定增益",
            &new_vd,
            "--scope",
            "32k 跨段切片",
            "--json"
        ]))
        .unwrap());

        // 5. 最终全项目校验通过（0 Error）
        assert!(validate(space.root()).unwrap());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_json_plan_files_with_utf8_and_utf16_bom() {
        let dir = std::env::temp_dir().join(format!(
            "rc-cli-bom-{}",
            rc_core::new_id(rc_core::Kind::Space)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let sample = "{\"标题\":\"研脉测试\"}";

        let utf8_bom = dir.join("utf8_bom.json");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(sample.as_bytes());
        std::fs::write(&utf8_bom, bytes).unwrap();
        assert_eq!(
            read_text_file_strip_bom(utf8_bom.to_str().unwrap()).unwrap(),
            sample
        );

        let utf16_le = dir.join("utf16_le.json");
        let mut le = vec![0xFF, 0xFE];
        for u in sample.encode_utf16() {
            le.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(&utf16_le, le).unwrap();
        assert_eq!(
            read_text_file_strip_bom(utf16_le.to_str().unwrap()).unwrap(),
            sample
        );

        let utf16_be = dir.join("utf16_be.json");
        let mut be = vec![0xFE, 0xFF];
        for u in sample.encode_utf16() {
            be.extend_from_slice(&u.to_be_bytes());
        }
        std::fs::write(&utf16_be, be).unwrap();
        assert_eq!(
            read_text_file_strip_bom(utf16_be.to_str().unwrap()).unwrap(),
            sample
        );

        std::fs::remove_dir_all(dir).unwrap();
    }
}
