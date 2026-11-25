## 改了什么

<!-- 一两句说清楚，不要贴 diff -->

## 为什么改

<!-- 对应的问题 / 决定；涉及口径的改动要说明依据（法条、规约第几条） -->

## 怎么验证

<!-- 贴本地跑过的命令与结果，例如 cargo test --workspace -->

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] `cargo test --workspace --locked`

## 口径检查（改到 domain / lean / migrations 时必填）

- [ ] 没有让 `item.state` 绕过 `movement` 被直接改写
- [ ] `movement` / `evidence` 仍然只增不改不删
- [ ] 证据类型/份数策略没有放宽（只增严，不减严）
- [ ] 若改了 `lean/Spec.lean`，已在 v4.35 下编译通过且零 sorry
- [ ] 若改了 schema，`scripts/smoke.sql` 的负例仍然被拦住
