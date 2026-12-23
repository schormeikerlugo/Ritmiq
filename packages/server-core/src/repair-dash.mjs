// Offline maintenance. Reads a JSON array of selected video IDs on stdin.
// node repair-dash.mjs /data/shared-audio [--apply /data/backups/<run>]
import { link, lstat, mkdir, readFile, rename, unlink, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { randomUUID } from 'node:crypto';
import { dashDurationOffset } from './dash-duration.js';

const [dir, flag, backup] = process.argv.slice(2);
if (!dir || (flag && (flag !== '--apply' || !backup || resolve(dir) === resolve(backup)))) {
  throw new Error('Expected directory and optional --apply BACKUP');
}
let input = '';
for await (const chunk of process.stdin) input += chunk;
const ids = JSON.parse(input);
if (!Array.isArray(ids) || !ids.length || ids.some(id => typeof id !== 'string' || !/^[\w-]{11}$/.test(id))) {
  throw new Error('Expected JSON array of video IDs');
}
if (backup) await mkdir(backup, { mode: 0o700 });
const report = { checked: 0, eligible: 0, replaced: 0, unchanged: 0 };
for (const id of new Set(ids)) {
  const name = `${id}.m4a`;
  const path = join(dir, name);
  const stat = await lstat(path);
  if (!stat.isFile() || stat.size > 128 * 1024 * 1024) throw new Error('Unexpected input file');
  const bytes = await readFile(path);
  report.checked++;
  const offset = dashDurationOffset(bytes, stat.size);
  if (offset == null) { report.unchanged++; continue; }
  report.eligible++;
  if (!backup) continue;
  const tmp = join(dir, `.${randomUUID()}.repair`);
  const saved = join(backup, name);
  try {
    await link(path, saved);
    const duration = bytes.readUInt32BE(offset);
    bytes.writeUInt32BE(0, offset);
    await writeFile(tmp, bytes, { mode: stat.mode & 0o777, flag: 'wx', flush: true });
    if (!(await readFile(tmp)).equals(bytes)) throw new Error('Temporary file verification failed');
    bytes.writeUInt32BE(duration, offset);
    if (!(await readFile(saved)).equals(bytes) || (await lstat(path)).ino !== stat.ino) {
      throw new Error('Source changed during repair');
    }
    await rename(tmp, path);
    report.replaced++;
  } finally {
    await unlink(tmp).catch(e => { if (e.code !== 'ENOENT') throw e; });
  }
}
console.log(JSON.stringify(report));
