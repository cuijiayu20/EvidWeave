//! Validated, atomic card plans. Both preview and commit use the same edit path as the desktop.
use super::*;
use serde_json::{json, Value};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    revision: String,
    steps: Vec<Step>,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Card {
        id: Id,
        title: String,
    },
    Computation {
        id: Id,
        graph: flow::Flow,
    },
    Overview {
        config: dashboard::Dashboard,
    },
    ResetOverview,
    Create {
        id: Id,
        title: String,
        tool: Option<Tool>,
        #[serde(default)]
        inputs: Vec<Id>,
        at: Option<Point>,
        parent: Option<Id>,
        scene: Option<String>,
    },
    Place {
        id: Id,
        at: Option<Point>,
        parent: Option<Id>,
        scene: Option<String>,
    },
    Synthesize {
        category: String,
        title: String,
        children: Vec<Id>,
        #[serde(default)]
        archive: bool,
        parent: Option<Id>,
        scene: Option<String>,
    },
    Group {
        id: Id,
        title: String,
        children: Vec<Id>,
        parent: Option<Id>,
        scene: Option<String>,
    },
    Record {
        id: Id,
        doc: Document,
        #[serde(default)]
        original: Document,
        title: Option<String>,
    },
    Label {
        src: Id,
        dst: Id,
        label: String,
        parent: Option<Id>,
        scene: Option<String>,
    },
    Connect {
        src: Id,
        dst: Id,
        add: bool,
        parent: Option<Id>,
        scene: Option<String>,
    },
    Spread {
        id: Id,
        parent: Option<Id>,
        scene: Option<String>,
    },
    Remove {
        id: Id,
        parent: Option<Id>,
        scene: Option<String>,
    },
    RegisterFunction {
        definition: external::ExternalDefinition,
    },
    CreateExternal {
        id: Id,
        title: String,
        definition_id: String,
        #[serde(default)]
        inputs: Vec<Id>,
        #[serde(default)]
        params: BTreeMap<String, Value>,
        at: Option<Point>,
        parent: Option<Id>,
        scene: Option<String>,
    },
    SetExternalParams {
        id: Id,
        params: BTreeMap<String, Value>,
    },
    UpgradeExternal {
        id: Id,
        to_version: String,
    },
    ExternalResult {
        id: Id,
        result: external::ExternalResult,
    },
}
fn revision(db: &Db, st: &Studio) -> String {
    let data = serde_json::to_vec(&(&db.project.as_ref().unwrap().id, st))
        .expect("serializable card state");
    blake3::hash(&data).to_hex().to_string()
}
pub fn example(db: &Db, st: &Studio) -> Result<Value, String> {
    let id = fresh();
    let graph: flow::Flow =
        serde_json::from_str(include_str!("example.json")).map_err(|e| e.to_string())?;
    let mut config = st.dashboard.clone().unwrap_or_default();
    if !config
        .panels
        .iter()
        .any(|p| p.kind == dashboard::Section::Computations)
    {
        config.panels.push(dashboard::Panel {
            kind: dashboard::Section::Computations,
            ids: vec![],
            limit: None,
            title: String::new(),
        });
    }
    let mut steps = vec![
        json!({"op":"card","id":id,"title":"示例 · 线性层与平方损失"}),
        json!({"op":"computation","id":id,"graph":graph}),
    ];
    // Only enrich an untouched, generated example. Never infer a researcher's
    // annotations or move their existing cards from matching titles.
    if db
        .project
        .as_ref()
        .is_some_and(|p| p.id.starts_with("proj_demo_"))
        && st == &Studio::default()
        && ["exp_distinguish", "exp_verify"]
            .iter()
            .all(|k| db.experiments.contains_key(*k))
        && db.observations.contains_key("obs_budget")
        && db.comparisons.contains_key("cmp_budget")
        && db.hypotheses.contains_key("h_cause_boundary")
    {
        let progress = fresh();
        let errors = fresh();
        for key in ["exp_distinguish", "exp_verify"] {
            steps.push(json!({"op":"place","scene":"lab","id":key}));
        }
        for (key, tool, title) in [
            (&progress, "progress", "两项实验的覆盖情况"),
            (&errors, "issues", "两项实验中的失败样例"),
        ] {
            steps.push(json!({"op":"create","scene":"lab","id":key,"tool":tool,"title":title,"inputs":["exp_distinguish","exp_verify"]}));
        }
        for key in ["cmp_budget", "obs_budget"] {
            steps.push(json!({"op":"place","scene":"mixed","id":key}));
        }
        steps.push(
            json!({"op":"synthesize","scene":"mixed","children":["cmp_budget","obs_budget"],
            "title":"扩大召回预算能解决跨段缺失吗？","category":"证据复核","archive":true}),
        );
        for key in ["h_cause_boundary", "obs_budget", "cmp_budget"] {
            steps.push(json!({"op":"place","scene":"reasoning","id":key}));
        }
        steps.push(json!({"op":"place","scene":"mixed","id":id}));
        config.panels.insert(
            0,
            dashboard::Panel {
                kind: dashboard::Section::Pinned,
                title: "从实验报告追到观察和假设".into(),
                ids: vec![
                    "exp_distinguish".into(),
                    "obs_budget".into(),
                    "h_cause_boundary".into(),
                    errors,
                ],
                limit: None,
            },
        );
    }
    steps.push(json!({"op":"overview","config":config}));
    Ok(json!({"revision":revision(db,st),"steps":steps}))
}
pub fn dashboard(db: &Db, g: &Library, st: &Studio) -> Value {
    let config = st.dashboard.clone().unwrap_or_default();
    let o = overview(db);
    let resolved = config
        .panels
        .iter()
        .map(|p| p.resolve(db, g, &o))
        .collect::<Vec<_>>();
    json!({"revision":revision(db,st),"config":config,"resolved":resolved,"stats":o})
}
fn flow_data(g: &Library, id: &str) -> Value {
    let Some(graph) = g.graph.computations.get(id) else {
        return Value::Null;
    };
    match graph.compile() {
        Ok(t) => json!({"graph":graph,"playback":t}),
        Err(e) => json!({"graph":graph,"error":e}),
    }
}
pub fn external_defs(db: &Db, st: &Studio) -> Value {
    json!({
        "revision": revision(db, st),
        "definitions": st.external_defs.values().collect::<Vec<_>>(),
    })
}

pub fn external_task(db: &Db, space: &Db, st: &Studio, id: &str) -> Result<Value, String> {
    let g = Library::new(db, space, st);
    let task = external::build_task(db, &g, st, id)?;
    Ok(json!({
        "revision": revision(db, st),
        "task": task,
    }))
}

pub fn inspect(db: &Db, space: &Db, st: &Studio, id: Option<&str>) -> Result<Value, String> {
    let g = Library::new(db, space, st);
    let rev = revision(db, st);
    if let Some(id) = id {
        let c = g.find(id).ok_or("找不到指定卡片")?;
        let inputs = st.functions.get(id);
        let ext = st.external_instances.get(id).map(|inst| {
            let current_digest = external::compute_input_digest(db, st, id);
            json!({
                "definition_id": inst.definition_id,
                "definition_version": inst.definition_version,
                "parameters": inst.parameters,
                "current_input_digest": current_digest,
                "stale": inst.is_stale(&current_digest),
                "result": inst.result,
            })
        });
        Ok(
            json!({"revision":rev,"id":id,"title":c.title,"type":c.label,"body":c.body,"meta":c.meta,
            "report":g.result_article(db,id,None),"traceability":g.code_trace(db,id),"attributes":g.attributes(db,id),"relation_properties":g.relation_properties(db,id,None),"sources":st.sources.get(id).or(inputs),
            "computation":flow_data(&g,id),"doc":st.documents.get(id).cloned().unwrap_or_default(),"parents":g.tree.parents(id),"children":g.tree.children(id),
            "comparison_versions":st.comparison_versions.get(id),"connections":st.connections.get(id),"connection_labels":st.connection_labels.get(id),"related":g.linked(db,&[id.to_owned()]),"tool":inputs.filter(|_| !st.external_instances.contains_key(id)).map(|_|st.tool(id)),"external":ext,"inputs":inputs,
            "result":inputs.map(|_|report(db,&g,st,id)),"layout":g.tree.board(st,Scene::Mixed,Some(id))}),
        )
    } else {
        Ok(
            json!({"revision":rev,"project":db.project.as_ref().unwrap().name,"categories":g.categories(),"tools":Tool::ALL,"external_defs":st.external_defs.values().collect::<Vec<_>>(),"connections":st.connections,"connection_labels":st.connection_labels,"reasoning":st.reasoning,"lab":st.lab,"mixed":g.tree.board(st,Scene::Mixed,None),"compare":{},
            "overview":st.dashboard.clone().unwrap_or_default(),"cards":g.cards.iter().map(|c|json!({"id":c.id,"title":c.title,"type":c.label,"tool":st.functions.get(&c.id).filter(|_| !st.external_instances.contains_key(&c.id)).map(|_|st.tool(&c.id)),"external_definition":st.external_instances.get(&c.id).map(|e|&e.definition_id)})).collect::<Vec<_>>()}),
        )
    }
}
pub fn execute(
    store: &Store,
    db: &mut Db,
    space: &Db,
    raw: &str,
    commit: bool,
) -> Result<Value, String> {
    run_plan(store, db, space, raw, commit, false)
}
pub fn execute_ai(
    store: &Store,
    db: &mut Db,
    space: &Db,
    raw: &str,
    commit: bool,
) -> Result<Value, String> {
    run_plan(store, db, space, raw, commit, true)
}
fn run_plan(
    store: &Store,
    db: &mut Db,
    space: &Db,
    raw: &str,
    commit: bool,
    restricted: bool,
) -> Result<Value, String> {
    let plan: Plan = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    if restricted
        && plan.steps.iter().any(|op| {
            !matches!(
                op,
                Step::Card { .. }
                    | Step::Record { .. }
                    | Step::Computation { .. }
                    | Step::Overview { .. }
                    | Step::Create { .. }
                    | Step::Place { .. }
                    | Step::Label { .. }
                    | Step::Connect { .. }
                    | Step::Remove { .. }
                    | Step::Synthesize { .. }
                    | Step::Group { .. }
                    | Step::Spread { .. }
                    | Step::ResetOverview
                    | Step::RegisterFunction { .. }
                    | Step::CreateExternal { .. }
                    | Step::SetExternalParams { .. }
                    | Step::UpgradeExternal { .. }
                    | Step::ExternalResult { .. }
            )
        })
    {
        return Err("AI 入口仅允许卡片、总览、画布编排，未保存任何操作".into());
    }
    let before = db.project.as_ref().ok_or("请选择项目")?.studio.clone();
    if plan.revision != revision(db, &before) {
        return Err("项目卡片已变化，请重新读取后合并".into());
    }
    if plan.steps.is_empty() {
        return Err("计划中没有操作".into());
    }
    let mut st = before.clone();
    let mut changed = Vec::new();
    let mut staged = db.clone();
    let mut entities = Vec::new();
    for (index, step) in plan.steps.into_iter().enumerate() {
        staged.project.as_mut().unwrap().studio = st.clone();
        let g = Library::new(&staged, space, &st);
        let (scene, parent) = match &step {
            Step::Card { .. }
            | Step::Computation { .. }
            | Step::Overview { .. }
            | Step::ResetOverview
            | Step::Record { .. }
            | Step::RegisterFunction { .. }
            | Step::SetExternalParams { .. }
            | Step::UpgradeExternal { .. }
            | Step::ExternalResult { .. } => (None, None),
            Step::Create { scene, parent, .. }
            | Step::CreateExternal { scene, parent, .. }
            | Step::Place { scene, parent, .. }
            | Step::Synthesize { scene, parent, .. }
            | Step::Group { scene, parent, .. }
            | Step::Spread { scene, parent, .. }
            | Step::Remove { scene, parent, .. }
            | Step::Label { scene, parent, .. }
            | Step::Connect { scene, parent, .. } => (scene.clone(), parent.clone()),
        };
        let scene = match scene.as_deref() {
            Some("lab") if parent.is_none() => Scene::Lab,
            Some("reasoning") if parent.is_none() => Scene::Reasoning,
            Some("compare") if parent.is_none() => Scene::Mixed,
            Some("mixed") | None => Scene::Mixed,
            _ => return Err("顶层使用 lab、reasoning 或 mixed，子层只需指定 parent".into()),
        };
        let map = g.tree.board(&st, scene, parent.as_deref());
        let at = || layers::next_point(map, &st, 0);
        let (key, edit) = match step {
            Step::Card { id, title } => (id.clone(), Edit::Note(id, title)),
            Step::Computation { id, graph } => (id.clone(), Edit::Computation(id, graph)),
            Step::Overview { config } => ("overview".into(), Edit::Dashboard(Some(config))),
            Step::ResetOverview => ("overview".into(), Edit::Dashboard(None)),
            Step::Create {
                id,
                title,
                tool,
                inputs,
                at: pos,
                ..
            } => (
                id.clone(),
                Edit::New {
                    id,
                    title,
                    tool,
                    inputs,
                    at: pos.unwrap_or_else(at),
                },
            ),
            Step::Place { id, at: pos, .. } => {
                let point = pos.or_else(|| map.get(&id).copied()).unwrap_or_else(at);
                (id.clone(), Edit::Place(id, point))
            }
            Step::Synthesize {
                category,
                title,
                children,
                archive,
                ..
            } => (
                String::new(),
                Edit::synthesize(category, title, children, archive),
            ),
            Step::Group {
                id,
                title,
                children,
                ..
            } => (
                id.clone(),
                Edit::Group {
                    id,
                    title,
                    children,
                    from_lab: false,
                },
            ),
            Step::Record {
                id,
                doc,
                original,
                title,
            } => {
                for b in &doc.blocks {
                    if let Content::Picture(p) = b {
                        image_path(store.root(), p)?;
                    }
                }
                (
                    id.clone(),
                    Edit::Write {
                        id,
                        doc,
                        original,
                        title,
                    },
                )
            }
            Step::Label {
                src, dst, label, ..
            } => (dst.clone(), Edit::Label { src, dst, label }),
            Step::Connect { src, dst, add, .. } => (dst.clone(), Edit::Connect { src, dst, add }),
            Step::Spread { id, .. } => {
                if !map.contains_key(&id) {
                    return Err("当前层没有这张组合卡".into());
                }
                (id.clone(), Edit::Spread(id))
            }
            Step::Remove { id, .. } => {
                if !map.contains_key(&id) {
                    return Err("当前画布没有这张卡片".into());
                }
                (id.clone(), Edit::Remove(id))
            }
            Step::RegisterFunction { definition } => {
                let def_id = definition.definition_id.clone();
                (def_id, Edit::ImportExternalDef(definition))
            }
            Step::CreateExternal {
                id,
                title,
                definition_id,
                inputs,
                params,
                at: pos,
                ..
            } => (
                id.clone(),
                Edit::NewExternal {
                    id,
                    title,
                    definition_id,
                    inputs,
                    params,
                    at: pos.unwrap_or_else(at),
                },
            ),
            Step::SetExternalParams { id, params } => {
                (id.clone(), Edit::SetExternalParams { id, params })
            }
            Step::UpgradeExternal { id, to_version } => {
                (id.clone(), Edit::UpgradeExternal { id, to_version })
            }
            Step::ExternalResult { id, result } => {
                (id.clone(), Edit::ApplyExternalResult { id, result })
            }
        };
        let cmd = st
            .apply(&staged, &g, scene, parent.as_deref(), edit)
            .map_err(|e| format!("第 {} 步 {e}", index + 1))?;
        let mut changes = cmd.changes;
        let Some(Change::Studio { after, .. }) = changes.pop() else {
            return Err("计划包含非卡片操作".into());
        };
        for change in changes {
            use crate::history::AnyEntity;
            match &change {
                Change::Entity {
                    before: None,
                    after: Some(AnyEntity::Hypothesis(h)),
                    ..
                } => {
                    staged.put(h.clone());
                }
                Change::Entity {
                    before: None,
                    after: Some(AnyEntity::Phenomenon(p)),
                    ..
                } => {
                    staged.put(p.clone());
                }
                _ => return Err("仅允许新建归纳卡".into()),
            }
            entities.push(change);
        }
        let key = if key.is_empty() {
            after
                .sources
                .keys()
                .chain(after.functions.keys())
                .find(|id| !st.sources.contains_key(*id) && !st.functions.contains_key(*id))
                .cloned()
                .ok_or("未找到新归纳卡")?
        } else {
            key
        };
        changed.push(json!({"id":key,"action":cmd.label,"parent":parent}));
        st = after;
    }
    staged.project.as_mut().unwrap().studio = st.clone();
    let g = Library::new(&staged, space, &st);
    let summaries=changed.iter().filter_map(|v|v["id"].as_str()).collect::<BTreeSet<_>>().into_iter().filter_map(|id|{
        let c=g.find(id)?;
        Some(json!({"id":id,"title":c.title,"type":c.label,"parents":g.tree.parents(id),"children":g.tree.children(id),"doc":st.documents.get(id),"computation":flow_data(&g,id),"inputs":st.functions.get(id),"result":st.functions.get(id).map(|_|report(&staged,&g,&st,id))}))
    }).collect::<Vec<_>>();
    let out = json!({"saved":commit,"revision":revision(&staged,&st),"changes":changed,"cards":summaries,"overview":dashboard(&staged,&g,&st),"canvas":{"lab":st.lab,"mixed":g.tree.board(&st,Scene::Mixed,None),"connections":st.connections,"connection_labels":st.connection_labels,"reasoning":st.reasoning,"layers":st.layers}});
    if commit && st != before {
        entities.push(Change::Studio { before, after: st });
        let cmd = Command::new(db, "组织画布卡片", entities);
        crate::history::History::default().submit(store, db, cmd)?;
    }
    Ok(out)
}
