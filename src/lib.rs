//! 隅存 · 领域模型
//!
//! 这里只放「业务规则本身」，不碰 HTTP、不碰数据库、不碰小程序。
//! 规则只有一份：`migrations/0001_init.sql` 里的状态转移表。
//! 本模块是它的 Rust 镜像，`tests/schema_matches.rs` 会在每次 `cargo test`
//! 时把两边逐条比对，任何一边改了另一边没改，CI 立刻红。

pub mod state;

pub use state::{can_transition, ItemState, TransitionError, TRANSITIONS};
