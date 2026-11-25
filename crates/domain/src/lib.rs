//! 隅存 · 领域层
//!
//! 整个系统的心脏。这里只有业务规则，没有数据库、没有 HTTP、没有 async。
//! 依赖数：零。它能在没有任何外部设施的环境里被编译、被测试、被 Lean 规约对齐。
//!
//! 四块不变量：
//!   · state    —— 物品状态机，谁也不能跳过流程
//!   · seal     —— 封条生命周期，开箱必须留痕、必须换新号
//!   · evidence —— 每个状态必须挂哪几类证据，不只是「几张」
//!   · chain    —— 哈希链结构验证，客户能当场算一遍
//!
//! 权威定义仍在 `migrations/0001_init.sql`；本层是它的纯逻辑镜像，
//! 两边由 `tests/schema_matches.rs` 对齐，改一边忘另一边就红。

pub mod chain;
pub mod evidence;
pub mod seal;
pub mod state;

pub use chain::{verify_structure, ChainError, ChainLink};
pub use evidence::{EvidenceKind, EvidencePolicy};
pub use seal::{Seal, SealError, SealEvent};
pub use state::{can_transition, transition, ItemState, TransitionError, TRANSITIONS};
