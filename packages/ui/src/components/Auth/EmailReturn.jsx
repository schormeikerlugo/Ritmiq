import { useEffect, useState } from 'react';
import logo from '../../assets/logotipo.png';
import { supabase } from '../../lib/supabase.js';
import { Button } from '../primitives/index.js';
import { RequestEmail } from './RequestEmail.jsx';
import { ResetPasswordView } from './views/ResetPasswordView.jsx';
import styles from './EmailReturn.module.css';

function Signal({ success }) {
  return (
    <svg className={styles.signal} viewBox="0 0 340 112" fill="none" aria-hidden="true">
      <defs><linearGradient id="signal" x1="0" x2="1">
        <stop stopColor="#885eff" /><stop offset="1" stopColor="#65cbff" />
      </linearGradient></defs>
      <g stroke="url(#signal)" strokeWidth="4" strokeLinecap="round">
        {[-1, 1].map(side => (
          <path key={side} className={styles.bars} d={[8,18,42,24,10,32,58,27,12,24,8,14,4].map((height,i) =>
            `M${170 + side * (64 + i * 8.5)} ${56 - height / 2}v${height}`).join(' ')} />
        ))}
        <circle cx="170" cy="56" r="45" fill="#1c1931" />
      </g>
      <path className={styles.mark} stroke="#f8f7ff" strokeWidth="5" strokeLinecap="round" strokeLinejoin="round"
        d={success ? 'M150 56l14 14 26-29' : 'M170 35v23m0 15v1'} />
    </svg>
  );
}

export function EmailReturn({ result, onFinish }) {
  const [state, setState] = useState(null);
  const [current, setCurrent] = useState(null);
  const [paused, setPaused] = useState(false);
  const [resent, setResent] = useState(false);
  useEffect(() => {
    let active = true;
    result.then(async outcome => {
      if (!active) return;
      setState(outcome);
      if (!outcome.user) {
        const { data } = await supabase.auth.getUser().catch(() => ({ data: null }));
        if (active) setCurrent(data?.user);
      }
    });
    return () => { active = false; };
  }, [result]);

  const user = state?.user;
  const recovery = state?.type === 'recovery';
  useEffect(() => {
    if (!user || recovery || paused) return;
    const timer = setTimeout(onFinish, 6000);
    return () => clearTimeout(timer);
  }, [user, recovery, paused, onFinish]);

  if (user && recovery) return <ResetPasswordView userId={user.id} />;
  const name = user?.user_metadata?.display_name;
  const greeting = typeof name === 'string' && name.trim() ? `¡Hola, ${name.trim().split(/\s+/)[0]}! ` : '';
  const signup = state?.type === 'signup';
  const title = signup ? '¡Tu cuenta está verificada!' : state?.type === 'email_change'
    ? 'Correo actualizado' : 'Ya estás en Ritmiq';
  return (
    <main className={styles.screen}>
      <section className={styles.panel}>
        <img className={styles.logo} src={logo} alt="Ritmiq" />
        {!state ? <p role="status">Comprobando tu enlace…</p> : user ? (
          <>
            <Signal success />
            <div role="status">
              <h1 className={styles.title}>{title}</h1>
              <p className={styles.copy}>{greeting}Tu música, tus playlists y tus amigos te esperan.</p>
            </div>
            <Button fullWidth size="lg" onClick={onFinish}>Empezar a escuchar →</Button>
            {!paused && <button className={styles.switch} onClick={() => setPaused(true)}>
              Continuaremos automáticamente · Pausar
            </button>}
          </>
        ) : (
          <>
            <Signal success={resent} />
            <div role="status" hidden={resent}>
              <h1 className={styles.title}>Este enlace ya no funciona</h1>
              <p className={styles.copy}>Puede haber caducado o haberse usado antes. Si ya confirmaste tu correo, inicia sesión.</p>
              {current?.email_confirmed_at && <p className={styles.copy}>La cuenta abierta en este navegador, <strong>{current.email}</strong>, ya está verificada.</p>}
            </div>
            <RequestEmail onFinish={onFinish} signedIn={!!current} recovery={recovery} onSent={() => setResent(true)} />
          </>
        )}
      </section>
    </main>
  );
}
