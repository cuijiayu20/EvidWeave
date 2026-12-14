# 外部自定义功能卡协议（2.2.0）

**职责分工**：研脉负责卡片框架、输入连线、版本范围、基于真实数据的 `input_digest`、审阅采纳、通用交互展示与来源溯源；外部 AI 或研究者编写定义与分析脚本，在项目库外执行计算并返回结构化结果。**研脉不在打开卡片时自动执行附件或脚本，外部计算结果绝不自动写入正式判定（Verdict）或结论（Claim）。**

> **何时需要外部定义**：能用六种内置功能卡（`compare` / `trend` / `evidence` / `progress` / `issues` / `fields`）或普通卡片表达的，直接沿用内置能力。只有需要**反复更换输入、调整参数并重新计算**的新课题分析时，才注册外部定义。

---

## 一、五步标准工作流

1. **查看已有定义**：`rc-cli ai "$P" defs --json`
2. **注册定义并建实例**（可放入同一个 `plan.json` 原子提交，或在桌面端功能卡栏点「＋ 导入定义」）：
   - `register_function` 注册可复用定义（不含任何项目实验数据）。
   - `create_external` 在 `mixed` / `lab` / `reasoning` 或子层 `parent` 创建实例，并连接已有实验/运行/异常卡。
3. **提取计算任务与真实输入指纹**：
   - CLI：`rc-cli ai "$P" task "$CARD_ID" --json`
   - 桌面端：打开卡片点击「复制计算任务给外部 AI」
   - 返回的 `input_digest` 由 `project_id + card_id + definition_id/version + parameters + 所连输入卡及关联运行/评测/异常的真实数据` 计算，**只要底层运行或参数改变，`input_digest` 立即变化，卡片自动标为「待重算」**。
4. **在项目库外运行脚本并提交结果**：
   - 脚本仅读取任务指定的输入范围，产出符合下方 Schema 的 `ExternalResult` JSON。
   - 提交途径（二选一）：
     - 通过 `rc-cli ai "$P" preview @result_plan.json --json` → 经研究者确认后 `apply`。
     - 将纯 `ExternalResult` JSON 直接粘贴/拖入桌面端「导入与审阅」箱，核对新旧摘要后点击「采纳结果（保留手写备注）」。
5. **回溯、更新与升级**：
   - 点击表格行、曲线 `↗`、图像「查看来源」或 `evidence_refs` 直接回溯来源记录。
   - 输入变动后旧结果快照保留并标注旧指纹，重新 `task` 即可更新同一张卡（不复制新卡、不丢失手写笔记）。
   - 定义发布新版本后，旧实例保持原版本运行；需要升级时由研究者显式点击「升级到 vX」或提交 `upgrade_external`。

---

## 二、可复制的外部 AI 提示词模板

```text
请为研脉项目 <项目目录> 新增一张可复用的外部自定义功能卡：
1. 先运行 `rc-cli ai "<项目目录>" defs --json` 与 `list --json`，确认当前 revision 和真实输入记录 ID。
2. 编写外部功能卡定义 JSON（仅声明研脉已有展示组件 summary/table/curves/image_compare/markdown/computation 和通用操作，不含任何项目实验数据，不得包含本机执行命令）。
3. 将分析脚本保存在项目库外（或源码仓库中），脚本仅读取所选输入范围，在输出中注明 `script_version`、`input_digest`、单位、缺失原因与来源 ID；若提供平滑曲线（如 EMA），必须保留原始实测序列并注明平滑参数。
4. 先用 `rc-cli ai "<项目目录>" preview @plan.json --json` 校验，待我审阅确认后再 `apply` 或交由桌面审阅箱采纳；绝不代写正式 Verdict 或 Claim。
```

---

## 三、数据 Schema 速查

### 先确认任务来源

- CLI 返回 `{"revision": "...", "task": {...}}`。桌面端「复制计算任务」提供内层对象。原样带回 `request_id`、`project_id`、`card_id`、`definition_id`、`definition_version`、`input_digest`。不要自行拼接任务 ID。
- 按 `inputs[].role` 确定参照和候选。定义中的 `kind` 使用实体类型如 `experiment`、`run`、`anomaly`，通用输入用 `any`。每项单独对应一个角色时填写 `min: 1` 和 `max: 1`，按连线顺序分配。缺项或顺序有误时先修正连线再取任务。
- 同一 ID 和版本的定义不可覆盖。更新脚本或输入约定时发布新版本，已创建的实例仍使用绑定版本的脚本和展示组件。历史定义缺失时保留可读快照，先核对后显式升级。
- 只输出已声明的结果块。桌面审阅接受纯定义、纯结果或带 revision 和 steps 的完整计划。文档中所有数字、路径和编号为演示值。脚本只供外部使用，不能作为 UI 操作命令。

### 1. 外部功能卡定义（`ExternalDefinition`，严格 `deny_unknown_fields`）

| 字段 | 必填 | 约束 |
| --- | --- | --- |
| `definition_id` | 是 | 1–64 位 `[A-Za-z0-9_.-]`，跨项目稳定标识 |
| `version` | 是 | 非空版本串，如 `"1.0.0"` |
| `name` | 是 | 展示名称（最多 60 字） |
| `summary` | 否 | 功能卡栏说明 |
| `inputs` | 是 | 至少 1 项：`{role, label, kind, min, max?}`，`role` 不重复 |
| `parameters` | 否 | `{key, label, default, description}`，`key` 不重复 |
| `views` | 是 | 仅允许：`summary`、`table`、`curves`、`image_compare`、`markdown`、`computation` |
| `operations` | 否 | 仅允许：`connect`、`edit_params`、`open_source`、`select_sample`、`sync_view`、`copy_recalculate`、`request_update` |
| `implementation_ref` | 是 | 外部脚本路径与版本标识（仅供审阅与外部执行，研脉不自动运行） |
| `example` | 否 | 预览示例文字 |

### 2. 外部计算结果（`ExternalResult`，严格 `deny_unknown_fields`）

| 字段 | 必填 | 约束 |
| --- | --- | --- |
| `request_id` | 是 | 与 `task` 一致的任务 ID |
| `project_id` | 是 | 必须与当前项目 ID 完全一致，否则拒绝 |
| `card_id` | 是 | 必须指向当前项目已存在的外部功能卡实例 |
| `definition_id` / `definition_version` | 是 | 必须与该实例当前绑定的定义及版本完全一致 |
| `input_digest` | 是 | 必须与当前实际输入计算出的 `input_digest` 一致，过期自动拒绝 |
| `script_version` | 是 | 非空脚本版本/提交号 |
| `status` | 否 | `ok`（默认）、`partial`、`missing`（`missing` 时必须提供 `missing_reason`） |
| `summary` | 是 | 派生结论摘要（桌面端自动标明「派生计算 · 非正式判定」） |
| `blocks` | 否 | `text` / `table` / `curves` / `image_compare`，表格列数须与表头一致、曲线坐标须为有限数、单侧缺图不得标 `same_image_verified: true` |
| `evidence_refs` | 否 | 供点击回溯的原始记录 ID 列表 |

---

## 四、两个跨课题最小可用样例

### 样例 A：视觉检测 · 按能见度分组的漏检率差异（含表格 + 同图对照）

```json
{
  "definition_id": "visibility_miss_rate_diff",
  "version": "1.0.0",
  "name": "按能见度分组的漏检率差异",
  "summary": "对比基线与候选实验在不同能见度区间的漏检率并联动核对同图样本",
  "inputs": [
    {"role": "baseline", "label": "参照实验", "kind": "experiment", "min": 1, "max": 1},
    {"role": "candidate", "label": "候选实验", "kind": "experiment", "min": 1, "max": 1}
  ],
  "parameters": [
    {"key": "visibility_bins", "label": "能见度分段", "default": ["low", "mid", "high"], "description": "分组区间"}
  ],
  "views": ["summary", "table", "image_compare"],
  "operations": ["connect", "edit_params", "open_source", "select_sample", "sync_view", "copy_recalculate"],
  "implementation_ref": "scripts/visibility_miss_rate.py@1.0.0",
  "example": "输出各能见度分段漏检率表与同图双侧框对比，缺一侧时标未提供。"
}
```

### 样例 B：信息检索 · 跨段检索失败率归因（含曲线 + 表格）

```json
{
  "definition_id": "cross_doc_retrieval_failure",
  "version": "1.0.0",
  "name": "跨段检索失败率归因",
  "summary": "按上下文预算与召回深度统计跨段题失败率并叠加原始/EMA 趋势曲线",
  "inputs": [
    {"role": "experiments", "label": "检索实验组", "kind": "experiment", "min": 2, "max": 6}
  ],
  "parameters": [
    {"key": "ema_alpha", "label": "平滑系数", "default": 0.85, "description": "派生平滑曲线参数，同时保留原值"}
  ],
  "views": ["summary", "table", "curves"],
  "operations": ["connect", "edit_params", "open_source", "copy_recalculate"],
  "implementation_ref": "scripts/cross_doc_failure.py@1.0.0",
  "example": "表格每行回溯对应实验 ID，曲线同时展示实测与 EMA 派生序列。"
}
```

### 复用已注册的样例 B 建卡

两张实验卡需在同一个目标画布层级。下例假设已放入实验画布，实例 ID 尚未使用。先用 list 获取 revision，再预览。

```json
{"revision":"替换为当前 revision","steps":[
  {"op":"create_external","scene":"lab","id":"note_ext_01","title":"跨段失败率","definition_id":"cross_doc_retrieval_failure","inputs":["exp_distinguish","exp_verify"],"params":{"ema_alpha":0.85}}
]}
```

修改参数使用 `set_external_params` 并传入完整的 `params`。显式升级用 `upgrade_external` 并填写实例 `id` 和注册版本 `to_version`。两者均须重新取得 task，再提交新结果。

### 提交结果计划片段（`plan.json`）

```json
{
  "revision": "替换为当前 revision",
  "steps": [
    {
      "op": "external_result",
      "id": "note_ext_01",
      "result": {
        "request_id": "req_note_ext_01_abcd1234",
        "project_id": "proj_xxx",
        "card_id": "note_ext_01",
        "definition_id": "cross_doc_retrieval_failure",
        "definition_version": "1.0.0",
        "input_digest": "替换为 task 返回的 24 位 input_digest",
        "script_version": "cross_doc_failure.py@1.0.0",
        "status": "ok",
        "summary": "跨段题失败率随召回预算扩大呈下降趋势（派生统计，待研究者结合评测确认）。",
        "blocks": [
          {
            "kind": "table",
            "title": "各预算档位跨段失败率",
            "headers": ["实验", "预算", "跨段失败率"],
            "unit": "%",
            "origin": "derived",
            "rows": [
              {"cells": ["区分实验", "k=5", "38.2"], "source_id": "exp_distinguish"},
              {"cells": ["验证实验", "k=10", "21.5"], "source_id": "exp_verify"}
            ]
          },
          {
            "kind": "curves",
            "title": "失败率随训练步数变化",
            "x_axis": "训练步数",
            "y_axis": "失败率",
            "unit": "%",
            "series": [
              {"name": "实测", "source_id": "exp_verify", "origin": "measured", "points": [[100, 42.0], [200, 29.5], [300, 21.5]]},
              {"name": "EMA 平滑", "source_id": "exp_verify", "origin": "derived", "smoothing": "EMA α=0.85", "points": [[100, 42.0], [200, 31.4], [300, 23.0]]}
            ]
          }
        ],
        "evidence_refs": ["exp_distinguish", "exp_verify"]
      }
    }
  ]
}
```

---

## 五、常见校验错误与保护规则

| 场景 | 研脉行为（绝不覆盖旧结果） |
| --- | --- |
| 错项目（`project_id` 不匹配） | 立即拒绝并提示目标项目与当前项目不符 |
| 输入已变化（`input_digest` 过期） | 拒绝写入并提示重新运行 `task` / 复制重算任务 |
| 定义版本不匹配 | 拒绝静默升级，要求显式调用 `upgrade_external` 或在桌面端点击升级 |
| 缺少 `script_version` 或未知字段 | 拒绝反序列化/校验，防止注入未声明命令 |
| 重复提交完全一致的结果 | 自动拦截并提示未重复写入 |
| `status: "missing"` 但未填 `missing_reason` | 拒绝提交，强制写明缺失原因 |
| 单侧缺图却标 `same_image_verified: true` | 拒绝提交，严禁伪造同图配对或推断纠正/退化 |
| 缺脚本或本地未注册定义 | 打开卡片仍正常显示已保存快照，不报错清空 |
