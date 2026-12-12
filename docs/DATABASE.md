# 数据库

面板使用两个数据库：

| | 存放内容 | 位置 |
|---|---|---|
| **元信息库** | 用户、会话、节点、延迟任务、通知渠道、告警规则、设置、审计日志、GeoIP 在线查询缓存 | 固定为数据目录下的 SQLite 文件 `vespera.db` |
| **监控库** | 分钟/小时聚合指标、延迟记录、每日流量、SSH 登录和失败统计 | 默认是数据目录下的 `metrics.db`，也可以改用 PostgreSQL |

元信息很小，读写也少，放在本地 SQLite 里最省事，备份时复制数据目录即可。监控库是持续写入的大表，节点多或保留时间长时可以放到 PostgreSQL。

## 该用哪一个

- **内置 SQLite**：不用额外部署。几十台节点、标准保留时间都没有压力，绝大多数场景选这个。
- **PostgreSQL**：上百台节点、需要保留很长时间，或者已经有现成的 PostgreSQL 服务时选择。

两者可以随时互相迁移（见下文），一开始选 SQLite，以后再迁也不迟。

## 接入 PostgreSQL

在 **设置 → 系统 → 数据库** 点“迁移到 PostgreSQL”，或者在首次启动的设置向导里选择 PostgreSQL。面板提供三种方式填写连接信息。

### 方式一：已有 PostgreSQL 服务器

填写主机、端口、用户名、密码、数据库名，面板会自动拼出连接串，比如：

```
postgres://vespera:密码@db.example.com:5432/vespera
```

如果还没有专用的用户和数据库，可以用 PostgreSQL 超级用户执行面板给出的 SQL（密码可以在面板里随机生成）：

```sql
CREATE USER "vespera" WITH PASSWORD '一个强密码';
CREATE DATABASE "vespera" OWNER "vespera";
```

用户已存在、只是缺少数据库时，点“测试连接”后会出现“一键创建数据库”按钮。面板会用你填写的账号连接服务器的 `postgres` 库并执行 `CREATE DATABASE`，前提是这个账号有建库权限。

表结构不需要手动创建，面板连接后会自动建表并在升级时迁移。

### 方式二：用 Docker 部署

面板会生成一个随机密码和对应的配置，复制使用即可。

**和 vespera 放在同一个 `docker-compose.yml`**（推荐）：

```yaml
services:
  vespera:
    image: ghcr.io/cixmedtech/vespera:latest
    # ……原有配置
    depends_on:
      postgres:
        condition: service_healthy

  postgres:
    image: postgres:17-alpine
    container_name: vespera-postgres
    restart: unless-stopped
    environment:
      POSTGRES_USER: vespera
      POSTGRES_PASSWORD: 面板生成的密码
      POSTGRES_DB: vespera
    volumes:
      - ./postgres:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U vespera"]
      interval: 5s
      timeout: 5s
      retries: 10
```

执行 `docker compose up -d` 后，连接串是：

```
postgres://vespera:面板生成的密码@postgres:5432/vespera?sslmode=disable
```

两个容器通过 compose 内部网络通信，PostgreSQL 不需要对外暴露端口。

**单独的容器**：面板也会给出一条 `docker run` 命令。面板直接运行在宿主机上时，连接地址填 `127.0.0.1`；面板在另一个容器或另一台机器上时，填这台服务器的地址。

### 方式三：直接粘贴连接串

格式为 `postgres://用户名:密码@主机:端口/数据库`，可以带参数，例如 `?sslmode=require`。用户名或密码里有 `@`、`:`、`/` 等特殊字符时需要做 URL 编码，用方式一的表单填写会自动处理。

### 常见错误

“测试连接”失败时，面板会给出对应的提示：

| 提示 | 原因和处理 |
|---|---|
| 无法连接到服务器 | 主机或端口不对、PostgreSQL 没有运行，或者被防火墙拦截。**在 Docker 里不能用 `localhost` 指代另一个容器**，要用服务名（如 `postgres`） |
| 用户名或密码错误 | 检查账号密码；密码里有特殊字符时注意 URL 编码 |
| 数据库还不存在 | 点“一键创建数据库”，或者用超级用户执行上面的 SQL |
| 没有这个数据库的权限 | `ALTER DATABASE vespera OWNER TO vespera;`，或者授予相应权限 |
| TLS 握手失败 | 内网服务器可以加 `?sslmode=disable`；公网服务器请检查证书 |

## 迁移

在 **设置 → 系统 → 数据库** 可以随时更换监控库：

- **迁移**：把全部历史复制到新库。复制期间暂停写入，新数据先缓存在内存里，切换后补写，不会丢失。目标库里已有监控数据时，会先询问是否清空。
- **直接使用新库**：不复制，旧数据留在原来的库里。

同一页面会显示两个库的位置和大小、各监控表的行数，以及最近 10 次更换和迁移的记录（成功或失败、复制行数、耗时、错误信息）。

迁移只涉及监控库。元信息库始终是本地的 `vespera.db`，换机器时把整个数据目录复制过去即可。

## 环境变量 `VESPERA_DATABASE_URL`

设置这个变量后，监控库固定使用它指定的数据库，界面上的选择会被锁定为只读。适合用配置文件统一管理部署的场景：

```yaml
environment:
  VESPERA_DATABASE_URL: postgres://vespera:密码@postgres:5432/vespera?sslmode=disable
```

去掉这个变量并重启后，就可以在界面里更换和迁移。

## 从旧版本升级

- **beta.2 及更早、使用 SQLite**：监控数据继续留在原来的 `vespera.db` 里，数据库页会显示“与 vespera.db 共用”。想拆分出来，在数据库页迁移到 SQLite（`metrics.db`）即可。
- **beta.2、使用 PostgreSQL（设置了 `VESPERA_DATABASE_URL`）**：首次启动 beta.3 或更新版本时，面板会把用户、节点、规则等元信息复制到本地 `vespera.db`，监控数据继续留在 PostgreSQL。请确认数据目录挂载了持久卷。
