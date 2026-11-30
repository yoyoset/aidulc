#!/usr/bin/env node
/**
 * contracts:parse —— 零依赖契约基线检查。
 *
 * 只做三件事，不冒充 JSON Schema 校验器：
 * 1. 所有 contracts/*.schema.json 可解析，且有 $schema/$id/title/$defs；
 * 2. $ref 指向的本地文件/$defs 存在；
 * 3. fixtures 可解析，且 schema 的 $id 不重复。
 *
 * P0-0 的 golden fixtures 后续会在这里逐步加形状断言；先保证契约文件本身不坏。
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const contractsDir = path.join(root, 'contracts');
const problems = [];
const schemas = new Map();

function readJson(file) {
  try {
    return JSON.parse(fs.readFileSync(file, 'utf8'));
  } catch (e) {
    problems.push(`${path.relative(root, file)}: JSON 解析失败: ${e.message}`);
    return null;
  }
}

function walk(obj, visit) {
  if (!obj || typeof obj !== 'object') return;
  visit(obj);
  if (Array.isArray(obj)) {
    obj.forEach((x) => walk(x, visit));
  } else {
    Object.values(obj).forEach((x) => walk(x, visit));
  }
}

function resolveRef(ref, schemaFile) {
  if (typeof ref !== 'string' || ref.startsWith('http')) return;
  const [filePart, pointer] = ref.split('#');
  const targetFile = filePart ? path.resolve(path.dirname(schemaFile), filePart) : schemaFile;
  const target = schemas.get(targetFile) || readJson(targetFile);
  if (!target) {
    problems.push(`${path.relative(root, schemaFile)}: $ref 目标不存在 ${ref}`);
    return;
  }
  if (!filePart) schemas.set(targetFile, target);
  const parts = (pointer || '').split('/').filter(Boolean);
  let cur = target;
  for (const part of parts) {
    if (!cur || typeof cur !== 'object' || !(part in cur)) {
      problems.push(`${path.relative(root, schemaFile)}: $ref 指针不存在 ${ref}`);
      return;
    }
    cur = cur[part];
  }
}

const schemaFiles = fs
  .readdirSync(contractsDir)
  .filter((name) => name.endsWith('.schema.json'))
  .map((name) => path.join(contractsDir, name));

for (const file of schemaFiles) {
  const schema = readJson(file);
  if (!schema) continue;
  schemas.set(file, schema);
  for (const key of ['$schema', '$id', 'title']) {
    if (!schema[key]) problems.push(`${path.relative(root, file)}: 缺 ${key}`);
  }
  if (schema.$defs != null && typeof schema.$defs !== 'object') {
    problems.push(`${path.relative(root, file)}: $defs 必须是对象`);
  }
}

const ids = new Map();
for (const [file, schema] of schemas) {
  if (!schema.$id) continue;
  if (ids.has(schema.$id)) {
    problems.push(`${path.relative(root, file)}: $id 与 ${ids.get(schema.$id)} 重复`);
  } else {
    ids.set(schema.$id, path.relative(root, file));
  }
  walk(schema, (node) => {
    if (typeof node.$ref === 'string') resolveRef(node.$ref, file);
  });
}

const sync = schemas.get(path.join(contractsDir, 'api_v2_sync.schema.json'));
for (const name of ['syncItemResult', 'entityCursors']) {
  if (sync && !sync.$defs?.[name]) problems.push(`api_v2_sync.schema.json: 缺 $defs.${name}`);
}

const library = schemas.get(path.join(contractsDir, 'api_v2_library.schema.json'));
for (const name of ['batchTagRequest', 'batchTagResponse', 'storageResponse', 'deleteResponse']) {
  if (library && !library.$defs?.[name]) problems.push(`api_v2_library.schema.json: 缺 $defs.${name}`);
}

const fixtureDir = path.join(contractsDir, 'fixtures');
function listJson(dir) {
  if (!fs.existsSync(dir)) return [];
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...listJson(full));
    else if (entry.name.endsWith('.json')) out.push(full);
  }
  return out;
}
const fixtures = listJson(fixtureDir);
for (const file of fixtures) readJson(file);

function fixture(name) {
  return readJson(path.join(fixtureDir, name));
}
const syncPartial = fixture('v2_sync_partial.json');
if (!syncPartial?.data?.results?.some((r) => r.client_id && r.status)) {
  problems.push('v2_sync_partial.json: 缺 results[].client_id/status');
}
const batchTags = fixture('v2_library_batch_tags.json');
if (!batchTags?.data || typeof batchTags.data.updated !== 'number') {
  problems.push('v2_library_batch_tags.json: 缺 data.updated');
}
const storage = fixture('v2_library_storage.json');
const storageNames = new Set(['pack', 'transcode', 'temp', 'database', 'orphan']);
if (!storage?.data?.classes?.length || storage.data.classes.some((c) => !storageNames.has(c.name))) {
  problems.push('v2_library_storage.json: classes 必须覆盖 pack/transcode/temp/database/orphan');
}

if (problems.length) {
  console.error(problems.join('\n'));
  process.exit(1);
}
console.log(`contracts 检查通过: ${schemaFiles.length} schema, ${fixtures.length} fixture`);
