//! An experiment's error card is a projection of individual, independently sourced records.
//! Values stay as strings so NaN, infinities, trailing zeros and large integers survive a round trip.
use crate::{Anomaly, Db, Id, Role};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IssueKind {
    Image,
    Text,
    Data,
    Number,
    Loss,
    Other,
}

impl IssueKind {
    pub const ALL: [Self; 6] = [
        Self::Image,
        Self::Text,
        Self::Data,
        Self::Number,
        Self::Loss,
        Self::Other,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "图像",
            Self::Text => "文本",
            Self::Data => "数据",
            Self::Number => "数值",
            Self::Loss => "Loss",
            Self::Other => "其他",
        }
    }
    pub fn numeric(self) -> bool {
        matches!(self, Self::Number | Self::Loss)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExperimentIssue {
    pub experiment_id: Id,
    pub kind: IssueKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version_id: Id,
    pub created_at: i64,
    #[serde(default)]
    pub actual: String,
    #[serde(default)]
    pub expected: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub step: String,
    #[serde(default)]
    pub note: String,
}

impl ExperimentIssue {
    pub fn new(eid: &str, kind: IssueKind) -> Self {
        Self {
            experiment_id: eid.into(),
            kind,
            version_id: Id::new(),
            created_at: crate::now_ms(),
            actual: String::new(),
            expected: String::new(),
            unit: String::new(),
            step: String::new(),
            note: String::new(),
        }
    }
    pub fn validate_source(&self, db: &Db, run: &str) -> Result<(), String> {
        check_source(db, &self.experiment_id, run)?;
        if !self.version_id.is_empty() {
            let v = &self.version_id;
            let e = &self.experiment_id;
            if !db.versions.contains_key(v)
                || (db.links.find(e, Role::Plans, v).is_none()
                    && !db
                        .links
                        .runs_of(e)
                        .any(|(r, _)| db.runs.get(r).is_some_and(|r| r.version_id == *v)))
            {
                return Err("请选择本实验的版本".into());
            }
            if db.runs.get(run).is_some_and(|r| r.version_id != *v) {
                return Err("来源与所选版本不符".into());
            }
        }
        self.check().map_err(str::to_owned)
    }
    pub fn check(&self) -> Result<(), &'static str> {
        if self.kind != IssueKind::Image && self.actual.trim().is_empty() {
            return Err("请填写实际观察到的内容");
        }
        if self.kind.numeric() && !number(&self.actual) {
            return Err("请填写数值，可用科学计数法、NaN 或 ±Inf");
        }
        Ok(())
    }
    pub fn detail(&self) -> String {
        [
            &self.step,
            &self.actual,
            &self.unit,
            &self.expected,
            &self.note,
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" · ")
    }
}
fn number(s: &str) -> bool {
    let s = s.trim().replace('−', "-").replace('∞', "inf");
    s.parse::<f64>().is_ok()
}

impl Anomaly {
    pub fn issue_version<'a>(&'a self, db: &'a Db) -> Option<&'a Id> {
        self.issue
            .as_ref()
            .map(|i| &i.version_id)
            .filter(|id| !id.is_empty())
            .or_else(|| db.runs.get(&self.run_id).map(|r| &r.version_id))
    }
    pub fn issue_kind(&self) -> IssueKind {
        self.issue.as_ref().map_or_else(
            || {
                if self.sample_ref.starts_with("artifacts/error-images/") {
                    IssueKind::Image
                } else {
                    IssueKind::Data
                }
            },
            |i| i.kind,
        )
    }
    pub fn is_sample(&self) -> bool {
        self.issue.is_none() || self.issue_kind() == IssueKind::Image
    }
    pub fn owners<'a>(&'a self, db: &'a Db) -> Vec<&'a Id> {
        if let Some(i) = &self.issue {
            return db
                .experiments
                .get(&i.experiment_id)
                .map(|e| &e.id)
                .into_iter()
                .collect();
        }
        db.links
            .sources(&self.run_id, Role::Uses)
            .filter(|eid| db.experiments.contains_key(*eid))
            .collect()
    }
    pub fn headline(&self) -> String {
        if self.sample_key.is_empty() {
            self.description.clone()
        } else {
            format!("{} · {}", self.sample_key, self.description)
        }
    }
}

/// Check membership on entry. Removing a run from an experiment later must not reassign historical errors.
pub fn check_source(db: &Db, eid: &str, run: &str) -> Result<(), String> {
    if !db.experiments.contains_key(eid) {
        return Err("找不到对应实验".into());
    }
    if !run.is_empty()
        && (!db.runs.contains_key(run) || db.links.find(eid, Role::Uses, run).is_none())
    {
        return Err("请重新选择本实验中的运行".into());
    }
    Ok(())
}
pub fn for_experiment<'a>(db: &'a Db, eid: &str) -> Vec<&'a Anomaly> {
    let mut rows: Vec<_> = db
        .anomalies
        .values()
        .filter(|a| {
            a.issue.as_ref().map_or_else(
                || db.links.find(eid, Role::Uses, &a.run_id).is_some(),
                |i| i.experiment_id == eid,
            )
        })
        .collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.issue.as_ref().map_or(0, |i| i.created_at)));
    rows
}
/// A free-form sample uses the same article and project attachments as every other card.
pub fn sample_article(
    db:&Db, store:&crate::Store, experiment:&str, version:Option<&str>, number:&str,
    doc:crate::studio::Document,
) -> Result<(Id,crate::history::Command),String> {
    use crate::{history::{Change,Command},studio::Content};
    let mut studio=db.project.as_ref().ok_or("请先打开项目")?.studio.clone();
    let mut photo=false;
    let mut body=String::new();
    for block in &doc.blocks {
        match block {
            Content::Picture(path) => {
                crate::studio::image_path(store.root(),path)?;
                photo=true;
                let n=studio.pictures.len()+1;
                studio.pictures.entry(path.clone()).or_insert_with(||format!("失败样例 · 图 {n}"));
            }
            Content::Heading(s) | Content::Paragraph(s) | Content::Formula(s) if body.is_empty() => {
                body=s.trim().to_string();
            }
            Content::Table(rows) if body.is_empty() => {
                body=rows.iter().flatten().find(|s|!s.trim().is_empty()).cloned().unwrap_or_default();
            }
            _ => {}
        }
    }
    if !photo && body.is_empty() {return Err("写下发现或粘贴失败样例后再保存".into());}
    let kind=if photo { IssueKind::Image } else {IssueKind::Text};
    let mut issue=ExperimentIssue::new(experiment,kind);
    issue.version_id=version.unwrap_or_default().into();
    issue.actual=body.clone();
    issue.validate_source(db,"")?;
    let id=crate::new_id(crate::Kind::Anomaly);
    let key=if photo && number.trim().is_empty() {
        let first=doc.blocks.iter().find_map(|b|if let Content::Picture(p)=b {Some(p)}else{None}).unwrap();
        format!("图-{}", &blake3::hash(first.as_bytes()).to_hex()[..12])
    } else {number.trim().to_string()};
    let a=Anomaly {
        id:id.clone(),issue:Some(issue),sample_key:key,run_id:String::new(),sample_ref:String::new(),
        description:if body.is_empty() {"图像样例".into()} else {body.lines().next().unwrap_or_default().chars().take(55).collect()},
        conditions:String::new(),provenance:Default::default(),observed_lineage_id:None,
        observed_graph_node:None,slice_id:None,
    };
    studio.documents.insert(id.clone(),doc);
    let changes=vec![Change::put(db,a),Change::Studio {before:db.project.as_ref().unwrap().studio.clone(),after:studio}];
    Ok((id,Command::new(db,"记录失败样例",changes)))
}
pub fn summary(rows: &[&Anomaly]) -> String {
    IssueKind::ALL
        .into_iter()
        .filter_map(|k| {
            let n = rows.iter().filter(|a| a.issue_kind() == k).count();
            (n > 0).then(|| format!("{} {n}", k.label()))
        })
        .collect::<Vec<_>>()
        .join("  ·  ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{card_library::CardLibrary, workspace, Store};
    #[test]
    fn errors18_samples_belong_to_their_experiment() {
        let dir = crate::testutil::tmpdir("issue-cards");
        let (space, _) = Store::init_space(&dir, "示例").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        let eid = "exp_verify";
        let legacy = db.anomalies["an_cross_1"].clone();
        assert_eq!(legacy.owners(&db).len(), 2);
        assert!(check_source(&db, eid, "run_a1").is_err());
        assert!(check_source(&db, eid, "").is_ok());
        assert!(check_source(&db, eid, "run_a0").is_ok());
        let before = for_experiment(&db, "exp_distinguish").len();
        for kind in IssueKind::ALL {
            let mut a = legacy.clone();
            a.id = crate::new_id(crate::Kind::Anomaly);
            let mut i = ExperimentIssue::new(eid, kind);
            i.actual = "NaN".into();
            if kind != IssueKind::Image {
                a.sample_key.clear();
            }
            if kind == IssueKind::Data {
                a.run_id.clear();
            }
            a.issue = Some(i);
            db.put(a);
        }
        let group = for_experiment(&db, eid);
        assert_eq!(group.len(), 7);
        assert_eq!(for_experiment(&db, "exp_distinguish").len(), before);
        let g = CardLibrary::build(&db);
        let ids = g.library_ids();
        assert!(g.issue_cards.is_empty());
        for a in group {
            assert!(ids.contains(&&a.id));
            assert!(g.neighbours[&a.id].contains(eid));
        }
    }
    #[test]
    fn errors18_numbers_keep_original_precision() {
        for s in [
            "-Inf",
            "+inf",
            "NaN",
            "−∞",
            "0",
            "3.0020e-15",
            "9007199254740993",
        ] {
            assert!(number(s), "{s}");
        }
        assert!(!number("3e"));
        assert!(!number(""));
    }
}
