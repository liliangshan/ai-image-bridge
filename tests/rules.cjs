// Browser regression for delayed rule responses and independent listeners.
const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const { pathToFileURL } = require('node:url');
const { resolve } = require('node:path');

(async () => {
  const browser = await chromium.launch({channel:'chrome'});
  try {
    const page = await browser.newPage({locale:'en-US', permissions:['clipboard-read','clipboard-write']});
    page.setDefaultTimeout(3500);
    const errors=[];
    page.on('pageerror', e=>errors.push(e.message));
    await page.addInitScript(()=>{
      const rules=[{name:'First',port:17890,base_url:'https://one.invalid'}];
      let ports=[];
      window.waiting=[];
      window.__TAURI__={core:{async invoke(cmd,args){
        if(cmd==='language') return args.value || 'auto';
        if(cmd!=='rules') return null;
        const {op,old,rule}=args;
        const index=rules.findIndex(r=>r.port===old);
        if(op==='list' && window.delay) return new Promise((ok,fail)=>waiting.push({ok,fail}));
        if(op==='save'){
          if(rules.some(r=>r.port!==old && r.port===rule.port)) throw 'conflict';
          if(index<0)rules.push(rule);else rules[index]=rule;
          ports=ports.map(n=>n===old?rule.port:n);
        }
        if(op==='start')ports.push(old);
        if(op==='stop'||op==='remove')ports=ports.filter(n=>n!==old);
        if(op==='remove')rules.splice(index,1);
        return structuredClone([rules,ports]);
      }}};
    });
    await page.goto(pathToFileURL(resolve(__dirname,'../ui/index.html')).href);
    const row=n=>`article[data-port="${n}"]`;
    const act=(n,key)=>page.click(`${row(n)} [data-i18n="${key}"]`);
    const form=page.locator('#rules form');
    const fill=(key,value)=>form.locator(`[name=${key}]`).fill(value);
    const submit=()=>form.locator('[data-i18n=save]').click();
    await page.waitForSelector(row(17890));
    await page.evaluate(()=>{window.delay=true});
    await page.evaluate(()=>{void refresh()});
    await page.click('#add-rule');
    await fill('name','Second');assert(await page.locator('#rule-dialog:modal').isVisible());
    await fill('upstream','https://two.invalid/'+'a'.repeat(180));
    await page.evaluate(()=>{void refresh()});
    await page.evaluate(()=>{waiting[1].ok([[],[]]);waiting[0].ok([[],[9999]]);window.delay=false});
    for(const locale of ['en','zh-cn','zh-tw','ko','ja','fr','de']){
      await page.selectOption('#language-select',locale);
      await page.evaluate(()=>{void refresh()});
      assert.equal(await form.locator('[name=name]').inputValue(),'Second');
    }
    assert(!((await page.innerText('#status')).includes('9999')));
    await submit();
    await act(17890,'start');await act(17891,'start');
    const toggle=page.locator(`${row(17891)} .rule-toggle`);
    assert(await toggle.isChecked());assert.equal(await page.locator('#rules [data-i18n=stop]').count(),0);
    await toggle.click();assert(!(await toggle.isChecked()));
    assert(await page.locator(`${row(17891)} [data-i18n=running]`).isVisible());
    await toggle.press('Space');assert(await toggle.isChecked());
    await toggle.hover();await page.locator(row(17891)).screenshot({path:'/tmp/conversion-wide.png'});
    await page.evaluate(()=>{window.delay=true});
    await page.evaluate(()=>{void refresh()});await act(17891,'edit');
    await fill('port','17890');await submit();
    await page.waitForSelector('#rule-dialog [data-i18n=conflict]');
    await page.locator('#rule-dialog').screenshot({path:'/tmp/rule-edit.png'});await fill('port','17892');await submit();
    await page.evaluate(()=>{waiting[2].fail('late error');window.delay=false});
    await page.waitForSelector(`${row(17892)} [data-i18n=running]`);
    assert.equal(await page.innerText('#status'),'17890, 17892');
    const copies=page.locator(`${row(17892)} .endpoint button`);
    for(const [i,suffix] of ['/v1',''].entries()){
      await copies.nth(i).click();
      await page.waitForFunction(expected=>navigator.clipboard.readText().then(v=>v===expected),'http://127.0.0.1:17892'+suffix);
    }
    await page.evaluate(()=>{navigator.clipboard.writeText=async()=>{throw Error('denied')}});
    await copies.first().click();await page.waitForSelector(`${row(17892)} [data-i18n=copyFailed]`);
    await page.setViewportSize({width:320,height:640});
    await page.hover(`${row(17892)} [data-i18n=edit]`);await page.locator(row(17892)).screenshot({path:'/tmp/conversion-small.png'});
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),320);
    if(process.env.RULE_SCREENSHOT)await page.screenshot({path:process.env.RULE_SCREENSHOT,fullPage:true});
    await act(17892,'edit');await fill('name','Uncommitted');await page.evaluate(()=>{void refresh()});
    await form.locator('[data-i18n=cancel]').click();
    await act(17892,'edit');assert.equal(await form.locator('[name=name]').inputValue(),'Second');
    await page.locator('#rule-dialog').screenshot({path:'/tmp/rule-narrow.png'});await page.keyboard.press('Escape');await act(17892,'remove');
    assert.equal(await page.locator('#rules article').count(),1);
    assert(await page.isEnabled('#add-rule'));assert.deepEqual(errors,[]);
    console.log('Rule refresh, edits, language switching, port isolation and clipboard checks passed');
  } finally {await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
