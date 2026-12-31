// Executed inside the production renderer. Only read geometry, text labels
// and computed styles — no input values, URLs, network responses or storage.
function measure() {
  const round = n => Math.round(n*100)/100;
  const rect = el => {
    const {x,y,width,height} = el.getBoundingClientRect();
    return [x,y,width,height].map(round);
  };
  const shown = el => {
    const r=el.getBoundingClientRect(), css=getComputedStyle(el);
    return r.width>0 && r.height>0 && r.bottom>0 && r.top<innerHeight && r.left<innerWidth && r.right>0 &&
      css.visibility!=='hidden' && css.display!=='none' && css.opacity!=='0';
  };
  const first = s => [...document.querySelectorAll(s)].find(shown);
  const shell = document.querySelector('[data-queue-open]');
  const zones = {
    shell:'[data-queue-open]', sidebar:'aside[data-tv-zone=menu]', bar:'header[data-tv-zone=content]',
    search:'#ritmiq-search-input', main:'main[data-view]', queue:'aside[data-tv-zone=queue]',
    panel:'[data-nowplaying-open=true] > aside:not([data-tv-zone])', player:'footer[data-tv-zone=player]',
    title:'main h1, h1', artwork:'footer button img', play:'footer button[aria-label="Pausar"], footer button[aria-label="Reproducir"]',
    seek:'footer [role=slider]', volume:'footer [aria-label="Volumen"]', dialog:'[role=dialog] > div',
    menu:'[role=menu]', hero:'main [class*="_heroGrid_"]', list:'main ol, main ul',
    month:'main div[data-variant=hours]', streak:'main div[data-variant=streak]',
  };
  const boxes = {};
  for (const [key,selector] of Object.entries(zones)) {
    const el=first(selector);
    if (!el) continue;
    const css=getComputedStyle(el);
    boxes[key]={rect:rect(el),background:css.backgroundColor,gradient:css.backgroundImage.startsWith('url') ? null : css.backgroundImage,
      radius:css.borderRadius,shadow:css.boxShadow,
      color:css.color,font:[css.fontSize,css.fontWeight,css.lineHeight],padding:css.padding,gap:css.gap,
      scroll:[el.clientWidth,el.scrollWidth,el.clientHeight,el.scrollHeight],offset:[el.scrollLeft,el.scrollTop]};
  }
  const controls = [];
  for (const el of document.querySelectorAll('button,a,input,select,textarea,[role=tab],[role=slider],[role=menuitem],[role=switch],[draggable=true]')) {
    if (!shown(el)) continue;
    const [x,y,w,h]=rect(el);
    const hit = document.elementFromPoint(x+w/2,y+h/2);
    if (!hit || !el.contains(hit)) continue;
    const css=getComputedStyle(el);
    controls.push({role:el.getAttribute('role') || el.tagName.toLowerCase(), rect:[x,y,w,h],
      name:(el.getAttribute('aria-label')||el.title||el.placeholder||el.innerText||'').replace(/\s+/g,' ').slice(0,88),
      disabled:el.matches(':disabled,[aria-disabled=true]'),selected:el.matches('[aria-selected=true],[aria-pressed=true],[data-active=true]'),
      font:css.fontSize, color:css.color,background:css.backgroundColor,radius:css.borderRadius});
  }
  const hero=first('main h1') ?? first('h1');
  const visibleImages=[...document.images].filter(shown);
  return {size:[innerWidth,innerHeight], mode:document.documentElement.dataset.theme, dpr:devicePixelRatio,
    view:document.querySelector('main')?.dataset.view ?? 'auth',title:hero?.innerText?.slice(0,120) ?? '',
    columns:shell ? getComputedStyle(shell).gridTemplateColumns : null,
    queue:shell?.dataset.queueOpen === 'true',panel:shell?.dataset.nowplayingOpen === 'true',
    dialog:document.querySelector('[role=dialog]')?.getAttribute('aria-label') ?? null,
    images:visibleImages.length,broken:visibleImages.filter(i=>i.complete && !i.naturalWidth).length,
    focus:document.activeElement?.tagName, boxes,controls};
}

async function fonts(cdp) {
  await cdp.send('DOM.enable');
  await cdp.send('CSS.enable');
  const {root}=await cdp.send('DOM.getDocument');
  const result={};
  for(const key of ['main h1','aside nav button span:last-child','footer [class*="_title_"]','kbd']) {
    const {nodeId}=await cdp.send('DOM.querySelector',{nodeId:root.nodeId,selector:key});
    if (nodeId) result[key]=(await cdp.send('CSS.getPlatformFontsForNode',{nodeId})).fonts.map(f=>f.postScriptName);
  }
  return result;
}

module.exports={measure,fonts};
