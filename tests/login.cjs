const { chromium } = require('playwright');
const assert = require('node:assert/strict');
(async()=>{
 const browser=await chromium.launch({channel:'chrome'});
 try{
 const p=await browser.newPage({viewport:{width:760,height:830}});
 p.setDefaultTimeout(4500);
 await p.addInitScript(()=>{
   window.login='off';window.writes=0;
   window.__TAURI__={core:{async invoke(cmd,args){
     if(cmd==='language')return args.value||'en';
     if(cmd==='rules')return [];
     if(cmd==='restore_preference'){if(window.rejectRestore)throw Error();return args.value??false;}
     if(cmd==='login_item'){
       if(args.value!==null){writes++;if(window.deny)throw Error();login=args.value?(window.pending?'approval':'on'):'off'}
       return login;
     }
   }}};
 });
 await p.goto(require('node:url').pathToFileURL('ui/index.html').href);
 const box=p.locator('#login-enabled');await box.hover();
 assert.equal(await p.evaluate(()=>writes),0);
 assert(await p.evaluate(()=>getComputedStyle(document.querySelector('#storage label')).font===getComputedStyle(document.querySelector('#startup label')).font));
 const restore=p.locator('#restore-enabled');await restore.hover();await restore.check();assert.equal(await box.isChecked(),false);assert.equal(await p.evaluate(()=>writes),0);
 await box.check();await box.uncheck();await p.evaluate(()=>window.pending=true);await box.click();
 await p.waitForFunction(()=>document.querySelector('#login-enabled').indeterminate);
 await p.locator('#startup').screenshot({path:'/tmp/bridge-login-760.png'});
 await box.click();assert.equal(await box.isChecked(),false);
 await p.evaluate(()=>window.deny=true);await box.click();assert.equal(await box.isChecked(),false);
 await p.setViewportSize({width:320,height:800});await p.selectOption('#language-select','de');
 await p.getByText(/Systemberechtigungen/).waitFor();
 assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
 await p.evaluate(()=>window.rejectRestore=true);await restore.click();assert(await restore.isChecked());await p.locator('#restore-error').waitFor();
 await p.locator('#startup').screenshot({path:'/tmp/bridge-login-320.png'});
 }finally{await browser.close()}
})();
