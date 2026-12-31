// Optional regeneration only. Native builds never run Node or open a profile.
const fs = require('node:fs');
const path = require('node:path');
const f = require('../../desktop/visual/fixtures.cjs');
const assets = path.resolve(__dirname, '../assets');
const quotes = JSON.stringify;
const tracks = f.local.map((t, i) => {
  const art = t.coverUrl ? i%32 : null;
  return `    Track { title: ${quotes(t.title)}, artist: ${quotes(t.artist)}, album: ${quotes(t.album)}, seconds: ${t.durationSeconds}, saved: ${t.isDownloaded}, art: ${art === null ? 'None' : `Some(${art})`} },`;
});
const lists = f.lists.map(l => {
  const ids = f.membership.filter(m=>m.playlist_id===l.id).map(m=>f.tracks.findIndex(t=>t.id===m.track_id));
  return `    (${quotes(l.name)}, &[${ids.join(', ')}]),`;
});
const plays = f.local.map(t => f.history.filter(event => event.track_id === t.id).length);
const art = Array.from({length:32},(_,i)=>{
  fs.writeFileSync(path.join(assets,`cover-${i}.svg`),f.artwork(i));
  return `    include_str!("cover-${i}.svg"),`;
});
fs.writeFileSync(path.join(assets,'demo.rs'),`// Generated from apps/desktop/visual/fixtures.cjs by scripts/export-demo.cjs.
pub const TRACKS: &[Track] = &[
${tracks.join('\n')}
];
pub const LISTS: &[(&str, &[usize])] = &[
${lists.join('\n')}
];
pub const PLAYS: &[usize] = &[${plays.join(', ')}];
const ART: &[&str] = &[
${art.join('\n')}
];
`);
