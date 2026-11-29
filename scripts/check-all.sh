#!/usr/bin/env bash
# 提交前一键自检：把 CI 的每一道关都在本地跑一遍。
# 用法： ./scripts/check-all.sh          （离线，跳过 e2e）
#        DATABASE_URL=postgres://... ./scripts/check-all.sh   （含真库 e2e）
set -euo pipefail
cd "$(dirname "$0")/.."

echo "==> 1/9 fmt"
cargo fmt --all -- --check

echo "==> 2/9 clippy"
cargo clippy --workspace --all-targets --locked -- -D warnings

echo "==> 3/9 test (offline)"
cargo test --workspace --locked

echo "==> 4/9 e2e"
if [[ -n "${DATABASE_URL:-}" ]]; then
  cargo test --test e2e --locked 完整生命周期 -- --exact --nocapture
else
  echo "   跳过：未设 DATABASE_URL（设上即跑真库端到端）"
fi

echo "==> 5/9 lean spec"
if command -v lean >/dev/null 2>&1; then
  lean lean/Spec.lean
  if grep -nE '\b(sorry|axiom|admit)\b' lean/Spec.lean; then
    echo "Spec.lean 含未证明占位" >&2
    exit 1
  fi
  echo "   Lean 规约编译通过且零 sorry"
else
  echo "   跳过：未装 lean（CI 里必跑）"
fi

echo "==> 6/9 docs"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked

echo "==> 7/9 客户自验算法"
if command -v node >/dev/null 2>&1; then
  node web/verify.test.js
else
  echo "   跳过：未装 node（CI 里必跑）"
fi

echo "==> 8/9 文档拼写（typos，借鉴 tyrchen/rust-lib-template）"
if command -v typos >/dev/null 2>&1; then
  typos
  echo "   typos 通过"
else
  echo "   跳过：未装 typos（CI 里必跑，brew install typos）"
fi

echo "==> 9/9 迁移可逆（up → down → 归零，借鉴 tyrchen/reservation）"
./scripts/check-migrations.sh

echo "全部通过。"
