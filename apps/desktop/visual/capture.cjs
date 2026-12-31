#!/usr/bin/env node
// Usage: node apps/desktop/visual/capture.cjs <empty directory> [--smoke]
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { openSession, sizes, checksum } = require('./session.cjs');
const { inventory } = require('./inventory.cjs');
const { measure, fonts } = require('./measure.cjs');
const fixtures = require('./fixtures.cjs');

async function tour(session, theme, record) {
  const { page, start, resize, errors, meta } = session;
  const main=page.locator('main[data-view]');
  const sidebar=page.locator('aside nav');
  const footer=page.locator('footer[data-tv-zone]');
  const dialog=page.locator('[role=dialog]').last();
  const focus = name => page.locator(`[aria-label="${name}"]`).first();
  const text = (element, label) => element.getByText(label,{exact:true}).first();
  const tap = async element => {
    await element.waitFor({state:'visible'});
    await element.evaluate(el=>el.click());
  };
  const view = async (label,kind) => {
    await tap(text(sidebar,label));
    await page.locator(`main[data-view="${kind}"]`).waitFor();
  };
  const closeDialog = async () => {
    await tap(dialog.locator('button[aria-label="Cerrar"]').first());
    await dialog.waitFor({state:'hidden'});
  };
  const control = label => tap(footer.locator(`button[aria-label="${label}"]`).first());
  const scene = async (id, name, category, expected, ready, options={}) => {
    if (expected !== 'auth') await page.locator(`main[data-view="${expected}"]`).waitFor();
    if (ready) await ready.waitFor({state:'visible'});
    await page.evaluate(()=>document.fonts.ready.then(()=>true));
    await record({id,name,category,expected,...options});
  };
  await resize([1680,680]);
  await start(theme,'auth');
  await scene('login','Iniciar sesión','Acceso','auth',text(page,'Bienvenido de vuelta'));
  await tap(text(page,'Entrar'));
  await scene('invalid','Validación de acceso','Acceso','auth',text(page,'Ingresa tu correo.'));
  await tap(text(page,'Crear una'));
  await scene('signup','Crear cuenta','Acceso','auth',text(page,'Crea tu cuenta'));
  await tap(text(page,'Inicia sesión'));
  await tap(text(page,'¿Olvidaste tu contraseña?'));
  await scene('forgot','Recuperar contraseña','Acceso','auth',text(page,'Recupera tu contraseña'));
  await start(theme,'onboarding');
  await scene('welcome','Primera visita','Acceso','home',focus('Saltar tutorial'));
  await page.emulateMedia({colorScheme:theme,reducedMotion:'reduce'});
  await start('auto');
  await scene('auto','Inicio · tema del sistema','Biblioteca','home',text(main,'Continúa escuchando'));
  await start(theme,'full');
  await scene('home','Inicio','Biblioteca','home',text(main,'Continúa escuchando'));
  await tap(page.locator('header[data-tv-zone] button[aria-label="Cuenta"]').first());
  await scene('account-menu','Menú de cuenta','Acceso','home',page.getByText(/Cerrar sesión/i).first());
  await tap(page.locator('header[data-tv-zone] button[aria-label="Cuenta"]').first());
  await view('Biblioteca','library');
  await scene('library','Biblioteca','Biblioteca','library',text(main,'Ruta nocturna'));
  await tap(focus('Importar de Spotify'));
  await scene('spotify','Importar de Spotify','Biblioteca','library',dialog);
  await closeDialog();
  await tap(text(main,'Artistas'));
  await scene('artists','Artistas guardados','Biblioteca','library',text(main,'Atlas Sur'));
  await tap(text(main,'Descargados'));
  await scene('saved','Filtro de descargados','Biblioteca','library',text(main,'Mapa nocturno'));
  await view('Descargas','downloads');
  await scene('downloads','Descargas','Biblioteca','downloads',text(main,'Mapa nocturno'));
  await tap(text(main,'Borrar todas las descargas'));
  await scene('clear-dialog','Confirmación de borrado','Biblioteca','downloads',dialog);
  await closeDialog();
  await view('Sin canciones','playlist');
  await scene('empty-playlist','Playlist vacía','Playlists','playlist',text(main,'Sin canciones'));
  await view('Favoritas','playlist');
  await scene('favorites','Favoritas','Playlists','playlist',text(main,'Favoritas'));
  await view('Ruta nocturna','playlist');
  await scene('playlist','Playlist','Playlists','playlist',text(main,'Ruta nocturna'));
  await scene('playlist-end','Última fila','Playlists','playlist',null,{scrollEnd:true});
  await scene('playlist-hover','Fila bajo el cursor','Playlists','playlist',null,{hover:'button[aria-label="Reproducir Mapa nocturno"]'});
  await tap(focus('Seleccionar canciones'));
  await tap(focus('Seleccionar todo'));
  await scene('selection','Selección múltiple','Playlists','playlist',focus('Reproducir selección'));
  await tap(focus('Cancelar selección'));
  await tap(focus('Reproducir Mapa nocturno'));
  await scene('playing','Reproducción activa','Reproductor','playlist',footer.locator('button[aria-label="Pausar"]').first());
  await control('Pausar');
  await scene('paused','Reproducción en pausa','Reproductor','playlist',footer.locator('button[aria-label="Reproducir"]').first());
  await tap(focus('Opciones de la canción'));
  await scene('song-menu','Menú de canción','Playlists','playlist',text(page,'Editar título, artista o portada'));
  await tap(text(page,'Editar título, artista o portada'));
  await scene('edit','Editar canción','Playlists','playlist',dialog);
  await tap(text(dialog,'Buscar portada'));
  await scene('covers','Portadas encontradas','Playlists','playlist',dialog.locator('img').nth(1));
  await closeDialog();
  await control('Guardar en biblioteca o playlist');
  await scene('save','Guardar en playlist','Reproductor','playlist',dialog);
  await closeDialog();
  await control('Compartir con un amigo');
  await scene('share','Compartir con un amigo','Amigos y Jam','playlist',dialog);
  await closeDialog();
  await control('Jam con amigos');
  await scene('jam-intro','Presentación de Jam','Amigos y Jam','playlist',text(dialog,'Saltar'));
  await tap(text(dialog,'Saltar'));
  await scene('jam','Jam · menú','Amigos y Jam','playlist',text(dialog,'Iniciar jam'));
  await tap(text(dialog,'Iniciar jam'));
  await scene('jam-mode','Jam · modos','Amigos y Jam','playlist',dialog.getByText(/Qué tipo de jam/i));
  await closeDialog();
  await control('Jam con amigos');
  await tap(text(dialog,'Unirse a una jam'));
  await scene('jam-join','Jam · unirse','Amigos y Jam','playlist',dialog.locator('input').first());
  await closeDialog();
  await control('Abrir cola');
  await scene('queue','Cola abierta','Reproductor','playlist',focus('Cerrar panel'));
  await control('Ver Mapa nocturno a pantalla completa');
  await scene('both','Cola y artista','Reproductor','playlist',page.locator('aside:not([data-tv-zone]) h2').first());
  await control('Cerrar cola');
  await scene('about-artist','Acerca del artista','Reproductor','playlist',page.locator('aside:not([data-tv-zone]) h2').first());
  await control('Mostrar letra');
  await scene('lyrics','Letra sincronizada','Reproductor','playlist',page.getByText(/Línea de prueba/).first());
  await control('Ocultar letra');
  await tap(page.locator('aside [role=dialog] button[aria-label="Cerrar"]').first());
  await page.locator('[data-nowplaying-open=false]').waitFor();
  const search = async () => {
    const box = page.locator('#ritmiq-search-input');
    await box.fill('Atlas Sur');
    const all=page.getByText(/Ver todos los resultados/).first();
    await all.waitFor();
    return all;
  };
  await view('Inicio','home');
  await page.keyboard.press('Control+k');
  assert(await page.locator('#ritmiq-search-input').evaluate(el=>el===document.activeElement));
  await scene('focus','Buscar con Ctrl+K','Descubrir','home');
  const all=await search();
  await scene('suggest','Búsqueda rápida','Descubrir','home',all);
  await session.app.evaluate(()=>{global.audit.state.holdSearch=true;});
  await tap(all);
  await page.evaluate(()=>document.activeElement.blur());
  const skeleton='[class*="_playBtnSkel_"]';
  await scene('loading','Cargando resultados','Descubrir','search',main.locator(skeleton).first(),{center:skeleton});
  await session.app.evaluate(()=>global.audit.failSearch());
  await scene('error','Error de búsqueda','Descubrir','search',text(main,'Reintentar búsqueda'));
  await tap(text(main,'Reintentar búsqueda'));
  await scene('search','Resultados de búsqueda','Descubrir','search',text(main,'Sesión 1'));
  await tap(main.getByText('Artistas',{exact:true}).first());
  await scene('search-artists','Búsqueda · artistas','Descubrir','search',text(main,'Atlas Sur'));
  await tap(text(main,'Atlas Sur'));
  await scene('artist','Perfil de artista','Descubrir','artist',focus('Abrir álbum Meridiano'));
  await tap(focus('Abrir álbum Meridiano'));
  await scene('album','Álbum','Descubrir','album',text(main,'Mapa nocturno'));
  await tap(await search());
  await page.evaluate(()=>document.activeElement.blur());
  await tap(main.getByText('Playlists',{exact:true}).first());
  await scene('search-lists','Búsqueda · playlists','Descubrir','search',text(main,'Sesión 1'));
  const n = errors.length;
  await tap(text(main,'Sesión 1'));
  // 1.13.0's SearchResults omits the goYtPlaylist prop. Record the failure
  // before exercising the real destination via the exported router store.
  await page.waitForFunction(()=>document.querySelector('main')?.dataset.view==='ytPlaylist' ||
    document.querySelector('main[data-view=search] [aria-selected=true]')?.innerText==='Playlists');
  const indirect = await page.locator('main[data-view=search]').count() > 0;
  if (indirect) {
    assert.deepEqual(errors.slice(n),['goYtPlaylist is not defined']);
    (meta.navigationIssues ??= []).push({theme,scene:'search-lists',error:errors.pop(),target:'youtube'});
    await page.evaluate(async () => {
      const modules = await import(document.querySelector('script[type=module]').src);
      const view = Object.values(modules).find(m=>typeof m?.getState==='function' && typeof m.getState()?.goYtPlaylist==='function');
      if (!view) throw Error('No se encontró el controlador de navegación de 1.13.0');
      view.getState().goYtPlaylist('PLdemo00000000000000');
    });
  }
  await scene('youtube','Playlist de YouTube','Descubrir','ytPlaylist',text(main,'Mapa nocturno'),{indirect});
  await view('Amigos','friends');
  await scene('friends','Amigos','Amigos y Jam','friends',text(main,'@luna'));
  for (const [id,label] of [['activity','Actividad'],['requests','Solicitudes'],['people','Buscar'],['inbox','Compartido']]) {
    const tab=main.getByRole('tab',{name:label}).first();
    await tap(tab);
    await scene(id,'Amigos · '+label,'Amigos y Jam','friends',tab);
  }
  await tap(main.getByRole('tab',{name:'Amigos'}).first());
  await tap(text(main,'@luna'));
  await scene('profile','Perfil de amiga','Amigos y Jam','profile',main.locator('h1').first());
  const settings = () => view('Ajustes','settings');
  await settings();
  await scene('settings','Ajustes','Ajustes','settings',focus('Editar perfil'));
  await scene('settings-end','Ajustes · conexión y versiones','Ajustes','settings',null,{scrollEnd:true});
  await tap(focus('Activar ecualizador'));
  await tap(text(main,'Rock'));
  await scene('equalizer','Ecualizador','Ajustes','settings',main.locator('input[aria-label^="Banda"]').first(),{center:'[aria-label="Preset de ecualizador"]'});
  await tap(focus('Activar ecualizador'));
  await tap(focus('Editar perfil'));
  await scene('edit-profile','Editar perfil','Ajustes','settings',dialog);
  await closeDialog();
  await tap(text(main,'Revisar'));
  await scene('review','Revisión musical','Ajustes','settings',dialog.getByText(/Seguras/));
  await closeDialog();
  const details = async (label)=>tap(text(main,label).locator('../..').locator('button').first());
  for (const [id,label,name] of [['account','Correo electronico','Cuenta'],['devices','Dispositivos pareados','Dispositivos'],
    ['remote','Acceso remoto','Acceso remoto'],['diagnostics','Diagnostico','Diagnóstico'],['about','Que es Ritmiq','Acerca de']]) {
    await settings();
    await details(label);
    await scene(id,name,'Ajustes','settings',main.locator('h1').filter({hasText:({
      account:'Cuenta',devices:'Conexion',remote:'Acceso remoto',diagnostics:'Diagnostico',about:'Acerca de',
    })[id]}).first());
  }
  await tap(text(main,'Ver'));
  await scene('stats','Estadísticas','Actividad','stats',text(main,'Ver historial completo'));
  await tap(text(main,'Ver historial completo'));
  await scene('history','Historial','Actividad','history',main.locator('input').first());
  await view('Inicio','home');
  await page.evaluate(()=>document.activeElement.blur());
  await page.keyboard.press('?');
  await scene('shortcuts','Atajos de teclado','Ajustes','home',page.getByText('Atajos de teclado',{exact:true}).first());
  await start(theme,'empty');
  await view('Descargas','downloads');
  await scene('empty-downloads','Sin descargas','Biblioteca','downloads',main.getByText(/No tienes música descargada/i));
  await control('Abrir cola');
  await scene('empty-queue','Cola vacía','Reproductor','downloads',page.getByText('La cola está vacía').first());
}

async function run() {
  if (!process.argv[2]) throw Error('Indica una carpeta de salida nueva.');
  const destination=path.resolve(process.argv[2]);
  const smoke=process.argv.includes('--smoke');
  const matrix=smoke ? [[1280,800]] : process.argv.includes('--laptop') ? [sizes[1],sizes[3]] : sizes;
  const themes = smoke ? ['dark'] : ['dark','light'];
  fs.mkdirSync(destination,{recursive:true});
  if (fs.readdirSync(destination).length) throw Error(`La carpeta ya contiene archivos: ${destination}`);
  const session=await openSession();
  const {page,meta,close,png,resize,cdp,errors}=session;
  const records = [];
  const inventoryData=inventory();
  const write=(file,data)=>fs.writeFileSync(path.join(destination,file),JSON.stringify(data,null,2));
  const unique = new Set();
  const save = async (theme,scene) => {
    const {id,expected}=scene;
    console.log(theme,id);
    await page.mouse.move(1,1);
    if (id==='lyrics') await page.waitForTimeout(600);
    for (const [width,height] of matrix) {
      await resize([width,height]);
      await page.evaluate(({scrollEnd,hover,center})=>{
        const content=document.querySelector('main');
        content?.scrollTo({top:scrollEnd ? content.scrollHeight : 0,left:0,behavior:'instant'});
        if (hover || center) content.querySelector(hover || center).scrollIntoView({block:'center',behavior:'instant'});
        content?.closest('[data-nowplaying-open=true]')?.querySelector('[class*="_lineActive_"]')?.scrollIntoView({block:'center',behavior:'instant'});
      }, scene);
      if(scene.hover) await page.locator(`main ${scene.hover}`).first().hover();
      await page.evaluate(async () => {
        for(const a of document.getAnimations()) {
          if (a.effect.getTiming().iterations === Infinity) { a.pause(); a.currentTime=0; }
          else a.finish();
        }
        await Promise.all([...document.images].filter(el=>el.getBoundingClientRect().top<innerHeight && el.getBoundingClientRect().bottom>0)
          .map(el=>el.decode().catch(()=>{})));
        await new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done())));
      });
      const m = await page.evaluate(measure);
      assert.deepEqual(m.size,[width,height]);
      assert.equal(m.view,expected);
      assert.equal(m.dpr,1);
      assert.equal(m.mode,id==='auto'?'auto':theme);
      if (id==='auto' || id==='home') {
        assert.equal(m.boxes.main.background,theme==='dark'?'rgb(10, 10, 12)':'rgb(247, 247, 248)');
        assert(m.boxes.streak || height<=720);
      }
      if (id==='home' && theme==='dark' && !meta.fonts) meta.fonts=await fonts(cdp);
      const buffer=await png();
      assert.equal(buffer.readUInt32BE(16),width);
      assert.equal(buffer.readUInt32BE(20),height);
      const filename = `${theme}/${width}x${height}/${id}.png`;
      assert(!unique.has(filename));unique.add(filename);
      const target = path.join(destination,filename);
      fs.mkdirSync(path.dirname(target),{recursive:true});
      fs.writeFileSync(target,buffer);
      records.push({...scene,theme,...m,filename,sha256:checksum(target)});
    }
    if (scene.hover) await page.mouse.move(1,1);
    if (scene.scrollEnd || scene.hover || scene.center) await page.evaluate(()=>document.querySelector('main')?.scrollTo({top:0,behavior:'instant'}));
    if (!smoke) await resize([1680,680]);
  };
  try {
    for (const theme of themes) await tour(session,theme,scene=>save(theme,scene));
    assert.deepEqual([...new Set(records.map(r=>r.view).filter(v=>v!=='auth'))].sort(),Object.keys(inventoryData.routes).sort());
    assert.deepEqual(errors,[]);
    write('inventory.json',inventoryData);
    write('fixture.json',{ user:fixtures.user, clock:fixtures.clock, tracks:fixtures.tracks, lists:fixtures.lists,
      local:fixtures.local, people:fixtures.people, videos:fixtures.videos,
      membership:fixtures.membership, history:fixtures.history });
    write('manifest.json',{ meta,matrix,themes,records });
    console.log(`Verificadas ${records.length} capturas`);
  } catch(e) {
    const context=await page.evaluate(()=>({view:document.querySelector('main')?.dataset.view,
      title:document.querySelector('h1')?.innerText,dialog:document.querySelector('[role=dialog]')?.getAttribute('aria-label'),
      head:document.body.innerText.slice(0,440),tail:document.body.innerText.slice(-280)}));
    console.error('Estado de prueba:',context);
    throw e;
  } finally { await close(); }
}
if(require.main===module)run().catch(e=>{console.error(e.stack.slice(0,1300));process.exitCode=1;});
module.exports={tour};
