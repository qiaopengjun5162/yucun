/*
 * 隅存 · 发布前唯一需要改的文件。
 *
 * 发布步骤：把下面 WECHAT_ID 改成真实微信号 → 跑 node scripts/fill-wechat.js 同步
 * 获客文案 → 跑 node scripts/release-check.js 体检 → 全绿后上传 web/ 目录。
 * 落地页文案都从这份配置读取，不用回 index.html 里翻着改；
 * 但 docs/go-to-market.md 是静态文档，必须靠同步脚本填同一个号。
 *
 * 注意：这里写的 qpj_yucun 是占位符。带着它上线 = 客户加不到你，等于白发。
 */
window.YUCUN_CONFIG = {
  // 客户加你微信时搜的号。必改。
  WECHAT_ID: 'qpj4812701762',

  // 服务范围一句话，出现在页脚。
  SERVICE_AREA: '服务上海及周边，仓在连云港 · 上门揽收范围以微信确认为准',

  // 首批名额与优惠，出现在首屏按钮下方。
  FIRST_BATCH_NOTE: '首批 5 位，首月不收存储费',

  // 客户第一句话的示例，可按需改。
  OPENING_SCRIPT: '你好，我想存：古琴一把 + 4 箱书\n大概存：12 个月\n我在：上海徐汇\n方便的话想约个时间上门看看'
};
