const {chromium}=require('playwright');
const assert=require('node:assert/strict');
(async()=>{
 const browser=await chromium.launch({channel:'chrome'});
 try {
 const p=await browser.newPage();p.setDefaultTimeout(4000);
 await p.addInitScript(()=>{
 window.__TAURI__={core:{async invoke(cmd,args){
 if(cmd==='language')return args.value||'en';
 if(cmd==='rules')return [[],[]];
 if(cmd!=='config_transfer')return null;
 const target={version:1,language:'de',listeners:[{port:17890,base_url:'https://example.invalid/'+ 'a'.repeat(60)}]};
 if(args.op==='export'||args.op==='recipient')return 'Bridge-test.aib';
 if(args.confirmation)throw 'active';
 return {target,token:'preview',conflicts:[17890],removed:[17891]};
 }}};});
 await p.goto(require('node:url').pathToFileURL('ui/index.html').href);
 await p.click('#history-panel summary');await p.click('#transfer summary');await p.setInputFiles('#pick-key',{name:'device.aibpub',mimeType:'text/plain',buffer:Buffer.from(Buffer.alloc(32,8).toString('base64'))});await p.click('#seal');
 await p.setInputFiles('#pick-pack',{name:'test.aib',mimeType:'text/plain',buffer:Buffer.from('AIB1:fixture')});await p.hover('#transfer-apply');
 for(const [width,lang] of [[760,'en'],[320,'de']]){
 await p.setViewportSize({width,height:850});await p.selectOption('#language-select',lang);
 assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth&&getComputedStyle(document.querySelector('#history-panel summary')).font===getComputedStyle(document.querySelector('#transfer summary')).font));
 await p.locator('#transfer').screenshot({path:`/tmp/transfer-${width}.png`});}
 await p.click('#transfer-cancel');assert(await p.isHidden('#transfer-apply'));
 await p.click('#rollback-json');await p.click('#transfer-cancel');await p.click('#rollback-json');await p.click('#transfer-apply');await p.getByText(/Zuerst alle/).waitFor();
 }finally{await browser.close()}
})();
