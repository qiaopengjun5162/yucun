#!/usr/bin/env bash
# 验证迁移可逆：在一个一次性库上跑 up → down → 确认对象归零。
# 借鉴 tyrchen/reservation 的 up/down 配对实践。
# 需要 DATABASE_URL 指向可连接的 Postgres（CI 的 e2e job 已提供）。
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ -z "${DATABASE_URL:-}" ]]; then
  echo "跳过：未设 DATABASE_URL（设上即验证迁移可逆）"
  exit 0
fi

ADMIN_URL="${MIGRATION_ADMIN_URL:-${DATABASE_URL%/*}/postgres}"
TEST_DB="yucun_migration_reversibility"
psql "$ADMIN_URL" -q -c "DROP DATABASE IF EXISTS $TEST_DB WITH (FORCE)" >/dev/null 2>&1
psql "$ADMIN_URL" -c "CREATE DATABASE $TEST_DB" >/dev/null
URL="${DATABASE_URL%/*}/$TEST_DB"

cleanup() { psql "$ADMIN_URL" -q -c "DROP DATABASE IF EXISTS $TEST_DB WITH (FORCE)" >/dev/null 2>&1 2>&1 || true; }
trap cleanup EXIT

psql "$URL" -v ON_ERROR_STOP=1 -f migrations/0001_init.sql >/dev/null
psql "$URL" -v ON_ERROR_STOP=1 -f migrations/0001_init.down.sql >/dev/null

remaining=$(psql "$URL" -t -c "select
  (select count(*) from information_schema.tables where table_schema='public') +
  (select count(*) from pg_proc where proname like 'yucun%') +
  (select count(*) from pg_trigger where not tgisinternal) +
  (select count(*) from pg_type where typname in
    ('item_state','movement_type','item_category','batch_plan','evidence_type'))" | tr -d ' ')

if [[ "$remaining" != "0" ]]; then
  echo "回滚后仍有 $remaining 个对象残留" >&2
  exit 1
fi
echo "迁移可逆：up → down 后对象归零"
