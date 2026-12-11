//! M3 · 内置提示词库（设计.md §6）：
//! 每个场景生成包含当前上下文实体 ID、相关材料路径、目标模板及模板版本的整理提示词，
//! 并声明 Codex 只写 `submissions/<id>.tmp -> .json`，绝不直接写判定（Verdict）或结论（Claim）。

use crate::store::{io_err, Db, StoreError};
use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use crate::SCHEMA_VERSION;
use std::path::Path;

pub const TEMPLATE_VERSION: &str = "v5.2.2";

pub(crate) fn ensure_project_guide(root: &Path) -> Result<(), StoreError> {
    let path = root.join("WORKSPACE.md");
    let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::AlreadyExists && path.is_file() => return Ok(()),
        Err(err) => return Err(io_err(&path, err)),
    };
    file.write_all(include_bytes!("project-guide.md")).map_err(|err| io_err(&path, err))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptTemplate {
    PaperCard,
    MaterialExtract,
    SliceDef,
    RunImport,
    ProposeExperiment,
    AnomalyTriage,
    WeeklyPolish,
    ComputeGraph,
}

impl PromptTemplate {
    pub const ALL: [PromptTemplate; 8] = [
        Self::PaperCard,
        Self::MaterialExtract,
        Self::SliceDef,
        Self::RunImport,
        Self::ProposeExperiment,
        Self::AnomalyTriage,
        Self::WeeklyPolish,
        Self::ComputeGraph,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::PaperCard => "paper_card",
            Self::MaterialExtract => "material_extract",
            Self::SliceDef => "slice_def",
            Self::RunImport => "run_import",
            Self::ProposeExperiment => "propose_exp",
            Self::AnomalyTriage => "anomaly_triage",
            Self::WeeklyPolish => "weekly_polish",
            Self::ComputeGraph => "compute_graph",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::PaperCard => "整理文献卡",
            Self::MaterialExtract => "整理材料（领域/基线）",
            Self::SliceDef => "整理切片定义",
            Self::RunImport => "整理运行记录",
            Self::ProposeExperiment => "提议最小实验",
            Self::AnomalyTriage => "异常初筛归类",
            Self::WeeklyPolish => "润色组会周报",
            Self::ComputeGraph => "整理算子计算图",
        }
    }

    pub fn instruction(self) -> &'static str {
        match self {
            Self::PaperCard => {
                "从指定论文材料中提炼一张 Paper 文献卡，包含：一个启示（inspiration）、一个思路（idea）、一个解释（explanation）；并提议 `contributes` 关系挂载到路线、机制、基本假设、论文现象或前人解释。"
            }
            Self::MaterialExtract => {
                "从论文材料整理领域路线、适应机制与基本假设（附 SourceRef 出处）；从代码仓库或增量变化的文件整理指定基线版本的组件、结构与实际参数，分别以 UpdateCardFields / UpsertEntity 提交。"
            }
            Self::SliceDef => {
                "从任务描述与数据集脚本提取结构化 Slice 切片定义（dataset_id、dataset_version、rule、version），供理想任务条件卡和 Run 切片评测（eval_id）绑定。"
            }
            Self::RunImport => {
                "从指定日志目录整理 Run 记录（provenance 必须设为 codex），提取 seed、params、metrics 与带 eval_id 的切片评测数组，关联对应 version_id。"
            }
            Self::ProposeExperiment => {
                "依据当前上下文中的假设与已有 Run，提议 2–3 个最小区分或对比实验（Experiment + plans / tests 边），给出要改动的参数、对照基线与预期可观察结果。"
            }
            Self::AnomalyTriage => {
                "对新增的样本级异常（Anomaly）做初步聚类，建议它们应以 `exhibits` 归属到哪些现有或新建的 Phenomenon（level = own），并保留原始样本编号与观测组件 lin_。"
            }
            Self::WeeklyPolish => {
                "基于平台导出的本周摘要与证据附录润色成组会周报，忠实保留所有实测数值、eval_id、适用范围与反证，不得夸大未在某基线上验证的结论。"
            }
            Self::ComputeGraph => {
                "从指定代码文件与符号整理静态算子级计算图，以新的结构快照（kind = snapshot）提交：以该版本当前快照为底复制组件与连线，在 graphs 中为组件写 StaticComputeGraph（cg_ 前缀的 id、lineage_id、commit、含 code_ref 的 nodes、edges），并把对应组件的 static_graph_id 指向它；hash 填空字符串，由平台计算。已有快照只读，不要改写；要让版本使用新快照，另提交 parent_id 指向原版本的新版本。旧卡片计算图（compute_graph）不再接受提交。"
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PromptContext {
    pub page_name: String,
    pub entity_ids: Vec<(String, String)>,
    pub material_paths: Vec<String>,
    pub changed_files: Vec<String>,
    pub extra_note: String,
}

/// 生成带上下文实体 ID、材料路径、模板 ID/版本及标准 Submission 协议的整理提示词。
pub fn build_prompt(
    template: PromptTemplate,
    project_root: &Path,
    db: &Db,
    ctx: &PromptContext,
) -> String {
    let proj_name = db
        .project
        .as_ref()
        .map(|p| p.name.as_str())
        .unwrap_or("当前项目");
    let proj_id = db
        .project
        .as_ref()
        .map(|p| p.id.as_str())
        .unwrap_or("unknown");

    let mut out = String::new();
    out.push_str(&format!(
        "# EvidWeave 整理提示词 · {}\n",
        template.title()
    ));
    out.push_str(&format!(
        "- 模板标识：`{}` · 模板版本：`{}` · Schema 版本：`{}`\n",
        template.id(),
        TEMPLATE_VERSION,
        SCHEMA_VERSION
    ));
    out.push_str(&format!(
        "- 项目：`{proj_name}` (`{proj_id}`)\n- 项目根目录：`{}`\n- 上下文页面：{}\n",
        project_root.display(),
        if ctx.page_name.is_empty() {
            "项目工作台"
        } else {
            &ctx.page_name
        }
    ));

    if !ctx.entity_ids.is_empty() {
        out.push_str("\n## 当前聚焦实体 ID\n");
        for (label, id) in &ctx.entity_ids {
            out.push_str(&format!("- {label}：`{id}`\n"));
        }
    }

    let mut mats = ctx.material_paths.clone();
    if mats.is_empty() {
        for m in db.materials.values() {
            mats.push(format!("{} [{} hash={}]", m.path, m.id, m.snapshot_hash));
        }
    }
    if !mats.is_empty() {
        out.push_str("\n## 相关材料路径\n");
        for m in &mats {
            out.push_str(&format!("- `{m}`\n"));
        }
    }

    if !ctx.changed_files.is_empty() {
        out.push_str("\n## 增量变化文件（本次仅处理增量受影响部分）\n");
        for f in &ctx.changed_files {
            out.push_str(&format!("- `{f}`\n"));
        }
    }

    out.push_str("\n## 任务要求\n");
    out.push_str(template.instruction());
    out.push('\n');
    if !ctx.extra_note.trim().is_empty() {
        out.push_str("\n补充说明：\n");
        out.push_str(ctx.extra_note.trim());
        out.push('\n');
    }

    let guide = if project_root.join("WORKSPACE.md").is_file() {
        "请先阅读项目根目录下的 `WORKSPACE.md`、`entities/` 与上述材料。"
    } else {
        "请先阅读 `project.json`、`entities/` 与上述材料，按照以下增量协议提交。"
    };
    out.push_str(&format!(
        "\n## 提交协议（必须遵守）\n\
        1. {guide}\n\
        2. 将整理结果写入 `{}/submissions/<submission_id>.tmp`，写完后原子改名为 `.json`。\n\
        3. JSON 结构：\n\
        ```json\n\
        {{\n\
          \"schema_version\": {SCHEMA_VERSION},\n\
          \"submission_id\": \"sub_...\",\n\
          \"template_id\": \"{}\",\n\
          \"template_version\": \"{TEMPLATE_VERSION}\",\n\
          \"context\": {{ \"project_id\": \"{proj_id}\" }},\n\
          \"operations\": [\n\
            {{ \"op\": \"upsert_entity\", \"kind\": \"card|paper|phenomenon|hypothesis|experiment|run|slice|anomaly|criterion|solution|method_map|trace|snapshot|version\", \"entity\": {{ ... }} }},\n\
            {{ \"op\": \"update_card_fields\", \"card_id\": \"card_...\", \"fields\": {{ \"字段名\": {{ \"value\": \"...\", \"status\": \"unverified\", \"source\": {{ \"material_id\": \"mat_...\", \"snapshot_hash\": \"...\", \"path\": \"...\" }} }} }} }},\n\
            {{ \"op\": \"add_link\", \"link\": {{ \"from\": \"...\", \"role\": \"...\", \"to\": \"...\", \"author\": \"codex\" }} }}\n\
          ]\n\
        }}\n\
        ```\n\
        4. **红线约束**：Codex 提交永远是提议，必须由研究者在收件箱审阅后生效；**严禁提交 `Verdict`（判定）、`Claim`（结论）或 `Decision`（决策）**。\n",
        project_root.display(),
        template.id()
    ));

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_guide_survives_reuse_and_legacy_prompts_use_existing_files() {
        let root = crate::testutil::tmpdir("project-guide");
        let (_, db) = crate::Store::init_project(&root, "示例").unwrap();
        let path = root.join("WORKSPACE.md");
        assert!(std::fs::read_to_string(&path).unwrap().contains("submissions/"));
        std::fs::write(&path, "研究者自己的项目约定").unwrap();
        ensure_project_guide(&root).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "研究者自己的项目约定");

        std::fs::remove_file(&path).unwrap();
        let text = build_prompt(PromptTemplate::PaperCard, &root, &db, &PromptContext::default());
        assert!(text.contains("project.json"));
        assert!(!text.contains("WORKSPACE.md"));
    }

    #[test]
    fn compute_graph_prompt_targets_structure_snapshots() {
        let root = crate::testutil::tmpdir("graph-prompt");
        let (_, db) = crate::Store::init_project(&root, "示例").unwrap();
        let text = build_prompt(PromptTemplate::ComputeGraph, &root, &db, &PromptContext::default());
        assert!(text.contains("kind = snapshot") && text.contains("static_graph_id"));
        assert!(!text.contains("|compute_graph"));
    }
}
