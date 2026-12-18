const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const {resolve}=require('node:path');
const {pathToFileURL}=require('node:url');
(async()=>{
 const browser=await chromium.launch({channel:'chrome'});
 try{
 const viewport={width:760,height:650}, out='docs/evidence/r24';
 console.log(browser.version());
 const ref=await browser.newPage({viewport});
 const media=resolve('../../tools/claude-code-config-helper-new/media');
 await ref.addStyleTag({path:resolve(media,'configView.css')});
 await ref.addScriptTag({path:resolve(media,'cloudStorageSettings.js')});
 await ref.evaluate(()=>{
 const translations=Object.fromEntries(['en','zh-cn','zh-tw','ja','ko','fr','de'].map(l=>[l,{}]));
 const cloud=createCloudSettings({text:String,t:k=>translations.de[k]||({loading:'Laden…',add:'Hinzufügen'}[k]||k),translations,language:()=> 'de',enabled:()=>false,editing:()=>false,renderSectionHead:(title,k,icon,button)=>`<h2>${translations.de[title]}</h2>${button}`,renderSwitch:()=>'',post:()=>{}});
 document.body.innerHTML=cloud.card();
 });
 await ref.locator('#cloud-settings').hover();await ref.locator('#cloud-settings').screenshot({path:`${out}/reference.png`});
 for(const locale of ['es-ES','zh-CN']){
 const p=await browser.newPage({locale,viewport});p.setDefaultTimeout(4000);
 const errors=[];p.on('pageerror',e=>errors.push(e.message));
 await p.goto(pathToFileURL(resolve('ui/index.html')).href);await p.waitForSelector('main');
 assert.equal(await p.getAttribute('html','lang'),locale==='es-ES'?'en':'zh-cn');
 if(locale==='es-ES')continue;
 console.log(await p.evaluate(()=>Object.keys(messages).length));
 assert.deepEqual(await p.evaluate(()=>Object.keys(messages).filter(k=>messages[k].length!==7||messages[k].some(x=>!x.trim()))),[]);
 await p.click('#history-panel summary');await p.click('#updates summary');await p.click('#check-update');
 for(const width of [760,320]){
 await p.setViewportSize({width,height:650});
 for(const lang of ['en','zh-cn','zh-tw','ja','ko','fr','de','auto']){
 await p.selectOption('#language-select',lang);await p.hover('#refresh');
 assert.equal(await p.getAttribute('html','lang'),lang==='auto'?'zh-cn':lang);
 assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth&&[...document.querySelectorAll('[data-i18n]')].every(e=>messages[e.dataset.i18n])));
 if(lang==='de'||lang==='auto')await p.screenshot({path:`${out}/${lang}-${width}.png`,fullPage:true});
 }}assert.deepEqual(errors,[]);
 }
 }finally{await browser.close()}
})();
