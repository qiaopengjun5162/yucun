//! HTTP 路由与 handler。
//!
//! 唯一复杂的逻辑是 `create_transition`：状态变更必须在单事务内完成三件事，
//! 顺序不能乱，否则数据库的触发器会拒：
//!   1. INSERT movement —— 触发器自动填 seq / prev_hash，生成列算 hash
//!   2. INSERT evidence  —— 逐条登记证据（图片已先上传对象存储）
//!   3. UPDATE item      —— 把 state 同步到流转单的 to_state
//! COMMIT 时，deferred 触发器校验证据齐全 + 状态同步，缺一样整单回滚。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use uuid::Uuid;

use crate::db::Db;
use crate::error::{ApiResult, AppError};
use crate::models::*;
use crate::state::{can_transition, ItemState};

// 枚举白名单：进库前先校验，非法值给 400，而不是让 PostgreSQL 抛 22P02 变成 500
const CATEGORIES: &[&str] = &["guqin", "guitar", "book", "fragile", "art", "other"];
const TIERS: &[&str] = &["standard", "private", "climate"];
const MOVEMENT_TYPES: &[&str] = &[
    "pickup", "inbound", "transfer", "return_request", "hand_over", "damage", "loss", "dispose",
];
const EVIDENCE_TYPES: &[&str] = &["photo", "signature", "sensor", "doc", "seal"];
const LOCATION_KINDS: &[&str] = &["warehouse", "slot"];
const PLANS: &[&str] = &["hot", "cold"];

fn valid_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// item 列表/单查共用的行结构（顺序与两处 SELECT 一致）。
/// ItemOut 有 state_label 这种计算字段，不能直接 FromRow，故用 tuple 中转。
type ItemRow = (
    Uuid,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    i64,
);

fn row_to_item(rec: ItemRow) -> ItemOut {
    ItemOut {
        id: rec.0,
        code: rec.1,
        category: rec.2,
        tier: rec.3,
        title: rec.4,
        state_label: ItemState::parse(&rec.5)
            .map(|s| s.label_zh().to_string())
            .unwrap_or_default(),
        state: rec.5,
        location_code: rec.6,
        seal_no: rec.7,
        declared_value_cents: rec.8,
    }
}

const ITEM_SELECT: &str =
    "i.id, i.code, i.category::text, i.tier, i.title, i.state::text,
     l.code, i.seal_no, i.declared_value_cents";

pub fn router(db: Db) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/api/customers", post(create_customer))
        .route("/api/locations", post(create_location).get(list_locations))
        .route("/api/items", post(create_item).get(list_items))
        .route("/api/items/{id}", get(get_item))
        .route("/api/items/{id}/transitions", post(create_transition))
        .route("/api/items/{id}/chain", get(verify_chain))
        .route("/api/items/{id}/timeline", get(get_timeline))
        .with_state(db)
}

async fn healthz(State(db): State<Db>) -> ApiResult<Json<HealthOut>> {
    let db_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&db)
        .await
        .is_ok();
    Ok(Json(HealthOut {
        status: "ok",
        db: db_ok,
    }))
}

async fn create_customer(
    State(db): State<Db>,
    Json(input): Json<CreateCustomer>,
) -> ApiResult<(StatusCode, Json<CustomerOut>)> {
    if input.name.trim().is_empty() {
        return Err(AppError::BadRequest("姓名不能为空".into()));
    }
    if input.phone.trim().len() < 6 {
        return Err(AppError::BadRequest("手机号看起来不对".into()));
    }

    // 先看存不存在。先查后插在并发下不严谨，但手机号上有唯一约束兜底。
    let existing: Option<Uuid> = sqlx::query_scalar("SELECT id FROM customer WHERE phone = $1")
        .bind(&input.phone)
        .fetch_optional(&db)
        .await?;
    let id = if let Some(id) = existing {
        id
    } else {
        sqlx::query_scalar(
            "INSERT INTO customer (name, phone, note) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(input.name.trim())
        .bind(input.phone.trim())
        .bind(input.note.as_deref())
        .fetch_one(&db)
        .await?
    };

    let saved: (String, String) =
        sqlx::query_as("SELECT name, phone FROM customer WHERE id = $1")
            .bind(id)
            .fetch_one(&db)
            .await?;

    Ok((
        StatusCode::CREATED,
        Json(CustomerOut {
            id,
            code_hint: saved.0.chars().take(1).collect(),
            name: saved.0,
            phone: saved.1,
        }),
    ))
}

async fn create_item(
    State(db): State<Db>,
    Json(input): Json<CreateItem>,
) -> ApiResult<(StatusCode, Json<ItemOut>)> {
    if !CATEGORIES.contains(&input.category.as_str()) {
        return Err(AppError::BadRequest(format!(
            "品类必须是 {:?} 之一",
            CATEGORIES
        )));
    }
    if !TIERS.contains(&input.tier.as_str()) {
        return Err(AppError::BadRequest(format!("档位必须是 {:?} 之一", TIERS)));
    }
    if input.title.trim().is_empty() {
        return Err(AppError::BadRequest("物品描述不能为空".into()));
    }
    if !(0..=50_000_000).contains(&input.declared_value_cents) {
        return Err(AppError::BadRequest(
            "申报价值必须在 0 到 50 万元之间".into(),
        ));
    }

    let rec: (Uuid, String, String) = sqlx::query_as(
        "INSERT INTO item (customer_id, category, tier, title, declared_value_cents)
         VALUES ($1, $2::item_category, $3, $4, $5)
         RETURNING id, code, state::text",
    )
    .bind(input.customer_id)
    .bind(&input.category)
    .bind(&input.tier)
    .bind(input.title.trim())
    .bind(input.declared_value_cents)
    .fetch_one(&db)
    .await?;

    let out = ItemOut {
        id: rec.0,
        code: rec.1,
        category: input.category,
        tier: input.tier,
        title: input.title.trim().to_string(),
        state: rec.2.clone(),
        state_label: ItemState::parse(&rec.2)
            .map(|s| s.label_zh().to_string())
            .unwrap_or_default(),
        location_code: None,
        seal_no: None,
        declared_value_cents: input.declared_value_cents,
    };
    Ok((StatusCode::CREATED, Json(out)))
}

async fn get_item(State(db): State<Db>, Path(id): Path<Uuid>) -> ApiResult<Json<ItemOut>> {
    let sql = format!(
        "SELECT {ITEM_SELECT} FROM item i LEFT JOIN location l ON l.id = i.location_id WHERE i.id = $1"
    );
    let rec: ItemRow = sqlx::query_as(&sql)
        .bind(id)
        .fetch_optional(&db)
        .await?
        .ok_or_else(|| AppError::NotFound("物品不存在".into()))?;

    Ok(Json(row_to_item(rec)))
}

/// 核心：一次状态变更 = 一条流转单 + 一组证据 + 一次物品状态同步，全在一个事务里。
async fn create_transition(
    State(db): State<Db>,
    Path(id): Path<Uuid>,
    Json(input): Json<CreateTransition>,
) -> ApiResult<(StatusCode, Json<TransitionOut>)> {
    if !MOVEMENT_TYPES.contains(&input.kind.as_str()) {
        return Err(AppError::BadRequest(format!(
            "流转类型必须是 {:?} 之一",
            MOVEMENT_TYPES
        )));
    }
    if input.operator.trim().is_empty() {
        return Err(AppError::BadRequest("经手人不能为空".into()));
    }
    for ev in &input.evidence {
        if !EVIDENCE_TYPES.contains(&ev.kind.as_str()) {
            return Err(AppError::BadRequest(format!(
                "证据类型 {} 不合法",
                ev.kind
            )));
        }
        if !valid_sha256(&ev.sha256) {
            return Err(AppError::BadRequest(
                "sha256 必须是 64 位小写十六进制".into(),
            ));
        }
    }

    let to_state = ItemState::parse(&input.to_state)
        .ok_or_else(|| AppError::BadRequest("目标状态不合法".into()))?;

    let mut tx = db.begin().await?;

    // 锁住物品行：并发下两个人同时改一件物品，后一个会等前一个提交后看到新状态。
    let current: Option<String> = sqlx::query_scalar("SELECT state::text FROM item WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let current = current.ok_or_else(|| AppError::NotFound("物品不存在".into()))?;
    let from_state = ItemState::parse(&current)
        .ok_or_else(|| AppError::Conflict("物品当前状态无法识别".into()))?;

    // 乐观锁：调用方以为的当前状态和实际不符 → 409，让他重新拉一次
    if let Some(expected) = &input.expected_from_state {
        let expected_state = ItemState::parse(expected)
            .ok_or_else(|| AppError::BadRequest("expected_from_state 不合法".into()))?;
        if expected_state != from_state {
            return Err(AppError::Conflict(format!(
                "状态已被他人改动：你以为在 {}，实际在 {}",
                expected_state.label_zh(),
                from_state.label_zh()
            )));
        }
    }

    // Rust 侧先挡一道。数据库触发器是最后一道，两边规则由 schema_matches 测试锁死。
    if !can_transition(from_state, to_state) {
        return Err(AppError::Conflict(format!(
            "非法状态转移：{} → {}",
            from_state.as_str(),
            to_state.as_str()
        )));
    }

    // 证据哈希去重排序：生成列的 hash 用的是排序后的集合，顺序不影响结果
    let mut hashes: Vec<String> = input.evidence.iter().map(|e| e.sha256.clone()).collect();
    hashes.sort();
    hashes.dedup();

    // 1. 流转单 —— seq / prev_hash 由触发器填，hash 由生成列算，客户端伪造不了
    let rec: (Uuid, i32, String, Uuid) = sqlx::query_as(
        "INSERT INTO movement
           (item_id, type, from_state, to_state, to_location, operator, note, evidence_sha256)
         VALUES ($1, $2::movement_type, $3::item_state, $4::item_state, $5, $6, $7, $8::text[])
         RETURNING id, seq, hash, group_id",
    )
    .bind(id)
    .bind(&input.kind)
    .bind(from_state.as_str())
    .bind(to_state.as_str())
    .bind(input.to_location_id)
    .bind(input.operator.trim())
    .bind(input.note.as_deref())
    .bind(&hashes)
    .fetch_one(&mut *tx)
    .await?;

    // 2. 证据 —— 文件已先上传对象存储，这里只登记索引
    for ev in &input.evidence {
        sqlx::query(
            "INSERT INTO evidence (movement_id, type, file_key, sha256, captured_at, note)
             VALUES ($1, $2::evidence_type, $3, $4, now(), $5)",
        )
        .bind(rec.0)
        .bind(&ev.kind)
        .bind(ev.file_key.as_deref())
        .bind(&ev.sha256)
        .bind(ev.note.as_deref())
        .execute(&mut *tx)
        .await?;
    }

    // 3. 同步物品状态。触发器会检查：最后一条 movement 的 to_state 必须等于这里的新状态。
    sqlx::query("UPDATE item SET state = $2::item_state, location_id = $3 WHERE id = $1")
        .bind(id)
        .bind(to_state.as_str())
        .bind(input.to_location_id)
        .execute(&mut *tx)
        .await?;

    // 4. 提交：deferred 触发器在这里校验证据齐全 + 状态同步；缺一样整单回滚。
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(TransitionOut {
            movement_id: rec.0,
            seq: rec.1,
            from_state: from_state.as_str().to_string(),
            to_state: to_state.as_str().to_string(),
            operator: input.operator,
            evidence_count: input.evidence.len(),
            hash: rec.2,
            group_id: rec.3,
        }),
    ))
}

/// 验证哈希链：客户可以当场看着你算一遍，不需要信任服务器。
async fn verify_chain(
    State(db): State<Db>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ChainRow>>> {
    // 先确认物品存在，否则空链和"物品不存在"会混淆
    let _: Uuid = sqlx::query_scalar("SELECT id FROM item WHERE id = $1")
        .bind(id)
        .fetch_optional(&db)
        .await?
        .ok_or_else(|| AppError::NotFound("物品不存在".into()))?;

    let rows: Vec<(i32, bool, String)> = sqlx::query_as(
        "SELECT seq, ok, coalesce(reason, '') FROM yucun_verify_chain($1) ORDER BY seq",
    )
    .bind(id)
    .fetch_all(&db)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|(seq, ok, reason)| ChainRow { seq, ok, reason })
            .collect(),
    ))
}

// ── 货位管理 ─────────────────────────────────────────────────────────────

/// 建仓或建货位。code 全局唯一；重复会返回 409（由数据库唯一约束兜底）。
async fn create_location(
    State(db): State<Db>,
    Json(input): Json<CreateLocation>,
) -> ApiResult<(StatusCode, Json<LocationOut>)> {
    if input.code.trim().is_empty() {
        return Err(AppError::BadRequest("货位编码不能为空".into()));
    }
    if !LOCATION_KINDS.contains(&input.kind.as_str()) {
        return Err(AppError::BadRequest(format!(
            "货位类型必须是 {:?} 之一",
            LOCATION_KINDS
        )));
    }
    if let Some(plan) = &input.plan {
        if !PLANS.contains(&plan.as_str()) {
            return Err(AppError::BadRequest("方案必须是 hot 或 cold".into()));
        }
    }

    let rec: (uuid::Uuid,) = sqlx::query_as(
        "INSERT INTO location
           (code, kind, parent_id, plan, vendor_name, vendor_contract_no,
            temp_min_c, temp_max_c, humidity_min_pct, humidity_max_pct)
         VALUES ($1, $2, $3, $4::batch_plan, $5, $6, $7, $8, $9, $10)
         RETURNING id",
    )
    .bind(input.code.trim())
    .bind(&input.kind)
    .bind(input.parent_id)
    .bind(input.plan.as_deref())
    .bind(input.vendor_name.as_deref())
    .bind(input.vendor_contract_no.as_deref())
    .bind(input.temp_min_c)
    .bind(input.temp_max_c)
    .bind(input.humidity_min_pct)
    .bind(input.humidity_max_pct)
    .fetch_one(&db)
    .await?;

    let out = fetch_location(&db, rec.0).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

/// 列出全部货位。小程序选仓、后台看容量都从这里取。
async fn list_locations(State(db): State<Db>) -> ApiResult<Json<Vec<LocationOut>>> {
    let ids: Vec<(uuid::Uuid,)> = sqlx::query_as("SELECT id FROM location ORDER BY code")
        .fetch_all(&db)
        .await?;
    let mut out = Vec::with_capacity(ids.len());
    for (id,) in ids {
        out.push(fetch_location(&db, id).await?);
    }
    Ok(Json(out))
}

async fn fetch_location(db: &Db, id: uuid::Uuid) -> ApiResult<LocationOut> {
    let rec: (
        uuid::Uuid,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<f64>,
        Option<f64>,
        Option<i32>,
        Option<i32>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT l.id, l.code, l.kind, l.plan::text, l.vendor_name,
                l.temp_min_c::float8, l.temp_max_c::float8,
                l.humidity_min_pct, l.humidity_max_pct, p.code
         FROM location l LEFT JOIN location p ON p.id = l.parent_id
         WHERE l.id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| AppError::NotFound("货位不存在".into()))?;

    Ok(LocationOut {
        id: rec.0,
        code: rec.1,
        kind: rec.2,
        plan: rec.3,
        vendor_name: rec.4,
        temp_min_c: rec.5,
        temp_max_c: rec.6,
        humidity_min_pct: rec.7,
        humidity_max_pct: rec.8,
        parent_code: rec.9,
    })
}

// ── 列表 ─────────────────────────────────────────────────────────────────

/// 物品列表。可按 customer_id / state 筛选；不传则返回全部。
async fn list_items(
    State(db): State<Db>,
    Query(q): Query<ItemListQuery>,
) -> ApiResult<Json<Vec<ItemOut>>> {
    if let Some(state) = &q.state {
        if ItemState::parse(state).is_none() {
            return Err(AppError::BadRequest("筛选的状态不合法".into()));
        }
    }
    // 四个查询分支，避免拼 SQL 注入。量小，清晰优先。
    let from = "FROM item i LEFT JOIN location l ON l.id = i.location_id";
    let base = format!("SELECT {ITEM_SELECT} {from}");
    let rows: Vec<ItemRow> = match (&q.customer_id, &q.state) {
        (Some(cid), Some(st)) => {
            let sql = format!("{base} WHERE i.customer_id = $1 AND i.state = $2::item_state ORDER BY i.created_at DESC");
            sqlx::query_as(&sql).bind(cid).bind(st).fetch_all(&db).await?
        }
        (Some(cid), None) => {
            let sql = format!("{base} WHERE i.customer_id = $1 ORDER BY i.created_at DESC");
            sqlx::query_as(&sql).bind(cid).fetch_all(&db).await?
        }
        (None, Some(st)) => {
            let sql = format!("{base} WHERE i.state = $1::item_state ORDER BY i.created_at DESC");
            sqlx::query_as(&sql).bind(st).fetch_all(&db).await?
        }
        (None, None) => {
            let sql = format!("{base} ORDER BY i.created_at DESC");
            sqlx::query_as(&sql).fetch_all(&db).await?
        }
    };

    Ok(Json(rows.into_iter().map(row_to_item).collect()))
}

// ── 流转时间线 ───────────────────────────────────────────────────────────

/// 一件物品的完整保管链：每次流转的状态变化、经手人、证据、当时的哈希。
/// 这是给客户看的那张"我的东西经历过什么"的清单。
async fn get_timeline(
    State(db): State<Db>,
    Path(id): Path<uuid::Uuid>,
) -> ApiResult<Json<Vec<TimelineRow>>> {
    let _: uuid::Uuid = sqlx::query_scalar("SELECT id FROM item WHERE id = $1")
        .bind(id)
        .fetch_optional(&db)
        .await?
        .ok_or_else(|| AppError::NotFound("物品不存在".into()))?;

    // 时间线在数据库侧拼好：用 jsonb_agg 把每次流转的证据收成一个数组，
    // 一次查询返回，避免 N+1。时间转成字符串，前端直接显示。
    let rows: Vec<(
        i32,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
        String,
        String,
        serde_json::Value,
    )> = sqlx::query_as(
        "SELECT m.seq, m.type::text, m.from_state::text, m.to_state::text,
                fl.code, tl.code, m.operator, m.note,
                to_char(m.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') ,
                m.hash,
                coalesce(
                  (SELECT jsonb_agg(jsonb_build_object(
                     'type', e.type::text,
                     'file_key', e.file_key,
                     'sha256', e.sha256,
                     'note', e.note,
                     'captured_at', to_char(e.captured_at AT TIME ZONE 'UTC',
                                            'YYYY-MM-DD HH24:MI:SS')
                   ) ORDER BY e.captured_at, e.sha256)
                   FROM evidence e WHERE e.movement_id = m.id),
                  '[]'::jsonb)
         FROM movement m
         LEFT JOIN location fl ON fl.id = m.from_location
         LEFT JOIN location tl ON tl.id = m.to_location
         WHERE m.item_id = $1
         ORDER BY m.seq",
    )
    .bind(id)
    .fetch_all(&db)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let evidence: Vec<EvidenceOut> = serde_json::from_value(r.10).unwrap_or_default();
        out.push(TimelineRow {
            seq: r.0,
            kind: r.1,
            from_state: r.2,
            to_state: r.3,
            from_location: r.4,
            to_location: r.5,
            operator: r.6,
            note: r.7,
            occurred_at: r.8,
            hash: r.9,
            evidence,
        });
    }
    Ok(Json(out))
}
