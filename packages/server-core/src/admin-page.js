/**
 * Panel web /admin (owner-only, access-token del dueño). Autocontenido.
 *
 * Una persona = una cuenta con sus dispositivos dentro. Secciones:
 *   1. Quieren entrar  → Aprobar / Rechazar / Aprobar todas
 *   2. Personas con acceso → dispositivos, última vez, Desconectar, Quitar acceso
 *   3. Invitar por correo
 *   4. Dispositivos sin cuenta (PIN), solo si hay
 * Datos: GET /admin/api/overview. Ver admin.js.
 *
 * @module @ritmiq/server-core/admin-page
 */
export const ADMIN_PAGE_HTML = String.raw`<!DOCTYPE html>
<html lang="es">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>Ritmiq · Acceso</title>
<style>
  :root { color-scheme: dark; --bg:#0b0b0f; --card:#15151b; --line:#24242c; --text:#ececf1; --muted:#9a9aa6; --dim:#6b6b76;
          --accent:#8b5cf6; --ok:#34d399; --okt:#052e1f; --danger:#f87171; --dangert:#2b0b0b; }
  * { box-sizing:border-box; }
  body { margin:0; background:var(--bg); color:var(--text); font:15px/1.45 system-ui,-apple-system,"Segoe UI",sans-serif; }
  .wrap { max-width:960px; margin:0 auto; padding:24px 16px 80px; }
  .monitor { border-top:2px solid #8b70f8; padding:20px; font-variant-numeric:tabular-nums; }
  .monitor h2 { font-size:19px; }
  .monitor strong,.monitor td,.monitor output {font-family:"JetBrains Mono",ui-monospace,monospace;}
  .monitor h2:before { content:"";width:9px;height:9px;background:var(--ok);border-radius:50%;box-shadow:0 0 11px #34d39980; }
  .monitor[data-stale] h2:before {background:#fbbf24;box-shadow:none}
  .meters {display:grid;grid-template-columns:repeat(4,1fr);margin:18px 0 12px;gap:14px;}
  .meter {display:grid;gap:4px;padding-left:12px;border-left:2px solid #423460;color:var(--muted);font-size:12px;}
  .meter strong {font-size:clamp(17px,2.4vw,25px);letter-spacing:-.045em;color:var(--text)}
  .meter:first-child strong {color:#64e3bb}
  .monitor table {width:100%;border-collapse:collapse;font-size:13px;margin:12px 0;}
  .monitor th,.monitor td {padding:8px 3px;text-align:right;border-bottom:1px solid var(--line);}
  .monitor th {font-size:12px;color:var(--muted);font-weight:500;}
  .monitor th:first-child {text-align:left;}
  .monitor td {font-size:12px;}
  .monitor summary {color:#c4b5fd;font-size:14px;font-weight:600;}
  .monitor .hint {margin:8px 0;}
  .monitor meter {width:100%;height:10px;}
  #allowance {color:#fbbf24}
  @media(max-width:620px){
    .meters{grid-template-columns:repeat(2,1fr)}
    .monitor{padding:14px;}
    .monitor td,.monitor th{font-size:11px;}
    .monitor .sec-head{flex-wrap:wrap}
  }
  header { display:flex; align-items:center; justify-content:space-between; gap:12px; margin-bottom:20px; }
  h1 { font-size:22px; margin:0; display:flex; align-items:center; gap:10px; }
  h1 .logo { width:34px; height:34px; border-radius:10px; background:linear-gradient(135deg,#8b5cf6,#22d3ee); display:grid; place-items:center; font-weight:800; }
  h2 { font-size:16px; margin:0; display:flex; align-items:center; gap:8px; }
  .count { background:var(--accent); color:#fff; border-radius:999px; padding:0 9px; font-size:13px; font-weight:700; }
  .count.zero { background:var(--line); color:var(--muted); }
  section { background:var(--card); border:1px solid var(--line); border-radius:16px; padding:18px; margin-bottom:16px; }
  .sec-head { display:flex; align-items:center; justify-content:space-between; gap:10px; margin-bottom:6px; }
  .hint { color:var(--muted); font-size:13px; margin:0 0 12px; }
  .person { display:flex; align-items:center; gap:14px; padding:14px 0; border-top:1px solid var(--line); }
  .person:first-of-type { border-top:0; }
  .avatar { width:44px; height:44px; border-radius:50%; flex-shrink:0; display:grid; place-items:center; font-weight:700; font-size:17px; color:#fff; }
  .info { flex:1; min-width:0; }
  .title { font-weight:600; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
  .meta { color:var(--muted); font-size:13px; }
  .tag { display:inline-block; font-size:11px; font-weight:700; padding:1px 8px; border-radius:999px; background:#2e2152; color:#c4b5fd; margin-left:6px; vertical-align:2px; }
  .devs { margin-top:8px; display:flex; flex-wrap:wrap; gap:6px; }
  .dev { display:inline-flex; align-items:center; gap:6px; background:#1d1d25; border:1px solid var(--line); border-radius:999px; padding:3px 4px 3px 10px; font-size:13px; }
  .dev .when { color:var(--dim); }
  .dev button { background:transparent; color:var(--dim); padding:2px 7px; border-radius:999px; font-size:15px; line-height:1; }
  .dev button:hover { background:var(--dangert); color:var(--danger); }
  .actions { display:flex; gap:8px; flex-shrink:0; }
  button { font:inherit; border:0; border-radius:10px; padding:9px 16px; font-weight:600; cursor:pointer; }
  button:disabled { opacity:.5; cursor:default; }
  .ok { background:var(--ok); color:var(--okt); }
  .ghost { background:#22222b; color:var(--text); }
  .danger-ghost { background:transparent; color:var(--danger); border:1px solid #4a1d1d; }
  .link { background:none; color:var(--muted); padding:4px 0; font-weight:500; text-decoration:underline; }
  .empty { color:var(--muted); padding:8px 0; display:flex; align-items:center; gap:8px; }
  input { font:inherit; width:100%; padding:11px 13px; border-radius:10px; border:1px solid #30303a; background:#0f0f14; color:var(--text); }
  input:focus { outline:2px solid var(--accent); outline-offset:1px; }
  .row { display:flex; gap:8px; }
  .search { margin-bottom:6px; }
  .pin { font:700 22px/1 ui-monospace,monospace; letter-spacing:4px; color:#c4b5fd; }
  .login { max-width:420px; margin:12vh auto 0; }
  .toast { position:fixed; left:50%; bottom:24px; transform:translateX(-50%) translateY(20px); opacity:0; background:#23232c; border:1px solid var(--line);
           padding:11px 18px; border-radius:12px; transition:.25s; pointer-events:none; max-width:90vw; }
  .toast.show { opacity:1; transform:translateX(-50%); }
  .invites { margin-top:10px; display:flex; flex-wrap:wrap; gap:6px; }
  details summary { cursor:pointer; color:var(--muted); font-size:13px; margin-top:6px; }
  @media (max-width:600px) {
    .person { flex-wrap:wrap; }
    .actions { width:100%; }
    .actions button { flex:1; }
  }
</style>
</head>
<body>
<div class="wrap">
  <div id="login" class="login" hidden>
    <h1><span class="logo">R</span> Ritmiq · Acceso</h1>
    <p class="hint" style="margin-top:14px">Pega tu <b>clave de dueño</b> (access-token del servidor). Solo se guarda en este navegador.</p>
    <div class="row"><input id="token" type="password" placeholder="clave de dueño" autocomplete="off"><button class="ok" id="login-btn">Entrar</button></div>
    <p class="hint" style="margin-top:10px">¿No la tienes? En el servidor: <code>ritmiq-admin token</code></p>
  </div>

  <div id="app" hidden>
    <header>
      <h1><span class="logo">R</span> Acceso a Ritmiq</h1>
      <button class="link" id="logout">Salir</button>
    </header>

    <section class="monitor" id="monitor" data-stale>
      <div class="sec-head"><h2>Cortex · Rendimiento</h2><button class="ghost" id="measure">Actualizar</button></div>
      <div id="sample" class="hint" role="status">Conectando con el servidor…</div>
      <div id="meters" class="meters"></div>
      <div id="server-load" class="hint"></div>
      <table aria-label="Rendimiento por operación">
        <thead><tr><th>Operación</th><th>Mediana</th><th>P95</th><th>Fallos</th><th>Total</th></tr></thead>
        <tbody id="latency"></tbody>
      </table>
      <p class="hint">Tiempos internos en milisegundos · Últimas 256 muestras por operación. Totales desde el arranque.</p>
      <details>
        <summary>Capacidad y consumo de Supabase</summary>
        <div id="capacity"></div>
        <div id="cloud"></div>
        <p id="allowance" role="status"></p>
        <p class="hint">Estimación mensual de Cortex. Excluye llamadas directas de clientes y bytes sin tamaño declarado. Las cuotas del proyecto se verifican en Supabase.</p>
      </details>
    </section>
    <section id="sec-waiting">
      <div class="sec-head">
        <h2>Quieren entrar <span class="count" id="n-waiting">0</span></h2>
        <button class="ok" id="approve-all" hidden>Aprobar todas</button>
      </div>
      <p class="hint">Personas que iniciaron sesión en Ritmiq y piden usar tu servidor. Al aprobar, todos sus dispositivos entran solos.</p>
      <div id="waiting"></div>
    </section>

    <section>
      <div class="sec-head"><h2>Personas con acceso <span class="count zero" id="n-people">0</span></h2></div>
      <input class="search" id="search" placeholder="Buscar por nombre o correo…">
      <div id="people"></div>
    </section>

    <section>
      <div class="sec-head"><h2>Invitar a alguien</h2></div>
      <p class="hint">Escribe su correo y tendrá acceso directo la primera vez que entre, sin esperar tu aprobación.</p>
      <div class="row"><input id="invite-email" type="email" placeholder="correo@ejemplo.com"><button class="ok" id="invite-btn">Invitar</button></div>
      <div class="invites" id="invites"></div>
    </section>

    <section id="sec-pins" hidden>
      <div class="sec-head"><h2>Dispositivos sin cuenta (PIN)</h2></div>
      <p class="hint">Comprueba que el PIN coincide con el que ve la persona en su pantalla.</p>
      <div id="pins"></div>
    </section>
  </div>
</div>
<div class="toast" id="toast"></div>

<script>
  const KEY = 'ritmiq:admin:token';
  const $ = (id) => document.getElementById(id);
  let state = null;
  let busy = false;

  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;' }[c]));
  function ago(iso) {
    if (!iso) return 'nunca';
    const s = Math.max(0, (Date.now() - Date.parse(iso)) / 1000);
    if (s < 60) return 'ahora';
    if (s < 3600) return 'hace ' + Math.round(s / 60) + ' min';
    if (s < 86400) return 'hace ' + Math.round(s / 3600) + ' h';
    const d = Math.round(s / 86400);
    return d === 1 ? 'ayer' : d < 31 ? 'hace ' + d + ' días' : new Date(iso).toLocaleDateString('es');
  }
  const nameFrom = (p) => p.name && !/^(iphone|android|pwa|ritmiq)/i.test(p.name) ? p.name : (p.email ? p.email.split('@')[0] : 'Cuenta sin correo');
  function avatar(text) {
    const t = String(text || '?');
    let h = 0; for (const c of t) h = (h * 31 + c.charCodeAt(0)) >>> 0;
    return '<div class="avatar" style="background:hsl(' + (h % 360) + ' 55% 42%)">' + esc(t[0].toUpperCase()) + '</div>';
  }
  const devIcon = (n) => /tv|onn|google tv/i.test(n) ? '📺' : /iphone|android|móvil|movil/i.test(n) ? '📱' : '💻';

  function toast(msg) {
    const t = $('toast'); t.textContent = msg; t.classList.add('show');
    clearTimeout(toast._t); toast._t = setTimeout(() => t.classList.remove('show'), 2600);
  }

  async function api(path, body) {
    const r = await fetch('/admin/api/' + path, {
      method: body ? 'POST' : 'GET',
      headers: { Authorization: 'Bearer ' + (localStorage.getItem(KEY) || ''), 'Content-Type': 'application/json' },
      body: body ? JSON.stringify(body) : undefined,
    });
    if (r.status === 401) { localStorage.removeItem(KEY); show('login'); throw new Error('Clave incorrecta'); }
    if (!r.ok) throw new Error((await r.text()) || ('Error ' + r.status));
    return r.json();
  }

  async function act(fn, okMsg) {
    if (busy) return; busy = true;
    try { await fn(); if (okMsg) toast(okMsg); await load(); }
    catch (e) { toast('No se pudo: ' + e.message); }
    finally { busy = false; }
  }

  function show(which) { $('login').hidden = which !== 'login'; $('app').hidden = which !== 'app'; }

  function render() {
    const s = state;
    // Quieren entrar
    $('n-waiting').textContent = s.waiting.length;
    $('n-waiting').classList.toggle('zero', s.waiting.length === 0);
    $('approve-all').hidden = s.waiting.length < 2;
    document.title = (s.waiting.length ? '(' + s.waiting.length + ') ' : '') + 'Ritmiq · Acceso';
    $('waiting').innerHTML = s.waiting.length ? s.waiting.map((w) => {
      const n = nameFrom(w);
      return '<div class="person">' + avatar(n) +
        '<div class="info"><div class="title">' + esc(n) + '</div>' +
        '<div class="meta">' + esc(w.email || 'sin correo') + '</div>' +
        '<div class="meta">Lo pidió ' + ago(w.first_seen_at) + (w.attempts > 1 ? ' · lo intentó ' + w.attempts + ' veces' : '') +
        (w.devices.length ? ' · desde ' + esc(w.devices.join(', ')) : '') + '</div></div>' +
        '<div class="actions"><button class="ok" data-approve="' + esc(w.supabase_user_id) + '" data-email="' + esc(w.email || '') + '" data-name="' + esc(n) + '">Aprobar</button>' +
        '<button class="ghost" data-dismiss="' + esc(w.supabase_user_id) + '" data-name="' + esc(n) + '">Rechazar</button></div></div>';
    }).join('') : '<div class="empty">✓ Nadie esperando</div>';

    // Personas con acceso
    const q = $('search').value.trim().toLowerCase();
    const people = s.people.filter((p) => !q || (p.email || '').toLowerCase().includes(q) || nameFrom(p).toLowerCase().includes(q));
    $('n-people').textContent = s.people.length;
    $('people').innerHTML = people.length ? people.map((p) => {
      const n = nameFrom(p);
      const devs = p.devices.map((d) =>
        '<span class="dev">' + devIcon(d.name) + ' ' + esc(d.name) + ' <span class="when">· ' + ago(d.last_used_at) + '</span>' +
        '<button title="Desconectar este dispositivo" data-revoke-dev="' + esc(d.device_id) + '" data-name="' + esc(d.name) + '">×</button></span>').join('');
      return '<div class="person">' + avatar(n) +
        '<div class="info"><div class="title">' + esc(n) + (p.is_owner ? '<span class="tag">Tú (dueño)</span>' : '') + '</div>' +
        '<div class="meta">' + esc(p.email || '') + (p.last_used_at ? ' · usó Ritmiq ' + ago(p.last_used_at) : ' · aún no lo ha usado') + '</div>' +
        (devs ? '<div class="devs">' + devs + '</div>' : '') + '</div>' +
        (p.is_owner ? '' : '<div class="actions"><button class="danger-ghost" data-revoke="' + esc(p.supabase_user_id) + '" data-name="' + esc(n) + '">Quitar acceso</button></div>') +
        '</div>';
    }).join('') : '<div class="empty">' + (q ? 'Nadie coincide con la búsqueda.' : 'Todavía no hay nadie.') + '</div>';

    // Invitaciones
    $('invites').innerHTML = s.invites.map((i) =>
      '<span class="dev">✉️ ' + esc(i.email) + ' <span class="when">· pendiente</span>' +
      '<button title="Cancelar invitación" data-uninvite="' + esc(i.email) + '">×</button></span>').join('');

    // PIN
    $('sec-pins').hidden = s.pins.length === 0;
    $('pins').innerHTML = s.pins.map((p) =>
      '<div class="person">' + avatar(p.name) + '<div class="info"><div class="title">' + esc(p.name) + '</div>' +
      '<div class="pin">' + esc(p.pin) + '</div><div class="meta">' + ago(p.requested_at) + '</div></div>' +
      '<div class="actions"><button class="ok" data-pin-ok="' + esc(p.device_id) + '">Aprobar</button>' +
      '<button class="ghost" data-pin-no="' + esc(p.device_id) + '">Rechazar</button></div></div>').join('');
  }

  let reading=false;
  const fmt=(n,d=0)=>Number(n||0).toLocaleString('es',{maximumFractionDigits:d});
  async function measure(){
    if(reading||$('app').hidden||document.visibilityState!=='visible')return;
    reading=true;
    $('measure').disabled=true;
    try {
      const m=await api('metrics');
      if($('app').hidden)return;
      const s=m.current, c=m.cloud, pool=s.workers;
      const hits=['ram','disk','stale'].reduce((n,k)=>n+(m['metadata.'+k]?.count||0),0);
      const checks=hits+(m['metadata.miss']?.count||0);
      $('meters').innerHTML=[
        ['Salida · 10 s',fmt(s.mbps10s,3)+' Mbps'],
        ['Cuentas · 60 s',fmt(s.accounts60s)],
        ['Audio en espera',fmt(s.waiting)],
        ['Caché de metadatos',checks?fmt(100*hits/checks,1)+' %':'—'],
        ['Audio en curso',fmt(s.active.stream)],
        ['Búsquedas activas',fmt(s.active.music)],
        ['Descargas activas',fmt(s.active.download)],
        ['Consultas agrupadas',fmt(m['metadata.joined']?.count)]
      ].map(([label,val])=>'<div class="meter">'+label+'<strong>'+val+'</strong></div>').join('');
      $('server-load').textContent='Proceso Node · CPU '+fmt(s.cpu,1)+' % de un núcleo · RAM '+fmt(s.rssMiB)+' MiB · '+
        (s.traffic.limited?'Descargas remotas limitadas a '+fmt(s.traffic.backgroundMbps,2)+' Mbps':'Sin límite de fondo activo');
      $('latency').innerHTML=[['music','Búsqueda'],['music.provider','Proveedor'],['ticket','Permiso'],['tickets','Lote de permisos'],
        ['stream.firstWrite','Primer bloque'],['stream','Audio completo'],['audio.queue','Espera de audio'],['download','Descarga']]
        .map(([key,title])=>{
          const v=m[key];
          return '<tr><th scope="row">'+title+'</th>'+[v?fmt(v.p50Ms,2):'—',v?fmt(v.p95Ms,2):'—',fmt(v?.errors),fmt(v?.count)]
            .map(x=>'<td>'+x+'</td>').join('')+'</tr>';
        }).join('');
      $('capacity').innerHTML=[['search','Búsquedas'],['quick','Sugerencias'],['browse','Discografías'],['registration','Altas'],['download','Archivos nuevos']]
        .map(([key,title])=>{
          const v=pool[key];
          return '<p class="hint">'+title+' · '+fmt(v.active)+' / '+fmt(v.limit)+(v.burst?' + '+fmt(v.burst)+' de reserva':'')+' en curso · máximo '+fmt(v.peak)+' · '+fmt(v.busy)+' sin capacidad</p>';
        }).join('');
      $('cloud').innerHTML=[['Funciones',c.edge,c.edgeLimit],['Transferencia (MiB)',c.bytes/1048576,c.bytesLimit/1048576]]
        .map(([title,n,max])=>'<p class="hint">'+title+' · '+fmt(n,2)+' / '+fmt(max,2)+'</p><meter aria-label="'+title+'" low="0.5" high="0.9" optimum="0" value="'+Math.min(1,n/max)+'"></meter>').join('');
      $('allowance').textContent=c.alert?'Cortex ha alcanzado al menos el '+fmt(c.alert)+' % de una cuota configurada.':'';
      $('monitor').removeAttribute('data-stale');
      $('sample').textContent='Actualizado '+new Date().toLocaleTimeString('es')+' · '+fmt(c.requests)+' solicitudes a Supabase en '+c.month;
    }catch{
      $('monitor').setAttribute('data-stale','');
      $('sample').textContent='Sin conexión. Se conserva la última medición disponible.';
    }finally{reading=false;$('measure').disabled=false;}
  }
  $('measure').onclick=measure;
  async function load() {
    try {
      state = await api('overview');
      show('app');
      render();
      void measure();
    } catch (e) { if (localStorage.getItem(KEY)) toast(e.message); }
  }

  document.addEventListener('click', (e) => {
    const b = e.target.closest('button');
    if (!b) return;
    const d = b.dataset;
    if (d.approve) act(() => api('accounts/allow', { supabase_user_id: d.approve, email: d.email || null }), d.name + ' ya puede escuchar');
    else if (d.dismiss) act(() => api('accounts/dismiss', { supabase_user_id: d.dismiss }), 'Solicitud de ' + d.name + ' rechazada');
    else if (d.revoke) { if (confirm('¿Quitar el acceso a ' + d.name + '? Sus dispositivos dejarán de funcionar.')) act(() => api('accounts/revoke', { supabase_user_id: d.revoke }), d.name + ' ya no tiene acceso'); }
    else if (d.revokeDev) { if (confirm('¿Desconectar ' + d.name + '?')) act(() => api('revoke', { device_id: d.revokeDev }), d.name + ' desconectado'); }
    else if (d.uninvite) act(() => api('invite/remove', { email: d.uninvite }), 'Invitación cancelada');
    else if (d.pinOk) act(() => api('approve', { device_id: d.pinOk }), 'Dispositivo aprobado');
    else if (d.pinNo) act(() => api('reject', { device_id: d.pinNo }), 'Dispositivo rechazado');
  });
  $('approve-all').onclick = () => {
    if (!confirm('¿Aprobar a las ' + state.waiting.length + ' personas?')) return;
    act(async () => { for (const w of state.waiting) await api('accounts/allow', { supabase_user_id: w.supabase_user_id, email: w.email || null }); }, 'Todas aprobadas');
  };
  $('invite-btn').onclick = () => {
    const email = $('invite-email').value.trim();
    if (!email) return;
    act(async () => { const r = await api('invite', { email }); $('invite-email').value = ''; if (r.approvedNow) toast(email + ' ya había pedido acceso: aprobado'); }, email + ' invitado');
  };
  $('invite-email').onkeydown = (e) => { if (e.key === 'Enter') $('invite-btn').click(); };
  $('search').oninput = () => state && render();
  $('login-btn').onclick = () => { const t = $('token').value.trim(); if (t) { localStorage.setItem(KEY, t); load(); } };
  $('token').onkeydown = (e) => { if (e.key === 'Enter') $('login-btn').click(); };
  $('logout').onclick = () => { localStorage.removeItem(KEY); show('login'); };

  if (localStorage.getItem(KEY)) load(); else show('login');
  setInterval(() => { if (!$('app').hidden && !busy && document.visibilityState === 'visible') load(); }, 10000);
</script>
</body>
</html>`;
