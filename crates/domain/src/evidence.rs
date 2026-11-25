//! 证据策略——「状态变了但没照片」这条铁律领域化。
//!
//! 数据库里的 `yucun_evidence_min()` 只数「几份」，这是最后一道防线。
//! 但真正的业务规则更严：揽收必须有客户签字，跨城调拨必须有封条照，
//! 交还必须有双方签字和验收照。份数对但类型错，在领域层就要被拒。
//!
//! 为什么分两层：
//!   · 数据库数份数 —— 防止绕过应用层直接写库的脏数据
//!   · 领域层管类型 —— 表达「这张照片必须是封条照，不是随便一张图」
//! 类型规则不进数据库，是因为它是业务语义，不是数据完整性。

use crate::ItemState;
use std::collections::BTreeSet;
use std::fmt;

/// 证据种类。与 SQL 的 evidence_type 枚举逐字对齐。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EvidenceKind {
    /// 现场照片
    Photo,
    /// 签字（客户 / 双方）
    Signature,
    /// 温湿度传感器读数
    Sensor,
    /// 单据（报案回执、定责单、合同）
    Doc,
    /// 封条照（贴封 / 验封 / 拆封那一刻）
    Seal,
}

impl EvidenceKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            EvidenceKind::Photo => "photo",
            EvidenceKind::Signature => "signature",
            EvidenceKind::Sensor => "sensor",
            EvidenceKind::Doc => "doc",
            EvidenceKind::Seal => "seal",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "photo" => Some(Self::Photo),
            "signature" => Some(Self::Signature),
            "sensor" => Some(Self::Sensor),
            "doc" => Some(Self::Doc),
            "seal" => Some(Self::Seal),
            _ => None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            EvidenceKind::Photo => "照片",
            EvidenceKind::Signature => "签字",
            EvidenceKind::Sensor => "传感器记录",
            EvidenceKind::Doc => "单据",
            EvidenceKind::Seal => "封条照",
        }
    }
}

/// 进入某个状态必需的证据类型集合。空集合 = 该状态不强制证据。
///
/// 与 SQL 的 `yucun_evidence_min()` 对照：份数一致，类型更严。
/// 例如 transferring 数据库要 2 份，这里要求「照片 + 封条照」——
/// 随便两张照片过不了领域层这一关。
pub struct EvidencePolicy;

impl EvidencePolicy {
    pub fn required(to: ItemState) -> &'static [EvidenceKind] {
        match to {
            ItemState::Created => &[],
            ItemState::Picked => &[EvidenceKind::Photo, EvidenceKind::Signature],
            ItemState::InHot => &[EvidenceKind::Photo],
            ItemState::Transferring => &[EvidenceKind::Photo, EvidenceKind::Seal],
            ItemState::InCold => &[EvidenceKind::Photo],
            ItemState::Returning => &[EvidenceKind::Photo, EvidenceKind::Signature],
            ItemState::Returned => &[EvidenceKind::Photo, EvidenceKind::Signature],
            ItemState::Damaged => &[EvidenceKind::Photo, EvidenceKind::Doc],
            ItemState::Lost => &[EvidenceKind::Doc],
            ItemState::Disposed => &[EvidenceKind::Doc, EvidenceKind::Signature],
        }
    }

    /// 这个状态至少要几份证据（与 SQL yucun_evidence_min 对齐）。
    pub fn min_count(to: ItemState) -> usize {
        Self::required(to).len()
    }

    /// 校验：给出的一组证据类型，是否满足进入目标状态的要求。
    /// 缺失的类型会写进错误里，调用方可以直接把这句话显示给操作员。
    pub fn check(to: ItemState, provided: &[EvidenceKind]) -> Result<(), EvidenceGap> {
        let need = Self::required(to);
        if need.is_empty() {
            return Ok(());
        }
        let have: BTreeSet<EvidenceKind> = provided.iter().copied().collect();
        let missing: Vec<EvidenceKind> = need
            .iter()
            .copied()
            .filter(|k| !have.contains(k))
            .collect();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(EvidenceGap {
                to,
                missing,
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceGap {
    pub to: ItemState,
    pub missing: Vec<EvidenceKind>,
}

impl fmt::Display for EvidenceGap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kinds: Vec<&str> = self.missing.iter().map(|k| k.label_zh()).collect();
        write!(
            f,
            "进入「{}」还缺这些证据：{}",
            self.to.label_zh(),
            kinds.join("、")
        )
    }
}

impl std::error::Error for EvidenceGap {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 揽收必须有客户签字() {
        let only_photo = [EvidenceKind::Photo];
        let gap = EvidencePolicy::check(ItemState::Picked, &only_photo).unwrap_err();
        assert_eq!(gap.missing, vec![EvidenceKind::Signature]);
        let both = [EvidenceKind::Photo, EvidenceKind::Signature];
        assert!(EvidencePolicy::check(ItemState::Picked, &both).is_ok());
    }

    #[test]
    fn 跨城调拨必须有封条照() {
        let two_photos = [EvidenceKind::Photo, EvidenceKind::Photo];
        let gap = EvidencePolicy::check(ItemState::Transferring, &two_photos).unwrap_err();
        assert_eq!(gap.missing, vec![EvidenceKind::Seal], "两张照片不能冒充封条照");
    }

    #[test]
    fn 交还必须有双方签字() {
        let gap = EvidencePolicy::check(ItemState::Returned, &[EvidenceKind::Photo]).unwrap_err();
        assert!(gap.missing.contains(&EvidenceKind::Signature));
    }

    #[test]
    fn 份数要求与数据库对齐() {
        // 这些数字必须和 migrations/0001_init.sql 的 yucun_evidence_min 一致
        assert_eq!(EvidencePolicy::min_count(ItemState::Picked), 2);
        assert_eq!(EvidencePolicy::min_count(ItemState::InHot), 1);
        assert_eq!(EvidencePolicy::min_count(ItemState::Transferring), 2);
        assert_eq!(EvidencePolicy::min_count(ItemState::InCold), 1);
        assert_eq!(EvidencePolicy::min_count(ItemState::Returning), 2);
        assert_eq!(EvidencePolicy::min_count(ItemState::Returned), 2);
    }

    #[test]
    fn 每种证据类型都能解析和打印() {
        for kind in [
            EvidenceKind::Photo,
            EvidenceKind::Signature,
            EvidenceKind::Sensor,
            EvidenceKind::Doc,
            EvidenceKind::Seal,
        ] {
            assert_eq!(EvidenceKind::parse(kind.as_str()), Some(kind));
            assert!(!kind.label_zh().is_empty());
        }
    }
}
