import { useEffect, useState } from 'react';
import { supabase } from '../../../lib/supabase.js';
import { useLibraryStore } from '../../../stores/library.js';
import { SettingsGroup } from '../SettingsGroup.jsx';
import { SettingRow } from '../SettingRow.jsx';
import { LinkButton } from '../controls/LinkButton.jsx';
import { Modal } from '../../Modal/Modal.jsx';
import { Button } from '../../primitives/index.js';
import styles from './MusicReview.module.css';

export function MusicReview() {
  const [open, setOpen] = useState(false);
  return <SettingsGroup title="Biblioteca">
    <SettingRow label="Revisar información musical" description="Comprueba los títulos y artistas antes de aplicar cambios."
      control={<LinkButton onClick={() => setOpen(true)}>Revisar</LinkButton>} />
    {open && <Review onClose={() => setOpen(false)} />}
  </SettingsGroup>;
}

function Review({ onClose }) {
  const [data, setData] = useState(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  const [tab, setTab] = useState('safe');
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    let live = true;
    supabase.rpc('music_review').then(({ data, error }) => {
      if (!live) return;
      if (error) setNotice('No se pudo consultar la biblioteca. Revisa tu conexión.');
      else setData(data);
    });
    return () => { live = false; };
  }, [revision]);

  const rows = data ? (tab === 'inbox' ? data.inbox : data.changes.filter(x => x.kind === tab)) : [];
  async function submit(items, approve) {
    if (busy) return;
    const inbox = tab === 'inbox';
    const prompt = inbox ? (approve ? '¿Publicar esta propuesta en el catálogo?' : '¿Descartar la propuesta?') :
      `¿Aplicar ${items.length} ${items.length === 1 ? 'cambio' : 'cambios'} en tu biblioteca? Podrás restaurar cada original.`;
    if (!window.confirm(prompt)) return;
    setBusy(true);
    try {
      const { error } = inbox
        ? await supabase.rpc('music_decide', { p_id: items[0].id, p_approve: approve })
        : await supabase.rpc('music_apply', { p_items: items });
      if (error) throw error;
      if (!inbox) useLibraryStore.getState().applyReviewed(items);
      setNotice(inbox ? 'Propuesta revisada.' : 'Cambios guardados. Las descargas se conservan.');
      if (inbox && data.inbox.length === 1) setTab('safe');
    } catch { setNotice('No se aplicaron los cambios. Revisa la lista actualizada.'); }
    finally { setBusy(false); setData(null); setRevision(n => n + 1); }
  }
  return <Modal title="Revisar información musical" size="md" onClose={onClose}>
    <div className={styles.body}>
      {notice && <p role="status">{notice}</p>}
      {!data && !notice && <p>Revisando tu biblioteca…</p>}
      {data && <>
        <p>{data.total} canciones · {data.matched} identificadas · {data.protected} editadas · {data.unknown} sin identificar</p>
        <div className={styles.actions}>
          {[['safe','Seguras'],['review','Por revisar'],['inbox','Propuestas']].map(([key,title]) => {
            const count = key === 'inbox' ? data.inbox.length : data.changes.filter(x => x.kind === key).length;
            if (!count && key === 'inbox') return null;
            return <button key={key} aria-pressed={tab === key} onClick={() => setTab(key)}>{title} · {count}</button>;
          })}
        </div>
        {tab === 'safe' && rows.length > 1 &&
          <Button disabled={busy} onClick={() => submit(rows)}>Aplicar las {rows.length} seguras</Button>}
        {!rows.length && <p>No hay cambios pendientes en esta sección.</p>}
        {rows.map(x => <div key={x.id} className={styles.row}>
          <span>{tab === 'inbox' ? `${x.previous ?? x.yt_id} · ${x.previous_artist ?? 'Sin artista'}` : `${x.title} · ${x.artist ?? 'Sin artista'}`}</span>
          <strong>{tab === 'inbox' ? `${x.title} · ${x.artist}${x.album ? ` · ${x.album}` : ''}` : `${x.proposed} · ${x.performer ?? 'Sin artista'}`}</strong>
          <div className={styles.actions}>
            <Button size="sm" variant="subtle" disabled={busy} onClick={() => submit([x], true)}>{tab === 'inbox' ? 'Publicar' : 'Aplicar'}</Button>
            {tab === 'inbox' && <Button size="sm" variant="ghost" disabled={busy} onClick={() => submit([x], false)}>Descartar</Button>}
          </div>
        </div>)}
      </>}
    </div>
  </Modal>;
}
