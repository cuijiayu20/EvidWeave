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
    Connect {
        src: Id,
        dst: Id,
        add: bool,
        parent: Option<Id>,
        scene: Option<String>,
    },
    Remove {
        id: Id,
        parent: Option<Id>,
        scene: Option<String>,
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
    Ok(json!({"revision":revision(db,st),"steps":[
        {"op":"card","id":id,"title":"示例 · 线性层与平方损失"},
        {"op":"computation","id":id,"graph":graph},
        {"op":"overview","config":config}
    ]}))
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
pub fn inspect(db: &Db, space: &Db, st: &Studio, id: Option<&str>) -> Result<Value, String> {
    let g = Library::new(db, space, st);
    let rev = revision(db, st);
    if let Some(id) = id {
        let c = g.find(id).ok_or("找不到指定卡片")?;
        let inputs = st.functions.get(id);
        Ok(
            json!({"revision":rev,"id":id,"title":c.title,"type":c.label,"body":c.body,"meta":c.meta,
            "computation":flow_data(&g,id),"doc":st.documents.get(id).cloned().unwrap_or_default(),"parents":g.tree.parents(id),"children":g.tree.children(id),
            "related":g.linked(db,&[id.to_owned()]),"tool":inputs.map(|_|st.tool(id)),"inputs":inputs,
            "result":inputs.map(|_|report(db,&g,st,id)),"layout":g.tree.board(st,Scene::Mixed,Some(id))}),
        )
    } else {
        Ok(
            json!({"revision":rev,"project":db.project.as_ref().unwrap().name,"tools":Tool::ALL,"lab":st.lab,"mixed":g.tree.board(st,Scene::Mixed,None),"compare":{},
            "overview":st.dashboard.clone().unwrap_or_default(),"cards":g.cards.iter().map(|c|json!({"id":c.id,"title":c.title,"type":c.label,"tool":st.functions.get(&c.id).map(|_|st.tool(&c.id))})).collect::<Vec<_>>()}),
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
                    | Step::ResetOverview
            )
        })
    {
        return Err(
            "AI 入口仅允许 card、record、computation、overview、reset_overview；未保存任何操作"
                .into(),
        );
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
    for (index, step) in plan.steps.into_iter().enumerate() {
        let g = Library::new(db, space, &st);
        let (scene, parent) = match &step {
            Step::Card { .. }
            | Step::Computation { .. }
            | Step::Overview { .. }
            | Step::ResetOverview
            | Step::Record { .. } => (None, None),
            Step::Create { scene, parent, .. }
            | Step::Place { scene, parent, .. }
            | Step::Group { scene, parent, .. }
            | Step::Remove { scene, parent, .. }
            | Step::Connect { scene, parent, .. } => (scene.clone(), parent.clone()),
        };
        let scene = match scene.as_deref() {
            Some("lab") if parent.is_none() => Scene::Lab,
            Some("compare") if parent.is_none() => Scene::Mixed,
            Some("mixed") | None => Scene::Mixed,
            _ => return Err("顶层使用 lab 或 mixed，子层只需指定 parent".into()),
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
            Step::Connect { src, dst, add, .. } => (dst.clone(), Edit::Connect { src, dst, add }),
            Step::Remove { id, .. } => {
                if !map.contains_key(&id) {
                    return Err("当前画布没有这张卡片".into());
                }
                (id.clone(), Edit::Remove(id))
            }
        };
        let cmd = st
            .apply(db, &g, scene, parent.as_deref(), edit)
            .map_err(|e| format!("第 {} 步 {e}", index + 1))?;
        changed.push(json!({"id":key,"action":cmd.label,"parent":parent}));
        let Some(Change::Studio { after, .. }) = cmd.changes.into_iter().next() else {
            return Err("计划包含非卡片操作".into());
        };
        st = after;
    }
    let g = Library::new(db, space, &st);
    let summaries=changed.iter().filter_map(|v|v["id"].as_str()).collect::<BTreeSet<_>>().into_iter().filter_map(|id|{
        let c=g.find(id)?;
        Some(json!({"id":id,"title":c.title,"type":c.label,"parents":g.tree.parents(id),"children":g.tree.children(id),"doc":st.documents.get(id),"computation":flow_data(&g,id),"inputs":st.functions.get(id),"result":st.functions.get(id).map(|_|report(db,&g,&st,id))}))
    }).collect::<Vec<_>>();
    let out = json!({"saved":commit,"revision":revision(db,&st),"changes":changed,"cards":summaries,"overview":dashboard(db,&g,&st)});
    if commit && st != before {
        let cmd = Command::new(
            db,
            "组织画布卡片",
            vec![Change::Studio { before, after: st }],
        );
        crate::history::History::default().submit(store, db, cmd)?;
    }
    Ok(out)
}
