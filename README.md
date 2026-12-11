# 研脉 · EvidWeave

研脉是一款本地优先的 macOS 科研工作台。它把论文里的方法、代码里的实现，以及实验里观察到的现象放在同一个项目中。点开一条结论，可以沿人工判定找到具体评测、运行和版本，核对这个结论在什么条件下成立。

![合成的长文本推理项目。左侧为领域模型，右侧为理想模型，中间的观察段落可关联两侧卡片。](docs/model-comparison.png)

## 五分钟试用

需要安装 Rust 和 macOS Command Line Tools。以下命令会用内置的**合成演示数据**创建一个「长文本推理」空间，适合首次试用。请为 demo 选择一个新的目录。

```sh
git clone https://github.com/cuijiayu20/EvidWeave.git
cd EvidWeave
cargo run --locked -p rc-cli -- demo ../evidweave-demo
cargo run --locked -p rc-app -- --space ../evidweave-demo
```

在「方法与流程」中查看检索流程的分支，从步骤跳到基线组件。在「实验 · 运行 · 判定」查看切片评测，再从「结论」追到引用它的原始 Run。「模型对照」并排显示领域模型、差距正文和理想模型，支持从一句观察开始，之后再绑定卡片。

### 构建可双击的 macOS 应用

```sh
scripts/package-macos.sh release
open target/release/EvidWeave.app
```

打包脚本为本机架构构建并作本地签名。应用包内的命令行工具位于 `Contents/MacOS/rc-cli`。从旧版 Research Canvas 升级后，原数据目录与空间登记继续可用。项目也可以直接从原来保存的文件夹打开。

## 项目怎么组织

| 研究工作 | 可以在研脉中做什么 |
|---|---|
| 画出理想能力与现实差距 | 在领域和理想画布间写对照段落，给观察加锚点，提出现象、问题和竞争假设。 |
| 读懂方法并核对实现 | 抽象架构图和流程图记录步骤、分支、回路和退出条件。具体实现按基线、版本、组件、静态算子图组织，可以映射到代码位置。 |
| 做实验和作判定 | 关联多个基线和运行，分别记录数据版本、切片版本、评测协议、样本量与结果。研究者选择具体证据，再写判定。 |
| 整理与写作 | 在收件箱审阅增量提议，引用 ZIP 快照或已登记的目录，撰写带 LaTeX 公式的卡片和判据，导出周报、论文表和证据附录。 |

空间保存项目目录和共享知识，项目中的实体及关系以 JSON 和 JSONL 存放。外部材料、模型权重和实验产物由各自的原始路径或项目内快照管理。备份项目时也要备份需要随项目迁移的外部材料。架构分层、关系语义和里程碑的完整说明见[设计文档](设计.md)。

## 记录与导出

Python 记录器位于 `python/rc/`，仅使用标准库。在实验环境中将仓库的 `python/` 加入 `PYTHONPATH`，用 `rc.start(project=...)` 启动记录，用 `log_eval(...)` 写入带数据与切片身份的评测，结束时调用 `finish()`。项目默认运行目录为 `runs/`。外部训练与推理由研究者自己的脚本执行。

以下命令可以直接在上述演示空间上执行：

```sh
project=../evidweave-demo/projects/long-context-demo
cargo run --locked -p rc-cli -- import-rc "$project"
cargo run --locked -p rc-cli -- validate ../evidweave-demo
cargo run --locked -p rc-cli -- export-paper "$project" ../evidweave-output ../evidweave-demo
```

导出目录中包含 Markdown 和 LaTeX 论文实验表、证据附录与周报。设计中的演示数据、阈值和数值用于说明软件行为。

## 开发与测试

```sh
cargo check --locked --workspace --all-targets
cargo test --locked --workspace
PYTHONPATH=python python3 -m unittest discover -s python/rc -p 'test*.py'
```

- `crates/rc-core` 实现实体、关系、存储、校验、推导和导出。
- `crates/rc-app` 实现基于 egui/eframe 的桌面界面。
- `crates/rc-cli` 提供校验、迁移、运行导入、提交扫描和导出命令。
- `python/rc` 提供外部实验记录器。

## 授权

本仓库中的原创源码、设计文档和应用图标采用 MIT 许可证。你可以使用、修改、再分发和商用，分发时须保留版权声明及许可文本。第三方依赖各自遵循其许可证。完整条款见 [LICENSE](LICENSE)。
