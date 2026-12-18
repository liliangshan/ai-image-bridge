const {chromium}=require('playwright');
const assert=require('node:assert/strict');
(async()=>{
 const browser=await chromium.launch({channel:'chrome'});
 try {
 const p=await browser.newPage();p.setDefaultTimeout(4000);
 await p.addInitScript(()=>{
 window.applied=0;
 window.__TAURI__={core:{async invoke(cmd,args){
 if(cmd==='language')return args.value||'en';
 if(cmd==='rules')return [[],[]];
 if(cmd!=='config_transfer')return null;
 const target={version:1,language:'de',listeners:[{port:17890,base_url:'https://example.invalid/'+ 'a'.repeat(60)}]};
 if(args.op==='export'||args.op==='recipient')return 'Bridge-test.aib';
 if(args.raw==='AIB1:other')throw 'decryptFailed';
 if(args.confirmation){window.applied++;throw 'active';}
 return {target,token:'preview',conflicts:[17890],removed:[17891]};
 }}};});
 await p.goto(require('node:url').pathToFileURL('ui/index.html').href);
 await p.click('#history-panel summary');await p.click('#transfer summary');await p.setInputFiles('#pick-key',{name:'device.aibpub',mimeType:'text/plain',buffer:Buffer.from(Buffer.alloc(32,8).toString('base64'))});await p.click('#seal');
 const drop=(text,name='test.aib')=>p.evaluate(({text,name})=>{
   const dataTransfer=new DataTransfer();dataTransfer.items.add(new File([text],name));
   document.body.dispatchEvent(new DragEvent('drop',{dataTransfer,bubbles:true,cancelable:true}));
 },{text,name});
 await p.setInputFiles('#pick-pack',{name:'test.aib',mimeType:'text/plain',buffer:Buffer.from('AIB1:fixture')});
 await p.hover('#import-confirm');await p.keyboard.press('Escape');await p.waitForSelector('#import-dialog',{state:'hidden'});
 await p.click('#transfer summary');
 for(const [width,lang] of [[760,'zh-cn'],[320,'de']]){
   await p.setViewportSize({width,height:650});await p.selectOption('#language-select',lang);
   await drop('AIB1:fixture');await p.hover('#import-confirm');
   assert(await p.evaluate(()=>document.querySelector('#import-dialog').scrollWidth<=innerWidth));
   await p.locator('#import-dialog').screenshot({path:`/tmp/transfer-${width}.png`});
   await p.click('#import-dismiss');assert.equal(await p.evaluate(()=>applied),0);
   await drop('AIB1:other');await p.waitForSelector('#import-title[data-i18n=decryptFailed]:visible');
   assert(await p.isHidden('#import-confirm'));
   await p.locator('#import-dialog').screenshot({path:`/tmp/decrypt-${width}.png`});
   await p.click('#import-dismiss');
 }
 await drop('wrong','test.aibpub');await p.waitForSelector('#import-message[data-i18n=invalidDrop]:visible');await p.click('#import-dismiss');
 await drop('AIB1:fixture');await p.click('#import-confirm');await p.waitForSelector('#import-message[data-i18n=mustStop]:visible');
 assert.equal(await p.evaluate(()=>applied),1);await p.click('#import-dismiss');await p.click('#transfer summary');
 await p.click('#rollback-json');await p.click('#transfer-cancel');await p.click('#rollback-json');await p.click('#transfer-apply');await p.locator('#impact').filter({hasText:/Zuerst alle/}).waitFor();
 }finally{await browser.close()}
})();
