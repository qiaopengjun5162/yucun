//! 隅存 · 应用层
//!
//! 用例编排：接收用例输入 → 调用 domain 规则判断 → 调用 store 仓储落地 → 返回结果。
//! 本层不认识 HTTP，也不知道状态码；它只产出结果或 StoreError。
//!
//! 这是「业务规则」与「持久化」之间的胶水层。状态转移是否合法、
//! 证据是否齐全这类判断调用 domain 的纯函数，不在这里重新实现。

use yucun_domain::{can_transition, EvidenceKind, EvidencePolicy, ItemState};
use yucun_store::error::StoreError;
use yucun_store::repo;
use yucun_store::{Db, StoreResult};

// ── 常量：输入白名单（与 SQL 枚举对齐）──────────────────────────────────

const CATEGORIES: &[&str] = &["guqin", "guitar", "book", "fragile", "art", "other"];
const TIERS: &[&str] = &["standard", "private", "climate"];
const MOVEMENT_TYPES: &[&str] = &[
    "pickup",
    "inbound",
    "transfer",
    "return_request",
    "hand_over",
    "damage",
    "loss",
    "dispose",
];
const LOCATION_KINDS: &[&str] = &["warehouse", "slot"];
const PLANS: &[&str] = &["hot", "cold"];

fn valid_sha256(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

// ── 用例输入 ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct CreateCustomer {
    pub name: String,
    pub phone: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CreateItem {
    pub customer_id: uuid::Uuid,
    pub category: String,
    pub tier: String,
    pub title: String,
    pub declared_value_cents: i64,
}

#[derive(Debug, Clone)]
pub struct CreateLocation {
    pub code: String,
    pub kind: String,
    pub parent_id: Option<uuid::Uuid>,
    pub plan: Option<String>,
    pub vendor_name: Option<String>,
    pub vendor_contract_no: Option<String>,
    pub temp_min_c: Option<f64>,
    pub temp_max_c: Option<f64>,
    pub humidity_min_pct: Option<i32>,
    pub humidity_max_pct: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct EvidenceInput {
    pub kind: String,
    pub sha256: String,
    pub file_key: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CreateTransition {
    pub to_state: String,
    pub kind: String,
    pub to_location_id: Option<uuid::Uuid>,
    pub operator: String,
    pub note: Option<String>,
    pub evidence: Vec<EvidenceInput>,
    pub expected_from_state: Option<String>,
}

// ── 用例：客户 ───────────────────────────────────────────────────────────

pub async fn register_customer(db: &Db, input: CreateCustomer) -> StoreResult<repo::CustomerRow> {
    if input.name.trim().is_empty() {
        return Err(StoreError::BadRequest("姓名不能为空".into()));
    }
    if input.phone.trim().len() < 6 {
        return Err(StoreError::BadRequest("手机号看起来不对".into()));
    }
    repo::upsert_customer(
        db,
        input.name.trim(),
        input.phone.trim(),
        input.note.as_deref(),
    )
    .await
}

// ── 用例：货位 ───────────────────────────────────────────────────────────

pub async fn open_location(db: &Db, input: CreateLocation) -> StoreResult<repo::LocationRow> {
    if input.code.trim().is_empty() {
        return Err(StoreError::BadRequest("货位编码不能为空".into()));
    }
    if !LOCATION_KINDS.contains(&input.kind.as_str()) {
        return Err(StoreError::BadRequest(format!(
            "货位类型必须是 {LOCATION_KINDS:?} 之一"
        )));
    }
    if let Some(plan) = &input.plan {
        if !PLANS.contains(&plan.as_str()) {
            return Err(StoreError::BadRequest("方案必须是 hot 或 cold".into()));
        }
    }
    let id = repo::insert_location(
        db,
        input.code.trim(),
        &input.kind,
        input.parent_id,
        input.plan.as_deref(),
        input.vendor_name.as_deref(),
        input.vendor_contract_no.as_deref(),
        input.temp_min_c,
        input.temp_max_c,
        input.humidity_min_pct,
        input.humidity_max_pct,
    )
    .await?;
    repo::fetch_location(db, id).await
}

pub async fn all_locations(db: &Db) -> StoreResult<Vec<repo::LocationRow>> {
    repo::list_locations(db).await
}

// ── 用例：物品 ───────────────────────────────────────────────────────────

pub async fn open_item(db: &Db, input: CreateItem) -> StoreResult<repo::ItemRow> {
    if !CATEGORIES.contains(&input.category.as_str()) {
        return Err(StoreError::BadRequest(format!(
            "品类必须是 {CATEGORIES:?} 之一"
        )));
    }
    if !TIERS.contains(&input.tier.as_str()) {
        return Err(StoreError::BadRequest(format!("档位必须是 {TIERS:?} 之一")));
    }
    if input.title.trim().is_empty() {
        return Err(StoreError::BadRequest("物品描述不能为空".into()));
    }
    if !(0..=50_000_000).contains(&input.declared_value_cents) {
        return Err(StoreError::BadRequest(
            "申报价值必须在 0 到 50 万元之间".into(),
        ));
    }
    repo::insert_item(
        db,
        input.customer_id,
        &input.category,
        &input.tier,
        input.title.trim(),
        input.declared_value_cents,
    )
    .await
}

pub async fn find_item(db: &Db, id: uuid::Uuid) -> StoreResult<repo::ItemRow> {
    repo::get_item(db, id).await
}

pub async fn search_items(
    db: &Db,
    customer_id: Option<uuid::Uuid>,
    state: Option<String>,
) -> StoreResult<Vec<repo::ItemRow>> {
    if let Some(s) = &state {
        if ItemState::parse(s).is_none() {
            return Err(StoreError::BadRequest("筛选的状态不合法".into()));
        }
    }
    repo::list_items(db, customer_id, state.as_deref()).await
}

// ── 用例：核心状态变更 ───────────────────────────────────────────────────

/// 一次保管链推进。业务规则全部来自 domain，本函数只做编排。
pub async fn move_item(
    db: &Db,
    item_id: uuid::Uuid,
    input: CreateTransition,
) -> StoreResult<repo::TransitionRow> {
    if !MOVEMENT_TYPES.contains(&input.kind.as_str()) {
        return Err(StoreError::BadRequest(format!(
            "流转类型必须是 {MOVEMENT_TYPES:?} 之一"
        )));
    }
    if input.operator.trim().is_empty() {
        return Err(StoreError::BadRequest("经手人不能为空".into()));
    }

    let to_state = ItemState::parse(&input.to_state)
        .ok_or_else(|| StoreError::BadRequest("目标状态不合法".into()))?;

    // 证据类型白名单 + 哈希格式
    let mut kinds: Vec<EvidenceKind> = Vec::new();
    for ev in &input.evidence {
        let kind = EvidenceKind::parse(&ev.kind)
            .ok_or_else(|| StoreError::BadRequest(format!("证据类型 {} 不合法", ev.kind)))?;
        if !valid_sha256(&ev.sha256) {
            return Err(StoreError::BadRequest(
                "sha256 必须是 64 位小写十六进制".into(),
            ));
        }
        kinds.push(kind);
    }

    // 领域规则一：进入目标状态必须挂齐所需证据类型
    EvidencePolicy::check(to_state, &kinds).map_err(|gap| StoreError::Conflict(gap.to_string()))?;

    // 读当前状态（FOR UPDATE 的乐观锁/串行化在 store 事务内完成）
    let current_row = repo::get_item(db, item_id).await?;
    let from_state = ItemState::parse(&current_row.state)
        .ok_or_else(|| StoreError::Conflict("物品当前状态无法识别".into()))?;

    // 领域规则二：状态转移必须在转移表里
    if !can_transition(from_state, to_state) {
        return Err(StoreError::Conflict(format!(
            "非法状态转移：{} → {}",
            from_state.as_str(),
            to_state.as_str()
        )));
    }

    let store_input = repo::TransitionInput {
        to_state: input.to_state,
        kind: input.kind,
        to_location_id: input.to_location_id,
        operator: input.operator,
        note: input.note,
        evidence: input
            .evidence
            .into_iter()
            .map(|e| repo::EvidenceInput {
                kind: e.kind,
                sha256: e.sha256,
                file_key: e.file_key,
                note: e.note,
            })
            .collect(),
        expected_from_state: input.expected_from_state,
    };

    repo::append_transition(db, item_id, &store_input, from_state.as_str()).await
}

// ── 用例：存证查询 ───────────────────────────────────────────────────────

pub async fn chain_of(db: &Db, item_id: uuid::Uuid) -> StoreResult<Vec<repo::ChainRow>> {
    repo::verify_chain(db, item_id).await
}

pub async fn timeline_of(db: &Db, item_id: uuid::Uuid) -> StoreResult<Vec<repo::TimelineRow>> {
    repo::get_timeline(db, item_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_格式校验() {
        assert!(valid_sha256(&"a".repeat(64)));
        assert!(!valid_sha256(&"A".repeat(64)), "必须是小写");
        assert!(!valid_sha256(&"a".repeat(63)));
        assert!(!valid_sha256("not hex"));
    }

    #[test]
    fn 证据策略来自领域层() {
        let gap = EvidencePolicy::check(ItemState::Picked, &[EvidenceKind::Photo]).unwrap_err();
        assert!(gap.missing.contains(&EvidenceKind::Signature));
    }

    #[test]
    fn 终态转移受领域规则约束() {
        assert!(!can_transition(ItemState::InHot, ItemState::Returned));
        assert!(can_transition(ItemState::Returning, ItemState::Returned));
    }
}
