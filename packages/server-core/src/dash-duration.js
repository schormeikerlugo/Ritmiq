import { open } from 'node:fs/promises';

export const HEADER_BYTES = 16 * 1024;

// AVFoundation adds the duration of the initialization track to that of the
// fragments. Only clear mdhd.duration for an empty audio track whose entire
// duration AND file size are accounted for by the contiguous segment index.
// The movie header, time scale, offsets, edit list and audio remain intact.
export function dashDurationOffset(b, size) {
  const tag = (i, name) => i + 4 <= b.length && b.toString('latin1', i, i + 4) === name;
  const u32 = (i) => b.readUInt32BE(i);
  function child(parent, type, minimum) {
    if (parent == null) return null;
    const end = parent + u32(parent);
    if (end > b.length) return null;
    let found = null;
    for (let i = parent + 8; i < end;) {
      if (i + 8 > end) return null;
      const n = u32(i);
      if (n < 8 || i + n > end) return null;
      if (tag(i + 4, type)) {
        if (found != null || n < minimum) return null;
        found = i;
      }
      i += n;
    }
    return found;
  }
  if (!tag(4, 'ftyp') || !tag(8, 'dash')) return null;
  const movie = u32(0);
  if (movie < 16 || !tag(movie + 4, 'moov') || u32(movie) < 8 ||
      !child(movie, 'mvex', 16)) return null;
  const media = child(child(movie, 'trak', 16), 'mdia', 16);
  const handler = child(media, 'hdlr', 24);
  const header = child(media, 'mdhd', 32);
  const table = child(child(media, 'minf', 16), 'stbl', 16);
  const times = child(table, 'stts', 16);
  if (!handler || !tag(handler + 16, 'soun') || !header || b[header + 8] !== 0 ||
      !times || u32(times + 12) !== 0) return null;
  const scale = u32(header + 20), duration = u32(header + 24);
  const index = movie + u32(movie);
  if (!scale || !duration || duration === 0xffffffff || index + 32 > b.length ||
      !tag(index + 4, 'sidx') || b[index + 8] !== 0 || u32(index + 16) !== scale ||
      u32(index + 24) !== 0) return null;
  const entries = b.readUInt16BE(index + 30);
  const end = index + 32 + entries * 12;
  if (!entries || end !== index + u32(index) || !tag(end + 4, 'moof')) return null;
  let bytes = end, ticks = 0;
  for (let i = index + 32; i < end; i += 12) {
    const length = u32(i);
    if (length < 8 || length >= 0x80000000) return null;
    bytes += length;
    ticks += u32(i + 4);
  }
  return bytes === size && ticks === duration ? header + 24 : null;
}

// For completed downloads before publication, or a private migration copy.
export async function normalizeDashFile(path) {
  const file = await open(path, 'r+');
  try {
    const { size } = await file.stat();
    const b = Buffer.alloc(Math.min(HEADER_BYTES, size));
    const { bytesRead } = await file.read(b, 0, b.length, 0);
    const offset = dashDurationOffset(b.subarray(0, bytesRead), size);
    if (offset == null) return false;
    const { bytesWritten } = await file.write(Buffer.alloc(4), 0, 4, offset);
    if (bytesWritten !== 4) throw new Error('Incomplete MP4 header write');
    return true;
  } finally {
    await file.close();
  }
}
