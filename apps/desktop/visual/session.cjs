const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');
const { pathToFileURL } = require('node:url');
const { createRequire } = require('node:module');
const fixtures = require('./fixtures.cjs');
const desktop = path.resolve(__dirname,'..');
const _electron = (process.env.RQ_AUDIT_PLAYWRIGHT ? require(process.env.RQ_AUDIT_PLAYWRIGHT)
  : createRequire(path.join(desktop,'../pwa/package.json'))('@playwright/test'))._electron;
const asar = path.resolve(process.env.RQ_AUDIT_ASAR || path.join(desktop, 'release/linux-unpacked/resources/app.asar'));
const checksum = file => crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const sizes = [[2560,1440],[1920,1080],[1680,680],[934,1000],[940,560]];

async function openSession() {
  const profile = fs.mkdtempSync(path.join(os.tmpdir(),'ritmiq-visual-'));
  // Keep the host's available fonts without exposing its Electron profile.
  const fonts = path.join(os.homedir(),'.local/share/fonts');
  if (fs.existsSync(fonts)) fs.symlinkSync(fonts, path.join(profile,'fonts'),'dir');
  const env = {
    ...Object.fromEntries(['PATH','DISPLAY','WAYLAND_DISPLAY','XDG_RUNTIME_DIR','XAUTHORITY','LANG','LD_LIBRARY_PATH','FONTCONFIG_FILE']
      .filter(k=>process.env[k]).map(k=>[k,process.env[k]])),
    HOME:profile, RQ_AUDIT_PROFILE:profile, RQ_AUDIT_ASAR:asar,
    XDG_CONFIG_HOME:profile, XDG_CACHE_HOME:profile, XDG_DATA_HOME:profile, TZ:'America/Caracas',
  };
  let app;
  async function close() {
    try { if (app) await app.close(); } finally { fs.rmSync(profile,{recursive:true,force:true}); }
  }
  try {
    const hash = checksum(asar);
    if (hash !== '4967f0a69f28e5b38b2868c9bf87385571d92fca85d26a68ef662539f8b84c86') {
      throw Error('Se necesita el ASAR de la distribución original 1.13.0. No se cargó el archivo.');
    }
    app = await _electron.launch({ executablePath:process.env.RQ_AUDIT_ELECTRON || require('electron'),
      args:[path.join(__dirname,'host.cjs'),'--lang=es-419','--disable-gpu'],env,timeout:18000 });
    const page = await app.firstWindow({timeout:15000});
    page.setDefaultTimeout(4500);
    const errors = [];
    page.on('pageerror', e => { errors.push(e.message.slice(0,200)); });
    const meta = await app.evaluate(()=>({...global.audit, electron: process.versions.electron, chrome:process.versions.chrome}));
    if (meta.version !== '1.13.0' || meta.electron !== '33.4.11') throw Error('Versión de referencia inesperada');
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setTimezoneOverride',{timezoneId:'America/Caracas'});
    await cdp.send('Emulation.setLocaleOverride',{locale:'es-VE'});
    await page.emulateMedia({reducedMotion:'reduce'});
    await page.clock.setFixedTime(new Date(fixtures.clock));
    const renderer = pathToFileURL(path.join(asar,'renderer/dist/index.html')).href;
    const auth = {user:fixtures.user,access_token:'fixture',refresh_token:'fixture',
      expires_at:Math.floor(fixtures.clock/1000)+86400,token_type:'bearer'};
    const key = 'sb-gukzacuwcaqgkzchghcg-auth-token';
    await page.addInitScript(() => {
      // Silence the test player at a stable position. Do not fetch a stream.
      const media = HTMLMediaElement.prototype;
      const values = new WeakMap();
      const value = el => {
        if (!values.has(el)) values.set(el,{paused:true,time:0});
        return values.get(el);
      };
      Object.defineProperty(media,'duration',{get(){return this.src ? 225 : NaN;}});
      for (const [k,v] of Object.entries({readyState:4,networkState:1,ended:false})) {
        Object.defineProperty(media,k,{get:()=>v});
      }
      Object.defineProperty(media,'paused',{get(){return value(this).paused;}});
      Object.defineProperty(media,'currentTime',{get(){return value(this).time;},set(t){value(this).time=t;}});
      Object.defineProperty(media,'src',{get(){return value(this).src ?? '';},set(url){value(this).src=url;}});
      media.load=function(){queueMicrotask(()=>{for(const name of ['loadedmetadata','durationchange','canplay']) this.dispatchEvent(new Event(name));});};
      media.play=async function(){value(this).paused=false;value(this).time=74;for(const name of ['play','playing','timeupdate'])this.dispatchEvent(new Event(name));};
      media.pause=function(){if(!this.paused){value(this).paused=true;this.dispatchEvent(new Event('pause'));}};
    });
    async function resize([width,height]) {
      await cdp.send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
      await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
    }
    async function start(theme, mode = 'full') {
      await app.evaluate((_, empty)=>{global.audit.state.empty=empty;},mode==='empty');
      if (page.url() !== renderer) await page.goto(renderer);
      await page.evaluate(({auth,key,theme,mode})=>{
        localStorage.clear(); sessionStorage.clear();
        if (mode!=='auth') localStorage.setItem(key,JSON.stringify(auth));
        localStorage.setItem('ritmiq.theme',theme);
        localStorage.setItem('ritmiq.shortcuts-seen','1');
        localStorage.setItem('ritmiq.welcome-milestone-last-shown',String(Date.now()));
        localStorage.setItem('ritmiq.wrapped-seen-2026-11','1');
        if (mode!=='onboarding') localStorage.setItem('ritmiq.onboarding-completed.v2','1');
      },{auth,key,theme,mode});
      await page.reload();
      // As in Playwright's screenshot defaults, omit only the blinking caret.
      await page.addStyleTag({content:'input, textarea { caret-color: transparent !important; }'});
      await page.locator(mode==='auth'?'input[type="password"]':'main[data-view=home]').first().waitFor({state:'attached'});
      if (mode==='full') await page.locator('aside nav').getByText('Ruta nocturna',{exact:true}).first().waitFor({state:'attached'});
    }
    async function png() {
      const {data} = await cdp.send('Page.captureScreenshot',{format:'png',captureBeyondViewport:false,fromSurface:true});
      return Buffer.from(data,'base64');
    }
    return {page,app,meta:{...meta,asar:hash},start,resize,png,cdp,errors,close};
  } catch(e) { await close(); throw e; }
}
module.exports = { openSession, sizes, checksum };
