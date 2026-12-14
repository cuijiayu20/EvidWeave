//! Generic external function card protocol (M3).
//!
//! EvidWeave owns the card framework, input wiring, version scoping, ground-truth
//! `input_digest`, review/adoption, and source traceability. External AI or user
//! scripts own definitions and out-of-process computation. EvidWeave never
//! executes attachments/scripts automatically and never allows external results
//! to write formal verdicts or claims.

use super::*;
use serde_json::Value;
use std::collections::BTreeMap;

/// Only existing EvidWeave display components may be declared by an external definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewKind {
    Summary,
    Table,
    Curves,
    ImageCompare,
    Markdown,
    Computation,
}

impl ViewKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Summary => "摘要",
            Self::Table => "表格",
            Self::Curves => "曲线图",
            Self::ImageCompare => "同图对照",
            Self::Markdown => "文本说明",
            Self::Computation => "计算图",
        }
    }
}

/// Whitelist of generic EvidWeave operations an external definition may opt into.
/// Arbitrary host commands or script invocations are strictly prohibited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AllowedOp {
    Connect,
    EditParams,
    OpenSource,
    SelectSample,
    SyncView,
    CopyRecalculate,
    RequestUpdate,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputSlot {
    pub role: String,
    pub label: String,
    /// Expected entity/card kind hint, e.g. `"experiment"`, `"run"`, `"anomaly"`, `"any"`.
    #[serde(default = "default_any")]
    pub kind: String,
    #[serde(default = "default_one")]
    pub min: usize,
    #[serde(default)]
    pub max: Option<usize>,
}

fn default_any() -> String {
    "any".into()
}
fn default_one() -> usize {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamSpec {
    pub key: String,
    pub label: String,
    pub default: Value,
    #[serde(default)]
    pub description: String,
}

/// Portable definition maintained by external AI or researcher.
/// Contains zero project-specific experimental data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalDefinition {
    pub definition_id: String,
    pub version: String,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    pub inputs: Vec<InputSlot>,
    #[serde(default)]
    pub parameters: Vec<ParamSpec>,
    pub views: Vec<ViewKind>,
    #[serde(default = "default_ops")]
    pub operations: Vec<AllowedOp>,
    pub implementation_ref: String,
    #[serde(default)]
    pub example: Option<String>,
}

fn default_ops() -> Vec<AllowedOp> {
    vec![
        AllowedOp::Connect,
        AllowedOp::EditParams,
        AllowedOp::OpenSource,
        AllowedOp::CopyRecalculate,
        AllowedOp::RequestUpdate,
    ]
}

impl ExternalDefinition {
    pub fn validate(&self) -> Result<(), String> {
        let id = self.definition_id.trim();
        if id.is_empty()
            || id.len() > 64
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            return Err("definition_id 需为 1–64 位字母、数字、下划线、短横线或点号".into());
        }
        if self.version.trim().is_empty() || self.version.chars().count() > 32 {
            return Err("version 不能为空且最多 32 字".into());
        }
        if self.name.trim().is_empty() || self.name.chars().count() > 60 {
            return Err("功能卡名称不能为空且最多 60 字".into());
        }
        if self.inputs.is_empty() {
            return Err("inputs 至少声明 1 个输入槽位".into());
        }
        let mut roles = BTreeSet::new();
        for slot in &self.inputs {
            if slot.role.trim().is_empty() || !roles.insert(slot.role.trim().to_owned()) {
                return Err("inputs 中的 role 不能为空或重复".into());
            }
            if let Some(max) = slot.max {
                if max < slot.min {
                    return Err(format!("输入槽 `{}` 的 max 不能小于 min", slot.role));
                }
            }
        }
        let mut keys = BTreeSet::new();
        for p in &self.parameters {
            if p.key.trim().is_empty() || !keys.insert(p.key.trim().to_owned()) {
                return Err("parameters 中的 key 不能为空或重复".into());
            }
        }
        if self.views.is_empty() {
            return Err("views 至少声明 1 个研脉内置展示组件".into());
        }
        if self.implementation_ref.trim().is_empty() {
            return Err("implementation_ref 不能为空（需标明外部脚本路径与版本）".into());
        }
        Ok(())
    }

    pub fn default_params(&self) -> BTreeMap<String, Value> {
        self.parameters
            .iter()
            .map(|p| (p.key.clone(), p.default.clone()))
            .collect()
    }

    pub fn min_inputs(&self) -> usize {
        self.inputs
            .iter()
            .fold(0usize, |sum, slot| sum.saturating_add(slot.min))
    }

    pub fn max_inputs(&self) -> Option<usize> {
        let mut sum = 0usize;
        for s in &self.inputs {
            sum = sum.saturating_add(s.max?);
        }
        Some(sum)
    }
}

/// Distinguishes raw measured values, derived script calculations, and illustrations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataOrigin {
    Measured,
    #[default]
    Derived,
    Illustrative,
}

impl DataOrigin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Measured => "实测",
            Self::Derived => "派生计算",
            Self::Illustrative => "示意",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultStatus {
    #[default]
    Ok,
    Partial,
    Missing,
}

impl ResultStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "完整结果",
            Self::Partial => "部分缺失",
            Self::Missing => "数据不足",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultRow {
    pub cells: Vec<String>,
    #[serde(default)]
    pub source_id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalCurveSeries {
    pub name: String,
    #[serde(default)]
    pub source_id: Option<Id>,
    #[serde(default)]
    pub origin: DataOrigin,
    /// Optional smoothing note (e.g. `"EMA α=0.9"`); raw series should be preserved alongside it.
    #[serde(default)]
    pub smoothing: Option<String>,
    pub points: Vec<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxMark {
    /// Normalized `[x1, y1, x2, y2]` in original-image coordinates `[0, 1]`.
    pub xyxy: [f32; 4],
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageSide {
    pub label: String,
    #[serde(default)]
    pub source_id: Option<Id>,
    /// Project-relative image attachment path or anomaly sample ref.
    pub image_ref: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub boxes: Vec<BoxMark>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageComparePair {
    pub sample_key: String,
    #[serde(default)]
    pub dataset_version: Option<String>,
    #[serde(default)]
    pub left: Option<ImageSide>,
    #[serde(default)]
    pub right: Option<ImageSide>,
    /// Must only be true when dataset version, sample identity, image and coordinate frame match.
    #[serde(default)]
    pub same_image_verified: bool,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResultBlock {
    Text {
        #[serde(default)]
        heading: String,
        body: String,
        #[serde(default)]
        origin: DataOrigin,
    },
    Table {
        title: String,
        headers: Vec<String>,
        #[serde(default)]
        unit: String,
        rows: Vec<ResultRow>,
        #[serde(default)]
        origin: DataOrigin,
    },
    Curves {
        title: String,
        x_axis: String,
        y_axis: String,
        #[serde(default)]
        unit: String,
        series: Vec<ExternalCurveSeries>,
    },
    ImageCompare {
        title: String,
        pairs: Vec<ImageComparePair>,
    },
}

/// Validated derived result returned by an external AI or script.
/// Never carries or mutates formal `Verdict` or `Claim` records.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalResult {
    pub request_id: String,
    pub project_id: String,
    pub card_id: Id,
    pub definition_id: String,
    pub definition_version: String,
    pub input_digest: String,
    pub script_version: String,
    #[serde(default)]
    pub computed_at: u64,
    #[serde(default)]
    pub status: ResultStatus,
    #[serde(default)]
    pub missing_reason: Option<String>,
    pub summary: String,
    #[serde(default)]
    pub blocks: Vec<ResultBlock>,
    #[serde(default)]
    pub evidence_refs: Vec<Id>,
}

/// Instance stored inside `Studio.external_instances`, keyed by the card's existing `Id`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalInstance {
    pub definition_id: String,
    pub definition_version: String,
    #[serde(default)]
    pub parameters: BTreeMap<String, Value>,
    #[serde(default)]
    pub result: Option<ExternalResult>,
}

impl Studio {
    pub(super) fn definition_at(&self, id: &str, version: &str) -> Option<&ExternalDefinition> {
        self.external_defs
            .get(id)
            .filter(|d| d.version == version)
            .or_else(|| self.external_versions.get(id)?.get(version))
    }

    pub fn is_builtin(&self, id: &str, kind: Tool) -> bool {
        self.functions.contains_key(id)
            && !self.external_instances.contains_key(id)
            && self.tool(id) == kind
    }
}

impl ExternalInstance {
    pub fn definition<'a>(&self, st: &'a Studio) -> Option<&'a ExternalDefinition> {
        st.definition_at(&self.definition_id, &self.definition_version)
    }

    pub fn is_stale(&self, current_digest: &str) -> bool {
        self.result
            .as_ref()
            .is_some_and(|r| r.input_digest != current_digest)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskInputRef {
    pub role: String,
    pub id: Id,
    pub kind: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_scope: Option<Id>,
}

/// Deterministic computation task handed to external AI / scripts via clipboard or CLI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComputationTask {
    pub request_id: String,
    pub project_id: String,
    pub card_id: Id,
    pub definition_id: String,
    pub definition_version: String,
    pub implementation_ref: String,
    pub parameters: BTreeMap<String, Value>,
    pub inputs: Vec<TaskInputRef>,
    pub input_digest: String,
    pub available_views: Vec<ViewKind>,
}

/// Computes a deterministic digest over the ACTUAL connected input records, their
/// linked runs/evaluations/anomalies, version scopes, and instance parameters.
/// Changing underlying runs or metrics changes this digest even if `Studio` revision did not.
pub fn compute_input_digest(db: &Db, st: &Studio, card_id: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    let project_id = db
        .project
        .as_ref()
        .map(|p| p.id.as_str())
        .unwrap_or_default();
    hasher.update(b"evidweave-ext-v1|");
    hasher.update(project_id.as_bytes());
    hasher.update(b"|");
    hasher.update(card_id.as_bytes());

    if let Some(inst) = st.external_instances.get(card_id) {
        hasher.update(b"|def:");
        hasher.update(inst.definition_id.as_bytes());
        hasher.update(b"@");
        hasher.update(inst.definition_version.as_bytes());
        if let Ok(bytes) = serde_json::to_vec(&inst.parameters) {
            hasher.update(b"|params:");
            hasher.update(&bytes);
        }
    }

    let inputs = st.functions.get(card_id).map(Vec::as_slice).unwrap_or(&[]);
    let scopes = st.comparison_versions.get(card_id);
    for input_id in inputs {
        hasher.update(b"|in:");
        hasher.update(input_id.as_bytes());
        let scope = scopes.and_then(|m| m.get(input_id)).map(String::as_str);
        if let Some(v) = scope {
            hasher.update(b"@ver:");
            hasher.update(v.as_bytes());
        }
        // Hash actual ground-truth entity data & linked runs/evals/anomalies.
        if let Some(exp) = db.experiments.get(input_id) {
            if let Ok(b) = serde_json::to_vec(exp) {
                hasher.update(b"|exp:");
                hasher.update(&b);
            }
            let mut runs = relations::runs(db, input_id, scope);
            runs.sort_by(|a, b| a.id.cmp(&b.id));
            for run in runs {
                if let Ok(b) = serde_json::to_vec(run) {
                    hasher.update(b"|run:");
                    hasher.update(&b);
                }
            }
            let mut issues = crate::issues::for_experiment(db, input_id);
            issues.sort_by(|a, b| a.id.cmp(&b.id));
            for issue in issues {
                if let Ok(b) = serde_json::to_vec(issue) {
                    hasher.update(b"|anom:");
                    hasher.update(&b);
                }
            }
        }
        if let Some(run) = db.runs.get(input_id) {
            if let Ok(b) = serde_json::to_vec(run) {
                hasher.update(b"|run:");
                hasher.update(&b);
            }
        }
        if let Some(ver) = db.versions.get(input_id) {
            if let Ok(b) = serde_json::to_vec(ver) {
                hasher.update(b"|ver_ent:");
                hasher.update(&b);
            }
        }
        if let Some(cmp) = db.comparisons.get(input_id) {
            if let Ok(b) = serde_json::to_vec(cmp) {
                hasher.update(b"|cmp:");
                hasher.update(&b);
            }
        }
        if let Some(anom) = db.anomalies.get(input_id) {
            if let Ok(b) = serde_json::to_vec(anom) {
                hasher.update(b"|anom:");
                hasher.update(&b);
            }
        }
        if let Some(obs) = db.observations.get(input_id) {
            if let Ok(b) = serde_json::to_vec(obs) {
                hasher.update(b"|obs:");
                hasher.update(&b);
            }
        }
        if let Some(card) = db.cards.get(input_id) {
            if let Ok(b) = serde_json::to_vec(card) {
                hasher.update(b"|card:");
                hasher.update(&b);
            }
        }
        if let Some(doc) = st.documents.get(input_id) {
            if let Ok(b) = serde_json::to_vec(doc) {
                hasher.update(b"|doc:");
                hasher.update(&b);
            }
        }
    }

    hasher.finalize().to_hex()[..24].to_owned()
}

pub fn missing_input_hint(def: &ExternalDefinition, connected: usize) -> Option<String> {
    let min = def.min_inputs();
    if connected < min {
        let slots: Vec<String> = def
            .inputs
            .iter()
            .map(|s| format!("{}（至少 {} 项）", s.label, s.min))
            .collect();
        return Some(format!(
            "缺少必需输入：当前仅连接 {connected} 项，需至少 {min} 项（{}）",
            slots.join("、")
        ));
    }
    if let Some(max) = def.max_inputs() {
        if connected > max {
            return Some(format!(
                "连接输入超出上限：当前 {connected} 项，最多允许 {max} 项"
            ));
        }
    }
    None
}

// Consume inputs in wire order. A variable-size slot must leave enough
// records for each required slot after it.
fn input_roles<'a>(def: &'a ExternalDefinition, ids: &[Id]) -> Result<Vec<&'a str>, String> {
    if let Some(hint) = missing_input_hint(def, ids.len()) {
        return Err(hint);
    }
    let mut roles = Vec::with_capacity(ids.len());
    let mut reserved = def.min_inputs();
    for slot in &def.inputs {
        reserved -= slot.min;
        let limit = slot
            .max
            .unwrap_or(ids.len())
            .min(ids.len() - roles.len() - reserved);
        let start = roles.len();
        for id in &ids[start..start + limit] {
            let kind = Kind::of_id(id)
                .and_then(|k| serde_json::to_value(k).ok())
                .unwrap_or_else(|| Value::from("card"));
            if slot.kind != "any" && kind != slot.kind {
                break;
            }
            roles.push(slot.role.as_str());
        }
        if roles.len() - start < slot.min {
            return Err(format!(
                "输入「{}」需要 {} 类型的记录，请核对连线顺序",
                slot.label, slot.kind
            ));
        }
    }
    if roles.len() != ids.len() {
        return Err("输入类型与定义不符，请核对连线顺序".into());
    }
    Ok(roles)
}

fn task_id(id: &str, digest: &str) -> String {
    format!("req_{id}_{}", &digest[..8])
}

pub fn build_task(
    db: &Db,
    g: &Library,
    st: &Studio,
    card_id: &str,
) -> Result<ComputationTask, String> {
    let project_id = db
        .project
        .as_ref()
        .map(|p| p.id.clone())
        .ok_or_else(|| "请先打开项目".to_owned())?;
    let inst = st
        .external_instances
        .get(card_id)
        .ok_or_else(|| format!("卡片 `{card_id}` 不是外部功能卡实例"))?;
    let def = inst.definition(st).ok_or_else(|| {
        format!(
            "找不到外部功能卡定义 `{}`，请先导入定义或保留已有快照查看",
            inst.definition_id
        )
    })?;
    let connected = st.functions.get(card_id).map(Vec::as_slice).unwrap_or(&[]);
    let roles = input_roles(def, connected)?;
    if let Some(missing) = connected.iter().find(|id| g.find(id).is_none()) {
        return Err(format!("输入记录 {missing} 已不可用，请重新连接"));
    }
    let scopes = st.comparison_versions.get(card_id);
    let inputs: Vec<TaskInputRef> = connected
        .iter()
        .zip(roles)
        .map(|(id, role)| {
            let (kind, title) = g
                .find(id)
                .map(|c| (c.label.clone(), c.title.clone()))
                .unwrap_or_else(|| ("记录".into(), id.clone()));
            TaskInputRef {
                role: role.to_owned(),
                id: id.clone(),
                kind,
                title,
                version_scope: scopes.and_then(|m| m.get(id)).cloned(),
            }
        })
        .collect();
    let input_digest = compute_input_digest(db, st, card_id);
    let request_id = task_id(card_id, &input_digest);
    Ok(ComputationTask {
        request_id,
        project_id,
        card_id: card_id.to_owned(),
        definition_id: inst.definition_id.clone(),
        definition_version: inst.definition_version.clone(),
        implementation_ref: def.implementation_ref.clone(),
        parameters: inst.parameters.clone(),
        inputs,
        input_digest,
        available_views: def.views.clone(),
    })
}

/// Validates an incoming external result strictly before review/adoption.
/// Rejects wrong-project, wrong-card, version mismatch, stale `input_digest`,
/// missing script version, duplicate resubmission, and malformed blocks.
pub fn validate_result(
    db: &Db,
    st: &Studio,
    card_id: &str,
    result: &ExternalResult,
) -> Result<(), String> {
    let project_id = db
        .project
        .as_ref()
        .map(|p| p.id.as_str())
        .ok_or_else(|| "请先打开项目".to_owned())?;
    if result.project_id != project_id {
        return Err(format!(
            "项目不匹配：结果属于 `{}`，当前项目为 `{project_id}`，已拒绝覆盖",
            result.project_id
        ));
    }
    if result.card_id != card_id {
        return Err(format!(
            "目标卡片不匹配：结果目标为 `{}`，当前卡片为 `{card_id}`",
            result.card_id
        ));
    }
    let inst = st
        .external_instances
        .get(card_id)
        .ok_or_else(|| format!("目标卡片 `{card_id}` 不是外部功能卡实例"))?;
    if result.definition_id != inst.definition_id {
        return Err(format!(
            "定义 ID 不匹配：结果来自 `{}`，卡片实例绑定的是 `{}`",
            result.definition_id, inst.definition_id
        ));
    }
    if result.definition_version != inst.definition_version {
        return Err(format!(
            "定义版本不匹配：结果为 v{}，卡片实例当前为 v{}（旧定义升级需显式确认）",
            result.definition_version, inst.definition_version
        ));
    }
    let def = inst
        .definition(st)
        .ok_or("当前卡片绑定的定义版本不可用，已保留原结果")?;
    input_roles(
        def,
        st.functions
            .get(card_id)
            .map(Vec::as_slice)
            .unwrap_or_default(),
    )?;
    if result.script_version.trim().is_empty() {
        return Err("缺少 script_version（外部结果必须标明脚本版本）".into());
    }
    let current_digest = compute_input_digest(db, st, card_id);
    if result.input_digest != current_digest {
        return Err(format!(
            "输入指纹已过期：结果对应 {}，当前实际输入为 {}，请重新复制任务计算（已保留原结果）",
            result.input_digest, current_digest
        ));
    }
    if result.request_id != task_id(card_id, &current_digest) {
        return Err("request_id 与当前任务不匹配，请重新获取计算任务".into());
    }
    if let Some(prev) = &inst.result {
        if prev == result {
            return Err("该结果与当前已确认结果完全一致，已阻止重复提交".into());
        }
    }
    if result.status == ResultStatus::Missing
        && result
            .missing_reason
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
    {
        return Err("状态为 missing 时必须提供明确的 missing_reason".into());
    }
    for block in &result.blocks {
        let declared = match block {
            ResultBlock::Table { .. } => def.views.contains(&ViewKind::Table),
            ResultBlock::Curves { .. } => def.views.contains(&ViewKind::Curves),
            ResultBlock::ImageCompare { .. } => def.views.contains(&ViewKind::ImageCompare),
            ResultBlock::Text { .. } => def
                .views
                .iter()
                .any(|v| matches!(v, ViewKind::Summary | ViewKind::Markdown)),
        };
        if !declared {
            return Err("结果使用了当前功能卡定义未声明的展示组件".into());
        }
        match block {
            ResultBlock::Table { headers, rows, .. } => {
                if headers.is_empty() {
                    return Err("结果表格表头不能为空".into());
                }
                if rows.iter().any(|r| r.cells.len() != headers.len()) {
                    return Err("结果表格列数与表头不一致".into());
                }
            }
            ResultBlock::Curves { series, .. } => {
                for s in series {
                    if s.points
                        .iter()
                        .any(|(x, y)| !x.is_finite() || !y.is_finite())
                    {
                        return Err(format!("曲线 `{}` 含有非有限数值（NaN/Inf）", s.name));
                    }
                }
            }
            ResultBlock::ImageCompare { pairs, .. } => {
                for pair in pairs {
                    if pair.sample_key.trim().is_empty() {
                        return Err("图像对比项缺少 sample_key".into());
                    }
                    if pair.same_image_verified && (pair.left.is_none() || pair.right.is_none()) {
                        return Err(format!(
                            "样本 `{}` 缺少一侧图像时不得标记 same_image_verified=true",
                            pair.sample_key
                        ));
                    }
                }
            }
            ResultBlock::Text { .. } => {}
        }
    }
    Ok(())
}

/// Converts a confirmed external result into a lightweight `Table` preview for canvas cards.
pub fn preview_table(db: &Db, st: &Studio, card_id: &str) -> Table {
    let Some(inst) = st.external_instances.get(card_id) else {
        return Table::default();
    };
    let current = compute_input_digest(db, st, card_id);
    let Some(res) = &inst.result else {
        let def_hint = inst
            .definition(st)
            .map(|d| d.summary.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("连接输入后复制计算任务交由外部脚本计算");
        return Table {
            note: def_hint.to_owned(),
            ..Default::default()
        };
    };
    let mut table = Table {
        note: if res.input_digest != current {
            format!("待重算 · {}", res.summary)
        } else {
            res.summary.clone()
        },
        ..Default::default()
    };
    for block in &res.blocks {
        match block {
            ResultBlock::Table { headers, rows, .. } if table.rows.is_empty() => {
                table.names = headers.iter().skip(1).cloned().collect();
                for r in rows.iter().take(4) {
                    if let Some((first, rest)) = r.cells.split_first() {
                        table.rows.push((first.clone(), rest.to_vec()));
                    }
                }
            }
            ResultBlock::Curves { series, .. } if table.series.is_empty() => {
                if let Some(first) = series.first() {
                    table.series = first.points.iter().map(|(_, y)| *y).collect();
                }
            }
            _ => {}
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn m3_two_domain_external_cards_end_to_end_and_guardrails() {
        let root = crate::testutil::tmpdir("m3-ext-loop");
        let (space, space_db) = Store::init_space(&root, "M3闭环").unwrap();
        let (store, mut db) = crate::workspace::create_demo(&space).unwrap();
        let project_id = db.project.as_ref().unwrap().id.clone();

        // Step 1: Register TWO completely different domain definitions + place experiments + create both instances in ONE atomic AI plan.
        let rev0 = plan::inspect(&db, &space_db, &db.project.as_ref().unwrap().studio, None)
            .unwrap()["revision"]
            .as_str()
            .unwrap()
            .to_owned();
        let setup_plan = json!({
            "revision": rev0,
            "steps": [
                {"op": "place", "scene": "lab", "id": "exp_distinguish"},
                {"op": "place", "scene": "lab", "id": "exp_verify"},
                {
                    "op": "register_function",
                    "definition": {
                        "definition_id": "visibility_miss_rate_diff",
                        "version": "1.0.0",
                        "name": "按能见度分组的漏检率差异",
                        "summary": "视觉检测跨能见度漏检分析",
                        "inputs": [
                            {"role": "baseline", "label": "参照实验", "kind": "experiment", "min": 1, "max": 1},
                            {"role": "candidate", "label": "候选实验", "kind": "experiment", "min": 1, "max": 1}
                        ],
                        "parameters": [
                            {"key": "bins", "label": "区间", "default": ["low", "high"]}
                        ],
                        "views": ["summary", "table", "image_compare"],
                        "implementation_ref": "scripts/vis_miss.py@1.0.0"
                    }
                },
                {
                    "op": "register_function",
                    "definition": {
                        "definition_id": "cross_doc_retrieval_failure",
                        "version": "1.0.0",
                        "name": "跨段检索失败率归因",
                        "summary": "检索跨段失败率与 EMA 曲线",
                        "inputs": [
                            {"role": "experiments", "label": "实验组", "kind": "experiment", "min": 2, "max": 6}
                        ],
                        "parameters": [
                            {"key": "ema_alpha", "label": "平滑系数", "default": 0.85}
                        ],
                        "views": ["summary", "table", "curves"],
                        "implementation_ref": "scripts/cross_doc.py@1.0.0"
                    }
                },
                {
                    "op": "create_external",
                    "scene": "lab",
                    "id": "note_ext_vis",
                    "title": "雾天漏检率差异",
                    "definition_id": "visibility_miss_rate_diff",
                    "inputs": ["exp_distinguish", "exp_verify"]
                },
                {
                    "op": "create_external",
                    "scene": "lab",
                    "id": "note_ext_ret",
                    "title": "跨段检索归因",
                    "definition_id": "cross_doc_retrieval_failure",
                    "inputs": ["exp_distinguish", "exp_verify"]
                },
                {
                    "op": "record",
                    "id": "note_ext_ret",
                    "original": {"properties": [], "blocks": []},
                    "doc": {
                        "properties": [["备注人", "研究者"]],
                        "blocks": [{"paragraph": "手写备注必须在结果更新后完整保留。"}]
                    }
                }
            ]
        });
        plan::execute_ai(&store, &mut db, &space_db, &setup_plan.to_string(), true).unwrap();

        // Step 2: Generate deterministic tasks for BOTH cards (with ground-truth input_digest).
        let st = &db.project.as_ref().unwrap().studio;
        let task_vis = plan::external_task(&db, &space_db, st, "note_ext_vis").unwrap();
        let task_ret = plan::external_task(&db, &space_db, st, "note_ext_ret").unwrap();
        let digest_vis = task_vis["task"]["input_digest"]
            .as_str()
            .unwrap()
            .to_owned();
        let digest_ret = task_ret["task"]["input_digest"]
            .as_str()
            .unwrap()
            .to_owned();
        let rev1 = task_ret["revision"].as_str().unwrap().to_owned();

        // Step 3: Adopt valid results for BOTH domain cards + customize overview with `external_cards` & `pinned`.
        let apply_results = json!({
            "revision": rev1,
            "steps": [
                {
                    "op": "external_result",
                    "id": "note_ext_vis",
                    "result": {
                        "request_id": task_vis["task"]["request_id"],
                        "project_id": project_id,
                        "card_id": "note_ext_vis",
                        "definition_id": "visibility_miss_rate_diff",
                        "definition_version": "1.0.0",
                        "input_digest": digest_vis,
                        "script_version": "vis_miss.py@1.0.0",
                        "status": "partial",
                        "missing_reason": "高雾区间右测样本暂未提供",
                        "summary": "低能见度段漏检率下降 6.4%（派生计算，非正式判定）。",
                        "blocks": [
                            {
                                "kind": "table",
                                "title": "分能见度漏检率",
                                "headers": ["区间", "参照", "候选"],
                                "unit": "%",
                                "origin": "derived",
                                "rows": [{"cells": ["low", "24.1", "17.7"], "source_id": "exp_verify"}]
                            },
                            {
                                "kind": "image_compare",
                                "title": "样本对照",
                                "pairs": [{
                                    "sample_key": "fog_001",
                                    "left": null,
                                    "right": null,
                                    "same_image_verified": false,
                                    "note": "单侧缺失示例"
                                }]
                            }
                        ],
                        "evidence_refs": ["exp_distinguish", "exp_verify"]
                    }
                },
                {
                    "op": "external_result",
                    "id": "note_ext_ret",
                    "result": {
                        "request_id": task_ret["task"]["request_id"],
                        "project_id": project_id,
                        "card_id": "note_ext_ret",
                        "definition_id": "cross_doc_retrieval_failure",
                        "definition_version": "1.0.0",
                        "input_digest": digest_ret,
                        "script_version": "cross_doc.py@1.0.0",
                        "status": "ok",
                        "summary": "扩大召回预算后跨段失败率下降 16.7%。",
                        "blocks": [
                            {
                                "kind": "curves",
                                "title": "跨段失败率曲线",
                                "x_axis": "训练步数",
                                "y_axis": "失败率",
                                "unit": "%",
                                "series": [
                                    {"name": "实测", "source_id": "exp_verify", "origin": "measured", "points": [[100.0, 42.0], [200.0, 25.3]]},
                                    {"name": "EMA", "source_id": "exp_verify", "origin": "derived", "smoothing": "EMA α=0.85", "points": [[100.0, 42.0], [200.0, 27.8]]}
                                ]
                            }
                        ],
                        "evidence_refs": ["exp_verify"]
                    }
                },
                {
                    "op": "overview",
                    "config": {
                        "title": "AI 定制总览",
                        "panels": [
                            {"kind": "stats"},
                            {"kind": "external_cards", "title": "外部自定义分析"},
                            {"kind": "pinned", "title": "重点关注", "ids": ["note_ext_ret"]}
                        ]
                    }
                }
            ]
        });
        plan::execute_ai(&store, &mut db, &space_db, &apply_results.to_string(), true).unwrap();

        // Verify handwritten notes survived untouched!
        let st = &db.project.as_ref().unwrap().studio;
        assert_eq!(
            st.documents["note_ext_ret"].blocks,
            vec![Content::Paragraph(
                "手写备注必须在结果更新后完整保留。".into()
            )]
        );
        assert_eq!(st.dashboard.as_ref().unwrap().title, "AI 定制总览");
        assert!(!st.external_instances["note_ext_ret"].is_stale(&digest_ret));

        // Guardrail 1: Wrong project_id rejected without overwriting old snapshot.
        let mut bad = st.external_instances["note_ext_ret"]
            .result
            .clone()
            .unwrap();
        bad.project_id = "proj_other".into();
        assert!(validate_result(&db, st, "note_ext_ret", &bad).is_err());

        // Guardrail 2: Duplicate identical result rejected.
        let dup = st.external_instances["note_ext_ret"]
            .result
            .clone()
            .unwrap();
        assert!(validate_result(&db, st, "note_ext_ret", &dup).is_err());

        // Guardrail 3: Single-side image claiming same_image_verified=true rejected.
        let mut bad_img = st.external_instances["note_ext_vis"]
            .result
            .clone()
            .unwrap();
        let mut wrong_task = dup.clone();
        wrong_task.request_id.push_str("_other");
        wrong_task.summary.push_str("changed");
        assert!(validate_result(&db, st, "note_ext_ret", &wrong_task)
            .unwrap_err()
            .contains("request_id"));
        assert!(!st.is_builtin("note_ext_vis", Tool::Compare));
        let def = &st.external_defs["visibility_miss_rate_diff"];
        assert!(input_roles(def, &["run_a1".into(), "exp_verify".into()]).is_err());
        assert_eq!(task_vis["task"]["inputs"][1]["role"], "candidate");
        bad_img.blocks = vec![ResultBlock::ImageCompare {
            title: "非法配对".into(),
            pairs: vec![ImageComparePair {
                sample_key: "fog_002".into(),
                dataset_version: None,
                left: Some(ImageSide {
                    label: "A".into(),
                    source_id: None,
                    image_ref: "a.png".into(),
                    width: None,
                    height: None,
                    boxes: vec![],
                }),
                right: None,
                same_image_verified: true,
                note: String::new(),
            }],
        }];
        assert!(validate_result(&db, st, "note_ext_vis", &bad_img).is_err());

        // Guardrail 4: Mutating underlying Run data (WITHOUT editing Studio!) changes input_digest -> auto-stale!
        let run_id = relations::runs(&db, "exp_verify", None)[0].id.clone();
        db.runs
            .get_mut(&run_id)
            .unwrap()
            .metrics
            .insert("new_probe".into(), 0.99);
        let st_after_run = &db.project.as_ref().unwrap().studio;
        let fresh_digest = compute_input_digest(&db, st_after_run, "note_ext_ret");
        assert_ne!(fresh_digest, digest_ret);
        assert!(st_after_run.external_instances["note_ext_ret"].is_stale(&fresh_digest));
        // Submitting with stale digest is rejected while preserving previous confirmed result!
        let mut stale_sub = st_after_run.external_instances["note_ext_ret"]
            .result
            .clone()
            .unwrap();
        stale_sub.request_id = "req_stale".into();
        assert!(validate_result(&db, st_after_run, "note_ext_ret", &stale_sub).is_err());
        assert_eq!(
            st_after_run.external_instances["note_ext_ret"]
                .result
                .as_ref()
                .unwrap()
                .summary,
            "扩大召回预算后跨段失败率下降 16.7%。"
        );

        // Guardrail 5: Upgrading definition requires explicit upgrade_external; old instance stays v1.0.0!
        let rev2 = plan::inspect(&db, &space_db, st_after_run, None).unwrap()["revision"]
            .as_str()
            .unwrap()
            .to_owned();
        let upgrade_def_and_reset = json!({
            "revision": rev2,
            "steps": [
                {
                    "op": "register_function",
                    "definition": {
                        "definition_id": "cross_doc_retrieval_failure",
                        "version": "2.0.0",
                        "name": "跨段检索失败率归因",
                        "inputs": [{"role": "experiments", "label": "实验组", "kind": "experiment", "min": 2}],
                        "views": ["summary", "curves"],
                        "implementation_ref": "scripts/cross_doc.py@2.0.0"
                    }
                },
                {"op": "reset_overview"}
            ]
        });
        plan::execute_ai(
            &store,
            &mut db,
            &space_db,
            &upgrade_def_and_reset.to_string(),
            true,
        )
        .unwrap();
        let st_final = &db.project.as_ref().unwrap().studio;
        // Instance remained pinned to v1.0.0 until explicitly upgraded; overview restored to default!
        assert_eq!(
            st_final.external_instances["note_ext_ret"].definition_version,
            "1.0.0"
        );
        let pinned = plan::external_task(&db, &space_db, st_final, "note_ext_ret").unwrap();
        assert_eq!(
            pinned["task"]["implementation_ref"],
            "scripts/cross_doc.py@1.0.0"
        );
        assert_eq!(
            pinned["task"]["available_views"],
            json!(["summary", "table", "curves"])
        );
        assert!(st_final.dashboard.is_none());
        let _ = std::fs::remove_dir_all(root);
    }
}
