# Sidecar

本仓库的组织级交付、Issue、PR 与验收规范见 [PerishLab delivery governance](https://github.com/PerishLab/.github/blob/main/GOVERNANCE.md)；本文件仅约束 `sidecar` 仓库自身的技术边界、协议不变量与交付纪律。

## Question

本地多进程应用（如 `stim.io` 等消费方）在宿主机上同时运行 server、client、daemon、desktop 与 dev-server 等独立 workload 时，若缺乏统一进程控制面，业务代码或外围脚本就必须自行承担进程身份标记、PID 追踪、动态端口与资源注入、本地服务发现、单次 inspect 探测及彻底清理，甚至被迫向业务进程命令行注入控制面参数。`sidecar` 将这层产品中立的本机 IPC 进程控制面抽离为独立边界，使所有目标进程保持对 manifest、broker、stamp 与 runtime 模型的完全无感（business unawareness）。

## Responsibility

`sidecar` 是基于 IPC 的本地 sidecars 进程控制面，围绕五项产品中立抽象与运行时边界展开：

- **Manifest-closed lifecycle**：`sidecar.toml` 声明各 target 的 command、cwd、args、env、stamps、readiness、inspect、status、stop 与 reset 行为；`--config <path>` 显式指定清单，缺省时从 cwd 向上查找最近的 `sidecar.toml`。
- **Host and stamp**：每个 target 均由 `sidecar runtime host` 父进程拉起，仅在 host 进程承载 `--sidecar-stamp=v=1;a=<sidecar.name>;n=<project.namespace>;m=<sidecar.mode>;s=tool%3Asidecar`；target 自身命令行与清单声明完全一致。
- **Grants**：租约资源与能力入口通过 `SIDECAR_<TERM>` 环境变量及 manifest 中的 `{term}` 模板注入 target，由 `@perishlab/sidecar` 将公告转为 `control` 与 `inspect` facet。
- **Broker runtime**：每个 project/namespace 维护一个 loopback TCP broker，通过 `--sidecar-broker` argv 身份加 live listener 探测及握手发现，其端点经 `SIDECAR_BROKER` grant 交付。
- **Inspect bridge**：基于各平台单一 bridge facet（Unix socket / Windows named pipe）的 single-shot SidecarRuntime 事件帧；manifest 仅声明 `inspect = {}` 能力而从不声明传输地址。
- **持久运行态与作用域隔离**：统一托管 `<data_home>` 目录布局、`-p`/`--project` 命名空间重键化、`sidecar reset` 逃生通道、构建期身份区（`plumb::identity!("SIDECAR")`）以及 `sidecar` CLI 与 `@perishlab/sidecar` 交付边界。

## Invariants

### 架构与隔离边界

- `crates/core` 必须保持产品中立且无 CLI 输出与进程副作用，仅暴露 `Manifest`、diagnostics、plan、socket 解析、stamp 协议、进程发现与 inspect 客户端；严禁渗入 `stim`、`tauri`、chat、agent 或 message-ledger 语义。
- `crates/cli` 是唯一的已安装二进制边界（`sidecar`）；manifest 仅描述本地进程控制面行为，不得引入产品语义。
- 仅提供 **Form isolation**（按 workload 形态隔离 wrapper、配置、状态、readiness、日志、stop 与 reset），不提供 **Space isolation**（target 共享宿主机文件系统、`PATH`、localhost、shell 环境与凭证）。

### Host 五律、Stamp 与进程发现

- `sidecar runtime host --sidecar-stamp=<packed> -- <command> [args...]` 是拉起 target 的唯一途径，无 manifest 开关、无 opt-out、无直起路径；`status` 报告 target 自身 PID 并旁注 host PID，绝不将 host PID 冒充 target PID。
- Host 严守五律：**no policy**（无重启/退避/重排/健康判断）、**no state**（`targets.json` 归 CLI 持有）、**no persistent channel**（不监听、不可寻址，仅向继承的 stdout 写入一次启动握手以报告 target PID 或 spawn 错误）、**no extra lifetime**（随 target 退出而退出）、**no transformation**（继承 log 句柄并原封透传 argv、env 与 cwd）。
- 严禁使用 `Command::output` 捕获 `sidecar start`：Windows spawn 会继承全部可继承句柄导致 broker 持续占用管道而阻塞 EOF；必须重定向到文件并等待 `status`。
- Stamp 协议（`crates/core/src/runtime/process.rs`）短键固定为 `v`、`a`、`n`、`m`、`s` 且值做 percent-encoding（如 `tool:sidecar` 编码为 `tool%3Asidecar`）。发现仅读取 host 上的该 flag（Linux 读 `/proc`，其他 Unix 读 `ps -axo pid=,command=`，Windows 查 PowerShell `Win32_Process`）；发送信号直接走 `libc::kill` 而非外部 `kill` 二进制，Linux 生命周期不依赖 `procps`。
- 坚持“stamp 标记，grant 配置”：target 需读取的事实写入 grant 表 `SIDECAR_<TERM>`，仅进程表需识别的事实写入 host stamp；禁止为二者增设同级 sidecar argv flag。

### Inspect、Data Home 与 Project Scoping

- `inspect` 能力公开而传输机制私有：`crates/core/src/runtime/bridge.rs` 从 `<data_home>/projects/<namespace>/` 派生 seat 并按平台提供单一 bridge facet，`crates/core/src/inspect.rs` 定义 JSON envelope，`crates/cli/src/commands.rs` 负责编排；禁止重新引入传输 URL、scheme 或路径配置。
- `<data_home>` 覆盖优先级为 `--data-home <path>` > `SIDECAR_DATA_HOME` > 平台默认（Unix 为 `$XDG_DATA_HOME/sidecar` → `$HOME/.local/share/sidecar`，Windows 为 `%LOCALAPPDATA%\sidecar`）。其下 `<data_home>/state/` 存放全局跨命名空间状态，不可被 `[project].data_dir` 移动；`<data_home>/projects/<namespace>/` 存放单项目隔离态（`[project].data_dir` 仅替换该子目录）。
- `-p <name>` / `--project <name>` > `SIDECAR_PROJECT` > `[project].namespace` 同步重键化 stamp 的 `n` 字段、broker 的 `n` 字段、`discover_by_namespace` / `discover_by_app_namespace` 查询以及 `<data_home>/projects/<namespace>/` 路径。

### 兼容性、Reset 逃生与发布保管

- 契约变更只做硬切换：CLI、manifest、inspect 协议、stamp 协议与安装器表面绝不提供兼容垫片、别名、废弃警告、best-effort 解析、schema-version 或状态迁移器，旧配置一律硬失败。版本号永久保持 `0.Y.Z`（不升 `1.0.0`），`Y` 递增即默认破坏性变更。
- `sidecar reset --config <path>` 是唯一的破坏性升级逃生通道，默认 signal-first：依次向当前 namespace 下全部带 stamp 进程、manifest 记录的 target PID 及该 namespace 的 broker 进程发送终止信号并观察退出，仍有进程存活则在删除运行数据前直接失败；仅显式传入 `--force` 才在优雅等待后强杀。确认进程全部退出后移除 `<data_home>/projects/<namespace>/`（尊重 `data_dir`），传入 `--all` 时一并移除 `<data_home>/state/`。不提供 `--keep-data` 或交互确认，安装根目录与 bin 链接归根管理器管理。
- CLI 永不自检或自更新；根 `manage.{sh,ps1}` 仅接受 `install`、`update`、`uninstall`（无 `upgrade` 别名），默认资产根为 `https://releases.sidecar.perish.uk`（可用 `SIDECAR_RELEASES_PUBLIC_URL` / `--public-url` 覆盖）。
- `crates/cli/src/main.rs` 通过 `plumb::identity!("SIDECAR")` 预留身份区，wharf 编译未绑定二进制后再写入 version、channel、commit 与 target；`cli::version()` 读取绑定版本，开发构建回退至 `SIDECAR_BUILD_VERSION` 或 `v<CARGO_PKG_VERSION>`。
- 发布遵循 `plumb release` 生命周期且仓库不持有发布凭证：canonical stable 独占根管理器、moving pointer 与默认安装路径，非稳定通道须使用精确版本与互不相交路径；exact seal 仅可新建；stable 须晋升同一 commit 上压印的 RC，并在下一个 marker 压印前向 Depot 交付 `{en,zh}/{INDEX.md,MIGRATION.md}`（即使无需迁移也须在 `MIGRATION.md` 明示）；已有正式发布后，消费方验证须使用已安装 release 资产而非 `cargo install --path`。

### Spawn Residue 与仓库工作流

- `crates/cli/tests/world.rs` 对比直接拉起与经 sidecar 拉起 `world` probe 的内部观测结果，断言差集**严格等于**声明的 residue（`pid`、`ppid` 与 process group；Windows 无 parent 与 group 故声明中省略之），任何超出均视为待还债务。
- `plumb doctor .` 与 `ectropy .`（零容忍，无警告或债务模式）必须在合入前通过；Git 钩子由 `plumb configuration install` 投射；本地隔离环境仅由 `plumb.toml` `[runseal.env.vars]` 映射到 `.local/`（需要时用 `runseal : <command>` 执行）。
- 主题分支命名为 `<area>/<kebab-case-slug>`；提交主题为 `<area>: <imperative summary>`（单行不超过 72 字符，正文先说明原因再列改动，协作时附 `Co-Authored-By:`）；PR 须在 Change 段落说明 manifest、CLI flag、协议字段、输出格式或退出码变化；`main` 仅通过 `plumb land` 合并带 guard 证明的 PR（`0` 审批要求，禁止自建 landing 封装）。

## Non-goals

- 不是集群调度器、service mesh、跨节点编排器或本地 Kubernetes 层：不引入容器镜像、pod、volume、network namespace、sandbox 或集群假设。
- TCP broker 仅作为本地服务发现与运行态注册表，不承担跨节点路由或业务流量代理；`status` 仅报告 sidecar 已知身份、PID、readiness 与 broker 事实，不代为判定产品业务健康。
- 不为历史 manifest 或协议版本提供长期向后兼容、双轨运行或自动迁移逻辑。
- 不在仓库内自建安装器更新器、Deno/文件系统封装或绕过 Plumb/wharf 的发布与合入脚本。

## Authorities

- **设计规范**：[DESIGN.md](DESIGN.md)（权威定义 Manifest 边界、Grants 词表语义、Broker 发现与握手拓扑、Inspect line-delimited JSON 线格式及 Recovery 逃生契约）。
- **组织治理与发布记录**：[PerishLab delivery governance](https://github.com/PerishLab/.github/blob/main/GOVERNANCE.md) 与 Depot 中按稳定版归档的 `{en,zh}/{INDEX.md,MIGRATION.md}`。
- **产品与构建配置**：`plumb.toml`（工作区布局、`sidecar` 二进制、目标平台、`@perishlab/sidecar` 发布、`[ectropy.grant]` 与 `[runseal.env.vars]`）、`Cargo.toml`、`Cargo.lock`、`package.json`、`pnpm-lock.yaml`。
- **核心库源码（`crates/core/src/`）**：`config.rs`、`diagnostics.rs`、`plan.rs`、`paths.rs`、`stamp.rs`、`state.rs`、`inspect.rs` 与 `runtime/{bridge.rs,broker.rs,process.rs,tcp.rs}`。
- **CLI 与测试探针（`crates/cli/`）**：`src/main.rs`、`src/cli.rs`、`src/options.rs`、`src/commands.rs`、`src/commands/*.rs`、`src/world.rs` 与 `tests/world.rs`。
- **JS 绑定与示例**：`packages/sidecar/`（`@perishlab/sidecar`）与 `examples/minimal.toml`。

## Verification

- **结构、AST 与提交门禁**：
  - `plumb doctor .`（确认仓库布局、策略与文档契约无阻塞发现）
  - `ectropy .`（零 finding 通过）
  - `plumb guard .`（对精确暂存树执行全量预提交校验并生成证明；钩子或工具链过期时先运行 `runseal profile` 与 `plumb configuration install`）
- **Spawn residue 跨平台验证**：
  - `cargo test --locked -p sidecar --test world`（Linux 由 guard 证明；改动触及 spawn、discovery 或 bridge facet 时须在 macOS 与 Windows 主机实测）
- **依赖与 CLI 冒烟验证**：
  - `pnpm install --frozen-lockfile`
  - `cargo run --locked -p sidecar -- doctor --config examples/minimal.toml`
  - `cargo run --locked -p sidecar -- plan --config examples/minimal.toml --format json`
- 需要仓库本地隔离变量时，以 `runseal : <command>` 包装执行。

## Exit

- **Split**：当某单端绑定（如 `@perishlab/sidecar` 之外的独立语言 SDK）或通用跨进程 IPC 传输层演进出独立发布周期与多仓库复用需求时，将其拆出本仓并仅通过协议契约对齐。
- **Fuse**：若未来 PerishLab 的本机控制面能力完全收拢至单一宿主运行时或 Plumb 原生原语，且不再需要独立的 `sidecar.toml` 与 `sidecar runtime host` 形态隔离进程，则将核心原语并入该宿主并归档本仓。
- **Handoff**：每次稳定版发布以向 Depot 交付 `{en,zh}/{INDEX.md,MIGRATION.md}`、由 wharf 完成二进制绑定与 `@perishlab/sidecar` 发布为交接点；各消费方通过 `manage.{sh,ps1}` 安装已发布资产接入，不耦合源码构建。
- **Retire**：当所有消费方均已迁移至替代控制面且不再依赖 `sidecar.toml` 与 `--sidecar-stamp` 协议时，交付最后一版 Depot 迁移说明后按组织治理流程退役本仓。
