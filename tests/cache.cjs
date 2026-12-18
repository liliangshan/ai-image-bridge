const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
(async()=>{
 const browser=await chromium.launch({channel:'chrome'});
 try{
 const p=await browser.newPage({viewport:{width:760,height:900}});
 p.setDefaultTimeout(4000);
 const errors=[];p.on('pageerror',e=>errors.push(e.message));
 await p.addInitScript(()=>{
   let links=3;window.deletes=0;
   window.__TAURI__={core:{async invoke(cmd,args){
     if(cmd==='language')return args.value||'en';
     if(cmd==='rules')return [];
     if(cmd==='cache_status')return {enabled:true,stats:{objects:4-deletes,links,bytes:12345678},cleanup:{last:1700000000}};
     if(cmd==='cache_clear_local')links=0;
     if(cmd==='cache_remote'){
       if(args.confirmation===null)return {count:2-deletes,bytes:9999999,token:'test'};
       if(args.confirmation!=='test')throw Error();
       return {removed:1,failed:++deletes===1?1:0};
     }
   }}};
 });
 await p.goto(pathToFileURL('ui/index.html').href);
 await p.click('#history-panel summary');await p.click('#cache-panel summary');
 await p.click('#cache-clear');await p.getByText(/Links: 0/).waitFor();
 await p.click('#cache-preview');await p.click('#cache-cancel');
 assert.equal(await p.evaluate(()=>deletes),0);
 await p.click('#cache-preview');await p.hover('#cache-confirm');
 for(const [width,lang] of [[760,'en'],[320,'de']]){
   await p.setViewportSize({width,height:900});await p.selectOption('#language-select',lang);
   await p.waitForFunction(l=>document.documentElement.lang===l,lang);
   assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
   assert(await p.evaluate(()=>['fontSize','fontWeight','color'].every(k=>getComputedStyle(document.querySelector('#history-panel summary'))[k]===getComputedStyle(document.querySelector('#cache-panel summary'))[k])));
   await p.locator('#cache-panel').screenshot({path:`/tmp/bridge-cache-${width}.png`});
 }
 await p.click('#cache-confirm');await p.getByText(/Fehlgeschlagen: 1/).waitFor();
 await p.click('#cache-preview');await p.click('#cache-confirm');await p.getByText(/Fehlgeschlagen: 0/).waitFor();
 assert.deepEqual(errors,[]);
 }finally{await browser.close();}
})();
