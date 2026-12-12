# Vespera

轻量、高性能的服务器探针面板，用 Rust 编写，设计上参考 [Komari](https://github.com/komari-monitor/komari)。被控端见 [Vespera-Agent](https://github.com/CIXMEDTECH/Vespera-Agent)。

> 当前为 **beta** 版本（`0.1.0-beta.8.4`），接口和数据结构可能还会调整。

## 特性

- **实时监控**：CPU、内存、Swap、磁盘、网络速率与流量、负载、TCP/UDP 连接数、进程数、运行时间。默认每秒刷新。
- **历史图表**：保留 1 分钟、15 分钟、1 小时三档降采样数据，可查看实时、1h、6h、24h、7d、30d 的数据。
- **SSH 登录监控**：Agent 读取 journald 或 auth.log，**登录成功立即上报并推送通知**；失败尝试按分钟汇总，用来发现暴力破解。
- **延迟监测**：支持 ICMP、TCP、HTTP 三种探测。探测由各 Agent 在本地调度，面板只在任务变更时下发任务列表。图表显示当前延迟、平均延迟和丢包，可以勾选补齐断点和平滑。添加任务时可以先让选中的 Agent 测一次，立即看到结果（需要 Agent beta.4 或更新版本）。
- **延迟总览**：`/latency` 页面按“节点 × 任务”显示当前延迟，用颜色标出高延迟和丢包的线路，点击格子查看图表。
- **即时延迟测试**：添加延迟任务时可以先测一次，结果逐条返回。节点详情页的延迟区和卡片图表弹窗里也能一键测试该节点的所有任务，只显示任务名和结果，不暴露探测目标。管理员始终可用；在“设置 → 站点 → 访客”打开后访客也能用，同一节点 10 秒内只探测一次，每个 IP 每分钟最多 6 次。
- **告警通知**：节点离线/恢复、负载警告、延迟/丢包告警、到期提醒、流量超额、SSH 登录、SSH 暴力破解、后台登录，以及流量日报/周报/月报。可推送到 Telegram、Bark、Webhook 或 SMTP 邮件，消息模板可以自定义。
- **离线根因判断**：离线告警发出前，最多 3 个在线节点会用 ICMP 和 TCP（默认 22 端口，可在规则里改）探测离线节点，结果写进通知，帮助区分 Agent 故障和机器或网络故障。结论只作参考，防火墙拦截时也会显示连不上。自定义模板需要加上 `{diagnosis}` 变量。
- **负载警告**：作为一种事件规则在“通知 → 事件规则”里管理。CPU、内存、磁盘、Swap、负载或带宽在一段时间（1 分钟到 24 小时）内有一定比例超过阈值时才通知，偶发尖峰不会误报；回落后可发送恢复通知。
- **延迟/丢包告警**：绑定一个延迟任务，延迟或丢包在一段时间（1 到 60 分钟）内超过阈值时通知，回落后可发送恢复通知。
- **维护窗口**：在“通知 → 维护窗口”为节点设置一段时间，期间不发送离线、负载和延迟告警。SSH、后台登录、流量和到期告警不受影响；窗口结束后节点仍离线会补发告警。
- **插件与插件市场**：在“插件 → 插件市场”里一键安装和升级插件，也可以上传 zip 插件包。插件能做定时任务、响应节点事件、发送通知、提供自己的接口和后台页面（见 [插件开发](docs/PLUGIN.md)）。每个插件运行在独立的沙箱虚拟机里，只能使用清单里声明并经你批准的权限；升级后申请了更多权限的插件会被停用，直到重新批准。市场目录在 [Vespera-Plugin-Market](https://github.com/CIXMEDTECH/Vespera-Plugin-Market)，安装包在安装前按目录里的 SHA-256 校验。
- **流量报告**（插件）：日报、周报（可选星期几）和月报定时发送，也可以在后台预览并立即发送。见 [Plugin-Traffic-Report](https://github.com/CIXMEDTECH/Plugin-Traffic-Report)。
- **静音**：仪表盘“最近告警”里每条关于节点的通知旁有一个小按钮，可以把这台服务器的通知静音 1 小时到永久。被静音的通知不再发送，但仍然记录在列表里；已静音的节点显示在卡片顶部，点一下解除。SSH 登录通知不受静音影响。
- **状态图片**（插件）：把节点的实时状态做成图片——小徽章、单节点卡片和全部节点的状态看板，可以是 SVG、PNG、JPEG，或者嵌入后自己不停刷新的 MJPEG 实时流，贴到 README、论坛签名或网站里。见 [Plugin-Status-Image](https://github.com/CIXMEDTECH/Plugin-Status-Image)。
- **续费日历**（插件）：按月查看各节点的续费和到期日期、当月支出与月均支出，也可以生成订阅地址，把这些日期加到自己的日历应用里。见 [Plugin-Billing-Calendar](https://github.com/CIXMEDTECH/Plugin-Billing-Calendar)。
- **按服务器启用**：每条通知规则和延迟监测任务都可以选择作用于哪些服务器，支持搜索、按分组筛选、全选、全不选和反选；勾选“新添加的服务器自动启用”后，之后添加的服务器自动生效，取消勾选的服务器保持排除。
- **仪表盘**：后台首页汇总在线情况、资源总量、24 小时全站带宽与流量排行、CPU/内存/磁盘排行、延迟稳定性与丢包、离线和即将到期的节点、最近告警。
- **Agent 自动更新**：面板每小时检查一次 GitHub Releases，发现新版本后推送给各 Agent（默认开启，也可以在后台手动升级）。Agent 校验 SHA256 后替换自身并重启。
- **GeoIP**：使用离线数据库，可选 DB-IP（默认）、MaxMind GeoLite2 或 IPinfo Lite，自动下载、每月更新。节点显示国旗，SSH 和后台登录的来源 IP 显示归属地。ip-api.com、geojs.io 没有可下载的数据库，只能作为在线服务选用，只有选了它们才会把 IP 发给第三方。设置页可以手动输入 IP 测试查询结果。
- **主题与前台自定义**：内置三款主题：默认、iOS 6 拟物风格和 Aurora 玻璃拟态（含节点地球与公告），也可以上传 zip 主题包替换前台页面（见 [主题开发](docs/THEME.md)）。每个主题的设置从“外观 → 主题”里主题卡片上的齿轮进入：内置主题共用默认布局、概览项和节点卡片设置，第三方主题按自己声明的配置项（可分组）渲染。站点图标、主题色、默认配色模式、背景图、字体、圆角和 `<head>`/`<body>` 代码对所有主题生效，在“外观 → 全局主题设置”里修改；访客可见字段（价格、流量、IP）在“系统 → 站点”里设置。还可以开启“私有站点”，整站需要登录才能访问，并可生成带有效期的临时分享链接给访客。
- **备份与恢复**：在“系统 → 备份与恢复”下载包含设置、节点、规则、账户、主题和站点图标的备份（可选包含 SQLite 监控数据），上传备份即可恢复。
- **流量与计费**：流量直接取自系统网卡计数器，默认不重置，与 `ip -s link` 看到的数值一致；可以按节点设置每月某日或每 N 天重置、重启后继续累计（持久化）、手动重置和按服务商数值校准，支持 5 种计算方式。可记录价格、计费周期、到期时间和自动续期。
- **公开访问**：首页无需登录即可访问，单个节点可设为隐藏；SSH 记录只有管理员能看到，IP 默认也只对管理员可见。
- **状态页**：类似 Uptime Kuma，选择节点后发布到自定义路径（如 `/status`），展示在线状态、24 小时/30 天/90 天可用率、90 天每日状态条、当前延迟和最近故障，可以建多个。状态页对所有人公开，私有站点也一样，隐藏节点被选中后也会显示；不展示 IP、配置和探测目标。可用率从升级到 beta.6 开始累计，离线超过 60 秒才记为故障，维护窗口内的离线不计入。
- **安全**：密码用 argon2id 存储；支持 TOTP 两步验证和 Passkey 登录；登录失败会限流；有审计日志；跨站请求会被拦截。
- **登录会话**：在“安全 → 登录会话”设置保持时长和最大会话数，可以注销单个会话或其他所有会话；被注销的会话最多 30 秒内停止接收实时数据。
- **完全非公开**：在“设置 → 站点 → 访问”打开私有站点后，还可以开启完全非公开。非管理员只能看到不带站点信息的登录页，状态页返回 404，分享链接失效；关闭后恢复。登录页、内置的 JS/CSS、`/api/health` 和 Agent 连接不受影响。
- **部署简单**：单个静态二进制，前端已内嵌，Docker 镜像约 10 MB。首次登录后有设置向导，可以选择监控数据库和数据保留时间。
- **存储分离**：用户、节点、规则等元信息固定存放在本地 SQLite；监控数据可以选内置 SQLite 或 PostgreSQL，并能在设置里在线迁移。接入 PostgreSQL 时，面板可以从表单生成连接串、生成 Docker 部署配置并一键建库，见 [数据库](docs/DATABASE.md)。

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
    image: ghcr.io/cixmedtech/vespera:latest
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

打开 `http://<服务器IP>:25880`，用日志里的账号密码登录。首次登录会进入设置向导：修改密码、选择监控数据存放在哪里、设置数据保留时间和站点信息。完成后在 **管理 → 节点** 里添加服务器。添加后点击“安装 Agent”，复制命令到被控服务器上以 root 运行即可。

### 镜像标签

| 标签 | 含义 |
|---|---|
| `latest` | 最新发布的版本（每次合并到 main 就是一次发布），包括 beta、rc 和正式版。推荐使用 |
| `0.1.0-beta.8.4` | 固定到某个具体版本，每次发版都会有 |
| `beta` | 与 `latest` 相同，保留给已经在用它的安装 |
| `rc` | 最新的 rc 或正式版（发布 rc 后才有） |
| `0.1` | 0.1.x 的最新正式版（第一个正式版发布后才有） |
| `edge` | edge 分支的最新构建，包含尚未发布的改动，可能不稳定 |
| `sha-<commit>` | edge 分支上某次提交的构建 |

镜像同时提供 `linux/amd64` 和 `linux/arm64` 两种架构。

### 环境变量

| 变量 | 默认值 | 说明 |
|---|---|---|
| `VESPERA_LISTEN` | `0.0.0.0:25880` | 监听地址 |
| `VESPERA_DATA_DIR` | `/data` | 数据目录。元信息库 `vespera.db` 和默认的监控库 `metrics.db` 都在这里 |
| `VESPERA_DATABASE_URL` | 无 | 监控数据库地址，例如 `postgres://user:pass@host:5432/vespera`。设置后会覆盖向导和设置页里的选择，并在界面上锁定为只读 |
| `VESPERA_ADMIN_USERNAME` | `admin` | 首次启动时创建的管理员用户名 |
| `VESPERA_ADMIN_PASSWORD` | 随机 | 首次启动时的管理员密码，不设置则随机生成并打印到日志 |
| `VESPERA_ADMIN_PATH` | 无 | 后台所在的路径，例如 `console` 表示 `/console`。设置后优先于后台“系统 → 站点”里的设置，可用来找回忘记的路径 |
| `VESPERA_LOG` | `info` | 日志级别，例如 `debug` 或 `vespera=debug` |
| `TZ` | UTC | 按天统计流量和告警消息里显示时间所用的时区，例如 `Asia/Shanghai` |

### 命令行

```bash
docker exec vespera vespera reset-password            # 重置管理员密码，新密码会打印出来
docker exec vespera vespera reset-password --password 'new-pass'
docker exec vespera vespera disable2fa                # 忘记两步验证时关闭它
docker exec vespera vespera admin-path                # 查看后台路径
docker exec vespera vespera admin-path --reset        # 改回 /admin（重启后生效）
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

面板只信任来自内网或本机地址的 `X-Real-IP` / `X-Forwarded-For`。在 **设置 → 系统 → 站点 → 面板地址** 里填好对外访问的 URL，生成的 Agent 安装命令就会使用这个地址。

## Passkey 登录

在“安全 → 账户”添加 Passkey 后，登录页可以用指纹、面容或安全密钥直接登录，不需要用户名、密码和两步验证码（Passkey 强制设备验证，本身已是双因素）。

- 必须通过 HTTPS 域名访问面板，`localhost` 除外。用 `http://IP:端口` 访问时不可用。
- 反向代理要保留原始域名：转发 `Host`，或设置 `X-Forwarded-Host`。
- Passkey 绑定添加时使用的域名，换域名后需要重新添加；密码登录不受影响。
- 添加 Passkey 需要输入当前密码。

## SSH 登录监控

- Agent 有 systemd 时读取 journald（匹配 `sshd`、`sshd-session`、`sshd-auth`，兼容 OpenSSH 9.8 以后的版本），没有 systemd 时读取 `/var/log/auth.log`、`/var/log/secure` 或 `/var/log/messages`。
- 登录成功的事件会先写入 Agent 本地的持久队列，等面板确认收到后才删除。断线或重启后会补发，面板会按序号去重，因此不会漏报也不会重复。
- 失败尝试不逐条上报，而是每分钟汇总一次，包含失败次数和来源 IP 的 Top 10。
- 告警规则“SSH 登录”可以配置可信 IP 或 CIDR，来自这些地址的登录不发通知。

## Agent 自动更新

- **版本检查**：面板每小时请求一次 `api.github.com/repos/CIXMEDTECH/Vespera-Agent/releases`，按渠道挑选最新版本。`beta` 渠道包含预发布版本，`stable` 渠道只看正式版。
- **推送升级**：开启自动更新时，面板会把升级指令推送给版本较旧的 Agent；也可以在节点列表里点“升级”或“全部升级”。
- **加速下载**：二进制下载会走“设置 → 系统 → Agent → 下载加速前缀”。校验和优先直接从 GitHub 获取，因此加速镜像无法同时篡改二进制和校验和。
- **Agent 端**：Agent 校验 SHA256 后原子替换自身，并用原来的参数重新启动。启动时加上 `--disable-auto-update`，Agent 就会拒绝面板的升级指令。
- **beta.1 的旧安装**：beta.1 的 systemd 服务把安装目录设成了只读，没法自我升级。重新运行一次安装命令即可，节点 Token 和配置会保留。

## GeoIP

在“设置 → 系统 → GeoIP”选择数据源，所有离线库都保存在 `data/geoip/`，每 30 天自动更新，前台页脚按各自许可显示署名。

| 数据源 | 类型 | 说明 |
|---|---|---|
| [DB-IP](https://db-ip.com) Lite（默认） | 离线 | 国家库，无需注册，CC BY 4.0 |
| [MaxMind](https://www.maxmind.com) GeoLite2 | 离线 | 国家库。默认从 GitHub 上的 Loyalsoldier/geoip 镜像下载，不需要账户；填写 MaxMind 账户 ID 和 License Key 后改从官方下载 |
| [IPinfo](https://ipinfo.io) Lite | 离线 | 国家和 ASN 库，需要在 ipinfo.io 免费注册获取 Token；下载成功前先使用 DB-IP |
| ip-api.com、geojs.io | 在线 | 这两家不提供可下载的数据库，每个被查询的 IP 都会发给它们，结果在本地缓存 7 天；默认在出结果之前和查询失败时回退到 DB-IP |

- **自定义数据库**：把任意国家 mmdb 文件（MaxMind 或 IPinfo 格式）放到 `data/geoip/custom.mmdb`，面板会优先使用它。
- **关闭**：同一页面可以关闭这项功能。
- **测试**：页面底部可以输入任意 IP，查看所选数据源返回的国家、ASN 和原始记录。离线库查的是已加载的文件；在线服务直接请求，未保存的配置也能测试。

## 数据存储

面板使用两个数据库：

- **元信息库**：用户、会话、Passkey、节点、延迟任务、通知渠道、告警规则、状态页、维护窗口、节点故障记录、设置和审计日志。固定为数据目录下的 SQLite 文件 `vespera.db`。
- **监控库**：分钟/小时聚合指标、延迟记录、每日流量和 SSH 记录。默认是数据目录下的 `metrics.db`，也可以选 PostgreSQL。

在 **设置 → 系统 → 数据库** 里可以查看两个库的大小和各表行数，把监控库迁移到 PostgreSQL 或 SQLite，并查看迁移记录。接入 PostgreSQL 的三种方式（表单生成连接串、Docker 一键部署、直接粘贴）、常见错误和旧版本升级说明见 [docs/DATABASE.md](docs/DATABASE.md)。

## 流量统计

- **数据来源**：Agent 读取系统网卡计数器（`/proc/net/dev`，默认排除 `lo`、`docker`、`veth` 等虚拟网卡，可以用安装参数 `--nic-include` / `--nic-exclude` 调整）。安装 Agent 之前、本次开机以来的流量也会计入。
- **默认不重置**：显示值与系统计数一致，服务器重启后系统计数归零，显示值也随之归零。
- **持久化**：在节点的“流量”设置里开启“重启后继续累计”，重启后数值接着累加，面板重启也不会丢失。
- **重置周期**：可以设为每月某日或每 N 天；也可以随时手动重置，或者按服务商后台的数值校准当前周期。
- 每日流量单独记录，用于流量日报/周报/月报和历史图表，不受重置影响。

**从 beta.3 升级**：所有节点改为“不重置”，升级后的第一次上报会以系统网卡计数作为起点。需要按月重置的节点请在节点设置里重新选择。

## 插件移出面板（beta.8.4）

流量报告、续费日历和状态图片不再随面板附带，各自成为独立仓库，通过插件市场安装和更新。

- **已经在用的不受影响**：升级后第一次启动时，数据目录 `plugins/` 里原来的文件会被当作普通插件接管，开着的保持开启（按它们现在申请的权限自动批准），设置和保存的数据都保留。以后在“插件 → 插件市场”里升级。
- **文件不在了的**（例如换了数据目录）：插件列表里会显示“未安装”，设置和数据仍保留，点“安装”从市场装回来即可，之后需要重新启用。
- **新部署**：不再自带任何插件，需要的话从插件市场安装。
- **从 beta.7.1 之前升级**：原“通知 → 流量报告”里的规则仍会迁移成流量报告插件的配置，但插件本身需要从市场安装并启用。webhook 收到的 `event` 仍是 `traffic_report`。
- **无法访问 GitHub**：在“系统 → Agent”里设置下载加速前缀，插件市场的目录和安装包都会在直连失败时改走它；也可以在同一页把插件市场地址换成自建的目录，或者直接上传插件 zip。

## 从 beta.7.1 升级

升级前请先在“系统 → 备份与恢复”下载一份备份。本次升级会修改数据库结构，其中流量报告的迁移不能自动回退。

- **流量报告成为插件**：原来“通知 → 流量报告”里的每条规则，会在第一次启动时自动变成插件“流量报告”的一份报告（beta.8.4 起需要从插件市场安装这个插件），周期、发送时间、节点、渠道、自定义正文和“已发送到哪一期”的记录都会保留，不会重发也不会漏发。之后在“插件 → 流量报告”的设置里修改，预览和立即发送在该插件的页面里。webhook 收到的 `event` 仍是 `traffic_report`。如果降级回旧版本，这些规则不会自动回来；原规则保存在元信息库 `settings` 表的 `legacy:traffic_report_rules` 键里，可以据此手动重建。
- **插件**：新增“插件”菜单，见 [插件开发](docs/PLUGIN.md)。备份会包含已安装的插件。
- **后台路径可以修改**：在“系统 → 站点 → 访问控制”里设置。修改后 `/admin` 的表现与任何不存在的页面相同，前台页面和公开接口都不会透露新路径。忘记路径时用环境变量 `VESPERA_ADMIN_PATH` 或 `vespera admin-path --reset` 找回。这只能避开扫描器，登录接口本身仍然存在，真正起保护作用的是密码和两步验证。
- **通知记录与静音**：每条通知现在都会记录下来。仪表盘“最近告警”里关于节点的通知旁有静音按钮，可选时长；SSH 登录通知不受静音影响。
- **默认主题的背景与主题色**：页面背景不再是纯白或纯黑，默认带一点主题色。浅色和深色模式可以分别设置背景色和主题色（外观 → 全局主题设置）；后台侧栏底部的水滴按钮可以从一组颜色里直接选主题色，对所有访问者生效。原来设置的主题色会同时用于两种模式。第三方主题读取 `--accent` 的方式不变，新增的变量见 [主题开发](docs/THEME.md)。
- **配色模式**：顶栏的配色按钮在“跟随设备、浅色、深色”之间切换；跟随设备时，系统切换白天/黑夜会立即生效。
- **延迟总览页已移除**：首页右上角的“延迟”入口和 `/latency` 页面不再提供，节点卡片上的延迟图表和延迟测试不变。
- **版本与更新提示**：后台左上角显示版本和构建号。面板每小时向 GitHub 查询一次自己的新版本，有更新时在版本号旁提示，可以在“系统 → 站点”里关闭。
- **访问者 IP 信息**：在“外观 → 主题 → 默认主题设置”里打开后，首页左下角会显示访问者自己的 IP、地区和网络（ASN），点击地址可以打码，也可以收起。网络信息来自本地数据库，打开后自动下载。默认关闭。
- **性能分析**：“系统 → 性能分析”显示面板进程的内存、任务、队列、数据库连接和各插件占用的内存。
- **通知渠道并发发送**：一条通知发往多个渠道时不再逐个等待。

## 从 beta.5.2 升级

- **数据保留改版**：监控数据改为「指标桶 + 各指标日桶」两层（系统 → 数据库 → 高级设置）。1 分钟、5 分钟、1 小时桶的保留时间分别以分钟、分钟、小时为单位，全局生效，延迟探测记录跟 1 分钟桶一致；每个指标（CPU、内存、网络、Ping 延迟等）再单独设置日桶保留天数，0 表示不再持久化该指标，可以批量修改。原来的预设、15 分钟档和各档开关已移除。
- **升级迁移**：已有的小时数据和日数据会转换成各指标的日桶，15 分钟数据会被清除；原来的保留天数会换算成新设置（例如分钟级 2 天 → 1 分钟桶 2880 分钟，小时级 400 天 → 1 小时桶 9600 小时、各指标日桶 400 天），不会丢失历史。
- **排序**：取消了主页卡片的长按拖动；节点排序在后台「节点」页面用每行左侧的把手拖动。

## 从 beta.5.1 升级

- **数据保留**：监控数据新增“每 5 分钟”和“每天”两档，延迟新增“15 分钟平均”，除每分钟数据和每次探测外每一档都可以单独关闭（保留 0 天）。图表按时间范围自动选用仍覆盖该范围的最粗一档。升级后新档位从升级时刻开始积累。
- **首页卡片**：趋势折线可以选择显示 CPU、内存、磁盘、网络或负载，也可以关闭（外观 → 主题 → 默认主题设置）。管理员在前台长按卡片可以拖动排序，顺序保存到后台节点排序。

## 从 beta.5 升级

- **外观菜单**：侧栏“外观”下改为“主题”和“全局主题设置”两项，不再单独列出当前主题的设置页，各主题的设置从主题卡片上的齿轮进入。站点图标、主题色和自定义代码从“系统 → 站点”移到“全局主题设置”。
- **负载警告**：并入“通知 → 事件规则”，已有规则不受影响；旧链接 `/admin/notify/load` 会跳转到事件规则页。
- **内置主题名**：`ios6` 和 `aurora` 成为内置主题，已上传的同名主题包需要改 `short` 后重新上传。

## 从 beta.4 升级

- **后台菜单调整**：后台首页改为仪表盘，节点管理移到 `/admin/nodes`。通知拆分为通知渠道、事件规则、负载警告、流量报告和 SSH 登录五个页面，旧链接 `/admin/alerts` 会自动跳转。原来的“首页显示”改为“外观 → 内置主题设置”，主题色、站点图标、自定义代码和访客可见字段移到“系统 → 站点”。
- **服务器选择**：规则和延迟任务开启“全部节点”时，`node_ids` 现在表示被排除的节点。升级时会清空这类规则里旧的 `node_ids`，覆盖范围与升级前一致。
- **负载警告**：判定方式从“窗口平均值超过阈值”改为“窗口内超过阈值的时间达到一定比例”（默认 80%），时长上限从 10 分钟放宽到 24 小时。已有规则会按 80% 比例判定，如需更敏感可以在编辑时调低比例。

## 备份与恢复

- 备份文件是一个 zip，包含 `manifest.json`、元信息库快照 `vespera.db`、`themes/` 和 `branding/`；监控库为数据目录内的 SQLite 时可以勾选一并备份为 `metrics.db`。监控库在 PostgreSQL 时请用 `pg_dump` 自行备份。
- 恢复时面板先校验备份（格式、SQLite 文件头、版本不高于当前面板），解压到 `restore-pending/`，然后退出进程（退出码 75）。下次启动时在打开数据库之前完成替换，被替换的文件保存在 `pre-restore-<时间>/`。
- 因此面板需要由 Docker（`restart: unless-stopped`）或 systemd（`Restart=always`）等进程守护运行，恢复后才能自动重启。
- 恢复会替换账户，浏览器里的登录状态可能失效，需要重新登录。

## 数据保留

保留时间可以在设置向导或 **设置 → 系统 → 数据库** 里修改，有“轻量 / 标准 / 长期”三个预设，也可以逐项自定义。下表是“标准”预设，也是默认值：

| 数据 | 保留时长 |
|---|---|
| 原始实时样本 | 只在内存中保留 10 分钟 |
| 1 分钟聚合 | 2 天 |
| 15 分钟聚合 | 31 天 |
| 1 小时聚合 | 400 天 |
| 延迟原始记录 / 小时聚合 | 7 天 / 400 天 |
| SSH 登录记录和失败统计 | 180 天 |
| 每日流量 | 800 天 |
| 审计日志 | 180 天 |

查看较长时间范围时，如果更细的精度已经过期，图表会自动改用更粗的精度。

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

# 发版：在 edge 上改好 Cargo.toml 和 web/package.json 的版本号，把 edge 合并到 main 即可自动发版；也可以手动打 tag 推送
bash scripts/release.sh
```

也可以在 GitHub Actions 里手动运行 “Docker image” 工作流并勾选 `release`，效果相同。

第三方素材：国旗图标来自 [country-flag-icons](https://gitlab.com/catamphetamine/country-flag-icons)（MIT，许可证随构建产物附在 `flags/LICENSE.txt`），操作系统图标来自 [Simple Icons](https://simpleicons.org)（CC0）。

目录结构：

```
crates/vespera-proto    Agent 与面板之间的协议（Agent 仓库里有一份同步副本）
crates/vespera-server   面板：axum + sqlx(Any) + 内嵌前端
crates/vespera-bench    Agent 模拟器
web/                    React + Vite + Tailwind + uPlot
docs/THEME.md           主题开发文档
docs/PLUGIN.md          插件开发文档
docs/DATABASE.md        数据库与 PostgreSQL 接入
examples/theme-minimal  最小示例主题
examples/plugin-hello   最小示例插件
```

相关仓库：

| 仓库 | 说明 |
|---|---|
| [Vespera-Agent](https://github.com/CIXMEDTECH/Vespera-Agent) | 被控端 |
| [Vespera-Plugin-Market](https://github.com/CIXMEDTECH/Vespera-Plugin-Market) | 插件市场目录 |
| [Plugin-Traffic-Report](https://github.com/CIXMEDTECH/Plugin-Traffic-Report) | 流量报告插件 |
| [Plugin-Billing-Calendar](https://github.com/CIXMEDTECH/Plugin-Billing-Calendar) | 续费日历插件 |
| [Plugin-Status-Image](https://github.com/CIXMEDTECH/Plugin-Status-Image) | 状态图片插件 |

冒烟测试会从这三个插件仓库打包并通过一个本地插件市场安装它们，默认在本仓库的上一级目录里找，可以用 `PLUGINS_DIR` 指定。

## 版本与发布

版本号写在 `Cargo.toml` 的 `[workspace.package] version` 里，遵循 SemVer，当前为 `0.1.0-beta.8.4`。

分支约定：新代码都提交到 `edge` 分支，每次推送都会构建 `edge` 和 `sha-<commit>` 镜像；`main` 只通过从 edge 发起的 Pull Request 更新，每次合并就是一次发布。

1. 在 edge 上同时修改 `Cargo.toml` 和 `web/package.json` 里的版本号。
2. 发起 edge → main 的 Pull Request。CI 会检查两处版本号一致，并且这个版本还没有 `v<版本号>` 标签。
3. 合并后，Docker 工作流会自动打 `v<版本号>` 标签、构建双架构镜像，推送 `<版本号>` 和 `latest` 等标签到 GHCR，并创建 Release。版本号带 `-beta`、`-rc` 后缀的标记为预发布。如果合并时版本号没变，工作流不会发布任何镜像。
4. 也可以手动打标签推送（`bash scripts/release.sh`），或者在 Actions 里对 main 手动运行 “Docker image” 并勾选 `release`。

镜像标签的规则见上面的“镜像标签”一节，具体计算在 `scripts/channel-tags.py` 里。

修改 `crates/vespera-proto` 后，需要在 Agent 仓库运行 `scripts/sync-proto.sh` 同步。协议的兼容规则写在 `vespera-proto/src/lib.rs` 开头，要点如下：

- **已有结构体不再改动**，连追加字段也不行，因为旧版程序会解析失败。
- **新数据一律通过新增的消息类型传输。**
- **先协商再发送**：双方通过 `Features` 声明各自支持的能力，确认对方支持后才发送新消息。
- **升级顺序**：先升级面板，再升级 Agent。
