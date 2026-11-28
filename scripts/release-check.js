#!/usr/bin/env node
/*
 * 发布前体检。
 *
 * 只查四件会让你白发的事：微信号改没改、文案同步没同步、
 * 文案和落地页是不是同一个号、要传的文件齐不齐。
 * 全绿才发；红了就照每行的提示做。
 *
 * 用法：node scripts/release-check.js
 */
'use strict';

const fs = require('fs');
const path = require('path');

const ROOT = path.resolve(__dirname, '..');
const PLACEHOLDER = 'qpj_yucun';
const TOKEN = '{微信号}';

let problems = 0;

function check(name, pass, advice) {
  if (pass) {
    console.log('✓ ' + name);
  } else {
    problems += 1;
    console.log('✗ ' + name + '\n    → ' + advice);
  }
}

// 落地页配置里的微信号
const cfgSrc = fs.readFileSync(path.join(ROOT, 'web', 'config.js'), 'utf8');
const m = cfgSrc.match(/WECHAT_ID:\s*['"]([^'"]+)['"]/);
const id = m ? m[1].trim() : '';

check(
  '落地页微信号已改',
  Boolean(id) && id !== PLACEHOLDER,
  '打开 web/config.js，把 WECHAT_ID 改成你的真实微信号'
);

// 对外文案里的占位符
const doc = fs.readFileSync(path.join(ROOT, 'docs', 'go-to-market.md'), 'utf8');
const leftover = doc.split(TOKEN).length - 1;
check(
  '文案占位符已全部替换',
  leftover === 0,
  '跑 node scripts/fill-wechat.js（还差 ' + leftover + ' 处）'
);

// 文案和落地页必须是同一个号，否则客户加了错的号
check(
  '文案与落地页是同一个号',
  Boolean(id) && id !== PLACEHOLDER && doc.includes(id),
  '文案里没找到 ' + (id || '微信号') + '，确认是否手改过文案或漏跑同步脚本'
);

// 静态托管必需文件：少一个自验页或弹层就坏
const required = ['index.html', 'config.js', 'verify.html', 'verify.js', 'demo-data.js'];
const missing = required.filter(function (f) {
  return !fs.existsSync(path.join(ROOT, 'web', f));
});
check(
  'web/ 必需文件齐全',
  missing.length === 0,
  '缺少 ' + missing.join('、') + '，这些文件要一起传到静态托管'
);

console.log('');
if (problems > 0) {
  console.log('还没准备好发布：先处理上面 ' + problems + ' 项。');
  process.exit(1);
}
console.log('全部通过，可以发布：把 web/ 传到静态托管，照 docs/go-to-market.md 发文案。');
