<p align="center">
  <img src="crates/rc-app/assets/app-icon.png" width="86" alt="研脉">
</p>

<h1 align="center">研脉 · EvidWeave</h1>

<p align="center">
  <strong>把研究问题、模型版本、实验结果和判断依据放在同一张画布上。</strong><br>
  本地保存 · 卡片复用 · 计算图回放 · 可编程总览
</p>

<p align="center">
  <a href="https://github.com/cuijiayu20/EvidWeave/releases/tag/v2.0.12"><img alt="2.0.12" src="https://img.shields.io/badge/release-2.0.12-3955CC"></a>
  <a href="#macos--apple-silicon"><img alt="macOS Apple Silicon" src="https://img.shields.io/badge/macOS-Apple%20Silicon-303744?logo=apple"></a>
  <a href="#windows--x64"><img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-0078D4?logo=windows"></a>
  <a href="LICENSE"><img alt="MIT" src="https://img.shields.io/badge/license-MIT-158366"></a>
</p>

<p align="center">
  <a href="https://github.com/cuijiayu20/EvidWeave/releases/download/v2.0.12/EvidWeave-2.0.12-macOS-arm64.zip"><strong>下载 Mac 版</strong></a> ·
  <a href="https://github.com/cuijiayu20/EvidWeave/releases/download/v2.0.12/EvidWeave-2.0.12-Windows-x64.zip"><strong>下载 Windows 版</strong></a> ·
  <a href="#快速上手">快速上手</a> · <a href="#命令行">CLI</a> ·
  <a href="skills/evidweave-cli/SKILL.md">AI 技能</a> ·
  <a href="CHANGELOG.md">更新记录</a> · <a href="https://github.com/cuijiayu20/EvidWeave/issues">反馈</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/compare-dark.png">
  <img src="docs/images/compare.png" alt="研脉的实验比较示例" width="100%">
</picture>

<p align="center"><sub>历史界面示例 · 在相同样本上复核两组实验，追溯具体评测。</sub></p>

## 为什么用研脉

「这个版本解决了哪个问题？精度提高时，哪些样本反而错了？当初为什么放弃另一条路线？」

研脉把一次实验、一条观察、一个模型版本或一张计算图保存为可反复引用的卡片。项目总览挑出今天要看的内容，树负责定位，画布用来组合和比较。研究者决定假设是否成立，并保留当时的依据、负面结果和后续修订。

| 你想做什么 | 从哪里开始 |
| --- | --- |
| 打开项目就看到待测实验和重点卡片 | 在项目总览按需排列区块，用 CLI 或 AI 调整 |
| 从模型回查实验 | 版本树中选版本，查看框架和该版本的关联记录 |
| 对比两个实验 | 将实验和比较卡放在同一画布，连接两个输入 |
| 记录错误样本和分析 | 打开卡片详情，上方填写属性，下方粘贴文字、截图或表格 |
| 解释梯度如何传播 | 打开计算图卡片，播放前向、反向，暂停或逐步查看 |
| 与他人分享研究数据 | 设置中导出空间备份或实验 CSV，按需连接 WebDAV |

## 安装

### macOS · Apple Silicon

1. 下载 [EvidWeave 2.0.12 (macOS arm64)](https://github.com/cuijiayu20/EvidWeave/releases/download/v2.0.12/EvidWeave-2.0.12-macOS-arm64.zip)，解压并将「研脉.app」拖入「应用程序」。
2. 升级时先用旧版导出空间备份，退出旧应用后替换应用包。项目和偏好保存在应用包之外。
3. 打开研脉，选择原来的空间或新建项目。该包采用本地签名，未经 Apple 公证。如系统限制运行，请先核对[发布页](https://github.com/cuijiayu20/EvidWeave/releases/tag/v2.0.12)的 `SHA256SUMS.txt` 和来源，或自行构建。

### Windows · x64

1. 下载 [EvidWeave 2.0.12 (Windows x64)](https://github.com/cuijiayu20/EvidWeave/releases/download/v2.0.12/EvidWeave-2.0.12-Windows-x64.zip)，解压到任意目录，双击运行 `EvidWeave.exe`（便携目录内同时附带 `rc-cli.exe` 与配套 AI 技能）。
2. 升级时先用旧版导出空间备份，关闭应用后替换目录即可。偏好与默认空间保存在 `%LOCALAPPDATA%\EvidWeave`。
3. 该包未经商业代码签名。如 Windows Defender SmartScreen 提示未知发布者，请先用 `Get-FileHash .\EvidWeave-2.0.12-Windows-x64.zip -Algorithm SHA256` 核对[发布页](https://github.com/cuijiayu20/EvidWeave/releases/tag/v2.0.12)的 `SHA256SUMS.txt`，确认无误后再运行，或自行从源码构建。

### 从源码构建

#### macOS

需要 Rust 稳定版、Cargo 和 macOS 命令行开发工具。在终端执行以下命令。

```sh
git clone --branch main https://github.com/cuijiayu20/EvidWeave.git
cd EvidWeave
sh scripts/package-macos.sh release
open target/release/EvidWeave.app
```

#### Windows x64

需要 Rust 稳定版（MSVC 或 GNU + MinGW-w64 工具链）。在 PowerShell 执行以下命令即可生成便携目录与压缩包（内含 `EvidWeave.exe`、`rc-cli.exe` 与配套技能）：

```powershell
git clone --branch main https://github.com/cuijiayu20/EvidWeave.git
cd EvidWeave
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 release
.\target\release\EvidWeave-2.0.12-Windows-x64\EvidWeave.exe
```

> 提示：Windows 下快捷键将 `⌘` 对应为 `Ctrl`、`⌥` 对应为 `Alt`（如 `Ctrl+K` 搜索、`Ctrl+,` 设置、`Ctrl+Z` 撤销、`Ctrl+Y` / `Ctrl+Shift+Z` 重做、`Ctrl+O` 打开空间）。应用数据默认保存在 `%LOCALAPPDATA%\EvidWeave`。安装 AI 技能可执行 `powershell -ExecutionPolicy Bypass -File scripts/install-skill.ps1`。

也可单独构建 CLI，执行 `cargo build --locked --release -p rc-cli`。仓库中的命令行程序和桌面应用共用同一个 Rust 后端。

## 第一次使用

首次打开 2.0.12 时，启动动画后会出现「新手引导」。在 WeatherOVD 的模拟场景中，把一次漏检写成研究问题，挑选假设，调整检测阈值，写下预测，再对照正确检出和误检的变化。

这段练习使用临时示例，退出后不保存练习内容，也不改动已有项目。可随时按 Esc 跳过，或从左侧「新手引导」重新开始。完成后可返回原页面、进入当前项目的问题工作台，或在未打开项目时新建项目。

## 从研究问题开始

打开项目后，在左栏点「问题工作台」。新建研究问题，或从问题树选一条已有问题。以下操作都在本机项目里完成。

1. 在「研究概览」添加假设或关联已有现象、实验。勾选需要区分的几种解释，点「检验勾选的假设」，在实验计划中选择模型版本。
2. 在「预测矩阵」的实验行和假设列交叉处填写预测。结果回来后关联本实验的观察，逐条选择符合、相反或无法判断。已有结果后补写的预测会标记为事后补记。旧预测只有在对应观察能定位到具体实验时才进入表格。
3. 在「条件与证据」筛选版本、切片和指标，查看每条判定的边界。点「据此记录决策」保留理由及适用条件，也可以在「决策历史」关联版本。局部排除不会全局隐藏其他解释。
4. 有运行轨迹时，打开「实测计算图」。点算子查看节点统计与代码位置。动画演示依赖方向，真实梯度由轨迹提供。跨版本对照限于同一基线、组件、样本和计算目标，按算子 ID 和操作类型对齐。

首页的「实验实测」要求该实验已有评测且全部计划版本都有已完成的非参考运行及评测。「计划基线」按每项实验分别统计。「对照与消融」检查是否有两组实测，消融还检查同一方案及基线的完整与消融版本。「已作判定」要求假设的每个关联实验都已有判定。仍需由研究员检查控制变量和结论是否成立。

## 从一张实验卡开始

以下示例对应 2.0.12。请先从发布包获取 `rc-cli` 或从源码构建，再运行下列命令。命令创建一个全新的演示空间，不修改已有项目。

```sh
RC="$PWD/target/release/rc-cli"
DEMO="$(mktemp -d)"
"$RC" demo "$DEMO"
P="$DEMO/projects/long-context-demo"
PLAN="$(mktemp)"
"$RC" ai "$P" example --json > "$PLAN"
"$RC" ai "$P" preview "@$PLAN" --json
"$RC" ai "$P" apply "@$PLAN" --json
"$RC" ai "$P" get exp_distinguish --json
printf '在研脉中打开空间 %s\n' "$DEMO"
```

打开「固定切分 vs 扩大 top_k 预算区分实验」。报告开头直接列出参照和实测版本，下方表格对齐结果。跨段 200 题中，预算翻倍后召回率从 0.51 升到 0.54。在同一篇文章里读完整结果、条件、误差与结论。外部结果卡显示来源实验，用于可视化和对比。代码溯源可查仓库、Git 提交号、GitHub 编号、改动、配置和来源。AI 和用户都能按证据补写，未知值保留为未记录。

| 想做什么 | 入口 |
| --- | --- |
| 看全部同类卡片 | 分类视图按实际类别筛选，覆盖研究记录、功能卡和自定义归纳。实验、现象、假设、错误和方法各有专门入口。 |
| 查看原始证据 | 实验视图选模型与版本，单击读报告，双击进入子层。版本卡可直接打开方法框架。 |
| 对照结果 | 实验画布已有两项实验、进度与失败样例。拖入比较卡，把输入卡右侧圆点连到比较卡。 |
| 追踪解释 | 推理画布展示假设、观察和比较。关联探索只读展示直接联系。 |
| 整理与复用 | 分类视图选择「自定 · 证据复核」，把已归档的卡复制回实验画布，来源和笔记不变。 |
| 自由组合 | 工作画布可混放各类卡片。按 Shift 框选后选择「归纳 / 组卡」，按需取名、分类、归档。 |

打开派生版本时，先看「相比父版本」。颜色和文字标出新增、移除、修改的组件及参数前后值。只有一边有记录的参数收在待核对项里。现象报告可直接回查来源实验和实际版本。详见[必要属性与关联](skills/evidweave-cli/references/relations.md)和[补录参数示例](skills/evidweave-cli/references/cards.md)。

**框选与关系卡**　按住 Ctrl 或 ⌘ 从画布空白处拖出选择框。拖动任一选中卡可成组移动，Delete 只移出当前层。右键将所选存为关系卡，或右键单卡将整组连线存为关系卡。拖入另一张画布后右键「还原为子卡片」。原卡、连线与标签共用。

## 快速上手

1. 打开项目。首页展示研究计数、实测进度、最近实验、计算图和最近观察。
2. 从「项目总览」标题的下拉菜单选「新建计算图示例」。这会在当前项目新建一张标为示例的卡片。
3. 点击「播放」，观察 `y = wx + b`、`L = y²`。示例中 `x = 3`、`w = 2`、`b = -1`，故 `y = 5`，`L = 25`，权重梯度为 `30`。从「梯度回传」可以直接进入反向过程。
4. 打开「实验视图」，按模型或版本查看自动排列的关联实验。同一实验只出现一次。单击卡片查看属性和写笔记，双击进入子层。按住 Shift 点选多张实验卡，再点「比较所选」。右键选「复制到实验画布」可自由摆放同一张卡，属性与笔记共用。重复复制会定位到已有卡片。
5. 在左侧滚动导航切换工作画布、推理画布或实验画布，从下方卡片列表拖入已有卡片。单击在右侧写笔记，双击普通卡进入子层。在「模型与版本」按模型展开，双击版本查看对应框架。通过「关联探索」只读查看直接联系，双击邻居切换中心。右键卡片打开「关联记录」，点选目标后可在右侧写笔记，再点「插入当前画布」。已有卡会显示「定位到卡片」。拖圆点到另一张卡连线，双击线写关系，右键可清空文字。断开手动连线或功能卡输入时，右键线身或输入圆点，核对两端名称后选择「断开这条线」。已有研究关系上的文字作为备注保存。拖卡片本体重叠可组合。方法画布右键空白处可添加模块或步骤。用 `[[卡片名]]` 引用其他卡片。粘贴的截图保存到项目资料，可被多张卡引用。
6. 按 `⌘,` 打开设置，查找源码目录、项目命令和备份选项。

**结构图和实测需要分开解读。** 已有模型结构按依赖关系播放。定义了输入值、算子和求导目标的标量算例会计算数值与梯度。真实训练轨迹由已有运行记录提供。详见[计算图格式](skills/evidweave-cli/references/flow.md)。

## 命令行

应用已内置 `rc-cli`。从「设置 → 命令行与 AI」复制项目路径，替换下面的 `P`。以下命令使用同一个终端会话。

```sh
RC="/Applications/研脉.app/Contents/MacOS/rc-cli"
P="/你的项目目录"
"$RC" ai --help
"$RC" overview "$P" --json
"$RC" ai "$P" list --search "计算图" --json
```

生成一份使用当前项目修订号的示例计划并预览。全新长文本演示项目包含三种画布和归档示例，其他项目提供计算图与总览示例。预览只读取项目。

```sh
PLAN="$(mktemp)"
"$RC" ai "$P" example --json > "$PLAN"
"$RC" ai "$P" preview "@$PLAN" --json
```

决定保存示例后再执行 `"$RC" ai "$P" apply "@$PLAN" --json`。回到应用后可从总览标题菜单选择「刷新卡片与总览」。如果期间项目已经变化，先重新读取并合并修改。

### 定制总览

用 `ai "$P" overview --json` 获取 `revision` 和 `config`，调整区块顺序、标题和条数。下面是一个区块配置示例，完整请求见[计划格式](skills/evidweave-cli/references/plan.md)。

```json
{
  "title": "本周研究",
  "panels": [
    {"kind": "progress"},
    {"kind": "pending", "title": "等待验证", "limit": 5},
    {"kind": "observations", "title": "最近发现"},
    {"kind": "computations"}
  ]
}
```

计数和卡片列表来自项目实时数据。用 `pinned` 指定已有卡片，用 `reset_overview` 恢复默认总览。

## AI 技能

[下载独立技能包](https://github.com/cuijiayu20/EvidWeave/releases/download/v2.0.12/evidweave-cli-2.0.12.zip)，把解压后的 `evidweave-cli` 目录放入客户端的技能目录。也可以在源码仓库中执行 `sh scripts/install-skill.sh`（macOS / Linux）或 `powershell -ExecutionPolicy Bypass -File scripts/install-skill.ps1`（Windows）安装到 Codex。重新打开客户端会话后，可直接提出研究需求。

> 用 $evidweave-cli 把本周待测实验放到总览顶部，保留已有置顶卡。根据我给的模型说明创建一张计算图，讲清楚哪条路径阻断了梯度。先给我看预览。

技能遵循[实验文章模板](skills/evidweave-cli/references/experiment-report.md)，只通过 `rc-cli ai` 修改卡片、画布和总览。2.0.2 支持推理画布、连线文字以及[画布编排和组卡](skills/evidweave-cli/references/canvas.md)。该入口会拒绝混入其他操作的计划。CLI 还包含供维护者使用的完整命令。需要在系统层面限制第三方代理时，应单独限制其文件和命令权限。

## 数据与开发

- `rc-core` 负责数据、关系、卡片、总览、计算图和原子写入。
- `rc-app` 负责原生桌面交互、画布、记录页与动画。
- `rc-cli` 提供项目查询、计划预览与提交。`skills/evidweave-cli` 是同版本的 AI 使用说明。
- 空间备份包含托管资料。外链文件、代码仓库、原始运行目录和模型权重请单独备份。恢复操作创建独立空间。

参考 [Grafana 的面板模型](https://github.com/grafana/grafana/blob/main/public/app/features/dashboard/state/DashboardModel.ts)、[micrograd 的反向传播](https://github.com/karpathy/micrograd/blob/master/micrograd/engine.py)、[React Flow 的边动画](https://reactflow.dev/examples/edges/animating-edges)、[GitHub CLI](https://github.com/cli/cli)、[OpenAI Skills](https://github.com/openai/skills) 和 [AFFiNE](https://github.com/toeverything/AFFiNE)。

[MIT 许可证](LICENSE)
