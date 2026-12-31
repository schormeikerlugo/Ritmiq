import { app, BrowserWindow, shell } from 'electron';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { loadEnv } from './env.js';
// Cargar .env.production / .env.development ANTES que cualquier otro módulo
// que dependa de process.env (supabase-server, etc.).
loadEnv();
import { safeStorage } from 'electron';
import {
  setHost, startLanServer, initDb, getOrCreateAccessToken,
} from '@ritmiq/server-core';
import { registerIpc, updateYtDlpBinary } from './ipc.js';
import { cloudflared, getStoredToken } from './cloudflared.js';

const __dirname = dirname(fileURLToPath(import.meta.url));
const isDev = !app.isPackaged;

/** @type {BrowserWindow|null} */
let mainWindow = null;

async function createWindow() {
  // Icono de ventana — en Linux y Windows aplica al titlebar/taskbar;
  // en macOS lo define el .icns generado por electron-builder.
  const iconPath = isDev
    ? join(__dirname, '../build-resources/icon.png')
    : join(process.resourcesPath, 'build-resources/icon.png');

  mainWindow = new BrowserWindow({
    width: 1280,
    height: 800,
    minWidth: 940,
    minHeight: 560,
    backgroundColor: '#0a0a0c',
    titleBarStyle: 'hiddenInset',
    icon: iconPath,
    webPreferences: {
      preload: join(__dirname, '../preload/index.cjs'),
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      zoomFactor: 1,
      // CRITICO: deshabilitar el background throttling de Electron.
      //
      // Sin esto, cuando el usuario minimiza la ventana o cambia a
      // otra app, Chromium aplica throttling agresivo:
      //   - AudioContext pasa a 'suspended' \u2014 silencia el graph
      //     WebAudio (source\u2192masterGain\u2192analyser\u2192destination).
      //   - Timers (setTimeout, setInterval, requestAnimationFrame)
      //     se ejecutan a 1Hz max o se pausan.
      //   - Bug reportado: al cambiar de track con la app minimizada,
      //     el siguiente suena EN SILENCIO. Al traer la ventana a
      //     foreground, vuelve el audio.
      //
      // backgroundThrottling: false permite que:
      //   - El <audio> y su graph WebAudio sigan funcionando normal.
      //   - El pre-end swap (timeupdate handler que cambia src antes
      //     del 'ended') siga disparando puntual.
      //   - Los timers de prewarm/precache no se aletarguen.
      //
      // Trade-off: ligero aumento de CPU/RAM en background, pero
      // es un reproductor de musica \u2014 ese ES su trabajo en background.
      backgroundThrottling: false,
    },
  });

  // Keep the preload bridge confined to the app. Biography/source links
  // should only open in the system browser, without privileged IPC.
  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    if (url.startsWith('https://')) void shell.openExternal(url);
    return { action: 'deny' };
  });
  mainWindow.webContents.on('will-navigate', (event, url) => {
    if (url.split('#')[0] !== mainWindow.webContents.getURL().split('#')[0]) {
      event.preventDefault();
      if (url.startsWith('https://')) void shell.openExternal(url);
    }
  });

  // Bloquear zoom en desktop (atajos teclado y rueda Ctrl).
  mainWindow.webContents.setVisualZoomLevelLimits(1, 1);
  mainWindow.webContents.on('before-input-event', (event, input) => {
    if (input.type !== 'keyDown') return;
    if ((input.control || input.meta) && ['=', '-', '+', '0'].includes(input.key)) {
      event.preventDefault();
    }
  });
  mainWindow.webContents.on('zoom-changed', () => {
    mainWindow.webContents.setZoomFactor(1);
  });

  if (isDev) {
    await mainWindow.loadURL('http://localhost:5174');
    mainWindow.webContents.openDevTools({ mode: 'detach' });
  } else {
    await mainWindow.loadFile(join(__dirname, '../renderer/dist/index.html'));
  }
}

app.whenReady().then(async () => {
  // Configura el host de @ritmiq/server-core con las rutas y el cifrado
  // propios de Electron (userData + safeStorage del keyring del OS). Debe
  // ir ANTES de initDb()/startLanServer().
  setHost({
    dataDir: app.getPath('userData'),
    safeStorage,
    resourcesBinDir: app.isPackaged ? join(process.resourcesPath, 'bin') : null,
    devBinDir: join(__dirname, '..', 'bin'),
  });

  const db = initDb();

  // Token de acceso (Bearer) para que clientes externos (PWA via tunnel)
  // se autentiquen contra el LAN server. Se genera al primer arranque.
  const accessToken = getOrCreateAccessToken();

  // El LAN server NO debe ser bloqueante. Si falla, seguimos cargando la app.
  let lan = { port: null, stop: () => {} };
  try {
    lan = await startLanServer({ port: 3939, db, accessToken });
  } catch (err) {
    console.error('[main] LAN server no arrancó:', err.message);
  }

  registerIpc({ db, lan, accessToken });

  // No autoarrancamos el tunnel sin elección explícita del usuario.
  // Si hay token guardado, asumimos que el user quiere modo Named.
  if (getStoredToken()) {
    cloudflared.start({ mode: 'named' }).catch((err) => {
      console.error('[main] tunnel start falló:', err.message);
    });
  }

  await createWindow();

  // Auto-actualizar yt-dlp al arranque (best-effort, no bloqueante). YouTube
  // rompe la extracción cada pocas semanas; sin esto la DESCARGA de canciones
  // falla con 403/PO-token aunque la reproducción (servidor 24/7) funcione.
  // Guarda en userData/bin/yt-dlp (prioritario sobre el binario empaquetado).
  updateYtDlpBinary()
    .then((r) => console.log('[main] yt-dlp actualizado:', r?.version ?? '?'))
    .catch((e) => console.warn('[main] auto-update yt-dlp falló (no fatal):', e?.message ?? e));

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) createWindow();
  });
});

app.on('before-quit', async () => {
  try { await cloudflared.stop(); } catch {}
});

// Capturar excepciones no manejadas para evitar el diálogo brutal de Electron.
process.on('uncaughtException', (err) => {
  console.error('[main] uncaughtException:', err);
});
process.on('unhandledRejection', (reason) => {
  console.error('[main] unhandledRejection:', reason);
});

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') app.quit();
});
