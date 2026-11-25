//! 物品状态机 —— 12 个状态转移，一条都不能多，一条都不能少。
//!
//! 权威定义在 `migrations/0001_init.sql` 的 `yucun_transition_ok()`。
//! 这里是它的 Rust 镜像，两边由 `tests/schema_matches.rs` 强制对齐。
//!
//! 三条来自 `lean/Spec.lean` 的定理，在这里落成测试：
//!   · 只有「已申请取回」能到「已归还」  →  客户没开口，东西不可能被交出去
//!   · 「在途」永远到不了「已归还」      →  路上的东西不交付
//!   · 已归还 / 已处置是终态            →  没有回头路，反悔要开新单

use std::fmt;

/// 物品的全部状态。字符串必须与 SQL 枚举字面量逐字一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ItemState {
    /// 下单，还没见面
    Created,
    /// 已从客户手上取走，在车上
    Picked,
    /// 在热仓，可即时取
    InHot,
    /// 在途（跨城调拨 / 送回客户途中）
    Transferring,
    /// 在冷仓，需预约调取
    InCold,
    /// 已申请取回，正在送回
    Returning,
    /// 已交还客户（终态）
    Returned,
    /// 损坏待定责
    Damaged,
    /// 灭失待理赔
    Lost,
    /// 已处置（终态）
    Disposed,
}

/// 允许的状态转移。与 SQL 里的 `values` 表一一对应，顺序也一致。
pub const TRANSITIONS: &[(ItemState, ItemState)] = &[
    (ItemState::Created, ItemState::Picked),
    (ItemState::Picked, ItemState::InHot),
    (ItemState::InHot, ItemState::Transferring),
    (ItemState::InHot, ItemState::Returning),
    (ItemState::InHot, ItemState::Damaged),
    (ItemState::InHot, ItemState::Lost),
    (ItemState::Transferring, ItemState::InCold),
    (ItemState::Transferring, ItemState::InHot),
    (ItemState::Transferring, ItemState::Damaged),
    (ItemState::Transferring, ItemState::Lost),
    (ItemState::InCold, ItemState::Transferring),
    (ItemState::InCold, ItemState::Returning),
    (ItemState::InCold, ItemState::Damaged),
    (ItemState::InCold, ItemState::Lost),
    (ItemState::Returning, ItemState::Returned),
    (ItemState::Returning, ItemState::Damaged),
    (ItemState::Returning, ItemState::Lost),
    (ItemState::Damaged, ItemState::Returning),
    (ItemState::Damaged, ItemState::Disposed),
    (ItemState::Lost, ItemState::Disposed),
];

impl ItemState {
    /// 全部状态，顺序与 SQL 枚举声明一致。
    pub const ALL: [ItemState; 10] = [
        ItemState::Created,
        ItemState::Picked,
        ItemState::InHot,
        ItemState::Transferring,
        ItemState::InCold,
        ItemState::Returning,
        ItemState::Returned,
        ItemState::Damaged,
        ItemState::Lost,
        ItemState::Disposed,
    ];

    /// 与 SQL 枚举字面量一致的字符串。写库、写日志都用它。
    pub const fn as_str(self) -> &'static str {
        match self {
            ItemState::Created => "created",
            ItemState::Picked => "picked",
            ItemState::InHot => "in_hot",
            ItemState::Transferring => "transferring",
            ItemState::InCold => "in_cold",
            ItemState::Returning => "returning",
            ItemState::Returned => "returned",
            ItemState::Damaged => "damaged",
            ItemState::Lost => "lost",
            ItemState::Disposed => "disposed",
        }
    }

    pub fn parse(s: &str) -> Option<ItemState> {
        ItemState::ALL.into_iter().find(|st| st.as_str() == s)
    }

    /// 给界面用的中文。界面上不许各自写一套，统统从这里取。
    pub const fn label_zh(self) -> &'static str {
        match self {
            ItemState::Created => "待揽收",
            ItemState::Picked => "已取走",
            ItemState::InHot => "热仓在库",
            ItemState::Transferring => "运输中",
            ItemState::InCold => "冷仓在库",
            ItemState::Returning => "送回中",
            ItemState::Returned => "已交还",
            ItemState::Damaged => "损坏待定责",
            ItemState::Lost => "灭失待理赔",
            ItemState::Disposed => "已处置",
        }
    }

    /// 终态：没有出边。反悔只能开新单，不能把记录改回去。
    pub const fn is_terminal(self) -> bool {
        matches!(self, ItemState::Returned | ItemState::Disposed)
    }

    /// 这个状态的物品，还能往哪走。
    pub fn next_states(self) -> impl Iterator<Item = ItemState> {
        TRANSITIONS
            .iter()
            .filter(move |(from, _)| *from == self)
            .map(|(_, to)| *to)
    }
}

impl fmt::Display for ItemState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label_zh())
    }
}

/// 一次状态转移是否合法。
pub fn can_transition(from: ItemState, to: ItemState) -> bool {
    TRANSITIONS.iter().any(|&(f, t)| f == from && t == to)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitionError {
    pub from: ItemState,
    pub to: ItemState,
}

impl fmt::Display for TransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "非法状态转移：{}（{}）→ {}（{}）",
            self.from.label_zh(),
            self.from.as_str(),
            self.to.label_zh(),
            self.to.as_str()
        )
    }
}

impl std::error::Error for TransitionError {}

/// 唯一的状态变更入口。数据库那一侧还有触发器兜底，这里是第一道。
pub fn transition(from: ItemState, to: ItemState) -> Result<ItemState, TransitionError> {
    if can_transition(from, to) {
        Ok(to)
    } else {
        Err(TransitionError { from, to })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 转移表之外的一律拒绝() {
        for &from in &ItemState::ALL {
            for &to in &ItemState::ALL {
                let allowed = TRANSITIONS.contains(&(from, to));
                assert_eq!(
                    can_transition(from, to),
                    allowed,
                    "{from:?} → {to:?} 与转移表不一致"
                );
            }
        }
    }

    #[test]
    fn 状态字符串与编号唯一() {
        let mut seen = std::collections::HashSet::new();
        for st in ItemState::ALL {
            assert!(
                seen.insert(st.as_str()),
                "重复的状态字符串：{}",
                st.as_str()
            );
            assert_eq!(ItemState::parse(st.as_str()), Some(st));
        }
        assert_eq!(seen.len(), 10);
    }

    /// Lean: no_skip_to_returned
    #[test]
    fn 只有已申请取回才能交还() {
        for &from in &ItemState::ALL {
            if can_transition(from, ItemState::Returned) {
                assert_eq!(
                    from,
                    ItemState::Returning,
                    "客户没申请取回，东西不能被交出去"
                );
            }
        }
    }

    /// Lean: transferring_cannot_return
    #[test]
    fn 在途的物品不会直接到已交还() {
        assert!(!can_transition(
            ItemState::Transferring,
            ItemState::Returned
        ));
        assert!(ItemState::Transferring
            .next_states()
            .all(|to| to != ItemState::Returned));
    }

    #[test]
    fn 终态没有出边() {
        for st in ItemState::ALL {
            assert_eq!(
                st.is_terminal(),
                st.next_states().count() == 0,
                "{st:?} 的终态标记与转移表不符"
            );
        }
    }

    /// 任何非终态都必须有路可走，否则物品会被永久卡住（这是线上最常见的死锁）
    #[test]
    fn 没有死路状态() {
        for st in ItemState::ALL {
            if !st.is_terminal() {
                assert!(
                    st.next_states().count() > 0,
                    "{st:?} 没有任何出边，物品会永久卡在这个状态"
                );
            }
        }
    }

    #[test]
    fn 每个状态都能从待揽收走到() {
        // 一个简单的可达性检查：从 Created 出发 BFS，应覆盖除终态外的全部状态
        let mut seen = vec![ItemState::Created];
        let mut i = 0;
        while i < seen.len() {
            for next in seen[i].next_states() {
                if !seen.contains(&next) {
                    seen.push(next);
                }
            }
            i += 1;
        }
        for st in ItemState::ALL {
            assert!(seen.contains(&st), "{st:?} 从待揽收不可达");
        }
    }
}
