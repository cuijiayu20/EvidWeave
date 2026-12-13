<p align="center">
  <img src="crates/rc-app/assets/app-icon.png" width="86" alt="研脉">
</p>

<h1 align="center">研脉 · EvidWeave</h1>

<p align="center">
  <strong>把研究问题、模型版本、实验结果和判断依据放在同一张画布上。</strong><br>
  本地保存 · 卡片复用 · 计算图回放 · 可编程总览
</p>

<p align="center">
  <a href="https://github.com/cuijiayu20/EvidWeave/releases/tag/v2.0.0"><img alt="2.0.0" src="https://img.shields.io/badge/release-2.0.0-3955CC"></a>
  <a href="#安装"><img alt="macOS Apple Silicon" src="https://img.shields.io/badge/macOS-Apple%20Silicon-303744?logo=apple"></a>
  <a href="LICENSE"><img alt="MIT" src="https://img.shields.io/badge/license-MIT-158366"></a>
</p>

<p align="center">
  <a href="https://github.com/cuijiayu20/EvidWeave/releases/download/v2.0.0/EvidWeave-2.0.0-macOS-arm64.zip"><strong>下载 Mac 版</strong></a> ·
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

1. 下载 [EvidWeave 2.0.0](https://github.com/cuijiayu20/EvidWeave/releases/download/v2.0.0/EvidWeave-2.0.0-macOS-arm64.zip)，解压并将「研脉.app」拖入「应用程序」。
2. 升级时先用旧版导出空间备份，退出旧应用后替换应用包。项目和偏好保存在应用包之外。
3. 打开研脉，选择原来的空间或新建项目。该包采用本地签名，未经 Apple 公证。如系统限制运行，请先核对[发布页](https://github.com/cuijiayu20/EvidWeave/releases/tag/v2.0.0)的 SHA-256 和来源，或自行构建。

### 从源码构建

需要 Rust 稳定版、Cargo 和 macOS 命令行开发工具。在终端执行以下命令。

```sh
git clone --branch v2.0.0 https://github.com/cuijiayu20/EvidWeave.git
cd EvidWeave
sh scripts/package-macos.sh release
open target/release/EvidWeave.app
```

也可单独构建 CLI，执行 `cargo build --locked --release -p rc-cli`。仓库中的命令行程序和桌面应用共用同一个 Rust 后端。

## 快速上手

1. 打开项目。首页展示研究计数、实测进度、最近实验、计算图和最近观察。
2. 从「项目总览」标题的下拉菜单选「新建计算图示例」。这会在当前项目新建一张标为示例的卡片。
3. 点击「播放」，观察 `y = wx + b`、`L = y²`。示例中 `x = 3`、`w = 2`、`b = -1`，故 `y = 5`，`L = 25`，权重梯度为 `30`。从「梯度回传」可以直接进入反向过程。
4. 进入综合画布，从卡片列表拖入已有卡片。双击进入子层，右键打开详情。用 `[[卡片名]]` 引用其他卡片。粘贴的截图保存到项目资料，可被多张卡引用。
5. 按 `⌘,` 打开设置，查找源码目录、项目命令和备份选项。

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

生成一份使用当前项目修订号的示例计划并预览。预览只读取项目。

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

[下载独立技能包](https://github.com/cuijiayu20/EvidWeave/releases/download/v2.0.0/evidweave-cli-2.0.0.zip)，把解压后的 `evidweave-cli` 目录放入客户端的技能目录。也可以在源码仓库中执行 `sh scripts/install-skill.sh` 安装到 Codex。重新打开客户端会话后，可直接提出研究需求。

> 用 $evidweave-cli 把本周待测实验放到总览顶部，保留已有置顶卡。根据我给的模型说明创建一张计算图，讲清楚哪条路径阻断了梯度。先给我看预览。

技能只通过 `rc-cli ai` 修改卡片和总览。该入口会拒绝混入其他操作的计划。CLI 还包含供维护者使用的完整命令。需要在系统层面限制第三方代理时，应单独限制其文件和命令权限。

## 数据与开发

- `rc-core` 负责数据、关系、卡片、总览、计算图和原子写入。
- `rc-app` 负责原生桌面交互、画布、记录页与动画。
- `rc-cli` 提供项目查询、计划预览与提交。`skills/evidweave-cli` 是同版本的 AI 使用说明。
- 空间备份包含托管资料。外链文件、代码仓库、原始运行目录和模型权重请单独备份。恢复操作创建独立空间。

参考 [Grafana 的面板模型](https://github.com/grafana/grafana/blob/main/public/app/features/dashboard/state/DashboardModel.ts)、[micrograd 的反向传播](https://github.com/karpathy/micrograd/blob/master/micrograd/engine.py)、[React Flow 的边动画](https://reactflow.dev/examples/edges/animating-edges)、[GitHub CLI](https://github.com/cli/cli)、[OpenAI Skills](https://github.com/openai/skills) 和 [AFFiNE](https://github.com/toeverything/AFFiNE)。

[MIT 许可证](LICENSE)
