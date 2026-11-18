-- ═══════════════════════════════════════════════════════════════════════
-- 隅存 yucun · 0001_init.sql
--
-- 四张核心表：item / batch / movement / evidence
-- 两张简表：customer（租客）、location（仓与货位，兼供应商档案）
--
-- 这个文件的设计目标只有一个：让「状态变了但没照片」在数据库层不可能发生。
-- 三条铁律，全部由数据库强制，不依赖 Rust 代码自觉：
--   ① item.state 只能由 movement 写入，任何直接 UPDATE 会报错
--   ② movement / evidence 只插不改不删
--   ③ 每次流转必须已挂齐该状态要求的证据（COMMIT 时校验，缺一张就整体回滚）
--
-- 与 lean/Spec.lean 的对应关系：
--   yucun_transition_ok()  ≡  Spec.step()
--   no_skip_to_returned    →  created/picked/in_hot 都没有直达 returned 的边
--   transferring_cannot_return → transferring 没有指向 returned 的边
-- ═══════════════════════════════════════════════════════════════════════

begin;

-- ── 类型 ───────────────────────────────────────────────────────────────

create type item_category as enum ('guqin','guitar','book','fragile','art','other');

create type item_state as enum (
  'created',        -- 下单，还没见面
  'picked',         -- 已从客户手上取走，在车上
  'in_hot',         -- 在热仓，可即时取
  'transferring',   -- 在途（含跨城调拨与送回客户途中）
  'in_cold',        -- 在冷仓，需预约调取
  'returning',      -- 已申请取回，正在送回
  'returned',       -- 已交还客户（终态）
  'damaged',        -- 损坏待定责
  'lost',           -- 灭失待理赔
  'disposed'        -- 已处置（终态）
);

create type batch_plan as enum ('hot','cold');

create type movement_type as enum (
  'pickup','inbound','transfer','return_request','hand_over','damage','loss','dispose'
);

create type evidence_type as enum ('photo','signature','sensor','doc','seal');

-- ── 状态机：唯一的权威转移表 ────────────────────────────────────────────

create function yucun_transition_ok(p_from item_state, p_to item_state)
returns boolean language sql immutable as $$
  select exists (
    select 1 from (values
      ('created'::item_state,      'picked'::item_state),
      ('picked'::item_state,       'in_hot'::item_state),
      ('in_hot'::item_state,       'transferring'::item_state),
      ('in_hot'::item_state,       'returning'::item_state),
      ('in_hot'::item_state,       'damaged'::item_state),
      ('in_hot'::item_state,       'lost'::item_state),
      ('transferring'::item_state, 'in_cold'::item_state),
      ('transferring'::item_state, 'in_hot'::item_state),
      ('transferring'::item_state, 'damaged'::item_state),
      ('transferring'::item_state, 'lost'::item_state),
      ('in_cold'::item_state,      'transferring'::item_state),
      ('in_cold'::item_state,      'returning'::item_state),
      ('in_cold'::item_state,      'damaged'::item_state),
      ('in_cold'::item_state,      'lost'::item_state),
      ('returning'::item_state,    'returned'::item_state),
      ('returning'::item_state,    'damaged'::item_state),
      ('returning'::item_state,    'lost'::item_state),
      ('damaged'::item_state,      'returning'::item_state),
      ('damaged'::item_state,      'disposed'::item_state),
      ('lost'::item_state,         'disposed'::item_state)
    ) t(f,t)
    where t.f = p_from and t.t = p_to
  );
$$;

-- 每个目标状态至少要有几张证据。这是「状态变了但没照片」的判据。
create function yucun_evidence_min(p_to item_state)
returns int language sql immutable as $$
  select case p_to
    when 'created'      then 0
    when 'picked'       then 2   -- 搬走前的整体照 + 客户签字
    when 'in_hot'       then 1   -- 上架照（含货位号）
    when 'transferring' then 2   -- 出库照 + 封箱/封条照
    when 'in_cold'      then 1   -- 入库照
    when 'returning'    then 2   -- 取回申请签字 + 出库照
    when 'returned'     then 2   -- 当面验收照 + 双方签字
    when 'damaged'      then 1   -- 损伤照
    when 'lost'         then 1   -- 报案/说明
    when 'disposed'     then 2   -- 处置照 + 定责单
  end;
$$;

-- ── 哈希：一条流转的指纹 ────────────────────────────────────────────────
-- hash = sha256( prev_hash | item_id | seq | type | from | to | to_loc |
--                occurred_at(毫秒) | 排序后的证据哈希 )
-- 同一条链上任何一条被改动，它之后的每一条都对不上。

create function yucun_movement_hash(
  p_prev     text,
  p_item     uuid,
  p_seq      int,
  p_type     movement_type,
  p_from     item_state,
  p_to       item_state,
  p_to_loc   uuid,
  p_at       timestamptz,
  p_evidence text[]
) returns text language sql immutable as $$
  select encode(sha256(convert_to(concat_ws('|',
    p_prev,
    p_item::text,
    p_seq::text,
    p_type::text,
    p_from::text,
    p_to::text,
    coalesce(p_to_loc::text, '-'),
    (floor(extract(epoch from p_at) * 1000))::bigint::text,
    coalesce((select string_agg(x, ',' order by x) from unnest(p_evidence) x), '')
  ), 'UTF8')), 'hex');
$$;

-- ── 表 ─────────────────────────────────────────────────────────────────

create table customer (
  id             uuid primary key default gen_random_uuid(),
  name           text not null,
  phone          text not null unique,
  wechat_openid  text unique,
  note           text,
  created_at     timestamptz not null default now()
);

-- 仓与货位同一张表，parent_id 自引用；vendor_* 是背靠背追责的依据
create table location (
  id                  uuid primary key default gen_random_uuid(),
  code                text not null unique,          -- HOT-SH-01 / COLD-LYG-A-03
  kind                text not null check (kind in ('warehouse','slot')),
  parent_id           uuid references location(id),
  plan                batch_plan,                     -- 仓级别才有意义
  vendor_name         text,                           -- 合作仓/物流公司
  vendor_contract_no  text,
  temp_min_c          numeric(4,1),
  temp_max_c          numeric(4,1),
  humidity_min_pct    int,
  humidity_max_pct    int,
  created_at          timestamptz not null default now(),
  check (temp_min_c is null or temp_max_c is null or temp_min_c <= temp_max_c),
  check (humidity_min_pct is null or humidity_max_pct is null
         or humidity_min_pct <= humidity_max_pct)
);

create sequence item_code_seq;

create table batch (
  id           uuid primary key default gen_random_uuid(),
  customer_id  uuid not null references customer(id),
  plan         batch_plan not null,
  pickup_addr  jsonb not null,          -- {province,city,district,detail,contact,phone}
  picked_at    timestamptz,
  carrier      text,                    -- 外包也要记，出事先找谁
  waybill_no   text,
  created_at   timestamptz not null default now()
);

-- 物品是一等公民：一物一码，永不合并
create table item (
  id                   uuid primary key default gen_random_uuid(),
  code                 text not null unique
                       default 'CW-' || to_char(now(), 'YYYY') || '-'
                               || lpad(nextval('item_code_seq')::text, 6, '0'),
  customer_id          uuid not null references customer(id),
  batch_id             uuid references batch(id),
  category             item_category not null,
  tier                 text not null default 'standard'
                       check (tier in ('standard','private','climate')),
  title                text not null,                 -- 人写的："蕉叶式古琴，2019，XX 制"
  declared_value_cents bigint not null default 0
                       check (declared_value_cents between 0 and 50000000),  -- 单件上限 50 万
  dims                 jsonb,                         -- {l,w,h,kg}，手工填，不做 AI 识别
  seal_no              text,                          -- 封条序列号，开箱必须换号
  state                item_state not null default 'created',
  location_id          uuid references location(id),
  created_at           timestamptz not null default now()
);

comment on column item.state is
  '唯一权威状态。只有插入对应 movement 并同步 UPDATE 才允许变更，见 yucun_item_state_guard';

-- 流转单：物品每一次位置/状态变化的唯一入口
-- 注意：一条 movement 只对应一件物品。三件一起搬 = 三条 movement + 同一个 group_id。
--       （mvp.html 里写的是 item_ids uuid[]，那样一件物品离队时哈希链就断了，故改为按件成链）
create table movement (
  id              uuid primary key default gen_random_uuid(),
  item_id         uuid not null references item(id),
  seq             int not null,                     -- 该物品第几条，从 1 开始，由触发器自动填
  group_id        uuid not null default gen_random_uuid(),  -- 同一次操作的单据号
  type            movement_type not null,
  from_state      item_state not null,
  to_state        item_state not null,
  from_location   uuid references location(id),
  to_location     uuid references location(id),
  operator        text not null,                    -- 经手人姓名，不是账号 id
  note            text,
  evidence_sha256 text[] not null,                  -- 本次流转挂的证据指纹（文件先上传，哈希先算）
  prev_hash       text not null,                    -- 由触发器回填，首条为 GENESIS
  occurred_at     timestamptz not null default now(),
  hash            text generated always as (
                    yucun_movement_hash(prev_hash, item_id, seq, type,
                                        from_state, to_state, to_location,
                                        occurred_at, evidence_sha256)
                  ) stored,                         -- 由数据库算，调用方无法伪造
  unique (item_id, seq)
);

-- 证据：照片、签字、传感器、单据。文件在对象存储里设只写，这里只插不改。
create table evidence (
  id           uuid primary key default gen_random_uuid(),
  movement_id  uuid not null references movement(id),
  type         evidence_type not null,
  file_key     text,                    -- 对象存储 key；seal 类型可空
  sha256       text not null check (sha256 ~ '^[0-9a-f]{64}$'),
  captured_at  timestamptz not null,
  geo          text,
  note         text,                    -- "封条 CW-000137 已贴，完好"
  created_at   timestamptz not null default now()
);

create index item_customer_idx    on item (customer_id);
create index item_state_idx       on item (state);
create index movement_group_idx   on movement (group_id);
create index evidence_movement_idx on evidence (movement_id);

-- ══ 触发器 ═════════════════════════════════════════════════════════════

-- ① 流转单：补全 seq / prev_hash，校验链条连续、转移合法、起点等于物品当前状态
create function yucun_movement_chain() returns trigger
language plpgsql as $$
declare
  v_last_seq  int;
  v_last_hash text;
  v_state     item_state;
begin
  -- 锁住物品行：同一件物品的流转串行化，避免 seq 撞号
  select state into v_state from item where id = new.item_id for update;
  if not found then
    raise exception '物品不存在：%', new.item_id;
  end if;

  select seq, hash into v_last_seq, v_last_hash
    from movement where item_id = new.item_id order by seq desc limit 1;

  if v_last_seq is null then
    new.seq := coalesce(new.seq, 1);
    if new.seq <> 1 then
      raise exception '首条流转的 seq 必须是 1，收到 %', new.seq;
    end if;
    new.prev_hash := coalesce(new.prev_hash, 'GENESIS');
    if new.prev_hash <> 'GENESIS' then
      raise exception '首条流转的 prev_hash 必须是 GENESIS';
    end if;
  else
    new.seq := coalesce(new.seq, v_last_seq + 1);
    if new.seq <> v_last_seq + 1 then
      raise exception 'seq 必须连续：期望 %，收到 %', v_last_seq + 1, new.seq;
    end if;
    new.prev_hash := coalesce(new.prev_hash, v_last_hash);
    if new.prev_hash <> v_last_hash then
      raise exception 'prev_hash 与第 % 条对不上，链条断在此处', v_last_seq;
    end if;
  end if;

  if not yucun_transition_ok(new.from_state, new.to_state) then
    raise exception '非法状态转移：% → %', new.from_state, new.to_state;
  end if;

  if new.from_state <> v_state then
    raise exception '起点状态与物品当前状态不符：物品在 %，流转单写的是 %',
      v_state, new.from_state;
  end if;

  return new;
end $$;

create trigger movement_chain
  before insert on movement
  for each row execute function yucun_movement_chain();

-- ② 只插不改：movement / evidence
create function yucun_no_mutate() returns trigger
language plpgsql as $$
begin
  raise exception '% 表是 append-only，禁止 %', tg_table_name, tg_op;
end $$;

create trigger movement_append_only
  before update or delete on movement
  for each row execute function yucun_no_mutate();

create trigger evidence_append_only
  before update or delete on evidence
  for each row execute function yucun_no_mutate();

-- ③ 物品状态：必须先有对应的最后一条流转单，才能改
create function yucun_item_state_guard() returns trigger
language plpgsql as $$
begin
  if new.state is distinct from old.state
     or new.location_id is distinct from old.location_id then
    if not exists (
      select 1 from movement m
       where m.item_id = new.id
         and m.to_state = new.state
         and m.to_location is not distinct from new.location_id
         and m.seq = (select max(seq) from movement where item_id = new.id)
    ) then
      raise exception
        'item.state 只能由 movement 写入：当前 % → %，找不到对应的最后一条流转单',
        old.state, new.state;
    end if;
  end if;
  return new;
end $$;

create trigger item_state_guard
  before update on item
  for each row execute function yucun_item_state_guard();

-- 物品不物理删除：只能走 disposed，否则证据链指向空记录
create trigger item_no_delete
  before delete on item
  for each row execute function yucun_no_mutate();

-- ④ 证据齐不齐 + 物品状态是否等于最后一条流转单（COMMIT 时校验）
create function yucun_check_movement(p_mid uuid) returns void
language plpgsql as $$
declare
  m        movement;
  v_ev     text[];
  v_min    int;
  v_state  item_state;
  v_loc    uuid;
  v_need   int;
begin
  select * into m from movement where id = p_mid;
  if not found then
    return;
  end if;

  select coalesce(array_agg(distinct sha256 order by sha256), '{}')
    into v_ev
    from evidence where movement_id = p_mid;

  if v_ev is distinct from
     (select coalesce(array_agg(distinct x order by x), '{}') from unnest(m.evidence_sha256) x)
  then
    raise exception
      '第 % 条流转的证据对不上：单上 % 个哈希，库里 % 个（缺图不许改状态）',
      m.seq,
      coalesce(array_length(m.evidence_sha256, 1), 0),
      coalesce(array_length(v_ev, 1), 0);
  end if;

  v_min := yucun_evidence_min(m.to_state);
  v_need := coalesce(array_length(v_ev, 1), 0);
  if v_need < v_min then
    raise exception '进入 % 至少需要 % 份证据，实际只有 % 份', m.to_state, v_min, v_need;
  end if;

  -- 最新一条流转必须已经写进 item
  if m.seq = (select max(seq) from movement where item_id = m.item_id) then
    select state, location_id into v_state, v_loc from item where id = m.item_id;
    if v_state <> m.to_state or v_loc is distinct from m.to_location then
      raise exception
        '物品状态未同步：流转单说 %/% ，物品表是 %/%（要么补 UPDATE，要么别插这条）',
        m.to_state, coalesce(m.to_location::text, 'null'),
        v_state, coalesce(v_loc::text, 'null');
    end if;
  end if;
end $$;

create function yucun_trg_movement() returns trigger
language plpgsql as $$
begin
  perform yucun_check_movement(new.id);
  return null;
end $$;

create function yucun_trg_evidence() returns trigger
language plpgsql as $$
begin
  perform yucun_check_movement(new.movement_id);
  return null;
end $$;

create constraint trigger movement_covers_evidence
  after insert on movement
  deferrable initially deferred
  for each row execute function yucun_trg_movement();

create constraint trigger evidence_matches_movement
  after insert on evidence
  deferrable initially deferred
  for each row execute function yucun_trg_evidence();

-- ── 校验：客户当场就能看着你算一遍 ────────────────────────────────────

create function yucun_verify_chain(p_item uuid)
returns table (seq int, ok boolean, reason text)
language plpgsql as $$
declare
  r      record;
  v_prev text := 'GENESIS';
  v_next int  := 1;
begin
  for r in select * from movement where item_id = p_item order by seq loop
    if r.seq <> v_next then
      seq := r.seq; ok := false;
      reason := format('seq 跳号：期望 %s，实际 %s（中间有记录被删）', v_next, r.seq);
      return next; return;
    end if;

    if r.prev_hash <> v_prev then
      seq := r.seq; ok := false;
      reason := format('第 %s 条的 prev_hash 与上一条的 hash 不符（前面某条被改过）', r.seq);
      return next; return;
    end if;

    if r.hash <> yucun_movement_hash(r.prev_hash, r.item_id, r.seq, r.type,
                                     r.from_state, r.to_state, r.to_location,
                                     r.occurred_at, r.evidence_sha256) then
      seq := r.seq; ok := false;
      reason := format('第 %s 条的 hash 与内容不符（这一条被改过）', r.seq);
      return next; return;
    end if;

    seq := r.seq; ok := true; reason := '';
    return next;
    v_prev := r.hash;
    v_next := v_next + 1;
  end loop;
end $$;

commit;
