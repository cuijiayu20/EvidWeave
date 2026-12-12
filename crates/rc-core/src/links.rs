//! 多对多关系（设计.md V5.2 §4.3）。
//!
//! 只允许白名单里的 role；两端种类、所在层级、谁能建，都在这里强制。
//! 归属关系（Card → Model、Run → Version 等）写在实体字段里，不进 links。
//! 引用的实体是否真的存在，由 `validate.rs` 结合 Db 检查。

use crate::model::{is_qualified, is_space_qualified, Author, Id, Kind};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    SourcedFrom,
    Explains,
    Predicts,
    Addresses,
    Concerns,
    Affects,
    RefinesPhenomenon,
    ReliesOn,
    Under,
    Claims,
    Contributes,
    FromPaper,
    Targets,
    Solves,
    Realizes,
    ImplementedBy,
    BorrowsFrom,
    Plans,
    Tests,
    Measures,
    Uses,
    /// 旧版兼容保留；V5.1+ 改动由快照差异与参数差异推导。
    Modifies,
    Implements,
    Challenges,
    Suspects,
    Formalizes,
    Exhibits,
    Answers,
    About,
    Refines,
    Similar,
    Retests,
    CompetesWith,
    CoexistsWith,
    MotivatedBy,
    /// 研究者标注的跨组件关联，不表示计算图的数据流。
    RelatedComponent,
    /// 实验关注的组件，不代表已经执行或验证。
    Investigates,
    BasedOn,
    Anticipates,
    OnSlice,
    ObservedAt,
    TriggeredBy,
    Replicates,
    Extends,
    Cites,
    ComparesWith,
    ImprovesOn,
    Introduces,
    Inspires,
}

/// `uses` 的附加角色：Run 在实验里是对照组还是实验组（R2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunRole {
    Control,
    Treatment,
    Reference,
}

/// `implemented_by` 的附加角色（V5.2 S2）：完整实现 vs 消融变体。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImplRole {
    Full,
    Ablation,
}

impl ImplRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Full => "完整实现",
            Self::Ablation => "消融变体",
        }
    }
}

/// `predicts` 的附加状态（预言 / 已观测）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PredictionState {
    Predicted,
    Observed,
}

impl PredictionState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Predicted => "预言",
            Self::Observed => "已观测",
        }
    }
}

/// links 存在哪一层。项目从不向外引用（R7）：跨层关系只存在空间层。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Project,
    Space,
}

const ANY: &[Kind] = &[
    Kind::Model,
    Kind::Card,
    Kind::Edge,
    Kind::ComputeGraph,
    Kind::Gap,
    Kind::Version,
    Kind::Run,
    Kind::Experiment,
    Kind::Verdict,
    Kind::Claim,
    Kind::Question,
    Kind::Hypothesis,
    Kind::Anomaly,
    Kind::ErrorPattern,
    Kind::Decision,
    Kind::Material,
    Kind::MethodMap,
    Kind::Baseline,
    Kind::Snapshot,
    Kind::Lineage,
    Kind::Trace,
    Kind::Paper,
    Kind::Phenomenon,
    Kind::Solution,
    Kind::Criterion,
    Kind::Dataset,
    Kind::Slice,
    Kind::Comparison,
    Kind::Observation,
    Kind::Prediction,
    Kind::Revision,
    Kind::RunContext,
];

impl Role {
    pub const ALL: [Role; 49] = [
        Role::SourcedFrom,
        Role::Explains,
        Role::Predicts,
        Role::Addresses,
        Role::Concerns,
        Role::Affects,
        Role::RefinesPhenomenon,
        Role::ReliesOn,
        Role::Under,
        Role::Claims,
        Role::Contributes,
        Role::FromPaper,
        Role::Targets,
        Role::Solves,
        Role::Realizes,
        Role::ImplementedBy,
        Role::BorrowsFrom,
        Role::Plans,
        Role::Tests,
        Role::Measures,
        Role::Uses,
        Role::Modifies,
        Role::Implements,
        Role::Challenges,
        Role::Suspects,
        Role::Formalizes,
        Role::Exhibits,
        Role::Answers,
        Role::About,
        Role::Refines,
        Role::Similar,
        Role::Retests,
        Role::CompetesWith,
        Role::CoexistsWith,
        Role::MotivatedBy,
        Role::RelatedComponent,
        Role::Investigates,
        Role::BasedOn,
        Role::Anticipates,
        Role::OnSlice,
        Role::ObservedAt,
        Role::TriggeredBy,
        Role::Replicates,
        Role::Extends,
        Role::Cites,
        Role::ComparesWith,
        Role::ImprovesOn,
        Role::Introduces,
        Role::Inspires,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Role::SourcedFrom => "来源",
            Role::Explains => "解释",
            Role::Predicts => "预言",
            Role::Addresses => "回应",
            Role::Concerns => "涉及",
            Role::Affects => "影响能力",
            Role::RefinesPhenomenon => "细化现象",
            Role::ReliesOn => "依赖假设",
            Role::Under => "约束条件",
            Role::Claims => "论文声称",
            Role::Contributes => "贡献",
            Role::FromPaper => "方法来源",
            Role::Targets => "目标能力",
            Role::Solves => "解决",
            Role::Realizes => "实现能力",
            Role::ImplementedBy => "方案实现",
            Role::BorrowsFrom => "借用组件",
            Role::Plans => "计划纳入",
            Role::Tests => "检验",
            Role::Measures => "测量",
            Role::Uses => "使用",
            Role::Modifies => "修改",
            Role::Implements => "实现路线",
            Role::Challenges => "挑战假设",
            Role::Suspects => "疑似违反",
            Role::Formalizes => "形式化",
            Role::Exhibits => "表现为",
            Role::Answers => "回答",
            Role::About => "关于",
            Role::Refines => "细化为",
            Role::Similar => "同类",
            Role::Retests => "计划复测",
            Role::CompetesWith => "竞争解释",
            Role::CoexistsWith => "可能共同作用",
            Role::MotivatedBy => "改动动机",
            Role::RelatedComponent => "关联组件",
            Role::Investigates => "研究组件",
            Role::BasedOn => "方案依据",
            Role::Anticipates => "预测现象",
            Role::OnSlice => "适用切片",
            Role::ObservedAt => "实测位置",
            Role::TriggeredBy => "实验动机",
            Role::Replicates => "复现实验",
            Role::Extends => "延续实验",
            Role::Cites => "引用文献",
            Role::ComparesWith => "文献对照",
            Role::ImprovesOn => "改进自",
            Role::Introduces => "提出问题",
            Role::Inspires => "启发方案",
        }
    }

    pub fn from_kinds(self) -> &'static [Kind] {
        match self {
            Role::BasedOn => &[Kind::Solution],
            Role::Anticipates => &[Kind::Prediction],
            Role::OnSlice => &[Kind::Prediction, Kind::Observation, Kind::Phenomenon],
            Role::ObservedAt => &[Kind::Observation],
            Role::TriggeredBy => &[Kind::Experiment],
            Role::Replicates => &[Kind::Experiment],
            Role::Extends => &[Kind::Experiment],
            Role::Cites => &[Kind::Paper],
            Role::ComparesWith => &[Kind::Paper],
            Role::ImprovesOn => &[Kind::Paper],
            Role::Introduces => &[Kind::Paper],
            Role::Inspires => &[Kind::Paper],
            Role::SourcedFrom | Role::Refines | Role::Targets => &[Kind::Question],
            Role::Explains | Role::Predicts | Role::CompetesWith | Role::CoexistsWith | Role::Challenges => &[Kind::Hypothesis],
            Role::Addresses => &[Kind::Hypothesis, Kind::Experiment],
            Role::Retests | Role::Investigates => &[Kind::Experiment],
            Role::RelatedComponent => &[Kind::Lineage],
            Role::Concerns => &[Kind::Question, Kind::Hypothesis],
            Role::Affects | Role::RefinesPhenomenon => &[Kind::Phenomenon],
            Role::ReliesOn | Role::Under => &[Kind::Card],
            Role::Claims => &[Kind::Card, Kind::Baseline],
            Role::Contributes => &[Kind::Paper],
            Role::FromPaper => &[Kind::Baseline],
            Role::Solves => &[Kind::Solution],
            Role::Realizes => &[Kind::Solution, Kind::Version],
            Role::MotivatedBy | Role::ImplementedBy | Role::BorrowsFrom | Role::Modifies => &[Kind::Version],
            Role::Plans | Role::Tests | Role::Measures | Role::Uses => &[Kind::Experiment],
            Role::Implements => &[Kind::Lineage, Kind::Baseline, Kind::Card],
            Role::Suspects | Role::Exhibits => &[Kind::Anomaly],
            Role::Formalizes => &[Kind::Criterion],
            Role::Answers => &[Kind::Claim],
            Role::About => &[Kind::Decision],
            Role::Similar => &[Kind::Phenomenon, Kind::ErrorPattern],
        }
    }

    pub fn to_kinds(self) -> &'static [Kind] {
        match self {
            Role::BasedOn => &[Kind::Hypothesis],
            Role::Anticipates => &[Kind::Phenomenon],
            Role::OnSlice => &[Kind::Slice],
            Role::ObservedAt => &[Kind::Lineage],
            Role::TriggeredBy => &[Kind::Observation, Kind::Phenomenon, Kind::Decision],
            Role::Replicates => &[Kind::Experiment],
            Role::Extends => &[Kind::Experiment],
            Role::Cites => &[Kind::Paper],
            Role::ComparesWith => &[Kind::Paper],
            Role::ImprovesOn => &[Kind::Paper],
            Role::Introduces => &[Kind::Question],
            Role::Inspires => &[Kind::Solution],
            Role::SourcedFrom => &[
                Kind::Gap,
                Kind::Phenomenon,
                Kind::Anomaly,
                Kind::ErrorPattern,
                Kind::Inbox,
                Kind::Question,
                Kind::Hypothesis,
                Kind::Verdict,
            ],
            Role::Explains => &[Kind::Phenomenon, Kind::Anomaly],
            Role::MotivatedBy => &[Kind::Phenomenon, Kind::Hypothesis, Kind::Solution],
            Role::Retests | Role::Predicts | Role::RefinesPhenomenon => &[Kind::Phenomenon],
            Role::Addresses | Role::Answers | Role::Refines | Role::Solves => &[Kind::Question],
            Role::Concerns => &[Kind::Card, Kind::Baseline, Kind::Version, Kind::Lineage, Kind::Solution],
            Role::Affects
            | Role::ReliesOn
            | Role::Under
            | Role::Claims
            | Role::Targets
            | Role::Realizes
            | Role::Measures
            | Role::Implements
            | Role::Challenges
            | Role::Suspects
            | Role::Modifies => &[Kind::Card],
            Role::Contributes => &[Kind::Card, Kind::Phenomenon, Kind::Hypothesis],
            Role::FromPaper => &[Kind::Paper],
            Role::ImplementedBy => &[Kind::Solution],
            Role::BorrowsFrom => &[Kind::Lineage, Kind::Version],
            Role::RelatedComponent | Role::Investigates => &[Kind::Lineage],
            Role::Plans => &[Kind::Version],
            Role::CompetesWith | Role::CoexistsWith | Role::Tests | Role::Formalizes => &[Kind::Hypothesis],
            Role::Uses => &[Kind::Run],
            Role::Exhibits | Role::Similar => &[Kind::Phenomenon, Kind::ErrorPattern],
            Role::About => ANY,
        }
    }

    /// 能出现在哪一层。跨项目与项目→空间共享领域卡的关系均允许存于空间层。
    pub fn allowed_in(self, layer: Layer) -> bool {
        match self {
            Role::Refines
            | Role::Similar
            | Role::Cites
            | Role::ComparesWith
            | Role::ImprovesOn
            | Role::Introduces
            | Role::Inspires => layer == Layer::Space,
            Role::SourcedFrom
            | Role::ReliesOn
            | Role::Claims
            | Role::Contributes
            | Role::FromPaper
            | Role::Implements
            | Role::Challenges
            | Role::Suspects => true,
            _ => layer == Layer::Project,
        }
    }

    /// Codex 能否直接建。判定、结论、模式/现象归类及跨项目归纳只能由人确认。
    pub fn codex_may_create(self) -> bool {
        !matches!(
            self,
            Role::BasedOn
                | Role::ObservedAt
                | Role::TriggeredBy
                | Role::CompetesWith
                | Role::CoexistsWith
                | Role::Exhibits
                | Role::Answers
                | Role::About
                | Role::Refines
                | Role::Similar
                | Role::RelatedComponent
        )
    }

    /// V5.1 放宽 `Exhibits` 为多对多，保留此接口供规则检查。
    pub fn from_unique(self) -> bool {
        false
    }

    pub fn symmetric(self) -> bool {
        matches!(
            self,
            Role::Similar | Role::CompetesWith | Role::CoexistsWith | Role::RelatedComponent
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub from: Id,
    pub role: Role,
    pub to: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_role: Option<RunRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impl_role: Option<ImplRole>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ablated_lineages: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_rev: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prediction_state: Option<PredictionState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<crate::evolution::Choice>,
    #[serde(default)]
    pub author: Author,
    #[serde(default)]
    pub created_at: i64,
}

impl Link {
    pub fn new(from: impl Into<Id>, role: Role, to: impl Into<Id>) -> Self {
        Link {
            from: from.into(),
            role,
            to: to.into(),
            run_role: None,
            impl_role: None,
            ablated_lineages: Vec::new(),
            target_rev: None,
            prediction_state: None,
            choice: None,
            author: Author::Human,
            created_at: crate::now_ms(),
        }
    }

    pub fn uses(experiment: impl Into<Id>, run: impl Into<Id>, role: RunRole) -> Self {
        Link {
            run_role: Some(role),
            ..Link::new(experiment, Role::Uses, run)
        }
    }

    pub fn implemented_by(
        version: impl Into<Id>,
        solution: impl Into<Id>,
        role: ImplRole,
        ablated: Vec<Id>,
    ) -> Self {
        Link {
            impl_role: Some(role),
            ablated_lineages: ablated,
            ..Link::new(version, Role::ImplementedBy, solution)
        }
    }

    pub fn with_target_rev(mut self, rev: u32) -> Self {
        self.target_rev = Some(rev);
        self
    }

    pub fn with_prediction(mut self, state: PredictionState) -> Self {
        self.prediction_state = Some(state);
        self
    }

    pub fn by(mut self, author: Author) -> Self {
        self.author = author;
        self
    }

    /// 是否是同一条关系（不看作者和时间；对称关系不看方向）。
    pub fn same_edge(&self, from: &str, role: Role, to: &str) -> bool {
        self.role == role
            && ((self.from == from && self.to == to)
                || (role.symmetric() && self.from == to && self.to == from))
    }

    pub fn touches(&self, id: &str) -> bool {
        self.from == id || self.to == id
    }

    /// 只看 ID 和层级就能判断的约束。
    pub fn check_shape(&self, layer: Layer) -> Result<(), LinkError> {
        let role = self.role;
        let fk = Kind::of_id(&self.from).ok_or_else(|| LinkError::UnknownId(self.from.clone()))?;
        let tk = Kind::of_id(&self.to).ok_or_else(|| LinkError::UnknownId(self.to.clone()))?;
        if !role.from_kinds().contains(&fk) {
            return Err(LinkError::Kind {
                role,
                side: "from",
                kind: fk,
            });
        }
        if !role.to_kinds().contains(&tk) {
            return Err(LinkError::Kind {
                role,
                side: "to",
                kind: tk,
            });
        }
        if !role.allowed_in(layer) {
            return Err(LinkError::Layer { role, layer });
        }
        if self.from == self.to {
            return Err(LinkError::SelfLoop(self.from.clone()));
        }
        match (role, self.run_role) {
            (Role::Uses, None) => return Err(LinkError::MissingRunRole),
            (Role::Uses, Some(_)) | (_, None) => {}
            (_, Some(_)) => return Err(LinkError::StrayRunRole(role)),
        }
        if role != Role::ImplementedBy && (self.impl_role.is_some() || !self.ablated_lineages.is_empty()) {
            return Err(LinkError::StrayImplRole(role));
        }
        if self.choice.as_ref().is_some_and(|c| {
            role != Role::About || c.action.is_claim() || c.title.trim().is_empty()
        }) {
            return Err(LinkError::InvalidChoice);
        }
        if self.author == Author::Codex && !role.codex_may_create() {
            return Err(LinkError::HumanOnly(role));
        }
        match layer {
            Layer::Project => {
                for id in [&self.from, &self.to] {
                    if is_qualified(id) {
                        return Err(LinkError::Outward(id.clone()));
                    }
                }
                if matches!(tk, Kind::Inbox | Kind::Paper) || matches!(fk, Kind::Paper) {
                    return Err(LinkError::Outward(self.to.clone()));
                }
            }
            Layer::Space => check_space_sides(self, fk, tk)?,
        }
        Ok(())
    }
}

/// 空间层：空间自己的实体（收集箱、空间问题、文献卡、共享领域卡）可不带限定（或 `space/`）；
/// 项目里的实体必须带 `proj_x/`。
fn check_space_sides(link: &Link, fk: Kind, tk: Kind) -> Result<(), LinkError> {
    let side_ok = |id: &str, kind: Kind| match kind {
        Kind::Inbox | Kind::Paper => !is_qualified(id) || is_space_qualified(id),
        Kind::Question | Kind::Card => true,
        _ => is_qualified(id) && !is_space_qualified(id),
    };
    for (id, kind) in [(&link.from, fk), (&link.to, tk)] {
        if !side_ok(id, kind) {
            return Err(LinkError::SpaceSide(id.clone()));
        }
    }
    let proj = |id: &str| {
        if is_space_qualified(id) {
            None
        } else {
            id.split_once('/').map(|(p, _)| p.to_string())
        }
    };
    if link.role == Role::Refines && (is_qualified(&link.from) || !is_qualified(&link.to)) {
        return Err(LinkError::SpaceSide(link.to.clone()));
    }
    // 两端都在同一个项目里，就该记在项目层（similar 也要求跨项目）。
    if let (Some(a), Some(b)) = (proj(&link.from), proj(&link.to)) {
        if a == b {
            return Err(LinkError::SameProject(link.from.clone(), link.to.clone()));
        }
    }
    if link.role == Role::Similar
        && !(proj(&link.from).is_some() && proj(&link.to).is_some())
    {
        return Err(LinkError::SpaceSide(link.from.clone()));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LinkError {
    #[error("旧预测连线仅供回看，请新建 prediction 预测卡")]
    LegacyPrediction,
    #[error("请为决策对象指定继续、搁置、放弃或重启")]
    InvalidChoice,
    #[error("已有不同版本或不同取舍，请保留原记录并另行追加")]
    ScopeConflict,
    #[error("无法识别的 ID：{0}")]
    UnknownId(Id),
    #[error("`{role:?}` 的 {side} 端不能是 {kind:?}")]
    Kind {
        role: Role,
        side: &'static str,
        kind: Kind,
    },
    #[error("`{role:?}` 不能出现在 {layer:?} 层")]
    Layer { role: Role, layer: Layer },
    #[error("关系不能指向自己：{0}")]
    SelfLoop(Id),
    #[error("`uses` 必须注明 control、treatment 或 reference")]
    MissingRunRole,
    #[error("只有 `uses` 能带 run_role，`{0:?}` 不能")]
    StrayRunRole(Role),
    #[error("只有 `implemented_by` 能带 impl_role，`{0:?}` 不能")]
    StrayImplRole(Role),
    #[error("`{0:?}` 只能由人建立，Codex 只能提议")]
    HumanOnly(Role),
    #[error("项目里的关系不能指向项目外：{0}")]
    Outward(Id),
    #[error("空间层的这一端写法不对：{0}")]
    SpaceSide(Id),
    #[error("两端在同一个项目里，应记在项目层：{0} / {1}")]
    SameProject(Id, Id),
    #[error("同一条关系已存在，但 run_role 不同：{0} → {1}")]
    RunRoleConflict(Id, Id),
    #[error("{0} 已经独占关系目标 {1}")]
    FromUnique(Id, Id),
}

/// 一层的全部 links。数量不大（千级），线性扫描足够。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkSet {
    links: Vec<Link>,
}

impl LinkSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.links.len()
    }

    pub fn is_empty(&self) -> bool {
        self.links.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Link> {
        self.links.iter()
    }

    pub fn find(&self, from: &str, role: Role, to: &str) -> Option<&Link> {
        self.links.iter().find(|l| l.same_edge(from, role, to))
    }

    /// 加一条。完全重复返回 `Ok(false)`。不检查形状，见 [`LinkSet::insert_checked`]。
    pub fn insert(&mut self, link: Link) -> Result<bool, LinkError> {
        if let Some(old) = self.find(&link.from, link.role, &link.to) {
            if old.choice != link.choice
                || (link.role == Role::OnSlice && old.target_rev != link.target_rev)
            {
                return Err(LinkError::ScopeConflict);
            }
            if old.run_role != link.run_role {
                return Err(LinkError::RunRoleConflict(link.from, link.to));
            }
            return Ok(false);
        }
        if link.role.from_unique() {
            if let Some(old) = self
                .links
                .iter()
                .find(|l| l.role == link.role && l.from == link.from)
            {
                return Err(LinkError::FromUnique(link.from, old.to.clone()));
            }
        }
        self.links.push(link);
        Ok(true)
    }

    pub fn insert_checked(&mut self, link: Link, layer: Layer) -> Result<bool, LinkError> {
        if link.role == Role::Predicts {
            return Err(LinkError::LegacyPrediction);
        }
        link.check_shape(layer)?;
        self.insert(link)
    }

    pub fn remove(&mut self, from: &str, role: Role, to: &str) -> Option<Link> {
        let i = self.links.iter().position(|l| l.same_edge(from, role, to))?;
        Some(self.links.remove(i))
    }

    /// 删除实体时连带删掉它的所有关系，返回被删的（撤销用）。
    pub fn remove_touching(&mut self, id: &str) -> Vec<Link> {
        let (gone, keep) = std::mem::take(&mut self.links)
            .into_iter()
            .partition(|l| l.touches(id));
        self.links = keep;
        gone
    }

    /// `from --role--> ?`
    pub fn targets<'a>(&'a self, from: &'a str, role: Role) -> impl Iterator<Item = &'a Id> + 'a {
        self.links.iter().filter_map(move |l| {
            if l.role != role {
                None
            } else if l.from == from {
                Some(&l.to)
            } else if role.symmetric() && l.to == from {
                Some(&l.from)
            } else {
                None
            }
        })
    }

    /// `? --role--> to`
    pub fn sources<'a>(&'a self, to: &'a str, role: Role) -> impl Iterator<Item = &'a Id> + 'a {
        self.links.iter().filter_map(move |l| {
            if l.role != role {
                None
            } else if l.to == to {
                Some(&l.from)
            } else if role.symmetric() && l.from == to {
                Some(&l.to)
            } else {
                None
            }
        })
    }

    /// 实验用到的 Run 及其角色。
    pub fn runs_of<'a>(&'a self, experiment: &'a str) -> impl Iterator<Item = (&'a Id, RunRole)> + 'a {
        self.links
            .iter()
            .filter(move |l| l.role == Role::Uses && l.from == experiment)
            .map(|l| (&l.to, l.run_role.unwrap_or(RunRole::Reference)))
    }

    /// 方案对应的实现版本及角色（`Full` / `Ablation`）。
    pub fn implementations_of<'a>(
        &'a self,
        solution: &'a str,
    ) -> impl Iterator<Item = (&'a Id, ImplRole, &'a [Id])> + 'a {
        self.links
            .iter()
            .filter(move |l| l.role == Role::ImplementedBy && l.to == solution)
            .map(|l| {
                (
                    &l.from,
                    l.impl_role.unwrap_or(ImplRole::Full),
                    l.ablated_lineages.as_slice(),
                )
            })
    }

    /// 读 `links.jsonl`。坏行跳过，返回 (行号, 原因)。
    pub fn parse_jsonl(text: &str) -> (LinkSet, Vec<(usize, String)>) {
        let mut set = LinkSet::new();
        let mut errors = vec![];
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            match serde_json::from_str::<Link>(line) {
                Ok(link) => {
                    if let Err(e) = set.insert(link) {
                        errors.push((i + 1, e.to_string()));
                    }
                }
                Err(e) => errors.push((i + 1, e.to_string())),
            }
        }
        (set, errors)
    }

    /// 按 (from, role, to) 排序输出，git diff 稳定。
    pub fn to_jsonl(&self) -> String {
        let mut sorted: Vec<&Link> = self.links.iter().collect();
        sorted.sort_by(|a, b| (&a.from, a.role, &a.to).cmp(&(&b.from, b.role, &b.to)));
        let mut out = String::new();
        for l in sorted {
            out.push_str(&serde_json::to_string(l).expect("Link 总能序列化"));
            out.push('\n');
        }
        out
    }
}

impl FromIterator<Link> for LinkSet {
    fn from_iter<I: IntoIterator<Item = Link>>(iter: I) -> Self {
        let mut set = LinkSet::new();
        for l in iter {
            let _ = set.insert(l);
        }
        set
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_tree_component_links_roundtrip_and_keep_their_direction() {
        use Role::{Investigates, RelatedComponent};
        let mut set = LinkSet::new();
        let pair = Link::new("lin_a", RelatedComponent, "lin_b");
        assert_eq!(pair.clone().by(Author::Codex).check_shape(Layer::Project),
            Err(LinkError::HumanOnly(RelatedComponent)));
        assert!(pair.check_shape(Layer::Space).is_err());
        assert!(Link::new("lin_a", RelatedComponent, "lin_a").check_shape(Layer::Project).is_err());
        assert_eq!(set.insert_checked(pair, Layer::Project), Ok(true));
        let reversed = Link::new("lin_b", RelatedComponent, "lin_a");
        assert_eq!(set.insert_checked(reversed, Layer::Project), Ok(false));

        let study = Link::new("exp_1", Investigates, "lin_b");
        assert!(study.check_shape(Layer::Space).is_err());
        assert!(Link::new("lin_b", Investigates, "exp_1").check_shape(Layer::Project).is_err());
        assert_eq!(set.insert_checked(study, Layer::Project), Ok(true));
        let (mut restored, errors) = LinkSet::parse_jsonl(&set.to_jsonl());
        assert!(errors.is_empty());
        assert_eq!(restored.len(), 2);
        assert_eq!(restored.targets("lin_b", RelatedComponent).next().unwrap(), "lin_a");
        assert_eq!(restored.sources("lin_a", RelatedComponent).next().unwrap(), "lin_b");
        assert_eq!(restored.sources("lin_b", Investigates).next().unwrap(), "exp_1");
        assert!(restored.find("lin_b", Investigates, "exp_1").is_none());
        assert!(restored.remove("lin_b", RelatedComponent, "lin_a").is_some());
        assert!(restored.find("lin_a", RelatedComponent, "lin_b").is_none());
    }

    #[test]
    fn whitelist_kinds() {
        let ok = Link::new("h_1", Role::Addresses, "q_1");
        assert!(ok.check_shape(Layer::Project).is_ok());
        let bad = Link::new("h_1", Role::Addresses, "card_1");
        assert!(matches!(
            bad.check_shape(Layer::Project),
            Err(LinkError::Kind { side: "to", .. })
        ));
        let bad = Link::new("clm_1", Role::Answers, "h_1");
        assert!(bad.check_shape(Layer::Project).is_err());
        // V5.2 新增：方案假设可 concerns Solution，版本可 implemented_by Solution。
        assert!(Link::new("h_2", Role::Concerns, "sol_1")
            .check_shape(Layer::Project)
            .is_ok());
        assert!(Link::implemented_by("mv_1", "sol_1", ImplRole::Ablation, vec!["lin_1".into()])
            .check_shape(Layer::Project)
            .is_ok());
    }

    #[test]
    fn uses_needs_run_role() {
        let mut l = Link::new("exp_1", Role::Uses, "run_1");
        assert_eq!(l.check_shape(Layer::Project), Err(LinkError::MissingRunRole));
        l.run_role = Some(RunRole::Control);
        assert!(l.check_shape(Layer::Project).is_ok());
        let mut t = Link::new("exp_1", Role::Tests, "h_1");
        t.run_role = Some(RunRole::Control);
        assert!(t.check_shape(Layer::Project).is_err());
    }

    #[test]
    fn codex_cannot_create_human_roles() {
        let l = Link::new("an_1", Role::Exhibits, "phen_1").by(Author::Codex);
        assert_eq!(
            l.check_shape(Layer::Project),
            Err(LinkError::HumanOnly(Role::Exhibits))
        );
        let l = Link::new("h_1", Role::Concerns, "card_1").by(Author::Codex);
        assert!(l.check_shape(Layer::Project).is_ok());
    }

    #[test]
    fn project_never_points_outward() {
        let l = Link::new("q_1", Role::SourcedFrom, "inb_1");
        assert!(matches!(l.check_shape(Layer::Project), Err(LinkError::Outward(_))));
        let l = Link::new("q_1", Role::SourcedFrom, "proj_b/gap_1");
        assert!(matches!(l.check_shape(Layer::Project), Err(LinkError::Outward(_))));
        let l = Link::new("q_1", Role::Refines, "q_2");
        assert!(matches!(l.check_shape(Layer::Project), Err(LinkError::Layer { .. })));
    }

    #[test]
    fn space_layer_rules() {
        assert!(Link::new("q_s", Role::Refines, "proj_a/q_1")
            .check_shape(Layer::Space)
            .is_ok());
        assert!(Link::new("q_s", Role::Refines, "q_t")
            .check_shape(Layer::Space)
            .is_err());
        assert!(Link::new("proj_a/q_1", Role::SourcedFrom, "inb_1")
            .check_shape(Layer::Space)
            .is_ok());
        assert!(Link::new("proj_a/phen_1", Role::Similar, "proj_b/phen_2")
            .check_shape(Layer::Space)
            .is_ok());
        assert!(Link::new("proj_a/phen_1", Role::Similar, "proj_a/phen_2")
            .check_shape(Layer::Space)
            .is_err());
        assert!(Link::new("q_s", Role::SourcedFrom, "gap_1")
            .check_shape(Layer::Space)
            .is_err());
        assert!(Link::new("proj_a/q_1", Role::SourcedFrom, "proj_a/gap_1")
            .check_shape(Layer::Space)
            .is_err());
        // 空间跨层：基线 from_paper 文献卡，组件 implements 空间领域卡。
        assert!(Link::new("proj_a/bl_1", Role::FromPaper, "paper_1")
            .check_shape(Layer::Space)
            .is_ok());
        assert!(Link::new("proj_a/lin_1", Role::Implements, "card_route_1")
            .check_shape(Layer::Space)
            .is_ok());
        assert!(Link::new("proj_a/h_1", Role::Challenges, "card_assump_1")
            .with_target_rev(2)
            .check_shape(Layer::Space)
            .is_ok());
    }

    #[test]
    fn linkset_dedupe_and_cardinality() {
        let mut s = LinkSet::new();
        assert_eq!(s.insert(Link::uses("exp_1", "run_1", RunRole::Control)), Ok(true));
        assert_eq!(s.insert(Link::uses("exp_1", "run_1", RunRole::Control)), Ok(false));
        assert!(matches!(
            s.insert(Link::uses("exp_1", "run_1", RunRole::Treatment)),
            Err(LinkError::RunRoleConflict(..))
        ));
        assert_eq!(s.insert(Link::uses("exp_2", "run_1", RunRole::Control)), Ok(true));
        assert_eq!(s.sources("run_1", Role::Uses).count(), 2);

        // V5.1：同一异常可体现多个现象（多对多）。
        assert_eq!(s.insert(Link::new("an_1", Role::Exhibits, "phen_1")), Ok(true));
        assert_eq!(s.insert(Link::new("an_1", Role::Exhibits, "phen_2")), Ok(true));
    }

    #[test]
    fn symmetric_similar() {
        let mut s = LinkSet::new();
        s.insert(Link::new("proj_a/phen_1", Role::Similar, "proj_b/phen_2"))
            .unwrap();
        assert_eq!(
            s.insert(Link::new("proj_b/phen_2", Role::Similar, "proj_a/phen_1")),
            Ok(false)
        );
        assert_eq!(
            s.targets("proj_b/phen_2", Role::Similar).collect::<Vec<_>>(),
            vec!["proj_a/phen_1"]
        );
    }

    #[test]
    fn jsonl_roundtrip_is_stable() {
        let mut s = LinkSet::new();
        s.insert(Link::new("h_2", Role::Addresses, "q_1")).unwrap();
        s.insert(Link::uses("exp_1", "run_1", RunRole::Treatment)).unwrap();
        s.insert(Link::new("h_1", Role::Addresses, "q_1")).unwrap();
        let text = s.to_jsonl();
        assert!(text.starts_with("{\"from\":\"exp_1\""));
        let (back, errs) = LinkSet::parse_jsonl(&format!("{text}\nnot json\n"));
        assert_eq!(errs.len(), 1);
        assert_eq!(back.to_jsonl(), text);
    }

    #[test]
    fn remove_touching_returns_removed() {
        let mut s = LinkSet::new();
        s.insert(Link::new("h_1", Role::Addresses, "q_1")).unwrap();
        s.insert(Link::new("h_1", Role::Concerns, "card_1")).unwrap();
        s.insert(Link::new("h_2", Role::Addresses, "q_1")).unwrap();
        let gone = s.remove_touching("h_1");
        assert_eq!(gone.len(), 2);
        assert_eq!(s.len(), 1);
    }
}
