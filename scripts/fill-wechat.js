#!/usr/bin/env node
/*
 * 一处改、全局同步。
 *
 * 改完 web/config.js 的 WECHAT_ID 后跑这个脚本，它会把
 * docs/go-to-market.md 里全部 {微信号} 占位符替换成同一个号。
 * 这样对外文案和落地页永远不会对不上。
 *
 * 用法：node scripts/fill-wechat.js
 */
'use strict';

const fs = require('fs');
const path = require('path');

const ROOT = path.resolve(__dirname, '..');
const CONFIG = path.join(ROOT, 'web', 'config.js');
const DOC = path.join(ROOT, 'docs', 'go-to-market.md');
const PLACEHOLDER = 'qpj_yucun';
const TOKEN = '{微信号}';

function readWechatId() {
  const src = fs.readFileSync(CONFIG, 'utf8');
  const m = src.match(/WECHAT_ID:\s*['"]([^'"]+)['"]/);
  if (!m) {
    throw new Error('web/config.js 里找不到 WECHAT_ID，检查文件是否被改坏了。');
  }
  return m[1].trim();
}

function main() {
  const id = readWechatId();

  // 占位值绝不能填进对外文案，宁可拒绝执行。
  if (!id || id === PLACEHOLDER) {
    throw new Error(
      'web/config.js 里还是占位微信号 ' + PLACEHOLDER + '。\n' +
      '请先把 WECHAT_ID 改成你的真实微信号，再跑这个脚本。'
    );
  }

  const doc = fs.readFileSync(DOC, 'utf8');
  const count = doc.split(TOKEN).length - 1;
  if (count === 0) {
    console.log('文案里已经没有 ' + TOKEN + ' 了，无需同步。');
    return;
  }

  fs.writeFileSync(DOC, doc.split(TOKEN).join(id), 'utf8');
  console.log('已把 ' + count + ' 处 ' + TOKEN + ' 替换为 ' + id + '。');
  console.log('发布前再跑一次 node scripts/release-check.js 体检。');
}

try {
  main();
} catch (e) {
  console.error('失败：' + (e && e.message ? e.message : String(e)));
  process.exit(1);
}
