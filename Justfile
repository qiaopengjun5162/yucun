# 常用命令一览：just <recipe>（没装 just 就直接照着命令敲）
# 安装：cargo install just

# 提交前跑这个，等同于 CI
check:
    ./scripts/check-all.sh

fmt:
    cargo fmt --all

lint:
    cargo clippy --workspace --all-targets --locked -- -D warnings

test:
    cargo test --workspace --locked

# 需要本地 Postgres；用 DATABASE_URL 指定连接串
e2e:
    cargo test --test e2e --locked 完整生命周期 -- --exact --nocapture

# 数据库冒烟：把三条铁律跑一遍（2 条正常 + 5 条负例 + 篡改演示）
smoke:
    psql -d yucun_dev -f migrations/0001_init.sql
    psql -d yucun_dev -f scripts/smoke.sql

lean:
    lean lean/Spec.lean

run:
    cargo run
