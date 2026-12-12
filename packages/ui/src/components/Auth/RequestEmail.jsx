import { useEffect, useState } from 'react';
import { supabase } from '../../lib/supabase.js';
import { translateAuthError } from '../../lib/errorMessages.js';
import { Button, TextField, FormError } from '../primitives/index.js';
import styles from './EmailReturn.module.css';

export function RequestEmail({ initialEmail = '', onFinish, signedIn = false, recovery = false, onSent }) {
  const [email, setEmail] = useState(initialEmail);
  const [reset, setReset] = useState(recovery);
  const [sent, setSent] = useState(!!initialEmail);
  const [remaining, setRemaining] = useState(initialEmail ? 60 : 0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    if (!remaining) return;
    const timer = setTimeout(() => setRemaining(remaining - 1), 1000);
    return () => clearTimeout(timer);
  }, [remaining]);

  async function send(event) {
    event.preventDefault();
    if (busy || remaining || !email.trim()) return;
    setError('');
    setBusy(true);
    try {
      const address = email.trim();
      const { error } = reset
        ? await supabase.auth.resetPasswordForEmail(address)
        : await supabase.auth.resend({ type: 'signup', email: address });
      if (error && !['user_not_found', 'email_exists', 'user_already_exists'].includes(error.code)) throw error;
      setSent(true);
      onSent?.();
      setRemaining(60);
    } catch (err) {
      setError(translateAuthError(err, { context: 'forgot' }));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={send} className={styles.form}>
      {sent ? (
        <div role="status">
          <h1 className={styles.title}>Revisa tu correo</h1>
          <p className={styles.copy}>
            {reset ? 'Si existe una cuenta, recibirás un enlace para cambiar la contraseña en '
              : 'Si la cuenta sigue pendiente, recibirás un enlace de confirmación en '}
            <strong>{email.trim()}</strong>. Revisa también la carpeta de spam.
          </p>
        </div>
      ) : (
        <>
          <TextField type="email" required label="Correo electrónico" autoComplete="email"
            value={email} onChange={e => setEmail(e.target.value)} disabled={busy} iconLeft="Mail" />
          <button type="button" className={styles.switch} disabled={busy}
            onClick={() => { setReset(!reset); setError(''); }}>
            {reset ? 'Necesito confirmar mi cuenta' : 'Necesito recuperar mi contraseña'}
          </button>
        </>
      )}
      <FormError onDismiss={() => setError('')}>{error}</FormError>
      <Button type="submit" fullWidth size="lg" disabled={!!remaining} loading={busy} loadingText="Enviando…">
        {remaining ? `Reenviar en ${remaining} s` : sent ? 'Reenviar correo'
          : reset ? 'Enviar enlace de recuperación' : 'Reenviar confirmación'}
      </Button>
      <Button variant="ghost" fullWidth onClick={onFinish}>
        {signedIn ? 'Volver a Ritmiq' : 'Iniciar sesión'}
      </Button>
    </form>
  );
}
