//! 请求 / 响应 DTO——HTTP 层的形状，与领域对象解耦。
//!
//! 输入用 String 承接枚举，在 app 层统一校验；输出在这里补上界面需要的
//! 中文字段（如 state_label）。这些是接口关注点，不该污染领域层。

use serde::{Deserialize, Serialize};
use yucun_domain::ItemState;
use yucun_store::repo as repo;

// ── 输入 DTO ─────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct CreateCustomer {
    pub name: String,
    pub phone: String,
    #[serde(default)]
    pub note: Option<String>,
}

impl From<CreateCustomer> for yucun_app::CreateCustomer {
    fn from(v: CreateCustomer) -> Self {
        Self {
            name: v.name,
            phone: v.phone,
            note: v.note,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateItem {
    pub customer_id: uuid::Uuid,
    pub category: String,
    #[serde(default = "default_tier")]
    pub tier: String,
    pub title: String,
    #[serde(default)]
    pub declared_value_cents: i64,
    /// 刻意不接收「物品明细」字段——验视后不登记明细是项目红线。
    #[serde(default)]
    pub note: Option<String>,
}

fn default_tier() -> String {
    "standard".to_string()
}

impl From<CreateItem> for yucun_app::CreateItem {
    fn from(v: CreateItem) -> Self {
        Self {
            customer_id: v.customer_id,
            category: v.category,
            tier: v.tier,
            title: v.title,
            declared_value_cents: v.declared_value_cents,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateLocation {
    pub code: String,
    pub kind: String,
    #[serde(default)]
    pub parent_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub vendor_name: Option<String>,
    #[serde(default)]
    pub vendor_contract_no: Option<String>,
    #[serde(default)]
    pub temp_min_c: Option<f64>,
    #[serde(default)]
    pub temp_max_c: Option<f64>,
    #[serde(default)]
    pub humidity_min_pct: Option<i32>,
    #[serde(default)]
    pub humidity_max_pct: Option<i32>,
}

impl From<CreateLocation> for yucun_app::CreateLocation {
    fn from(v: CreateLocation) -> Self {
        Self {
            code: v.code,
            kind: v.kind,
            parent_id: v.parent_id,
            plan: v.plan,
            vendor_name: v.vendor_name,
            vendor_contract_no: v.vendor_contract_no,
            temp_min_c: v.temp_min_c,
            temp_max_c: v.temp_max_c,
            humidity_min_pct: v.humidity_min_pct,
            humidity_max_pct: v.humidity_max_pct,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct EvidenceInput {
    #[serde(rename = "type")]
    pub kind: String,
    pub sha256: String,
    #[serde(default)]
    pub file_key: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateTransition {
    pub to_state: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub to_location_id: Option<uuid::Uuid>,
    pub operator: String,
    #[serde(default)]
    pub note: Option<String>,
    pub evidence: Vec<EvidenceInput>,
    #[serde(default)]
    pub expected_from_state: Option<String>,
}

impl From<CreateTransition> for yucun_app::CreateTransition {
    fn from(v: CreateTransition) -> Self {
        Self {
            to_state: v.to_state,
            kind: v.kind,
            to_location_id: v.to_location_id,
            operator: v.operator,
            note: v.note,
            evidence: v
                .evidence
                .into_iter()
                .map(|e| yucun_app::EvidenceInput {
                    kind: e.kind,
                    sha256: e.sha256,
                    file_key: e.file_key,
                    note: e.note,
                })
                .collect(),
            expected_from_state: v.expected_from_state,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ItemListQuery {
    pub customer_id: Option<uuid::Uuid>,
    pub state: Option<String>,
}

// ── 输出 DTO ─────────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct CustomerOut {
    pub id: uuid::Uuid,
    pub code_hint: String,
    pub name: String,
    pub phone: String,
}

impl From<repo::CustomerRow> for CustomerOut {
    fn from(r: repo::CustomerRow) -> Self {
        Self {
            id: r.id,
            code_hint: r.name.chars().take(1).collect(),
            name: r.name,
            phone: r.phone,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ItemOut {
    pub id: uuid::Uuid,
    pub code: String,
    pub category: String,
    pub tier: String,
    pub title: String,
    pub state: String,
    pub state_label: String,
    pub location_code: Option<String>,
    pub seal_no: Option<String>,
    pub declared_value_cents: i64,
}

impl From<repo::ItemRow> for ItemOut {
    fn from(r: repo::ItemRow) -> Self {
        Self {
            id: r.id,
            code: r.code,
            category: r.category,
            tier: r.tier,
            title: r.title,
            state_label: ItemState::parse(&r.state)
                .map(|s| s.label_zh().to_string())
                .unwrap_or_default(),
            state: r.state,
            location_code: r.location_code,
            seal_no: r.seal_no,
            declared_value_cents: r.declared_value_cents,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TransitionOut {
    pub movement_id: uuid::Uuid,
    pub seq: i32,
    pub from_state: String,
    pub to_state: String,
    pub operator: String,
    pub evidence_count: usize,
    pub hash: String,
    pub group_id: uuid::Uuid,
}

impl From<repo::TransitionRow> for TransitionOut {
    fn from(r: repo::TransitionRow) -> Self {
        Self {
            movement_id: r.movement_id,
            seq: r.seq,
            from_state: r.from_state,
            to_state: r.to_state,
            operator: r.operator,
            evidence_count: r.evidence_count,
            hash: r.hash,
            group_id: r.group_id,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct HealthOut {
    pub status: &'static str,
    pub db: bool,
}

// 货位 / 链 / 时间线直接复用 store 的结构（它们已经是 Serialize）
pub type LocationOut = repo::LocationRow;
pub type ChainRow = repo::ChainRow;
pub type TimelineRow = repo::TimelineRow;
