// Export vectors from the locked dependency and sample real CSS motion on Arch.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {createRequire} = require('node:module');
const {openSession,checksum} = require('./session.cjs');
const {inventory} = require('./inventory.cjs');
const ui = path.resolve(__dirname,'../../../packages/ui');
const fromUI = createRequire(path.join(ui,'package.json'));
const {createElement} = fromUI('react');
const {renderToStaticMarkup} = fromUI('react-dom/server');
const lucide = fromUI('lucide-react');

async function exportResources(directory) {
  const dst = file => path.join(directory,file);
  fs.mkdirSync(directory);
  fs.mkdirSync(dst('icons'));
  const source = file => path.join(ui,'src',file);
  const files = ['assets/logotipo.png','assets/icon-mark.png','styles/tokens.css','styles/reset.css',
    'styles/global.css','App.module.css','components/Home/HomeStats.module.css','lib/use-view-transition.js'];
  for (const file of files) fs.copyFileSync(source(file),dst(path.basename(file)));
  const icons = inventory().icons;
  assert.equal(icons.length,93);
  for (const name of icons) {
    const svg = renderToStaticMarkup(createElement(lucide[name],{size:24, strokeWidth:2}));
    fs.writeFileSync(dst(`icons/${name}.svg`),svg);
  }
  const pkg = path.dirname(fromUI.resolve('lucide-react/package.json'));
  fs.copyFileSync(path.join(pkg,'LICENSE'),dst('icons/LICENSE'));
  const {page,resize,png,start,close,meta} = await openSession();
  const motion = {};
  try {
    await page.emulateMedia({reducedMotion:'no-preference'});
    await resize([1680,680]);
    for (const theme of ['dark','light']) {
      await start(theme);
      await page.locator('main div[data-status="fulfilled"]').waitFor();
      await page.evaluate(()=>document.fonts.ready.then(()=>true));
      // Let the GSAP entrance settle, then seek CSS timelines to fixed instants.
      await page.waitForTimeout(1000);
      motion[theme]=await page.evaluate(()=>{
        const cards = [...document.querySelectorAll('main button[data-variant]')];
        return Object.fromEntries(cards.map(card=>[card.dataset.variant,
          card.getAnimations({subtree:true}).map(a=>({
            name:a.animationName, timing:a.effect.getTiming(), frames:a.effect.getKeyframes(),
          }))]));
      });
      assert(motion[theme].hours.length && motion[theme].streak.length);
      for (const ms of [0,600,1200,1800,2400]) {
        await page.evaluate(async ms=>{
          for (const a of document.getAnimations()) {
            a.pause();
            a.currentTime=ms;
          }
          await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve())));
        },ms);
        fs.writeFileSync(dst(`${theme}-${ms}.png`),await png());
      }
    }
    const resources = {asar:meta.asar,lucide:fromUI('lucide-react/package.json').version,
      hashes:Object.fromEntries(files.map(f=>[f,checksum(source(f))])),motion};
    fs.writeFileSync(dst('resources.json'),JSON.stringify(resources,(_,v)=>v===Infinity?'infinite':v,2));
  } finally { await close(); }
}
if(require.main===module) exportResources(path.resolve(process.argv[2])).catch(e=>{console.error(e);process.exitCode=1;});
