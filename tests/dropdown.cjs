const {chromium}=require('playwright');
const assert=require('node:assert/strict');
(async()=>{
 const browser=await chromium.launch({channel:'chrome'});
 try{
 const p=await browser.newPage({viewport:{width:760,height:540}});
 p.setDefaultTimeout(3500);
 const errors=[];p.on('pageerror',e=>errors.push(e.message));
 await p.goto(require('node:url').pathToFileURL('ui/index.html').href);
 await p.click('#language-select');await p.hover('#bridge-option-7');
 await p.screenshot({path:'/tmp/drop-language.png'});
 await p.click('#bridge-option-7');assert.equal(await p.inputValue('#language-select'),'de');
 await p.click('#add-rule');await p.click('select[name=conversion]');
 await p.keyboard.press('End');await p.keyboard.press('Enter');
 assert(await p.isHidden('select[name=failure]'));
 await p.click('#rules form [data-i18n=cancel]');
 await p.setViewportSize({width:320,height:620});await p.emulateMedia({colorScheme:'dark'});
 await p.click('#storage-edit');await p.click('#cloud-kind');await p.hover('#bridge-option-1');
 await p.screenshot({path:'/tmp/drop-cloud.png'});
 await p.click('#bridge-option-1');assert.equal(await p.inputValue('#cloud-kind'),'s3-compatible');
 await p.click('#cloud-kind');await p.keyboard.press('Escape');assert(await p.isVisible('#cloud-dialog'));
 await p.click('#cloud-cancel');await p.click('#history-panel summary');await p.click('#history-port');
 await p.waitForSelector('#bridge-options');assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
 await p.keyboard.press('Tab');assert(await p.isHidden('#bridge-options'));assert.deepEqual(errors,[]);
 }finally{await browser.close()}
})();
