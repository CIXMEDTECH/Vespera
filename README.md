# Vespera

轻量、高性能的服务器探针面板，用 Rust 编写，设计上参考 [Komari](https://github.com/komari-monitor/komari)。被控端见 [Vespera-Agent](https://github.com/cidmex/Vespera-Agent)。

> 当前为 **beta** 版本（`0.1.0-beta.1`），接口和数据结构可能还会调整。

## 特性

- **实时监控**：CPU、内存、Swap、磁盘、网络速率与流量、负载、TCP/UDP 连接数、进程数、运行时间。默认每秒刷新。
- **历史图表**：保留 1 分钟、15 分钟、1 小时三档降采样数据，可查看实时、1h、6h、24h、7d、30d 的数据。
- **SSH 登录监控**：Agent 读取 journald 或 auth.log，**登录成功立即上报并推送通知**；失败尝试按分钟汇总，用来发现暴力破解。
- **延迟监测**：支持 ICMP、TCP、HTTP 三种探测。探测由各 Agent 在本地调度，面板只在任务变更时下发任务列表。
- **告警通知**：节点离线/恢复、负载阈值、到期提醒、流量超额、SSH 登录、SSH 暴力破解。可推送到 Telegram、Webhook 或 SMTP 邮件，消息模板可以自定义。
- **流量与计费**：按月统计流量，支持自定义重置日和 5 种计算方式；可记录价格、计费周期、到期时间和自动续期。
- **公开状态页**：首页无需登录即可访问，单个节点可设为隐藏；IP 和 SSH 记录只有管理员能看到。
- **安全**：密码用 argon2id 存储；支持 TOTP 两步验证；登录失败会限流；有审计日志；跨站请求会被拦截。
- **部署简单**：单个静态二进制，前端已内嵌，Docker 镜像约 10 MB。默认使用 SQLite，也可以切换到 PostgreSQL。

### 性能设计

- Agent 和面板之间使用 WebSocket 加 MessagePack 二进制帧，一条实时上报约 100 字节。
- 实时数据只放在内存里。数据库只写入分钟级聚合，由后台写入线程批量提交。
- 推送给浏览器的数据每秒只序列化一次，所有连接共享这份结果。
- 本地压测：500 个节点每秒上报，面板 CPU 占用约为单核的 2%，内存约 90 MB。

## 快速开始（Docker Compose）

```yaml
# docker-compose.yml
services:
  vespera:
    image: ghcr.io/cidmex/vespera:beta
    container_name: vespera
    restart: unless-stopped
    ports:
      - "25880:25880"
    volumes:
      - ./data:/data
```

```bash
docker compose up -d
docker compose logs vespera | grep -A3 "admin account"   # 查看首次生成的管理员密码
```

打开 `http://<服务器IP>:25880`，用日志里的账号密码登录，然后在 **管理 → 节点** 里添加服务器。添加后点击“安装 Agent”，复制命令到被控服务器上以 root 运行即可。

### 镜像标签

| 标签 | 含义 |
|---|---|
| `beta` | 最新的 beta 版本 |
| `0.1.0-beta.1` | 固定到某个具体版本 |
| `latest` | 最新正式版（第一个正式版发布后才有） |
| `edge` | main 分支的最新构建 |

镜像同时提供 `linux/amd64` 和 `linux/arm64` 两种架构。

### 环境变量

| 变量 | 默认值 | 说明 |
|---|---|---|
| `VESPERA_LISTEN` | `0.0.0.0:25880` | 监听地址 |
| `VESPERA_DATA_DIR` | `/data` | 数据目录，SQLite 数据库存放在这里 |
| `VESPERA_DATABASE_URL` | SQLite | 使用 PostgreSQL 时填 `postgres://user:pass@host:5432/vespera` |
| `VESPERA_ADMIN_USERNAME` | `admin` | 首次启动时创建的管理员用户名 |
| `VESPERA_ADMIN_PASSWORD` | 随机 | 首次启动时的管理员密码，不设置则随机生成并打印到日志 |
| `VESPERA_LOG` | `info` | 日志级别，例如 `debug` 或 `vespera=debug` |
| `TZ` | UTC | 按天统计流量和告警消息里显示时间所用的时区，例如 `Asia/Shanghai` |

### 命令行

```bash
docker exec vespera vespera reset-password            # 重置管理员密码，新密码会打印出来
docker exec vespera vespera reset-password --password 'new-pass'
docker exec vespera vespera disable2fa                # 忘记两步验证时关闭它
```

## 反向代理

Agent 和浏览器都通过 WebSocket 连接面板（`/api/agent/ws`、`/api/ws`），所以反向代理需要支持 Upgrade。

**Nginx**

```nginx
location / {
    proxy_pass http://127.0.0.1:25880;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_read_timeout 120s;
}
```

**Caddy**

```
status.example.com {
    reverse_proxy 127.0.0.1:25880
}
```

面板只信任来自内网或本机地址的 `X-Real-IP` / `X-Forwarded-For`。在 **设置 → 面板地址** 里填好对外访问的 URL，生成的 Agent 安装命令就会使用这个地址。

## SSH 登录监控

- Agent 有 systemd 时读取 journald（匹配 `sshd`、`sshd-session`、`sshd-auth`，兼容 OpenSSH 9.8 以后的版本），没有 systemd 时读取 `/var/log/auth.log`、`/var/log/secure` 或 `/var/log/messages`。
- 登录成功的事件会先写入 Agent 本地的持久队列，等面板确认收到后才删除。断线或重启后会补发，面板会按序号去重，因此不会漏报也不会重复。
- 失败尝试不逐条上报，而是每分钟汇总一次，包含失败次数和来源 IP 的 Top 10。
- 告警规则“SSH 登录”可以配置可信 IP 或 CIDR，来自这些地址的登录不发通知。

## 数据保留

| 数据 | 保留时长 |
|---|---|
| 原始实时样本 | 只在内存中保留 10 分钟 |
| 1 分钟聚合 | 2 天 |
| 15 分钟聚合 | 31 天 |
| 1 小时聚合 | 400 天 |
| 延迟原始记录 / 小时聚合 | 7 天 / 400 天 |
| SSH 登录记录 / 失败统计 | 180 天 / 90 天 |

## 开发

```bash
# 前端
cd web && npm install && npm run dev        # http://localhost:5173，/api 代理到 25880

# 后端（另开一个终端；debug 构建会在运行时从 web/dist 读取前端）
cd web && npm run build && cd ..
cargo run -p vespera-server

# 模拟 Agent 压测
cargo run -p vespera-bench --release -- -e ws://127.0.0.1:25880 --tokens <token1>,<token2> --interval 1

# 冒烟测试（设置 VESPERA_DATABASE_URL 可以测试 PostgreSQL）
cargo build --workspace && bash scripts/smoke.sh
```

目录结构：

```
crates/vespera-proto    Agent 与面板之间的协议（Agent 仓库里有一份同步副本）
crates/vespera-server   面板：axum + sqlx(Any) + 内嵌前端
crates/vespera-bench    Agent 模拟器
web/                    React + Vite + Tailwind + uPlot
```

## 版本与发布

版本号写在 `Cargo.toml` 的 `[workspace.package] version` 里，遵循 SemVer，当前为 `0.1.0-beta.1`。

1. 修改 `Cargo.toml` 里的版本号并提交。
2. 打标签并推送：`git tag v0.1.0-beta.1 && git push origin v0.1.0-beta.1`。
3. GitHub Actions 会校验标签与 `Cargo.toml` 的版本号是否一致，构建双架构镜像推送到 GHCR，并创建 Release。版本号带 `-beta`、`-rc` 等后缀的会标记为预发布。

修改 `crates/vespera-proto` 后，需要在 Agent 仓库运行 `scripts/sync-proto.sh` 同步。不兼容的协议改动必须提升 `PROTO_VERSION`。
