//! 请求 / 响应 DTO。
//!
//! 用 String 承接数据库枚举，在 handler 里统一校验后转成枚举或 ::text 绑定。
//! 好处：非法输入在进数据库前就被拦成 400，不会变成难看的 500。

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
pub struct CreateCustomer {
    pub name: String,
    pub phone: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateItem {
    /// 物品必须属于一个客户
    pub customer_id: uuid::Uuid,
    pub category: String,
    #[serde(default = "default_tier")]
    pub tier: String,
    pub title: String,
    #[serde(default)]
    pub declared_value_cents: i64,
    /// 客户备注。注意：这里刻意不接收「物品明细」字段——
    /// 验视后不登记明细是项目红线（见 README），系统只存品类 + 一句人写的 title。
    #[serde(default)]
    pub note: Option<String>,
}

fn default_tier() -> String {
    "standard".to_string()
}

/// 一次流转要挂的证据。文件已先上传到对象存储，这里只登记 key + 哈希。
#[derive(Debug, Deserialize, Clone)]
pub struct EvidenceInput {
    #[serde(rename = "type")]
    pub kind: String,
    /// 对象的 sha256，64 位小写十六进制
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
    /// 经手人姓名，不是账号 id。事故追溯要的是一个能签字的人。
    pub operator: String,
    #[serde(default)]
    pub note: Option<String>,
    pub evidence: Vec<EvidenceInput>,
    /// 乐观锁：调用方期望的当前状态。对不上就 409，防止两人同时操作。
    pub expected_from_state: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CustomerOut {
    pub id: uuid::Uuid,
    pub code_hint: String,
    pub name: String,
    pub phone: String,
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

#[derive(Debug, Serialize)]
pub struct TransitionOut {
    pub movement_id: uuid::Uuid,
    pub seq: i32,
    pub from_state: String,
    pub to_state: String,
    pub operator: String,
    pub evidence_count: usize,
    /// 数据库算出来的哈希。调用方拿不到伪造入口。
    pub hash: String,
    pub group_id: uuid::Uuid,
}

#[derive(Debug, Serialize)]
pub struct ChainRow {
    pub seq: i32,
    pub ok: bool,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct HealthOut {
    pub status: &'static str,
    pub db: bool,
}

// ── 货位管理 ─────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct CreateLocation {
    /// 货位编码，如 HOT-SH-01 / COLD-LYG-A-03，全局唯一
    pub code: String,
    /// warehouse（仓）或 slot（货位）
    pub kind: String,
    #[serde(default)]
    pub parent_id: Option<uuid::Uuid>,
    /// hot / cold，仅仓库级别有意义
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

#[derive(Debug, Serialize)]
pub struct LocationOut {
    pub id: uuid::Uuid,
    pub code: String,
    pub kind: String,
    pub plan: Option<String>,
    pub vendor_name: Option<String>,
    pub temp_min_c: Option<f64>,
    pub temp_max_c: Option<f64>,
    pub humidity_min_pct: Option<i32>,
    pub humidity_max_pct: Option<i32>,
    /// 父货位编码（这个 slot 属于哪个仓）
    pub parent_code: Option<String>,
}

// ── 列表查询 ─────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ItemListQuery {
    pub customer_id: Option<uuid::Uuid>,
    pub state: Option<String>,
}

// ── 流转时间线 ───────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize)]
pub struct EvidenceOut {
    #[serde(rename = "type")]
    pub kind: String,
    pub file_key: Option<String>,
    pub sha256: String,
    pub note: Option<String>,
    pub captured_at: String,
}

#[derive(Debug, Serialize)]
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
    pub hash: String,
    /// 本次流转挂的证据（照片 / 签字 / 封条 / 传感器）
    pub evidence: Vec<EvidenceOut>,
}
