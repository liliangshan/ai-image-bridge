// Run with Node and Playwright installed. No native credentials are required.
const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const { pathToFileURL } = require('node:url');
const url = pathToFileURL(require('node:path').resolve(__dirname, '../ui/index.html')).href;
(async () => {
  const browser = await chromium.launch({channel:'chrome'});
  try {
    for (const fault of ['slow','hang','reject','missing']) {
      const p = await browser.newPage({locale:'de-DE',viewport:{width:320,height:600}});
      p.setDefaultTimeout(4600);
      if (fault === 'missing') await p.route('**/app.js', route => route.abort(), {times:1});
      else await p.addInitScript(mode => {
        window.__TAURI__ = {core:{async invoke(cmd,args) {
          if (cmd === 'rules') return [[],[]];
          if (cmd !== 'language') return null;
          if (args.value !== null) throw Error('unexpected write');
          if (window.recovered) return 'fr';
          if (mode === 'slow') return new Promise(resolve=>{window.finishRead=()=>resolve('fr')});
          if (mode === 'hang') return new Promise(()=>{});
          throw Error('unavailable');
        }}};
      },fault);
      if(fault==='hang')await p.clock.install();
      await p.goto(url);
      if (fault === 'missing') {
        await p.click('#boot a');
      } else if(fault==='slow') {
        await p.waitForSelector('main');
        assert.equal(await p.getAttribute('html','lang'),'de');
        assert(await p.isHidden('#retry-language'));
        await p.evaluate(()=>window.finishRead());
        await p.waitForSelector('html[lang=fr] main');
        assert(await p.isEnabled('#language-select'));
      } else {
        if(fault==='hang'){
          await p.clock.fastForward(3000);
          await p.waitForSelector('main');
          assert(await p.isHidden('#retry-language'));
          await p.clock.fastForward(13000);
        }
        await p.waitForSelector('#retry-language');
        assert.equal(await p.getAttribute('html','lang'),'de');
        if(fault!=='hang')assert(await p.evaluate(()=>performance.now()<5000));
        await p.hover('#retry-language');
        await p.evaluate(()=>{window.recovered=true});
        await p.click('#retry-language');
        await p.waitForSelector('html[lang=fr] main');
      }
      await p.click('#refresh');
      await p.click('#add-rule');
      await p.waitForSelector('#rules form');
      assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth),320);
      console.log(fault, 'recovered');
      await p.close();
    }
  } finally { await browser.close(); }
})().catch(e=>{console.error(e);process.exitCode=1});
