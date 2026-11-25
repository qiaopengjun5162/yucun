/*
 * 隅存 · 客户自验哈希链
 *
 * 这是「客户能当场自己算一遍」的核心。算法与 migrations/0001_init.sql
 * 里的 yucun_movement_hash() 完全一致：
 *
 *   sha256( prev_hash | item_id | seq | type | from | to | to_loc |
 *           毫秒时间 | 排序后的证据哈希 )
 *         用 '|' 连接，缺失货位写作 '-'，无证据写作 ''。
 *
 * 同一份代码：
 *   - 浏览器里挂到 window.YucunVerify（用 Web Crypto）
 *   - Node 里 module.exports（用 crypto），供 CI / 本地测试复算校验
 */
(function (root, factory) {
  const api = factory();
  if (typeof module !== 'undefined' && module.exports) {
    module.exports = api;
  } else {
    root.YucunVerify = api;
  }
})(typeof globalThis !== 'undefined' ? globalThis : this, function () {
  'use strict';

  const GENESIS = 'GENESIS';

  function sha256Hex(text) {
    // 浏览器：Web Crypto（无需任何库）
    if (typeof globalThis.crypto !== 'undefined' && globalThis.crypto.subtle &&
        typeof TextEncoder !== 'undefined') {
      const data = new TextEncoder().encode(text);
      return globalThis.crypto.subtle.digest('SHA-256', data).then(function (buf) {
        return Array.prototype.map
          .call(new Uint8Array(buf), function (b) {
            return b.toString(16).padStart(2, '0');
          })
          .join('');
      });
    }
    // Node：内置 crypto
    const nodeCrypto = require('crypto');
    return Promise.resolve(
      nodeCrypto.createHash('sha256').update(text, 'utf8').digest('hex')
    );
  }

  /**
   * 把一条流转拼成待哈希的字符串。
   * 顺序和分隔符必须与 SQL 的 concat_ws('|', ...) 一字不差。
   */
  function payload(itemId, prevHash, row) {
    const ev = (row.evidence || [])
      .map(function (e) { return e.sha256; })
      .sort()
      .join(',');
    return [
      prevHash,
      itemId,
      String(row.seq),
      row.type,
      row.from_state,
      row.to_state,
      row.to_location_id || '-',
      String(row.occurred_at_ms),
      ev,
    ].join('|');
  }

  /**
   * 逐条重算整条链。
   * @returns Promise<Array<{seq, expected, actual, ok, payload}>>
   *   expected = 服务端存的哈希；actual = 浏览器/本地算出来的哈希
   */
  async function verify(itemId, timeline) {
    const rows = Array.isArray(timeline) ? timeline : [];
    let prev = GENESIS;
    const out = [];
    for (const row of rows) {
      const text = payload(itemId, prev, row);
      const actual = await sha256Hex(text);
      out.push({
        seq: row.seq,
        expected: row.hash,
        actual: actual,
        ok: actual === row.hash,
        payload: text,
      });
      // 用「本地重算出的指纹」接下一条的前驱——这才是链的本意。
      // 正常时 actual === 存储 hash，逐条传递都一致；
      // 一旦某条被改动，从那条起后面每一条都会跟着对不上，改一处整条露馅。
      prev = actual;
    }
    return out;
  }

  return { GENESIS: GENESIS, payload: payload, sha256Hex: sha256Hex, verify: verify };
});
