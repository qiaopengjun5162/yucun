/*
 * 客户自验算法的回归测试（Node 直接跑，不需要数据库）。
 *
 * fixture.json 是从真实 Postgres 完整生命周期导出的哈希链。
 * 如果页面的算法和数据库里的 yucun_movement_hash() 不一致，
 * 「全部一致」这条断言就会红——防止改坏验算逻辑而没人发现。
 */
const assert = require('assert');
const fs = require('fs');
const path = require('path');
const V = require('./verify.js');
const fixture = require('./fixture.json');

(async () => {
  const { item_id: itemId, timeline } = fixture;
  assert.ok(Array.isArray(timeline) && timeline.length > 0, '样本链不能为空');

  // ① 真实样本：逐条重算必须与服务端存的哈希完全一致
  const results = await V.verify(itemId, timeline);
  assert.strictEqual(results.length, timeline.length, '条数应一致');
  const bad = results.filter((r) => !r.ok).map((r) => r.seq);
  assert.deepStrictEqual(bad, [], '真实样本应全部一致，不一致的序号：' + bad.join(','));

  // ② 篡改参与哈希的字段：从那条起，后面每一条都应对不上
  const tampered = JSON.parse(JSON.stringify(timeline));
  const target = 2;
  tampered[target].to_state = 'lost';
  const after = await V.verify(itemId, tampered);
  assert.ok(after.slice(0, target).every((r) => r.ok), '被改之前的记录应仍一致');
  assert.ok(after.slice(target).every((r) => !r.ok), '被改那条及之后应全部不一致');

  // ③ 创世值必须和数据库一致
  assert.strictEqual(V.GENESIS, 'GENESIS');

  // ④ 页面的中文映射必须覆盖 SQL 枚举——漏一个，界面就会漏出英文（真踩过）。
  const sql = fs.readFileSync(path.join(__dirname, '..', 'migrations', '0001_init.sql'), 'utf8');
  const html = fs.readFileSync(path.join(__dirname, 'verify.html'), 'utf8');
  const enumValues = (typeName) => {
    const m = sql.match(new RegExp('create type ' + typeName + ' as enum \\(([^)]*)\\)'));
    assert.ok(m, '没找到枚举 ' + typeName);
    return Array.from(m[1].matchAll(/'([^']+)'/g), (x) => x[1]);
  };
  const mapKeys = (blockName) => {
    const m = html.match(new RegExp('const ' + blockName + ' = \\{([\\s\\S]*?)\\};'));
    assert.ok(m, '没找到映射 ' + blockName);
    return Array.from(m[1].matchAll(/([a-z_]+):/g), (x) => x[1]);
  };
  const missing = [];
  for (const v of enumValues('movement_type')) {
    if (!mapKeys('MOVEMENT_ZH').includes(v)) missing.push('movement_type.' + v);
  }
  for (const v of enumValues('evidence_type')) {
    if (!mapKeys('EVIDENCE_ZH').includes(v)) missing.push('evidence_type.' + v);
  }
  assert.deepStrictEqual(missing, [], '界面上会漏出英文，缺映射：' + missing.join(', '));

  console.log('客户自验算法通过：真实样本 ' + timeline.length + ' 条全一致，篡改可被发现，枚举映射完整。');
})().catch((e) => {
  console.error('客户自验算法失败：' + e.message);
  process.exit(1);
});
