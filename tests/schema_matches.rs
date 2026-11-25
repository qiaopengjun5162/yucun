//! SQL 与 Rust 的对齐测试。
//!
//! 状态机这种东西，最危险的不是写错，是「写了两份，改了一份」。
//! 这个测试把 `migrations/0001_init.sql` 当权威，解析它的枚举和转移表，
//! 和 `src/state.rs` 逐条比对。任一边改了另一边没改，`cargo test` 直接红。
//!
//! 它不连数据库，只读文件——所以 CI 里不需要起 Postgres 就能跑。

use std::collections::BTreeSet;
use std::path::PathBuf;

use yucun::{ItemState, TRANSITIONS};

fn migration_sql() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("migrations")
        .join("0001_init.sql");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不到 {}：{e}", path.display()))
}

/// 取出文本里所有单引号包起来的内容。
fn quoted_strings(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(start) = rest.find('\'') {
        let after = &rest[start + 1..];
        match after.find('\'') {
            Some(end) => {
                out.push(after[..end].to_string());
                rest = &after[end + 1..];
            }
            None => break,
        }
    }
    out
}

/// 截取 `marker` 之后、到 `end_marker` 之前的一段。
fn slice_between<'a>(s: &'a str, marker: &str, end_marker: &str) -> &'a str {
    let start = s
        .find(marker)
        .unwrap_or_else(|| panic!("SQL 里找不到 {marker}"));
    let after = &s[start..];
    let end = after
        .find(end_marker)
        .unwrap_or_else(|| panic!("{marker} 之后找不到 {end_marker}"));
    &after[..end]
}

#[test]
fn sql_枚举与_rust_枚举一致() {
    let sql = migration_sql();
    let block = slice_between(&sql, "create type item_state as enum (", ");");
    let sql_states: BTreeSet<String> = quoted_strings(block).into_iter().collect();

    let rust_states: BTreeSet<String> = ItemState::ALL
        .iter()
        .map(|s| s.as_str().to_string())
        .collect();

    assert_eq!(
        sql_states, rust_states,
        "SQL 的 item_state 枚举与 src/state.rs 不一致"
    );

    // 顺序也要一致：枚举序号会进哈希，顺序变了历史记录的 hash 全部失效
    let sql_order: Vec<String> = quoted_strings(block);
    let rust_order: Vec<String> = ItemState::ALL
        .iter()
        .map(|s| s.as_str().to_string())
        .collect();
    assert_eq!(
        sql_order, rust_order,
        "枚举顺序不一致，会改变已有记录的 hash"
    );
}

#[test]
fn sql_转移表与_rust_转移表一致() {
    let sql = migration_sql();
    let block = slice_between(&sql, "create function yucun_transition_ok", "$$;");
    let names = quoted_strings(block);
    assert_eq!(
        names.len() % 2,
        0,
        "转移表的引号字符串个数是奇数，解析可能有问题：{names:?}"
    );

    let mut sql_pairs: BTreeSet<(ItemState, ItemState)> = BTreeSet::new();
    for pair in names.chunks(2) {
        let from = ItemState::parse(&pair[0])
            .unwrap_or_else(|| panic!("SQL 里出现 Rust 不认识的状态：{}", pair[0]));
        let to = ItemState::parse(&pair[1])
            .unwrap_or_else(|| panic!("SQL 里出现 Rust 不认识的状态：{}", pair[1]));
        assert!(
            sql_pairs.insert((from, to)),
            "SQL 转移表里重复了一条：{from:?} → {to:?}"
        );
    }

    let rust_pairs: BTreeSet<(ItemState, ItemState)> = TRANSITIONS.iter().copied().collect();

    let only_sql: Vec<_> = sql_pairs.difference(&rust_pairs).collect();
    let only_rust: Vec<_> = rust_pairs.difference(&sql_pairs).collect();

    assert!(
        only_sql.is_empty() && only_rust.is_empty(),
        "转移表不一致\n  SQL 独有：{only_sql:?}\n  Rust 独有：{only_rust:?}"
    );
}

#[test]
fn rust_里声明的中文标签覆盖全部状态() {
    for st in ItemState::ALL {
        assert!(!st.label_zh().is_empty(), "{st:?} 没有中文标签");
        assert!(
            !st.label_zh().contains("todo"),
            "{st:?} 的中文标签还是占位符"
        );
    }
}
