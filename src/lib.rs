//! 隅存 · 领域模型与服务
//!
//! 规则只有一份：`migrations/0001_init.sql`。
//! `src/state.rs` 是它的 Rust 镜像，`tests/schema_matches.rs` 每次 cargo test 都比对两边。
//! 业务写入的规矩（状态只能由流转单改、证据必须齐）由数据库触发器强制，
//! Rust 这边的校验只是为了给调用方更友好的 400/409，不是安全边界。

pub mod api;
pub mod db;
pub mod error;
pub mod models;
pub mod state;

pub use state::{can_transition, ItemState, TransitionError, TRANSITIONS};
