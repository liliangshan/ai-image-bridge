const {chromium}=require('playwright');
const assert=require('node:assert/strict');
(async()=>{
 const browser=await chromium.launch({channel:'chrome'});
 try{
 const p=await browser.newPage();p.setDefaultTimeout(4000);
 await p.addInitScript(()=>{
 window.calls=[];window.__TAURI__={core:{async invoke(cmd,args){
 if(cmd==='language')return args.value||'en';if(cmd==='rules')return [[],[]];if(cmd!=='updates')return null;
 calls.push(args.op);
 if(args.op==='status')return {current:'1.0.0',previous:'0.9.0'};
 if(args.op==='check')return {version:'1.1.0',notes:'Release notes: '+ 'a'.repeat(60),signature:'fixture'};
 if(args.op==='install')throw 'busy';
 }}}});
 await p.goto(require('node:url').pathToFileURL('ui/index.html').href);
 await p.click('#transfer summary');await p.click('#updates summary');await p.hover('#check-update');
 assert.deepEqual(await p.evaluate(()=>calls),['status']);
 await p.click('#check-update');await p.click('#next-update');await p.click('#abort-update');assert(!(await p.evaluate(()=>calls.includes('install'))));
 await p.click('#check-update');await p.click('#next-update');await p.click('#next-update');await p.getByText(/Stop listeners/).waitFor();
 for(const [width,lang] of [[760,'en'],[320,'de']]){
 await p.setViewportSize({width,height:850});await p.selectOption('#language-select',lang);
 assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth&&getComputedStyle(document.querySelector('#transfer summary')).font===getComputedStyle(document.querySelector('#updates summary')).font));
 await p.locator('#updates').screenshot({path:`/tmp/updates-${width}.png`});}
 await p.click('#previous');await p.click('#next-update');assert.equal(await p.evaluate(()=>calls.at(-1)),'rollback');
 }finally{await browser.close()}
})();
