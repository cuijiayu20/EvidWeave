<p align="center">
  <img src="crates/rc-app/assets/app-icon.png" width="78" alt="研脉">
</p>

<h1 align="center">研脉 · EvidWeave</h1>

<p align="center">
  <strong>面向 AI 研究的本地科研管理工具</strong><br>
  从研究问题追到代码改动，从一次实验回看当时的判断。
</p>

<p align="center">
  <a href="https://github.com/cuijiayu20/EvidWeave/releases/download/v2.2.2/EvidWeave-2.2.2-Windows-x64-Setup.exe"><strong>Windows x64 · EXE</strong></a> ·
  <a href="https://github.com/cuijiayu20/EvidWeave/releases/download/v2.2.2/EvidWeave-2.2.2-macOS-arm64.dmg"><strong>macOS Apple Silicon · DMG</strong></a> ·
  <a href="#安装">安装</a> · <a href="#将-cli-加入-path">CLI 加入 PATH</a> · <a href="#试用示例">试用示例</a> ·
  <a href="#接入-codex">接入 Codex</a> · <a href="docs/guide.md">使用手册</a> ·
  <a href="CHANGELOG.md">更新记录</a>
</p>

你让 AI 优化检索模块，它交回一版代码，召回率提高了。**它改了分块方式，还是加了重排器？这次评测跑的是哪份代码？下一轮该保留哪一处改动？**

研脉把研究问题、竞争假设、模型版本和实验结果关联起来。改代码前，你能把要检验的假设和允许改动的范围交给 AI。跑完实验后，你能从一个分数查回运行记录、Git 提交、组件和参数，再决定要做哪一组消融。

训练和评测继续用你自己的脚本。研脉在本地保存研究记录，可以单独使用，也可以让 Codex 通过随附的 `rc-cli` 读取项目、整理卡片。

## 从哪里开始

从**模型版本树**开始。点左侧分支图标，在侧面展开版本树，当前展示页保持打开。再点一次返回原侧栏。要看完整版本树，点「研究库 → 版本树」。还没有项目时，先点「文件 → 新建项目」，再到版本树点「新建模型」。

左侧保留**总览、研究库、画布**。在总览继续上次的研究，在研究库查实验、问题和模型，在画布上整理卡片。顶栏可切换工作空间和项目。

| 操作 | 在模型版本树和画布上 |
| --- | --- |
| 单击卡片 | 打开写作，记录改动、想法和结果 |
| 双击卡片 | 进入子卡，沿顶部路径返回上层 |
| 右键卡片 | 在「卡片关系」查找关联实验、版本和证据 |

**视图**按规则自动列出记录。**画布**只放你选的卡片，位置和连线由你安排。两处共用同一张卡，从画布移走它，原记录仍在。未关联模型的记录可在树上右键任一模型，选择「全部卡片」查找。领域与理想模型、统计分析、结论与决策在「研究库 → 全部视图」。

点「帮助 → 卡片操作」查看操作说明，或点「帮助 → 重新开始新手引导」跟着演示操作。

- **左屏用 Codex，右屏看研脉。** 右键复制卡片上下文，带上所选记录和模型版本。外部写入后，研脉提示哪些记录发生变化。需要先核对时，把计划粘贴到「文件 → 导入与审阅」，查看具体字段和正文再决定是否采纳。
- **对着证据写笔记。** 在阅读标签上右键选择「在右栏对照打开」。画布下方提供选择、平移、连线、笔记、缩放与撤销。按 F1 查当前操作。
- **让外部 AI 定义可复用的分析。** 先用六种内置功能卡。需要自定义统计时，在功能卡栏导入定义，连接实验，复制计算任务。外部脚本计算后交回表格、曲线或样本，研脉核对来源和输入指纹。改变参数后上次结果仍可查看，并标记待重算。[外部功能卡协议和两个示例](skills/evidweave-cli/references/external-functions.md)

## 继续上次的研究

打开「项目总览」，从上次的实验、问题或版本继续。点「待核对实验」查缺测版本、对照条件和代码差异。每个项目单独记住上次查看的记录。

在「实验记录」单击一项，右侧会列出实际运行、登记版本、代码改动、指标和关联假设。点版本名查看完整报告，点「结构与源码」定位组件。勾选两项或多项实验，点「创建比较卡」或「打开比较卡」。窄窗口中详情移到列表下方。

<img src="docs/images/experiment-review.png" alt="实验列表和同一窗口中的实际运行、代码与评测详情，使用长文本推理模拟数据" width="100%">

## 围绕一个问题管理实验

在「领域与理想模型」里梳理已有方法、目标能力和部署限制，也可以从一张异常图或一次复现直接提出问题。问题、假设、实验各有自己的卡片，可以连在一起，也可以把值得深入的现象提炼成子问题。

下面以[长文本推理演示项目](#试用示例)为例。分数、提交号和源码位置均为**模拟数据**。

**为什么模型容易漏掉跨段证据？** 可能是固定长度分块切断了论证，也可能只是检索时取回的候选太少。先设计一个实验区分这两种解释。

1. 在「问题工作台」把跨段漏检的样例挂到这个问题下，分别写下两种假设。勾选两条假设，点击「检验勾选的假设」。
2. 在「预测矩阵」记录预期。保持 512 token 分块不变，把 `top_k` 从 5 调到 10。第一种解释预计召回率提高不到 5 个百分点，第二种预计至少提高 20 个百分点。
3. 在「条件与证据」核对同一批 200 道跨段题。`recall@5` 从 51% 升到 54%，只提高了 3 个百分点。这削弱了「只要多取候选就够了」的解释。分块边界的作用还需要单独验证。
4. 在「决策历史」写下下一步和理由。保留这次效果有限的实验，下次换模型或让另一个 AI 接手时，可以查到当初为什么转向分块和重排。

<img src="docs/images/research-workbench.png" alt="问题工作台同时展示两条假设、预测和跨段召回的观测结果" width="100%">

一次实验可以比较多个基线，一个版本也可以参加多项实验。研脉分别保留计划版本和实际运行。看到结果后再填写的预测会标为事后补记。

## AI 到底改了什么

打开「版本树」，找到本次实验实际使用的模型版本，查看「相比父版本」。这里按**实际派生关系**比较组件、连线和参数。比如下面的 v1 和 v2 都从原模型出发，v3 才是从 v2 派生的消融版。

| DenseRAG 版本 | 从哪版改 | 记录中的改动 | Git 提交 | 跨段 recall@5 |
| --- | --- | --- | --- | ---: |
| 原模型 | — | 固定分块，`top_k = 5` | `a100001` | 51% |
| v1 | 原模型 | 只把 `top_k` 从 5 调到 10 | `a100001` | 54% |
| v2 | 原模型 | 换成语义分段器，增加跨段重排器 | `a200009` | 88% |
| v3 | v2 | 保留语义分段器，移除重排器 | `a200010` | 71% |

**同一个 Git 提交也能跑出两个结果。** 原模型和 v1 的差别在运行参数里。v2 同时改了两处，仅凭 51% → 88% 无法判断重排器贡献了多少。比较 v2 和 v3，移除重排器后召回率下降了 17 个百分点。完整方案的 P95 延迟却达到 268 ms，超过项目设定的 220 ms 上限。下一轮可以保留语义分段，单独测试更轻量的重排器。

<img src="docs/images/version-changes.png" alt="DenseRAG v2 的版本报告列出替换的分段器、新增的重排器、代码位置及待核对参数" width="100%">

| 想核实什么 | 在研脉里看哪里 |
| --- | --- |
| 具体改了哪个函数？ | 在「方法与架构」沿组件进入子模块。示例中的分段器对应 `rag/semantic_chunker.py:42`，重排器对应 `rag/reranker.py:19`。设置「项目源码位置」后可以预览本地代码，查看旧版时先核对本地提交。 |
| 计划和实际用的一样吗？ | 对照实验计划、实际运行的配置、权重和日志。比如计划里学习率是 `5e-5`，运行配置是 `1e-4`，把两个值和来源都留下，按实际运行解释结果。比较父子版本时，只在一侧有值的参数会列为待核对。 |
| 总分上升，哪些样本仍然失败？ | 从实验报告回看切片、评测条件和异常样本。可以给错误图像画框，保留反例，再决定哪些样本值得归为同一种模式。 |
| 哪一步开始出现异常？ | 在「实测计算图」点算子，查看轨迹提供的节点统计、梯度和源码位置。没有实测轨迹时，结构动画只演示数据依赖。 |

**这些记录从哪里来？** 组件差异依赖已保存的结构快照和源码映射。Git 和运行信息可以由外部脚本记录，也可以根据已有配置、日志和提交补录。研脉不会后台监控 AI 的每次编辑，也无法凭一条提交号判断谁改了哪行代码。

## 安装

- **Windows x64**　下载 [安装程序 EXE](https://github.com/cuijiayu20/EvidWeave/releases/download/v2.2.2/EvidWeave-2.2.2-Windows-x64-Setup.exe)，退出研脉和正在运行的 rc-cli，运行安装程序，在「选择安装位置」中点「浏览」选择目录。升级默认沿用原位置，换盘安装时会更新快捷方式和已启用的 CLI。工作区和研究项目仍在原处。
- **macOS · Apple Silicon**　打开 [磁盘映像 DMG](https://github.com/cuijiayu20/EvidWeave/releases/download/v2.2.2/EvidWeave-2.2.2-macOS-arm64.dmg)，将研脉拖到「应用程序」，从那里启动。

首次打开时，跟随高亮区域点「下一步」。按 `Esc` 跳过，随时可从「帮助 → 重新开始新手引导」重看。按 `F1` 搜索使用手册。

从「文件 → 新建空间」选择保存位置，再新建或关联项目。左上角可以切换项目。需要给项目树留出空间时，拖动左栏分隔条或点「收起导航」。进入子卡片后，点击顶部路径中的名称返回任意上级。

升级前请导出空间备份，另行保存外链文件、源码仓库、原始运行目录和模型权重。Windows 包未做商业代码签名，Mac 包使用本地签名，未经 Apple 公证。[发布页](https://github.com/cuijiayu20/EvidWeave/releases/tag/v2.2.2)另提供 ZIP 包和 `SHA256SUMS.txt`。

### 将 CLI 加入 PATH

1. 在「设置 → 命令行与 AI」开启「命令行工具」。研脉会安装 `rc-cli` 并自动加入 PATH。检测到手动安装的旧版时，点「确认接管并安装」。
2. 重新打开终端和 Codex，运行 `rc-cli --version`。
3. 需要卸载时关闭同一开关。研脉会移除它管理的 CLI 和 PATH 条目。

## 试用示例

在 PowerShell 或 macOS 终端里运行以下命令。若主目录下已有 `EvidWeave-Demo`，请把两行命令中的目录名一起换成新名称。

```sh
rc-cli demo "$HOME/EvidWeave-Demo"
rc-cli ai "$HOME/EvidWeave-Demo/projects/long-context-demo" get mv_a2 --json
```

在研脉选择「文件 → 打开空间」，打开主目录下的 `EvidWeave-Demo`。先在「版本树」展开 DenseRAG，再打开「研究库 → 问题工作台」查看两条预测。上面命令返回的 `report` 是 v2 的版本报告，`traceability` 包含提交号和组件源码位置。

## 接入 Codex

1. [下载配套技能](https://github.com/cuijiayu20/EvidWeave/releases/download/v2.2.2/evidweave-cli-2.2.2.zip)，把解压后的 `evidweave-cli` 文件夹放进 Codex 的技能目录。默认位置为 Windows 的 `%USERPROFILE%\.codex\skills` 或 macOS 的 `~/.codex/skills`。重新打开 Codex 会话。
2. 从研脉「设置 → 命令行与 AI」复制项目路径。需要核对代码时，同时提供模型仓库的位置。若 Codex 找不到命令，可直接提供 `rc-cli` 的完整路径。
3. 选择下面一段交给 Codex，把方括号内的内容替换成你的项目资料。

**动手前，先让 AI 查清楚这轮要验证什么。**

```text
用 $evidweave-cli 读取 [研脉项目路径]，围绕 [研究问题] 查之前的实验。
列出已试过的方案、失败条件和仍有分歧的解释。结合 [源码仓库路径]，
指出这轮要从哪个版本出发，建议只改哪个组件，哪些参数必须固定，
以及什么结果会让我们放弃这个解释。先给方案，不改代码和记录。
```

**实验后，核对 AI 实际交付的改动。**

```text
用 $evidweave-cli 读取 [研脉项目路径] 中的 [实验名]。
对照 [Git diff、运行配置和评测结果]，逐项列出计划改动、实际改动和出处。
写清文件、函数、参数前后值、运行提交与评测条件。保留退化和失败样例。
缺失信息标为未记录，冲突值并列。先预览准备补到实验卡上的内容。
```

[配套技能](skills/evidweave-cli/SKILL.md)通过 `rc-cli ai` 读取记录、预览修改并按授权更新卡片、画布和项目总览。模型代码仍在你的代码仓库里修改。原始运行、评测和研究判定由各自的记录入口维护。

<details>
<summary>手动查询、预览和提交卡片修改</summary>

以下命令在项目目录中执行，`plan.json` 是按[计划格式](skills/evidweave-cli/references/plan.md)准备的修改文件。

```sh
rc-cli ai . list --search "top_k" --json
rc-cli ai . overview --json
rc-cli ai . preview "@plan.json" --json
```

确认预览后运行 `rc-cli ai . apply "@plan.json" --json`。如果项目已经变化，重新读取受影响的卡片并合并改动。桌面端会提示「外部更新」，点击可定位。未看到变化时按 F5 刷新。

</details>

## 把实际运行的代码和结果记下来

已有实验可以从配置、日志、评测表和 Git 差异开始整理。新实验可以在训练或评测脚本里接入 [Python 记录器](python/rc/recorder.py)。在「设置 → 命令行与 AI → Python 运行记录器」复制模块目录，将它或仓库的 `python/` 目录加入 `PYTHONPATH`，在模型仓库中调用下面的代码，变量取自你的评测脚本。

```python
import rc

run = rc.start(
    project=project_dir,           # 研脉项目目录
    repo_dir=model_repo,           # 实际执行的模型代码仓库
    version_id=version_id,         # 项目中已有的模型版本 ID
    params={"top_k": cfg.top_k},
    seed=seed,
)

# 在这里运行你的评测，取得 recall_at_5 和 sample_count
run.log_eval(
    dataset_id=dataset_id, dataset_version=dataset_version,
    slice_id="cross_boundary", slice_version=1,
    metric="recall@5", value=recall_at_5, sample_count=sample_count,
    protocol="exact_span_match", eval_script_version=eval_version,
)
run.finish()
```

点「实验记录 → 导入运行」，再选中对应实验，点「关联运行」。也可在终端执行 `rc-cli import-rc "研脉项目目录"`。

记录器在 `rc.start()` 时读取 Git 提交。已跟踪的改动和未被忽略的常见新增源码（包括 Python、C++ 和 CUDA）会写入本地 `uncommitted.diff`，参与版本识别。请在共享前检查补丁内容。未跟踪的配置、权重和数据请另存，或将应纳入版本的配置加入 Git。新增源码超过 128 个文件、合计超过 8 MiB 或无法完整读取时，会提示核对源码。旧记录缺失的源码无法自动补回。

## 从源码构建

使用 Rust 稳定版，在仓库根目录执行对应命令。Windows 需要 MSVC 或 MinGW-w64，macOS 需要命令行开发工具。

| 平台 | 打包桌面程序 | 安装仓库中的 Codex 技能 |
| --- | --- | --- |
| Windows PowerShell | `powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 -Profile release -Installer` | `powershell -ExecutionPolicy Bypass -File scripts/install-skill.ps1` |
| macOS 终端 | `sh scripts/package-macos.sh release && sh scripts/package-dmg.sh` | `sh scripts/install-skill.sh` |

构建 Windows 安装程序需要 NSIS 3。DMG 位于仓库根目录，其余安装包默认输出目录为 `target/release/`。仅构建 CLI 可运行 `cargo build --locked --release -p rc-cli`。

[使用手册](docs/guide.md) · [实验报告模板](skills/evidweave-cli/references/experiment-report.md) · [版本与参数记录](skills/evidweave-cli/references/cards.md) · [画布与组卡](skills/evidweave-cli/references/canvas.md) · [计算图](skills/evidweave-cli/references/flow.md) · [反馈问题](https://github.com/cuijiayu20/EvidWeave/issues) · [MIT 许可证](LICENSE)
