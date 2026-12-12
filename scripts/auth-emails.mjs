// Ejecutar desde la raíz: node --env-file=.env.local scripts/auth-emails.mjs templates|test correo|smtp
import { templates, preview, site } from '../supabase/templates/auth.mjs';
import { createHash } from 'node:crypto';

const [action, recipient] = process.argv.slice(2);
const { SUPABASE_PROJECT_REF: ref, SUPABASE_ACCESS_TOKEN: access, RESEND_API_KEY: key } = process.env;
const sender = 'noreply@ritmiq.org';
const endpoint = `https://api.supabase.com/v1/projects/${ref}/config/auth`;

async function request(url, bearer, method, data, headers = {}) {
  const response = await fetch(url, {
    method, signal: AbortSignal.timeout(25000),
    headers: { Authorization: `Bearer ${bearer}`, 'Content-Type': 'application/json', ...headers },
    body: data && JSON.stringify(data),
  });
  if (!response.ok) throw new Error(`${method} ${new URL(url).hostname}: HTTP ${response.status}`);
  return response.json();
}

async function update(settings) {
  if (!access || !ref) throw new Error('Falta configurar Supabase.');
  const before = await request(endpoint, access, 'GET');
  const changes = Object.fromEntries(Object.entries(settings).filter(([k,v]) => before[k] !== v));
  if (Object.keys(changes).length) await request(endpoint, access, 'PATCH', changes);
  const after = await request(endpoint, access, 'GET');
  const failed = Object.keys(settings).filter(k => k !== 'smtp_pass' && String(after[k]) !== String(settings[k]));
  if (failed.length) throw new Error(`Revisar: ${failed.join(', ')}`);
  console.log(`Configuración ${action} verificada en ${ref}.`);
}

if (action === 'templates') {
  const settings = { site_url: site };
  for (const [name, { subject, html }] of Object.entries(templates)) {
    settings[`mailer_subjects_${name}`] = subject;
    settings[`mailer_templates_${name}_content`] = html;
  }
  await update(settings);
} else if (action === 'test' || action === 'smtp') {
  if (!key?.startsWith('re_')) throw new Error('Falta RESEND_API_KEY en .env.local.');
  if (action === 'test') {
    if (!recipient || !/^[^\s@,]+@[^\s@,]+\.[^\s@,]+$/.test(recipient)) throw new Error('Indica un destinatario de prueba.');
    const emails = ['confirmation', 'recovery', 'reauthentication'].map(name => ({
      from: `Ritmiq <${sender}>`, to: [recipient], subject: `[Prueba] ${templates[name].subject}`,
      html: preview(name), text: 'Vista previa de Ritmiq. Este mensaje no modifica tu cuenta.',
    }));
    const hash = createHash('sha256').update(JSON.stringify(emails)).digest('hex');
    const result = await request('https://api.resend.com/emails/batch', key, 'POST', emails,
      { 'Idempotency-Key': `ritmiq-preview-${hash}` });
    console.log('Pruebas aceptadas por Resend:', result.data?.map(email => email.id));
  } else {
    await update({
      smtp_admin_email: sender, smtp_sender_name: 'Ritmiq', smtp_host: 'smtp.resend.com',
      smtp_user: 'resend', smtp_pass: key, smtp_port: '465', rate_limit_email_sent: 30,
    });
  }
} else {
  throw new Error('Usa templates, test correo o smtp.');
}
