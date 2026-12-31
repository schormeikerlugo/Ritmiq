// One replica per active profile. Keep the last complete snapshot until the
// entire replacement has passed ownership and referential-integrity checks.
export function libraryDelta(request) {
  let state;
  return function load(owner) {
    if (!owner) return Promise.resolve(null);
    if (state?.owner !== owner) state = { owner, rev: -1, songs: new Map(), lists: new Map() };
    const current = state;
    if (current.unsupported) return Promise.resolve(null);
    if (current.pending) return current.pending;
    current.pending = Promise.resolve().then(() => request(current.rev)).then(({ data, error }) => {
      if (state !== current) throw Error('La sesión cambió.');
      if (error?.code === 'PGRST202' || error?.code === '42883') {
        current.unsupported = true;
        return null;
      }
      if (error) throw error;
      if (
        !data || data.owner !== owner || !Number.isSafeInteger(data.rev) ||
        (!data.reset && (current.rev < 0 || data.rev < current.rev))
      ) return null;
      const songs = new Map(data.reset ? [] : current.songs),
        lists = new Map(data.reset ? [] : current.lists);
      for (const id of data.replace) songs.delete(id);
      for (const id of data.relists) lists.delete(id);
      for (const row of data.songs) {
        if (row.user_id !== owner || !row.id || !row.source || !row.created_at) {
          throw Error('Pista inválida');
        }
        songs.set(row.id, row);
      }
      for (const row of data.lists) {
        if (row.user_id !== owner || !row.id || !Array.isArray(row.tracks)) {
          throw Error('Lista inválida');
        }
        lists.set(row.id, row);
      }
      const order = data.ordering ?? current.order;
      if (
        !order || order.length !== lists.size || new Set(order).size !== order.length ||
        order.some((id) => !lists.has(id) || lists.get(id).tracks.some((t) => !songs.has(t)))
      ) throw Error('Revisión incompleta');
      Object.assign(current, { rev: data.rev, songs, lists, order });
      return {
        songs: [...songs.values()].sort((a, b) =>
          b.created_at.localeCompare(a.created_at) || a.id.localeCompare(b.id)
        ),
        lists: order.map((id) => lists.get(id)),
        contents: Object.fromEntries(order.map((id) => [id, [...lists.get(id).tracks]])),
      };
    }).finally(() => {
      current.pending = null;
    });
    return current.pending;
  };
}
