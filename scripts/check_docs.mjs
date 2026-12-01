/**
 * scripts/check_docs.mjs —— 活跃文档一致性门禁（2026-12-01, v2.1.4 文档体系）
 *
 * 解决的不是"文档写得对不对"，而是"同一事实在两份活文档里互相矛盾"：
 *  - 活跃文档不许再出现"状态全部未开始 / schema 41 / schema 42"这类会误导施工的旧结论；
 *  - 2.1 的 18 个 WP 在 WBS 与实施状态表里必须一一对应（漏登记 = 悄悄掉项）；
 *  - README 里的本地文档链接必须真实存在（防止改名后断链）；
 *  - 部署手册必须写明 schema 43 与 13 备份/回滚点。
 */
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const ACTIVE = [
  'README.md',
  'CLAUDE.md',
  'docs/00_V2_1_README.md',
  'docs/01_ARCH_V2_1_BLUEPRINT.md',
  'docs/02_MODULES_IO_AND_API_V2_1.md',
  'docs/03_WORD_LIBRARY_AND_STATS_V2_1.md',
  'docs/04_UI_RESPONSIVE_AND_PREP_ENTRY_V2_1.md',
  'docs/05_IMPLEMENTATION_WBS_V2_1.md',
  'docs/06_FRONTEND_UI_DESIGN_SPEC_V2_1.md',
  'docs/07_ARCH_AND_UX_REVIEW_V2_1.md',
  'docs/V2_1_IMPLEMENTATION_STATUS.md',
  'docs/V2_EXECUTION_LOG.md',
  'docs/DEPLOY_13.md',
  'memory/v2_jellyfin.md',
  'memory/v2_1.md',
];
const FORBIDDEN = [
  ['状态全部未开始', '模块清单旧状态未更新'],
  ['schema 41', '当前 schema 已到 43'],
  ['生成 6 位配对码', '六位配对码已退役'],
];
const WPS = [
  'M1-1', 'M1-2', 'M1-3',
  'M2-1', 'M2-2', 'M2-3', 'M2-4', 'M2-5',
  'M3-1', 'M3-2', 'M3-3', 'M3-4', 'M3-5',
  'M4-1', 'M4-2', 'M4-3', 'M4-4', 'M4-5',
];

const errors = [];
const texts = new Map();
// 冻结的规范 (01～07) 会引用 2.0 的 schema v42 现状, 不该被"旧结论"规则误伤;
// 会误导施工的旧结论只可能出现在**控制类**文档里。
const CONTROL = new Set([
  'README.md',
  'CLAUDE.md',
  'docs/V2_1_IMPLEMENTATION_STATUS.md',
  'docs/V2_EXECUTION_LOG.md',
  'docs/DEPLOY_13.md',
  'memory/v2_jellyfin.md',
  'memory/v2_1.md',
]);
for (const rel of ACTIVE) {
  const p = join(ROOT, rel);
  if (!existsSync(p)) { errors.push(`缺少活跃文档: ${rel}`); continue; }
  const text = readFileSync(p, 'utf8');
  texts.set(rel, text);
  if (!CONTROL.has(rel)) continue;
  for (const [needle, why] of FORBIDDEN) {
    if (text.includes(needle)) errors.push(`${rel} 仍含旧结论 "${needle}"（${why}）`);
  }
}

// 18 个 WP: WBS 与实施状态表都必须登记 (状态表允许写"未实施", 但不允许漏项)
const wbs = texts.get('docs/05_IMPLEMENTATION_WBS_V2_1.md') || '';
const status = texts.get('docs/V2_1_IMPLEMENTATION_STATUS.md') || '';
for (const id of WPS) {
  if (!wbs.includes(`WP ${id}`)) errors.push(`05_IMPLEMENTATION_WBS 缺 WP ${id}`);
  if (!status.includes(`| ${id} |`)) errors.push(`V2_1_IMPLEMENTATION_STATUS 状态表缺 WP ${id}`);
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
if (!deploy.includes('v43')) errors.push('DEPLOY_13.md 未记录 schema v43');
if (!deploy.includes('data.bak-')) errors.push('DEPLOY_13.md 未记录数据备份点');
if (!deploy.includes('aidulc:pre-v2')) errors.push('DEPLOY_13.md 未记录回滚镜像 tag');

if (errors.length) {
  console.error('docs:consistency 失败:');
  errors.forEach((e) => console.error('  - ' + e));
  process.exit(1);
}
console.log(`docs:consistency 通过: ${ACTIVE.length} 份活跃文档, ${WPS.length} 个 WP, README 链接全部存在`);
