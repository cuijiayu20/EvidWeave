# 研脉项目指南

`project.json` 登记项目、模型和运行目录。`entities/` 保存卡片、实验、运行、判定和结论，`links/links.jsonl` 保存关系。保留已有实体 ID、来源及历史证据。

## 在 Codex 中使用

安装研脉技能后，可以输入 `$evidweave-cli`、项目目录和具体任务。应用右上角的「项目命令」可以复制路径和查询命令。技能包括科研记录、证据核对、模块定位以及从源码构建的说明。

- 查看用法可执行 `rc-cli --help` 和 `rc-cli guide`。查询项目用 `rc-cli inspect <项目目录> --json`，通过 `list`、`search`、`get` 定位具体记录与引用。校验和导出命令返回文本。
- 代码文件的位置默认相对于项目目录。若代码存放在单独仓库，在「设置 → 通用 → 项目源码位置」选择根目录，并在相应命令里传 `--source-root`。记录模块时写清相对路径、行号和符号，如 `src/model.py:42:Encoder.forward`。
- 按研究者要求直接登记时，用 `put`、`link` 或专用创建命令。确认改动后用 `get` 回读。若要先审阅，将增量提议写入 `submissions/<id>.tmp`，关闭后改名为 `.json`，在「导入材料与审阅」核对变更。

## 研究记录和导出

外部实验用 Python 的 `rc` 记录器分别记录运行和切片评测。注明数据版本、切片版本、指标口径、样本范围和脚本版本。导入使用 `rc-cli import-rc <项目目录>`。重评追加新 `eval_id`。

查询 `observation`、`prediction`、`comparison`、`revision` 或 `run_context` 时，用 `get` 按实体 ID 或评测 ID 反查来源。比较的 `analysis` 包含差值、不可比较的原因和同变因素。引用比较作判定时同时选中两侧原始评测。研究者决定解释和结论，实测差值本身不能证明机制成立。

导出前运行 `rc-cli validate <项目目录>`，按证据附录核对结果表、版本和材料。
