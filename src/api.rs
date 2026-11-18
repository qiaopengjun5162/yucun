//! HTTP 路由与 handler。
//!
//! 唯一复杂的逻辑是 `create_transition`：状态变更必须在单事务内完成三件事，
//! 顺序不能乱，否则数据库的触发器会拒：
//!   1. INSERT movement —— 触发器自动填 seq / prev_hash，生成列算 hash
//!   2. INSERT evidence  —— 逐条登记证据（图片已先上传对象存储）
//!   3. UPDATE item      —— 把 state 同步到流转单的 to_state
//! COMMIT 时，deferred 触发器校验证据齐全 + 状态同步，缺一样整单回滚。

use axum::extract::{Path, State};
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

fn valid_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn router(db: Db) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/api/customers", post(create_customer))
        .route("/api/items", post(create_item))
        .route("/api/items/{id}", get(get_item))
        .route("/api/items/{id}/transitions", post(create_transition))
        .route("/api/items/{id}/chain", get(verify_chain))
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
    // item 表没有 customer_id 输出需求，LEFT JOIN 只为拿货位号
    let rec: (
        Uuid,
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        i64,
    ) = sqlx::query_as(
        "SELECT i.id, i.code, i.category::text, i.tier, i.title, i.state::text,
                l.code, i.seal_no, i.declared_value_cents
         FROM item i LEFT JOIN location l ON l.id = i.location_id
         WHERE i.id = $1",
    )
    .bind(id)
    .fetch_optional(&db)
    .await?
    .ok_or_else(|| AppError::NotFound("物品不存在".into()))?;

    Ok(Json(ItemOut {
        id: rec.0,
        code: rec.1,
        category: rec.2,
        tier: rec.3,
        title: rec.4,
        state: rec.5.clone(),
        state_label: ItemState::parse(&rec.5)
            .map(|s| s.label_zh().to_string())
            .unwrap_or_default(),
        location_code: rec.6,
        seal_no: rec.7,
        declared_value_cents: rec.8,
    }))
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
