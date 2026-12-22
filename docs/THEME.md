# 主题开发

Vespera 的公开页面可以换成自定义主题。主题就是一个静态网页应用（HTML/JS/CSS，用不用框架都可以），打包成 zip 后，在 **管理 → 主题** 里上传、启用。

`/admin` 和 `/login` 始终使用内置界面，主题只替换其他公开页面。

> ⚠️ 主题和管理后台同源。管理员访问前台时，主题脚本可以带着管理员身份调用后台接口，所以只安装你信任的主题。

完整示例见 [`examples/theme-minimal`](../examples/theme-minimal)，打包方式：

```bash
cd examples/theme-minimal && zip -r ../minimal.zip . && cd -
```

## 包结构

```
vespera-theme.json   必需，主题清单
index.html           必需，入口；所有未命中文件的路径都会回退到它（SPA）
...                  其余静态文件，按原路径提供，例如 /app.js、/assets/x.css
```

- zip 外面可以套一层目录，面板会自动去掉。
- 限制：解压后总大小不超过 50 MB，最多 2000 个文件，路径不能跳出主题目录。
- 主题里没有的文件会回退到内置界面的同名文件，例如 `/favicon.svg`。

面板会往主题的 `index.html` 里注入以下内容，与内置界面一致（来自后台“外观 → 全局主题设置”）：

- 站点标题，写入 `<title>`
- 站点描述 `<meta>`
- `<meta name="vespera-color-mode">`：访客没有自行选择时的默认配色模式，`auto`、`light` 或 `dark`
- 全局样式变量（只在设置了对应项时出现）：

  | 变量 | 说明 |
  |---|---|
  | `--accent`、`--accent-fg` | 主题色，以及主题色上的文字颜色。浅色与深色模式可以分别设置：浅色的写在 `:root:not(.dark)` 上，深色的写在 `:root.dark` 上 |
  | `--vespera-bg-color` | 页面背景色，同样按模式分别注入 |
  | `--vespera-accent-light`、`--vespera-accent-dark` | 两个模式的主题色，始终在 `:root` 上。不用 `.dark` 类切换配色的主题读这两个 |
  | `--vespera-bg-color-light`、`--vespera-bg-color-dark` | 两个模式的背景色，同上 |
  | `--vespera-font` | 字体族 |
  | `--vespera-radius-scale` | 圆角倍数：`0`、`0.5`、`1.5`（默认不注入，即 `1`） |
  | `--vespera-bg-light`、`--vespera-bg-dark` | 背景图，形如 `url("…")` |
  | `--vespera-bg-blur` | 背景模糊半径，如 `8px` |
  | `--vespera-bg-overlay` | 背景遮暗程度，`0`–`0.9` |

- 自定义 `<head>` 和 `<body>` 代码

## vespera-theme.json

```json
{
  "name": "Minimal",
  "short": "minimal",
  "version": "1.0.0",
  "author": "you",
  "description": "一句话介绍",
  "preview": "preview.svg",
  "menu_name": { "zh": "Minimal 主题设置", "en": "Minimal settings" },
  "configuration": [
    { "type": "title", "name": "外观" },
    { "key": "title", "type": "string", "name": { "zh": "页面标题", "en": "Page title" }, "default": "", "help": "留空则使用站点名称" },
    { "key": "accent", "type": "color", "name": "强调色", "default": "#e0a030" },
    { "type": "title", "name": "布局" },
    { "key": "compact", "type": "switch", "name": "紧凑模式", "default": false },
    { "key": "columns", "type": "number", "name": "列数", "default": 3 },
    { "key": "notice", "type": "textarea", "name": "公告", "default": "" },
    { "key": "sort", "type": "select", "name": "排序", "default": "weight",
      "options": [{ "value": "weight", "label": "后台顺序" }, "name"] }
  ]
}
```

| 字段 | 说明 |
|---|---|
| `short` | 唯一 ID，1–32 个字符，只能用 `a-z0-9-_`，不能使用内置主题的名字 `default`、`ios6`、`aurora` |
| `preview` | 可选，主题内预览图的路径，显示在后台的主题卡片上 |
| `menu_name` | 可选，主题设置页的标题，默认是「<主题名> 设置」 |
| `configuration` | 可选，后台会按这里的定义渲染主题设置页。`type` 可以是 `string`、`number`、`switch`、`select`、`textarea`、`color`，或者 `title`（分组标题，其后的配置项归入该组；多于一组时显示为标签页，`title` 不需要 `key`） |

`name`、`help` 和 `menu_name` 既可以是字符串，也可以是 `{ "zh": "…", "en": "…" }` 这样按语言区分的对象，后台会按界面语言显示。

主题有配置项时，主题卡片上会出现齿轮按钮，进入它的设置页（`/admin/themes/<short>/settings`），未启用的主题同样可以提前配置。

再次上传 `short` 相同的主题包，就是升级：旧文件会被替换，已保存的配置会保留。

## 可用接口

以下接口都不需要登录；开启“私有站点”后，未登录访问会返回 `401`。

| 接口 | 说明 |
|---|---|
| `GET /api/public/info` | 站点信息，包括 `site_name`、`site_description`、`private_site`、`show_billing`、`show_traffic`、`default_view`、`logo_version`、`geoip_attribution`、`geoip_credits`（需要署名的 IP 数据源，`[{name, url}]`）、`home_cards`、`offline_position`、`card_ping_chart`、`card_metrics`（内置主题节点卡片显示的项目）、`theme`，以及全局主题设置里的 `color_mode`、`bg_light`、`bg_dark`、`bg_blur`、`bg_overlay` |
| `GET /api/public/theme` | 当前主题的 `short`、`version`，以及合并了默认值之后的 `config` |
| `GET /api/public/nodes` | 节点列表：名称、分组、标签、系统信息、`region`（国家代码）、计费和流量字段（受设置控制，可能不返回）、`ipv4`/`ipv6`（仅在开启“访客可见 IP”时返回） |
| `GET /api/public/nodes/{uuid}/metrics?range=live\|1h\|6h\|24h\|7d\|30d\|1y` | 历史数据，列式格式：`ts[]`、`cpu[]`、`mem[]`、`net_rx[]` 等 |
| `GET /api/public/nodes/{uuid}/ping?range=1h\|6h\|24h\|7d\|30d\|1y` | 延迟数据：`tasks[]`、`ts[]`、`series[task_id].avg/loss`，以及 `latest[task_id]`（最后一次探测的 `ts` 和 `rtt_ms`，`rtt_ms` 为 `null` 表示丢包；面板重启后尚未收到探测的任务没有这一项） |
| `GET /api/public/ping-overview` | 延迟总览：`tasks[]`，以及 `nodes[]`（`uuid`、`name`、`region`、`online`、`cells[task_id]`，含 `latest`、24 小时 `avg_ms` 和 `loss`） |
| `GET /logo` | 站点图标；没有上传时返回默认图标 |
| `WS /api/ws` | 实时数据推送，见下文 |

### 状态图片

内置插件“状态图片”提供可以直接嵌入的图片，不需要登录。每个地址都可以换扩展名：`.svg`（矢量）、`.png`、`.jpg`，或 `.mjpeg`（实时流，嵌入后自己不停刷新）。

| 地址 | 说明 |
|---|---|
| `GET /api/plugin/status-image/badge/node/<节点 uuid>.svg` | 节点徽章：在线状态，`?metric=uptime` 为 30 天可用率 |
| `GET /api/plugin/status-image/badge/page/<slug>.svg` | 状态页徽章：整体状态或平均可用率 |
| `GET /api/plugin/status-image/card/<节点 uuid>.svg` | 节点卡片：名称、状态和用量 |
| `GET /api/plugin/status-image/board.svg` | 状态看板：所有可见节点，`?group=` 只显示某个分组 |

通用参数：`lang=zh` 用中文，`theme=dark` 深色（卡片和看板），`label=` 自定义徽章左侧文字；`.png`、`.jpg`、`.mjpeg` 还可以加 `scale=2` 输出两倍大小的高清图；`.mjpeg` 用 `interval=` 指定刷新秒数（不短于插件设置里的最短间隔，默认 2 秒）。

隐藏节点不会出现在任何图片里，私有站点没有图片；插件被停用时这些地址返回 404。GitHub 等会缓存外链图片的网站显示不了实时流，在那里请用 `.svg` 或 `.png`。如果面板在 nginx 之类的反向代理后面，实时流需要关闭代理缓冲（面板已经在响应里带了 `X-Accel-Buffering: no`，nginx 会照办）。

### 访客信息

内置主题设置里打开“在首页显示访问者的 IP 信息”后，`/api/public/info` 的 `visitor_info` 为 `true`，主题可以请求 `GET /api/public/visitor` 拿到当前访客自己的地址：

```json
{ "ip": "203.0.113.7", "country": "JP", "country_name": "Japan", "region": "Tokyo", "city": "Tokyo", "asn": "AS2497", "org": "IIJ" }
```

- 查不到的字段是 `null`。`asn` 和 `org` 来自本地的 DB-IP ASN Lite 数据库；`region` 和 `city` 只有在线 GeoIP 服务提供。
- 状态码：功能关闭时 `404`，私有站点的未登录访客 `401`，同一地址请求过于频繁（每分钟 20 次）时 `429`。
- 响应带 `Cache-Control: private, no-store`。面板不保存访客地址，主题也不应该把它发往别处。
- 建议像内置界面一样默认打码（如 `203.0.**.**`），由访客自己点开，并允许收起。

## 实时数据 `/api/ws`

连接建立后，服务端先推一帧全量数据（`full: true`），之后每秒推一次增量，只包含有变化的节点：

```json
{
  "type": "live",
  "full": false,
  "ts": 1792585600000,
  "meta": 12,
  "nodes": {
    "<uuid>": {
      "online": true,
      "since": 1792580000,
      "r": {
        "cpu": 12.5, "mem": 123, "mem_total": 456, "swap": 0, "swap_total": 0,
        "disk": 1, "disk_total": 2, "rx": 1000, "tx": 2000, "rx_total": 1, "tx_total": 2,
        "load": [0.1, 0.2, 0.3], "tcp": 10, "udp": 2, "procs": 100, "uptime": 3600
      },
      "cycle_rx": 1, "cycle_tx": 2, "period_at": 1700000000
    }
  }
}
```

- 网络速率 `rx`、`tx` 的单位是字节/秒。
- `cycle_rx`、`cycle_tx` 是当前统计周期的流量，`period_at` 是周期开始的时间（Unix 秒）；关闭“访客可见流量”后这三个字段都不会出现。节点默认不重置流量，此时周期从本次开机算起；开启持久化后，从面板第一次收到上报时的那次开机算起。节点的重置方式见 `/api/public/nodes` 里的 `traffic_reset`（`none`、`monthly`、`days`）。
- `rx_total`、`tx_total` 是系统网卡计数器的原始值，服务器重启后归零。
- `meta` 一变化，说明节点资料（名称、排序、系统信息等）有更新，应重新请求 `/api/public/nodes`。
- 节点离线时没有 `r` 字段。
- 每次连接的第一帧里，在线节点还带有 `history`：最近最多 60 个采样（每秒最多一个，旧的在前，最后一个就是当前的 `r`），可以直接画出趋势线，不必等数据慢慢积累。字段是等长的数组 `cpu`、`mem`、`disk`（百分比）、`load`（1 分钟负载）、`rx`、`tx`（字节/秒）。之后的帧不再带这个字段。采样保存在面板内存里，面板重启后重新积累。
