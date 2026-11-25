//! 隅存 · 基础设施层
//!
//! 职责：把领域对象持久化到 Postgres，并原子地执行保管链写入。
//! 本层不认识 HTTP（没有 axum），也不做业务判断（那些在 app / domain）。
//!
//! 三个模块：
//!   · db    —— 连接池
//!   · error —— 纯错误类型 + SQLSTATE 分类（不决定 HTTP 状态码）
//!   · repo  —— 全部 SQL，事务边界在 append_transition

pub mod db;
pub mod error;
pub mod repo;

pub use db::{connect, Db};
pub use error::{ErrorKind, StoreError, StoreResult};
