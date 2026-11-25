//! 封条生命周期——两毛钱的封条，是整个项目最重要的一条信任规则。
//!
//! 客户真正担心的不是「你知道我存了一把琴」，而是「你能在我不知道的时候打开它」。
//! 前者是信息问题，靠制度（验视不留明细）解决；后者是控制权问题，靠封条解决。
//!
//! 不变量（违反任何一条，物品都不该被交付）：
//!   1. 一个封条号一旦贴出，只有三种结局：完好验封、拆封、作废。
//!   2. 拆封必须记录「谁 / 何时 / 为什么」——没有理由的拆封等于蓄意。
//!   3. 拆封后必须换上新号，新旧号都要留痕；旧号永不复用。
//!   4. 客户取件时第一步是核对封条号，不是开箱。号对不上就是事故。
//!
//! 这一层是纯状态机，不碰数据库。数据库负责把事件持久化，本层负责「什么算合法」。

use std::fmt;

/// 封条的生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealState {
    /// 已贴封，未拆。唯一「可信完好」的状态。
    Intact,
    /// 已拆封，等待换新号。此时物品处于争议态，不能交付。
    Broken,
    /// 已换新号，重新完好。旧号永远停在 Broken。
    Replaced,
    /// 作废（贴错、脏污、客户拒收）。旧号不再使用。
    Void,
}

/// 封条上发生的事件。每条事件都要能对应数据库里一条 evidence。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SealEvent {
    /// 贴封：换新箱或第一次封装。
    Attach { code: String, operator: String },
    /// 验封：拍照核对号，确认完好。不做这个，不能交付。
    Verify { code: String, operator: String },
    /// 拆封：必须给出理由。理由为空是非法事件。
    Break {
        code: String,
        operator: String,
        reason: String,
    },
    /// 换封：拆封之后绑定新号。
    Replace {
        old_code: String,
        new_code: String,
        operator: String,
    },
    /// 作废：贴错或客户拒收。
    Void { code: String, operator: String },
}

/// 封条聚合：一个号 + 它当前的状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seal {
    pub code: String,
    pub state: SealState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealError {
    pub message: String,
}

impl SealError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for SealError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SealError {}

impl Seal {
    /// 贴出一张新封条。号不能为空。
    pub fn attach(code: impl Into<String>) -> Result<Self, SealError> {
        let code = code.into();
        if code.trim().is_empty() {
            return Err(SealError::new("封条号不能为空"));
        }
        Ok(Self {
            code,
            state: SealState::Intact,
        })
    }

    /// 这张封条现在是否「可信完好」——客户取件前唯一的放行条件。
    pub fn is_trustworthy(&self) -> bool {
        self.state == SealState::Intact || self.state == SealState::Replaced
    }

    /// 应用一个事件，返回新的封条状态。
    /// 这是纯函数：失败时原状态不变，调用方不会拿到半更新对象。
    pub fn apply(&self, event: &SealEvent) -> Result<Seal, SealError> {
        if !event.code_matches(&self.code) {
            return Err(SealError::new(format!(
                "封条号不符：这条记录属于 {}，事件指向 {}",
                self.code,
                event.primary_code()
            )));
        }
        if event.requires_operator() && event.operator().trim().is_empty() {
            return Err(SealError::new("封条事件必须记录经手人"));
        }

        match (self.state, event) {
            (SealState::Intact, SealEvent::Verify { .. }) => Ok(self.clone()),
            (SealState::Replaced, SealEvent::Verify { .. }) => Ok(self.clone()),
            (SealState::Intact, SealEvent::Break { reason, .. }) => {
                if reason.trim().is_empty() {
                    return Err(SealError::new("拆封必须写明理由，空理由视同蓄意"));
                }
                Ok(Seal {
                    code: self.code.clone(),
                    state: SealState::Broken,
                })
            }
            (SealState::Broken, SealEvent::Replace { new_code, .. }) => {
                if new_code.trim().is_empty() || new_code == &self.code {
                    return Err(SealError::new("新封条号不能为空，也不能复用旧号"));
                }
                Ok(Seal {
                    code: new_code.clone(),
                    state: SealState::Replaced,
                })
            }
            (SealState::Intact, SealEvent::Void { .. }) => Ok(Seal {
                code: self.code.clone(),
                state: SealState::Void,
            }),
            (state, event) => Err(SealError::new(format!(
                "非法封条事件：{} 状态下不能执行 {}",
                state.label(),
                event.label()
            ))),
        }
    }
}

impl SealState {
    pub fn label(self) -> &'static str {
        match self {
            SealState::Intact => "完好",
            SealState::Broken => "已拆待换",
            SealState::Replaced => "已换新",
            SealState::Void => "已作废",
        }
    }
}

impl SealEvent {
    pub fn label(&self) -> &'static str {
        match self {
            SealEvent::Attach { .. } => "贴封",
            SealEvent::Verify { .. } => "验封",
            SealEvent::Break { .. } => "拆封",
            SealEvent::Replace { .. } => "换封",
            SealEvent::Void { .. } => "作废",
        }
    }

    fn code_matches(&self, code: &str) -> bool {
        match self {
            SealEvent::Attach { code: c, .. }
            | SealEvent::Verify { code: c, .. }
            | SealEvent::Break { code: c, .. }
            | SealEvent::Void { code: c, .. }
            | SealEvent::Replace { old_code: c, .. } => c == code,
        }
    }

    fn primary_code(&self) -> &str {
        match self {
            SealEvent::Attach { code, .. }
            | SealEvent::Verify { code, .. }
            | SealEvent::Break { code, .. }
            | SealEvent::Void { code, .. }
            | SealEvent::Replace { new_code: code, .. } => code,
        }
    }

    fn operator(&self) -> &str {
        match self {
            SealEvent::Attach { operator, .. }
            | SealEvent::Verify { operator, .. }
            | SealEvent::Break { operator, .. }
            | SealEvent::Replace { operator, .. }
            | SealEvent::Void { operator, .. } => operator,
        }
    }

    fn requires_operator(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 新封条默认完好() {
        let seal = Seal::attach("CW-000137").unwrap();
        assert!(seal.is_trustworthy());
        assert_eq!(seal.state, SealState::Intact);
    }

    #[test]
    fn 拆封必须写理由() {
        let seal = Seal::attach("CW-000137").unwrap();
        let bad = SealEvent::Break {
            code: "CW-000137".into(),
            operator: "张某".into(),
            reason: "  ".into(),
        };
        assert!(seal.apply(&bad).is_err(), "空理由的拆封必须被拒绝");
        let ok = SealEvent::Break {
            code: "CW-000137".into(),
            operator: "张某".into(),
            reason: "客户申请取回，当面验视".into(),
        };
        let after = seal.apply(&ok).unwrap();
        assert_eq!(after.state, SealState::Broken);
        assert!(!after.is_trustworthy(), "已拆的封条不可信");
    }

    #[test]
    fn 拆封后必须换号才能恢复可信() {
        let seal = Seal::attach("CW-000137").unwrap();
        let broken = seal
            .apply(&SealEvent::Break {
                code: "CW-000137".into(),
                operator: "张某".into(),
                reason: "跨城调拨出库".into(),
            })
            .unwrap();
        let reused = SealEvent::Replace {
            old_code: "CW-000137".into(),
            new_code: "CW-000137".into(),
            operator: "李某".into(),
        };
        assert!(broken.apply(&reused).is_err(), "不能复用旧封条号");
        let fresh = SealEvent::Replace {
            old_code: "CW-000137".into(),
            new_code: "CW-000138".into(),
            operator: "李某".into(),
        };
        let after = broken.apply(&fresh).unwrap();
        assert_eq!(after.code, "CW-000138");
        assert!(after.is_trustworthy());
    }

    #[test]
    fn 拆封状态下不能直接验封放行() {
        let broken = Seal::attach("CW-000137")
            .unwrap()
            .apply(&SealEvent::Break {
                code: "CW-000137".into(),
                operator: "张某".into(),
                reason: "出库".into(),
            })
            .unwrap();
        let verify = SealEvent::Verify {
            code: "CW-000137".into(),
            operator: "王某".into(),
        };
        assert!(broken.apply(&verify).is_err(), "没换号的拆封不能验封放行");
    }

    #[test]
    fn 封条号不符的事件被拒绝() {
        let seal = Seal::attach("CW-000137").unwrap();
        let verify = SealEvent::Verify {
            code: "CW-999999".into(),
            operator: "王某".into(),
        };
        assert!(seal.apply(&verify).is_err());
    }

    #[test]
    fn 事件必须记录经手人() {
        let seal = Seal::attach("CW-000137").unwrap();
        let verify = SealEvent::Verify {
            code: "CW-000137".into(),
            operator: "  ".into(),
        };
        assert!(seal.apply(&verify).is_err());
    }
}
