# 从源码构建与安装

在包含 `Cargo.toml`、`crates/rc-cli` 和 `scripts/package-macos.sh` 的研脉仓库根目录操作。若尚无本地源码且用户要求构建，使用 [官方仓库](https://github.com/cuijiayu20/EvidWeave)。先确认 Rust 与 Cargo 可用。macOS 构建需要 Command Line Tools。

## 只构建 CLI

```sh
cargo build --locked --release -p rc-cli
cli="${CARGO_TARGET_DIR:-target}/release/rc-cli"
"$cli" --version
"$cli" guide
cargo test --locked -p rc-cli
```

需要独立安装时可执行 `cargo install --locked --path crates/rc-cli`。先确认现有命令的来源，保留用户已经在使用的应用内置入口。编译缓存齐备时可给 Cargo 加 `--offline`。

## macOS 桌面应用

```sh
cargo check --locked --workspace --all-targets
cargo test --locked --workspace
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=python python3 -m unittest discover -s python/rc -p 'test*.py'
scripts/package-macos.sh release
app="${CARGO_TARGET_DIR:-target}/release/EvidWeave.app"
codesign --verify --deep --strict "$app"
"$app/Contents/MacOS/rc-cli" --version
```

构建脚本会给本机架构的程序做临时签名。用户要求安装时，将验证后的应用放到 `/Applications/研脉.app`，核对原有包标识和安装位置，避免并存多个启动入口。保存并退出旧应用后再重开。要使用随应用一起升级的命令行工具，可以把 `/Applications/研脉.app/Contents/MacOS` 加入 PATH，或在已有的命令搜索目录放置调用该路径的启动脚本。清理 `target` 前，确认命令入口没有指向它。`scripts/install-skill.sh` 可从源码安装或更新此技能。

## 独立验证

在新临时目录创建合成示例，不使用研究者的真实项目做写入测试。使用上面构建的 `cli` 或设为 `"$app/Contents/MacOS/rc-cli"`。

```sh
sandbox="$(mktemp -d)"
"$cli" demo "$sandbox/space"
P="$sandbox/space/projects/long-context-demo"
"$cli" inspect "$P" --json
"$cli" get "$P" cmp_budget --json
"$cli" get "$P" eval_a0_v1 --json
"$cli" validate "$sandbox/space"
```

当前示例中预算比较从 0.51 到 0.54，差值为 3 个百分点，引用两次运行。查询和校验都应成功。桌面版可用 `"$app/Contents/MacOS/EvidWeave" --space "$sandbox/space" --page cli --screenshot "$sandbox/cli.png"` 查看命令窗口。验证结束后按任务要求清理本次创建的临时目录。
