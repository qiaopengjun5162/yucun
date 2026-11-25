//! 隅存 · 兼容层
//!
//! 真正的实现按 Clean Architecture 拆在四个 crate 里：
//!   domain（纯规则） ← app（用例） → store（Postgres） ← api（HTTP）
//! 本 crate 只做 re-export，让历史路径 `yucun::api::router`、`yucun::ItemState` 继续可用，
//! 也让 tests/ 下的集成测试无需改动。新代码请直接依赖对应的子 crate。
//!
//! 依赖方向严格向内：domain 零依赖；app 依赖 domain + store；
//! api 依赖 app + store + domain；store 只依赖 sqlx 系列，不认识 HTTP。

pub use yucun_domain as domain;
pub use yucun_domain::{can_transition, ItemState, TransitionError, TRANSITIONS};

pub mod api {
    pub use yucun_api::*;
}

pub mod db {
    pub use yucun_store::db::*;
}

pub use yucun_app as app;
pub use yucun_store as store;
