# 插件开发

插件用来给 Vespera 增加功能：定时任务、对节点事件作出反应、发送通知、提供自己的接口和后台页面。插件是一个 zip 包，里面有一份清单 `vespera-plugin.json` 和一个 JavaScript 脚本。在 **插件 → 插件市场** 里安装，或在 **插件 → 已安装** 里上传 zip，然后审批、启用。

面板本身不再附带插件。官方插件各有自己的仓库，是最完整的参考，也都带有测试、可复现的打包脚本和发布工作流：

| 仓库 | 演示了什么 |
|---|---|
| [Plugin-Traffic-Report](https://github.com/CIXMEDTECH/Plugin-Traffic-Report) | 定时任务与发送通知 |
| [Plugin-Billing-Calendar](https://github.com/CIXMEDTECH/Plugin-Billing-Calendar) | 后台页面与带密钥的公开地址 |
| [Plugin-Status-Image](https://github.com/CIXMEDTECH/Plugin-Status-Image) | 公开的图片地址、PNG/JPEG 与实时流、自带字体 |

最小的示例见 [`examples/plugin-hello`](../examples/plugin-hello)，打包方式：

```bash
cd examples/plugin-hello && zip -r ../hello.zip . && cd -
```

> ⚠️ 每个插件运行在面板进程内一个独立的 JavaScript 虚拟机（QuickJS）里，只能通过下文的接口与面板打交道，而且只能使用清单里声明、并由管理员批准的权限。它没有文件系统、不能启动进程、不能访问面板的会话。但被批准的权限是真实生效的：能发通知的插件确实会发通知。只安装你信任的插件。

## 包结构

```
vespera-plugin.json   必需，插件清单
main.js               必需，脚本（文件名可以用清单的 entry 改）
ui/…                  可选，插件自己的后台页面和它们用到的静态文件
fonts/…               可选，.ttf / .otf / .ttc 字体，面板把插件的 SVG 转成图片时使用
```

- zip 外面可以套一层目录，面板会自动去掉。
- 限制：解压后总大小不超过 10 MB，最多 500 个文件，路径不能跳出插件目录。
- 脚本只有一个文件，不支持 `import` 或 `require` 其他文件；需要依赖时请用 esbuild 之类的工具打包成单个文件。
- 升级就是再上传一次：代码整体替换，配置和插件保存的数据保留。

## vespera-plugin.json

```json
{
  "id": "hello",
  "name": { "zh": "示例插件", "en": "Hello plugin" },
  "description": { "zh": "一句话介绍", "en": "One line about it" },
  "author": "you",
  "version": "1.0.0",
  "url": "https://example.com/hello",
  "icon": "hand",
  "vespera": ">=0.1.0-beta.8",
  "entry": "main.js",
  "permissions": ["nodes", "events", "routes", "routes:public"],
  "http": ["api.example.com", "*.example.org"],
  "public_routes": ["/ping"],
  "limits": { "memory_mb": 64, "timeout_ms": 5000 },
  "configuration": [
    { "key": "greeting", "type": "string", "name": { "zh": "问候语", "en": "Greeting" }, "default": "Hello" }
  ],
  "pages": [{ "file": "ui/index.html", "title": { "zh": "示例页面", "en": "Hello" }, "icon": "hand" }]
}
```

| 字段 | 说明 |
|---|---|
| `id` | 必需。1–32 位小写字母、数字、`-`、`_`，同时是接口路径的一部分。不能是 `market` |
| `name`、`description` | `name` 必需。字符串，或按语言给出的对象（`zh`、`en`） |
| `author`、`version`、`url` | 显示在插件列表里 |
| `icon` | 图标名：`bell`、`bar-chart`、`file`、`globe`、`hand`、`mail`、`send`、`server`、`settings`、`shield`、`wrench`，其他值显示为拼图块 |
| `vespera` | 需要的最低面板版本，如 `>=0.1.0-beta.8`。版本不够时拒绝安装 |
| `entry` | 脚本文件名，默认 `main.js` |
| `permissions` | 需要的权限，见下表 |
| `http` | `http.fetch` 可以访问的主机：完整主机名，或 `*.example.org` 表示其子域名。需要 `http` 权限 |
| `public_routes` | 任何人都能访问的路由路径；`/open/*` 表示该前缀下的全部路径。需要 `routes:public` 权限 |
| `limits` | `memory_mb`（默认 64，最大 256）和 `timeout_ms`（默认 5000，范围 100–30000） |
| `configuration` | 配置项，在后台生成设置表单，见“配置项” |
| `pages` | 后台页面，必须是 `ui/` 下的 `.html` 文件。声明了页面的插件会自动获得 `routes` 权限 |

## 权限

不需要任何权限就能使用的：日志、读取自己的配置、自己的键值存储、定时器和 cron、当前时间、站点信息。其余每项都要在清单里声明：

| 权限 | 允许做什么 |
|---|---|
| `nodes` | 读取节点列表、实时状态和流量统计（`nodes.list`、`nodes.live`、`traffic.between`） |
| `nodes:ip` | 节点列表里附带 IP 地址 |
| `nodes:billing` | 节点列表里附带价格、货币、计费周期和是否自动续费 |
| `events` | 收到 `node.online`、`node.offline` 和非安全类的 `alert` 事件 |
| `events:security` | 收到 `ssh.login`、`ssh.failures`、`admin.login` 以及安全类的 `alert` 事件 |
| `notify` | 通过面板的通知渠道发送通知，每小时最多 30 条 |
| `http` | 向清单 `http` 列出的主机发起请求 |
| `http:private` | 允许请求解析到内网或本机的地址 |
| `routes` | 注册需要管理员登录才能访问的路由 |
| `routes:public` | 让 `public_routes` 里的路径对所有人开放 |

插件安装后默认是关闭的，无论是上传的还是从插件市场安装的。启用时后台会列出它申请的全部权限、可访问的主机和公开路径，管理员批准后才会运行。批准记录的是这组内容本身：升级后的版本如果申请了别的权限、主机或公开路径，插件会被停用，直到重新批准。

## 脚本

脚本在插件启动时执行一次，在这次执行里注册它想被调用的东西。`vespera` 既是全局变量，也可以 `require("vespera")`。

```js
const v = require("vespera");

v.cron("0 9 * * *", async () => {
  const nodes = await v.nodes.list();
  const offline = nodes.filter((n) => !n.online);
  if (offline.length) {
    await v.notify.send({ title: `${offline.length} 台节点离线`, body: offline.map((n) => n.name).join("\n") });
  }
});
```

运行环境是 QuickJS：支持现代 JavaScript（`async`/`await`、`Promise`、`Map`、解构等），但不是浏览器也不是 Node.js，没有 `fetch`、`fs`、`process`、`Buffer`。可用的全局对象只有语言本身提供的，加上 `vespera`、`console`、`setTimeout`、`setInterval`、`clearTimeout`、`clearInterval`。

### 接口

除了注明“同步”的以外，都返回 Promise。

| 接口 | 权限 | 说明 |
|---|---|---|
| `v.plugin` | – | 同步。`{ id, version }` |
| `v.log.debug/info/warn/error(...)` | – | 同步。写入插件日志；`console.log` 等也写到这里 |
| `v.config.get()` | – | 当前配置，未设置的项为清单里的默认值 |
| `v.storage.get(key)` | – | 读取保存的值，没有时为 `null` |
| `v.storage.set(key, value)` | – | 保存任意可 JSON 序列化的值。键最长 128 字节，值最大 64 KiB，每个插件最多 1000 个键 |
| `v.storage.delete(key)`、`v.storage.keys(prefix)` | – | 删除；列出以 `prefix` 开头的键 |
| `v.time.now()` | – | 同步。服务器本地时间：`{ ts, year, month, day, hour, minute, second, weekday, date, offset_min }`，`weekday` 为 1（周一）到 7（周日） |
| `v.site.info()` | – | `{ name, url, version, private }`。`private` 为真时站点要求登录；插件的公开地址（`public_routes`）不受影响，是否在私有站点上继续提供由插件自己决定 |
| `v.token()` | – | 一个随机密钥（48 位十六进制），来自系统的安全随机源。脚本里只有 `Math.random`，不要用它生成密钥 |
| `v.cron(expr, fn)` | – | 同步注册。五段式表达式“分 时 日 月 周”，按服务器时区，支持 `*`、`a-b`、`a,b`、`*/n`；周日为 0 或 7 |
| `v.nodes.list()` | `nodes` | 节点数组：`id`、`uuid`、`name`、`group`、`tags`、`weight`、`hidden`、`online`、`region`、`os`、`arch`、`cpu_cores`、`mem_total`、`disk_total`、`expired_at`、`traffic_limit`；有 `nodes:ip` 时还有 `ipv4`、`ipv6`；有 `nodes:billing` 时还有 `price`、`currency`、`billing_cycle`（天）、`auto_renew` |
| `v.nodes.live(id?)` | `nodes` | 一个节点的 `{ online, since, report, maintenance }`，`report` 是最近一次上报（CPU、内存、网速等），离线时为 `null`。不传 `id` 时返回以节点 id 为键的对象 |
| `v.nodes.uptime(days)` | `nodes` | 最近 `days` 天（1–90，默认 30）各节点的可用率：`{ "<节点 id>": 百分比 }`，跟踪时间不足时为 `null`。计划内维护不计入故障 |
| `v.status.pages()` | `nodes` | 状态页：`[{ slug, title, enabled, node_ids }]` |
| `v.traffic.between(from, to)` | `nodes` | 两个日期（如 `20261101`，含两端）之间各节点的流量：`{ "<节点 id>": { rx, tx } }`，单位字节 |
| `v.notify.channels()` | `notify` | 通知渠道：`[{ id, name, kind, enabled }]`，不包含渠道的密钥 |
| `v.notify.send({ title, body, channels?, event?, data?, node_id? })` | `notify` | 发送通知。`channels` 是渠道 id 数组，不传或为空表示所有已启用的渠道。带 `node_id` 的通知在该节点被静音时不会发出 |
| `v.http.fetch(url, { method?, headers?, body? })` | `http` | 返回 `{ status, headers, body }`，`body` 是文本。`body` 参数是对象时按 JSON 发送。不跟随重定向（3xx 原样返回），超时 15 秒，响应最大 1 MiB |
| `v.on(event, fn)` | `events` | 同步注册事件处理函数，见“事件” |
| `v.route(method, path, fn)` | `routes` | 同步注册路由，见“路由” |

接口调用失败时 Promise 以 `Error` 拒绝，`message` 说明原因（例如缺少权限、超出限制）。

### 事件

| 事件 | 权限 | 内容 |
|---|---|---|
| `node.online`、`node.offline` | `events` | `{ node_id, node }` |
| `alert` | `events`；安全类需要 `events:security` | 面板发出的每一条通知：`{ kind, rule_id, node_id, title, body, data, muted }`。插件自己发的通知不会再通知其他插件 |
| `ssh.login` | `events:security` | `{ node_id, node, user, ip, method, ts }` |
| `ssh.failures` | `events:security` | `{ node_id, node, count, window_secs, top_ips }` |
| `admin.login` | `events:security` | `{ username, ip, ok }` |

事件在插件忙不过来时会被丢弃（队列上限 256），不要把它当作可靠的消息队列。

### 路由

路由挂在 `/api/plugin/<id>/` 下。默认只有登录的管理员能访问；清单 `public_routes` 里的路径对所有人开放，并按来源地址限流（每分钟 240 次）。

```js
v.route("GET", "/summary", async (req) => {
  return { ok: true }; // 任何不带数字 status 的返回值都按 JSON 返回，状态码 200
});

v.route("POST", "/hook/*", (req) => {
  const payload = req.json();
  return { status: 202, headers: { "x-demo": "1" }, body: "accepted" };
});
```

- `method` 可以是 `GET`、`POST` 等，或 `ANY`；`path` 以 `/` 开头，以 `/*` 结尾表示前缀匹配。
- `req`：`method`、`path`、`query`（原始查询字符串）、`headers`、`body`（文本，最大 1 MiB）、`json()`、`admin`（请求者是否是登录的管理员）、`ip`。请求里的 Cookie 和 `Authorization` 头不会传给插件。
- 返回值：带数字 `status` 的对象是一个完整的响应 `{ status, headers?, body? | json? }`；`undefined` 返回 204；字符串按纯文本返回；其他值按 JSON 返回。
- 插件的响应不能设置 Cookie，并且都带有 `Content-Security-Policy: sandbox`，即使被浏览器直接打开，也运行在与面板隔离的来源里。
- 30 秒内没有应答时请求以 504 结束。

### 图片与实时流

插件画 SVG，面板负责把它变成像素：

```js
// 一张 PNG 或 JPEG
v.route("GET", "/card.png", async () => ({ image: drawSvg(), format: "png", scale: 2 }));

// MJPEG 实时流：在被查看期间，每隔 interval 毫秒调用一次 stream 画下一帧
v.route("GET", "/live.mjpeg", () => ({ stream: async () => drawSvg(), interval: 2000, background: "#ffffff" }));
```

| 字段 | 说明 |
|---|---|
| `image` | SVG 文本（最大 2 MiB）。面板把它转成 `format` 指定的 `png`（默认）或 `jpeg`，作为响应正文 |
| `stream` | 一个返回 SVG 文本（或其 Promise）的函数。响应变成 `multipart/x-mixed-replace` 的 MJPEG 流，浏览器的 `<img>` 会不停换上新的一帧 |
| `interval` | 实时流两帧之间的毫秒数，1000–60000，默认 2000 |
| `scale` | 每个 SVG 单位画几个像素，1–4，默认 1。图片最大 4096 像素一边 |
| `background` | `#rrggbb`，透明处的底色。JPEG 和实时流没有透明，默认白色；PNG 不给则保持透明 |
| `quality` | JPEG 质量，30–100，默认 85 |
| `status`、`headers` | 同普通响应，例如设置 `cache-control` |

- 文字用插件 `fonts/` 目录下的字体来画：SVG 里写的 `font-family` 找不到时，一律落到第一个字体上。插件不带字体时，图片里的文字不会显示。字体要能嵌入分发（如 SIL OFL），并附上它的许可证。
- SVG 里引用的外部文件和网址不会被读取。
- 同一个插件同时最多 32 路实时流，每路最长 1 小时；看的人关掉页面，流就结束，`stream` 函数随之释放。同一地址（路径加参数）的多个观看者共用每一帧，一百个人看也只画一次。
- 画某一帧时 `stream` 抛出异常或超时（10 秒），这一帧跳过；连续 3 次失败，流结束。
- “状态图片”插件就是这样做的，见 [Plugin-Status-Image](https://github.com/CIXMEDTECH/Plugin-Status-Image)。

## 配置项

`configuration` 的写法和主题相同（见 [主题开发](THEME.md) 的清单一节），在 **插件 → 设置** 里渲染成表单；`type: "title"` 用来分组。保存设置后，运行中的插件会带着新配置重新启动。

除了主题支持的 `string`、`number`、`switch`、`select`、`textarea`、`color`，插件还有三种类型：

| 类型 | 值 | 说明 |
|---|---|---|
| `channels` | 渠道 id 数组 | 多选通知渠道。空数组表示全部已启用的渠道，可以直接传给 `notify.send` |
| `nodes` | `{ all_nodes, node_ids }` | 选择节点。`all_nodes` 为真时 `node_ids` 是被排除的节点（之后新增的节点自动包含），否则是被选中的节点 |
| `list` | 对象数组 | 可以增删的一组条目，每条的字段由 `fields` 声明（写法同配置项，不能再嵌套 `list`）。每个条目自带一个不变的 `id` |

```json
{
  "key": "reports", "type": "list", "name": "报告",
  "fields": [
    { "key": "name", "type": "string", "name": "名称", "default": "" },
    { "key": "channels", "type": "channels", "name": "发送到" },
    { "key": "nodes", "type": "nodes", "name": "节点" }
  ]
}
```

## 页面

`pages` 里的每个页面会出现在后台侧栏的“插件”分组下。页面显示在一个沙箱 iframe 里：它有自己独立的来源，读不到面板的 Cookie，也不能直接调用面板的接口。页面要做的事通过插件自己的路由完成，由外层的后台页面代为转发，并且只转发到这个插件的路由。

在页面里引入 `_sdk.js`（与页面同目录，由面板提供）：

```html
<script src="_sdk.js"></script>
<script>
  vespera.onContext(async (c) => {
    // c: { lang, dark, accent, plugin, origin }；面板切换语言或明暗模式时会再次调用
    const res = await vespera.fetch("/summary");
    document.body.textContent = JSON.stringify(res.json());
  });
</script>
```

| 接口 | 说明 |
|---|---|
| `vespera.fetch(path, { method?, body?, json? })` | 调用本插件的路由，以管理员身份。返回 `{ status, ok, text, json() }` |
| `vespera.onContext(fn)` | 取得并跟随 `{ lang, dark, accent, plugin, origin }`，`origin` 是面板当前的访问地址。SDK 会按 `dark` 给 `<html>` 加上或去掉 `dark` 类 |
| `vespera.copy(text)` | 把文字复制到剪贴板（沙箱里的页面自己做不到，由外层页面代劳） |
| `vespera.resize(height?)` | 告诉外层页面内容的高度。页面大小变化时会自动调用 |

页面的脚本、样式、图片用相对路径引用 `ui/` 下的文件即可。页面不能使用 Cookie、`localStorage`，要保存的东西放到插件的 `storage` 里。

## 限制与故障

- **内存**：超过 `limits.memory_mb` 时，分配内存的那次调用会抛出异常。
- **时间**：每次进入脚本（启动、一个事件、一次路由调用、一次定时器回调，以及它们引出的 Promise 回调）最长运行 `limits.timeout_ms`，超时会被中断。等待接口返回的时间不计入。连续 3 次超时后插件会被停用。
- **启动失败**：脚本有语法错误、启动时抛出异常或超时，插件不会启用，原因显示在插件列表里。
- **接口调用**：同时进行中的调用最多 64 个，单次调用最长 30 秒。
- 一个插件出错或被停用不影响面板和其他插件。

## 发布到插件市场

[插件市场](https://github.com/CIXMEDTECH/Vespera-Plugin-Market) 是一个目录仓库：它记录每个插件的信息、安装包地址和安装包的 SHA-256，安装包仍由作者自己托管。面板下载安装包后先核对 SHA-256，再像上传的 zip 一样安装。

1. 把插件放在一个公开的 GitHub 仓库里。可以照搬官方插件仓库的 `scripts/pack.mjs` 和 `.github/workflows/release.yml`：推送 `v<版本>` 标签就会测试、打包，并把 `<id>-<版本>.zip` 附到 Release 上。
2. 在插件市场仓库用“在 GitHub 中开源的插件”模板提一个 Issue，只需要填仓库地址和分类。检查通过后会自动发起上架 PR。
3. 之后每发布一个新的 Release，市场会在 6 小时内发起更新 PR。新版本申请了更多权限时，面板升级后会停用插件，直到管理员重新批准。

安装包的要求：清单在 zip 根目录（或唯一的一层目录下），`version` 与 Release 标签一致，同一个地址的内容以后不再改变。

管理员可以在 **系统 → Agent → 插件市场地址** 里换成自建的目录，格式见插件市场仓库的 README。

## 调试

插件列表里每个插件都有日志按钮，显示 `v.log.*` 和 `console.*` 的输出，以及未捕获的异常、被中断的超时。日志只保留最近的 64 KB，存在内存里，面板重启后清空。

修改代码后重新打包上传即可，已启用且权限没有变化的插件会直接以新代码重新启动。插件的逻辑可以脱离面板测试：官方插件仓库的 `test/vm.mjs` 在 Node 里加载 `main.js` 并替换掉 `vespera` 接口。**系统 → 性能分析** 的概览里可以看到每个运行中插件占用的内存和被丢弃的事件数。
