# 记录、实现位置与审阅

用 `rc-cli guide` 查看本机支持的参数。先核对项目里的现有记录及来源，后续命令使用刚刚读到的真实 ID。下方示例使用已设定的 `P`（项目）、`S`（空间）和 `SRC`（源码根目录），避免把示例路径写进真实研究记录。

## 模块对应的代码

- 在「设置 → 通用 → 项目源码位置」查看这个项目的源码根目录。默认使用项目目录。代码仓库独立存放时，选择仓库根目录，CLI 命令同时传 `--source-root "$SRC"`。研脉「项目命令」复制的查询命令会带上本机选定的目录。
- 项目内保存 `code_ref.file` 的相对路径、从 1 起算的 `line`、函数或类名 `symbol`，有版本依据时保留 `commit`。在报告中写出「源码根目录」「相对路径」「行号与符号」。核对代码是否对应历史版本，如果本机工作副本可能不同，说明限制。
- `add-method-map` 可先画流程，`add-method-node` 用 `--parent` 建子模块。`map-node` 将抽象节点映射到具体版本中的组件、脚本或函数。结构改动用 `derive-version` 产生新版本，保留旧结构快照。

```sh
rc-cli inspect "$P" --source-root "$SRC" --json
rc-cli get "$P" "$MAP_ID" --source-root "$SRC" --json
rc-cli add-method-node "$P" "$MAP_ID" "编码器" --kind module --code 'src/model.py:42:Encoder.forward' --source-root "$SRC" --json
rc-cli map-node "$P" "$MAP_ID" "$NODE_ID" "$BASELINE_ID" "$VERSION_ID" 'code:src/model.py:42:Encoder.forward' --source-root "$SRC" --json
```

前两条用于读取，后两条会写入。映射后核对节点与版本两端。

- 用 `get "$P" "$MAP_ID"` 读取方法图。节点嵌在方法图内，不能单独用节点 ID 调用 `get`。按 `node_id`、`mapping_id` 和 `version_id` 核对 `entity.mappings` 与 `source_locations` 中的相对路径、行号和符号。
- 用 `get "$P" "$VERSION_ID"` 查看 `research_chain.method_map_ids`。版本返回的 `source_locations` 只列结构快照中的位置，节点映射仍从方法图查。
- 映射里的 `commit` 可能沿用版本记录。需要证明代码版本时，核对实际仓库的提交和文件改动。缺少本地源码或版本依据就标为未核实。

## 正式写入

- 用户要求记录时，先查询是否已有同一来源。`put` 接受完整 JSON 或 `@文件路径`。读取 `entity` 后根据原值补充，保留 ID 和已知字段。新建后读取返回的 ID，再用 `get` 对照。不能把缺失评测补成零值。
- 论文摘录可先单独记为 `observation`。有了评测后补充 `evidence`、`experiment_ids`、`prediction_ids` 或 `findings`。新测量单独记录。解释之间可以标记 `competes_with` 或 `coexists_with`。事后预测要注明 `retrospective`。
- `comparison` 中 `left` 是参照组，`right` 是比较组，成员是具体评测 ID。明确共同样本范围 `coverage`。比例原值为 0–1 用 `fraction`，百分值为 0–100 用 `percent`。只有证据表明配对时才填 `paired: true`。记录共同变化的条件，避免把差值直接当作机制证据。
- 实验计划版本与实际使用运行分开。`uses` 的角色为 `control`、`treatment` 或 `reference`。记录人工判定时限定到该实验检验的假设和实际引用的评测，引用比较时同时列出两侧原始评测。若项目注册在外部空间，给 `add-verdict` 传 `--space "$S"` 以读取共享领域卡。结论只引用研究者指定的判定。

## 提议与材料

用户要求先审阅时，不直接用 `put` 改正式记录。按当前项目格式创建 `submissions/<唯一ID>.tmp`，关闭后在同目录重命名为 `.json`。现行格式用 `schema_version` 2、唯一的 `submission_id`、`context` 和非空 `operations`。例如给已有卡片补充一个有出处的字段，可以用以下操作，替换真实 ID 和内容。

```json
{"op":"update_card_fields","card_id":"card_example","fields":{"note":{"value":"论文第 6 页，表 2 的观察"}}}
```

`rc-cli review-submissions "$P" "$S"` 会扫描提交并将无效提议归入拒绝目录，核对待审数及冲突。人工作出的判定、结论和决策不进入这类提议。应用内「导入材料与审阅」可合并、拒绝或撤回。刷新材料时对照变更清单，只处理受影响的文件与记录。

## 运行与导出

`rc-cli import-rc "$P"` 从已登记的运行目录导入外部记录。用 `get` 回查运行及评测。按新切片规则重评时追加不同的 `eval_id`，保留旧评测。导出前先校验，再用 `rc-cli export-paper "$P" "$OUT" "$S"` 生成论文表、证据附录和周报，或用 `rc-cli export-weekly "$P" "$OUTPUT_MD" "$S"` 单独导出周报。选用新的输出路径，核对文件数值和证据 ID。
