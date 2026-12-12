// Plantillas de Supabase Auth: HTML de correo, sin JS, fuentes externas ni CSS de la PWA.
export const site = 'https://ritmiq.app';
const link = '{{ .ConfirmationURL }}';
const token = '{{ .Token }}';
const security = 'Si no reconoces este cambio, abre Ritmiq y solicita el restablecimiento de tu contraseña.';

const messages = {
  confirmation: {
    subject: 'Confirma tu correo para empezar en Ritmiq',
    label: 'Bienvenida',
    title: 'Tu música empieza aquí.',
    body: 'Confirma tu correo para guardar tus canciones favoritas, crear playlists y escuchar música con tus amigos en una Jam.',
    button: 'Confirmar mi correo',
    note: 'Si no creaste una cuenta en Ritmiq, puedes ignorar este correo.',
  },
  recovery: {
    subject: 'Restablece tu contraseña de Ritmiq',
    label: 'Recuperación',
    title: 'Vuelve a tu música.',
    body: 'Recibimos una solicitud para restablecer tu contraseña. Elige una nueva para volver a entrar. Tus playlists y tus favoritas seguirán en su sitio.',
    button: 'Crear nueva contraseña',
    note: '¿No lo solicitaste? Ignora este correo. Tu contraseña seguirá siendo la misma.',
  },
  invite: {
    subject: 'Tienes una invitación a Ritmiq',
    label: 'Invitación',
    title: 'Hay sitio para ti en la Jam.',
    body: 'Te invitaron a Ritmiq. Acepta la invitación para crear tu cuenta y compartir tus descubrimientos con amigos.',
    button: 'Aceptar invitación',
    note: 'Si no esperabas esta invitación, puedes ignorarla.',
  },
  magic_link: {
    subject: 'Tu enlace de acceso a Ritmiq',
    label: 'Inicio de sesión',
    title: 'Dale al play.',
    body: 'Usa este enlace para entrar en tu cuenta sin escribir la contraseña. Ábrelo en el dispositivo donde quieras escuchar música.',
    button: 'Entrar en Ritmiq',
    note: 'No reenvíes este correo. Si no solicitaste el enlace, ignóralo.',
  },
  email_change: {
    subject: 'Confirma el cambio de correo en Ritmiq',
    label: 'Cambio de correo',
    title: 'Nuevo correo, misma música.',
    body: 'Solicitaste cambiar el correo de tu cuenta de <strong>{{ .Email }}</strong> a <strong>{{ .NewEmail }}</strong>. Confirma el cambio en las dos direcciones para completarlo.',
    button: 'Confirmar cambio',
    note: 'Si no pediste este cambio, no lo confirmes y revisa la seguridad de tu cuenta.',
  },
  reauthentication: {
    subject: 'Tu código de verificación de Ritmiq',
    label: 'Verificación',
    title: 'Confirma que eres tú.',
    body: 'Introduce este código en Ritmiq para continuar con la acción que acabas de solicitar.',
    code: true,
    note: 'No compartas este código con nadie. Si no lo solicitaste, ignora este mensaje.',
  },
  password_changed_notification: ['Se cambió tu contraseña', 'La contraseña de tu cuenta de Ritmiq se actualizó.'],
  email_changed_notification: ['Se cambió tu correo', 'Tu cuenta de Ritmiq pasó de {{ .OldEmail }} a {{ .Email }}.'],
  phone_changed_notification: ['Se cambió tu teléfono', 'El número asociado a tu cuenta pasó de {{ .OldPhone }} a {{ .Phone }}.'],
  mfa_factor_enrolled_notification: ['Nuevo método de verificación', 'Se añadió un método de verificación adicional ({{ .FactorType }}) a tu cuenta.'],
  mfa_factor_unenrolled_notification: ['Se eliminó un método de verificación', 'Se quitó un método de verificación ({{ .FactorType }}) de tu cuenta.'],
  identity_linked_notification: ['Nuevo acceso vinculado', 'Ahora puedes iniciar sesión en Ritmiq con {{ .Provider }}.'],
  identity_unlinked_notification: ['Acceso desvinculado', 'Se desvinculó {{ .Provider }} de tu cuenta de Ritmiq.'],
};

// Una onda de audio que también se ve cuando el cliente bloquea imágenes.
function waveform() {
  const bars = [4,8,15,8,5,12,24,36,20,9,5,14,29,19,10,5,11,18,12,8,17,33,45,28,15,7,4,10,23,12,6,9,18,30,21,10,6,12,19,9,5,8,4];
  const colors = ['#6246bc','#8265ff','#9b83ff','#8193ff','#67b6ff','#64ceff'];
  return `<table role="presentation" width="100%" cellspacing="0" cellpadding="0"><tr>${bars.map((height,i) =>
    `<td align="center" valign="middle"><div style="width:4px;height:${height}px;line-height:${height}px;font-size:1px;background:${colors[Math.floor(i*colors.length/bars.length)]};border-radius:4px">&nbsp;</div></td>`
  ).join('')}</tr></table>`;
}

function render({ label, title, body, button, code, note }) {
  const action = button ? `<table role="presentation" cellpadding="0" cellspacing="0" width="100%"><tr>
    <td align="center" bgcolor="#6846e8" style="border-radius:14px;mso-padding-alt:17px 12px">
    <a href="${link}" style="display:block;padding:17px 12px;color:#ffffff;font-weight:700;text-decoration:none;font-size:17px;line-height:22px">${button} &nbsp;→</a>
    </td></tr></table>` : code ? `<div style="padding:18px 0;text-align:center;font:700 26px/34px monospace;letter-spacing:3px;color:#d3c9ff;background:#26223a;border-radius:14px">${token}</div>` : '';
  return `<!doctype html>
<html lang="es"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="color-scheme" content="dark"><title>${title}</title>
<style>@media only screen and (max-width:480px){.pad{padding:26px 20px!important}.headline{font-size:30px!important;line-height:35px!important}.outer{padding:18px 10px!important}}</style></head>
<body style="margin:0;padding:0;background:#0a0a0c;color:#f6f5fc;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Helvetica,Arial,sans-serif">
<div style="display:none;max-height:0;overflow:hidden;mso-hide:all">${title} ${button || label} · Ritmiq</div>
<table role="presentation" width="100%" cellspacing="0" cellpadding="0" bgcolor="#0a0a0c"><tr><td align="center" class="outer" style="padding:36px 16px">
<!--[if mso]><table role="presentation" width="536"><tr><td><![endif]-->
<table role="presentation" width="100%" cellspacing="0" cellpadding="0" style="max-width:536px">
<tr><td style="padding:0 0 23px" align="center"><img src="${site}/logotipo.png" width="126" height="47" alt="Ritmiq" style="display:block;color:#9281ff;font-size:25px;font-weight:bold"></td></tr>
<tr><td bgcolor="#17171f" class="pad" style="border:1px solid #30303e;border-radius:26px;padding:36px 40px;overflow-wrap:anywhere;word-break:break-word">
${waveform()}
<p style="margin:30px 0 10px;color:#b7a7ff;font-weight:700;font-size:12px;line-height:18px;letter-spacing:1.8px;text-transform:uppercase">${label}</p>
<h1 class="headline" style="margin:0;color:#faf9ff;letter-spacing:-1.1px;font-size:36px;line-height:41px;font-weight:750">${title}</h1>
<p style="margin:16px 0 26px;font-size:17px;line-height:26px;color:#d1cfdf">${body}</p>
${action}
<p style="margin:24px 0 0;padding-top:20px;border-top:1px solid #333140;font-size:14px;line-height:21px;color:#b3b0c5">${note}</p>
${button ? `<p style="margin:12px 0 0;color:#b3b0c5;font-size:13px;line-height:20px">Si el botón no funciona, copia este <a href="${link}" style="color:#bcaeff;text-decoration:underline">enlace de un solo uso</a> y pégalo en tu navegador.</p>` : ''}
</td></tr>
<tr><td align="center" style="padding:24px 8px 0;font-size:13px;line-height:21px;color:#a6a4b8">Ritmiq &nbsp;·&nbsp; <a href="${site}/" style="color:#99baff;text-decoration:none">ritmiq.app</a></td></tr>
</table><!--[if mso]></td></tr></table><![endif]-->
</td></tr></table></body></html>`;
}

export const templates = Object.fromEntries(Object.entries(messages).map(([key, value]) => {
  const message = Array.isArray(value)
    ? { label: 'Seguridad', subject: `${value[0]} · Ritmiq`, title: value[0], body: value[1], note: security }
    : value;
  return [key, { subject: message.subject, html: render(message) }];
}));

export function preview(key) {
  return templates[key].html.replaceAll(link, `${site}/`).replaceAll(token, '48291603')
    .replaceAll('{{ .Email }}', 'cuenta@example.com').replaceAll('{{ .NewEmail }}', 'nueva@example.com')
    .replaceAll('{{ .OldEmail }}', 'anterior@example.com').replaceAll('{{ .Provider }}', 'Apple')
    .replaceAll('{{ .FactorType }}', 'TOTP').replaceAll('{{ .OldPhone }}', '••• 001').replaceAll('{{ .Phone }}', '••• 002')
    .replace('Ritmiq &nbsp;·&nbsp;', 'Vista previa · Sin acciones reales<br>Ritmiq &nbsp;·&nbsp;');
}
