// Entirely synthetic data for repeatable screenshots. Never use a user's DB.
const clock = Date.parse('2026-12-30T16:30:00Z');
const iso = (hours = 0) => new Date(clock - hours * 3600000).toISOString();
const uuid = n => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const image = n => `https://fixture.invalid/art/${n}.svg`;
const me = uuid(1);
const user = { id: me, email: 'alex@example.invalid', email_confirmed_at: iso(240), role: 'authenticated' };
const people = ['Alex Ríos', 'Luna Díaz', 'Mara Sol', 'Nico Vera'].map((name, i) => ({
  user_id: uuid(i + 1), username: ['alex', 'luna', 'mara', 'nico'][i], display_name: name,
  avatar_url: image(21 + i), show_activity: true, timezone: 'America/Caracas',
  bio: 'Entre sintetizadores, viajes y conciertos al aire libre.', version: iso(48),
}));
const artists = ['Atlas Sur', 'Luz Polar', 'Nara', 'Círculo Azul', 'Costa', 'Leo Norte', 'Ámbar', 'Neón'];
const albums = ['Meridiano', 'Sol de invierno', 'Órbita', 'Mares', 'Estudio 72', 'Desde el sur', 'Humo', 'Línea de luz'];
const titles = [
  'Mapa nocturno', 'Bruma', 'La última señal', 'Mar abierto', 'Calle del sol', 'Otro lugar', 'Faro', 'Cerca del cielo',
  'La ciudad que dejamos atrás (En vivo en el Teatro del Puerto)', 'Sin gravedad', 'Aire', 'Punto de fuga',
  'Puentes', 'De vuelta', 'Cometa', 'Mañana', 'Sin prisa', 'El reflejo', 'Raíces', 'Marea baja',
  'Eclipse', 'Día cero', 'Verano en casa', 'Polvo de estrellas', 'Horizonte', 'Azul profundo', 'Bajo la lluvia', 'Estación',
  'Jardín', 'A solas', 'Luna llena', 'Norte', 'Desvelo', 'Boreal', '風の音', 'Tiempo lento',
  'Solsticio', 'Puerto', 'Paralelo', 'Tarde de abril', 'Caminos', 'Madrugada', 'Lejos de aquí', 'Eco',
  'Dos soles', 'En el aire', 'La frontera', 'Final de viaje',
];
const tracks = titles.map((title, i) => ({
  id: uuid(100 + i), user_id: me, source: 'youtube', yt_id: `demo${String(i).padStart(7, '0')}`,
  title, artist: artists[i % 8], album: albums[i % 8], cover_url: i === 9 ? null : image(i),
  duration_seconds: 225 + i * 31 % 140, created_at: iso(i + 1), updated_at: iso(i + 1),
  metadata_edited: false, is_downloaded: false,
}));
const local = tracks.map((t, i) => ({
  id: t.id, userId: me, source: t.source, ytId: t.yt_id, title: t.title, artist: t.artist, album: t.album,
  coverUrl: t.cover_url, durationSeconds: t.duration_seconds, createdAt: t.created_at,
  metadataEdited: false, filePath: i % 3 === 0 ? `/fixture/${i}.m4a` : null, isDownloaded: i % 3 === 0,
}));
const lists = ['Favoritas', 'Ruta nocturna', 'Para concentrarme', 'El viaje de vuelta', 'Desde el balcón', 'Café de domingo', 'Horizontes', 'Rock alternativo', 'Sin canciones'].map((name, i) => ({
  id: uuid(200 + i), user_id: me, name, is_favorites: i === 0, is_offline: false, visibility: 'private',
  sort_key: 10 - i, created_at: iso(i), updated_at: iso(i), cover_url: i && i < 8 ? image(i + 9) : null,
}));
const membership = lists.flatMap((list, i) => tracks.slice(0, [8, 48, 25, 16, 10, 7, 6, 12, 0][i])
  .map((t, position) => ({ playlist_id: list.id, track_id: t.id, position })));
const history = Array.from({ length: 96 }, (_, i) => {
  const t = tracks[i % (i < 40 ? 16 : 28)];
  return { ...t, id: uuid(300 + i), track_id: t.id, played_at: iso(1 + i * 4),
    duration_played_seconds: i % 4 === 1 ? 80 : t.duration_seconds };
});
const videos = tracks.slice(0, 12).map((t, i) => ({
  id: `test${String(i).padStart(7,'0')}`, ytId: `test${String(i).padStart(7,'0')}`, title: t.title, artist: t.artist, uploader: t.artist,
  duration: t.duration_seconds, thumbnail: t.cover_url, playcount: 135500,
}));
const channels = artists.slice(0, 5).map((title, i) => ({ id: uuid(500 + i), title, thumbnail: image(21 + i), verified: i === 0 }));
const playlists = lists.slice(1, 6).map((l, i) => ({ id: 'PLdemo0000000000000' + i, title: 'Sesión ' + (i + 1), author: artists[i], thumbnail: l.cover_url }));
const changes = [0,1,2,3].map(i => ({
  id: tracks[i].id, updated_at: iso(), title: `${tracks[i].artist} - ${tracks[i].title} (Official Video)`,
  artist: tracks[i].artist, proposed: tracks[i].title, performer: tracks[i].artist, kind: i < 3 ? 'safe' : 'review',
}));
const palette = [
  ['142348','3261af','ff9878'], ['45295b','ca5473','ffd9ab'], ['182b30','03a395','e5fb98'],
  ['182038','6064ca','ffdec8'], ['79211f','f37549','ffdc83'], ['19231f','6b835f','ece6cb'],
  ['242141','9a69bb','ffbba8'], ['321722','a82b57','ffd4eb'],
];
function artwork(i) {
  const [ink,shade,light] = palette[i % palette.length];
  const shape = [
    `<circle cx="190" cy="219" r="127" fill="#${light}"/>` +
      Array.from({length: 9}, (_, k) => `<path d="M0 ${280+k*14}L127 ${180+k*15}L250 ${255+k*12}L350 ${188+k*17}L480 ${267+k*15}V480H0Z" fill="${k%2 ? '#'+ink : '#'+shade}"/>`).join(''),
    Array.from({length: 18}, (_, k) => `<ellipse cx="243" cy="223" rx="${190-k*7}" ry="89" fill="none" stroke="#${light}" stroke-width="4" transform="rotate(${k*9} 243 223)"/>`).join(''),
    `<path d="M70 342L240 50L410 342Z" fill="#${light}"/><circle cx="241" cy="281" r="132" fill="#${ink}"/><circle cx="166" cy="229" r="43" fill="#${shade}"/>`,
    Array.from({length: 21}, (_, k) => `<path d="M-20 ${90+12*k}Q150 ${40+k*18} 236 ${168+k*6}T500 ${95+15*k}" fill="none" stroke="#${light}" stroke-width="6"/>`).join(''),
  ][(i + Math.floor(i/8)) % 4];
  return `<svg xmlns="http://www.w3.org/2000/svg" width="480" height="480" viewBox="0 0 480 480">
    <defs><linearGradient id="g" x2="0.35" y2="1"><stop stop-color="#${shade}"/><stop offset="1" stop-color="#${ink}"/></linearGradient></defs>
    <rect width="480" height="480" fill="url(#g)"/>${shape}
    <text x="23" y="448" font-size="29" font-family="sans-serif" font-weight="700" fill="#${light}" letter-spacing="3">${albums[i%8].toUpperCase()}</text></svg>`;
}
function data(url, state) {
  const u = new URL(url);
  const param = k => u.searchParams.get(k);
  const endpoint = u.pathname.split('/').pop();
  const first = tracks[0];
  switch (endpoint) {
    case 'health': return { ok: true, service: 'ritmiq' };
    case 'user': return user;
    case 'profiles': return param('user_id')?.startsWith('in.') ? people.slice(1)
      : (people.find(p => `eq.${p.user_id}` === param('user_id')) ?? people[0]);
    case 'friend_changes': return { changed: people.slice(1), removed: [] };
    case 'presence': return [{ ...first, user_id: uuid(2), expires_at: iso(-1), position_seconds: 12 }];
    case 'tracks': return state.empty ? [] : tracks;
    case 'playlists': return state.empty ? lists.slice(0,1) : lists;
    case 'playlist_tracks': return state.empty ? [] : membership;
    case 'ensure_favorites': return lists[0];
    case 'play_history': return state.empty ? [] : history;
    case 'user_streaks': return { current_streak: 17, longest_streak: 24, last_played_date: '2026-12-30', last_daily_celebrated_date: '2026-12-30' };
    case 'music_access': return { version: iso(), can_edit: true, can_restore: true, ...first };
    case 'music_review': return { total: tracks.length, matched: 40, unknown: 3, protected: 1, changes, inbox: [] };
    case 'track_art': return tracks.map(t=>({yt_id:t.yt_id,status:'found',matched_title:t.title,matched_artist:t.artist,cover_url:t.cover_url,cover_small_url:t.cover_url,artist_image_url:image(21)}));
    case 'track_lyrics': return {status:'found',source:'fixture',synced:Array.from({length: 20},(_,i)=>`[00:${String(i*3).padStart(2,'0')}.00]Línea de prueba ${i+1} · ${titles[i]}`).join('\n')};
    case 'recommendations': case 'yt-recs': return { tracks: videos, seed: 'indie' };
    case 'get-profile-playlists': return { playlists: lists.slice(1,4).map(x=>({...x,coverUrl:x.cover_url,trackCount:12})) };
    case 'search-youtube': return param('type') === 'all' ? {videos, channels, playlists, known: []}
      : {items: ({channels, playlists, videos})[param('type')] ?? videos};
    case 'search': return { items: videos };
    case 'check': return {cached:videos.slice(0,4).map(t=>t.id)};
    case 'artist-detail': return {
      name: param('name') || artists[0], image: image(23), listeners: 248500, tags: ['indie','electrónica','pop'],
      bio: 'Proyecto de música electrónica de la costa. En su primer disco experimentó con teclados analógicos y sonidos de la ciudad. Su segundo álbum recoge sesiones en directo y colaboraciones con artistas de distintas ciudades del sur.',
      topTracks: videos.slice(0,6), similar: artists.slice(1,5).map((name,i)=>({name,image:image(i+1)})),
      albums: albums.slice(0,5).map((title,i)=>({title,coverUrl:image(i),year:2026-i,trackCount:10})),
    };
    case 'album-resolve': return {album: param('album') || albums[0], artist: artists[0], coverUrl:image(0),year:2026, tracks:videos};
    case 'yt-playlist-resolve': return { ...playlists[0],coverUrl:image(11), tracks: videos };
    case 'candidates': return { candidates: videos.slice(0,5).map((t,i)=>({...t,album:albums[i],cover:image(i),source:'demo'})) };
    default: return [];
  }
}
module.exports = { clock, user, people, tracks, lists, local, videos, history, membership, artwork, data };
