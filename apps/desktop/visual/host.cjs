// Test-only Electron main. It loads the real preload and UI but never starts
// the production main, yt-dlp, the LAN server or the user's SQLite database.
const { app, BrowserWindow, ipcMain, session } = require('electron');
const path = require('node:path');
const fs = require('node:fs');
const fixtures = require('./fixtures.cjs');

const archive = process.env.RQ_AUDIT_ASAR;
const home = process.env.RQ_AUDIT_PROFILE;
if (!archive || !home || process.env.HOME !== home) throw Error('Se requiere un perfil temporal.');
app.setPath('userData', home);
app.disableHardwareAcceleration();
app.commandLine.appendSwitch('mute-audio');
app.commandLine.appendSwitch('disable-background-networking');
app.commandLine.appendSwitch('host-resolver-rules', 'MAP * ~NOTFOUND');
app.commandLine.appendSwitch('force-device-scale-factor','1');
app.commandLine.appendSwitch('force-color-profile','srgb');
const state = { empty: false };
let win;
const preload = path.join(archive, 'preload/index.cjs');
const local = fixtures.local;
function ipc(channel) {
  switch (channel) {
    case 'app:info': return { version:'1.13.0', lanPort:3939, audioDir:'/fixture', accessToken:'fixture' };
    case 'auth:token': return 'fixture';
    case 'library:list': return state.empty ? [] : local;
    case 'library:downloadsStats': {
      const saved = state.empty ? [] : local.filter(t=>t.isDownloaded);
      return {count:saved.length, totalSize:saved.length*4194304,sizeByTrack:Object.fromEntries(saved.map(t=>[t.id,4194304]))};
    }
    case 'library:fileSize': return 4194304;
    case 'yt:search': return fixtures.videos;
    case 'devices:list': case 'devices:pending': case 'playlists:list': return [];
    case 'sharedCache:stats': return {count:16,totalSize:67108864};
    case 'ytdlp:info': return {version:'2026.12.30', path:'/fixture/bin/yt-dlp'};
    case 'tunnel:status': return {running:false, url:null};
    default: return null;
  }
}

app.whenReady().then(async () => {
  const isolated = session.fromPartition('ritmiq-audit');
  const headers = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers':'*',
    'Access-Control-Allow-Methods':'GET,POST,PATCH,PUT,DELETE,OPTIONS' };
  const respond = request => {
    const url = new URL(request.url);
    if (request.method === 'OPTIONS') return new Response(null,{status:204,headers});
    if (url.pathname.endsWith('/search-youtube') && state.holdSearch) {
      return new Promise(resolve => {
        global.audit.failSearch = () => {
          state.holdSearch = false;
          resolve(Response.json({error:'Sin conexión de prueba'},{status:400,headers}));
        };
      });
    }
    if (url.hostname === 'fixture.invalid') {
      const index = Number(url.pathname.match(/(\d+)\.svg$/)?.[1] ?? 0);
      return new Response(fixtures.artwork(index),{headers:{...headers,'Content-Type':'image/svg+xml'}});
    }
    return Response.json(fixtures.data(url.href,state),{headers});
  };
  for (const scheme of ['http','https']) isolated.protocol.handle(scheme,respond);
  isolated.webRequest.onBeforeRequest({urls:['ws://*/*','wss://*/*']}, (_, done)=>done({cancel:true}));
  isolated.setPermissionRequestHandler((_,__,reply)=>reply(false));
  isolated.setPermissionCheckHandler(()=>false);
  const channels = new Set([...fs.readFileSync(preload, 'utf8').matchAll(/ipcRenderer\.invoke\(['"]([^'"]+)/g)].map(m=>m[1]));
  for (const channel of channels) ipcMain.handle(channel, () => ipc(channel));
  global.audit = { state, channels: [...channels], version:JSON.parse(fs.readFileSync(path.join(archive,'package.json'))).version };
  win = new BrowserWindow({ show:false, frame:false, width:1280, height:800, backgroundColor:'#0a0a0c',
    webPreferences:{ session:isolated, sandbox:true, contextIsolation:true, nodeIntegration:false, preload,
      backgroundThrottling:false, offscreen:true, zoomFactor:1 } });
  win.webContents.setWindowOpenHandler(()=>({action:'deny'}));
  win.webContents.on('will-navigate', (event, url) => { if (!url.startsWith('file://')) event.preventDefault(); });
  await win.loadURL('about:blank');
}).catch(e=>{ console.error(e); app.exit(1); });
