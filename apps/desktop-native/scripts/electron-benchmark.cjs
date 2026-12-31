// Test main for the signed-off 1.13.0 renderer. No production services or DB.
const { app, BrowserWindow, ipcMain, session } = require('electron');
const fs = require('node:fs');
const path = require('node:path');
const readline = require('node:readline');
const fixture = require('../../desktop/visual/fixtures.cjs');
const { HOME: home, RQ_ASAR: archive, RQ_TONE: tone } = process.env;
if (process.env.WLR_BACKENDS !== 'headless' || !fs.existsSync(path.join(home,'.ritmiq-benchmark')) ||
    process.versions.electron !== '33.4.11' || JSON.parse(fs.readFileSync(path.join(archive,'package.json'))).version !== '1.13.0') {
  throw Error('Se requiere el entorno de prueba y la versión de referencia.');
}
app.setPath('userData', home);
app.disableHardwareAcceleration();
app.commandLine.appendSwitch('disable-background-networking');
app.commandLine.appendSwitch('host-resolver-rules','MAP * ~NOTFOUND');
app.commandLine.appendSwitch('force-device-scale-factor','1');
app.commandLine.appendSwitch('autoplay-policy','no-user-gesture-required');
const preload = path.join(archive,'preload/index.cjs');
const renderer = path.join(archive,'renderer/dist/index.html');
const state = { empty: false };
const ipc = {
  'app:info': {version:'1.13.0',lanPort:3939,audioDir:'/fixture',accessToken:'fixture'},
  'auth:token': 'fixture', 'library:list':fixture.local, 'playlists:list':[],
  'devices:list':[], 'devices:pending':[], 'tunnel:status':{running:false,url:null},
  'library:downloadsStats':{count:16,totalSize:67108864,sizeByTrack:{}},
  'sharedCache:stats':{count:16,totalSize:67108864},
};
const channels = new Set([...fs.readFileSync(preload,'utf8').matchAll(/ipcRenderer\.invoke\(['"]([^'"]+)/g)].map(m=>m[1]));
for (const name of channels) ipcMain.handle(name,()=>ipc[name]??null);

function intercept(request) {
  const u = new URL(request.url);
  const headers = {'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'*',
    'Access-Control-Allow-Methods':'GET,POST,PATCH,PUT,DELETE,OPTIONS'};
  if (request.method==='OPTIONS') return new Response(null,{status:204,headers});
  if (u.pathname.startsWith('/stream/')) {
    const data=fs.readFileSync(tone);
    const range=request.headers.get('range')?.match(/^bytes=(\d+)-(\d*)$/);
    const first=range?Number(range[1]):0, last=range?.[2]?Math.min(+range[2],data.length-1):data.length-1;
    if (first>last) return new Response(null,{status:416,headers});
    if (range) headers['Content-Range']=`bytes ${first}-${last}/${data.length}`;
    return new Response(data.subarray(first,last+1),{status:range?206:200,
      headers:{...headers,'Content-Type':'audio/flac','Accept-Ranges':'bytes','Content-Length':String(last-first+1)}});
  }
  if (u.hostname==='fixture.invalid') {
    const index=Number(u.pathname.match(/(\d+)\.svg$/)?.[1]??0);
    return new Response(fixture.artwork(index),{headers:{...headers,'Content-Type':'image/svg+xml'}});
  }
  return Response.json(fixture.data(request.url,state),{headers});
}

let win;
async function main(){
  const isolated=session.fromPartition('ritmiq-perf');
  for (const scheme of ['http','https']) isolated.protocol.handle(scheme,intercept);
  isolated.webRequest.onBeforeRequest({urls:['ws://*/*','wss://*/*']},(_,done)=>done({cancel:true}));
  isolated.setPermissionRequestHandler((_,__,reply)=>reply(false));
  isolated.setPermissionCheckHandler(()=>false);
  win=new BrowserWindow({width:1280,height:720,show:true,frame:false,webPreferences:{
    session:isolated,preload,sandbox:true,contextIsolation:true,nodeIntegration:false,
  }});
  const wc=win.webContents;
  const run=code=>wc.executeJavaScript(code,true);
  const wait=selector=>run(`new Promise(resolve=>{
    const check=()=>document.querySelector(${JSON.stringify(selector)})?resolve(true):requestAnimationFrame(check);
    check();
  })`);
  wc.setWindowOpenHandler(()=>({action:'deny'}));
  wc.on('will-navigate',e=>e.preventDefault());
  await win.loadFile(renderer);
  if (process.env.RQ_COUNT==='0'){
    await wait('input[type=password]');
  } else {
    const auth={user:fixture.user,access_token:'fixture',refresh_token:'fixture',
      expires_at:Math.floor(Date.now()/1000)+86400,token_type:'bearer'};
    await run(`localStorage.setItem('sb-gukzacuwcaqgkzchghcg-auth-token',JSON.stringify(${JSON.stringify(auth)}));
      localStorage.setItem('ritmiq.theme','dark');
      localStorage.setItem('ritmiq.onboarding-completed.v2','1');
      localStorage.setItem('ritmiq.shortcuts-seen','1');
      localStorage.setItem('ritmiq.welcome-milestone-last-shown',String(Date.now()));
      localStorage.setItem('ritmiq.wrapped-seen-2026-11','1');`);
    const loaded=new Promise(resolve=>wc.once('did-finish-load',resolve));
    wc.reload();
    await loaded;
    await run(`new Promise(resolve=>{
      const check=()=>{
        const row=[...document.querySelectorAll('aside nav button')].find(b=>b.textContent.includes('Ruta nocturna'));
        if(!row)return requestAnimationFrame(check);
        row.click();resolve(true);
      };check();
    })`);
    await wait('button[aria-label="Reproducir Mapa nocturno"]');
  }
  async function ready(){
    const output=await run(`new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>{
      const audio=[...document.querySelectorAll('audio')].find(el=>!el.paused);
      resolve([innerWidth,innerHeight,audio?.currentTime??0,!!audio]);
    })))`);
    console.log('READY',...output);
  }
  await ready();
  for await (const cmd of readline.createInterface({input:process.stdin})){
    if(cmd==='quit')break;
    if(cmd==='play'){
      await run(`document.querySelector('button[aria-label="Reproducir Mapa nocturno"]').click()`);
      await wait('footer button[aria-label="Pausar"]');
    }
    await ready();
  }
  app.quit();
}
app.whenReady().then(main).catch(err=>{console.error(err.message);app.exit(1);});
