//! 仓储：所有 SQL 集中在这里。上层（app）只调用这些函数，不写 SQL。
//!
//! 事务边界在 `append_transition`：一条流转 + 一组证据 + 物品状态同步，
//! 全在一个事务里。COMMIT 时数据库的 deferred 触发器校验证据齐全与状态同步，
//! 缺一样整单回滚。这是整个系统最重要的一段代码。

use serde_json::Value as JsonValue;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::StoreResult;

// SQL 行元组类型：内联长元组会被 clippy type_complexity 拦，抽成别名后既可读又过检。
type LocationRec = (
    Uuid,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<f64>,
    Option<f64>,
    Option<i32>,
    Option<i32>,
    Option<String>,
);
type TimelineRec = (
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
    JsonValue,
    Option<Uuid>,
    i64,
);

// ── 数据结构（数据访问结果，与 api 的 DTO 解耦）─────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct CustomerRow {
    pub id: Uuid,
    pub name: String,
    pub phone: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ItemRow {
    pub id: Uuid,
    pub code: String,
    pub category: String,
    pub tier: String,
    pub title: String,
    pub state: String,
    pub location_code: Option<String>,
    pub seal_no: Option<String>,
    pub declared_value_cents: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LocationRow {
    pub id: Uuid,
    pub code: String,
    pub kind: String,
    pub plan: Option<String>,
    pub vendor_name: Option<String>,
    pub temp_min_c: Option<f64>,
    pub temp_max_c: Option<f64>,
    pub humidity_min_pct: Option<i32>,
    pub humidity_max_pct: Option<i32>,
    pub parent_code: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EvidenceRow {
    #[serde(rename = "type")]
    pub kind: String,
    pub file_key: Option<String>,
    pub sha256: String,
    pub note: Option<String>,
    pub captured_at: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TimelineRow {
    pub seq: i32,
    #[serde(rename = "type")]
    pub kind: String,
    pub from_state: String,
    pub to_state: String,
    pub from_location: Option<String>,
    pub to_location: Option<String>,
    pub operator: String,
    pub note: Option<String>,
    pub occurred_at: String,
    /// 毫秒时间戳——重算哈希要用它，只给「年-月-日」的展示串不够。
    pub occurred_at_ms: i64,
    /// 货位的 uuid——哈希里放的是 id，不是给用户看的货位编号。
    pub to_location_id: Option<Uuid>,
    pub hash: String,
    pub evidence: Vec<EvidenceRow>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ChainRow {
    pub seq: i32,
    pub ok: bool,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct EvidenceInput {
    pub kind: String,
    pub sha256: String,
    pub file_key: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TransitionInput {
    pub to_state: String,
    pub kind: String,
    pub to_location_id: Option<Uuid>,
    pub operator: String,
    pub note: Option<String>,
    pub evidence: Vec<EvidenceInput>,
    pub expected_from_state: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TransitionRow {
    pub movement_id: Uuid,
    pub seq: i32,
    pub from_state: String,
    pub to_state: String,
    pub operator: String,
    pub evidence_count: usize,
    pub hash: String,
    pub group_id: Uuid,
}

// ── 物品查询的列清单（列表 / 单查共用）──────────────────────────────────

const ITEM_SELECT: &str = "i.id, i.code, i.category::text, i.tier, i.title, i.state::text,
     l.code, i.seal_no, i.declared_value_cents";

const ITEM_FROM: &str = "FROM item i LEFT JOIN location l ON l.id = i.location_id";

type ItemTuple = (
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

fn to_item_row(rec: ItemTuple) -> ItemRow {
    ItemRow {
        id: rec.0,
        code: rec.1,
        category: rec.2,
        tier: rec.3,
        title: rec.4,
        state: rec.5,
        location_code: rec.6,
        seal_no: rec.7,
        declared_value_cents: rec.8,
    }
}

// ── 客户 ─────────────────────────────────────────────────────────────────

/// 手机号幂等：已存在就返回原客户，不重复建。
pub async fn upsert_customer(
    db: &PgPool,
    name: &str,
    phone: &str,
    note: Option<&str>,
) -> StoreResult<CustomerRow> {
    let existing: Option<Uuid> = sqlx::query_scalar("SELECT id FROM customer WHERE phone = $1")
        .bind(phone)
        .fetch_optional(db)
        .await?;
    let id = if let Some(id) = existing {
        id
    } else {
        sqlx::query_scalar(
            "INSERT INTO customer (name, phone, note) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(name)
        .bind(phone)
        .bind(note)
        .fetch_one(db)
        .await?
    };
    let saved: (String, String) = sqlx::query_as("SELECT name, phone FROM customer WHERE id = $1")
        .bind(id)
        .fetch_one(db)
        .await?;
    Ok(CustomerRow {
        id,
        name: saved.0,
        phone: saved.1,
    })
}

// ── 货位 ─────────────────────────────────────────────────────────────────

// 参数一一对应 location 表的列，是数据库行的直接映射，拆 struct 只会增加一层无意义转换。
#[allow(clippy::too_many_arguments)]
pub async fn insert_location(
    db: &PgPool,
    code: &str,
    kind: &str,
    parent_id: Option<Uuid>,
    plan: Option<&str>,
    vendor_name: Option<&str>,
    vendor_contract_no: Option<&str>,
    temp_min_c: Option<f64>,
    temp_max_c: Option<f64>,
    humidity_min_pct: Option<i32>,
    humidity_max_pct: Option<i32>,
) -> StoreResult<Uuid> {
    let (id,) = sqlx::query_as::<_, (Uuid,)>(
        "INSERT INTO location
           (code, kind, parent_id, plan, vendor_name, vendor_contract_no,
            temp_min_c, temp_max_c, humidity_min_pct, humidity_max_pct)
         VALUES ($1, $2, $3, $4::batch_plan, $5, $6, $7, $8, $9, $10)
         RETURNING id",
    )
    .bind(code)
    .bind(kind)
    .bind(parent_id)
    .bind(plan)
    .bind(vendor_name)
    .bind(vendor_contract_no)
    .bind(temp_min_c)
    .bind(temp_max_c)
    .bind(humidity_min_pct)
    .bind(humidity_max_pct)
    .fetch_one(db)
    .await?;
    Ok(id)
}

pub async fn fetch_location(db: &PgPool, id: Uuid) -> StoreResult<LocationRow> {
    let rec: LocationRec = sqlx::query_as(
        "SELECT l.id, l.code, l.kind, l.plan::text, l.vendor_name,
                l.temp_min_c::float8, l.temp_max_c::float8,
                l.humidity_min_pct, l.humidity_max_pct, p.code
         FROM location l LEFT JOIN location p ON p.id = l.parent_id
         WHERE l.id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| crate::error::StoreError::NotFound("货位不存在".into()))?;
    Ok(LocationRow {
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

pub async fn list_locations(db: &PgPool) -> StoreResult<Vec<LocationRow>> {
    let ids: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM location ORDER BY code")
        .fetch_all(db)
        .await?;
    let mut out = Vec::with_capacity(ids.len());
    for (id,) in ids {
        out.push(fetch_location(db, id).await?);
    }
    Ok(out)
}

// ── 物品 ─────────────────────────────────────────────────────────────────

pub async fn insert_item(
    db: &PgPool,
    customer_id: Uuid,
    category: &str,
    tier: &str,
    title: &str,
    declared_value_cents: i64,
) -> StoreResult<ItemRow> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO item (customer_id, category, tier, title, declared_value_cents)
         VALUES ($1, $2::item_category, $3, $4, $5)
         RETURNING id",
    )
    .bind(customer_id)
    .bind(category)
    .bind(tier)
    .bind(title)
    .bind(declared_value_cents)
    .fetch_one(db)
    .await?;
    get_item(db, id).await
}

pub async fn get_item(db: &PgPool, id: Uuid) -> StoreResult<ItemRow> {
    let sql = format!("SELECT {ITEM_SELECT} {ITEM_FROM} WHERE i.id = $1");
    let rec: ItemTuple = sqlx::query_as(&sql)
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| crate::error::StoreError::NotFound("物品不存在".into()))?;
    Ok(to_item_row(rec))
}

pub async fn list_items(
    db: &PgPool,
    customer_id: Option<Uuid>,
    state: Option<&str>,
) -> StoreResult<Vec<ItemRow>> {
    let base = format!("SELECT {ITEM_SELECT} {ITEM_FROM}");
    let rows: Vec<ItemTuple> = match (customer_id, state) {
        (Some(cid), Some(st)) => {
            let sql = format!("{base} WHERE i.customer_id = $1 AND i.state = $2::item_state ORDER BY i.created_at DESC");
            sqlx::query_as(&sql)
                .bind(cid)
                .bind(st)
                .fetch_all(db)
                .await?
        }
        (Some(cid), None) => {
            let sql = format!("{base} WHERE i.customer_id = $1 ORDER BY i.created_at DESC");
            sqlx::query_as(&sql).bind(cid).fetch_all(db).await?
        }
        (None, Some(st)) => {
            let sql = format!("{base} WHERE i.state = $1::item_state ORDER BY i.created_at DESC");
            sqlx::query_as(&sql).bind(st).fetch_all(db).await?
        }
        (None, None) => {
            let sql = format!("{base} ORDER BY i.created_at DESC");
            sqlx::query_as(&sql).fetch_all(db).await?
        }
    };
    Ok(rows.into_iter().map(to_item_row).collect())
}

// ── 核心事务：状态变更 ───────────────────────────────────────────────────

/// 一次状态变更 = 一条流转单 + 一组证据 + 物品状态同步，全在一个事务里。
/// 调用方（app 层）已经校验过状态转移和证据类型；这里负责原子落地。
pub async fn append_transition(
    db: &PgPool,
    item_id: Uuid,
    input: &TransitionInput,
    from_state: &str,
) -> StoreResult<TransitionRow> {
    let mut tx = db.begin().await?;

    // 锁住物品行：并发下两人同时改一件，后一个等前一个提交后看到新状态。
    let current: Option<String> =
        sqlx::query_scalar("SELECT state::text FROM item WHERE id = $1 FOR UPDATE")
            .bind(item_id)
            .fetch_optional(&mut *tx)
            .await?;
    let current = current.ok_or_else(|| crate::error::StoreError::NotFound("物品不存在".into()))?;

    // 乐观锁
    if let Some(expected) = &input.expected_from_state {
        if expected != &current {
            return Err(crate::error::StoreError::Conflict(format!(
                "状态已被他人改动：你以为在 {expected}，实际在 {current}"
            )));
        }
    }

    let mut hashes: Vec<String> = input.evidence.iter().map(|e| e.sha256.clone()).collect();
    hashes.sort();
    hashes.dedup();

    // 1. 流转单 —— seq / prev_hash 由触发器填，hash 由生成列算
    let rec: (Uuid, i32, String, Uuid) = sqlx::query_as(
        "INSERT INTO movement
           (item_id, type, from_state, to_state, to_location, operator, note, evidence_sha256)
         VALUES ($1, $2::movement_type, $3::item_state, $4::item_state, $5, $6, $7, $8::text[])
         RETURNING id, seq, hash, group_id",
    )
    .bind(item_id)
    .bind(&input.kind)
    .bind(from_state)
    .bind(&input.to_state)
    .bind(input.to_location_id)
    .bind(input.operator.trim())
    .bind(input.note.as_deref())
    .bind(&hashes)
    .fetch_one(&mut *tx)
    .await?;

    // 2. 证据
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

    // 3. 同步物品状态
    sqlx::query("UPDATE item SET state = $2::item_state, location_id = $3 WHERE id = $1")
        .bind(item_id)
        .bind(&input.to_state)
        .bind(input.to_location_id)
        .execute(&mut *tx)
        .await?;

    // 4. COMMIT：deferred 触发器校验证据齐全 + 状态同步；缺一样整单回滚
    tx.commit().await?;

    Ok(TransitionRow {
        movement_id: rec.0,
        seq: rec.1,
        from_state: from_state.to_string(),
        to_state: input.to_state.clone(),
        operator: input.operator.clone(),
        evidence_count: input.evidence.len(),
        hash: rec.2,
        group_id: rec.3,
    })
}

// ── 存证查询 ─────────────────────────────────────────────────────────────

pub async fn verify_chain(db: &PgPool, item_id: Uuid) -> StoreResult<Vec<ChainRow>> {
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM item WHERE id = $1")
        .bind(item_id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| crate::error::StoreError::NotFound("物品不存在".into()))?;
    let rows: Vec<(i32, bool, String)> = sqlx::query_as(
        "SELECT seq, ok, coalesce(reason, '') FROM yucun_verify_chain($1) ORDER BY seq",
    )
    .bind(item_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(seq, ok, reason)| ChainRow { seq, ok, reason })
        .collect())
}

pub async fn get_timeline(db: &PgPool, item_id: Uuid) -> StoreResult<Vec<TimelineRow>> {
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM item WHERE id = $1")
        .bind(item_id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| crate::error::StoreError::NotFound("物品不存在".into()))?;

    let rows: Vec<TimelineRec> = sqlx::query_as(
        "SELECT m.seq, m.type::text, m.from_state::text, m.to_state::text,
                fl.code, tl.code, m.operator, m.note,
                to_char(m.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS'),
                m.hash,
                coalesce(
                  (SELECT jsonb_agg(jsonb_build_object(
                     'type', e.type::text, 'file_key', e.file_key, 'sha256', e.sha256,
                     'note', e.note,
                     'captured_at', to_char(e.captured_at AT TIME ZONE 'UTC',
                                            'YYYY-MM-DD HH24:MI:SS')
                   ) ORDER BY e.captured_at, e.sha256)
                   FROM evidence e WHERE e.movement_id = m.id),
                  '[]'::jsonb),
                m.to_location,
                (floor(extract(epoch from m.occurred_at) * 1000))::bigint
         FROM movement m
         LEFT JOIN location fl ON fl.id = m.from_location
         LEFT JOIN location tl ON tl.id = m.to_location
         WHERE m.item_id = $1 ORDER BY m.seq",
    )
    .bind(item_id)
    .fetch_all(db)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let evidence: Vec<EvidenceRow> = serde_json::from_value(r.10).unwrap_or_default();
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
            occurred_at_ms: r.12,
            to_location_id: r.11,
            hash: r.9,
            evidence,
        });
    }
    Ok(out)
}
