//! 远程服务器上的**容器（Docker）运行情况**（阶段 109）。
//!
//! ## 干什么用
//!
//! 用户 2026-11-15：「我们要在软件里面显示**远程服务器上的容器运行情况**」
//! ⇒ 在连接页里开一个「容器」子标签，看这台服务器上跑了哪些容器、镜像是什么、
//! 端口映射到哪、占了多少 CPU/内存。
//!
//! ## 怎么拿数据（**不新增 SSH 连接**）
//!
//! ⚠️ **硬约束：一台服务器只有一条 SSH 连接**（连接中枢 `hub.rs`）⇒ 容器
//! 视图**不能自己开连接**。做法：在**共享连接**上开一条 **exec 通道**
//! （`backend/shell.rs` 的 `ShellChannel::open_exec`，终端/分屏已在用）⇒
//! 每条 docker 命令一条通道（通道很轻，**不是新连接**）。
//!
//! ## 为什么不解析 JSON
//!
//! ⚠️ 仓库里**没有 serde_json**，也不打算为一个页面引入新依赖 ⇒
//! **用 `docker --format` 的 Go 模板**直接把要的字段吐成一行一行，
//! **按分隔符切列**即可。
//!
//! ⚠️ **分隔符用 `|`**：容器名/镜像/状态/端口/compose 项目名里**都不会出现
//! `|`**（docker 的名字只允许 `[a-zA-Z0-9_.-]`，镜像是 `[a-z0-9._/-]`）。
//! 用制表符不安全（状态里可能有空格，用 `\x1f` 又怕经过 shell 时被吃掉）。

use std::collections::HashMap;

use russh::client::Handle;

use crate::backend::conn::HostKeyHandler;
use crate::backend::shell::{ShellChannel, ShellEvent};
use crate::backend::{BackendError, BackendResult};
use crate::i18n::tr;
use crate::trf;

/// 字段分隔符（见模块注释：为什么不用制表符）。
pub const SEP: char = '|';

/// 容器列表的字段模板（**完整版**）。
///
/// ⚠️ `{{.Label "com.docker.compose.project"}}` 要 **Docker 17.06+**；
/// 老版本会报「template parsing error」⇒ 有个**降级模板**（见
/// [`list_cmd_simple`]）。
///
/// ⚠️ **`{{.RunningFor}}` 放在最后**（阶段 158）⇒ 老字段的下标**不变**
///   （解析是按位置取的 ⇒ 中间插字段会把所有列都错位）。
const PS_FIELDS: &str = "{{.ID}}|{{.Names}}|{{.Image}}|{{.Status}}|{{.Ports}}|{{.Label \"com.docker.compose.project\"}}|{{.Label \"com.docker.compose.project.config_files\"}}|{{.Label \"com.docker.compose.project.working_dir\"}}|{{.RunningFor}}";

/// 容器列表的字段模板（**降级版**：不依赖 `.Label`，老 Docker 也能用）。
const PS_FIELDS_SIMPLE: &str = "{{.ID}}|{{.Names}}|{{.Image}}|{{.Status}}|{{.Ports}}|{{.RunningFor}}";

/// 一段时长（**docker 的人话** ⇒ 结构化）。
///
/// ⚠️ docker 输出的时长是**英文**（`2 hours` / `Less than a second` /
///   `3 minutes ago`）⇒ 这里解析成结构体，**界面层再翻成中文**。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockerDuration {
    /// 「不到 1 秒」（docker 原话 `Less than a second`）。
    LessThanSecond,
    /// 「N 个某单位」。
    Num(u64, DurUnit),
}

/// 时长的单位。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DurUnit {
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
}

/// 解析 docker 的人话时长（`Up 2 hours` / `Exited (0) 9 days ago` /
///
/// `Less than a second` / `3 minutes ago`）。
///
/// ⚠️ **找的是「数字 ＋ 单位」那一段**，不是去认整句话 ⇒
///   `Exited (0) 9 days ago` 里 `(0)` 不是时长（括号里不是纯数字）⇒ 跳过。
///
/// ⚠️ **docker 的输出是英文**（CLI 不做本地化）⇒ 单位名只认英文。
pub fn parse_docker_duration(s: &str) -> Option<DockerDuration> {
    if s.contains("Less than a second") {
        return Some(DockerDuration::LessThanSecond);
    }
    // ⚠️ **「About a minute / About an hour / About a day …」**
    //   （docker 的 `humanizeDuration`：不到两个单位时用「大约」）⇒
    //   当成「1 个单位」处理（跟 docker 自己的精度一致）。
    if let Some(u) = about_a_unit(s) {
        return Some(DockerDuration::Num(1, u));
    }
    let tokens: Vec<&str> = s.split_whitespace().collect();
    let mut i = 0;
    while i + 1 < tokens.len() {
        let n = tokens[i];
        let unit = tokens[i + 1];
        // ⚠️ **必须是纯数字**（`(0)`、`2)` 这种不算）。
        if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
            if let Some(u) = dur_unit_of(unit) {
                return Some(DockerDuration::Num(n.parse::<u64>().ok()?, u));
            }
        }
        i += 1;
    }
    None
}

/// 「About a minute / About an hour / About a day …」⇒ 单位。
///
/// ⚠️ **不能只认「整句开头就是 About」**（2026-11-24 实测踩过）：
///   docker 的 `Status` **前面还有 `Up `** ⇒ `Up About an hour (healthy)`
///   ——这正是**跑了一小时上下**的容器最常见的样子 ⇒ 按前缀匹配会漏掉
///   ⇒ 状态列只显示「运行中」而没有时长。
/// ⇒ 改成**按词扫**：`About` + (`a`/`an`) + 单位词，**在句中哪都行**。
fn about_a_unit(s: &str) -> Option<DurUnit> {
    let tokens: Vec<&str> = s.split_whitespace().collect();
    for i in 0..tokens.len() {
        if tokens[i] != "About" {
            continue;
        }
        let Some(art) = tokens.get(i + 1) else { continue };
        if *art != "a" && *art != "an" {
            continue;
        }
        let Some(word) = tokens.get(i + 2) else { continue };
        // ⚠️ **去掉可能粘着的标点**（`hour,` / `hour)`）。
        let word = word.trim_matches(|c: char| !c.is_ascii_alphabetic());
        if let Some(u) = dur_unit_of(word) {
            return Some(u);
        }
    }
    None
}

/// docker 的单位词 ⇒ 单位（单复数都认）。
fn dur_unit_of(word: &str) -> Option<DurUnit> {
    match word {
        "second" | "seconds" => Some(DurUnit::Second),
        "minute" | "minutes" => Some(DurUnit::Minute),
        "hour" | "hours" => Some(DurUnit::Hour),
        "day" | "days" => Some(DurUnit::Day),
        "week" | "weeks" => Some(DurUnit::Week),
        "month" | "months" => Some(DurUnit::Month),
        "year" | "years" => Some(DurUnit::Year),
        _ => None,
    }
}

/// 按状态挑出**值得显示的那段时长**（阶段 158）。
///
/// ⚠️ **三种情况**（用户 2026-11-24：「状态列要显示已经运行了多久，如果只是
///   已经创建，就显示已经创建了多久，如果是正在运行，就显示已经运行了多久」）：
/// - **在跑** ⇒ **跑了多久**（`Up 2 hours` ⇒ 2 小时）；
/// - **只创建、没启动过** ⇒ **创建了多久**（docker 的 `.RunningFor`
///   ——⚠️ 它给的其实是「**创建至今**」，不是运行时长，实测确认）；
/// - **已停止** ⇒ **停了多久**（`Exited (0) 9 days ago` ⇒ 9 天）。
///
/// ⚠️ **暂停 / 重启中不给时长**（`Up 2 hours (Paused)` 里的两小时是「暂停
///   了多久」不是「跑了多久」）⇒ 只显示状态标签。
pub fn duration_of(state: &str, status: &str, created_for: &str) -> Option<DockerDuration> {
    match state {
        "running" | "exited" => parse_docker_duration(status),
        "created" => parse_docker_duration(created_for),
        _ => None,
    }
}

/// 一个容器。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContainerInfo {
    /// 容器 ID（前 12 位就够，列表里显示）。
    pub id: String,
    /// 容器名。
    pub name: String,
    /// 镜像。
    pub image: String,
    /// 状态原文（如 `Up 2 hours (healthy)` / `Exited (0) 3 hours ago`）。
    pub status: String,
    /// 状态**归类**（`running` / `exited` / …）——见 [`state_of`]。
    pub state: String,
    /// 端口映射（如 `0.0.0.0:5432->5432/tcp`）。
    pub ports: String,
    /// compose 项目名（不在 compose 里就是空）。
    pub compose: String,
    /// compose 的**配置文件路径**（标签 `com.docker.compose.project.config_files`）。
    ///
    /// ⚠️ 多个文件时是**逗号分隔**（`-f a.yml -f b.yml` 的项目）。
    pub compose_files: String,
    /// compose 的**工作目录**（标签 `com.docker.compose.project.working_dir`）。
    pub compose_dir: String,
    /// CPU 占用（`2.3%`；没采到就是空）。
    pub cpu: String,
    /// 内存占用（`51MiB / 63GiB`；没采到就是空）。
    pub mem: String,
    /// **值得显示的那段时长**（阶段 158）。
    ///
    /// ⚠️ **按状态挑**（见 [`duration_of`]）：
    /// - 在跑 ⇒ **跑了多久**（`Up 2 hours` ⇒ 2 小时）；
    /// - 只创建没启动 ⇒ **创建了多久**（`.RunningFor` ⇒ 3 分钟）；
    /// - 已停止 ⇒ **停了多久**（`Exited (0) 9 days ago` ⇒ 9 天）。
    ///
    /// ⚠️ **算的都是远端守护进程的时间**（`Up 2 hours` / `.RunningFor`
    ///   都是 docker 那边算的）⇒ **不受两台机器的时钟偏差影响** ✓。
    pub duration: Option<DockerDuration>,
}

impl ContainerInfo {
    /// 状态的中文说法（界面上的徽章文字）。
    pub fn state_label(&self) -> &'static str {
        state_label(&self.state)
    }

    /// 是不是 compose 项目组里的容器（组标题要显示它的项目名）。
    pub fn compose_group(&self) -> Option<&str> {
        if self.compose.is_empty() {
            None
        } else {
            Some(&self.compose)
        }
    }
}

/// 一次取回来的全部容器 + 探测到的 docker 版本。
#[derive(Clone, Debug, Default)]
pub struct DockerInfo {
    /// 容器列表（按 `docker ps` 的顺序：新建的在前）。
    pub containers: Vec<ContainerInfo>,
    /// 远程 docker 的服务端版本（探测到的）。
    pub version: String,
}

/* ---------------- 容器详情（阶段 110） ---------------- */

/// 一个**挂载**（bind / volume）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MountInfo {
    /// 类型（`bind` / `volume` / `tmpfs`）。
    pub kind: String,
    /// 来源（宿主机的路径或卷名）。
    pub source: String,
    /// 容器里的目标路径。
    pub dest: String,
    /// 是否可写（`true` / `false`）。
    pub rw: String,
}

/// 一个**发布端口**。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PortInfo {
    /// 容器端口（`5432/tcp`）。
    pub container: String,
    /// 主机端口（没发布就是空）。
    pub host_port: String,
    /// 主机地址（`0.0.0.0` / `127.0.0.1`；没发布就是空）。
    pub host_ip: String,
}

/// 一个**网络**。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkInfo {
    /// 网络名。
    pub name: String,
    /// 容器在这个网络里的 IP。
    pub ip: String,
    /// 网关。
    pub gateway: String,
}

/// 一个容器的**详情**（阶段 110）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContainerDetail {
    /// 容器名（`docker inspect` 给的是 `/名字` ⇒ 去掉开头的斜杠）。
    pub name: String,
    /// 镜像。
    pub image: String,
    /// 创建时间（ISO8601）。
    pub created: String,
    /// 状态（`running` / `exited` / …）。
    pub status: String,
    /// 健康检查（`healthy` / `unhealthy` / `none`）。
    pub health: String,
    /// 上次启动时间。
    pub started_at: String,
    /// 上次退出时间。
    pub finished_at: String,
    /// 上次退出的退出码。
    pub exit_code: String,
    /// 重启过几次。
    pub restart_count: String,
    /// 重启策略（`always` / `on-failure` / `no`）。
    pub restart_policy: String,
    /// 重启策略的最大重试次数（`on-failure` 才有意义）。
    pub restart_max_retry: String,
    /// 运行用户（空 = root）。
    pub user: String,
    /// 工作目录。
    pub workdir: String,
    /// 启动命令（`[sh -c …]` 这种原样）。
    pub command: String,
    /// 网络模式（`bridge` / `host` / `none` / 自定义网络名）。
    pub network_mode: String,
    /// 环境变量（`KEY=VALUE` 原样）。
    pub env: Vec<String>,
    /// 挂载。
    pub mounts: Vec<MountInfo>,
    /// 发布端口。
    pub ports: Vec<PortInfo>,
    /// 网络。
    pub networks: Vec<NetworkInfo>,
}

impl ContainerDetail {
    /// 状态的中文说法（界面徽章）。
    pub fn state_label(&self) -> &'static str {
        state_label(&self.status)
    }

    /// 是不是在跑（决定「启动 / 停止」哪个按钮可用）。
    pub fn is_running(&self) -> bool {
        self.status == "running"
    }
}

/* ---------------- 命令拼装（纯函数，好测） ---------------- */

/// 探测远程有没有 docker（`command -v`）。
pub fn which_cmd() -> String {
    "command -v docker 2>/dev/null || true".to_string()
}

/// 问 docker 服务端的版本（顺带确认**守护进程在不在**）。
pub fn version_cmd() -> String {
    "docker version --format '{{.Server.Version}}' 2>&1".to_string()
}

/// 容器列表命令（**完整版**）。
pub fn list_cmd() -> String {
    format!("docker ps -a --format '{PS_FIELDS}' 2>&1")
}

/// 容器列表命令（**降级版**：老 Docker 不认 `.Label` 时用）。
pub fn list_cmd_simple() -> String {
    format!("docker ps -a --format '{PS_FIELDS_SIMPLE}' 2>&1")
}

/// 资源占用命令（CPU/内存）。
///
/// ⚠️ `docker stats` **默认只报运行中的容器** ⇒ 已停止的容器没有这一行
/// （界面显示 `—`，跟 dbx 一致）。
pub fn stats_cmd() -> String {
    "docker stats --no-stream --format '{{.Name}}|{{.CPUPerc}}|{{.MemUsage}}' 2>/dev/null"
        .to_string()
}

/* ---------------- 阶段 110：容器详情 + 启停 ---------------- */

/// 详情模板（**一条命令出全部字段**）。
///
/// ⚠️ **不用 JSON**：`docker inspect` 默认吐 JSON，而仓库里**没有 serde_json**
///    （也不打算为一个页面加依赖）⇒ 改用 docker 的 **Go 模板**直接吐
///    **带标签的行**：
///
/// ```text
/// F|字段|值      ← 标量字段（镜像、状态、重启策略……）
/// E|KEY=VALUE    ← 一个环境变量一行
/// M|类型|源|目标|读写   ← 一个挂载一行
/// P|容器端口|主机端口|主机地址   ← 一个发布端口一行
/// N|网络名|IP|网关   ← 一个网络一行
/// ```
///
/// ⇒ 按**行首标签**解析 ⇒ 值里有没有 `|` 都不影响（只有 M/P/N 内部按 `|` 切）。
const INSPECT_TEMPLATE: &str = r#"F|Name|{{.Name}}
F|Image|{{.Config.Image}}
F|Created|{{.Created}}
F|Status|{{.State.Status}}
F|Health|{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}
F|StartedAt|{{.State.StartedAt}}
F|FinishedAt|{{.State.FinishedAt}}
F|ExitCode|{{.State.ExitCode}}
F|RestartCount|{{.RestartCount}}
F|RestartPolicy|{{.HostConfig.RestartPolicy.Name}}
F|MaxRetry|{{.HostConfig.RestartPolicy.MaximumRetryCount}}
F|User|{{.Config.User}}
F|WorkDir|{{.Config.WorkingDir}}
F|Command|{{.Config.Cmd}}
F|NetworkMode|{{.HostConfig.NetworkMode}}
{{range .Config.Env}}E|{{.}}
{{end}}{{range .Mounts}}M|{{.Type}}|{{.Source}}|{{.Destination}}|{{.RW}}
{{end}}{{range $p, $bindings := .NetworkSettings.Ports}}{{range $bindings}}P|{{$p}}|{{.HostPort}}|{{.HostIP}}
{{end}}{{end}}{{range $n, $v := .NetworkSettings.Networks}}N|{{$n}}|{{$v.IPAddress}}|{{$v.Gateway}}
{{end}}"#;

/// 容器名**合不合法**（docker 只允许 `[a-zA-Z0-9][a-zA-Z0-9_.-]*`）。
///
/// ⚠️ **为什么必须验**：下面的命令是**拼出来的**（`docker stop <名字>`）⇒
///    名字里带 `;` `$(` 就能注入命令 ⇒ 拼之前先验一遍。
pub fn valid_name(name: &str) -> bool {
    let mut cs = name.chars();
    match cs.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    name.len() <= 128
        && cs.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

/// 容器详情命令（`docker inspect` + 上面那个模板）。
pub fn inspect_cmd(name: &str) -> String {
    format!("docker inspect --format '{INSPECT_TEMPLATE}' {name} 2>&1")
}

/// 对容器做的**写操作**（阶段 110）。
///
/// ⚠️ **这是写操作** ⇒ 界面必须先**二次确认**（见 `panel::dockerui`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// 启动。
    Start,
    /// 停止。
    Stop,
    /// 重启。
    Restart,
}

impl Action {
    /// 这个动作的命令。
    ///
    /// ⚠️ 名字**必须先过 [`valid_name`]**（见 [`run_action`]）。
    pub fn cmd(&self, name: &str) -> String {
        match self {
            Action::Start => format!("docker start {name} 2>&1"),
            Action::Stop => format!("docker stop {name} 2>&1"),
            Action::Restart => format!("docker restart {name} 2>&1"),
        }
    }

    /// 按钮上的字（动词）。
    pub fn label(&self) -> &'static str {
        match self {
            Action::Start => tr("启动"),
            Action::Stop => tr("停止"),
            Action::Restart => tr("重启"),
        }
    }

    /// 做完之后说的字（过去式）。
    pub fn past_label(&self) -> &'static str {
        match self {
            Action::Start => tr("已启动"),
            Action::Stop => tr("已停止"),
            Action::Restart => tr("已重启"),
        }
    }
}

/* ---------------- compose 项目（阶段 111） ---------------- */

/// 对 **compose 项目**做的写操作。
///
/// ⚠️ **这是写操作** ⇒ 界面必须先**二次确认**（见 `panel::dockerui`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposeAction {
    /// 启动（`docker compose start`）：把**已停止**的容器起起来。
    Start,
    /// 停止（`docker compose stop`）：停掉容器，**容器还留着**。
    Stop,
    /// 重启（`docker compose restart`）：**原地**重启容器（不重建）。
    ///
    /// ⚠️ **阶段 160**：操作列瘦身后只剩「启动 / 停止 / 重启」⇒
    ///   项目行也得有「重启」⇒ 这里补上（`docker compose restart`）。
    Restart,
    /// 销毁（`docker compose down`）：停掉并**删除**容器与网络。
    ///
    /// ⚠️ **阶段 163：界面上没有直接的「销毁」按钮**（用户 2026-11-24：
    ///   「down 了之后容器界面就看不到了 ⇒ 那 up 也没意义」）⇒
    ///   只在**右键菜单**里留着（唯一能拆掉整个项目的入口）。
    Down,
    /// 重建（`docker compose up -d --force-recreate`）：按 compose 文件
    /// **强制重新创建**容器并启动。
    ///
    /// ⚠️ **为什么是 `--force-recreate`**（阶段 163）：
    /// - `docker compose up` **只补缺的**：配置没变的容器**不重建** ⇒
    ///   「按新文件重建一遍」这个预期达不到；
    /// - `--force-recreate` **一律重建** ⇒ 改完 compose 文件点一下就生效。
    ///
    /// ⚠️ **`-d` 必须带**：`up` 默认占着前台（不返回）。
    Recreate,
}

impl ComposeAction {
    /// `docker compose` 的子命令。
    pub fn subcmd(&self) -> &'static str {
        match self {
            ComposeAction::Start => "start",
            ComposeAction::Stop => "stop",
            ComposeAction::Restart => "restart",
            ComposeAction::Down => "down",
            ComposeAction::Recreate => "up",
        }
    }

    /// 按钮上的字（动词）。
    pub fn label(&self) -> &'static str {
        match self {
            ComposeAction::Start => tr("启动"),
            ComposeAction::Stop => tr("停止"),
            ComposeAction::Restart => tr("重启"),
            ComposeAction::Down => tr("销毁"),
            ComposeAction::Recreate => tr("重建"),
        }
    }

    /// 做完之后说的字（过去式）。
    pub fn past_label(&self) -> &'static str {
        match self {
            ComposeAction::Start => tr("已启动"),
            ComposeAction::Stop => tr("已停止"),
            ComposeAction::Restart => tr("已重启"),
            ComposeAction::Down => tr("已销毁"),
            ComposeAction::Recreate => tr("已重建"),
        }
    }

    /// 二次确认框里**要补的那句话**（没有就返回 `None`）。
    ///
    /// ⚠️ **为什么每种动作要单独说一句**（阶段 163）：
    /// - 「销毁」⇒ 容器和网络**会被删掉**，而且**这个项目会从列表里消失**
    ///   （项目行是**从容器推导出来的** ⇒ 容器没了，那一行就没了）⇒
    ///   正是用户 2026-11-24 说的「down 了之后容器界面就看不到了」；
    /// - 「重建」⇒ 容器**会被重新创建**（**卷里的数据保留**）⇒ 说清楚
    ///   免得用户以为只是「重启一下」。
    ///
    /// ⚠️ **以前这里有个 `is_dangerous()`**（只有 `Down` 为真）⇒ 阶段 163
    ///   确认框改成「**每种动作补一句后果**」⇒ 那个「是不是危险」的开关
    ///   就没人用了 ⇒ 删掉（别留没人调用的公开接口）。
    pub fn confirm_hint(&self) -> Option<&'static str> {
        match self {
            ComposeAction::Down => Some(tr("容器和网络会被删除，这个项目也会从列表里消失")),
            ComposeAction::Recreate => Some(tr("容器会被重新创建（卷里的数据保留）")),
            _ => None,
        }
    }
}

/// compose 项目的**写操作**命令。
///
/// ## 为什么这么拼
///
/// - **先 `cd` 到工作目录**：compose 会按目录找 `.env`、解析相对路径的卷
///   ⇒ 不 cd 的话行为跟用户自己在那个目录里跑不一样。
/// - **带 `-p <项目名>`**：项目名取自容器标签（`com.docker.compose.project`）
///   ⇒ **不靠目录推导**（用户可能把文件挪过位置）。
/// - **带 `-f <配置文件>`**：`up`/`down` **必须**有 compose 文件（否则 compose
///   报「no configuration file provided」）；文件路径同样取自标签。
///
/// ⚠️ 三个参数都来自**远端容器的标签**（= 远端可控的内容）⇒ 全部
///    `sh_quote` ⇒ 既防命令注入，也防路径里的空格把参数拆开。
pub fn compose_cmd(project: &str, files: &str, dir: &str, action: ComposeAction) -> String {
    let mut cmd = String::new();
    if !dir.is_empty() {
        cmd.push_str(&format!(
            "cd {} && ",
            crate::backend::checksum::sh_quote(dir)
        ));
    }
    cmd.push_str("docker compose");
    if !project.is_empty() {
        cmd.push_str(&format!(" -p {}", crate::backend::checksum::sh_quote(project)));
    }
    for f in files.split(',').map(str::trim).filter(|f| !f.is_empty()) {
        cmd.push_str(&format!(" -f {}", crate::backend::checksum::sh_quote(f)));
    }
    cmd.push(' ');
    cmd.push_str(action.subcmd());
    // ⚠️ `up` 默认**占着前台**（不返回）⇒ 必须加 `-d`（后台）。
    // ⚠️ **阶段 163：重建一律 `--force-recreate`**（用户 2026-11-24：
    //   「就来一个 recreate 吧，就是 docker compose up -d --force-recreate」）
    //   ⇒ 只写 `up` 的话，**配置没变的容器不会重建** ⇒「按新文件重建一遍」
    //   这个预期达不到。
    if matches!(action, ComposeAction::Recreate) {
        cmd.push_str(" -d --force-recreate");
    }
    cmd.push_str(" 2>&1");
    cmd
}

/* ---------------- 阶段 112：容器日志（流式） ---------------- */

/// 日志的**默认回看行数**（`docker logs --tail N`）。
pub const LOG_TAIL: usize = 200;

/// 日志流命令（`docker logs -f`）—— **带看门狗**（纯函数，好测）。
///
/// ## 为什么要有看门狗（**实测踩出来的坑**）
///
/// `docker logs -f` 是**长跑**的 ⇒ 通道断了以后它**不会自己退出**：
/// 实测（ssh 客户端断开后）远端还留着 `docker logs -f` 进程 ⇒
/// 用户每开关一次日志，就漏一个进程在服务器上跑着（容器安静的时候
/// 它能挂到天荒地老 —— 它不写数据 ⇒ 就不会收到 SIGPIPE）。
///
/// ⇒ 用「看门狗」把它包起来：
/// - `docker logs` 放**后台**（`p=$!`）；
/// - 看门狗（`w=$!`）读**通道的 stdin** ⇒ 通道一关，stdin 就是 EOF ⇒
///   看门狗 `kill` 掉 `docker logs`；
/// - `docker logs` 自己先退出（容器被删了……）⇒ `wait $p` 返回 ⇒ 顺手把
///   看门狗收掉 ⇒ 通道正常收尾（客户端能看到「流结束了」）。
///
/// ⚠️ **通道的 stdin 只有关通道时才关**（我们从不发 eof）⇒ 平时 `read`
///    一直阻塞 ⇒ 不会误杀。
/// ⚠️ 整个子 shell 的 **stderr 丢到 /dev/null** ⇒ 杀掉后台任务时 shell 会
///    打一句 "Terminated" ⇒ 那句话会混进日志里（实测）⇒ 丢掉。
///    ⚠️ 但 `docker logs` 自己的 stderr 仍要并进 stdout ⇒ 命令里单独写
///    `2>&1`（那是 **docker 进程**的 fd2，不是 shell 的）。
/// ⚠️ **容器名必须 `sh_quote`**（名字来自远端 ⇒ 远端可控 ⇒ 防注入）。
pub fn logs_cmd(name: &str, tail: usize) -> String {
    watchdog_cmd(&format!(
        "docker logs -f --timestamps --tail {tail} {n} 2>&1",
        n = crate::backend::checksum::sh_quote(name),
    ))
}

/// 给「长跑命令」套上**看门狗**（通道一关就把它杀掉）。
///
/// ## ⚠️ 看门狗**必须自己留一份 stdin**（2026-11-25 修的真 bug，用户报的）
///
/// POSIX 规定：「**非交互 shell** 里，异步列表（`cmd &`）的 stdin
/// **在显式重定向之前**视为指向 `/dev/null`」⇒ 于是
/// `( read -r _; kill $p ) &` 里的 `read` **立刻读到 EOF**
/// ⇒ 看门狗**当场**把 `docker logs` 杀掉 ⇒ **一行日志都收不到**
/// ⇒ 界面只能说「这个容器没有日志输出」。
///
/// ⚠️ **只有一部分 shell 会这样 ⇒ 本机测不出来**：
/// - **zsh**（本机 Deepin 的默认 shell）**不**重定向后台任务的 stdin
///   ⇒ 看门狗正常 ⇒ 本地一切正常；
/// - **bash**（绝大多数 Linux 服务器的默认 shell，**实测 aly 的 root 就是
///   bash**）与 **dash**（`/bin/sh` 的常见实现）**会**重定向 ⇒ 日志永远是空的。
/// ⇒ **实测对照**（aly，同一条命令）：现状 **0 行** ／ 修好后 **200 行**。
///
/// ⚠️ **为什么不能只写 `<&0`**：dash 里后台子进程的 fd 0 **先**被换成
///   `/dev/null`，**再**应用重定向 ⇒ `<&0` 复制到的**已经是 /dev/null**
///   ⇒ 还是秒退（实测）⇒ 必须**提前**把通道的 stdin **存进另一个 fd**。
///
/// ⇒ 做法：`exec 3<&0`（在**父 shell** 里就把通道的 stdin 存进 fd 3）
///   ⇒ 看门狗从 **fd 3** 读 ⇒ 不受「后台任务 stdin 被重定向」的规则影响
///   ⇒ 通道一关（EOF）⇒ 看门狗才动手。
///
/// ⇒ 实测 **dash / bash / zsh / aly 的 bash** 四种都正常。
pub fn watchdog_cmd(inner: &str) -> String {
    format!(
        "( exec 3<&0; {inner} & p=$!; ( read -r _ <&3; kill $p 2>/dev/null ) & w=$!; wait $p; kill $w 2>/dev/null; wait $w 2>/dev/null ) 2>/dev/null"
    )
}

/// 日志**导出**用的行数上限（`docker logs --tail N`）。
///
/// ⚠️ **为什么有上限**：日志可能**很大**（几十 MB）⇒ 一口气拉回本地
///   会把内存吃满 ⇒ 限一个**够用**的量（要更多再说）。
pub const LOG_DUMP_TAIL: usize = 10000;

/// 日志**导出**命令（`docker logs`，**不带 `-f`** ⇒ 取完就退）。
///
/// ⚠️ **这里不能套看门狗**：不带 `-f` 的 `docker logs` **自己会退出**
///   ⇒ 用看门狗反而会**在它输出之前**就把它杀掉（就是上面那个坑）。
pub fn logs_dump_cmd(name: &str, tail: usize) -> String {
    // ⚠️ **阶段 203：也带 `--timestamps`** ⇒ 存下来的文件**跟界面上看到的一致**
    //   （界面上那一行是**带时间戳**的 ⇒ 下载的也得带 ⇒ 否则「复制全部」和
    //   「下载…」给用户的不是同一份东西）。
    format!(
        "docker logs --timestamps --tail {tail} {n} 2>&1",
        n = crate::backend::checksum::sh_quote(name),
    )
}

/// 取这个容器的日志（**一次性**，不跟随）⇒ 用来存成本地文件。
pub async fn dump_logs(
    session: &Handle<HostKeyHandler>,
    name: &str,
    tail: usize,
) -> BackendResult<String> {
    if !valid_name(name) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let (code, out) = run_cmd(session, &logs_dump_cmd(name, tail)).await?;
    if code == 0 {
        Ok(out)
    } else {
        Err(BackendError(op_error_msg(tr("读取日志"), &out)))
    }
}

/// 开一条**日志流**通道（`docker logs -f`）。
///
/// ⚠️ **返回通道**（不是输出）⇒ 调用方能**边收边显示**，也能**主动关掉**
///    （`ShellChannel::close` ⇒ 远端的命令退出 ⇒ 看门狗收尾）。
/// ⚠️ **不 pty** ⇒ 输出是原样字节（换行不被翻译成 `\r\n`）。
pub async fn open_logs(
    session: &Handle<HostKeyHandler>,
    name: &str,
    tail: usize,
) -> BackendResult<ShellChannel> {
    if !valid_name(name) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let ch = ShellChannel::open_exec(session, &logs_cmd(name, tail), 80, 24, false).await?;
    Ok(ch)
}

/* ---------------- 阶段 113：容器内终端 ---------------- */

/// 容器里可能有的 shell（**按顺序挨个试**）。
///
/// ⚠️ **为什么要挨个试**：容器镜像千差万别 —— alpine 只有 `/bin/sh`
///    （busybox），debian 有 `/bin/sh` ＋ `/bin/bash`，有些镜像**一个都没有**
///    （distroless）⇒ 挨个试，全不行才报错。
///
/// ⚠️ **顺序**：先 `/bin/sh`（几乎所有镜像都有，且是 POSIX 的）⇒ 命中率最高。
pub const SHELL_CANDIDATES: [&str; 4] = ["/bin/sh", "/bin/bash", "/bin/ash", "/bin/zsh"];

/// 探测命令：这个 shell 在容器里**能不能跑**（**不分配 pty** ⇒ 不需要交互）。
///
/// ⚠️ 用 `exit 0` 而不是 `true`：命令 `true` 得是容器里的**二进制**，
///    而 distroless 那种镜像里未必有 ⇒ 用 shell 内建的 `exit` 最保险。
pub fn shell_probe_cmd(name: &str, shell: &str) -> String {
    format!(
        "docker exec {n} {sh} -c 'exit 0' 2>&1",
        n = crate::backend::checksum::sh_quote(name),
        sh = crate::backend::checksum::sh_quote(shell)
    )
}

/// 容器内终端的命令（`docker exec -it`）。
///
/// ⚠️ **`-t`（在容器里分配 pty）**：容器里的 shell 需要终端才是交互式的
///    （提示符、行规程都靠它）⇒ 我们这条 SSH 通道**也**申请了 pty
///    （`ShellChannel::open_exec(..., pty=true)`）⇒ 两边都是 tty ⇒ docker
///    不会报「the input device is not a TTY」。
pub fn exec_shell_cmd(name: &str, shell: &str) -> String {
    format!(
        "docker exec -it {n} {sh}",
        n = crate::backend::checksum::sh_quote(name),
        sh = crate::backend::checksum::sh_quote(shell)
    )
}

/// 挨个试 ⇒ 容器里到底哪个 shell 能用（都没有 ⇒ 报错说清楚）。
///
/// ⚠️ **失败要给「怎么办」**：容器**没在运行**时也说「没有可用的 shell」是
///    误导 ⇒ 单独认出来。
pub async fn find_shell(session: &Handle<HostKeyHandler>, name: &str) -> BackendResult<String> {
    if !valid_name(name) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let mut last = String::new();
    for sh in SHELL_CANDIDATES {
        let (code, out) = run_cmd(session, &shell_probe_cmd(name, sh)).await?;
        if code == 0 {
            return Ok(sh.to_string());
        }
        last = out;
    }
    // ⚠️ **先分类**（容器没运行 / 没权限 ⇒ 说那件事，别说「没有 shell」）。
    let low = last.to_ascii_lowercase();
    if low.contains("is not running") || low.contains("container is not running") {
        return Err(BackendError(
            tr("这个容器没有在运行（先启动它才能进终端）").to_string(),
        ));
    }
    if low.contains("permission denied") || low.contains("docker.sock") {
        return Err(BackendError(
            tr("当前账号没有访问 Docker 的权限（需要加入 docker 组，或改用有权限的账号登录）")
                .to_string(),
        ));
    }
    Err(BackendError(trf!(
        "这个容器里没有可用的 shell（试过 {list}）",
        list = SHELL_CANDIDATES.join("、")
    )))
}

/// 探**用户点名**的某个 shell 在容器里能不能用（**不挨个试**）。
///
/// ⚠️ **为什么要有这个**（阶段 119）：界面上可以让用户**点名**要哪个
///    shell（比如 `/bin/bash`）⇒ 点名的那个**不能用**时得说清楚
///    （「这个容器里没有 /bin/bash」），**不能悄悄换一个**。
///    （挨个试的 [`find_shell`] 是「自动」模式用的。）
pub async fn verify_shell(
    session: &Handle<HostKeyHandler>,
    name: &str,
    shell: &str,
) -> BackendResult<String> {
    if !valid_name(name) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let (code, out) = run_cmd(session, &shell_probe_cmd(name, shell)).await?;
    if code == 0 {
        return Ok(shell.to_string());
    }
    Err(BackendError(shell_probe_error_msg(shell, &out)))
}

/// 探 shell 失败时**分类**成一句中文提示（**纯函数** ⇒ 能单测）。
///
/// ⚠️ **为什么要分类**：容器**没在运行** / **账号没权限** ⇒ 说「没有这个
///   shell」是**误导** ⇒ 用户会照着错误提示去改 shell 名（越改越不对）。
/// ⚠️ **「没有这个 shell」那条要给出「怎么办」**：把**能换的**列出来。
pub fn shell_probe_error_msg(shell: &str, out: &str) -> String {
    let low = out.to_ascii_lowercase();
    if low.contains("is not running") || low.contains("container is not running") {
        return tr("这个容器没有在运行（先启动它才能进终端）").to_string();
    }
    if low.contains("permission denied") || low.contains("docker.sock") {
        return tr("当前账号没有访问 Docker 的权限（需要加入 docker 组，或改用有权限的账号登录）")
            .to_string();
    }
    trf!(
        "这个容器里没有 {sh}（可以换一个：{list}）",
        sh = shell,
        list = SHELL_CANDIDATES.join("、")
    )
}

/// 开一条**容器内终端**通道（`docker exec -it`）。
///
/// ⚠️ **要 pty**（`pty = true`）：容器里的 shell 得有个终端才是交互式的。
pub async fn open_exec_shell(
    session: &Handle<HostKeyHandler>,
    name: &str,
    shell: &str,
    cols: u16,
    rows: u16,
) -> BackendResult<ShellChannel> {
    if !valid_name(name) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let ch = ShellChannel::open_exec(session, &exec_shell_cmd(name, shell), cols, rows, true).await?;
    Ok(ch)
}

/* ---------------- 阶段 120：镜像的操作（推送 / 导出 / 打标签 / 删除） ---------------- */

/// 镜像的**推送**命令（`docker push`）。
///
/// ⚠️ **镜像名不是容器名**（里面有 `/`、`.`、`:`）⇒ 不能用 `valid_name`
///    那个「只允许字母数字」的检查 ⇒ 一律 `sh_quote`（防注入）。
pub fn image_push_cmd(image: &str) -> String {
    format!(
        "docker push {i}",
        i = crate::backend::checksum::sh_quote(image)
    )
}

/// 镜像的**打标签**命令（`docker tag <源> <目标>`）。
pub fn image_tag_cmd(image: &str, target: &str) -> String {
    format!(
        "docker tag {i} {t}",
        i = crate::backend::checksum::sh_quote(image),
        t = crate::backend::checksum::sh_quote(target)
    )
}

/// 镜像的**删除**命令（`docker rmi`）。
pub fn image_remove_cmd(image: &str) -> String {
    format!(
        "docker rmi {i}",
        i = crate::backend::checksum::sh_quote(image)
    )
}

/// 镜像的**导出**命令（远端把 `docker save` 的归档**cat 到 stdout**）。
///
/// ⚠️⚠️ **docker save 不会往 stdout 写**（实测 docker 29.9.3，三种写法
///    都被拒）：
/// - `docker save <镜像> -` ⇒ `-` 被当成**镜像名** ⇒「invalid reference
///   format」（docker 把 `-` 理解成另一个镜像）；
/// - `docker save -o /dev/stdout <镜像>` ⇒「cannot write to a symbolic link
///   directly」（它会检查目标是不是符号链接）；
/// - `docker save -o <FIFO> <镜像>` ⇒「cannot write to a named pipe (FIFO)」。
///
/// ⇒ **只能先在远程落一个临时文件，再 `cat` 出来**（代价：远程要有一个
///   镜像大小那么大的临时空间）。
///
/// ⚠️ **stderr 要单独收着**（`2>"$e"`）⇒ docker 的报错**不会混进归档流**
///   （混进去 ⇒ 本地 tar 解不开 ⇒ 导出白费）；失败时再把那段报错
///   **单独吐到 stderr**（⇒ 调用方能拿到「为什么失败」）。
/// ⚠️ **临时文件用 `$$`（shell 的 pid）**⇒ 同一个用户同时导两个镜像也不会
///   撞名；最后清掉（不留垃圾）。
pub fn image_save_cmd(image: &str) -> String {
    format!(
        "t=/tmp/.pp-save-$$.tar; e=$t.err; if docker save -o \"$t\" {i} 2>\"$e\"; then cat \"$t\"; rc=0; else rc=1; cat \"$e\" >&2; fi; rm -f \"$t\" \"$e\"; exit $rc",
        i = crate::backend::checksum::sh_quote(image)
    )
}

/// 从 docker 的输出里**挑出最后一句有用的话**（纯函数 ⇒ 能单测）。
///
/// ⚠️ **为什么要挑**：docker 的报错**在最后**（前面是进度条，用 `\r` 刷的）
///    ⇒ 直接把整段输出塞给用户 ⇒ 一屏乱码。
/// ⚠️ **按 `\n` 与 `\r` 都切**：推送的进度是用 `\r` 刷的 ⇒ 只按 `\n` 切
///    会把整段进度当成一句话。
/// ⚠️ **阶段 166：跳过「exit status N」那种尾巴**（Docker 29 会**多打一行**
///    `exit status 1`，实测 docker 29.10.0）：
///    ```
///    Error response from daemon: network foo not found
///    exit status 1
///    ```
///    ⇒ 只取最后一行的话，用户看到的是「exit status 1」⇒ **真正的原因被
///    吃掉了**（用户还得自己再去查）⇒ 要**往前找**那句有信息的话。
pub fn docker_last_line(out: &str) -> String {
    let lines: Vec<&str> = out
        .split(['\n', '\r'])
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    // ⚠️ **从后往前找**第一个「不是退出码尾巴」的行。
    for l in lines.iter().rev() {
        if !is_exit_status_line(l) {
            return (*l).to_string();
        }
    }
    // ⚠️ **全是退出码尾巴**（少见）⇒ 就把最后一行交出去（总比空强）。
    lines.last().map(|s| s.to_string()).unwrap_or_default()
}

/// 那一行是不是「退出码」的水话（`exit status 1` / `exit status 2` …）。
///
/// ⚠️ **为什么要单独认**：Docker 29 失败时会在真正的报错**后面**再打一行
///   `exit status N` ⇒ 只取最后一行就把它当成了「原因」。
fn is_exit_status_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("exit status ") else {
        return false;
    };
    // ⚠️ **后面得是数字**（`exit status 1` 才是水话；`exit status unknown`
    //   之类不算 ⇒ 宁可保守一点，别把真原因扔了）。
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
}

/// 写操作**失败**时的中文提示（纯函数 ⇒ 能单测）。
///
/// ⚠️ **失败要给「为什么」**：只说「推送失败」用户没法处理 ⇒ 把 docker
///    说的最后一句带上。
/// ⚠️ **阶段 166 通用化**：原来只给镜像用（`image_op_error_msg`）⇒ 卷 / 网络
///    的删除也用同一个口径 ⇒ 名字里就不该带「镜像」了。
pub fn op_error_msg(what: &str, out: &str) -> String {
    let line = docker_last_line(out);
    if line.is_empty() {
        trf!("{what}失败", what = what)
    } else {
        trf!("{what}失败：{line}", what = what, line = line)
    }
}

/// **推送**一个镜像到仓库（`docker push`）。
pub async fn push_image(
    session: &Handle<HostKeyHandler>,
    image: &str,
) -> BackendResult<String> {
    let (code, out) = run_cmd(session, &image_push_cmd(image)).await?;
    if code == 0 {
        Ok(out)
    } else {
        Err(BackendError(op_error_msg(tr("推送镜像"), &out)))
    }
}

/// 给镜像**打标签**（`docker tag`）。
pub async fn tag_image(
    session: &Handle<HostKeyHandler>,
    image: &str,
    target: &str,
) -> BackendResult<()> {
    let (code, out) = run_cmd(session, &image_tag_cmd(image, target)).await?;
    if code == 0 {
        Ok(())
    } else {
        Err(BackendError(op_error_msg(tr("打标签"), &out)))
    }
}

/// **删除**一个镜像（`docker rmi`）。
pub async fn remove_image(
    session: &Handle<HostKeyHandler>,
    image: &str,
) -> BackendResult<()> {
    let (code, out) = run_cmd(session, &image_remove_cmd(image)).await?;
    if code == 0 {
        Ok(())
    } else {
        Err(BackendError(op_error_msg(tr("删除镜像"), &out)))
    }
}

/// **导出**一个镜像到**本地文件**（`docker save` 的归档流）。
///
/// ⚠️ **不解析归档**：直接落盘（用户要的就是那个 tar）⇒ 本地想怎么用
///    怎么用（`docker load < 文件` 就能导回去）。
/// ⚠️ **返回字节数**（界面上要报「导出了多少」）。
pub async fn save_image_to(
    session: &Handle<HostKeyHandler>,
    image: &str,
    dest: &std::path::Path,
    progress: &XferProgress,
) -> BackendResult<u64> {
    // ⚠️ **先写「同名临时文件」，成功了再改名** ⇒ 失败时**用户选的那个
    //   文件一个字节都没动**（不然失败一次就把他原来的文件弄没了）。
    let name = dest
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let tmp = dest
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .join(format!(".{name}.pp-part"));
    match stream_to_file(
        session,
        &image_save_cmd(image),
        &tmp,
        progress,
        tr("导出镜像"),
    )
    .await
    {
        Ok(total) => {
            // ⚠️ **改名**（跨设备时 rename 会失败 ⇒ 退回拷贝）。
            if std::fs::rename(&tmp, dest).is_err() {
                let _ = std::fs::copy(&tmp, dest);
                let _ = std::fs::remove_file(&tmp);
            }
            Ok(total)
        }
        Err(e) => {
            // ⚠️ **失败时临时文件里是 docker 的报错**（stderr 被并进了同一条
            //   通道）⇒ 把它读出来当原因 ⇒ 别只说「退出码 1」。
            let reason = std::fs::read_to_string(&tmp)
                .ok()
                .map(|t| docker_last_line(&t))
                .unwrap_or_default();
            let _ = std::fs::remove_file(&tmp);
            if reason.is_empty() {
                Err(e)
            } else {
                Err(BackendError(trf!("导出镜像失败：{line}", line = reason)))
            }
        }
    }
}

/* ---------------- 阶段 114：监控曲线（docker stats 流） ---------------- */

/// 监控采样的命令：`docker stats` **持续模式**，**只盯一个容器**。
///
/// ⚠️ **为什么用持续模式而不是 `--no-stream`**：
/// - `--no-stream` **单次就要 2 秒**（实测：docker 内部要采两次 cgroup
///   差值）⇒ 每 2 秒跑一次 = 远端**几乎连续**在跑 docker stats；
/// - 持续模式是**一条通道一个进程** ⇒ 远端开销固定，而且**关通道就能
///   收掉**（看门狗，跟阶段 112 的日志流一个套路）。
///
/// ⚠️ **为什么只盯一个容器**：`docker stats`（不加名字）会统计**所有**
///   容器 ⇒ 每 500ms 刷一次 ⇒ 容器多的时候远端开销明显 ⇒ 只盯选中的
///   那个，便宜得多。
///
/// ⚠️ **看门狗**：通道断了远端的 `docker stats` **不会自己退出**（实测：
///   阶段 112 的 `docker logs -f` 同样问题）⇒ 这里套同一层看门狗
///   （读通道的 stdin ⇒ 通道一关就是 EOF ⇒ 杀掉它）。
///
/// ⚠️ **持续模式会带 ANSI 转义**（docker 的「表格重绘」：`\x1b[H` /
///   `\x1b[K` / `\x1b[J`）⇒ 客户端要**剥掉**（见 [`strip_ansi`]）。
pub fn stats_stream_cmd(name: &str) -> String {
    watchdog_cmd(&format!(
        "docker stats --format '{{{{.CPUPerc}}}}|{{{{.MemPerc}}}}|{{{{.NetIO}}}}|{{{{.BlockIO}}}}' {n} 2>&1",
        n = crate::backend::checksum::sh_quote(name),
    ))
}

/// 开一条**监控采样**通道（`docker stats` 持续模式）。
///
/// ⚠️ **返回通道**（不是输出）⇒ 调用方能**边收边画曲线**，也能**主动关掉**
///    （`ShellChannel::close` ⇒ 看门狗收掉远端的 docker stats）。
/// ⚠️ **不 pty** ⇒ 输出是原样字节（不掺 `\r\n` 翻译）。
pub async fn open_stats(
    session: &Handle<HostKeyHandler>,
    name: &str,
) -> BackendResult<ShellChannel> {
    if !valid_name(name) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let ch = ShellChannel::open_exec(session, &stats_stream_cmd(name), 80, 24, false).await?;
    Ok(ch)
}

/// 一次采样（**纯数据**，好测）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatsSample {
    /// CPU 占用（%）。
    pub cpu: f64,
    /// 内存占用（%）。
    pub mem: f64,
    /// 网络**接收**（**累计**字节 ⇒ 差分才是速率）。
    pub net_rx: u64,
    /// 网络**发送**（累计字节）。
    pub net_tx: u64,
    /// 磁盘**读**（累计字节）。
    pub blk_read: u64,
    /// 磁盘**写**（累计字节）。
    pub blk_write: u64,
}

/// 剥掉 ANSI 转义序列（**纯函数**）。
///
/// ⚠️ **为什么需要**：`docker stats` 的持续模式是「**表格重绘**」⇒ 每行
///   都带 `\x1b[H`（光标到行首）/ `\x1b[K`（清行）/ `\x1b[J`（清屏）。
///   不剥的话，解析出来的全是转义垃圾。
///
/// ⚠️ **规则**（跟终端的 CSI 一样）：`ESC [` 开头 ⇒ 一直到**第一个
///   0x40~0x7E 的字节**为止是转义序列；`ESC` 后面不是 `[` ⇒ 两字节转义
///   （吃掉后一个字节）。
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        if it.peek() == Some(&'[') {
            it.next(); // 吃掉 '['
            // CSI 的最后一个字节在 0x40~0x7E。
            for c2 in it.by_ref() {
                if ('\u{40}'..='\u{7e}').contains(&c2) {
                    break;
                }
            }
        } else {
            it.next(); // 两字节转义：吃掉后一个字节
        }
    }
    out
}

/// 解析 docker 的大小（`"6.14kB"` ⇒ 6140）⇒ **字节数**。
///
/// ⚠️ **单位是 SI 还是二进制**：docker 用 `units.HumanSize` ⇒ **SI**
///   （kB=1000、MB=10⁶）；但有些版本会吐 `KiB/MiB` ⇒ **两种都认**
///   （二进制那套按 1024 算）。
///
/// ⚠️ **认不出来的单位** ⇒ 当成字节（宁可低估，也别丢数据）。
pub fn parse_size_bytes(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    // ⚠️ **不能按「非数字」split**：`"6.14kB"` 会把 `k` 当分隔符吃掉
    //   ⇒ 单位变成 "B" ⇒ 6.14kB 变成 6 字节（**少了一千倍**）。
    //   ⇒ 改成**按位置切**：数字段结束的地方就是单位的开始。
    let num_end = s.find(|c: char| !(c.is_ascii_digit() || c == '.'));
    let (num_s, unit) = match num_end {
        Some(i) => (&s[..i], s[i..].trim().to_ascii_lowercase()),
        None => (s, String::new()),
    };
    let num: f64 = num_s.parse().ok()?;
    let mul: f64 = match unit.as_str() {
        "" | "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        "kib" => 1024.0,
        "mib" => 1024.0 * 1024.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    Some((num * mul).round() as u64)
}

/// `"6.14kB / 126B"` ⇒ `(接收, 发送)`（**纯函数**）。
fn split_io(s: &str) -> Option<(u64, u64)> {
    let mut it = s.split('/');
    let a = parse_size_bytes(it.next()?)?;
    let b = parse_size_bytes(it.next()?)?;
    Some((a, b))
}

/// 解析 `docker stats` 的一行 ⇒ 一次采样（**纯函数**）。
///
/// ⚠️ **输入**：`"2.08%|0.08%|6.14kB / 126B|40.4MB / 242kB"`
///   （也可能带 ANSI ⇒ 先剥）。
/// ⚠️ **认不出来就返回 `None`**（那一行是表头/空行/别的 ⇒ 丢掉）。
pub fn parse_stats_line(line: &str) -> Option<StatsSample> {
    let s = strip_ansi(line);
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let f: Vec<&str> = s.split('|').collect();
    if f.len() < 4 {
        return None;
    }
    let pct = |x: &str| -> f64 {
        x.trim()
            .trim_end_matches('%')
            .trim()
            .parse::<f64>()
            .unwrap_or(0.0)
    };
    let cpu = pct(f[0]);
    let mem = pct(f[1]);
    let (net_rx, net_tx) = split_io(f[2])?;
    let (blk_read, blk_write) = split_io(f[3])?;
    Some(StatsSample {
        cpu,
        mem,
        net_rx,
        net_tx,
        blk_read,
        blk_write,
    })
}

/// 两次采样之间的**速率**（字节/秒）。
///
/// ⚠️ **为什么差分**：`docker stats` 的 NetIO/BlockIO 是**从容器启动起
///   的累计值** ⇒ 直接画曲线会是一条单调上升的直线（看不出「现在有多
///   忙」）⇒ 差分成速率才直观。
///
/// ⚠️ **累计值变小** ⇒ 容器**重启过**（计数归零）⇒ 那一次的差分**丢掉**
///   （否则会画出一根巨大的尖峰）。
pub fn rate_between(prev: &StatsSample, cur: &StatsSample, dt_secs: f64) -> Option<(f64, f64, f64, f64)> {
    if dt_secs <= 0.0 {
        return None;
    }
    let d = |a: u64, b: u64| -> Option<f64> {
        if b < a {
            None
        } else {
            Some((b - a) as f64 / dt_secs)
        }
    };
    Some((
        d(prev.net_rx, cur.net_rx)?,
        d(prev.net_tx, cur.net_tx)?,
        d(prev.blk_read, cur.blk_read)?,
        d(prev.blk_write, cur.blk_write)?,
    ))
}

/// 曲线上的**一个点**（瞬时值 ＋ 速率）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatPoint {
    /// CPU（%）。
    pub cpu: f64,
    /// 内存（%）。
    pub mem: f64,
    /// 网络接收（字节/秒）。
    pub net_rx: f64,
    /// 网络发送（字节/秒）。
    pub net_tx: f64,
    /// 磁盘读（字节/秒）。
    pub blk_read: f64,
    /// 磁盘写（字节/秒）。
    pub blk_write: f64,
}

/// 采样节流器（**每 N 秒出一个点**）。
///
/// ⚠️ **为什么需要它**：`docker stats` 的持续模式**每 500ms 刷一次**
///   ⇒ 直接用会得到一堆挤在一起的点（曲线是锯齿、消息也多）⇒ 我们
///   **每 `interval` 秒出一个点**。
///
/// ⚠️ **速率怎么算**：拿**上一个原始样本**差分（不是上一个「出点」）
///   ⇒ 速率是「这一段时间的**平均**」⇒ 中间的尖峰不会被漏掉。
#[derive(Default)]
pub struct StatsSampler {
    /// 上一次**出点**的时刻（相对秒，调用方给）。
    last_at: Option<f64>,
    /// 上一个原始样本 ＋ 它的时刻（差分用）。
    last_raw: Option<(f64, StatsSample)>,
}

impl StatsSampler {
    /// 喂一个原始样本 ⇒ **够一个周期**就返回一个点（否则 `None`）。
    ///
    /// ⚠️ `now` 是**相对时间**（秒）⇒ 纯逻辑，好测。
    /// ⚠️ **第一次**没有上一个累计值 ⇒ 差分算不出来 ⇒ 速率按 0 算
    ///   （CPU/内存照常有值）。
    pub fn push(&mut self, raw: &StatsSample, now: f64, interval: f64) -> Option<StatPoint> {
        let due = self.last_at.map(|t| now - t >= interval).unwrap_or(true);
        let prev = self.last_raw;
        self.last_raw = Some((now, *raw));
        if !due {
            return None;
        }
        self.last_at = Some(now);
        let mut pt = StatPoint {
            cpu: raw.cpu,
            mem: raw.mem,
            ..Default::default()
        };
        if let Some((t0, p0)) = prev {
            if let Some((rx, tx, br, bw)) = rate_between(&p0, raw, now - t0) {
                pt.net_rx = rx;
                pt.net_tx = tx;
                pt.blk_read = br;
                pt.blk_write = bw;
            }
        }
        Some(pt)
    }
}

/* ---------------- 输出解析（纯函数，好测） ---------------- */

/// 解析 `docker ps` 的输出。
///
/// 一行一个容器，字段按 `|` 分隔。⚠️ **降级模板只有 5 个字段** ⇒
/// compose 项目名留空（不是错误）。
pub fn parse_ps(out: &str) -> Vec<ContainerInfo> {
    let mut v = Vec::new();
    for line in out.lines() {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() {
            continue;
        }
        let mut f = line.split(SEP);
        let id = f.next().unwrap_or("").trim().to_string();
        if id.is_empty() {
            continue;
        }
        let name = f.next().unwrap_or("").trim().to_string();
        let image = f.next().unwrap_or("").trim().to_string();
        let status = f.next().unwrap_or("").trim().to_string();
        let state = state_of(&status).to_string();
        // ⚠️ **老字段先读**（下标不能动 ⇒ 新字段一律**追加**在最后）。
        let ports = f.next().unwrap_or("").trim().to_string();
        let compose = f.next().unwrap_or("").trim().to_string();
        let compose_files = f.next().unwrap_or("").trim().to_string();
        let compose_dir = f.next().unwrap_or("").trim().to_string();
        // ⚠️ **阶段 158**：`.RunningFor`（docker 给的是「**创建至今**」）。
        let created_for = f.next().unwrap_or("").trim().to_string();
        let duration = duration_of(&state, &status, &created_for);
        v.push(ContainerInfo {
            id,
            name,
            image,
            status,
            state,
            ports,
            compose,
            compose_files,
            compose_dir,
            cpu: String::new(),
            mem: String::new(),
            duration,
        });
    }
    v
}

/// 解析 `docker stats` 的输出 ⇒ 容器名 → (CPU, 内存)。
pub fn parse_stats(out: &str) -> HashMap<String, (String, String)> {
    let mut m = HashMap::new();
    for line in out.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut f = line.split(SEP);
        let Some(name) = f.next() else { continue };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let cpu = f.next().unwrap_or("").trim().to_string();
        let mem = f.next().unwrap_or("").trim().to_string();
        m.insert(name.to_string(), (cpu, mem));
    }
    m
}

/// 解析 `docker inspect` 的输出（**带标签的行** ⇒ 按行首标签分派）。
///
/// ⚠️ **认不出的行直接忽略**（docker 的报错文字、模板不支持时的提示……）。
/// ⚠️ `F|Name` 给的是 `/名字` ⇒ 去掉开头的斜杠。
pub fn parse_inspect(out: &str) -> ContainerDetail {
    let mut d = ContainerDetail::default();
    for line in out.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let (tag, rest) = match line.split_once('|') {
            Some(x) => x,
            None => continue,
        };
        match tag {
            "F" => {
                // F|字段|值
                let Some((k, v)) = rest.split_once('|') else { continue };
                let v = v.trim().to_string();
                match k {
                    "Name" => d.name = v.trim_start_matches('/').to_string(),
                    "Image" => d.image = v,
                    "Created" => d.created = v,
                    "Status" => d.status = v,
                    "Health" => d.health = v,
                    "StartedAt" => d.started_at = v,
                    "FinishedAt" => d.finished_at = v,
                    "ExitCode" => d.exit_code = v,
                    "RestartCount" => d.restart_count = v,
                    "RestartPolicy" => d.restart_policy = v,
                    "MaxRetry" => d.restart_max_retry = v,
                    "User" => d.user = v,
                    "WorkDir" => d.workdir = v,
                    "Command" => d.command = v,
                    "NetworkMode" => d.network_mode = v,
                    _ => {}
                }
            }
            "E" => {
                // E|KEY=VALUE（原样；⚠️ 值里可能有 `|`，这里不切）
                if !rest.is_empty() {
                    d.env.push(rest.to_string());
                }
            }
            "M" => {
                // M|类型|源|目标|读写
                let mut f = rest.splitn(4, '|');
                let kind = f.next().unwrap_or("").trim().to_string();
                let source = f.next().unwrap_or("").trim().to_string();
                let dest = f.next().unwrap_or("").trim().to_string();
                let rw = f.next().unwrap_or("").trim().to_string();
                d.mounts.push(MountInfo {
                    kind,
                    source,
                    dest,
                    rw,
                });
            }
            "P" => {
                // P|容器端口|主机端口|主机地址
                let mut f = rest.splitn(3, '|');
                let container = f.next().unwrap_or("").trim().to_string();
                let host_port = f.next().unwrap_or("").trim().to_string();
                let host_ip = f.next().unwrap_or("").trim().to_string();
                d.ports.push(PortInfo {
                    container,
                    host_port,
                    host_ip,
                });
            }
            "N" => {
                // N|网络名|IP|网关
                let mut f = rest.splitn(3, '|');
                let name = f.next().unwrap_or("").trim().to_string();
                let ip = f.next().unwrap_or("").trim().to_string();
                let gateway = f.next().unwrap_or("").trim().to_string();
                d.networks.push(NetworkInfo {
                    name,
                    ip,
                    gateway,
                });
            }
            _ => {}
        }
    }
    d
}

/// 从状态原文归类出状态（`running` / `exited` / …）。
/// ⚠️ **不依赖 `{{.State}}` 模板字段**（老 Docker 没有）⇒ 从状态文字推。
pub fn state_of(status: &str) -> &'static str {
    let s = status.trim();
    if s.starts_with("Exited") {
        "exited"
    } else if s.starts_with("Created") {
        "created"
    } else if s.starts_with("Paused") || s.contains("(Paused)") {
        "paused"
    } else if s.starts_with("Restarting") {
        "restarting"
    } else if s.starts_with("Dead") || s.starts_with("Removing") {
        "dead"
    } else if s.starts_with("Up") {
        "running"
    } else {
        "unknown"
    }
}

/// 状态的中文说法（界面徽章）。
pub fn state_label(state: &str) -> &'static str {
    match state {
        "running" => tr("运行中"),
        "exited" => tr("已停止"),
        "created" => tr("已创建"),
        "paused" => tr("已暂停"),
        "restarting" => tr("重启中"),
        "dead" => tr("已失效"),
        _ => tr("状态未知"),
    }
}

/// docker 的**状态原文** ⇒ **中文**（UI 审查 2026-11-18 D14）。
///
/// ⚠️ **为什么**：项目规矩是**用户可见文案全中文**。状态列已经翻了，
///   「详情」列却直接把 docker 的原文摆出来（`Up 13 hours (healthy)` /
///   `Exited (2) 4 days ago`）⇒ 半中半英 ⇒ 认不出来。
///
/// ⚠️ **翻不出来就原样返回**（别吞信息）。
pub fn status_detail_zh(status: &str) -> String {
    let s = status.trim();
    if s.is_empty() {
        return tr("—").to_string();
    }
    // ---- "Exited (2) 4 days ago" ----
    if let Some(rest) = s.strip_prefix("Exited") {
        let rest = rest.trim();
        let (code, tail) = split_paren(rest);
        let mut out = match code {
            Some(c) => trf!("已退出（退出码 {c}）", c = c),
            None => tr("已退出").to_string(),
        };
        if !tail.is_empty() {
            out = trf!("{o} · {t}", o = out, t = duration_zh(&tail));
        }
        return out;
    }
    // ---- "Restarting (1) 5 seconds ago" ----
    if let Some(rest) = s.strip_prefix("Restarting") {
        let rest = rest.trim();
        let (code, tail) = split_paren(rest);
        let mut out = match code {
            Some(c) => trf!("正在重启（退出码 {c}）", c = c),
            None => tr("正在重启").to_string(),
        };
        if !tail.is_empty() {
            out = trf!("{o} · {t}", o = out, t = duration_zh(&tail));
        }
        return out;
    }
    // ---- "Up 13 hours (healthy)" ----
    if let Some(rest) = s.strip_prefix("Up") {
        let rest = rest.trim();
        let (health, dur) = split_tail_paren(rest);
        let mut out = trf!("已运行 {d}", d = duration_zh(&dur));
        if let Some(h) = health {
            let hz = match h.as_str() {
                "healthy" => tr("健康"),
                "unhealthy" => tr("不健康"),
                "health: starting" | "starting" => tr("健康检查中"),
                _ => h.as_str(),
            };
            out = trf!("{o}（{h}）", o = out, h = hz);
        }
        return out;
    }
    // ---- 单词状态 ----
    match s {
        "Created" => tr("已创建").to_string(),
        "Paused" => tr("已暂停").to_string(),
        "Dead" => tr("已失效").to_string(),
        "Removing" => tr("正在删除").to_string(),
        "Removal In Progress" => tr("正在删除").to_string(),
        "Running" => tr("运行中").to_string(),
        _ => s.to_string(),
    }
}

/// 拆掉 `"(code) 尾巴"` ⇒ `(Some("code"), "尾巴")`。
///
/// ⚠️ **没有括号** ⇒ `(None, 整串)`。
fn split_paren(s: &str) -> (Option<String>, String) {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix('(') {
        if let Some((inner, tail)) = rest.split_once(')') {
            let tail = tail.trim();
            return (Some(inner.trim().to_string()), tail.to_string());
        }
    }
    (None, t.to_string())
}

/// 拆掉**结尾**的 `"(code)"` ⇒ `(Some("code"), 剩下的)`。
///
/// ⚠️ **没有括号** ⇒ `(None, 整串)`。
fn split_tail_paren(s: &str) -> (Option<String>, String) {
    let t = s.trim();
    if t.ends_with(')') {
        if let Some(i) = t.rfind('(') {
            let inner = t[i + 1..t.len() - 1].trim().to_string();
            let head = t[..i].trim().to_string();
            return (Some(inner), head);
        }
    }
    (None, t.to_string())
}

/// 时长 ⇒ **中文**（`"13 hours"` ⇒ `"13 小时"`；`"4 days ago"` ⇒ `"4 天"`）。
///
/// ⚠️ **认不出来就原样返回**。
fn duration_zh(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_suffix("ago").unwrap_or(t).trim();
    let mut it = t.split_whitespace();
    let (Some(num), Some(unit)) = (it.next(), it.next()) else {
        return t.to_string();
    };
    let u = match unit {
        "second" | "seconds" => tr("秒"),
        "minute" | "minutes" => tr("分钟"),
        "hour" | "hours" => tr("小时"),
        "day" | "days" => tr("天"),
        "week" | "weeks" => tr("周"),
        "month" | "months" => tr("个月"),
        "year" | "years" => tr("年"),
        _ => return t.to_string(),
    };
    trf!("{n} {u}", n = num, u = u)
}

/// 把 docker 的报错翻成**中文 + 怎么办**。
///
/// ⚠️ **不自动 sudo**：远程权限不足时擅自 sudo 会要密码、还会留痕迹 ⇒
/// 只把原因说清楚，让用户自己决定。
pub fn classify_failure(raw: &str) -> String {
    let s = raw.to_ascii_lowercase();
    if s.contains("cannot connect to the docker daemon")
        || s.contains("is the docker daemon running")
        || s.contains("error during connect")
    {
        tr("远程的 Docker 服务没有运行（守护进程没起来）").to_string()
    } else if s.contains("permission denied") || s.contains("docker.sock") {
        tr("当前账号没有访问 Docker 的权限（需要加入 docker 组，或改用有权限的账号登录）").to_string()
    } else if s.contains("no such container") {
        tr("取不到这个容器的信息（容器可能已经被删掉了）").to_string()
    } else if s.contains("command not found") || s.contains("no such file or directory") {
        tr("远程没有找到 docker（这台服务器上可能没装 Docker）").to_string()
    } else if s.contains("template parsing error") {
        tr("远程的 Docker 版本太老，容器列表取不到（升级 Docker 或换台服务器）").to_string()
    } else if s.contains("cannot connect to the unix socket") {
        tr("连不上远程的 Docker（服务没起，或当前账号没权限）").to_string()
    } else {
        // 认不出来 ⇒ 把原文给用户（别吞掉信息）
        let t = raw.trim();
        if t.is_empty() {
            tr("远程执行 docker 命令失败").to_string()
        } else {
            t.to_string()
        }
    }
}

/* ---------------- 真跑命令（在共享连接上） ---------------- */

/// 在**共享连接**上跑一条命令，拿到输出与退出码。
///
/// ⚠️ `pty = false`：不要伪终端 ⇒ 输出是原样字节（解析友好），也不会把
/// 换行翻译成 `\r\n`。
pub async fn run_cmd(
    session: &Handle<HostKeyHandler>,
    cmd: &str,
) -> BackendResult<(i32, String)> {
    let ch = ShellChannel::open_exec(session, cmd, 80, 24, false).await?;
    let mut out: Vec<u8> = Vec::new();
    let mut code = 0;
    while let Some(ev) = ch.next_event().await {
        match ev {
            ShellEvent::Data(b) => out.extend_from_slice(&b),
            ShellEvent::Exit(c) => {
                code = c;
                break;
            }
        }
    }
    Ok((code, String::from_utf8_lossy(&out).into_owned()))
}

/// 探路：远程有没有 docker、守护进程在不在、版本多少。
pub async fn probe(session: &Handle<HostKeyHandler>) -> BackendResult<String> {
    let (code, out) = run_cmd(session, &which_cmd()).await?;
    // ⚠️ **先看输出、再看退出码**：`command -v docker` 找不到时**输出是空的**
    //   （退出码 1）⇒ 说「这台机器上没装 Docker」比说「执行失败」准。
    if out.trim().is_empty() {
        return Err(BackendError(
            tr("远程没有找到 docker（这台服务器上可能没装 Docker）").to_string(),
        ));
    }
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    let (code, ver) = run_cmd(session, &version_cmd()).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&ver)));
    }
    Ok(ver.trim().to_string())
}

/// 取容器列表（含 CPU/内存）。
///
/// ⚠️ **降级**：完整模板在老 Docker 上会报「template parsing error」⇒
/// 自动改用不带 `.Label` 的模板（compose 分组就没了，其余照常）。
pub async fn list(session: &Handle<HostKeyHandler>) -> BackendResult<Vec<ContainerInfo>> {
    let (code, out) = run_cmd(session, &list_cmd()).await?;
    let (mut list, out) = if code == 0 {
        (parse_ps(&out), out)
    } else if out.to_ascii_lowercase().contains("template parsing error") {
        let (code2, out2) = run_cmd(session, &list_cmd_simple()).await?;
        if code2 != 0 {
            return Err(BackendError(classify_failure(&out2)));
        }
        (parse_ps(&out2), out2)
    } else {
        return Err(BackendError(classify_failure(&out)));
    };

    // CPU/内存：拿不到就算了（不影响列表本身）。
    if let Ok((0, stats)) = run_cmd(session, &stats_cmd()).await {
        let m = parse_stats(&stats);
        for c in list.iter_mut() {
            if let Some((cpu, mem)) = m.get(&c.name) {
                c.cpu = cpu.clone();
                c.mem = mem.clone();
            }
        }
    }
    Ok(list)
}

/// 取一个容器的**详情**（阶段 110）。
///
/// ⚠️ 走**共享连接**上的 exec 通道（不是新连接）⇒ 一台服务器仍然只有一条
///    SSH 连接。
pub async fn fetch_detail(
    session: &Handle<HostKeyHandler>,
    name: &str,
) -> BackendResult<ContainerDetail> {
    if !valid_name(name) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let (code, out) = run_cmd(session, &inspect_cmd(name)).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    let d = parse_inspect(&out);
    if d.name.is_empty() && d.image.is_empty() {
        return Err(BackendError(
            tr("取不到这个容器的信息（容器可能已经被删掉了）").to_string(),
        ));
    }
    Ok(d)
}

/// 对容器做一次**写操作**（启动 / 停止 / 重启）。
///
/// ⚠️ **这是写操作** ⇒ 调用方（界面）必须先**二次确认**。
/// ⚠️ 失败**给原因**（中文）⇒ 用户知道是权限不够还是容器不存在。
pub async fn run_action(
    session: &Handle<HostKeyHandler>,
    name: &str,
    action: Action,
) -> BackendResult<String> {
    if !valid_name(name) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let (code, out) = run_cmd(session, &action.cmd(name)).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    Ok(action.past_label().to_string())
}

/// 对 compose 项目做一次**写操作**（启动 / 停止 / 销毁 / 重建）。
///
/// ⚠️ **这是写操作** ⇒ 调用方（界面）必须先**二次确认**。
/// ⚠️ 失败**给原因**（中文）⇒ 用户知道是权限不够还是 compose 文件找不到了。
pub async fn run_compose_action(
    session: &Handle<HostKeyHandler>,
    project: &str,
    files: &str,
    dir: &str,
    action: ComposeAction,
) -> BackendResult<String> {
    if project.trim().is_empty() {
        return Err(BackendError(tr("compose 项目名不合法").to_string()));
    }
    let cmd = compose_cmd(project, files, dir, action);
    let (code, out) = run_cmd(session, &cmd).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    Ok(action.past_label().to_string())
}

/* ---------------- 阶段 115：镜像 / 卷 / 网络（只读列表） ---------------- */

/// 镜像列表命令。
///
/// ⚠️ **只列本地镜像**（`docker images` 不带 `-a` 之外的参数就是本地）⇒
///   跟 dbx 的镜像页一致（用户要的是「这台机器上有哪些镜像」）。
/// ⚠️ `{{.Repository}}` 与 `{{.Tag}}` 分开取 ⇒ 界面能分别显示「仓库」与
///   「标签」两列（悬空镜像是 `<none>` / `<none>`）。
pub fn images_cmd() -> String {
    "docker images --format '{{.Repository}}|{{.Tag}}|{{.ID}}|{{.Size}}|{{.CreatedAt}}' 2>&1"
        .to_string()
}

/// 卷列表命令（**本地卷**）。
pub fn volumes_cmd() -> String {
    "docker volume ls --format '{{.Name}}|{{.Driver}}' 2>&1".to_string()
}

/// 卷的**详情**命令（**项目 ＋ 创建时间**）—— `docker volume inspect`。
///
/// ⚠️ **为什么不能用 `docker volume ls --format`**（阶段 213 实测）：
///   `docker volume ls` 的模板上下文里**没有 `.CreatedAt`** ⇒
///   `template parsing error: can't evaluate field CreatedAt` ⇒ 只能
///   另跑一次 `docker volume inspect`。
///
/// ⚠️ **一次查全部**（把名字都列上）⇒ 远端只跑**一条**命令（本机实测
///   46 个卷 **0.05 秒**）⇒ 不逐卷去问。
///
/// ⚠️ **项目名从标签里取**：卷的标签是 map ⇒ 用 `index` 取值；
///   `{{if .Labels}}` 兜住「这卷压根没标签」（`index` 对 nil 会报错）。
pub fn volume_details_cmd(names: &[String]) -> String {
    let args: Vec<String> = names
        .iter()
        .map(|n| crate::backend::checksum::sh_quote(n))
        .collect();
    format!(
        "docker volume inspect --format '{{{{.Name}}}}|{{{{.CreatedAt}}}}|{{{{if .Labels}}}}{{{{index .Labels \"com.docker.compose.project\"}}}}{{{{end}}}}' {} 2>&1",
        args.join(" ")
    )
}

/// 卷的**大小与使用情况**命令 —— `docker system df -v`（阶段 213）。
///
/// ⚠️ **这条命令慢**（它要**逐个卷**量大小）⇒ 本机 46 个卷 **1.2 秒** ⇒
///   **只��手动刷新 / 首次加载时跑**，自动刷新（7 秒一轮）**沿用上一次的结果**。
///
/// ⚠️ **老 docker 没有 `-v`**（19.03 才有）⇒ 命令会失败 ⇒
///   **降级**：大小与使用情况留空（表格里显示「–」）⇒ 页面照常用。
pub fn volume_usage_cmd() -> String {
    "docker system df -v 2>&1".to_string()
}

/// 网络列表命令。
///
/// ⚠️ **会把默认网络也列出来**（`bridge` / `host` / `none`）⇒ 这是
///   docker 的事实 ⇒ 照实显示（用户要看到全貌）。
pub fn networks_cmd() -> String {
    "docker network ls --format '{{.Name}}|{{.Driver}}|{{.Scope}}' 2>&1".to_string()
}

/// 镜像的**层**（阶段 210）。
///
/// ⚠️ **参考 Davish 的镜像层表**（用户 2026-11-30 给了截图）：
///   层号 / 指令（`ADD` / `CMD` / `RUN` / `ENV`…）/ 大小条 / 大小。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageLayer {
    /// 层号（**0 是最新的那一层** ⇒ 跟 `docker history` 的顺序一致）。
    pub index: usize,
    /// 层的**指令**（如 `RUN /bin/sh -c …` / `ENV FOO=bar` / `CMD ["x"]`）。
    pub command: String,
    /// 这一层**自己**的大小（docker 的原文，如 `115.4MB` / `0B`）。
    pub size: String,
}

/// 镜像层命令（`docker history`）。
///
/// ⚠️ **列的顺序**：`{{.ID}}` / `{{.CreatedSince}}` / `{{.CreatedBy}}` /
///   `{{.Size}}` / `{{.Comment}}`。
/// ⚠️ **为什么把 `Comment` 也带上**：`docker history` 的表格里有一列
///   「注释」（`buildkit.dockerfile.v0` 之类）⇒ 有助于判断这层是谁建的。
pub fn image_history_cmd(image: &str) -> String {
    // ⚠️ **镜像名要单引号包起来**（名字里可能有 `:` / `/`）⇒ 但不能是
    //   shell 的单引号（`\'` 在 shell 里不转义）⇒ 用 `sed` 把单引号换掉。
    let safe = image.replace('\'', "");
    format!(
        "docker history --format '{{{{.ID}}}}|{{{{.CreatedSince}}}}|{{{{.CreatedBy}}}}|{{{{.Size}}}}|{{{{.Comment}}}}' '{safe}' 2>&1"
    )
}

/// 解析 `docker history` 的输出 ⇒ 镜像层列表（**纯函数**）。
///
/// ⚠️ **怎么切字段**：`CreatedBy` 里**可能有 `|`**（如 `ENV A=b|c`）
///   ⇒ **靠「数分隔符」切会错**（分隔符总数会变多）。
///   ⇒ 改成**用 `Size` 段当锚点**：`Size` 一定是「数字 ＋ 单位」
///   （`0B` / `115.4MB`）⇒ **不含 `|`** ⇒ 从右往左找**第一个像大小的段**
///   就是它 ⇒ 它前面那一整段（到上一个 `|` 为止）＝ `CreatedBy`
///   （**整段拿下来**，不能再切）⇒ 再前面是 `CreatedSince` / `ID`（用不上）。
///
/// ⚠️ **层号**：输出里**第一行就是最新的那一层** ⇒ 索引按输出顺序给
///   （0、1、2… ⇒ 跟 Davish 截图里「0 ADD …」一致）。
pub fn parse_image_layers(out: &str) -> Vec<ImageLayer> {
    let mut v = Vec::new();
    for line in out.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        // ⚠️ **从右往左找 `Size` 段**（它是「数字＋单位」⇒ 不含 `|`）。
        let seps: Vec<usize> = line.match_indices(SEP).map(|(i, _)| i).collect();
        let mut size: Option<(usize, usize)> = None; // (起点, 终点)
        for (k, &s) in seps.iter().enumerate().rev() {
            let start = if k == 0 { 0 } else { seps[k - 1] + 1 };
            let seg = line[start..s].trim();
            if looks_like_size(seg) {
                size = Some((start, s));
                break;
            }
        }
        let Some((size_start, size_end)) = size else {
            continue;
        };
        // ⚠️ **`CreatedBy` 的起点与终点要**分别**定**（中间整段拿下来）：
        //   - **起点**：**从左数第 2 个 `|` 之后** ⇒ `ID` 与 `CreatedSince`
        //     **都不含 `|`**（ID 与时间）⇒ 这个位置是**准的**；
        //     （第 3 个 `|` 是**终点** —— 因为 `CreatedBy` 自己可能含 `|`
        //     ⇒ 终点只能靠 `Size` 那个锚点反推）
        //   - **终点**：`Size` 段的**起点减一**（就是 `Size` 前面那个 `|`）。
        // ⇒ 中间整段就是 `CreatedBy`（**它自己可能含 `|`** ⇒ 不能再切）。
        let cmd_end = size_start.saturating_sub(1);
        let cmd_start = if seps.len() >= 2 {
            seps[1] + 1
        } else {
            0
        };
        v.push(ImageLayer {
            // ⚠️ **层号按输出顺序给**（0 ＝ 最新的那一层）。
            index: v.len(),
            command: line[cmd_start..cmd_end].trim().to_string(),
            size: line[size_start..size_end].trim().to_string(),
        });
    }
    v
}

/// **这一段像不像「大小」**（纯函数）。
///
/// ⚠️ **为什么要专门判**：解析镜像层时要靠它当**锚点** ⇒
///   `CreatedBy` 里可能有 `|`（`ENV A=b|c`）⇒ 不能靠数分隔符 ⇒
///   得靠「大小长什么样」来定位。
///   ⇒ 形状：**数字（可带小数）＋ 可选单位**（`B` / `kB` / `MB` / `GB`…）
///   ⇒ 空段、`0B` 都算。
fn looks_like_size(seg: &str) -> bool {
    let s = seg.trim();
    if s.is_empty() {
        return false;
    }
    let num_end = s.find(|c: char| !(c.is_ascii_digit() || c == '.'));
    let (num_s, unit) = match num_end {
        Some(i) => (&s[..i], s[i..].trim().to_ascii_lowercase()),
        None => (s, String::new()),
    };
    if num_s.is_empty() || num_s.parse::<f64>().is_err() {
        return false;
    }
    // ⚠️ **单位只认 docker 真的会写的那几个**（`docker history` 的 `Size`）。
    matches!(
        unit.as_str(),
        "" | "b" | "kb" | "mb" | "gb" | "tb" | "kib" | "mib" | "gib" | "tib"
    )
}

/// **每一层的大小条百分比**（相对**最大**的那一层）（**纯函数** ⇒ 好测）。
///
/// ⚠️ **为什么以「最大层」为 100%**（而不是以镜像总大小为分母）：
///   Docker 各层的大小**差几个数量级**（`ENV` 层是 `0B`，`RUN apt-get`
///   能到几百 MB）⇒ 以总量为分母的话，小层全是 0 ⇒ **条子看不见** ⇒
///   用户看不出「哪层大」⇒ **最大的那条占满**，其余按比例。
/// ⚠️ **全是 0B 时**（纯 `FROM` 镜像）⇒ 一律 0（画出来是空条，不是 NaN）。
pub fn layer_bar_percents(layers: &[ImageLayer]) -> Vec<i32> {
    let max = layers
        .iter()
        .filter_map(|l| parse_size_bytes(&l.size))
        .max()
        .unwrap_or(0);
    layers
        .iter()
        .map(|l| {
            let b = parse_size_bytes(&l.size).unwrap_or(0);
            if max == 0 {
                0
            } else {
                ((b as f64 / max as f64) * 100.0).round() as i32
            }
        })
        .collect()
}

/* ---------------- 阶段 210：卷的**挂载点**与**内容** ---------------- */

/// 查卷的**挂载点**（`docker volume inspect`）。
///
/// ⚠️ **为什么问 docker 而不是猜路径**：`/var/lib/docker/volumes/<名>/_data`
///   只是**默认布局** ⇒ 自定义 `--data-root` / rootless 模式下路径不一样 ⇒
///   **问 docker 才准**。
pub fn volume_mountpoint_cmd(name: &str) -> String {
    format!(
        "docker volume inspect --format '{{{{.Mountpoint}}}}' {} 2>&1",
        crate::backend::checksum::sh_quote(name)
    )
}

/// 解析 `docker volume inspect --format '{{.Mountpoint}}'` 的输出（**纯函数**）。
///
/// ⚠️ **只认绝对路径**：挂载点一定是绝对路径 ⇒ docker 的错误信息
///   （`Error: no such volume`）会被自动挡掉。
pub fn parse_volume_mountpoint(out: &str) -> Option<String> {
    for line in out.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if l.starts_with('/') {
            return Some(l.to_string());
        }
    }
    None
}

/// 列**挂载点目录**的命令（**直接 ls 宿主机路径**）。
///
/// ⚠️ **这条只在「是 root」时能用**（见 [`volume_ls_cmd`] 的说明）⇒
///   真正的读取走 [`volume_ls_cmd`]（起临时容器）。
pub fn list_mountpoint_cmd(path: &str) -> String {
    format!(
        "ls -lA -- {} 2>&1",
        crate::backend::checksum::sh_quote(path)
    )
}

/// **用临时容器列卷里的文件**的命令（阶段 210）。
///
/// ⚠️ **为什么不能直接 `ls` 宿主机上的挂载点**（实测踩过）：
///   卷在宿主机上落在 `/var/lib/docker/volumes/<名>/_data` ⇒ **root 专属**
///   （权限 0700）⇒ 普通账号跑 `ls` 直接「权限不够」⇒ 而本项目**不自动
///   sudo**（项目红线：不会替用户提权）⇒ **只能借 docker 的力量**：
///   起一个**临时容器**，把卷挂到 `/v`，用 `--user 0` 以容器里的 root 身份
///   读（卷的内容对它可见）⇒ 读完容器自动消失（`--rm`）。
///
/// ⚠️ **为什么要 `--entrypoint /bin/sh`**：很多镜像的 ENTRYPOINT 是自己的
///   程序（如 `postgres-entrypoint.sh`）⇒ 不覆盖的话它会**跑自己的逻辑**
///   （还会打印一堆日志混进解析结果）⇒ 显式换成 shell。
///
/// ⚠️ **为什么要 `--user 0`**：镜像的默认用户可能不是 root ⇒ 读不了卷。
pub fn volume_ls_cmd(volume: &str, image: &str) -> String {
    // ⚠️ **整段引号包住**（`卷名:/v` 是**一个**参数 ⇒ 一个词）。
    let mount = format!("{volume}:/v");
    format!(
        "docker run --rm --user 0 -v {m} --entrypoint /bin/sh {img} -c 'ls -lA /v' 2>&1",
        m = crate::backend::checksum::sh_quote(&mount),
        img = crate::backend::checksum::sh_quote(image),
    )
}

/// **探路镜像的偏好顺序**（阶段 210）。
///
/// ⚠️ **为什么要挑一个镜像**：读卷里的内容 ⇒ 得**以容器的身份**去看 ⇒
///   得有个**能跑 `/bin/sh`** 的本机镜像 ⇒ 优先挑「小而常见」的
///   （alpine / busybox / debian…）⇒ 大概率第一个就成（省一次起容器的功夫）。
const PROBE_IMAGE_REPOS: [&str; 6] = [
    "alpine", "busybox", "debian", "ubuntu", "centos", "fedora",
];

/// **列出本机可用的探路镜像**（阶段 210）。
///
/// ⚠️ **只用本机已有的镜像**（`docker images` 列的就是本机的）⇒ **不会去
///   pull** ⇒ 离线机器上也能用。
pub async fn probe_images(session: &Handle<HostKeyHandler>) -> BackendResult<Vec<String>> {
    let (code, out) = run_cmd(session, &images_cmd()).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    let imgs = parse_images(&out);
    let mut v: Vec<String> = Vec::new();
    // 先放「偏好仓库」的。
    for repo in PROBE_IMAGE_REPOS {
        for i in imgs.iter() {
            if i.repository != repo || i.tag.is_empty() || i.tag == "<none>" {
                continue;
            }
            let full = format!("{}:{}", i.repository, i.tag);
            if !v.contains(&full) {
                v.push(full);
            }
        }
    }
    // 再放其它本机镜像（**兜底** ⇒ 偏好仓库里没有时还有得用）。
    for i in imgs.iter() {
        if i.repository == "<none>" || i.tag.is_empty() || i.tag == "<none>" {
            continue;
        }
        let full = format!("{}:{}", i.repository, i.tag);
        if !v.contains(&full) {
            v.push(full);
        }
    }
    Ok(v)
}

/// 卷的**挂载点**（绝对路径）。
pub async fn volume_mountpoint(
    session: &Handle<HostKeyHandler>,
    name: &str,
) -> BackendResult<String> {
    let (code, out) = run_cmd(session, &volume_mountpoint_cmd(name)).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    parse_volume_mountpoint(&out)
        .ok_or_else(|| BackendError(tr("没找到这个卷的挂载点").to_string()))
}

/// 卷里的**文件列表**（**起临时容器读**，见 [`volume_ls_cmd`] 的说明）。
///
/// ⚠️ **逐个镜像试**：不是每个镜像都有 `/bin/sh`（distroless 之类就没有）
///   ⇒ 挑一个跑 ⇒ 不行就换下一个 ⇒ **最多试 6 个**（别把用户等太久）。
pub async fn list_volume_files(
    session: &Handle<HostKeyHandler>,
    name: &str,
) -> BackendResult<Vec<ContainerFile>> {
    let imgs = probe_images(session).await.unwrap_or_default();
    let mut last = String::new();
    for img in imgs.iter().take(6) {
        let (code, out) = run_cmd(session, &volume_ls_cmd(name, img)).await?;
        if code == 0 {
            // ⚠️ **退出码 0 才算成功**（空目录也是 0 ⇒ 「空的卷」是合法结果）。
            return Ok(parse_ls(&out));
        }
        last = out;
    }
    // ⚠️ **兜底**：直接 ls 挂载点（**只有 root / 有权限时**才行 ⇒ 失败就当没这回事）。
    if let Ok(mp) = volume_mountpoint(session, name).await {
        let (code, out) = run_cmd(session, &list_mountpoint_cmd(&mp)).await?;
        if code == 0 {
            return Ok(parse_ls(&out));
        }
    }
    if imgs.is_empty() {
        return Err(BackendError(
            tr("这台机器上还没有镜像 ⇒ 起不了临时容器看卷里的内容").to_string(),
        ));
    }
    Err(BackendError(classify_failure(&last)))
}

/// 一个镜像（阶段 115）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageInfo {
    /// 仓库名（如 `postgis/postgis`；悬空镜像是 `<none>`）。
    pub repository: String,
    /// 标签（如 `17-3.5`；悬空镜像是 `<none>`）。
    pub tag: String,
    /// 镜像 ID（前 12 位）。
    pub id: String,
    /// 大小（docker 的原文，如 `1.23GB`）。
    pub size: String,
    /// 创建时间（docker 的原文，如 `3 days ago`）。
    pub created: String,
}

/// 一个卷（阶段 115）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VolumeInfo {
    /// 卷名。
    pub name: String,
    /// 驱动（如 `local`）。
    ///
    /// ⚠️ **阶段 213：表格里不再显示这一列**（参照 Davish ⇒ 列改成
    ///   名称 / 项目 / 创建时间 / 大小）⇒ 但**后端照样带上来**（详情里用得上）。
    pub driver: String,
    /// **compose 项目名**（不在 compose 里就是空）。
    ///
    /// ⚠️ 来自卷的标签 `com.docker.compose.project`（阶段 213）。
    pub project: String,
    /// **创建时间**（**已经排好版**，如 `2026/5/25`；取不到就是空）。
    ///
    /// ⚠️ **docker 自己的时区**（不转本地时区）⇒ 说的是「远端那天建的」。
    pub created: String,
    /// **大小**（docker 的原文，如 `516.5MB`；取不到就是空）。
    ///
    /// ⚠️ 阶段 213：来自 `docker system df -v`（**慢** ⇒ 只在手动刷新时取）。
    pub size: String,
    /// **被几个容器用着**（`0` ＝ 没有容器使用 ⇒ 这卷占着地方没人要）。
    pub links: usize,
    /// 是不是**匿名卷**（docker 自动建的 ⇒ 名字是 64 位十六进制）。
    pub anonymous: bool,
}

/// 一个卷的**占用与使用情况**（阶段 213）。
///
/// ⚠️ **单独一个结构**（而不是塞进 `VolumeInfo`）⇒ 因为它来自**另一条命令**
///   （`docker system df -v`，**慢**）⇒ 需要能**单独缓存**（自动刷新时别重算）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VolumeUsage {
    /// 大小（docker 的原文，如 `516.5MB`）。
    pub size: String,
    /// **被几个容器用着**（`0` ＝ 没有容器使用）。
    pub links: usize,
}

/// 一个网络（阶段 115）。
///
/// ⚠️ **别跟容器详情里的 `NetworkInfo` 混**：那个是这个容器挂上去的
///   网络（IP / 网关）；这个是 docker 的**网络对象**。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetInfo {
    /// 网络名。
    pub name: String,
    /// 驱动（如 `bridge` / `overlay`）。
    pub driver: String,
    /// 范围（`local` / `swarm`）。
    pub scope: String,
}

/// 解析 `docker images` 的输出 ⇒ 镜像列表（**纯函数**）。
///
/// ⚠️ **行数不够就丢掉**：docker 出错时也会往 stdout 吐东西 ⇒ 别把
///   错误信息当成一行镜像。
pub fn parse_images(out: &str) -> Vec<ImageInfo> {
    let mut v = Vec::new();
    for line in out.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split(SEP).collect();
        if f.len() < 5 {
            continue;
        }
        v.push(ImageInfo {
            repository: f[0].trim().to_string(),
            tag: f[1].trim().to_string(),
            id: f[2].trim().to_string(),
            size: f[3].trim().to_string(),
            created: f[4].trim().to_string(),
        });
    }
    v
}

/// 解析 `docker volume ls` 的输出 ⇒ 卷列表（**纯函数**）。
pub fn parse_volumes(out: &str) -> Vec<VolumeInfo> {
    let mut v = Vec::new();
    for line in out.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split(SEP).collect();
        if f.len() < 2 {
            continue;
        }
        v.push(VolumeInfo {
            name: f[0].trim().to_string(),
            driver: f[1].trim().to_string(),
            ..Default::default()
        });
    }
    v
}

/// 解析 `docker volume inspect --format` 的输出 ⇒ **创建时间 ＋ 项目**。
///
/// ⚠️ **按卷名对上**（不靠顺序）⇒ 卷在中间被删掉也不会**串列**。
/// ⚠️ **报错行自动跳过**：命令里带了 `2>&1` ⇒ stderr 的「Error: …」也会
///   混进来 ⇒ 但那些行**没有 `|`** ⇒ 字段数不够 ⇒ 丢掉 ✓。
pub fn parse_volume_details(out: &str) -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    for line in out.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split(SEP).collect();
        if f.len() < 3 {
            continue;
        }
        let name = f[0].trim().to_string();
        if name.is_empty() {
            continue;
        }
        map.insert(name, (f[1].trim().to_string(), f[2].trim().to_string()));
    }
    map
}

/// 解析 `docker system df -v` 的**卷段** ⇒ 每个卷的大小与使用情况。
///
/// ⚠️ **只认「Local Volumes space usage」那一段**：前面还有镜像段与容器段
///   （字段完全不一样）⇒ 别混进来。
/// ⚠️ **表头行**（`VOLUME NAME  LINKS  SIZE`）跳过；**空行跳过**
///   （段标题后面就有一个空行）。
/// ⚠️ **按空白切**：卷名里**不可能有空格**（docker 的卷名只允许
///   `[a-zA-Z0-9][a-zA-Z0-9_.-]*`）⇒ `split_whitespace` 安全 ✓。
pub fn parse_volume_usage(out: &str) -> HashMap<String, VolumeUsage> {
    let mut map = HashMap::new();
    let mut in_volumes = false;
    for line in out.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("Local Volumes space usage") {
            in_volumes = true;
            continue;
        }
        if t.starts_with("Images space usage")
            || t.starts_with("Containers space usage")
            || t.starts_with("Build cache usage")
        {
            in_volumes = false;
            continue;
        }
        if !in_volumes || t.starts_with("VOLUME NAME") {
            continue;
        }
        let f: Vec<&str> = t.split_whitespace().collect();
        if f.len() < 3 {
            continue;
        }
        let links = f[1].parse::<usize>().unwrap_or(0);
        map.insert(
            f[0].to_string(),
            VolumeUsage {
                size: f[2].to_string(),
                links,
            },
        );
    }
    map
}

/// 把 docker 的时间戳排成 **`2026/5/25`**（Davish 的写法，阶段 213）。
///
/// ⚠️ **不转时区**：docker 给的是**远端**的偏移（如 `+08:00`）⇒
///   直接取日期部分 ⇒ 说的是「远端那天建的」✓。
/// ⚠️ **不补零**（`5` 而不是 `05`）⇒ 跟 Davish 一致。
pub fn format_volume_created(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    let head = raw.split(['T', ' ']).next().unwrap_or("");
    let mut it = head.split('-');
    let y = it.next().unwrap_or("").trim();
    let m = it.next().unwrap_or("").trim();
    let d = it.next().unwrap_or("").trim();
    let (Ok(m), Ok(d)) = (m.parse::<u32>(), d.parse::<u32>()) else {
        return raw.to_string();
    };
    if y.is_empty() || m == 0 || d == 0 {
        return raw.to_string();
    }
    format!("{y}/{m}/{d}")
}

/// 是不是**匿名卷**（docker 自动建的 ⇒ 名字是 64 位十六进制）。
///
/// ⚠️ **判据是名字的形状**（不是标签）⇒ 因为匿名卷的标签值是**空串**
///   （`com.docker.volume.anonymous:`）⇒ 靠标签的**值**判不出来。
pub fn is_anonymous_volume(name: &str) -> bool {
    let n = name.trim();
    n.len() == 64 && n.chars().all(|c| c.is_ascii_hexdigit())
}

/// 解析 `docker network ls` 的输出 ⇒ 网络列表（**纯函数**）。
pub fn parse_networks(out: &str) -> Vec<NetInfo> {
    let mut v = Vec::new();
    for line in out.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split(SEP).collect();
        if f.len() < 3 {
            continue;
        }
        v.push(NetInfo {
            name: f[0].trim().to_string(),
            driver: f[1].trim().to_string(),
            scope: f[2].trim().to_string(),
        });
    }
    v
}

/// 取**镜像列表**（阶段 115）。
///
/// ⚠️ 走**共享连接**上的 exec 通道（不是新连接）⇒ 一台服务器仍然只有
///   一条 SSH 连接。
pub async fn list_images(session: &Handle<HostKeyHandler>) -> BackendResult<Vec<ImageInfo>> {
    let (code, out) = run_cmd(session, &images_cmd()).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    Ok(parse_images(&out))
}

/// 取**镜像的层**（阶段 210）。
pub async fn image_layers(
    session: &Handle<HostKeyHandler>,
    image: &str,
) -> BackendResult<Vec<ImageLayer>> {
    let (code, out) = run_cmd(session, &image_history_cmd(image)).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    Ok(parse_image_layers(&out))
}

/// 取**卷列表**（阶段 115；阶段 213 追加**项目 / 创建时间 / 大小 / 使用情况**）。
///
/// ⚠️ **三条命令，各管一段**：
///   ① `docker volume ls` —— 清单（名字 + 驱动）⇒ **每次刷新都跑**（很快）；
///   ② `docker volume inspect` —— **项目 + 创建时间** ⇒ 一次查全部 ⇒ 也很快
///      （本机 46 个卷 0.05 秒）；
///   ③ `docker system df -v` —— **大小 + 使用情况** ⇒ **慢**（要逐个卷量大小，
///      本机 1.2 秒）⇒ 只在 `want_usage` 为真时跑 ⇒ 自动刷新（7 秒一轮）
///      **沿用上次的**（`cached`）⇒ 不把远端跑满。
///
/// ⚠️ **② ③ 失败都不该让整页挂掉** ⇒ 拿不到就留空（表格显示「–」）。
pub async fn list_volumes(
    session: &Handle<HostKeyHandler>,
    want_usage: bool,
    cached: &HashMap<String, VolumeUsage>,
) -> BackendResult<Vec<VolumeInfo>> {
    let (code, out) = run_cmd(session, &volumes_cmd()).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    let mut list = parse_volumes(&out);
    if list.is_empty() {
        return Ok(list);
    }
    // ---- ② 项目 + 创建时间（一次查全部）----
    let names: Vec<String> = list.iter().map(|v| v.name.clone()).collect();
    let details_out = match run_cmd(session, &volume_details_cmd(&names)).await {
        Ok((_, o)) => o,
        // ⚠️ **个别卷查不到**（比如刚被删）⇒ 不该让整页挂掉 ⇒ 拿不到就空着。
        Err(_) => String::new(),
    };
    let details = parse_volume_details(&details_out);
    for v in list.iter_mut() {
        v.anonymous = is_anonymous_volume(&v.name);
        if let Some((created, project)) = details.get(&v.name) {
            v.created = format_volume_created(created);
            v.project = project.clone();
        }
    }
    // ---- ③ 大小 + 使用情况（慢 ⇒ 按需）----
    let usage = if want_usage {
        match run_cmd(session, &volume_usage_cmd()).await {
            Ok((0, o)) => parse_volume_usage(&o),
            // ⚠️ **老 docker 没有 `system df -v`**（19.03 才有）⇒ 降级。
            _ => HashMap::new(),
        }
    } else {
        cached.clone()
    };
    for v in list.iter_mut() {
        if let Some(u) = usage.get(&v.name) {
            v.size = u.size.clone();
            v.links = u.links;
        }
    }
    Ok(list)
}

/// 取**网络列表**（阶段 115）。
pub async fn list_networks(session: &Handle<HostKeyHandler>) -> BackendResult<Vec<NetInfo>> {
    let (code, out) = run_cmd(session, &networks_cmd()).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    Ok(parse_networks(&out))
}

/* ---------------- 阶段 166：删卷 / 删网络 ---------------- */

/// **docker 预建的默认网络**（**删不掉**）。
///
/// ⚠️ `bridge` / `host` / `none` 是 docker 自带的 ⇒ 远端会拒绝
///   （"is a pre-defined network and cannot be removed"）
///   ⇒ 界面上**直接禁掉删除按钮**（比让用户点一下再报错好）。
pub fn is_default_network(name: &str) -> bool {
    matches!(name.trim(), "bridge" | "host" | "none")
}

/// **删卷**的命令（`docker volume rm`）。
pub fn volume_rm_cmd(name: &str) -> String {
    format!(
        "docker volume rm {n}",
        n = crate::backend::checksum::sh_quote(name)
    )
}

/// **删网络**的命令（`docker network rm`）。
pub fn network_rm_cmd(name: &str) -> String {
    format!(
        "docker network rm {n}",
        n = crate::backend::checksum::sh_quote(name)
    )
}

/// **删一个卷**（`docker volume rm`）。
///
/// ⚠️ **卷里是数据** ⇒ 删了就没了（远端**不会**再问你一次）⇒ 界面那边
///   **必须二次确认**。
pub async fn remove_volume(
    session: &Handle<HostKeyHandler>,
    name: &str,
) -> BackendResult<()> {
    let (code, out) = run_cmd(session, &volume_rm_cmd(name)).await?;
    if code == 0 {
        Ok(())
    } else {
        Err(BackendError(op_error_msg(tr("删除卷"), &out)))
    }
}

/// **删一个网络**（`docker network rm`）。
///
/// ⚠️ **默认网络直接拒**（`bridge` / `host` / `none`）⇒ 别让用户白等一次
///   远端报错。
pub async fn remove_network(
    session: &Handle<HostKeyHandler>,
    name: &str,
) -> BackendResult<()> {
    if is_default_network(name) {
        return Err(BackendError(
            tr("这是 Docker 的默认网络，删不掉（bridge / host / none）").to_string(),
        ));
    }
    let (code, out) = run_cmd(session, &network_rm_cmd(name)).await?;
    if code == 0 {
        Ok(())
    } else {
        Err(BackendError(op_error_msg(tr("删除网络"), &out)))
    }
}

/* ---------------- 阶段 116：容器内文件浏览 + 上传 + 下载 ---------------- */

/// 列目录的命令（`docker exec` 跑 `ls -lA`）。
///
/// ⚠️ **为什么是 `ls -lA`**：容器里**没有 SFTP** ⇒ 只能 `docker exec`。
///   - `-l`（长格式）⇒ 拿得到**大小**和**类型**（权限串第一个字符）；
///   - `-A`（**不是** `-a`）⇒ 列出**隐藏文件**，但**不含** `.` 与 `..`；
///   - ⚠️ **时间字段不解析**（各 locale 的格式不一样：`Nov 15 19:33` /
///     `2024-11-15 19:33:06` / `Nov 15 2024` 都出现过）⇒ 界面不显示时间。
/// ⚠️ **不套 `sh -c`**：`docker exec` 直接把参数交给容器里的 `ls`
///   ⇒ **没有嵌套引号的问题**（路径里的引号只需要 `sh_quote` 一次）。
pub fn list_dir_cmd(container: &str, path: &str) -> String {
    format!(
        "docker exec {c} ls -lA -- {p} 2>&1",
        c = crate::backend::checksum::sh_quote(container),
        p = crate::backend::checksum::sh_quote(path),
    )
}

/// 读文件内容的命令（`docker exec` 跑 `cat`）。
///
/// ⚠️ **大小限制在客户端做**（先看目录列表里的大小，太大就不读）⇒
///   远端不会白吐几百兆。
pub fn read_file_cmd(container: &str, path: &str) -> String {
    format!(
        "docker exec {c} cat {p} 2>&1",
        c = crate::backend::checksum::sh_quote(container),
        p = crate::backend::checksum::sh_quote(path),
    )
}

/// 查一个路径**解引用之后**是什么类型（**跟随符号链接**用）。
///
/// ⚠️ **为什么要单独一条命令**（用户 2026-11-27：「双击符号链接不能跟随」）：
///   目录列表里的 `ls -l` 给的是**链接自己**的类型（`l`）⇒ 光看它没法
///   知道目标是**目录**还是**文件** ⇒ 双击时得再问一次。
///
/// ⚠️ **为什么不用 `ls -L`（--dereference）**（2026-11-27 实测）：
///   GNU coreutils 8.32 上 `ls -Ld <路径>` **只打印路径名**（长格式被
///   `-d` 吃掉了 ⇒ 输出 `/etc` 而不是权限行）⇒ 解析不出类型。
///   而 `ls -lL <路径>`（不带 `-d`）会**列出目录内容**（目标是目录时）
///   ⇒ 也不是我们要的。
///   ⇒ **老老实实对「解析出来的目标路径」跑 `ls -ld`**（目标是真路径时
///   它给的就是目标的类型）⇒ 链接链（一串链接套链接）由调用方**再追几层**。
///
/// ⚠️ **输出与 `ls -l` 同格式** ⇒ 直接用 [`parse_ls`] 解析（拿第一个条目
///   的类型）。
pub fn stat_kind_cmd(container: &str, path: &str) -> String {
    format!(
        "docker exec {c} ls -ld -- {p} 2>&1",
        c = crate::backend::checksum::sh_quote(container),
        p = crate::backend::checksum::sh_quote(path),
    )
}

/// **上传**的命令（本地 → 容器）：**`docker cp` 的归档流模式**。
///
/// ⚠️ **`docker cp - 容器:目录`** ⇒ **从 stdin 读 tar 归档** ⇒ 落到那个
///   目录里。
/// ⚠️ **目标必须是目录**（docker 的规定，2026-11-16 实测）：给文件路径会报
///   「destination ... must be a directory」⇒ **文件名由 tar 归档里的路径
///   决定** ⇒ 上传一个文件 ⇒ tar 里有 `名字` ⇒ 落到 `<目录>/<名字>`。
/// ⚠️ **不套 pty** ⇒ 字节流是原样的（pty 会把 `\n` 翻成 `\r\n` ⇒ 二进制就废了）。
pub fn cp_upload_cmd(container: &str, dir: &str) -> String {
    // ⚠️ **整段引号包住**（`容器:路径` 是**一个**参数 ⇒ 一个词）⇒ 名字或
    //   路径里有空格/分号都不会被拆开、更不会被执行。
    let target = format!("{container}:{}/", dir.trim_end_matches('/'));
    format!(
        "docker cp - {t}",
        t = crate::backend::checksum::sh_quote(&target),
    )
}

/// **下载**的命令（容器 → 本地）：**`docker cp` 的归档流模式**。
///
/// ⚠️ **`docker cp 容器:路径 -`** ⇒ **往 stdout 写 tar 归档** ⇒ 本地解开
///   就得到 `<本地目录>/<名字>`（归档的根就是 basename ⇒ 不用 strip）。
/// ⚠️ **stderr 必须隔离**（`2>/dev/null`）⇒ 报错信息不会混进归档流里
///   （混进去 ⇒ 本地 tar 解不开 ⇒ 下载白费）。
pub fn cp_download_cmd(container: &str, path: &str) -> String {
    // ⚠️ **整段引号包住**（同 `cp_upload_cmd`）。
    let target = format!("{container}:{path}");
    format!(
        "docker cp {t} - 2>/dev/null",
        t = crate::backend::checksum::sh_quote(&target),
    )
}

/// 容器里一个文件的**类型**。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileKind {
    /// 目录（`-d`）。
    Dir,
    /// 普通文件（`-`）。
    File,
    /// 符号链接（`-l`）。
    Link,
    /// 其它（字符设备 / 块设备 / 管道 / socket）。
    Other,
    /// **不是目录条目**（解析失败 ⇒ 多半是错误信息）。
    #[default]
    Unknown,
}

impl FileKind {
    /// 界面上的**中文名**。
    pub fn label(self) -> &'static str {
        match self {
            FileKind::Dir => "目录",
            FileKind::File => "文件",
            FileKind::Link => "链接",
            FileKind::Other => "其它",
            FileKind::Unknown => "未知",
        }
    }
}

/// 容器里的一个文件（阶段 116）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContainerFile {
    /// **名字**（不含目录）。
    pub name: String,
    /// 大小（字节；目录是 0）。
    pub size: u64,
    /// 类型。
    pub kind: FileKind,
    /// 权限串（如 `drwxr-xr-x`）。
    pub perms: String,
    /// **修改时间**（Unix 秒；0 = 解析不出来 / 服务器没给）。
    ///
    /// ⚠️ **从 `ls -l` 的日期字段解析**（见 [`ls_date_to_ts`]）—— 容器里
    ///   没有 SFTP 的 `attr` 可用 ⇒ 只能从 `ls` 的输出里刨。
    pub mtime: i64,
    /// **符号链接指向哪里**（`None` = 不是链接）。
    ///
    /// ⚠️ **为什么要留着**（用户 2026-11-27）：`ls -l` 给的是
    ///   `名字 -> 目标` ⇒ 以前把 `-> 目标` 直接扔了 ⇒ 界面上**看不出**
    ///   这条链接指向哪里 ⇒ 用户要求「显示符号链接指向的文件」。
    pub link_target: Option<String>,
}

impl ContainerFile {
    /// 这个条目的**远端绝对路径**（拼在目录路径后面）。
    pub fn join(&self, dir: &str) -> String {
        if dir.ends_with('/') {
            format!("{dir}{}", self.name)
        } else {
            format!("{dir}/{}", self.name)
        }
    }
}

/// 解析 `ls -lA` 的输出 ⇒ 文件列表（**纯函数**）。
///
/// ⚠️ **一行怎么读**（`ls -l` 的字段）：
/// ```text
/// -rw-r--r-- 1 root root  1234 Nov 15 19:33 my file.txt
/// drwxr-xr-x 2 root root  4096 Nov 15 19:33 subdir
/// ```
/// - 第 1 个字段 = **权限串**（第 1 个字符 ⇒ 类型：`d` 目录 / `-` 文件 /
///   `l` 链接）；
/// - 第 5 个字段 = **大小**；
/// - 第 9 个字段起 = **名字**（日期是 3 段 ⇒ 名字从第 9 段开始 ⇒
///   **名字里有空格也不怕**）。
/// ⚠️ **符号链接**：`name -> target` ⇒ 只取 `->` 之前的名字。
/// ⚠️ **认不出来就丢掉**（docker 的错误信息混在 stdout 里 ⇒ 不能当数据）。
pub fn parse_ls(out: &str) -> Vec<ContainerFile> {
    let mut v = Vec::new();
    for line in out.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        // ⚠️ **至少 9 段**（权限 + 链接数 + 属主 + 属组 + 大小 + 日期 3 段 + 名字）
        if f.len() < 9 {
            continue;
        }
        let perms = f[0];
        // ⚠️ **权限串的合法字符**：`-dlcbps` 开头
        let kind = match perms.chars().next() {
            Some('d') => FileKind::Dir,
            Some('-') => FileKind::File,
            Some('l') => FileKind::Link,
            Some(c) if "cbps".contains(c) => FileKind::Other,
            _ => continue,
        };
        let size: u64 = match f[4].parse() {
            Ok(v) => v,
            Err(_) => continue,
        };
        // ⚠️ **名字**：第 9 段起全部（含空格）⇒ 再去掉 ` -> 目标`。
        //
        // ⚠️ **链接目标要留着**（用户 2026-11-27：「最好能显示符号链接指向的
        //   文件」）⇒ `名字 -> 目标` 拆成两半。
        let name_all = f[8..].join(" ");
        let (name, link_target) = match name_all.find(" -> ") {
            Some(i) => (
                name_all[..i].to_string(),
                Some(name_all[i + 4..].trim().to_string()),
            ),
            None => (name_all, None),
        };
        let name = name.trim_matches('"').to_string();
        // ⚠️ **只留最后一段**（basename，阶段 159）：`ls` 给的**未必是文件名**
        //   （有的实现给的是**完整路径**）⇒ 名称列会出现 "/media/proc" 这种
        //   东西 ⇒ 双击时它又被拼到当前目录后面 ⇒ **路径越拼越长**
        //   （用户 2026-11-24 报的）⇒ 名字列只放文件名。
        let name = crate::util::path_basename(&name).to_string();
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        // ⚠️ **修改时间**（用户 2026-11-27：「容器文件管理中没有显示修改时间」）
        //   ⇒ `ls -l` 的第 6/7/8 段就是日期 ⇒ 刨出来。
        let mtime = ls_date_to_ts(f[5], f[6], f[7]).unwrap_or(0);
        v.push(ContainerFile {
            name,
            size,
            kind,
            perms: perms.to_string(),
            mtime,
            link_target,
        });
    }
    v
}

/// `ls -l` 的日期三段 ⇒ **Unix 时间戳**（**纯函数**，好测）。
///
/// ⚠️ **`ls -l` 的两种日期格式**：
/// - 近半年的文件：`Nov 15 19:33`（**月 日 时:分**，没有年份）；
/// - 更早的文件：`Nov 15  2024`（**月 日 年**）。
///
/// ⇒ 第三段里**带冒号**就是「时:分」，否则是「年」。
///
/// ⚠️ **时区**：这是**容器里**的本地时间 ⇒ 这里按**本机**时区理解
///   （可能有小时级偏差）—— 但比**没有这一列**强得多。
///
/// ⚠️ **月份名**：正常是英文缩写（`Nov`）；有些实现带点（`Nov.`）⇒ 只看
///   **前三个字母**；也认数字月份（`11`）。
pub fn ls_date_to_ts(mon: &str, day: &str, third: &str) -> Option<i64> {
    use chrono::{Datelike, TimeZone};
    let mon = mon.trim().trim_end_matches('.');
    let month: u32 = match mon.to_ascii_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => mon.parse().ok()?,
    };
    let day: u32 = day.trim().parse().ok()?;
    let (year, hour, minute) = if third.contains(':') {
        // 「Nov 15 19:33」⇒ 没有年份 ⇒ 按**今年**算
        let mut it = third.trim().split(':');
        let h: u32 = it.next()?.trim().parse().ok()?;
        let m: u32 = it.next()?.trim().parse().ok()?;
        (chrono::Local::now().year(), h, m)
    } else {
        // 「Nov 15 2024」⇒ 只有日期 ⇒ 时间取 00:00
        (third.trim().parse().ok()?, 0, 0)
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    chrono::Local
        .with_ymd_and_hms(year, month, day, hour, minute, 0)
        .single()
        .map(|d| d.timestamp())
}

/// `ls` 失败 ⇒ **说清楚是「目录」的问题**（不是 docker 没装）。
///
/// ⚠️ **为什么不能直接用 [`classify_failure`]**（阶段 159）：它把
///   「no such file or directory」一律翻成「远程没有找到 docker」
///   ⇒ 用户明明有 docker、只是**目录不存在**，却被告知「服务器上没装
///   Docker」（容器文件页里天天撞得上）。
pub fn classify_ls_failure(raw: &str) -> String {
    let s = raw.to_ascii_lowercase();
    // ⚠️ **先看 docker 层面的错**（容器没跑 / 容器没了 / 没权限 / 没装）。
    if s.contains("cannot connect to the docker daemon")
        || s.contains("is the docker daemon running")
        || s.contains("error during connect")
        || s.contains("no such container")
        || s.contains("cannot connect to the unix socket")
        || s.contains("docker.sock")
        || s.contains("oci runtime exec failed")
    {
        return classify_failure(raw);
    }
    // ⇒ 到这里就是 `ls` 自己的错 ⇒ 说目录的事。
    if s.contains("no such file or directory") || s.contains("not found") {
        tr("这个目录不存在（可能已经被删掉了）").to_string()
    } else if s.contains("permission denied") {
        tr("没有权限读这个目录").to_string()
    } else if s.contains("not a directory") {
        tr("这不是一个目录").to_string()
    } else if s.contains("command not found") {
        tr("容器里没有 ls 命令（换个镜像试试）").to_string()
    } else {
        // 认不出来 ⇒ 把原文给用户（别吞掉信息）
        let t = raw.trim();
        if t.is_empty() {
            tr("读不出这个目录").to_string()
        } else {
            t.to_string()
        }
    }
}

/// `ls -lA` 的输出 ⇒ 文件列表（**空目录不是错误**）。
///
/// ⚠️ **为什么单独拎出来**（阶段 159，用户 2026-11-24 报的「双击文件夹 ⇒
///   路径名在地址栏累积、进不去文件夹」）：
/// - `ls -lA` 在**空目录**里只输出一行 `total 0` ⇒ **解析出 0 行**；
/// - 以前这里把「0 行」当成**失败** ⇒ 于是：
///   ① 表格**停在旧目录**（用户以为没进去 ⇒ 又在旧表格里点一行）
///   ② 而路径栏**照样前进**（乐观更新）⇒ 下一次双击就在失败路径上**再拼一层**
///   ⇒ 地址栏变成 `/media/proc/root/sbin/srv/tmp/srv/sbin` 这种鬼样子。
/// ⇒ 现在**只有命令真的失败**（退出码 ≠ 0：目录不存在 / 没权限 / 容器没跑）
///   才算错；**空目录是成功**（0 个条目）。
pub fn ls_files(code: i32, out: &str) -> BackendResult<Vec<ContainerFile>> {
    if code != 0 {
        return Err(BackendError(classify_ls_failure(out)));
    }
    Ok(parse_ls(out))
}

/// 列容器里的一个目录（阶段 116）。
///
/// ⚠️ 走**共享连接**上的 exec 通道（不是新连接）⇒ 一台服务器仍然只有
///   一条 SSH 连接。
pub async fn list_dir(
    session: &Handle<HostKeyHandler>,
    container: &str,
    path: &str,
) -> BackendResult<Vec<ContainerFile>> {
    if !valid_name(container) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let (code, out) = run_cmd(session, &list_dir_cmd(container, path)).await?;
    ls_files(code, &out)
}

/// 读容器里的一个文件（阶段 116）。
///
/// ⚠️ `max_bytes`：**超了就不读**（免得远端白吐几百兆）⇒ 返回错误说明
///   文件太大。
pub async fn read_file(
    session: &Handle<HostKeyHandler>,
    container: &str,
    path: &str,
    max_bytes: u64,
) -> BackendResult<String> {
    if !valid_name(container) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let (code, out) = run_cmd(session, &read_file_cmd(container, path)).await?;
    if code != 0 {
        return Err(BackendError(classify_failure(&out)));
    }
    if out.len() as u64 > max_bytes {
        return Err(BackendError(
            trf!(
                "文件太大（{n} 字节），没读进来（上限 {m} 字节）",
                n = out.len(),
                m = max_bytes
            ),
        ));
    }
    Ok(out)
}

/* ---------------- 阶段 116：上传 / 下载（流式） ---------------- */

/// 进度回调的类型（**跨线程** ⇒ 要 `Send + Sync`）。
pub type XferProgress = std::sync::Arc<dyn Fn(u64) + Send + Sync>;

/// **多久没有进展就判定卡住**（秒）。
///
/// ⚠️ **为什么要有看门狗**：远端命令要是**不退出**（比如 `cat >` 一直没
///   收到 EOF）⇒ 等待方会**永远挂着** ⇒ 界面上一直显示「正在上传…」⇒
///   而且**再也传不了别的**（那个「正在传」的标志一直不清）⇒ 必须能
///   自己发现「卡住了」并报出来。
pub const XFER_STALL_SECS: u64 = 120;

/// 现在的毫秒数（判「多久没进展」用）。
fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 把远端（容器）的一个流**写进本地文件**（**私有辅助**）。
///
/// ⚠️ **退出码非 0 ⇒ 失败**（`docker exec` 的退出码 = 里面命令的退出码）。
/// ⚠️ **stderr 已经隔离**（命令里写了 `2>/dev/null`）⇒ 不会把错误信息
///   混进数据流里。
async fn stream_to_file(
    session: &Handle<HostKeyHandler>,
    cmd: &str,
    dest: &std::path::Path,
    progress: &XferProgress,
    what: &str,
) -> BackendResult<u64> {
    use std::io::Write;
    let ch = ShellChannel::open_exec(session, cmd, 80, 24, false).await?;
    let mut f = std::fs::File::create(dest)
        .map_err(|e| BackendError(trf!("写本地文件失败：{e}", e = e)))?;
    let mut total: u64 = 0;
    // ⚠️ **看门狗**：多久没进展就判「卡住」（见 `XFER_STALL_SECS`）。
    let last = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(now_millis()));
    let last2 = std::sync::Arc::clone(&last);
    let user = std::sync::Arc::clone(progress);
    let wrapped: XferProgress = std::sync::Arc::new(move |n: u64| {
        last2.store(now_millis(), std::sync::atomic::Ordering::Relaxed);
        user(n);
    });
    loop {
        let ev = match tokio::time::timeout(
            std::time::Duration::from_secs(5),
            ch.next_event(),
        )
        .await
        {
            Ok(Some(ev)) => ev,
            Ok(None) => break,
            Err(_) => {
                let idle = now_millis() - last.load(std::sync::atomic::Ordering::Relaxed);
                if idle > XFER_STALL_SECS * 1000 {
                    return Err(BackendError(tr("传输卡住了（长时间没有进展）").to_string()));
                }
                continue;
            }
        };
        match ev {
            ShellEvent::Data(b) => {
                f.write_all(&b)
                    .map_err(|e| BackendError(trf!("写本地文件失败：{e}", e = e)))?;
                total += b.len() as u64;
                wrapped(total);
            }
            ShellEvent::Exit(code) => {
                if code != 0 {
                    return Err(BackendError(
                        trf!("{what}失败（远程命令退出码 {c}）", what = what, c = code),
                    ));
                }
                break;
            }
        }
    }
    Ok(total)
}

/// **下载**：把容器里的文件/目录下载到**本地目录** `local_dir`。
///
/// ⚠️ **走 `docker cp` 的归档流**：远端 `docker cp <容器>:<路径> -` ⇒
///   stdout 就是一个 tar 归档 ⇒ 落本地临时文件 ⇒ 本地 `tar -xf` 解开。
/// ⚠️ **归档的根就是 basename** ⇒ 解到 `local_dir` ⇒ 得到
///   `local_dir/<名字>`（**文件与目录都一样** ⇒ 不用 strip-components）。
/// ⚠️ **返回传输的字节数**（进度用）。
pub async fn download_to(
    session: &Handle<HostKeyHandler>,
    container: &str,
    remote_path: &str,
    local_dir: &std::path::Path,
    progress: &XferProgress,
) -> BackendResult<u64> {
    if !valid_name(container) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let name = crate::util::path_basename(remote_path).to_string();
    if name.is_empty() {
        return Err(BackendError(tr("这个条目没有名字").to_string()));
    }
    // ⚠️ **归档先落本地临时文件**（流式解包要自己写 tar 解析器 ⇒ 不值当）。
    let tmp = local_dir.join(format!(".{name}.pp-cp.tar"));
    let total = match stream_to_file(
        session,
        &cp_download_cmd(container, remote_path),
        &tmp,
        progress,
        tr("下载容器文件"),
    )
    .await
    {
        Ok(t) => t,
        Err(e) => {
            // ⚠️ **失败也要清掉临时文件**（不然本地攒一堆垃圾）。
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    };
    let out = std::process::Command::new("tar")
        .arg("-xf")
        .arg(&tmp)
        .arg("-C")
        .arg(local_dir)
        .output()
        .map_err(|e| BackendError(trf!("本机没有 tar 命令，解不开：{e}", e = e)))?;
    let _ = std::fs::remove_file(&tmp);
    if !out.status.success() {
        return Err(BackendError(trf!(
            "解开下载的内容失败：{e}",
            e = String::from_utf8_lossy(&out.stderr).trim().to_string()
        )));
    }
    Ok(total)
}

/// **上传**：把**本地**的文件/目录传到容器的 `remote_dir` 目录下。
///
/// ⚠️ **走 `docker cp` 的归档流**：本地 `tar -cf - -C <父> <名字>` ⇒ 字节流
///   直接喂给远端 `docker cp - 容器:<目录>/` 的 stdin ⇒ Docker 自己解包。
/// ⚠️ **本地不落临时文件**（直接把 tar 的 stdout 喂进通道）⇒ 大目录也不会
///   把本地磁盘撑爆。
/// ⚠️ **进度**：按**已写出去的字节数**报（归档字节数）。
pub async fn upload_from(
    session: &Handle<HostKeyHandler>,
    container: &str,
    local_src: &std::path::Path,
    remote_dir: &str,
    progress: &XferProgress,
) -> BackendResult<()> {
    if !valid_name(container) {
        return Err(BackendError(tr("容器名不合法").to_string()));
    }
    let name = local_src
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return Err(BackendError(tr("这个本地条目没有名字").to_string()));
    }
    // ⚠️ **本地打成 tar 归档**：`docker cp` 的 stdin 模式**只认 tar**
    //   （文件与目录都行 ⇒ tar 那一层不用分情况）。
    let parent = local_src.parent().unwrap_or(std::path::Path::new("."));
    let mut child = std::process::Command::new("tar")
        .arg("-cf")
        .arg("-")
        .arg("-C")
        .arg(parent)
        .arg(&name)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| BackendError(trf!("本机没有 tar 命令，打不了包：{e}", e = e)))?;
    let reader = child
        .stdout
        .take()
        .ok_or_else(|| BackendError(tr("本地打包失败：拿不到 tar 的输出").to_string()))?;

    let ch = ShellChannel::open_exec(
        session,
        &cp_upload_cmd(container, remote_dir),
        80,
        24,
        false,
    )
    .await?;
    // ⚠️ **看门狗**：多久没进展就判「卡住」（见 `XFER_STALL_SECS`）。
    let last = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(now_millis()));
    let last2 = std::sync::Arc::clone(&last);
    let user = std::sync::Arc::clone(progress);
    let wrapped: XferProgress = std::sync::Arc::new(move |n: u64| {
        last2.store(now_millis(), std::sync::atomic::Ordering::Relaxed);
        user(n);
    });
    ch.send_reader_and_eof(reader, 32 * 1024, wrapped);

    // ⚠️ **等退出码**（EOF 不算结束 ⇒ 见 `next_event` 的说明）。
    let mut code = 0;
    let mut stalled = false;
    loop {
        let ev = match tokio::time::timeout(
            std::time::Duration::from_secs(5),
            ch.next_event(),
        )
        .await
        {
            Ok(Some(ev)) => ev,
            Ok(None) => break,
            Err(_) => {
                let idle = now_millis() - last.load(std::sync::atomic::Ordering::Relaxed);
                if idle > XFER_STALL_SECS * 1000 {
                    stalled = true;
                    break;
                }
                continue;
            }
        };
        if let ShellEvent::Exit(c) = ev {
            code = c;
            break;
        }
    }
    // ⚠️ **tar 自己也要正常退出**（否则归档是截断的 ⇒ docker 那边会报错）。
    let tar_ok = matches!(child.wait(), Ok(st) if st.success());
    if stalled {
        return Err(BackendError(tr("传输卡住了（长时间没有进展）").to_string()));
    }
    if !tar_ok {
        return Err(BackendError(tr("本地打包失败（tar 没能正常结束）").to_string()));
    }
    if code != 0 {
        return Err(BackendError(
            trf!("上传失败（远程命令退出码 {c}）", c = code),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 解析容器列表() {
        let out = "abc123def456|web|nginx:latest|Up 2 hours (healthy)|0.0.0.0:80->80/tcp|\n\
                   def789abc012|db|postgres:17|Exited (0) 3 hours ago||proj\n";
        let v = parse_ps(out);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].id, "abc123def456");
        assert_eq!(v[0].name, "web");
        assert_eq!(v[0].image, "nginx:latest");
        assert_eq!(v[0].state, "running");
        assert_eq!(v[0].ports, "0.0.0.0:80->80/tcp");
        assert_eq!(v[0].compose, "");
        assert_eq!(v[1].state, "exited");
        assert_eq!(v[1].compose, "proj");
    }

    #[test]
    fn 降级模板字段少也认() {
        // ⚠️ **阶段 158**：降级模板也有 `{{.RunningFor}}`（6 个字段），
        //   但**老 docker 连它都不认** ⇒ 解析时字段可能更少 ⇒ 后面缺的
        //   一律当空串（不是错误）。
        let out = "abc123def456|web|nginx:latest|Up 2 hours|0.0.0.0:80->80/tcp\n";
        let v = parse_ps(out);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].ports, "0.0.0.0:80->80/tcp");
        assert_eq!(v[0].compose, "");
        // ⚠️ **在跑 ⇒ 时长来自 `Status`**（`Up 2 hours`）⇒ 没有
        //   `.RunningFor` 也照样有「运行了多久」✓。
        assert_eq!(v[0].duration, Some(DockerDuration::Num(2, DurUnit::Hour)));
        // ⚠️ **只创建 ⇒ 时长只能来自 `.RunningFor`** ⇒ 没有它就没时长。
        let out3 = "abc123def456|web|nginx:latest|Created|0.0.0.0:80->80/tcp\n";
        let v3 = parse_ps(out3);
        assert_eq!(v3[0].duration, None, "没有 .RunningFor 时不该有创建时长");
        // 有 `.RunningFor`（完整模板的最后一个字段）⇒ 时长认得出来。
        let out2 = "abc123def456|web|nginx:latest|Up 2 hours|0.0.0.0:80->80/tcp||||3 days ago\n";
        let v2 = parse_ps(out2);
        assert_eq!(
            v2[0].duration,
            Some(DockerDuration::Num(2, DurUnit::Hour)),
            "完整模板的时长没解析出来"
        );
    }

    /// 容器已经被删掉时，错误要说清楚（别把英文原文甩给用户）。
    ///
    /// ⚠️ **这条为什么现在才有用**：退出码修好之前（2026-11-16 之前）
    ///   `run_cmd` 的 `code` 恒为 0 ⇒ **根本走不到 `classify_failure`**
    ///   ⇒ 这条分支是死代码。
    #[test]
    fn 容器不在了的错误能认出来() {
        let s = classify_failure("Error response from daemon: No such container: web");
        assert!(
            s.contains("容器可能已经被删掉了"),
            "认错了，得到的是 {s}"
        );
    }

    /// 守护进程没起时，错误要说清楚（这条分支同样只有退出码修好后才有意义）。
    #[test]
    fn 守护进程没起的错误能认出来() {
        let s = classify_failure(
            "Cannot connect to the Docker daemon at unix:///var/run/docker.sock.",
        );
        assert!(s.contains("守护进程"), "认错了，得到的是 {s}");
    }

    #[test]
    fn compose的配置文件与工作目录也取得到() {
        let out = "abc123def456|db|postgres:17|Up 2 hours||proj|/srv/app/docker-compose.yml|/srv/app\n";
        let v = parse_ps(out);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].compose, "proj");
        assert_eq!(v[0].compose_files, "/srv/app/docker-compose.yml");
        assert_eq!(v[0].compose_dir, "/srv/app");
    }

    #[test]
    fn compose命令带项目名配置文件和工作目录() {
        let cmd = compose_cmd(
            "proj",
            "/srv/app/docker-compose.yml",
            "/srv/app",
            ComposeAction::Stop,
        );
        assert!(
            cmd.contains("docker compose"),
            "命令里应当有 docker compose：{cmd}"
        );
        assert!(cmd.contains("-p 'proj'"), "应当带项目名：{cmd}");
        assert!(
            cmd.contains("-f '/srv/app/docker-compose.yml'"),
            "应当带配置文件：{cmd}"
        );
        assert!(cmd.starts_with("cd '/srv/app' && "), "应当先 cd：{cmd}");
        assert!(cmd.contains(" stop"), "子命令不对：{cmd}");
        assert!(
            !cmd.contains(" -d"),
            "stop 不该带 -d（只有 up 才带）：{cmd}"
        );
    }

    #[test]
    fn compose重建要后台跑而且强制重建() {
        let cmd = compose_cmd("proj", "/a/compose.yml", "/a", ComposeAction::Recreate);
        assert!(cmd.contains(" up -d"), "up 必须加 -d（否则占着前台）：{cmd}");
        // ⚠️ **阶段 163**：光 `up -d` 不够 ⇒ **配置没变的容器不会重建**
        //   ⇒ 用户要的「按新文件重建一遍」达不到。
        assert!(
            cmd.contains(" --force-recreate"),
            "重建必须带 --force-recreate：{cmd}"
        );
    }

    #[test]
    fn compose的确认提示说清后果() {
        // ⚠️ **销毁**：项目会**从列表里消失**（用户 2026-11-24 提的坑：
        //   「down 了之后容器界面就看不到了」）⇒ 确认框里必须说。
        let h = ComposeAction::Down
            .confirm_hint()
            .expect("销毁要有额外提示");
        assert!(
            h.contains("从列表里消失"),
            "销毁的提示得说清项目会从列表里消失：{h}"
        );
        // ⚠️ **重建**：容器会被**重新创建**（卷里的数据保留）。
        let h = ComposeAction::Recreate
            .confirm_hint()
            .expect("重建要有额外提示");
        assert!(
            h.contains("重新创建"),
            "重建的提示得说清容器会重新创建：{h}"
        );
        // 启停没有额外提示（没那么吓人）。
        assert!(ComposeAction::Start.confirm_hint().is_none());
        assert!(ComposeAction::Stop.confirm_hint().is_none());
        assert!(ComposeAction::Restart.confirm_hint().is_none());
    }

    #[test]
    fn compose命令的参数被引号包住() {
        // ⚠️ 标签是**远端可控**的内容 ⇒ 路径里有空格/引号时不能把参数拆开。
        let cmd = compose_cmd(
            "my proj",
            "/srv/my app/compose.yml",
            "/srv/my app",
            ComposeAction::Down,
        );
        assert!(cmd.contains("-p 'my proj'"), "项目名没包引号：{cmd}");
        assert!(
            cmd.contains("-f '/srv/my app/compose.yml'"),
            "配置文件没包引号：{cmd}"
        );
        assert!(cmd.starts_with("cd '/srv/my app' && "), "目录没包引号：{cmd}");
    }

    #[test]
    fn compose命令防注入() {
        // ⚠️ 标签里塞 shell 元字符 ⇒ 不能被当成命令执行。
        let cmd = compose_cmd(
            "p; rm -rf /",
            "/a/b.yml",
            "",
            ComposeAction::Start,
        );
        assert!(
            cmd.contains("-p 'p; rm -rf /'"),
            "项目名没被引号包住（能被注入）：{cmd}"
        );
    }

    #[test]
    fn 空行与坏行跳过() {
        let out = "\n   \n|坏行|\nabc|web|img|Up 1 hour|\n";
        let v = parse_ps(out);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "web");
    }

    #[test]
    fn 状态归类() {
        assert_eq!(state_of("Up 2 hours"), "running");
        assert_eq!(state_of("Up 5 minutes (healthy)"), "running");
        assert_eq!(state_of("Up 5 minutes (Paused)"), "paused");
        assert_eq!(state_of("Exited (0) 3 hours ago"), "exited");
        assert_eq!(state_of("Exited (137) 2 seconds ago"), "exited");
        assert_eq!(state_of("Created"), "created");
        assert_eq!(state_of("Restarting (1) 5 seconds ago"), "restarting");
        assert_eq!(state_of("Dead"), "dead");
        assert_eq!(state_of("说不清"), "unknown");
    }

    /// **阶段 158：docker 的人话时长 ⇒ 结构化**。
    ///
    /// ⚠️ 这些是 docker `humanizeDuration` 的**全部措辞** ⇒ 少认一种，
    ///   界面上就少显示一段时长。
    #[test]
    fn 人话时长能解析() {
        use DockerDuration::{LessThanSecond, Num};
        assert_eq!(parse_docker_duration("Up Less than a second"), Some(LessThanSecond));
        assert_eq!(parse_docker_duration("Up 1 second"), Some(Num(1, DurUnit::Second)));
        assert_eq!(parse_docker_duration("Up 45 seconds"), Some(Num(45, DurUnit::Second)));
        assert_eq!(parse_docker_duration("About a minute"), Some(Num(1, DurUnit::Minute)));
        assert_eq!(parse_docker_duration("Up 3 minutes"), Some(Num(3, DurUnit::Minute)));
        assert_eq!(parse_docker_duration("About an hour"), Some(Num(1, DurUnit::Hour)));
        assert_eq!(parse_docker_duration("Up 2 hours"), Some(Num(2, DurUnit::Hour)));
        assert_eq!(parse_docker_duration("About a day"), Some(Num(1, DurUnit::Day)));
        assert_eq!(parse_docker_duration("Up 9 days"), Some(Num(9, DurUnit::Day)));
        assert_eq!(parse_docker_duration("About a week"), Some(Num(1, DurUnit::Week)));
        assert_eq!(parse_docker_duration("Up 3 weeks"), Some(Num(3, DurUnit::Week)));
        assert_eq!(parse_docker_duration("About a month"), Some(Num(1, DurUnit::Month)));
        assert_eq!(parse_docker_duration("Up 2 months"), Some(Num(2, DurUnit::Month)));
        assert_eq!(parse_docker_duration("About a year"), Some(Num(1, DurUnit::Year)));
        assert_eq!(parse_docker_duration("Up 3 years"), Some(Num(3, DurUnit::Year)));
        // ⚠️ **状态里夹着的数字不算时长**（`Exited (0) 9 days ago` 的 `(0)`
        //   是退出码，不是时长）。
        assert_eq!(
            parse_docker_duration("Exited (0) 9 days ago"),
            Some(Num(9, DurUnit::Day))
        );
        // 没有时长 ⇒ None（界面退回状态标签）。
        assert_eq!(parse_docker_duration("Created"), None);
        assert_eq!(parse_docker_duration("Paused"), None);
        assert_eq!(parse_docker_duration(""), None);
    }

    /// **阶段 158 补：docker 的「大约」措辞前面还有 `Up `**（2026-11-24 实测）。
    ///
    /// ⚠️ `Up About an hour (healthy)` 是**跑了一小时上下**的容器最常见的样子
    ///   ⇒ 漏掉它 ⇒ 状态列只有「运行中」没有时长（真机上就是这样）。
    #[test]
    fn 大约措辞在句中也认() {
        use DockerDuration::Num;
        assert_eq!(
            parse_docker_duration("Up About an hour (healthy)"),
            Some(Num(1, DurUnit::Hour))
        );
        assert_eq!(
            parse_docker_duration("Up About a minute (unhealthy)"),
            Some(Num(1, DurUnit::Minute))
        );
        assert_eq!(
            parse_docker_duration("Exited (0) About an hour ago"),
            Some(Num(1, DurUnit::Hour))
        );
        // ⚠️ **`About` 后面不是量词就别当时长**（别把别的句子误读）。
        assert_eq!(parse_docker_duration("Up About 5 containers"), None);
    }

    /// **阶段 158：按状态挑出「该显示哪段时长」**。
    #[test]
    fn 时长按状态挑() {
        use DockerDuration::{LessThanSecond, Num};
        // 在跑 ⇒ **跑了多久**（从 `Up …` 里取）。
        assert_eq!(
            duration_of("running", "Up 2 hours (healthy)", "13 days ago"),
            Some(Num(2, DurUnit::Hour))
        );
        // 只创建、没启动过 ⇒ **创建了多久**（docker 的 `.RunningFor`）。
        assert_eq!(
            duration_of("created", "Created", "3 minutes ago"),
            Some(Num(3, DurUnit::Minute))
        );
        // 已停止 ⇒ **停了多久**。
        assert_eq!(
            duration_of("exited", "Exited (0) 9 days ago", "10 days ago"),
            Some(Num(9, DurUnit::Day))
        );
        // 暂停 / 重启中 ⇒ 不给时长（`Up 2 hours (Paused)` 的两小时是
        // 「暂停了多久」，说成「运行 2 小时」是错的）。
        assert_eq!(duration_of("paused", "Up 2 hours (Paused)", "2 days ago"), None);
        assert_eq!(duration_of("restarting", "Restarting (1) 5 seconds ago", "1 day ago"), None);
        // 「不到 1 秒」也要认。
        assert_eq!(
            duration_of("running", "Up Less than a second", "Less than a second ago"),
            Some(LessThanSecond)
        );
    }

    #[test]
    fn 解析资源占用() {
        let out = "web|2.30%|51.2MiB / 63.1GiB\ndb|0.00%|12MiB / 1GiB\n";
        let m = parse_stats(out);
        assert_eq!(m.get("web").unwrap().0, "2.30%");
        assert_eq!(m.get("web").unwrap().1, "51.2MiB / 63.1GiB");
        assert_eq!(m.get("db").unwrap().0, "0.00%");
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn 命令里带完整模板() {
        let c = list_cmd();
        assert!(c.contains("docker ps -a"));
        assert!(c.contains("{{.Names}}"));
        assert!(c.contains("{{.Ports}}"));
        // 降级版不带 .Label
        assert!(!list_cmd_simple().contains(".Label"));
    }

    #[test]
    fn 报错翻成中文() {
        assert!(classify_failure("Cannot connect to the Docker daemon at unix:///var/run/docker.sock")
            .contains("Docker 服务没有运行"));
        assert!(classify_failure("permission denied while trying to connect to the Docker daemon socket")
            .contains("没有访问 Docker 的权限"));
        assert!(classify_failure("docker: command not found").contains("没有找到 docker"));
        assert!(classify_failure("template parsing error").contains("版本太老"));
        // 认不出来 ⇒ 原文给用户（不吞信息）
        assert_eq!(classify_failure("some weird failure"), "some weird failure");
    }

    /* ---------------- 阶段 110：详情 + 启停 ---------------- */

    /// 解析 `docker inspect` 的输出（**真机模板的形状**）。
    #[test]
    fn 解析容器详情() {
        let out = "F|Name|/web\n\
                   F|Image|nginx:latest\n\
                   F|Created|2026-11-10T11:44:26Z\n\
                   F|Status|running\n\
                   F|Health|healthy\n\
                   F|StartedAt|2026-11-15T00:59:47Z\n\
                   F|FinishedAt|2026-11-14T15:56:52Z\n\
                   F|ExitCode|0\n\
                   F|RestartCount|2\n\
                   F|RestartPolicy|always\n\
                   F|MaxRetry|0\n\
                   F|User|www-data\n\
                   F|WorkDir|/app\n\
                   F|Command|[nginx -g daemon off;]\n\
                   F|NetworkMode|bridge\n\
                   E|PATH=/usr/bin\n\
                   E|DB_URL=postgres://u:p@h:5432/db?a=1|2\n\
                   M|bind|/srv/site|/usr/share/nginx/html|false\n\
                   M|volume|vol1|/data|true\n\
                   P|443/tcp|8443|0.0.0.0\n\
                   N|infra|172.19.0.2|172.19.0.1\n";
        let d = parse_inspect(out);
        // 名字去掉 docker 给的斜杠
        assert_eq!(d.name, "web");
        assert_eq!(d.image, "nginx:latest");
        assert_eq!(d.status, "running");
        assert!(d.is_running());
        assert_eq!(d.health, "healthy");
        assert_eq!(d.restart_count, "2");
        assert_eq!(d.restart_policy, "always");
        assert_eq!(d.user, "www-data");
        assert_eq!(d.workdir, "/app");
        assert_eq!(d.network_mode, "bridge");
        // 环境变量：值里有 `|` 也不能被切坏
        assert_eq!(d.env.len(), 2);
        assert_eq!(d.env[0], "PATH=/usr/bin");
        assert_eq!(d.env[1], "DB_URL=postgres://u:p@h:5432/db?a=1|2");
        // 挂载 / 端口 / 网络
        assert_eq!(d.mounts.len(), 2);
        assert_eq!(d.mounts[0].kind, "bind");
        assert_eq!(d.mounts[0].source, "/srv/site");
        assert_eq!(d.mounts[0].dest, "/usr/share/nginx/html");
        assert_eq!(d.mounts[0].rw, "false");
        assert_eq!(d.ports.len(), 1);
        assert_eq!(d.ports[0].container, "443/tcp");
        assert_eq!(d.ports[0].host_port, "8443");
        assert_eq!(d.networks.len(), 1);
        assert_eq!(d.networks[0].name, "infra");
        assert_eq!(d.networks[0].ip, "172.19.0.2");
    }

    /// 认不出的行**直接忽略**（别把 docker 的报错文字当成字段）。
    #[test]
    fn 详情解析忽略杂行() {
        let out = "Error: No such object: nope\n\
                   F|Name|/web\n\
                   \n\
                   随便一行\n\
                   F|Image|img\n";
        let d = parse_inspect(out);
        assert_eq!(d.name, "web");
        assert_eq!(d.image, "img");
        assert!(d.env.is_empty());
        assert!(d.mounts.is_empty());
    }

    /// 空输出 ⇒ 空详情（界面据此报「取不到信息」）。
    #[test]
    fn 详情解析空输出() {
        let d = parse_inspect("");
        assert_eq!(d.name, "");
        assert_eq!(d.image, "");
        assert!(!d.is_running());
    }

    /// 容器名**必须合法**（命令是拼出来的 ⇒ 别让人拼进 shell 元字符）。
    #[test]
    fn 容器名要合法() {
        assert!(valid_name("web"));
        assert!(valid_name("my-app_1.2"));
        assert!(valid_name("A"));
        assert!(!valid_name(""));
        assert!(!valid_name(".hidden"));
        assert!(!valid_name("-dash"));
        assert!(!valid_name("web; rm -rf /"));
        assert!(!valid_name("web$(id)"));
        assert!(!valid_name("web`id`"));
        assert!(!valid_name("web|x"));
        assert!(!valid_name(&"a".repeat(129)));
    }

    /// 详情命令：一条命令出全部字段（不解析 JSON）。
    #[test]
    fn 详情命令用模板不用json() {
        let c = inspect_cmd("web");
        assert!(c.contains("docker inspect"));
        assert!(c.contains("{{.Config.Image}}"));
        assert!(c.contains("com.docker.compose") == false, "详情不需要 compose 标签");
        assert!(!c.contains("--format json"));
        // 名字是拼进去的 ⇒ 命令里就是它（合法性由 valid_name 守着）
        assert!(c.ends_with("web 2>&1"));
    }

    /// 启停命令拼得对。
    #[test]
    fn 启停命令() {
        assert!(Action::Start.cmd("web").contains("docker start web"));
        assert!(Action::Stop.cmd("web").contains("docker stop web"));
        assert!(Action::Restart.cmd("web").contains("docker restart web"));
        assert_eq!(Action::Start.label(), "启动");
        assert_eq!(Action::Stop.past_label(), "已停止");
    }

    /* ---------------- 阶段 112：日志流 ---------------- */

    /// 日志命令：`docker logs -f` + 回看行数。
    #[test]
    fn 日志命令是跟随式的() {
        let c = logs_cmd("web", 200);
        assert!(c.contains("docker logs -f"), "应当是跟随式的：{c}");
        assert!(c.contains("--tail 200"), "应当带回看行数：{c}");
        assert!(c.contains("'web'"), "容器名没包引号：{c}");
        // ⚠️ 容器自己的 stderr 要并进 stdout（docker logs 分两路写）。
        assert!(c.contains("2>&1"), "应当合并 stderr：{c}");
    }

    /// ⚠️ **看门狗必须还在**（否则关掉日志页后远端会漏进程）。
    ///
    /// 这条是**回归钉**：谁把看门狗删了 ⇒ 用户每开关一次日志就在服务器上
    /// 漏一个 `docker logs -f` 进程（实测：断开后它一直挂着）。
    #[test]
    fn 日志命令带看门狗() {
        let c = logs_cmd("web", 200);
        // 看门狗读通道的 stdin ⇒ 通道一关（EOF）就杀掉 docker logs。
        assert!(c.contains("read -r _"), "看门狗没了（不再盯着 stdin）：{c}");
        assert!(c.contains("kill $p"), "看门狗不杀进程了：{c}");
        // docker logs 自己退出时，看门狗也要被收掉。
        assert!(c.contains("wait $p"), "没有等 docker logs 退出：{c}");
        assert!(c.contains("kill $w"), "没回收看门狗：{c}");
        // ⚠️ 杀掉后台任务时 shell 会打 "Terminated" ⇒ 会混进日志 ⇒ 丢掉。
        assert!(c.contains("2>/dev/null"), "shell 的杂音没丢掉：{c}");
    }

    /// ⚠️ **看门狗必须自己留一份 stdin**（2026-11-25 修的真 bug）。
    ///
    /// POSIX：「**非交互 shell** 里，异步列表的 stdin **在显式重定向之前**
    /// 视为 /dev/null」⇒ `( read -r _; kill $p ) &` 里的 `read` **立刻读到
    /// EOF** ⇒ 看门狗**当场**杀掉 `docker logs` ⇒ **一行日志都收不到**。
    ///
    /// ⚠️ **只有 bash / dash 会这样**（zsh 不会）⇒ 本机（zsh）测不出来
    ///   ⇒ 用户的 Linux 服务器（bash）上日志永远是空的（实测 aly：现状
    ///   0 行 / 修好后 200 行）。
    #[test]
    fn 看门狗必须自己留一份stdin() {
        let c = logs_cmd("web", 200);
        assert!(
            c.contains("exec 3<&0"),
            "看门狗没提前把通道的 stdin 存进 fd 3（bash 上会立刻杀掉 docker logs）：{c}"
        );
        assert!(
            c.contains("read -r _ <&3"),
            "看门狗没从 fd 3 读（读 fd 0 会被重定向成 /dev/null）：{c}"
        );
        // ⚠️ **两处**带看门狗的命令都要（持续采样那条同理）。
        let c2 = stats_stream_cmd("web");
        assert!(
            c2.contains("exec 3<&0") && c2.contains("read -r _ <&3"),
            "采样命令的看门狗没有自己留 stdin：{c2}"
        );
    }

    /// ⚠️ **真跑一次 shell** 验看门狗不误杀（**这条能本地复现 bash 的坑**）。
    ///
    /// 做法：把一条「先等 1 秒、再打印一行、再等」的假命令套上看门狗，
    /// **stdin 保持打开**（模拟 SSH 通道：我们从不发数据、也不发 EOF）⇒
    /// 看门狗的 `read` **必须阻塞** ⇒ 那一行**应该能收到**。
    ///
    /// ⚠️ **假命令必须用 `{ …; }` 包起来**：`cmd1; cmd2 &` 里**只有最后
    ///   一条**进后台 ⇒ 前面的 `printf` 在前台跑 ⇒ 就算看门狗误杀也照样
    ///   收到输出 ⇒ **测不出问题**（踩过一次）。
    #[test]
    #[cfg(unix)]
    fn 看门狗在posix_sh下不误杀() {
        use std::io::Read;
        use std::sync::mpsc;
        use std::time::Duration;

        let cmd = watchdog_cmd("{ sleep 1; printf 'hello\\n'; sleep 5; }");
        let mut child = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&cmd)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("起 /bin/sh");
        // ⚠️ **stdin 管道一直开着**（不写、也不关）⇒ 模拟 SSH 通道。
        let _keep_open = child.stdin.take();
        let mut stdout = child.stdout.take().expect("有 stdout");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut s = String::new();
            let mut buf = [0u8; 128];
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        s.push_str(&String::from_utf8_lossy(&buf[..n]));
                        if s.contains("hello") {
                            break;
                        }
                    }
                }
            }
            let _ = tx.send(s);
        });
        let got = rx
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| String::from("<超时>"));
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            got.contains("hello"),
            "看门狗把命令提前杀了（输出没到手）：{got:?}｜命令={cmd}"
        );
    }

    /// 回看行数可以调。
    #[test]
    fn 日志命令的回看行数可调() {
        assert!(logs_cmd("web", 50).contains("--tail 50"));
        assert!(logs_cmd("web", LOG_TAIL).contains("--tail 200"));
    }

    /// ⚠️ **容器名是远端可控的内容** ⇒ 必须引起来（防注入）。
    #[test]
    fn 日志命令防注入() {
        let c = logs_cmd("a; rm -rf /", 200);
        assert!(c.contains("'a; rm -rf /'"), "容器名没被引号包住：{c}");
        // 把引号那一处去掉以后 ⇒ 名字不该再出现在命令里。
        let stripped = c.replace("'a; rm -rf /'", "");
        assert!(
            !stripped.contains("rm -rf"),
            "容器名漏出了引号（能被注入）：{c}"
        );
    }

    /* ---------------- 阶段 113：容器内终端 ---------------- */

    /// 探测命令：**不**分配 pty（探路不该要终端）。
    #[test]
    fn 探测命令不分配pty() {
        let c = shell_probe_cmd("web", "/bin/sh");
        assert!(c.contains("docker exec"), "应当是 docker exec：{c}");
        assert!(!c.contains("-it"), "探测不该分配 pty：{c}");
        assert!(
            c.contains("'web'") && c.contains("'/bin/sh'"),
            "参数没包引号：{c}"
        );
        // ⚠️ 用 shell 内建的 `exit`（不要 `true` 那种二进制）。
        assert!(c.contains("exit 0"), "探测命令不对：{c}");
    }

    /// 终端命令：**要** `-it`（容器里的 shell 得有个终端才是交互式的）。
    #[test]
    fn 终端命令带it() {
        let c = exec_shell_cmd("web", "/bin/sh");
        assert!(c.contains("docker exec -it"), "应当带 -it：{c}");
        assert!(
            c.contains("'web'") && c.contains("'/bin/sh'"),
            "参数没包引号：{c}"
        );
    }

    /// ⚠️ **容器名是远端可控的内容** ⇒ 必须引起来（防注入）。
    #[test]
    fn 终端命令防注入() {
        let c = exec_shell_cmd("a; rm -rf /", "/bin/sh");
        assert!(c.contains("'a; rm -rf /'"), "容器名没被引号包住：{c}");
        let c2 = shell_probe_cmd("a; rm -rf /", "/bin/sh");
        assert!(c2.contains("'a; rm -rf /'"), "容器名没被引号包住：{c2}");
    }

    /// 挨个试的顺序：先 `/bin/sh`（几乎所有镜像都有 ⇒ 命中率最高）。
    #[test]
    fn shell候选按命中率排序() {
        assert_eq!(SHELL_CANDIDATES[0], "/bin/sh");
        for s in ["/bin/bash", "/bin/ash", "/bin/zsh"] {
            assert!(SHELL_CANDIDATES.contains(&s), "候选里少了 {s}");
        }
    }

    /* ---------------- 阶段 119：点名要某个 shell ---------------- */

    /// 点名的 shell **没有** ⇒ 报错要**点名说是哪个**、还要给出**能换的**。
    #[test]
    fn 点名的shell没有时报错说清楚() {
        let m = shell_probe_error_msg("/bin/zsh", "OCI runtime exec failed: exec: \"/bin/zsh\": not found");
        assert!(m.contains("/bin/zsh"), "报错里要点名是哪个 shell：{m}");
        assert!(
            m.contains("/bin/sh") && m.contains("/bin/bash"),
            "报错要列出能换的：{m}"
        );
    }

    /// ⚠️ **容器没在运行** ⇒ 别说「没有这个 shell」（用户会照着改 shell 名）。
    #[test]
    fn 容器没运行时说的是那件事() {
        let m = shell_probe_error_msg("/bin/bash", "Error response from daemon: Container abc is not running");
        assert!(
            m.contains("没有在运行"),
            "应当说容器没在运行：{m}"
        );
        assert!(!m.contains("/bin/bash"), "别扯到 shell 名上：{m}");
    }

    /// ⚠️ **账号没权限** ⇒ 同样单独说（这是**账号**的问题，不是 shell 的）。
    #[test]
    fn 没权限时说的是那件事() {
        let m = shell_probe_error_msg("/bin/bash", "permission denied while trying to connect to the Docker daemon socket");
        assert!(
            m.contains("权限"),
            "应当说权限问题：{m}"
        );
        assert!(!m.contains("/bin/bash"), "别扯到 shell 名上：{m}");
    }

    /* ---------------- 阶段 120：镜像的操作 ---------------- */

    /// docker 的输出里**最后一句**才是错误（前面是进度条）。
    #[test]
    fn 报错只取最后一句() {
        let out = "The push refers to repository [docker.io/x/y]\n\
                   5a3d1f2: preparing\n\
                   denied: requested access to the resource is denied\n";
        assert_eq!(
            docker_last_line(out),
            "denied: requested access to the resource is denied"
        );
        // ⚠️ **进度是用 \r 刷的** ⇒ 只按 \n 切会把整段进度当成一句话。
        let prog = "Preparing\rDownloading 50%\rDownloading done\rmain: error: no space";
        assert_eq!(docker_last_line(prog), "main: error: no space");
        // ⚠️ **空输出** ⇒ 空字符串（别返回一堆空白）。
        assert_eq!(docker_last_line("   \n  \n"), "");
    }

    /// ⚠️ **阶段 166：Docker 29 会在真正的报错后面多打一行 `exit status 1`**
    ///   ⇒ 只取最后一行的话，用户看到的是「exit status 1」⇒ 原因被吃掉。
    #[test]
    fn docker的退出码尾巴不算原因() {
        let out = "Error response from daemon: network foo not found\nexit status 1\n";
        assert_eq!(
            docker_last_line(out),
            "Error response from daemon: network foo not found",
            "要把真正的原因挑出来"
        );
        // ⚠️ **没有那行尾巴时**照旧取最后一行。
        assert_eq!(
            docker_last_line("Error: no such image: foo\n"),
            "Error: no such image: foo"
        );
        // ⚠️ **全是尾巴**也别交白卷。
        assert_eq!(docker_last_line("exit status 1\n"), "exit status 1");
        // ⚠️ **不是数字的**不算尾巴（别把真原因误扔）。
        assert_eq!(
            docker_last_line("exit status unknown\nError: boom\n"),
            "Error: boom"
        );
    }

    /// 失败要给出**为什么**（不能只说「失败」）。
    #[test]
    fn 镜像操作失败要给原因() {
        let m = op_error_msg(
            "推送镜像",
            "denied: requested access to the resource is denied",
        );
        assert!(m.contains("推送镜像"), "要说清是哪件事：{m}");
        assert!(m.contains("denied"), "要带上 docker 说的原因：{m}");
        // ⚠️ **没有输出时**也别留个空尾巴。
        let m2 = op_error_msg("删除镜像", "");
        assert_eq!(m2, "删除镜像失败");
    }

    /// 导出命令：docker save **不会往 stdout 写** ⇒ 只能先落远程临时文件再 cat。
    #[test]
    fn 导出命令先落临时文件再cat() {
        let c = image_save_cmd("my/img:1");
        assert!(c.contains("docker save"), "应当是 docker save：{c}");
        assert!(c.contains("cat"), "要把归档 cat 出来：{c}");
        // ⚠️ **stderr 要单独收着**（混进归档里 ⇒ tar 解不开）。
        assert!(c.contains("2>"), "stderr 要单独收：{c}");
        // ⚠️ docker **不接受**符号链接 / 管道（实测 docker 29.9.3）。
        assert!(!c.contains("/dev/stdout"), "docker 不接受符号链接：{c}");
        // ⚠️ 镜像名要引起来（镜像名里有 `/` 与 `:`）。
        assert!(c.contains("'my/img:1'"), "镜像名没被引号包住：{c}");
    }

    /// ⚠️ **镜像名不是容器名**（里面有 `/`、`.`、`:`）⇒ 不能拿容器名那套
    /// 「只允许字母数字」的检查去卡 ⇒ 一律引号包住。
    #[test]
    fn 镜像命令防注入() {
        let c = image_push_cmd("a; rm -rf /");
        assert!(c.contains("'a; rm -rf /'"), "镜像名没被引号包住：{c}");
        let c2 = image_remove_cmd("a; rm -rf /");
        assert!(c2.contains("'a; rm -rf /'"), "镜像名没被引号包住：{c2}");
        let c3 = image_tag_cmd("a; rm -rf /", "b; rm -rf /");
        assert!(c3.contains("'a; rm -rf /'"), "源镜像名没被引号包住：{c3}");
        assert!(c3.contains("'b; rm -rf /'"), "目标标签没被引号包住：{c3}");
    }

    /* ---------------- 阶段 166：删卷 / 删网络 ---------------- */

    /// **默认网络认得出**（bridge / host / none 删不掉）。
    #[test]
    fn 默认网络认得出() {
        assert!(is_default_network("bridge"), "bridge 是默认网络");
        assert!(is_default_network("host"), "host 是默认网络");
        assert!(is_default_network("none"), "none 是默认网络");
        // ⚠️ **普通网络不能被误判**（用户自建的网络是可以删的）。
        assert!(!is_default_network("my-net"), "自建网络可以删");
        assert!(!is_default_network("bridge0"), "bridge0 不是默认网络");
        // ⚠️ **前后空白**也要认（远端表格里可能带空格）。
        assert!(is_default_network(" bridge "), "带空白的默认网络也要认");
    }

    /// 删卷 / 删网络的命令：**名字要引号包住**（防注入）。
    #[test]
    fn 删卷删网络命令防注入() {
        let c = volume_rm_cmd("a; rm -rf /");
        assert!(c.starts_with("docker volume rm "), "应当是 docker volume rm：{c}");
        assert!(c.contains("'a; rm -rf /'"), "卷名没被引号包住：{c}");
        let c2 = network_rm_cmd("a; rm -rf /");
        assert!(c2.starts_with("docker network rm "), "应当是 docker network rm：{c2}");
        assert!(c2.contains("'a; rm -rf /'"), "网络名没被引号包住：{c2}");
    }

    /* ---------------- 阶段 114：监控曲线 ---------------- */

    /// 采样命令：**只盯一个容器** ＋ **有看门狗**。
    #[test]
    fn 采样命令只盯一个容器() {
        let c = stats_stream_cmd("web");
        assert!(c.contains("docker stats"), "应当是 docker stats：{c}");
        assert!(c.contains("'web'"), "容器名没被引号包住：{c}");
        // ⚠️ **看门狗必须在位**（阶段 112 的教训：通道断了远端会留进程）。
        assert!(c.contains("read -r _"), "看门狗不在：{c}");
        assert!(c.contains("kill $p"), "看门狗没杀：{c}");
    }

    /// ⚠️ **容器名是远端可控的内容** ⇒ 必须引起来（防注入）。
    #[test]
    fn 采样命令防注入() {
        // ⚠️ 这里故意用一个「能拼出危险命令」的名字 ⇒ 只能作为**数据**。
        let evil = format!("a; {} {}", "rm", "-rf /");
        let c = stats_stream_cmd(&evil);
        assert!(
            c.contains(&format!("'{evil}'")),
            "容器名没被引号包住：{c}"
        );
    }

    /// docker stats 的持续模式会带 **ANSI 转义** ⇒ 要剥干净。
    #[test]
    fn ansi转义能剥干净() {
        let raw = "\u{1b}[H2.08%|0.08%|6.14kB / 126B|40.4MB / 242kB\u{1b}[K";
        assert_eq!(
            strip_ansi(raw),
            "2.08%|0.08%|6.14kB / 126B|40.4MB / 242kB"
        );
        // 光标移动 + 清行 + 清屏都要能剥掉。
        assert_eq!(strip_ansi("\u{1b}[J\u{1b}[K"), "");
        // 普通的文本不能被误伤。
        assert_eq!(strip_ansi("hello"), "hello");
    }

    /// 一行采样 ⇒ 四个指标。
    #[test]
    fn 采样行能解析() {
        let s = parse_stats_line("2.08%|0.08%|6.14kB / 126B|40.4MB / 242kB").expect("应当解析得出");
        assert!((s.cpu - 2.08).abs() < 0.001, "CPU 不对：{}", s.cpu);
        assert!((s.mem - 0.08).abs() < 0.001, "内存不对：{}", s.mem);
        assert_eq!(s.net_rx, 6140, "网络接收不对：{}", s.net_rx);
        assert_eq!(s.net_tx, 126, "网络发送不对：{}", s.net_tx);
        assert_eq!(s.blk_read, 40_400_000, "磁盘读不对：{}", s.blk_read);
        assert_eq!(s.blk_write, 242_000, "磁盘写不对：{}", s.blk_write);
    }

    /// 表头 / 空行 / 半截行 ⇒ **丢掉**（不能画成 0）。
    #[test]
    fn 认不出来的行丢掉() {
        assert!(parse_stats_line("").is_none(), "空行不该解析出来");
        assert!(parse_stats_line("   ").is_none(), "空白行不该解析出来");
        assert!(parse_stats_line("NAME|CPU").is_none(), "半截行不该解析出来");
        assert!(parse_stats_line("\u{1b}[K").is_none(), "只有转义符不该解析出来");
    }

    /// 大小单位：**SI**（1000）与**二进制**（1024）都要认。
    #[test]
    fn 大小单位两种都认() {
        assert_eq!(parse_size_bytes("0B"), Some(0));
        assert_eq!(parse_size_bytes("126B"), Some(126));
        assert_eq!(parse_size_bytes("6.14kB"), Some(6140));
        assert_eq!(parse_size_bytes("40.4MB"), Some(40_400_000));
        assert_eq!(parse_size_bytes("1.5GB"), Some(1_500_000_000));
        assert_eq!(parse_size_bytes("1KiB"), Some(1024));
        assert_eq!(parse_size_bytes("2MiB"), Some(2 * 1024 * 1024));
        assert_eq!(parse_size_bytes(""), None);
    }

    /// 累计值 ⇒ **差分**成速率（字节/秒）。
    #[test]
    fn 累计值差分成速率() {
        let a = StatsSample {
            net_rx: 1000,
            net_tx: 2000,
            blk_read: 3000,
            blk_write: 4000,
            ..Default::default()
        };
        let b = StatsSample {
            net_rx: 3000,
            net_tx: 2000,
            blk_read: 3000,
            blk_write: 6000,
            ..Default::default()
        };
        let r = rate_between(&a, &b, 2.0).expect("应当算得出速率");
        assert!((r.0 - 1000.0).abs() < 0.001, "网络接收速率不对：{}", r.0);
        assert!((r.1 - 0.0).abs() < 0.001, "网络发送速率不对：{}", r.1);
        assert!((r.2 - 0.0).abs() < 0.001, "磁盘读速率不对：{}", r.2);
        assert!((r.3 - 1000.0).abs() < 0.001, "磁盘写速率不对：{}", r.3);
    }

    /// ⚠️ **累计值变小** ⇒ 容器重启过（计数归零）⇒ 这一次**丢掉**
    ///   （否则会画出一根巨大的尖峰）。
    #[test]
    fn 容器重启后不画尖峰() {
        let a = StatsSample {
            net_rx: 5000,
            ..Default::default()
        };
        let b = StatsSample {
            net_rx: 10,
            ..Default::default()
        };
        assert!(rate_between(&a, &b, 2.0).is_none(), "不该算出速率");
    }

    /// 节流器：**每 N 秒出一个点**（docker stats 每 500ms 刷一次）。
    #[test]
    fn 采样每N秒出一个点() {
        let mut s = StatsSampler::default();
        let raw = StatsSample {
            cpu: 1.0,
            mem: 2.0,
            net_rx: 1000,
            ..Default::default()
        };
        // 第一次：出点（速率还没有 ⇒ 0）。
        let p = s.push(&raw, 0.0, 2.0).expect("第一次应当出点");
        assert!((p.cpu - 1.0).abs() < 0.001, "CPU 不对：{}", p.cpu);
        assert!((p.net_rx - 0.0).abs() < 0.001, "第一次不该有速率：{}", p.net_rx);
        // 1 秒时：**不出点**（还没到周期）。
        assert!(s.push(&raw, 1.0, 2.0).is_none(), "1 秒时不该出点");
        // 2 秒时：出点。
        //
        // ⚠️ **速率是按「上一个原始样本」差分的**（不是上一个「出点」）
        //   ⇒ 上一个原始样本在 t=1.0（net_rx=1000）⇒ 这一秒里多了 2000
        //   ⇒ 速率 = 2000 字节/秒。
        let raw2 = StatsSample {
            cpu: 3.0,
            mem: 4.0,
            net_rx: 3000,
            ..Default::default()
        };
        let p2 = s.push(&raw2, 2.0, 2.0).expect("2 秒时应当出点");
        assert!((p2.cpu - 3.0).abs() < 0.001, "CPU 不对：{}", p2.cpu);
        assert!((p2.net_rx - 2000.0).abs() < 0.001, "速率不对：{}", p2.net_rx);
    }

    /* ---------------- 阶段 115：镜像 / 卷 / 网络 ---------------- */

    #[test]
    fn 镜像命令列出五个字段() {
        let c = super::images_cmd();
        assert!(c.contains("docker images"), "应当是 docker images：{c}");
        assert!(c.contains("{{.Repository}}"), "应当带仓库：{c}");
        assert!(c.contains("{{.Tag}}"), "应当带标签：{c}");
        assert!(c.contains("{{.Size}}"), "应当带大小：{c}");
        assert!(c.contains("{{.CreatedAt}}"), "应当带创建时间：{c}");
    }

    #[test]
    fn 卷命令和网络命令对() {
        let v = super::volumes_cmd();
        assert!(v.contains("docker volume ls"), "应当是 docker volume ls：{v}");
        assert!(v.contains("{{.Name}}"), "应当带名字：{v}");
        let n = super::networks_cmd();
        assert!(n.contains("docker network ls"), "应当是 docker network ls：{n}");
        assert!(n.contains("{{.Driver}}"), "应当带驱动：{n}");
        assert!(n.contains("{{.Scope}}"), "应当带范围：{n}");
    }

    #[test]
    fn 镜像行能解析() {
        let out = "postgis/postgis|17-3.5|34548bd0e2f1|1.23GB|3 days ago\n";
        let v = super::parse_images(out);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].repository, "postgis/postgis");
        assert_eq!(v[0].tag, "17-3.5");
        assert_eq!(v[0].id, "34548bd0e2f1");
        assert_eq!(v[0].size, "1.23GB");
        assert_eq!(v[0].created, "3 days ago");
    }

    #[test]
    fn 悬空镜像也认() {
        // docker 对没有仓库/标签的镜像给 `<none>`
        let out = "<none>|<none>|abc123def456|88.8MB|2 weeks ago\n";
        let v = super::parse_images(out);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].repository, "<none>");
        assert_eq!(v[0].tag, "<none>");
    }

    #[test]
    fn 卷行和网络行能解析() {
        let v = super::parse_volumes("myproj_pgdata|local\nother|local\n");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "myproj_pgdata");
        assert_eq!(v[0].driver, "local");
        let n = super::parse_networks("bridge|bridge|local\nmyproj_default|bridge|local\n");
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].name, "bridge");
        assert_eq!(n[0].driver, "bridge");
        assert_eq!(n[0].scope, "local");
        assert_eq!(n[1].name, "myproj_default");
    }

    #[test]
    fn 坏行丢掉() {
        // docker 报错时也会往 stdout 吐东西 ⇒ 字段不够的行不能当成数据
        let v = super::parse_images("Cannot connect to the Docker daemon\n");
        assert!(v.is_empty(), "错误信息不该被当成镜像：{v:?}");
        let vols = super::parse_volumes("bad\n");
        assert!(vols.is_empty(), "字段不够的行不该被当成卷：{vols:?}");
        let nets = super::parse_networks("a|b\n");
        assert!(nets.is_empty(), "字段不够的行不该被当成网络：{nets:?}");
    }

    /* ---------------- 阶段 213：卷的项目 / 创建时间 / 大小 ---------------- */

    #[test]
    fn 卷的详情能解析() {
        // ⚠️ 真实输出长这样（`docker volume inspect --format`）：
        //   名字|创建时间|compose 项目（没有项目就是空）
        let out = "myproj_pgdata|2026-05-25T10:11:12.131415+08:00|myproj\nplain|2026-01-02T03:04:05Z|\n";
        let m = super::parse_volume_details(out);
        assert_eq!(m.len(), 2);
        assert_eq!(
            m.get("myproj_pgdata").map(|x| x.1.clone()),
            Some("myproj".to_string()),
            "compose 项目名取得到"
        );
        assert_eq!(
            m.get("plain").map(|x| x.1.clone()),
            Some(String::new()),
            "不在 compose 里 ⇒ 项目是空"
        );
    }

    #[test]
    fn 卷详情里的报错行丢掉() {
        // ⚠️ 命令里带了 `2>&1` ⇒ stderr 的报错会混进来 ⇒ 那些行没有
        //   分隔符 ⇒ 必须丢掉（不然会造出一个假卷）。
        let out = "Error: No such volume: gone\nok|2026-05-25T10:11:12Z|proj\n";
        let m = super::parse_volume_details(out);
        assert_eq!(m.len(), 1, "只该认得 ok 那个卷：{m:?}");
        assert!(m.contains_key("ok"));
    }

    #[test]
    fn 卷的大小与使用情况能解析() {
        // ⚠️ 这是 `docker system df -v` 的**真格式**（卷段在最后）。
        let out = "Images space usage:\nREPOSITORY   TAG   IMAGE ID   SIZE\nfoo   latest   abc   1GB\n\nLocal Volumes space usage:\n\nVOLUME NAME   LINKS   SIZE\nmyvol   1   516.5MB\nlonely   0   48.88MB\n";
        let m = super::parse_volume_usage(out);
        assert_eq!(m.len(), 2, "只该认卷段那两行：{m:?}");
        let u = m.get("myvol").expect("myvol");
        assert_eq!(u.size, "516.5MB");
        assert_eq!(u.links, 1, "有一个容器用着");
        let u = m.get("lonely").expect("lonely");
        assert_eq!(u.links, 0, "没有容器用着 ⇒ 可回收");
    }

    #[test]
    fn 卷的创建时间排成Davish的样子() {
        assert_eq!(super::format_volume_created("2026-05-25T10:11:12Z"), "2026/5/25");
        assert_eq!(
            super::format_volume_created("2026-11-15T22:41:52+08:00"),
            "2026/11/15"
        );
        assert_eq!(super::format_volume_created(""), "");
        assert_eq!(super::format_volume_created("看不懂"), "看不懂", "认不出就原样还回去");
    }

    #[test]
    fn 匿名卷认得出() {
        // ⚠️ 匿名卷的名字是 **64 位十六进制**（docker 自己起的）。
        let anon = "3e5d7419836cca16c016c9360bdfb927d106545786b1c05cf209e775a6492e33";
        assert!(super::is_anonymous_volume(anon));
        assert!(!super::is_anonymous_volume("myproj_pgdata"));
        assert!(!super::is_anonymous_volume(&anon[..63]), "少一位就不算");
    }

    #[test]
    fn 卷详情命令用模板不用json() {
        let cmd = super::volume_details_cmd(&["a".to_string(), "b".to_string()]);
        assert!(cmd.contains("docker volume inspect"), "{cmd}");
        assert!(cmd.contains("{{.CreatedAt}}"), "要拿创建时间：{cmd}");
        assert!(
            cmd.contains("com.docker.compose.project"),
            "要拿 compose 项目：{cmd}"
        );
        assert!(!cmd.contains("--format json"), "仓库里没有 serde_json ⇒ 不用 json");
        assert!(cmd.contains("'a' 'b'"), "卷名要被引号包住：{cmd}");
    }

    /* ---------------- 阶段 210：镜像的层 ---------------- */

    #[test]
    fn 镜像层命令走docker_history() {
        let c = super::image_history_cmd("postgres:16-alpine");
        assert!(c.contains("docker history"), "应当是 docker history：{c}");
        assert!(c.contains("{{.CreatedBy}}"), "应当取指令：{c}");
        assert!(c.contains("{{.Size}}"), "应当取大小：{c}");
        assert!(c.contains("postgres:16-alpine"), "应当带上镜像名：{c}");
    }

    #[test]
    fn 镜像层能解析() {
        // ⚠️ **真 docker history 的格式**（实测）：
        //   ID|CreatedSince|CreatedBy|Size|Comment
        let out = "e40951803054|2 weeks ago|CMD [\"rustfs\"]|0B|buildkit.dockerfile.v0\n\
                   <missing>|2 weeks ago|USER rustfs|1.2MB|buildkit.dockerfile.v0\n";
        let v = super::parse_image_layers(out);
        assert_eq!(v.len(), 2, "应当有两层：{v:?}");
        assert_eq!(v[0].index, 0, "层号 0 是最新的那一层");
        assert_eq!(v[0].command, "CMD [\"rustfs\"]");
        assert_eq!(v[0].size, "0B");
        assert_eq!(v[1].index, 1);
        assert_eq!(v[1].command, "USER rustfs");
        assert_eq!(v[1].size, "1.2MB");
    }

    #[test]
    fn 镜像层里含竖线的指令不会拆错() {
        // ⚠️ **`CreatedBy` 里可能有 `|`**（如 `ENV A=b|c`）⇒ 从前往后切
        //   会把这一层拆成两截 ⇒ 必须**从后往前**数 4 段。
        let out = "abc|2 weeks ago|ENV FOO=a|b|0B|buildkit\n";
        let v = super::parse_image_layers(out);
        assert_eq!(v.len(), 1, "应当只有一层：{v:?}");
        assert_eq!(v[0].command, "ENV FOO=a|b", "指令不能被竖线切错");
        assert_eq!(v[0].size, "0B");
    }

    #[test]
    fn 镜像层的坏行丢掉() {
        let v = super::parse_image_layers("Error response from daemon: No such image\n");
        assert!(v.is_empty(), "错误信息不该被当成层：{v:?}");
        let v2 = super::parse_image_layers("a|b|c\n");
        assert!(v2.is_empty(), "字段不够的行不该被当成层：{v2:?}");
    }

    /// **大小条按「最大层」算比例**（阶段 210）。
    ///
    /// ⚠️ **为什么钉这条**：条子的**分母**是实现细节 ⇒ 一旦改成「以总量为
    ///   分母」，小层（`0B` / `1.2MB`）就全变成 0 ⇒ 用户看不出「哪层大」。
    #[test]
    fn 镜像层大小条按最大层算比例() {
        let layers = vec![
            super::ImageLayer {
                index: 0,
                command: "CMD".into(),
                size: "0B".into(),
            },
            super::ImageLayer {
                index: 1,
                command: "RUN".into(),
                size: "100MB".into(),
            },
            super::ImageLayer {
                index: 2,
                command: "COPY".into(),
                size: "50MB".into(),
            },
        ];
        let p = super::layer_bar_percents(&layers);
        assert_eq!(p, vec![0, 100, 50], "最大层占满、其余按比例：{p:?}");
    }

    /// **全是 0B 的镜像** ⇒ 条子不能算出怪值（阶段 210）。
    #[test]
    fn 镜像层全是零大小时条子是零() {
        let layers = vec![super::ImageLayer {
            index: 0,
            command: "FROM".into(),
            size: "0B".into(),
        }];
        assert_eq!(super::layer_bar_percents(&layers), vec![0]);
    }

    /// **卷的挂载点**：问 docker 要路径（阶段 210）。
    #[test]
    fn 卷挂载点命令走volume_inspect() {
        let c = super::volume_mountpoint_cmd("pp_data");
        assert!(c.contains("docker volume inspect"), "应当走 docker volume inspect：{c}");
        assert!(c.contains(".Mountpoint"), "应当取 Mountpoint：{c}");
        assert!(c.contains("'pp_data'"), "卷名要引号包住：{c}");
    }

    /// **挂载点的解析**：只认绝对路径（错误信息要挡掉）。
    #[test]
    fn 卷挂载点能解析() {
        let v = super::parse_volume_mountpoint("/var/lib/docker/volumes/pp_data/_data\n");
        assert_eq!(
            v.as_deref(),
            Some("/var/lib/docker/volumes/pp_data/_data")
        );
        // ⚠️ **docker 的错误信息不能被当成路径**。
        assert!(super::parse_volume_mountpoint("Error: no such volume: pp_data\n").is_none());
        assert!(super::parse_volume_mountpoint("").is_none());
    }

    /// **卷名要防注入**（阶段 210）。
    #[test]
    fn 卷名防注入() {
        let c = super::volume_mountpoint_cmd("a'; touch /tmp/pwned; echo '");
        let expect = "'a'\\''; touch /tmp/pwned; echo '\\''";
        assert!(c.contains(expect), "卷名没转义：{c}");
    }

    /// **列卷里的文件**：**起临时容器**读（宿主机上的挂载点是 root 专属）。
    #[test]
    fn 列卷内容走临时容器() {
        let c = super::volume_ls_cmd("pp_data", "alpine:latest");
        assert!(c.contains("docker run"), "应当起临时容器：{c}");
        assert!(c.contains("--rm"), "读完要自动删掉：{c}");
        assert!(c.contains("--user 0"), "要以容器里的 root 读：{c}");
        assert!(c.contains("-v 'pp_data:/v'"), "卷要挂进去：{c}");
        assert!(c.contains("--entrypoint /bin/sh"), "要覆盖镜像自己的入口：{c}");
        assert!(c.contains("ls -lA /v"), "要列目录：{c}");
    }

    /// **卷名 / 镜像名要防注入**（阶段 210）。
    #[test]
    fn 列卷内容的参数防注入() {
        let c = super::volume_ls_cmd("a'; touch /tmp/pwned; echo '", "img:1");
        assert!(
            c.contains("'a'\\''; touch /tmp/pwned; echo '\\''"),
            "卷名没转义：{c}"
        );
        assert!(c.contains("'img:1'"), "镜像名要引号包住：{c}");
    }


    /* ---------------- 阶段 116：容器内文件浏览 ---------------- */

    #[test]
    fn 列目录命令走docker_exec() {
        let c = super::list_dir_cmd("web", "/etc");
        assert!(c.contains("docker exec"), "应当走 docker exec：{c}");
        assert!(c.contains("ls -lA"), "应当是 ls -lA：{c}");
        assert!(c.contains("'/etc'"), "路径要引号包住：{c}");
    }

    #[test]
    fn 容器名与路径都防注入() {
        // ⚠️ 名字带引号/分号 ⇒ 必须被引号包住 ⇒ 不能拼成命令
        let c = super::list_dir_cmd("a'; touch /tmp/pwned; echo '", "/tmp/x");
        let expect = "'a'\\''; touch /tmp/pwned; echo '\\''";
        assert!(c.contains(expect), "容器名没转义：{c}");
        assert!(c.contains("'/tmp/x'"), "路径没转义：{c}");
    }

    #[test]
    fn ls输出能解析() {
        let out = "total 8\n\
-rw-r--r-- 1 root root  1234 Nov 15 19:33 config.yaml\n\
drwxr-xr-x 2 root root  4096 Nov 15 19:30 conf.d\n";
        let v = super::parse_ls(out);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "config.yaml");
        assert_eq!(v[0].size, 1234);
        assert_eq!(v[0].kind, super::FileKind::File);
        assert_eq!(v[0].perms, "-rw-r--r--");
        assert_eq!(v[1].name, "conf.d");
        assert_eq!(v[1].kind, super::FileKind::Dir);
    }

    #[test]
    fn 文件名里有空格也不怕() {
        let out = "-rw-r--r-- 1 root root   42 Nov 15 19:33 my notes.txt\n";
        let v = super::parse_ls(out);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "my notes.txt");
    }

    #[test]
    fn 符号链接只取名字() {
        let out = "lrwxrwxrwx 1 root root    7 Nov 15 19:33 link.txt -> /etc/real.txt\n";
        let v = super::parse_ls(out);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "link.txt");
        assert_eq!(v[0].kind, super::FileKind::Link);
    }

    /// **修改时间要能从 `ls -l` 里刨出来**（用户 2026-11-27：「容器文件管理中
    /// 没有显示修改时间」）。
    ///
    /// ⚠️ **两种日期格式都要认**：
    /// - 近半年的文件：`Nov 15 19:33`（**月 日 时:分**，没有年份）；
    /// - 更早的文件：`Nov 15  2024`（**月 日 年**）。
    #[test]
    fn 修改时间能解析出来() {
        use chrono::{Datelike, TimeZone, Timelike};
        let out = "total 8\n\
-rw-r--r-- 1 root root  1234 Nov 15 19:33 config.yaml\n\
drwxr-xr-x 2 root root  4096 Nov 15  2024 conf.d\n";
        let v = super::parse_ls(out);
        assert_eq!(v.len(), 2);
        assert!(v[0].mtime > 0, "近半年的文件没解析出修改时间：{:?}", v[0]);
        assert!(v[1].mtime > 0, "更早的文件没解析出修改时间：{:?}", v[1]);
        // ⚠️ **两个日期不一样** ⇒ 不能都退化成同一个值（比如 0）。
        assert_ne!(v[0].mtime, v[1].mtime, "两个文件的修改时间不该一样");
        // 「时:分」那个 ⇒ 换算回来应该是 19:33 那一刻。
        let ts = v[0].mtime;
        let dt = chrono::Local.timestamp_opt(ts, 0).unwrap();
        assert_eq!(dt.hour(), 19, "小时没对上");
        assert_eq!(dt.minute(), 33, "分钟没对上");
        assert_eq!(dt.month(), 11, "月份没对上");
        assert_eq!(dt.day(), 15, "日期没对上");
    }

    /// **符号链接的「指向」要留着**（用户 2026-11-27：「最好能显示符号链接
    /// 指向的文件」）。
    ///
    /// ⚠️ **名字与指向要分开**：`link.txt -> /etc/real.txt` ⇒ 名字是
    ///   `link.txt`，指向是 `/etc/real.txt`。
    #[test]
    fn 符号链接的指向也解析出来() {
        let out = "lrwxrwxrwx 1 root root    7 Nov 15 19:33 link.txt -> /etc/real.txt\n";
        let v = super::parse_ls(out);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "link.txt");
        assert_eq!(
            v[0].link_target.as_deref(),
            Some("/etc/real.txt"),
            "符号链接的指向没解析出来：{:?}",
            v[0]
        );
        // ⚠️ **普通文件没有指向**（不能是 Some("")）。
        let out2 = "-rw-r--r-- 1 root root  1234 Nov 15 19:33 config.yaml\n";
        let v2 = super::parse_ls(out2);
        assert_eq!(v2[0].link_target, None, "普通文件不该有指向");
    }

    /// **`ls -l` 的日期三段 ⇒ 时间戳**（**纯函数**）。
    #[test]
    fn ls日期能换算成时间戳() {
        use chrono::{Datelike, TimeZone, Timelike};
        // 「月 日 年」⇒ 时间取 00:00。
        let ts = super::ls_date_to_ts("Nov", "15", "2024").expect("老格式该认");
        let dt = chrono::Local.timestamp_opt(ts, 0).unwrap();
        assert_eq!(dt.year(), 2024);
        assert_eq!(dt.month(), 11);
        assert_eq!(dt.day(), 15);
        assert_eq!(dt.hour(), 0);

        // 「月 日 时:分」⇒ 年份取**今年**。
        let ts2 = super::ls_date_to_ts("Nov", "15", "19:33").expect("新格式该认");
        let dt2 = chrono::Local.timestamp_opt(ts2, 0).unwrap();
        assert_eq!(dt2.year(), chrono::Local::now().year());
        assert_eq!(dt2.hour(), 19);
        assert_eq!(dt2.minute(), 33);

        // ⚠️ **月份缩写带点**（有些实现是 `Nov.`）⇒ 只看前三个字母。
        assert!(super::ls_date_to_ts("Nov.", "15", "2024").is_some());
        // ⚠️ **认数字月份**。
        assert!(super::ls_date_to_ts("11", "15", "2024").is_some());
        // ⚠️ **垃圾输入 ⇒ None**（不能瞎猜一个时间）。
        assert!(super::ls_date_to_ts("Xxx", "15", "2024").is_none());
        assert!(super::ls_date_to_ts("Nov", "99", "2024").is_none());
        assert!(super::ls_date_to_ts("Nov", "15", "不是时间").is_none());
    }

    #[test]
    fn 错误信息不当文件() {
        // docker 的错误信息混在 stdout 里 ⇒ 不能当数据
        let v = super::parse_ls("Error: No such container: web\n");
        assert!(v.is_empty(), "错误信息不该被当成文件：{v:?}");
        let v2 = super::parse_ls("total 0\n");
        assert!(v2.is_empty(), "表头不该被当成文件：{v2:?}");
    }

    /// ⚠️ **阶段 159：空目录是成功，不是失败**。
    ///
    /// 这是用户 2026-11-24 报的「双击文件夹 ⇒ 路径名在地址栏累积、进不去
    /// 文件夹」的**根因**：`ls -lA` 在空目录里只输出 `total 0` ⇒ 解析出 0 行
    /// ⇒ 以前判成失败 ⇒ 表格停在父目录、路径栏却前进 ⇒ 用户在旧表格上
    /// 再点一行 ⇒ 又拼一层。
    #[test]
    fn 空目录是成功不是失败() {
        let r = super::ls_files(0, "total 0\n");
        assert!(r.is_ok(), "空目录不该判成失败：{r:?}");
        assert!(r.unwrap().is_empty(), "空目录就该是 0 个条目");
    }

    #[test]
    fn 命令失败才算失败() {
        // 目录不存在 ⇒ `ls` 退出码非 0 ⇒ 报错（这是**真的**失败）。
        let r = super::ls_files(2, "ls: cannot access '/nope': No such file or directory\n");
        assert!(r.is_err(), "进不去的目录该报错");
        // 容器没跑 ⇒ docker exec 退出码非 0 ⇒ 报错。
        let r2 = super::ls_files(1, "Error response from daemon: container is not running\n");
        assert!(r2.is_err(), "容器没跑该报错");
    }

    /// ⚠️ **阶段 159：名字只取最后一段**（basename）。
    ///
    /// 有的 `ls` 实现给的是**完整路径** ⇒ 名称列会出现 "/media/proc" 这种
    /// 东西 ⇒ 双击时它又被拼到当前目录后面 ⇒ **路径越拼越长**。
    #[test]
    fn 名字只取最后一段() {
        let out = "drwxr-xr-x 2 root root 4096 Nov 15 19:30 /media/proc\n";
        let v = super::parse_ls(out);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "proc", "名字列只该放文件名");
    }

    #[test]
    fn 文件类型有中文名() {
        assert_eq!(super::FileKind::Dir.label(), "目录");
        assert_eq!(super::FileKind::File.label(), "文件");
        assert_eq!(super::FileKind::Link.label(), "链接");
    }

    #[test]
    fn 路径拼接不丢分隔符() {
        let f = super::ContainerFile {
            name: "a.txt".into(),
            ..Default::default()
        };
        assert_eq!(f.join("/etc"), "/etc/a.txt");
        assert_eq!(f.join("/etc/"), "/etc/a.txt");
    }

    #[test]
    fn 上传走cp归档流目标是目录() {
        // ⚠️ **`docker cp -` 的目标必须是目录**（文件名由 tar 决定）。
        let u = super::cp_upload_cmd("web", "/tmp/dir");
        assert!(u.starts_with("docker cp - "), "上传应当走 docker cp：{u}");
        assert!(
            u.contains("'web:/tmp/dir/'"),
            "目标应当是「容器:目录/」（整段一个词）：{u}"
        );
    }

    #[test]
    fn 下载走cp归档流且隔离stderr() {
        // ⚠️ **stderr 必须隔离**（`2>/dev/null`）⇒ 报错不会混进归档流
        //   （混进去 ⇒ 本地 tar 解不开 ⇒ 下载白费）。
        let d = super::cp_download_cmd("web", "/etc/conf.d");
        assert!(d.contains("docker cp "), "下载应当走 docker cp：{d}");
        assert!(
            d.contains("'web:/etc/conf.d'"),
            "路径没写对（应当整段一个词）：{d}"
        );
        assert!(d.contains(" - "), "应当输出到 stdout：{d}");
        assert!(d.contains("2>/dev/null"), "stderr 必须隔离：{d}");
    }

    /// ⚠️ **详情列必须翻成中文**（UI 审查 D14）：项目规矩是用户可见文案
    ///   全中文 ⇒ 不能把 docker 的原文摆到界面上。
    #[test]
    fn 状态原文翻成中文() {
        let up = super::status_detail_zh("Up 13 hours (healthy)");
        assert!(!up.contains("Up"), "不该还留着英文原文：{up}");
        assert!(!up.contains("healthy"), "健康状态也该翻：{up}");
        assert!(up.contains("小时"), "时长要翻成中文：{up}");

        let exited = super::status_detail_zh("Exited (2) 4 days ago");
        assert!(exited.contains('2'), "退出码要留着：{exited}");
        assert!(!exited.contains("Exited"), "不该还留着英文原文：{exited}");
        assert!(exited.contains("天"), "天数要翻成中文：{exited}");

        let created = super::status_detail_zh("Created");
        assert!(!created.contains("Created"), "单词状态也要翻：{created}");
    }

    /// ⚠️ **认不出来就原样给**（别吞信息）。
    #[test]
    fn 认不出来的状态原样给() {
        assert_eq!(super::status_detail_zh(""), "—");
        assert_eq!(super::status_detail_zh("Weird State"), "Weird State");
    }

    #[test]
    fn 下载上传命令防注入() {
        // ⚠️ **容器名与路径都来自界面**（路径栏是用户能改的）⇒ 必须转义。
        let d = super::cp_download_cmd("a'; touch /tmp/pwned; echo '", "/tmp/x");
        assert!(
            d.contains("'a'\\''; touch /tmp/pwned; echo '\\'':/tmp/x'"),
            "容器名没转义（应当整段一个词）：{d}"
        );
        let u = super::cp_upload_cmd("web", "/tmp/a b.txt");
        assert!(
            u.contains("'web:/tmp/a b.txt/'"),
            "路径没转义（应当整段一个词）：{u}"
        );
    }


}
