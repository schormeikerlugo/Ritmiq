// Chromium accessibility tree, distinct from the pointer hit tests in measure.cjs.
const fs = require('node:fs');
const assert = require('node:assert/strict');
const {openSession} = require('./session.cjs');
const {tour} = require('./capture.cjs');

async function run(file) {
  const session = await openSession();
  const {page,cdp,resize,close,errors} = session;
  const scenes = {};
  const shortcuts = [];
  try {
    await cdp.send('Accessibility.enable');
    await tour(session,'dark',async ({id,hover,center,scrollEnd})=>{
      await resize([1680,680]);
      if (hover) await page.locator(`main ${hover}`).first().hover();
      if (center) await page.locator(center).first().scrollIntoViewIfNeeded();
      if (scrollEnd) await page.locator('main').evaluate(el=>el.scrollTo({top:el.scrollHeight,behavior:'instant'}));
      const {nodes} = await cdp.send('Accessibility.getFullAXTree');
      const keep = nodes.filter(n=>!n.ignored && !['InlineTextBox','StaticText','generic','none'].includes(n.role.value));
      const indexes = new Map(keep.map((n,i)=>[n.nodeId,i]));
      const parents = new Map(nodes.map(n=>[n.nodeId,n.parentId]));
      scenes[id] = keep.map(n=>{
        let parent = n.parentId;
        while (parent && !indexes.has(parent)) parent=parents.get(parent);
        const props = {};
        for (const p of n.properties ?? []) {
          if (['focusable','focused','disabled','checked','pressed','selected','expanded','level','modal'].includes(p.name)) {
            props[p.name] = p.value.value;
          }
        }
        return {parent:indexes.get(parent) ?? null,role:n.role.value,name:n.name?.value?.slice(0,120),...props};
      });
      if (id==='paused') {
        await page.evaluate(()=>document.activeElement.blur());
        const transport = label=>page.locator(`footer button[aria-label="${label}"]`).first().waitFor();
        await page.keyboard.press('Space');
        await transport('Pausar');
        await page.keyboard.press('Space');
        await transport('Reproducir');
        const volume = page.locator('footer input[aria-label="Volumen"]');
        const initial = await volume.inputValue();
        await page.keyboard.press('m');
        assert.equal(Number(await volume.inputValue()),0);
        await page.keyboard.press('m');
        assert.equal(await volume.inputValue(),initial);
        shortcuts.push('Space','M');
      }
      if (id==='focus') shortcuts.push('Ctrl+K');
      if (id==='shortcuts') shortcuts.push('?');
    });
    assert.deepEqual(errors,[]);
    fs.writeFileSync(file, JSON.stringify({size:[1680,680],theme:'dark',shortcuts,scenes},null,2),{flag:'wx'});
  } finally { await close(); }
}
if(require.main===module) run(process.argv[2]).catch(e=>{console.error(e);process.exitCode=1;});
