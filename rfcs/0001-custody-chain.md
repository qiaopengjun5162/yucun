# 可自验的保管链

- Feature Name: verifiable-custody-chain
- Start Date: 2026-11-18
- Status: accepted（已在 `0001_init.sql` 与 `web/verify.html` 落地）

## Summary

用「append-only 流转日志 + 数据库生成列哈希 + 逐条相连的哈希链」证明一件物品的
保管过程未被篡改；客户能用自己浏览器把整条链重算一遍，**不依赖对我们的信任**。

## Motivation

长期寄存的本质风险不是「丢」，而是「说不清」。物品经手多次、跨城调拨、封条拆换，
一旦出纠纷，双方各执一词。行业现有做法是「我们给你看监控/台账」——那仍是让我们自证。
需要一种客户单方面就能验证的证据结构。

## Guide-level explanation

- 每次状态变更写一条 `movement`（谁、何时、从哪到哪、什么类型）+ 一组 `evidence`。
- `movement.hash` 是 **Postgres 生成列**，由 `yucun_movement_hash()` 从
  `prev_hash | item_id | seq | type | from | to | to_loc | 毫秒时间 | 排序后的证据哈希` 算出。
  调用方没有写入 `hash` 的入口，伪造不了。
- 每条的 `prev_hash` 是上一条的哈希，创世值是 `GENESIS`——改动任意一条，其后全部对不上。
- 客户打开 `web/verify.html`，填物品编号，浏览器用 Web Crypto 逐条重算并与服务端存的哈希比对。
  算法在 `web/verify.js`（公开），与数据库函数完全同构，`web/verify.test.js` 用真实链样本守住一致性。

## Reference-level explanation

三条不能破的铁律（由数据库触发器强制，不是靠应用层自觉）：

1. `item.state` 只能由 `movement` 写入——`yucun_item_state_guard()` 拦截任何直接改状态。
2. `movement` / `evidence` 只能追加，不能改删——`yucun_no_mutate()` 拦截 UPDATE/DELETE。
3. 证据必须随流转原子写入——缺证据的 COMMIT 会回滚。

验链函数 `yucun_verify_chain(item)` 逐条重算，返回每条的 `ok/reason`。

## Drawbacks

- 链只能在「我方数据库」内自洽。若有人能同时改数据库并改公开的验算脚本，理论上可合谋造假。
  缓解：验算脚本在客户浏览器、可独立审计；后续可将链头外锚（见 0002 的「不做」理由）。
- 哈希证明「记录没被改」，不证明「当时录入的内容是真的」——录入环节仍需验视制度 + 封条约束。

## Rationale and alternatives

- **为什么不用区块链**：两方关系（我们与客户）用不上第三方共识；上链只增加成本与复杂度，
  并不比「客户自己能验」更有说服力。详见 `rfcs/0002-explicit-non-goals.md`。
- **为什么不只存普通日志**：普通日志可被静默改写，客户无从发现；哈希链让篡改可被当场看见。

## Unresolved questions

- 是否需要把链头定期公布到独立第三方（如公开可验证的公告板），以防「数据库+脚本同时被改」的合谋场景。
- 司法 interoperability：验链结果能否作为证据被采信，需实际咨询法律口径。
