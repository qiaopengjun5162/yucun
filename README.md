# 隅存 · yucun

> **你的东西，不用寄回老家。**

给不买房、常换城市的人，一个能长期放下贵重私物的寄存空间。
按月付费，上门取送，恒温防潮，全程留痕。

---

## 现在做到哪一步

**阶段 0：先有客户，再有系统。**

当前唯一目标——两周内拿到 5 个真实私聊、2 个问价意向上门。

技术骨架（数据库 + 后端）已经写好并跑通了，但**它不算「项目做成」**。
这个项目最可能的死法不是技术做不出来，是没人付钱——所以代码写完后，全部注意力要回到获客上。

```
阶段 0  落地页上线 + 发 5 个群
阶段 1  手工跑 3 单（手机拍照 + 表格 + 手写收据）
阶段 2  后端 API + 小程序              ← 后端骨架已跑通，小程序未做
阶段 3  恒温位、B 端客户（琴行/画廊）
```

已做掉：**数据库 schema + 状态机 + 可运行的后端 API**（`migrations/` + `src/`，端到端测过），
**部署包、客户自验页、以及一整份获客材料**（`docs/go-to-market.md`）。
它们不依赖客户，定错了后面全要重写，所以先定死。
**但落地页还没发出去——获客一步没动。发布前只改 `web/config.js` 里的微信号即可。**

---

## 定价 v1（未验证，随时会改）

| 档位 | 月付 | 年付 | 适合 |
|---|---|---|---|
| 标准位 2㎡ | 129 | 1,290 | 换季衣物、书籍、杂物 |
| 隐私托管位 2㎡ | 165 | 1,650 | 私人物品、手稿，系统不登记明细 |
| 恒温藏品位 2㎡ | 299 | 2,990 | 古琴、原声吉他、精密器材 |

揽收 199 / 次 · 调拨 299 / 次 · 归还 199 / 次（年付含 1 次）

**运输费用单独收，永远不打包进月费。** 打包进月费保本要 25 个客户，拆开收只要 16 个 —— 差的 9 个客户是半年获客量。

---

## 三条不能越的线

1. **必须验视**（《反恐怖主义法》第 20 条），但**验完不登记明细**，系统只记「已验视，合规」。法律要求查验，不要求登记。
2. 不接违禁品、易燃易爆、活物、食品、证件原件。
3. 不住人。国标 GB/T 47259—2026 明确禁止。

---

## 技术（后端骨架已跑通）

产品与架构的完整论证见 **`docs/architecture.html`**（行业定位、创新判断、四层架构、技术边界）。

**四层 workspace，依赖单向向内**（详见 `docs/architecture.html`）：

| crate | 职责 | 依赖 |
|---|---|---|
| `yucun-domain` | 纯业务规则：状态机、封条、证据策略、哈希链 | **零依赖** |
| `yucun-app` | 用例编排：下单 / 揽收 / 入库 / 调拨 / 取回 | domain + store |
| `yucun-store` | Postgres 仓储、事务边界、SQLSTATE 分类 | sqlx（不认识 HTTP） |
| `yucun-api` | axum 路由、DTO、错误码映射 | app + store + domain |

领域层能在没有数据库、没有网络、没有 async 运行时的环境里被编译和测试——这是它能被 Lean 规约覆盖的前提。根 crate 只做 re-export，历史路径保持兼容。

- 物品是一等公民，一物一码永不合并。订单只是它某段时间的挂载。
- 每次状态变更必须**原子地**写一条 `movement` + 一组 `evidence`
- 存证 = 哈希链 + 可信时间戳，**不上链、不做 ZKP、不发代币**
- `lean/Spec.lean`：7 条业务不变量，已编译通过（Lean 4.35，零 sorry，无 Mathlib 依赖）

领域层现在有 **25 个纯逻辑测试**，覆盖：状态机不变量、封条生命周期（拆封必须留痕换新号）、证据策略（类型而不只是份数）、哈希链结构验证。这些是行业里没人做、构成信任壁垒的核心规则。

**11 个 HTTP 接口**（`api.http` 有全部样例）：

| 类别 | 接口 |
|---|---|
| 客户 | `POST /api/customers`（手机号幂等） |
| 货位 | `POST /api/locations`、`GET /api/locations` |
| 物品 | `POST /api/items`、`GET /api/items`（可按客户/状态筛选）、`GET /api/items/{id}` |
| 保管链 | `POST /api/items/{id}/transitions`（核心事务）、`GET /api/items/{id}/chain`、`GET /api/items/{id}/timeline` |
| 系统 | `GET /healthz` |

### 规矩写在数据库里，不写在代码注释里

`migrations/0001_init.sql` 里三条铁律由触发器强制，Rust 写错也会被拒：

1. `item.state` 只能由 `movement` 写入 —— 直接 `UPDATE` 报错
2. `movement` / `evidence` 只插不改不删 —— 改历史要关触发器，那是蓄意行为
3. 状态变了但照片没传 —— `COMMIT` 时校验，缺一张整体回滚

哈希由数据库算（`hash` 是生成列），调用方伪造不了。`yucun_verify_chain(item)` 逐条重算，
客户可以当场看着你算一遍。

**客户自验页**（`web/verify.html`）：把上面这句承诺做成了能亲手点的页面。
浏览器打开它、填物品编号，会用你自己的浏览器把整条链逐条重算一遍，跟服务器存的哈希对比；
勾上「演示篡改」改一条，从那条起全变红——改一处、整条链露馅。
纯静态、无需构建，`verify.js` 是公开的验算逻辑（和数据库同一套算法），
`web/verify.test.js` 用真实链样本守住它不被改坏。

加 `?demo=1`（`verify.html?demo=1`）不用后端也能看：用内置示例链自动演算，
落地页那个「看一个真实例子」就链到这里——阶段 0 后端还没上线时，也能让人看见这个能力。

### 本地开发

```sh
createdb yucun_dev
psql -d yucun_dev -f migrations/0001_init.sql
psql -d yucun_dev -f scripts/smoke.sql    # 跑一遍规矩：2 条正常流转 + 5 条负例 + 篡改演示

./scripts/check-all.sh                    # 提交前一键自检 = CI 全量（fmt/clippy/test/lean/docs）
# 连真实库时它会顺带跑端到端（会 drop/create 专用 yucun_e2e 库，不碰开发库）：
DATABASE_URL=postgres://yucun@127.0.0.1:55432/yucun_dev ./scripts/check-all.sh

cargo test --workspace                    # 只跑测试；无库时 e2e 自动跳过，离线也能全过
# 连真实库单独跑端到端：
DATABASE_URL=postgres://yucun@127.0.0.1:55432/yucun_dev cargo test --test e2e -- --nocapture

# 启动 API（连不上库也会起，healthz 显示 db:false）
DATABASE_URL=postgres://yucun@127.0.0.1:55432/yucun_dev cargo run
curl http://127.0.0.1:3000/healthz
```

> ⚠️ **安全边界**：当前 API **全部接口无鉴权**（写接口也是裸的），阶段 0 只在本机/内网跑。
> **不要把 3000 端口暴露公网**，公网只发布 `web/` 静态页。
> 阶段 1 接小程序前必须先补身份绑定（见 `rfcs/0003-api-auth-boundary.md`），
> 否则任何人拿到编号就能查别人的链、甚至改状态。

装了 [just](https://github.com/casey/just) 的话，`just check` / `just lint` / `just e2e` / `just smoke` 更省事（见 `Justfile`）。

### 提交前自动关卡（借鉴 tyrchen/rust-lib-template）

```sh
brew install pre-commit typos       # 一次性安装
pre-commit install                  # 在本仓库启用，之后每次 git commit 自动检查
```

钩子会在提交前查 YAML 语法、合并冲突标记、尾随空格、英文拼写、rustfmt——把低级错误
挡在 CI 之前。CI 里也有对应的 `hygiene` job，不装这些工具也能在远程拦住。

### 迁移可逆

`migrations/0001_init.sql` 配了 `0001_init.down.sql`（借鉴 tyrchen/reservation 的 up/down 配对）。
`scripts/check-migrations.sh` 会在一次性库上跑 up → down → 确认对象归零，已接进
`check-all.sh` 和 CI 的 e2e job——以后改了 schema 忘了同步 down 会立刻暴露。

架构决策记录在 `rfcs/`（沿用 reservation 的 RFC 模板）：0001 讲保管链为什么这样设计，
0002 明确记录不碰链/ZKP/量子的理由，免得反复摇摆。

### 一条命令起整套服务（Docker）

```sh
cp .env.example .env    # 改掉里面的密码（两处要一致）
docker compose up -d --build
curl http://127.0.0.1:3000/healthz   # {"status":"ok","db":true}
```

compose 会起 Postgres 17 + 后端，首次启动**自动建表**（迁移挂在 initdb.d）。
面向运维的完整说明见 **`docs/deploy.md`**（大白话，可直接转发给能登录服务器的人）。

`tests/e2e.rs` 是一条命令就能跑的完整生命周期测试：建客户 → 建货位 → 建物品 →
揽收 → 入库 → 调拨冷仓 → 申请取回 → 交还 → 验链 → 时间线 → 筛选 → 终态拒绝。
它用 `tower::oneshot` 直接打路由，不起端口；数据库连不上就跳过，不阻塞离线开发。

`api.http` 是一份可直接用的请求样例（VS Code 装 REST Client 插件即可点着跑），覆盖全部 11 个接口。

**端到端已验证通过的四条拒绝路径**（这些不是单元测试，是真的发 HTTP 请求测出来的）：

| 场景 | 返回 |
|---|---|
| 非法转移 in_hot → returned | 409 `非法状态转移：in_hot → returned`（Rust 挡） |
| 乐观锁：声称的当前状态不对 | 409 `状态已被他人改动：你以为在…实际在…` |
| 证据不足（transferring 需 2 份，只给 1 份） | 409 `进入 transferring 至少需要 2 份证据`（**数据库 COMMIT 时挡**） |
| 手机号重复 | 幂等返回原客户 id，不重复建 |

失败的请求不留脏数据：三次失败后物品仍是 in_hot、流转单仍是 2 条。

> 如果 `psql` 报 `could not load library ... plpgsql.dylib: Symbol not found`，
> 是 brew 升级过 Postgres 但服务没重启，`brew services restart postgresql@17` 即可。

---

## 目录

```
web/         落地页 index.html + 客户自验页 verify.html + 验算逻辑 verify.js 与回归测试
docs/        架构论证 · 品牌/定价/MVP · deploy.md 部署 · go-to-market.md 获客文案
rfcs/        架构决策记录（借鉴 tyrchen/reservation）：0001 保管链 · 0002 明确不做的事
migrations/  0001_init.sql 建表 + 0001_init.down.sql 回滚（配对，见 scripts/check-migrations.sh）
scripts/     smoke.sql 规矩冒烟 · check-all.sh 提交前 9 步自检 · check-migrations.sh 迁移可逆
             fill-wechat.js 文案同步 · release-check.js 发布体检
crates/
  domain/   状态机 · 封条 · 证据策略 · 哈希链（纯逻辑，零依赖）
  app/      用例编排（下单/揽收/入库/调拨/取回）
  store/    Postgres 仓储 · 事务边界 · 错误分类
  api/      axum 路由 · DTO · HTTP 错误映射
src/         lib.rs 兼容层 re-export · main.rs 服务入口
tests/       schema_matches.rs 状态机对齐 · e2e.rs 完整生命周期端到端测试
api.http     可直接跑的 API 请求样例
lean/        Spec.lean 形式化规约（版本由根目录 lean-toolchain 锁定 v4.35.0）
.cargo/      config.toml 锁定依赖解析兼容 MSRV 1.80，防 Dependabot 漂移
.github/     CI（fmt/clippy/hygiene/test/e2e+Postgres/迁移可逆/msrv/docs/lean/docker）· 安全审计 · dependabot · 模板
.pre-commit-config.yaml  提交前自动查 YAML/冲突标记/typo（借鉴 tyrchen/rust-lib-template）
_typos.toml  拼写检查配置
Dockerfile   多阶段构建，非 root 运行，带 healthcheck
docker-compose.yml  Postgres 17 + 后端，首次启动自动建表
.env.example 部署配置样例（改密码即可用）
Justfile     常用命令速查
lean-toolchain  Lean 版本锁定，避免 CI 漂移
```

### CI / CD

搬用自本仓库同构的成熟 Rust 项目（kite-x402-axum、assay、rust-template）的配套：

| 配置 | 作用 |
|---|---|
| `.github/workflows/ci.yml` | 每个 PR/push 跑 fmt、clippy(`-D warnings`)、离线测试、**真 Postgres e2e**、MSRV 1.80、rustdoc、Lean 零 sorry、**docker compose 冒烟**；末尾 `ci-success` 一个稳定名字供分支保护 |
| `.github/workflows/audit.yml` | 每周 + 依赖变更时跑 RustSec 漏洞审计 |
| `.github/dependabot.yml` | 每周分组更新 cargo / GitHub Actions |
| `.github/CODEOWNERS` | domain / lean / migrations 等口径敏感文件强制过目 |
| `.github/ISSUE_TEMPLATE/`、`PULL_REQUEST_TEMPLATE.md` | 提问与改动的固定格式，含口径检查清单 |

关键点：**e2e 起了真实的 Postgres 17**，跑的是完整生命周期 + 四条拒绝路径，不是跳过的空测试。
分支保护里把 `CI success` 设为必需检查即可（加删 job 不用改列表）。

---

## 决定点

后端已经写完了，所以原来的卡口要改：**现在卡的是获客，不是代码**。

**发布前按顺序做三件事**：改 `web/config.js` 的 `WECHAT_ID` → 跑 `node scripts/fill-wechat.js`
同步文案 → 跑 `node scripts/release-check.js`，四项全绿才发。各一分钟，漏任何一步客户都加不到你。

两周内只看一个数：**私聊问价人数**（落地页发进 5 个群 + 2 个平台）。
**发什么、怎么发、怎么接话、怎么判断——全在 `docs/go-to-market.md`，直接复制就能用。**

- **≥ 5 人，且 ≥ 2 人问"怎么付钱"** → 接小程序，把 API 接上真实用户
- **3–4 人** → 人对了，话没说到点上，改文案再来两周
- **< 3 人** → 换品类（摄影器材、黑胶、手办），**不是换技术栈**

注意：代码已经不是瓶颈了，这反而让这个决定更残酷——
以前可以拿"我在写代码"当缓冲，现在没有这个借口，只剩"有没有人真的要"。

---

## 待确认（起项目前要回答）

- [ ] 每周能投多少小时？（< 10 小时 → 节奏按 24 个月排）
- [ ] 3.5 万启动资金拿得出、亏掉不影响生活吗？（拿不出 → 纯挂靠，不投钱）
- [ ] 愿意自己上门搬东西吗？（前 20 单一定自己搬，这是体力活）
