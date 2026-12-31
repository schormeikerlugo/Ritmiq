const fs = require('node:fs');
const path = require('node:path');
const source = path.resolve(__dirname, '../../../packages/ui/src');
const read = f => fs.readFileSync(path.join(source, f), 'utf8');
const unique = xs => [...new Set(xs)];
const matches = (s, re) => unique([...s.matchAll(re)].map(m=>m[1]));
const files = folder => fs.readdirSync(path.join(source,folder),{recursive:true})
  .filter(f=>fs.statSync(path.join(source,folder,f)).isFile()).sort();

function inventory() {
  const app = read('App.jsx');
  const routes = Object.fromEntries([...app.matchAll(/view\.kind === '(\w+)'\) (?:\{ )?content = <(\w+)/g)]
    .map(m=>[m[1],m[2]]));
  const icons = read('components/Icon/Icon.jsx').split('const ICONS = {')[1].split('};')[0]
    .replace(/\/\/.*/g,'').split(',').map(s=>s.trim()).filter(Boolean).map(s=>s.split(':').pop().trim());
  const css = read('styles/tokens.css');
  const declarations = s => Object.fromEntries([...s.replace(/\/\*[\s\S]*?\*\//g,'')
    .matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map(m=>[m[1],m[2].trim()]).reverse());
  const [base,overrides] = css.split(":root[data-theme='light']");
  const tokens = declarations(base);
  const light = declarations(overrides.split('}')[0]);
  const all = files('components');
  const jsx = all.filter(f=>f.endsWith('.jsx'));
  const styles = all.filter(f=>f.endsWith('.module.css'));
  const signals = {
    teclado:/\bonKey(Down|Up|Press)\b|addEventListener\(['"]key/,
    arrastre:/\bonDrag|useSortable|useDraggable|DndContext|draggable=/,
    deslizar:/onTouch|onPointer|onWheel|useSwipe/,
    modal:/<Modal\b|<ConfirmDialog\b|role="dialog"/,
    menú:/<DropdownMenu|onContextMenu/,
    audio:/AudioContext|<audio\b|usePlayerStore/,
    escritorio:/isDesktop|window\.ritmiq/,
    movimiento:/useViewTransition|requestAnimationFrame|gsap\./,
  };
  const components = jsx.map(file=>{
    const body = read('components/'+file);
    return { file, exports:matches(body,/export (?:default )?(?:function|const) (\w+)/g),
      tags:Object.keys(signals).filter(k=>signals[k].test(body)),
      labels:matches(body,/(?:aria-label|title)="([^"]+)"/g) };
  });
  const motion = ['App.module.css','styles/global.css', ...styles.map(f=>'components/'+f)].map(file=>{
    const body = read(file).replace(/\/\*[\s\S]*?\*\//g,'');
    return { file, keyframes:matches(body,/@keyframes\s+([\w-]+)/g),
      animations:matches(body,/(?:animation|transition):\s*([^;{}]+);/g).map(s=>s.replace(/\s+/g,' ')),
      media:matches(body,/@media\s+([^{]+)/g).map(s=>s.trim()) };
  });
  return {routes, components, styles, tokens, light, icons:unique(icons), motion, stores:files('stores').filter(f=>f.endsWith('.js')),
    shortcuts:['Espacio · reproducir o pausar','← / → · anterior o siguiente','↑ / ↓ · volumen ±5 %',
      'M · silenciar o restaurar','Ctrl+K o / · buscar','? · ayuda','Esc · cerrar la capa activa']};
}
module.exports = {inventory};
