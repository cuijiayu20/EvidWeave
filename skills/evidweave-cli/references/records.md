# 记录、实现位置与审阅

用 `rc-cli guide` 查看本机支持的参数。先核对项目里的现有记录及来源，后续命令使用刚刚读到的真实 ID。下方示例使用已设定的 `P`（项目）、`S`（空间）和 `SRC`（源码根目录），避免把示例路径写进真实研究记录。

按[卡片组织规则](cards.md)选择归属、版本号和复用粒度。写入实验错误前先核对本机命令支持该记录格式。

## 把原话写成可以接续的记录

从研究者能认出的名字找已有对象。以来源位置、研究对象、条件、运行与评测身份核对是否同一件事。同一记录已有就引用，重复导出沿用原来源。新测量用新身份，不能只凭标题或数值相同合并。没有正式实验的观察也可以单独记录。只有猜想时保留猜想语气。

例如「把昨天那组雨天结果记一下，感觉远处更差」含两件事。若能找到总体测量就关联它；「远处更差」缺距离标注时只能记为研究者待核实的观察，不能把总体分数填作远处结果。已有证据与原话冲突时保留二者并标明范围。不要要求研究者填写下面的内部结构。

写观察时，用 `text` 写现象，`conditions` 写成立条件，`source` 留页码、图表或相对文件与样本定位，`judgment` 在应用里标为「研究者判断」，仅填写研究者本人的判断。助手对范围和证据的分析另行说明。`count` 和 `total` 同时提供，注明 `unit`；只有比例就不编造计数。`coverage` 取 `recorded`、`partial`、`incompatible` 或 `not_observed`。已测未见要求实际有受测样本且发生数为零。未测不填零。`findings` 可按现象关联首次发现、意外、支持、反例、边界或复测。`evidence` 引用实际比较、评测或其他已有依据，`experiment_ids` 单列所属实验。没有来源的个人想法标出口述与待核实。

一条观察可以符合某条预测，同时与另一条相反。逐条保留研究者的判断。只给出整体评论时，不把它自动套给每条预测。需要写入时用 `prediction_matches` 按已关联预测分别保存 `consistent`、`contrary` 或 `inconclusive`。尚未作判断的条目留空。

例如「新版本在雨天多纠正 1 个，也多错 1 个，总数持平」。把这句话用作观察正文，样本范围和计分环节放在条件，出处写简短材料名和页码、相对文件或行号。原始列名、样本编号清单和脚本不要塞进这几项，必要时在可展开的复核材料保留。明细可以用源文件和行号原位回查，无需另建重复记录。

## 研究记录间的联系

先按[关系设计](relations.md)区分事实、引用和组成。自定义卡、画布层级和功能卡通过[画布计划](canvas.md)写入。

- 用 `get` 的 `related_ids` 读取直接邻居，`references` 核对字段反查。外部项目用 `--space "$S"` 指定登记空间。AI 直接写入有出处的事实联系时给 `link` 加 `--author ai`，仅供研究者确认的联系先留作建议。
- 新预测用 `prediction`，可用 `anticipates` 指向现象。复测计划用 `retests`，实际复测来自观察。成因假设作为方案依据用 `based_on`，方案假设的检验对象用 `concerns`。实验来由可用 `triggered_by`、`replicates`、`extends`。决策 `about` 可按对象带 `--action continue|pause|abandon|resume` 和 `--reason`。
- `on_slice` 可加 `--slice-version N`。观察的实际组件用 `observed_at`。论文联系在空间层使用 `cites`、`compares_with`、`improves_on`、`introduces`、`inspires`。项目端点使用登记的项目编号限定。
- 补录 `run_context.conditions` 沿用完整上一版内容。按实际使用记录 `datasets` 的阶段、数据版本和划分。显式分组用 `repeats`，报告值核对用 `reports`。只有同一 `namespace` 下提供 `train_keys` 和 `eval_keys` 才能报告这两份清单的交集。

## 模块对应的代码

按研究者阅读的粒度建图。顶层用简短中文说明功能，例如「生成候选框」，下层才展开选择、解码和筛选等实现，并写清实际的数据依赖。流程按真实条件分支和循环，不能为整齐强排成一条线。父节点也可绑定入口代码，源码放在专用位置，避免贴进标题、说明或边标签。版本、参数只在区分对象或解释变化时出现。

- 在「设置 → 通用 → 项目源码位置」查看这个项目的源码根目录。默认使用项目目录。代码仓库独立存放时，选择仓库根目录，CLI 命令同时传 `--source-root "$SRC"`。从「设置」中的「高级工具」打开「查看项目命令」，复制的查询命令会带上本机选定的目录。
- 项目内保存 `code_ref.file` 的相对路径、从 1 起算的 `line`、函数或类名 `symbol`，有版本依据时保留 `commit`。默认只写模块职责和可进入的子层。用户需要定位时，按模块给出相对路径、行号和符号；另选根目录时说明从哪里算起。核对代码是否对应历史版本，如果本机工作副本可能不同，说明限制。
- 先为图选定真实的所属版本、模型或方案。尚未实现的设计可以挂在方案下。先说清每个环节解决什么问题，再拆到子模块并关联到具体组件、脚本或函数。同一环节可对应多个实现。结构发生变化时创建新版本并保留旧版结构。

```sh
rc-cli inspect "$P" --source-root "$SRC" --json
rc-cli get "$P" "$MAP_ID" --source-root "$SRC" --json
rc-cli add-method-node "$P" "$MAP_ID" "编码器" --kind module --code 'src/model.py:42:Encoder.forward' --source-root "$SRC" --json
rc-cli map-node "$P" "$MAP_ID" "$NODE_ID" "$BASELINE_ID" "$VERSION_ID" 'code:src/model.py:42:Encoder.forward' --source-root "$SRC" --json
```

前两条用于读取，后两条会写入。映射后核对节点与版本两端。查组件时，`method_mappings` 列出直接指向它的图、步骤和版本。共用同一份结构的其他版本不自动继承这些联系。

- 用 `get "$P" "$MAP_ID"` 读取方法图。节点嵌在方法图内，不能单独用节点 ID 调用 `get`。按 `node_id`、`mapping_id` 和 `version_id` 核对 `entity.mappings` 与 `source_locations` 中的相对路径、行号和符号。
- 用 `get "$P" "$VERSION_ID"` 查看 `research_chain.method_map_ids`。版本返回的 `source_locations` 只列结构快照中的位置，节点映射仍从方法图查。
- 映射里的 `commit` 可能沿用版本记录。需要证明代码版本时，核对实际仓库的提交和文件改动。缺少本地源码或版本依据就标为未核实。


## 在 2.0 中记录

只把补充材料写入卡片，按[计划格式](plan.md)合并原文。正式研究记录和源码保持原样。
