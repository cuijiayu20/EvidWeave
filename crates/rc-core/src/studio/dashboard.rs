//! Stored preferences only choose and order views. Lists and counts are resolved from the current project.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dashboard {
    pub title: String,
    pub panels: Vec<Panel>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    pub kind: Section,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub ids: Vec<Id>,
    #[serde(default)]
    pub limit: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Stats,
    Progress,
    Recent,
    Observations,
    Pending,
    Pinned,
    Computations,
    ExternalCards,
}
impl Default for Dashboard {
    fn default() -> Self {
        use Section::*;
        Self {
            title: "项目总览".into(),
            panels: [Stats, Progress, Recent, Computations, Observations]
                .into_iter()
                .map(|kind| Panel {
                    kind,
                    title: String::new(),
                    ids: vec![],
                    limit: None,
                })
                .collect(),
        }
    }
}
impl Dashboard {
    pub fn validate(&self, g: &Library) -> Result<(), String> {
        if self.title.trim().is_empty()
            || self.title.chars().count() > 48
            || !(1..=24).contains(&self.panels.len())
        {
            return Err("总览需要标题（最多 48 字）和 1–24 个区块".into());
        }
        for p in &self.panels {
            if p.title.chars().count() > 60 || p.limit.is_some_and(|n| !(1..=48).contains(&n)) {
                return Err("区块名最多 60 字，显示数量为 1–48".into());
            }
            if p.kind == Section::Pinned {
                if p.ids.is_empty()
                    || p.ids.len() > 48
                    || p.ids.iter().collect::<BTreeSet<_>>().len() != p.ids.len()
                    || p.ids.iter().any(|k| g.find(k).is_none())
                {
                    return Err("置顶区块需要 1–48 张不同的已有卡片".into());
                }
            } else if !p.ids.is_empty() {
                return Err("只有 pinned 接收 ids".into());
            }
        }
        Ok(())
    }
}
impl Panel {
    pub fn resolve(&self, db: &Db, g: &Library, o: &Overview) -> Vec<Id> {
        let mut list = match self.kind {
            Section::Stats | Section::Progress => vec![],
            Section::Recent => o.recent.clone(),
            Section::Observations => o.notes.clone(),
            Section::Pending => crate::notebook::index(db, "")
                .into_iter()
                .filter(|e| o.progress.missing.contains_key(&e.id))
                .map(|e| e.id)
                .collect(),
            Section::Pinned => self.ids.clone(),
            Section::Computations => g
                .cards
                .iter()
                .filter(|c| g.graph.computations.contains_key(&c.id))
                .map(|c| c.id.clone())
                .collect(),
            Section::ExternalCards => db
                .project
                .as_ref()
                .map(|p| p.studio.external_instances.keys().cloned().collect())
                .unwrap_or_default(),
        };
        list.truncate(
            self.limit
                .unwrap_or(if self.kind == Section::Pinned { 48 } else { 6 }),
        );
        list
    }
}
