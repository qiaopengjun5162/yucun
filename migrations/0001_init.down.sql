-- 0001_init 的回滚迁移，借鉴 tyrchen/reservation 的 up/down 配对约定。
-- 按依赖逆序删除：触发器 → 函数 → 索引 → 表 → 类型。
-- 注意：这是破坏性操作，会丢数据；仅用于开发环境重建，生产回滚前务必先备份。

begin;

drop trigger if exists item_no_delete             on item;
drop trigger if exists item_state_guard           on item;
drop trigger if exists evidence_append_only       on evidence;
drop trigger if exists movement_append_only       on movement;
drop trigger if exists movement_chain             on movement;
-- 这两个是 constraint trigger（见 0001_init.sql 第 396/401 行），别漏掉。
drop trigger if exists movement_covers_evidence   on movement;
drop trigger if exists evidence_matches_movement  on evidence;

drop function if exists yucun_verify_chain(uuid);
drop function if exists yucun_trg_evidence();
drop function if exists yucun_trg_movement();
drop function if exists yucun_check_movement(uuid);
drop function if exists yucun_item_state_guard();
drop function if exists yucun_no_mutate();
drop function if exists yucun_movement_chain();

drop index if exists evidence_movement_idx;
drop index if exists movement_group_idx;
drop index if exists item_state_idx;
drop index if exists item_customer_idx;

drop table if exists evidence;
drop table if exists movement;
drop table if exists item;
drop table if exists batch;
drop table if exists location;
drop table if exists customer;

-- 签名必须逐参数对齐，否则删不掉、会反过来挡住枚举类型的删除。
drop function if exists yucun_movement_hash(
  text, uuid, integer, movement_type, item_state, item_state,
  uuid, timestamp with time zone, text[]
);
drop function if exists yucun_evidence_min(item_state);
drop function if exists yucun_transition_ok(item_state, item_state);

drop type if exists evidence_type;
drop type if exists movement_type;
drop type if exists batch_plan;
drop type if exists item_state;
drop type if exists item_category;

commit;
