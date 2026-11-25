# 隅存后端部署说明（大白话版）

这份说明写给**要把它跑起来的人**。不用懂 Rust，照着敲三条命令即可。
整个后端打包成两个"集装箱"：一个装数据库（Postgres），一个装服务本身。
它们被一条命令一起拉起来，数据在磁盘上留着，重启不丢。

---

## 一、准备（只需一次）

一台 Linux 服务器，装好 Docker 和 Docker Compose（用官方安装脚本，版本 24+ 即可）。
把整个 `yucun` 目录上传到服务器，比如放到 `/opt/yucun`。

---

## 二、三条命令启动

```sh
cd /opt/yucun
cp .env.example .env        # 生成配置文件
nano .env                   # 把里面的"请改成强密码"换成一个真实密码（两处要一致）
docker compose up -d --build
```

第三条命令会做四件事，全自动：

1. 下载/构建服务镜像；
2. 起一个 Postgres 数据库；
3. **第一次启动时自动建表**（跑 migrations/0001_init.sql，含 6 张表和三条铁律触发器）；
4. 等服务就绪后对外开放 `3000` 端口。

以后每次改了代码重新部署，只要：

```sh
cd /opt/yucun && git pull && docker compose up -d --build
```

数据库卷不会被删，**不会重复建表、数据不会丢**。

---

## 三、确认它真的活着

```sh
curl http://127.0.0.1:3000/healthz
```

看到 `{"status":"ok","db":true}` 就是一切正常。
如果看到 `"db":false` 或 HTTP 503，说明服务起来了但没连上数据库——
九成是 `.env` 里的两处密码没改一致，改完 `docker compose restart` 即可。

试建一个客户（验证表和接口都通）：

```sh
curl -X POST http://127.0.0.1:3000/api/customers \
  -H 'content-type: application/json' \
  -d '{"name":"测试","phone":"13900000000"}'
```

返回带 `"id"` 的 JSON 就通了。接口全集见仓库根目录 `api.http`。

---

## 四、日常运维速查

| 想做什么 | 命令 |
|---|---|
| 看两个集装箱状态 | `docker compose ps` |
| 看日志 | `docker compose logs -f yucun` |
| 重启服务 | `docker compose restart yucun` |
| 停掉整套 | `docker compose down`（数据保留） |
| 备份数据库 | `docker exec yucun-postgres-1 pg_dump -U yucun yucun > backup.sql` |
| 改了对外端口 | 改 `.env` 里的 `YUCUN_PORT`，`docker compose up -d` |

> 容器名以 `docker compose ps` 显示的为准（默认 `<目录名>-postgres-1`）。

---

## 五、上线前必须做的两件事

1. **改密码**：`.env` 里的默认密码 `yucun_dev` 只适合本机，公网服务器必须换成强密码。
2. **别裸奔 3000 端口**：正式对外要用 Nginx/Traefik 套一层 HTTPS，
   或者用云厂商的安全组只放可信 IP。数据库端口 **不要**对外暴露（当前 compose 没映射它，是对的）。

---

## 六、这套东西目前的边界（诚实说明）

- 这是**后端 API**，没有小程序/网页前台。对外落地页是 `web/index.html`，目前在另一个调研目录里，还没接进来。
- 存证走"哈希链 + 数据库触发器"，**不上区块链、不做零知识证明**。这套可信底座的边界和论证见 `docs/architecture.html`。
- 数据库首次建表靠 `initdb.d` 自动跑；**将来若有 0002、0003 迁移，需要人工执行**（`docker exec -i ... psql < 0002_xxx.sql`），不要指望重启自动升级。
