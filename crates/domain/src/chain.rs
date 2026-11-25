//! 哈希链结构验证——客户能当场算一遍的那部分。
//!
//! 一个容易被忽略的真相：单条记录自己证明自己是没有意义的。
//! hash 是根据内容算的，改内容会重算 hash，篡改者手里自然拿着一个自洽的假 hash。
//! 真正暴露篡改痕迹的是**链条**：第 N 条记录的 prev_hash 必须等于第 N-1 条的 hash。
//! 改了前面任何一条，后面每一条都对不上。
//!
//! 本模块只做「结构验证」——seq 连续、prev_hash 首尾相接、首条是 GENESIS。
//! 内容哈希的重算在数据库侧（`yucun_movement_hash`），那里有 pgcrypto。
//! 本层零依赖，纯函数，输入一组链节点，输出第一个断点。

use std::fmt;

/// 首条流转的固定前驱。
pub const GENESIS: &str = "GENESIS";

/// 链上的一个节点。只需要三样东西就能验证结构。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainLink {
    pub seq: i32,
    pub prev_hash: String,
    pub hash: String,
}

/// 链条断点。客户看到的错误就来自这里。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChainError {
    /// 空链：物品还没有任何流转
    Empty,
    /// seq 从 1 开始
    FirstSeqWrong { got: i32 },
    /// 首条 prev_hash 必须是 GENESIS
    FirstPrevWrong { got: String },
    /// seq 跳号，中间有记录被删
    SeqGap { expected: i32, got: i32 },
    /// prev_hash 与上一条 hash 不符，前面某条被改过
    BrokenPrev { at_seq: i32 },
    /// hash 字段本身是空的
    EmptyHash { at_seq: i32 },
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChainError::Empty => write!(f, "这条链是空的：物品还没有任何流转记录"),
            ChainError::FirstSeqWrong { got } => {
                write!(f, "首条流转的序号应该是 1，实际是 {got}")
            }
            ChainError::FirstPrevWrong { got } => {
                write!(f, "首条流转的前驱应该是 {GENESIS}，实际是 {got}")
            }
            ChainError::SeqGap { expected, got } => {
                write!(f, "序号跳号：期望 {expected}，实际 {got}（中间有记录被删）")
            }
            ChainError::BrokenPrev { at_seq } => {
                write!(f, "第 {at_seq} 条的前驱哈希与上一条不符（前面某条被改过）")
            }
            ChainError::EmptyHash { at_seq } => write!(f, "第 {at_seq} 条的哈希是空的"),
        }
    }
}

impl std::error::Error for ChainError {}

/// 验证链条结构。返回第一个断点，全部正常返回 Ok(())。
///
/// 注意这里**不重算内容哈希**——那需要 sha256 和完整的字段拼接规则，
/// 由数据库函数 `yucun_verify_chain()` 负责。本函数验证的是「任何人都能看懂的连续性」，
/// 它不依赖密码学库，客户用一张纸也能照着核对。
pub fn verify_structure<'a, I>(links: I) -> Result<(), ChainError>
where
    I: IntoIterator<Item = &'a ChainLink>,
{
    let mut prev_hash = GENESIS.to_string();
    let mut any = false;

    for (idx, link) in links.into_iter().enumerate() {
        // 期望序号由位置派生，不用手动计数器——链条必须严格 1,2,3… 无跳号。
        let expected_seq = idx as i32 + 1;
        if !any {
            any = true;
            if link.seq != 1 {
                return Err(ChainError::FirstSeqWrong { got: link.seq });
            }
            if link.prev_hash != GENESIS {
                return Err(ChainError::FirstPrevWrong {
                    got: link.prev_hash.clone(),
                });
            }
        } else if link.seq != expected_seq {
            return Err(ChainError::SeqGap {
                expected: expected_seq,
                got: link.seq,
            });
        }

        if link.hash.is_empty() {
            return Err(ChainError::EmptyHash { at_seq: link.seq });
        }
        if link.prev_hash != prev_hash {
            return Err(ChainError::BrokenPrev { at_seq: link.seq });
        }

        prev_hash = link.hash.clone();
    }

    if !any {
        Err(ChainError::Empty)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(seq: i32, prev: &str, hash: &str) -> ChainLink {
        ChainLink {
            seq,
            prev_hash: prev.into(),
            hash: hash.into(),
        }
    }

    #[test]
    fn 完整链条通过() {
        let links = [
            link(1, GENESIS, "h1"),
            link(2, "h1", "h2"),
            link(3, "h2", "h3"),
        ];
        assert!(verify_structure(&links).is_ok());
    }

    #[test]
    fn 空链报错() {
        let links: [ChainLink; 0] = [];
        assert_eq!(verify_structure(&links), Err(ChainError::Empty));
    }

    #[test]
    fn 首条序号不是一被拒绝() {
        let links = [link(0, GENESIS, "h1")];
        assert_eq!(
            verify_structure(&links),
            Err(ChainError::FirstSeqWrong { got: 0 })
        );
    }

    #[test]
    fn 首条前驱不是创世被拒绝() {
        let links = [link(1, "fake", "h1")];
        assert!(matches!(
            verify_structure(&links),
            Err(ChainError::FirstPrevWrong { .. })
        ));
    }

    #[test]
    fn 跳号被拒绝() {
        let links = [link(1, GENESIS, "h1"), link(3, "h1", "h3")];
        assert_eq!(
            verify_structure(&links),
            Err(ChainError::SeqGap {
                expected: 2,
                got: 3
            })
        );
    }

    #[test]
    fn 前驱断裂被拒绝() {
        // 第 1 条内容是自洽的（哪怕 hash 是假的），但第 2 条的 prev 对不上
        let links = [link(1, GENESIS, "h1"), link(2, "tampered", "h2")];
        assert_eq!(
            verify_structure(&links),
            Err(ChainError::BrokenPrev { at_seq: 2 })
        );
    }

    #[test]
    fn 报出第一个断点而不是全部() {
        let links = [
            link(1, GENESIS, "h1"),
            link(2, "wrong", "h2"),
            link(3, "also_wrong", "h3"),
        ];
        assert_eq!(
            verify_structure(&links),
            Err(ChainError::BrokenPrev { at_seq: 2 })
        );
    }
}
