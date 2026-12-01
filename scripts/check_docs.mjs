/**
 * scripts/check_docs.mjs —— 活跃文档一致性门禁（2026-12-01）
 *
 * 解决的不是"文档写得对不对"，而是"同一事实在两份活文档里互相矛盾"：
 *  - 活跃文档不许再出现"状态全部未开始 / 待实施 / schema 41"这类会误导施工的旧结论；
 *  - 模块状态表必须覆盖 21 个模块 id，避免新增模块忘记登记；
 *  - README 里的本地文档链接必须真实存在（防止改名后断链）；
 *  - 部署手册必须写明 schema 42 与 13 备份/回滚点。
 */
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const ACTIVE = [
  'README.md',
  'CLAUDE.md',
  'docs/ARCH_V2_JELLYFIN.md',
  'docs/V2_EVOLUTION_PLAN.md',
  'docs/V2_MODULE_PLANS.md',
  'docs/V2_EXECUTION_LOG.md',
  'docs/DEPLOY_13.md',
  'memory/v2_jellyfin.md',
];
const FORBIDDEN = [
  ['状态全部未开始', '模块清单旧状态未更新'],
  ['schema 41', '当前 schema 已到 42'],
  ['生成 6 位配对码', '六位配对码已退役'],
];
const MODULES = [
  'P0-0', 'P0-1', 'P0-2', 'P0-3', 'P0-4', 'P0-5', 'P0-6',
  'P1-1', 'P1-2', 'P1-3',
  'P2-1', 'P2-2', 'P2-3', 'P2-4', 'P2-5', 'P2-6', 'P2-7',
  'P3-1', 'P3-2', 'P3-3', 'P3-4',
];

const errors = [];
const texts = new Map();
for (const rel of ACTIVE) {
  const p = join(ROOT, rel);
  if (!existsSync(p)) { errors.push(`缺少活跃文档: ${rel}`); continue; }
  const text = readFileSync(p, 'utf8');
  texts.set(rel, text);
  for (const [needle, why] of FORBIDDEN) {
    if (text.includes(needle)) errors.push(`${rel} 仍含旧结论 "${needle}"（${why}）`);
  }
}

// 21 个模块都必须出现在状态表
const plans = texts.get('docs/V2_MODULE_PLANS.md') || '';
for (const id of MODULES) {
  if (!plans.includes(`| ${id} `)) errors.push(`V2_MODULE_PLANS.md 状态表缺模块 ${id}`);
}

// README 本地链接必须存在
const readme = texts.get('README.md') || '';
for (const m of readme.matchAll(/\]\((?!https?:|#)([^)]+)\)/g)) {
  const rel = m[1].split('#')[0];
  if (!rel || rel.startsWith('mailto:')) continue;
  if (!existsSync(join(ROOT, rel))) errors.push(`README 链接不存在: ${rel}`);
}

// 部署手册必须记录当前 schema 与部署证据
const deploy = texts.get('docs/DEPLOY_13.md') || '';
if (!deploy.includes('v42')) errors.push('DEPLOY_13.md 未记录 schema v42');
if (!deploy.includes('data.bak-')) errors.push('DEPLOY_13.md 未记录数据备份点');
if (!deploy.includes('aidulc:pre-v2')) errors.push('DEPLOY_13.md 未记录回滚镜像 tag');

if (errors.length) {
  console.error('docs:consistency 失败:');
  errors.forEach((e) => console.error('  - ' + e));
  process.exit(1);
}
console.log(`docs:consistency 通过: ${ACTIVE.length} 份活跃文档, ${MODULES.length} 个模块, README 链接全部存在`);
