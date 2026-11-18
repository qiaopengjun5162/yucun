-- ═══════════════════════════════════════════════════════════════════════
-- 隅存 yucun · smoke.sql
--
-- 不是单元测试，是「把规矩跑一遍给你看」。
-- 每条负例都会打印 ✅/❌，最后整体 ROLLBACK，可以反复跑。
--
--   psql -d yucun_dev -f scripts/smoke.sql
-- ═══════════════════════════════════════════════════════════════════════

\set ON_ERROR_STOP off
\pset pager off

begin;

-- ── 准备：一个客户、一个热仓货位、一次揽收、一件琴 ──────────────────
insert into customer (name, phone) values ('测试客户', '13800000000');

insert into location (code, kind, plan, vendor_name, vendor_contract_no, humidity_min_pct, humidity_max_pct)
values ('HOT-SH-01', 'warehouse', 'hot', '上海某仓', 'HT-2026-001', 40, 65);

insert into location (code, kind, parent_id, temp_min_c, temp_max_c)
select 'HOT-SH-01-A03', 'slot', id, 15, 28 from location where code = 'HOT-SH-01';

insert into batch (customer_id, plan, pickup_addr, carrier)
select id, 'hot', '{"city":"上海","district":"徐汇","detail":"某小区 3 号楼"}'::jsonb, '自送'
from customer where phone = '13800000000';

insert into item (customer_id, batch_id, category, tier, title, declared_value_cents, seal_no)
select c.id, b.id, 'guqin', 'climate', '蕉叶式古琴，2019，XX 制', 2000000, 'CW-000137'
from customer c join batch b on b.customer_id = c.id where c.phone = '13800000000';

\echo ''
\echo '── A. 正常流转：揽收 → 入库 ─────────────────────────────'

-- 第 1 条：created → picked（客户手上取走）
insert into movement (item_id, type, from_state, to_state, to_location, operator, evidence_sha256)
select id, 'pickup', 'created', 'picked', null, '乔鹏军',
       array[repeat('a',64), repeat('b',64)]
from item where code like 'CW-%';

insert into evidence (movement_id, type, file_key, sha256, captured_at, note)
select m.id, 'photo', 'ev/2026/000137/01.jpg', repeat('a',64), now(), '取走前整体照，封条 CW-000137 完好'
from movement m where m.seq = 1;

insert into evidence (movement_id, type, file_key, sha256, captured_at, note)
select m.id, 'signature', null, repeat('b',64), now(), '客户签字'
from movement m where m.seq = 1;

update item set state = 'picked' where code like 'CW-%';

-- 第 2 条：picked → in_hot（上架到 A03）
insert into movement (item_id, type, from_state, to_state, to_location, operator, evidence_sha256)
select i.id, 'inbound', 'picked', 'in_hot', l.id, '仓管 张某',
       array[repeat('c',64)]
from item i, location l
where i.code like 'CW-%' and l.code = 'HOT-SH-01-A03';

insert into evidence (movement_id, type, file_key, sha256, captured_at, note)
select m.id, 'photo', 'ev/2026/000137/02.jpg', repeat('c',64), now(), '上架照，货位 A03'
from movement m where m.seq = 2;

update item set state = 'in_hot',
                 location_id = (select id from location where code = 'HOT-SH-01-A03')
where code like 'CW-%';

select code, state, (select code from location where id = i.location_id) as 货位
from item i;

\echo ''
\echo '── B. 不变量：下面每一条都必须被数据库拦住 ──────────────'

do $$
begin
  begin
    update item set state = 'returned' where code like 'CW-%';
    raise notice '❌ 直接改 item.state 竟然成功了';
  exception when others then
    raise notice '✅ 直接改状态被拦: %', sqlerrm;
  end;

  begin
    insert into movement (item_id, type, from_state, to_state, operator, evidence_sha256)
    select id, 'hand_over', 'created', 'returned', '张三', array[repeat('d',64), repeat('e',64)]
    from item where code like 'CW-%';
    raise notice '❌ 跳步状态机竟然接受了';
  exception when others then
    raise notice '✅ 跳步被拦: %', sqlerrm;
  end;

  begin
    insert into movement (item_id, seq, type, from_state, to_state, operator, evidence_sha256)
    select id, 7, 'transfer', 'in_hot', 'transferring', '张三', array[repeat('d',64), repeat('e',64)]
    from item where code like 'CW-%';
    raise notice '❌ seq 跳号竟然接受了';
  exception when others then
    raise notice '✅ seq 跳号被拦: %', sqlerrm;
  end;

  begin
    insert into movement (item_id, type, from_state, to_state, operator, prev_hash, evidence_sha256)
    select id, 'transfer', 'in_hot', 'transferring', '张三', repeat('0',64),
           array[repeat('d',64), repeat('e',64)]
    from item where code like 'CW-%';
    raise notice '❌ 伪造 prev_hash 竟然接受了';
  exception when others then
    raise notice '✅ 伪造 prev_hash 被拦: %', sqlerrm;
  end;

  begin
    update item set state = 'transferring' where code like 'CW-%';
    raise notice '❌ 没插流转单也能改状态';
  exception when others then
    raise notice '✅ 无流转单改状态被拦: %', sqlerrm;
  end;
end $$;

\echo ''
\echo '── C. 证据链：客户当场可以看着你算一遍 ──────────────────'

select seq, ok, nullif(reason, '') as reason
from yucun_verify_chain((select id from item limit 1));

\echo ''
\echo '── D. 状态说变了、照片没传 —— 提交时才报错 ──────────────'

do $$
begin
  begin
    insert into movement (item_id, type, from_state, to_state, to_location, operator, evidence_sha256)
    select i.id, 'transfer', 'in_hot', 'transferring', l.id, '张三',
           array[repeat('f',64), repeat('9',64)]
    from item i, location l where i.code like 'CW-%' and l.code = 'HOT-SH-01-A03';

    insert into evidence (movement_id, type, file_key, sha256, captured_at)
    select id, 'photo', 'ev/2026/000137/03.jpg', repeat('f',64), now()
    from movement where seq = 3;   -- 单上写了 2 张，只传了 1 张

    set constraints all immediate;  -- 模拟 COMMIT 时的校验
    raise notice '❌ 少一张照片竟然通过了';
  exception when others then
    raise notice '✅ 少证据被拦: %', sqlerrm;
  end;
end $$;

\echo ''
\echo '── E. 篡改演示：改掉第 1 条的证据，第 2 条立刻对不上 ────'

-- 先把 A 段挂着的延迟约束结算掉，否则不允许改表结构
set constraints all immediate;

alter table movement disable trigger movement_append_only;

update movement
   set evidence_sha256 = array[repeat('a',64), repeat('z',64)]  -- 悄悄换掉一张照片
 where seq = 1;

alter table movement enable trigger movement_append_only;

select seq, ok, nullif(reason, '') as reason
from yucun_verify_chain((select id from item limit 1));

rollback;

\echo ''
\echo '（以上全部回滚，数据库是干净的）'
