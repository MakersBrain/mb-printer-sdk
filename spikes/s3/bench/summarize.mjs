// SPDX-License-Identifier: AGPL-3.0-or-later
// Spike S3: median and range of each timing, per kind, variant and CPU rate.
// Usage: node summarize.mjs results.jsonl
import { readFileSync } from 'node:fs';

const rows = readFileSync(process.argv[2], 'utf8')
  .split('\n')
  .filter((line) => line.startsWith('{'))
  .map((line) => JSON.parse(line));
const fields = (process.env.FIELDS ?? 'compileMs,instantiateMs,firstCallMs,inlineReadyMs,secondCallMs,workerInstantiateMs,workerFirstCallMs').split(',');
const groups = new Map();
for (const row of rows) {
  const key = `${row.rate}x ${row.kind} ${row.variant}`;
  if (!groups.has(key)) groups.set(key, []);
  groups.get(key).push(row);
}
const median = (values) => {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = sorted.length >> 1;
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
};
const cell = (values) =>
  values.some((value) => value === undefined) ? 'n/a' : `${median(values).toFixed(1)} (${Math.min(...values).toFixed(1)}-${Math.max(...values).toFixed(1)})`;
console.log(['group', 'n', ...fields, 'load1', 'codeCacheKB', 'delivery'].join('\t'));
for (const [key, group] of [...groups].sort()) {
  const loads = group.map((row) => row.load1);
  const cache = group.map((row) => row.wasmCodeCacheBytes).filter((value) => value !== undefined);
  console.log(
    [
      key,
      group.length,
      ...fields.map((field) => cell(group.map((row) => row[field]))),
      `${Math.min(...loads).toFixed(1)}-${Math.max(...loads).toFixed(1)}`,
      cache.length ? (median(cache) / 1024).toFixed(0) : '',
      [...new Set(group.map((row) => row.deliveryType || 'network'))].join('/'),
    ].join('\t'),
  );
}
