//! 实体定义（设计.md V5.2 §4.2）。
//!
//! 归属关系（Card → Model、Run → Version、Verdict → Experiment、Anomaly → Run、
//! Version → Baseline、Trace → Run）写在实体自己的字段里；
//! 多对多关系一律放在 links（见 `links.rs`）；状态和版本净改动由 `derive.rs` 推导。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub type Id = String;

/// 实体种类。ID 前缀和存储目录都由它决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Space,
    Project,
    Model,
    Card,
    Edge,
    ComputeGraph,
    Gap,
    Version,
    Run,
    Experiment,
    Verdict,
    Claim,
    Question,
    Hypothesis,
    Anomaly,
    ErrorPattern,
    Decision,
    Inbox,
    Material,
    // V5.2 新增实体（M2a / M2b）
    MethodMap,
    Baseline,
    Snapshot,
    Lineage,
    Trace,
    Paper,
    DomainRev,
    Phenomenon,
    Solution,
    Criterion,
    Dataset,
    Slice,
    Comparison,
    Observation,
    Prediction,
    Revision,
    RunContext,
}

impl Kind {
    pub const ALL: [Kind; 36] = [
        Kind::Space,
        Kind::Project,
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
        Kind::Inbox,
        Kind::Material,
        Kind::MethodMap,
        Kind::Baseline,
        Kind::Snapshot,
        Kind::Lineage,
        Kind::Trace,
        Kind::Paper,
        Kind::DomainRev,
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

    pub fn prefix(self) -> &'static str {
        match self {
            Kind::Space => "sp",
            Kind::Project => "proj",
            Kind::Model => "model",
            Kind::Card => "card",
            Kind::Edge => "edge",
            Kind::ComputeGraph => "cg",
            Kind::Gap => "gap",
            Kind::Version => "mv",
            Kind::Run => "run",
            Kind::Experiment => "exp",
            Kind::Verdict => "vd",
            Kind::Claim => "clm",
            Kind::Question => "q",
            Kind::Hypothesis => "h",
            Kind::Anomaly => "an",
            Kind::ErrorPattern => "ep",
            Kind::Decision => "dec",
            Kind::Inbox => "inb",
            Kind::Material => "mat",
            Kind::MethodMap => "mm",
            Kind::Baseline => "bl",
            Kind::Snapshot => "snap",
            Kind::Lineage => "lin",
            Kind::Trace => "tr",
            Kind::Paper => "paper",
            Kind::DomainRev => "drev",
            Kind::Phenomenon => "phen",
            Kind::Solution => "sol",
            Kind::Criterion => "crit",
            Kind::Dataset => "ds",
            Kind::Slice => "sl",
            Kind::Comparison => "cmp",
            Kind::Observation => "obs",
            Kind::Prediction => "pred",
            Kind::Revision => "rev",
            Kind::RunContext => "ctx",
        }
    }

    pub fn dir(self) -> &'static str {
        match self {
            Kind::Space => "spaces",
            Kind::Project => "projects",
            Kind::Model => "models",
            Kind::Card => "cards",
            Kind::Edge => "edges",
            Kind::ComputeGraph => "graphs",
            Kind::Gap => "gaps",
            Kind::Version => "versions",
            Kind::Run => "runs",
            Kind::Experiment => "experiments",
            Kind::Verdict => "verdicts",
            Kind::Claim => "claims",
            Kind::Question => "questions",
            Kind::Hypothesis => "hypotheses",
            Kind::Anomaly => "anomalies",
            Kind::ErrorPattern => "patterns",
            Kind::Decision => "decisions",
            Kind::Inbox => "inbox",
            Kind::Material => "materials",
            Kind::MethodMap => "method_maps",
            Kind::Baseline => "baselines",
            Kind::Snapshot => "snapshots",
            Kind::Lineage => "lineages",
            Kind::Trace => "traces",
            Kind::Paper => "papers",
            Kind::DomainRev => "domain",
            Kind::Phenomenon => "phenomena",
            Kind::Solution => "solutions",
            Kind::Criterion => "criteria",
            Kind::Dataset => "datasets",
            Kind::Slice => "slices",
            Kind::Comparison => "comparisons",
            Kind::Observation => "observations",
            Kind::Prediction => "predictions",
            Kind::Revision => "revisions",
            Kind::RunContext => "run_contexts",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Space => "空间",
            Kind::Project => "项目",
            Kind::Model => "模型",
            Kind::Card => "卡片",
            Kind::Edge => "连线",
            Kind::ComputeGraph => "计算图",
            Kind::Gap => "差距",
            Kind::Version => "版本",
            Kind::Run => "运行",
            Kind::Experiment => "实验",
            Kind::Verdict => "判定",
            Kind::Claim => "结论",
            Kind::Question => "问题",
            Kind::Hypothesis => "假设",
            Kind::Anomaly => "异常",
            Kind::ErrorPattern => "错误模式",
            Kind::Decision => "决策",
            Kind::Inbox => "收集箱",
            Kind::Material => "材料",
            Kind::MethodMap => "方法与流程",
            Kind::Baseline => "基线",
            Kind::Snapshot => "结构快照",
            Kind::Lineage => "组件谱系",
            Kind::Trace => "运行轨迹",
            Kind::Paper => "文献",
            Kind::DomainRev => "领域卡修订",
            Kind::Phenomenon => "现象",
            Kind::Solution => "方案",
            Kind::Criterion => "判据",
            Kind::Dataset => "数据集",
            Kind::Slice => "切片",
            Kind::Comparison => "评测比较",
            Kind::Observation => "观察",
            Kind::Prediction => "预测",
            Kind::Revision => "结论与决策沿革",
            Kind::RunContext => "运行条件",
        }
    }

    /// 由 ID 推出种类。限定 ID（`proj_x/q_y` 或 `space/card_1`）取 `/` 之后的部分。
    pub fn of_id(id: &str) -> Option<Kind> {
        let local = id.rsplit('/').next().unwrap_or(id);
        let prefix = local.split('_').next()?;
        Kind::ALL.into_iter().find(|k| k.prefix() == prefix)
    }
}

pub fn is_qualified(id: &str) -> bool {
    id.contains('/')
}

pub fn is_space_qualified(id: &str) -> bool {
    id.starts_with("space/")
}

// ---------- 通用值类型 ----------

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Pos {
    pub x: f32,
    pub y: f32,
}

impl Pos {
    pub const fn new(x: f32, y: f32) -> Self {
        Pos { x, y }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    #[default]
    Human,
    Codex,
}

/// 节点/卡片的来源性质（论文明示 / 研究者推断 / 原文未说明）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProvenanceOrigin {
    #[default]
    PaperExplicit,
    Inferred,
    Unspecified,
}

impl ProvenanceOrigin {
    pub fn label(self) -> &'static str {
        match self {
            Self::PaperExplicit => "原文明确",
            Self::Inferred => "研究者推断",
            Self::Unspecified => "未说明",
        }
    }
}

/// 概念卡角色（领域模型 & 理想模型）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardRole {
    Direction,
    Route,
    Mechanism,
    Assumption,
    Capability,
    Condition,
    Constraint,
}

impl CardRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Direction => "研究方向",
            Self::Route => "技术路线",
            Self::Mechanism => "适应机制",
            Self::Assumption => "基本假设",
            Self::Capability => "理想能力",
            Self::Condition => "任务条件",
            Self::Constraint => "现实约束",
        }
    }
}

/// 能力达成标准 / 现实约束阈值方向。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThresholdDir {
    /// 越高越好（如召回率 >= target）。
    #[default]
    Ge,
    /// 越低越好（如延迟 <= target）。
    Le,
    /// 相对基线的最大允许下降（如退化 <= target）。
    MaxDrop,
}

impl ThresholdDir {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Ge => "≥",
            Self::Le => "≤",
            Self::MaxDrop => "最大退化 ≤",
        }
    }

    pub fn satisfied(self, actual: f64, target: f64, baseline: Option<f64>) -> bool {
        match self {
            Self::Ge => actual >= target,
            Self::Le => actual <= target,
            Self::MaxDrop => match baseline {
                Some(b) => (b - actual) <= target,
                None => actual >= target,
            },
        }
    }
}

/// 结构化达成标准或现实约束阈值（V5.1 / V5.2 S5）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricCriterion {
    pub metric: String,
    pub slice_id: Id,
    #[serde(default = "one_u32")]
    pub slice_version: u32,
    pub target: f64,
    #[serde(default)]
    pub direction: ThresholdDir,
}

fn one_u32() -> u32 {
    1
}

/// 带出处的值的状态（D8）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldStatus {
    Confirmed,
    #[default]
    Unverified,
    Missing,
    Conflict,
}

/// 结构化出处（R9）：能点回材料原文，材料 hash 变了就能发现过期。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceRef {
    pub material_id: Id,
    pub snapshot_hash: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sourced {
    pub value: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceRef>,
    #[serde(default)]
    pub status: FieldStatus,
    /// 冲突时保留的其他候选值。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<Sourced>,
}

impl Sourced {
    pub fn confirmed(value: impl Into<Value>) -> Self {
        Sourced { value: value.into(), source: None, status: FieldStatus::Confirmed, candidates: vec![] }
    }
    pub fn unverified(value: impl Into<Value>) -> Self {
        Sourced { value: value.into(), source: None, status: FieldStatus::Unverified, candidates: vec![] }
    }
    pub fn missing() -> Self {
        Sourced { value: Value::Null, source: None, status: FieldStatus::Missing, candidates: vec![] }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    #[default]
    Paragraph,
    Heading,
    Bullet,
    Code,
    Quote,
}

/// 正文块，ID 稳定（D10）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub id: Id,
    #[serde(default)]
    pub kind: BlockKind,
    pub text: String,
}

/// 项目内嵌的只读领域卡引用快照（V5.2 S1：脱离空间仍能完整自证）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DomainCardPin {
    pub card_id: Id,
    /// Only filled when the researcher explicitly states where this assumption fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_conditions: Option<String>,
    #[serde(default = "one_u32")]
    pub rev: u32,
    pub title: String,
    pub excerpt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceRef>,
}

// ---------- 空间层 ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectRef {
    pub id: Id,
    /// 相对空间文件夹的路径，或绝对路径（项目可以放在空间外）。
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Space {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub projects: Vec<ProjectRef>,
    /// 总画布上项目卡和空间问题的位置。
    #[serde(default)]
    pub board_layout: BTreeMap<Id, Pos>,
    /// 空间级共享领域模型（V5.1 A3）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain_model_id: Option<Id>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InboxItem {
    pub id: Id,
    pub content: String,
    #[serde(default)]
    pub attachments: Vec<String>,
    pub created_at: i64,
}

/// 文献卡（V5.1 A4）：属空间，提炼一个启示、一个思路、一个解释。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paper {
    pub id: Id,
    pub title: String,
    #[serde(default)]
    pub authors: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u32>,
    #[serde(default)]
    pub venue: String,
    #[serde(default)]
    pub inspiration: String,
    #[serde(default)]
    pub idea: String,
    #[serde(default)]
    pub explanation: String,
    #[serde(default)]
    pub material_ids: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceRef>,
    pub created_at: i64,
}

/// 空间共享领域卡的只读修订快照（V5.1 第 12 项：按引用留版）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DomainRevision {
    pub id: Id,
    pub card_id: Id,
    pub rev: u32,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<CardRole>,
    #[serde(default)]
    pub body: Vec<Block>,
    #[serde(default)]
    pub fields: BTreeMap<String, Sourced>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ProvenanceOrigin>,
    pub created_at: i64,
}

// ---------- 项目层 ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    #[serde(default,skip_serializing_if="crate::studio::Studio::empty")]
    pub studio:crate::studio::Studio,
    pub id: Id,
    pub name: String,
    pub domain_model_id: Id,
    pub ideal_model_id: Id,
    #[serde(default)]
    pub run_roots: Vec<String>,
    #[serde(default = "schema_version")]
    pub schema_version: u32,
}

pub fn schema_version() -> u32 {
    crate::SCHEMA_VERSION
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelKind {
    Domain,
    Ideal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub id: Id,
    pub kind: ModelKind,
    pub root_card_id: Id,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortDir {
    In,
    Out,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Port {
    pub id: Id,
    pub name: String,
    pub dir: PortDir,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub id: Id,
    pub model_id: Id,
    /// 父卡（嵌套）。根卡为 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Id>,
    pub title: String,
    /// 跨模型检索用的组件类型标签（D5）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_type: Option<String>,
    #[serde(default)]
    pub ports: Vec<Port>,
    #[serde(default)]
    pub fields: BTreeMap<String, Sourced>,
    #[serde(default)]
    pub body: Vec<Block>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compute_graph_id: Option<Id>,
    #[serde(default)]
    pub pos: Pos,
    /// 概念卡角色（V5.1）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<CardRole>,
    /// 修订号（空间领域卡按引用留版用）。
    #[serde(default = "one_u32")]
    pub rev: u32,
    /// 来源标记：原文明确 / 研究者推断 / 未说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ProvenanceOrigin>,
    /// 项目内补充的领域卡标记（可无损提升至空间）。
    #[serde(default)]
    pub supplement: bool,
    /// 理想能力达成标准或现实约束阈值（V5.1 / V5.2 S5）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criterion_target: Option<MetricCriterion>,
    /// 任务条件卡绑定的切片 ID（V5.1 A6）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slice_id: Option<Id>,
}

impl Card {
    pub fn excerpt(&self) -> String {
        let text = self
            .body
            .iter()
            .map(|b| b.text.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() {
            self.title.clone()
        } else {
            text
        }
    }

    pub fn to_pin(&self) -> DomainCardPin {
        DomainCardPin {
            card_id: self.id.clone(),
            failure_conditions: None,
            rev: self.rev,
            title: self.title.clone(),
            excerpt: self.excerpt(),
            source: self.fields.values().find_map(|s| s.source.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortRef {
    pub card: Id,
    pub port: Id,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeStyle {
    Dataflow,
    Relation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub id: Id,
    pub model_id: Id,
    pub from: PortRef,
    pub to: PortRef,
    pub style: EdgeStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeRef {
    pub repo: String,
    pub commit: String,
    pub file: String,
    pub symbol: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: Id,
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_ref: Option<CodeRef>,
}

/// 旧卡片直接引用的计算图；基线快照中的算子图使用 `StaticComputeGraph`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputeGraph {
    pub id: Id,
    pub card_id: Id,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<(Id, Id)>,
}

// ---------- M2a：方法与流程（抽象）----------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MethodMapKind {
    Architecture,
    #[default]
    Flowchart,
    Hybrid,
}

impl MethodMapKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Architecture => "架构图",
            Self::Flowchart => "流程图",
            Self::Hybrid => "架构＋流程",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MethodNodeKind {
    Module,
    #[default]
    Step,
    Decision,
    Start,
    End,
}

impl MethodNodeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Module => "模块",
            Self::Step => "步骤",
            Self::Decision => "条件判断",
            Self::Start => "起点",
            Self::End => "结束",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MethodNode {
    pub id: Id,
    /// 父节点（支持多层嵌套架构/子流程下钻，顶层为 None）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Id>,
    pub title: String,
    #[serde(default)]
    pub kind: MethodNodeKind,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub origin: ProvenanceOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<SourceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_ref: Option<CodeRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_condition: Option<String>,
    #[serde(default)]
    pub pos: Pos,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MethodEdge {
    pub id: Id,
    pub from: Id,
    pub to: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default)]
    pub is_loop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_condition: Option<String>,
    #[serde(default)]
    pub origin: ProvenanceOrigin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImplTarget {
    Component { lineage_id: Id },
    Code { code_ref: CodeRef },
    Script { path: String, detail: String },
    Service { endpoint: String, detail: String },
}

impl ImplTarget {
    pub fn label(&self) -> String {
        match self {
            Self::Component { lineage_id } => format!("组件 {lineage_id}"),
            Self::Code { code_ref } => format!("代码 {}:{} ({})", code_ref.file, code_ref.line, code_ref.symbol),
            Self::Script { path, detail } => format!("脚本 {path} · {detail}"),
            Self::Service { endpoint, detail } => format!("服务 {endpoint} · {detail}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImplMapping {
    pub id: Id,
    pub node_id: Id,
    pub baseline_id: Id,
    pub version_id: Id,
    pub target: ImplTarget,
    #[serde(default)]
    pub note: String,
}

/// 方法与流程（V5.2 第 22 项）：可在没有基线时独立起草架构图或流程图，并跨版本映射到实现。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MethodMap {
    pub id: Id,
    pub title: String,
    #[serde(default)]
    pub kind: MethodMapKind,
    /// 可选：归属的基线或模型版本（每个基线/版本可有自己独立的抽象架构图）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_id: Option<Id>,
    #[serde(default)]
    pub paper_ids: Vec<Id>,
    #[serde(default)]
    pub solution_ids: Vec<Id>,
    #[serde(default)]
    pub nodes: Vec<MethodNode>,
    #[serde(default)]
    pub edges: Vec<MethodEdge>,
    #[serde(default)]
    pub mappings: Vec<ImplMapping>,
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

impl MethodMap {
    /// 返回缺少退出条件的回路边或条件节点。
    pub fn unspecified_loop_exits(&self) -> Vec<(&MethodEdge, Option<&MethodNode>)> {
        self.edges
            .iter()
            .filter(|e| {
                if !e.is_loop {
                    return false;
                }
                let edge_ok = e.exit_condition.as_deref().is_some_and(|s| !s.trim().is_empty());
                let from_ok = self
                    .nodes
                    .iter()
                    .find(|n| n.id == e.from)
                    .and_then(|n| n.exit_condition.as_deref())
                    .is_some_and(|s| !s.trim().is_empty());
                !(edge_ok || from_ok)
            })
            .map(|e| (e, self.nodes.iter().find(|n| n.id == e.from)))
            .collect()
    }
}

// ---------- M2a：独立基线、只读结构快照、lin_ 注记 ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportedMetric {
    pub metric: String,
    pub slice_label: String,
    pub value: Sourced,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Baseline {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    /// 「仅论文」基线（无本地代码与 Run）。
    #[serde(default)]
    pub paper_only: bool,
    #[serde(default)]
    pub reported_metrics: Vec<ReportedMetric>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_version_id: Option<Id>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselineComponent {
    pub lineage_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_lineage_id: Option<Id>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_type: Option<String>,
    #[serde(default)]
    pub ports: Vec<Port>,
    #[serde(default)]
    pub params: BTreeMap<String, Sourced>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_ref: Option<CodeRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_graph_id: Option<Id>,
    #[serde(default)]
    pub default_pos: Pos,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotEdge {
    pub id: Id,
    pub from_lin: Id,
    pub from_port: String,
    pub to_lin: Id,
    pub to_port: String,
    #[serde(default = "default_dataflow")]
    pub style: EdgeStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

fn default_dataflow() -> EdgeStyle {
    EdgeStyle::Dataflow
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaticComputeGraph {
    pub id: Id,
    pub lineage_id: Id,
    #[serde(default)]
    pub commit: String,
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub edges: Vec<(Id, Id)>,
}

/// 只读结构快照（V5.1 / V5.2 S3）：相同结构可跨版本复用，拖动布局或改备注不得改写快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructureSnapshot {
    pub id: Id,
    pub baseline_id: Id,
    pub hash: String,
    #[serde(default)]
    pub components: Vec<BaselineComponent>,
    #[serde(default)]
    pub edges: Vec<SnapshotEdge>,
    #[serde(default)]
    pub graphs: Vec<StaticComputeGraph>,
    pub created_at: i64,
}

impl StructureSnapshot {
    pub fn compute_hash(&self) -> String {
        #[derive(Serialize)]
        struct Canonical<'a> {
            baseline_id: &'a str,
            components: &'a [BaselineComponent],
            edges: &'a [SnapshotEdge],
            graphs: &'a [StaticComputeGraph],
        }
        let bytes = serde_json::to_vec(&Canonical {
            baseline_id: &self.baseline_id,
            components: &self.components,
            edges: &self.edges,
            graphs: &self.graphs,
        })
        .unwrap_or_default();
        blake3::hash(&bytes).to_hex().to_string()
    }
}

/// 快照外的组件注记与画布坐标（按 `lin_` 索引，修改不破坏只读快照）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineageMeta {
    pub id: Id,
    pub baseline_id: Id,
    #[serde(default)]
    pub pos: Pos,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub body: Vec<Block>,
}

/// 动态前向张量与反向梯度 Trace（V5.2 S4：归属 Run，按 `(run_id, sample_key, target, graph_id)` 索引）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    pub id: Id,
    pub run_id: Id,
    pub sample_key: String,
    pub target: String,
    pub graph_id: Id,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub node_stats: BTreeMap<Id, Value>,
    pub created_at: i64,
}

// ---------- 差距、版本、运行与切片 ----------

/// 差距观察正文，项目内唯一，两个模型页共用（D6）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GapDoc {
    #[serde(default)]
    pub body: Vec<Block>,
}

/// 差距：GapDoc 里一个锚点块，带两侧卡片引用与空间领域卡本地摘录（V5.2 S1）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gap {
    pub id: Id,
    pub block_id: Id,
    pub title: String,
    #[serde(default)]
    pub domain_cards: Vec<Id>,
    #[serde(default)]
    pub ideal_cards: Vec<Id>,
    #[serde(default)]
    pub domain_pins: Vec<DomainCardPin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BorrowRef {
    pub baseline_id: Id,
    pub version_id: Id,
    #[serde(default)]
    pub lineage_ids: Vec<Id>,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_lin: Option<Id>,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceRef>,
}

/// 模型版本（D3 / V5.2）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelVersion {
    pub id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub commit: String,
    #[serde(default)]
    pub params: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_hash: Option<String>,
    /// 工作区有未提交改动。
    #[serde(default)]
    pub dirty: bool,
    pub fingerprint: String,
    #[serde(default)]
    pub note: String,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<Id>,
    /// 该版本对应的独立抽象架构/流程图 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method_map_id: Option<Id>,
    /// 明确的改动记录条目（“改了什么”）。
    #[serde(default)]
    pub changes_summary: Vec<String>,
    #[serde(default)]
    pub borrows_from: Vec<BorrowRef>,
    #[serde(default)]
    pub planned_changes: Vec<PlannedChange>,
}

impl ModelVersion {
    /// Legacy recorders hashed the empty patch for untracked-only changes.
    pub fn reproducible(&self) -> bool {
        !self.dirty || valid_patch(self.diff_hash.as_deref())
    }
    pub fn is_baseline(&self) -> bool {
        self.parent_id.is_none() && (self.label.is_some() || self.baseline_id.is_some())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    /// rc 运行记录器实时记录。
    Rc,
    /// Codex 事后整理，可信度低一档。
    Codex,
    #[default]
    Manual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Artifact {
    pub path: String,
    pub hash: String,
}

/// Run 下可单独引用的切片评测记录（V5.1 第 13 项 & V5.2 S4：只增不改 `eval_id`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalRecord {
    pub eval_id: Id,
    pub dataset_id: Id,
    #[serde(default)]
    pub dataset_version: String,
    pub slice_id: Id,
    #[serde(default = "one_u32")]
    pub slice_version: u32,
    pub metric: String,
    #[serde(default)]
    pub protocol: String,
    pub value: f64,
    #[serde(default)]
    pub sample_count: u32,
    #[serde(default)]
    pub eval_script_version: String,
    #[serde(default)]
    pub created_at: i64,
}

pub(crate) fn valid_patch(hash: Option<&str>) -> bool {
    hash.is_some_and(|h| !h.trim().is_empty() && h != "e4a6a0577479b2b4")
}

/// Immutable evidence from the recorder. A version selected by the user is
/// a separate assertion and can disagree with this snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedCode {
    pub commit: String,
    pub dirty: bool,
    pub diff_hash: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
}
impl RecordedCode {
    pub fn identifiable(&self) -> bool {
        !matches!(self.commit.trim(), "" | "unknown") &&
            (!self.dirty || valid_patch(self.diff_hash.as_deref()))
    }
    pub fn warning(&self, v: &ModelVersion) -> Option<&'static str> {
        if !self.identifiable() { return Some("运行缺少可靠的 Git 提交或改动快照，请核对源码"); }
        let (a,b) = (self.commit.trim(), v.commit.trim());
        if matches!(b, "" | "unknown") { return Some("关联版本未登记 Git 提交"); }
        let short = a.len().min(b.len()) >= 7 && (a.starts_with(b) || b.starts_with(a));
        if a != b && !short { return Some("实际运行的 Git 提交与关联版本不同"); }
        if self.dirty != v.dirty || self.diff_hash != v.diff_hash {
            return Some("实际运行的未提交改动与关联版本不同");
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded_code: Option<RecordedCode>,
    pub id: Id,
    pub version_id: Id,
    pub seed: i64,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub metrics: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curves_ref: Option<String>,
    #[serde(default)]
    pub artifacts: Vec<Artifact>,
    #[serde(default)]
    pub provenance: Provenance,
    /// rc 还没 finish 时为 false。
    #[serde(default = "yes")]
    pub finished: bool,
    pub started_at: i64,
    /// 切片评测记录（只增不改，供 Verdict 精确引用 `eval_id`）。
    #[serde(default)]
    pub evals: Vec<EvalRecord>,
    /// 切片升版需重新推理时指向原 Run。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_run_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rerun_scope: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dataset {
    pub id: Id,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SliceRevision {
    pub version: u32,
    pub rule: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slice {
    pub id: Id,
    pub name: String,
    pub dataset_id: Id,
    #[serde(default)]
    pub dataset_version: String,
    #[serde(default = "one_u32")]
    pub version: u32,
    pub rule: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub previous_versions: Vec<SliceRevision>,
}

// ---------- 实验、判定、结论、问题、假设、方案、现象 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExperimentKind {
    Change,
    Comparison,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExperimentPurpose {
    Measure,
    Reproduce,
    Diagnose,
    Distinguish,
    #[default]
    Compare,
    Ablation,
    Robustness,
}

impl ExperimentPurpose {
    pub fn label(self) -> &'static str {
        match self {
            Self::Measure => "测量",
            Self::Reproduce => "复现",
            Self::Diagnose => "诊断",
            Self::Distinguish => "区分",
            Self::Compare => "对比",
            Self::Ablation => "消融",
            Self::Robustness => "鲁棒",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Figure {
    pub id: Id,
    pub title: String,
    pub path: String,
}

/// 实验（R1：与结果记录合并，设计 + 结果两段）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Experiment {
    pub id: Id,
    pub seq: u32,
    pub kind: ExperimentKind,
    pub title: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default)]
    pub purpose_kind: ExperimentPurpose,
    #[serde(default)]
    pub design: Vec<Block>,
    #[serde(default)]
    pub result: Vec<Block>,
    #[serde(default)]
    pub figures: Vec<Figure>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerdictKind {
    Supports,
    Weakens,
    Indistinct,
}

impl VerdictKind {
    pub fn label(self) -> &'static str {
        match self {
            VerdictKind::Supports => "支持",
            VerdictKind::Weakens => "削弱",
            VerdictKind::Indistinct => "暂时无法区分",
        }
    }
}

/// 判定（R1：独立实体）。只能由人写；支持精确引用 `eval_id` 并内嵌领域卡只读摘录（V5.2 S1/S4）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub id: Id,
    pub experiment_id: Id,
    pub hypothesis_id: Id,
    pub verdict: VerdictKind,
    /// 至少一项运行、评测、图表、比较（含两侧评测）或本实验观察。
    pub evidence: Vec<Id>,
    #[serde(default)]
    pub conditions: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub author: Author,
    #[serde(default)]
    pub domain_pins: Vec<DomainCardPin>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Claim {
    pub id: Id,
    pub seq: u32,
    pub statement: String,
    #[serde(default)]
    pub scope: String,
    pub verdict_ids: Vec<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub figure_ids: Vec<Id>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    #[default]
    Exploratory,
    Scientific,
}

impl QuestionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Exploratory => "探索问题",
            Self::Scientific => "科学问题",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub id: Id,
    pub seq: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Id>,
    #[serde(default)]
    pub kind: QuestionKind,
    pub title: String,
    #[serde(default)]
    pub body: Vec<Block>,
    #[serde(default)]
    pub closed: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HypothesisKind {
    #[default]
    Cause,
    Solution,
}

impl HypothesisKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cause => "成因假设",
            Self::Solution => "方案假设",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HypothesisOrigin {
    Prior,
    #[default]
    Own,
}

impl HypothesisOrigin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Prior => "前人解释",
            Self::Own => "自己提出",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hypothesis {
    pub id: Id,
    pub seq: u32,
    #[serde(default)]
    pub kind: HypothesisKind,
    #[serde(default)]
    pub origin: HypothesisOrigin,
    pub statement: String,
    #[serde(default)]
    pub predictions: Vec<String>,
    pub created_at: i64,
}

/// 方案卡（V5.1 A2）：独立于具体版本存在，可跨多个版本和基线验证。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Solution {
    pub id: Id,
    pub seq: u32,
    pub title: String,
    #[serde(default)]
    pub intent: String,
    #[serde(default)]
    pub mechanism: String,
    #[serde(default)]
    pub expected_effect: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhenomenonLevel {
    Paper,
    #[default]
    Own,
}

impl PhenomenonLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Paper => "论文现象（粗）",
            Self::Own => "自己现象（细）",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoveltyKind {
    Known,
    #[default]
    Unknown,
}

impl NoveltyKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Known => "领域已知",
            Self::Unknown => "领域未知",
        }
    }
}

/// 现象（V5.1 A1：合并原 ErrorPattern，区分论文粗现象与自己细现象）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Phenomenon {
    pub id: Id,
    pub title: String,
    pub statement: String,
    #[serde(default)]
    pub level: PhenomenonLevel,
    #[serde(default)]
    pub novelty: NoveltyKind,
    #[serde(default)]
    pub novelty_basis: String,
    #[serde(default)]
    pub conditions: String,
    #[serde(default)]
    pub boundary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_block_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<SourceRef>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Anomaly {
    /// Older sample records are scoped by their run. New entries belong to one experiment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<crate::issues::ExperimentIssue>,
    pub id: Id,
    pub run_id: Id,
    /// 数据集 + 样本 ID，用来跨版本认出同一个样本（R8）。
    pub sample_key: String,
    #[serde(default)]
    pub sample_ref: String,
    pub description: String,
    #[serde(default)]
    pub provenance: Provenance,
    /// 实测观测位置（区别于假设阶段怀疑的 `concerns`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_lineage_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_graph_node: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slice_id: Option<Id>,
    #[serde(default)]
    pub conditions: String,
}

/// 兼容 M1 旧数据读取；V5.1+ 新数据使用 `Phenomenon`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorPattern {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// 判据卡（V5.1 §3.7：三层表述——现象层 / 数学关系层 / 抽象表述层）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Criterion {
    pub id: Id,
    pub title: String,
    #[serde(default)]
    pub phenomenon_layer: String,
    #[serde(default)]
    pub math_layer: String,
    #[serde(default)]
    pub abstract_layer: String,
    #[serde(default)]
    pub variables: String,
    #[serde(default)]
    pub applicable_conditions: String,
    #[serde(default)]
    pub design_implication: String,
    #[serde(default)]
    pub failure_prediction: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_block_id: Option<Id>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ContributionAnswer {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub claim_ids: Vec<Id>,
    #[serde(default)]
    pub verdict_ids: Vec<Id>,
}

/// 项目贡献页：论文五问自查（`entities/docs/contribution.json`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ContributionDoc {
    #[serde(default)]
    pub answers: [ContributionAnswer; 5],
}

pub const FIVE_QUESTIONS: [&str; 5] = [
    "1. 问题是什么，问题的根因是什么？",
    "2. 与现有工作的差别是什么，优势及代价是什么？",
    "3. 你认为的假设是什么，为什么提出这个方法？",
    "4. 为什么你的方法有效果？",
    "5. 你的论文有没有让读者学到一件以前不知道、而且可靠的事？",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<crate::workbench::Review>,
    pub id: Id,
    pub chose: String,
    #[serde(default)]
    pub rejected: Vec<String>,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    Zip,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Material {
    pub id: Id,
    pub kind: MaterialKind,
    pub path: String,
    pub snapshot_hash: String,
}

// ---------- Entity trait ----------

pub trait Entity: Serialize + for<'de> Deserialize<'de> + Clone {
    const KIND: Kind;
    fn id(&self) -> &str;
}

macro_rules! entity {
    ($($t:ty => $k:expr),* $(,)?) => {
        $(impl Entity for $t {
            const KIND: Kind = $k;
            fn id(&self) -> &str { &self.id }
        })*
    };
}

entity! {
    Model => Kind::Model,
    Card => Kind::Card,
    Edge => Kind::Edge,
    ComputeGraph => Kind::ComputeGraph,
    Gap => Kind::Gap,
    ModelVersion => Kind::Version,
    Run => Kind::Run,
    Experiment => Kind::Experiment,
    Verdict => Kind::Verdict,
    Claim => Kind::Claim,
    Question => Kind::Question,
    Hypothesis => Kind::Hypothesis,
    Anomaly => Kind::Anomaly,
    ErrorPattern => Kind::ErrorPattern,
    Decision => Kind::Decision,
    InboxItem => Kind::Inbox,
    Material => Kind::Material,
    MethodMap => Kind::MethodMap,
    Baseline => Kind::Baseline,
    StructureSnapshot => Kind::Snapshot,
    LineageMeta => Kind::Lineage,
    Trace => Kind::Trace,
    Paper => Kind::Paper,
    DomainRevision => Kind::DomainRev,
    Phenomenon => Kind::Phenomenon,
    Solution => Kind::Solution,
    Criterion => Kind::Criterion,
    Dataset => Kind::Dataset,
    Slice => Kind::Slice,
    crate::Comparison => Kind::Comparison,
    crate::Observation => Kind::Observation,
    crate::Prediction => Kind::Prediction,
    crate::Revision => Kind::Revision,
    crate::RunContext => Kind::RunContext,
}
