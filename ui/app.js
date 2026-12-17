const native = window.__TAURI__?.core;
const api = native ?? {
  async invoke(command, {value} = {}) {
    if (command === 'active_ports') return [];
    if (command === 'language') {
      if (value) localStorage.setItem('bridge.language', value);
      return localStorage.getItem('bridge.language') || 'auto';
    }
    throw new Error('Unknown preview command');
  }
};
const button = document.querySelector('#refresh');
const statusText = document.querySelector('#status');
const picker = document.querySelector('#language-select');
const warning = document.querySelector('header [role=alert]');
function refresh() {
  return loadRules();
}
const retry = document.querySelector('#retry-language');
async function languageRequest(value) {
  let timer;
  try {
    return await Promise.race([
      api.invoke('language', {value}),
      new Promise((_, reject) => { timer = setTimeout(() => reject(new Error('IPC timeout')), 2500); })
    ]);
  } finally { clearTimeout(timer); }
}
async function readLanguage() {
  retry.disabled = picker.disabled = true;
  try {
    const saved = await languageRequest(null);
    picker.value = languages.includes(saved) ? saved : 'auto';
    warning.hidden = true;
  } catch (error) {
    if (error === 'Keychain') {
      applyLanguage('auto');
      translate(document.querySelector('#boot p'), 'keyRecovery');
      translate(document.querySelector('#boot a'), 'restart');
      return false;
    }
    picker.value = 'auto';
    warning.hidden = false;
  } finally { retry.disabled = picker.disabled = false; }
  applyLanguage(picker.value);
}
async function start() {
  const boot = document.querySelector('#boot');
  if (typeof loadRules !== 'function' || !document.querySelector('#cloud-kind') ||
      (!native && location.protocol === 'tauri:')) return;
  document.querySelector('#mode').dataset.i18n = native ? 'desktop' : 'preview';
  if (await readLanguage() === false) return;
  retry.addEventListener('click', readLanguage);
  document.querySelector('main').hidden = false;
  boot.hidden = true;
  picker.addEventListener('change', async () => {
    picker.disabled = true;
    warning.hidden = true;
    applyLanguage(picker.value);
    try { await languageRequest(picker.value); }
    catch { warning.hidden = false; }
    finally { picker.disabled = false; }
  });
  window.addEventListener('languagechange', () => {
    if (picker.value === 'auto') applyLanguage('auto');
  });
  button.addEventListener('click', refresh);
  await refresh();
}
document.addEventListener('DOMContentLoaded', start, {once:true});

Object.assign(messages,{
 keyRecovery:['Key unavailable. Unlock the Keychain or restore the original key, then restart the app.','主密钥不可用。请解锁钥匙串或恢复原密钥，然后重启应用。','主金鑰無法使用。請解鎖鑰匙圈或還原原金鑰，再重新啟動應用程式。','키체인을 잠금 해제하거나 원래 키를 복원한 후 앱을 다시 시작하세요.','キーチェーンを解除するか元の鍵を復元し、アプリを再起動してください。','Déverrouillez le trousseau ou restaurez la clé initiale, puis redémarrez l’application.','Schlüsselbund entsperren oder ursprünglichen Schlüssel wiederherstellen und App neu starten.'],
 restart:['Retry','重试','重試','다시 시도','再試行','Réessayer','Erneut versuchen'],
 retry:['Retry','重试','重試','다시 시도','再試行','Réessayer','Erneut versuchen'],
 uploads:['Uploads','上传','上傳','업로드','アップロード','Envois','Uploads'],
 hits:['Cache hits','缓存命中','快取命中','캐시 적중','キャッシュヒット','Accès au cache','Cachetreffer'],
 sizes:['Original → forwarded','原始 → 转发','原始 → 轉發','원본 → 전달','元 → 転送','Original → transmis','Original → gesendet'],
 lastError:['Last error','最近错误','最近錯誤','최근 오류','前回のエラー','Dernière erreur','Letzter Fehler']
});
const report=document.createElement('p');report.id='metrics';statusText.after(report);
Object.assign(messages,{
 requests:['Requests','请求','請求','요청','リクエスト','Requêtes','Anfragen'],
 errors:['Errors','错误','錯誤','오류','エラー','Erreurs','Fehler'],
 delta:['Body reduction','请求体减少','請求體減少','본문 절감','本文削減量','Réduction du corps','Größenersparnis'],
 ruleStats:['Statistics','统计','統計','통계','統計','Statistiques','Statistik']
});
let snapshot = {};
function describeMetrics(m={}) {
 const lang=document.documentElement.lang;
 const t=k=>messages[k][languages.indexOf(lang)]??messages[k][0];
 const {requests=0,errors=0,puts=0,uploads=0,uploaded_bytes=0,hits=0,lookups=0,original=0,forwarded=0,error=0}=m;
 const rate=lookups?(hits/ lookups).toLocaleString(lang,{style:'percent',maximumFractionDigits:1}):'—';
 const delta=(original-forwarded).toLocaleString(lang,{signDisplay:'exceptZero'});
 return [`${t('requests')}: ${requests}`,`${t('errors')}: ${errors}`,`PUT: ${puts}`,`${t('uploads')}: ${uploads} (${uploaded_bytes} B)`,`${t('hits')}: ${hits}/${lookups} (${rate})`,`${t('sizes')}: ${original} → ${forwarded} B`,`${t('delta')}: ${delta} B`,`${t('lastError')}: ${error||'—'}`].join(' · ');
}
function paintMetrics(){
 report.textContent=describeMetrics(snapshot);
 document.querySelectorAll('[data-rule-stats]').forEach(el=>{
   el.textContent=describeMetrics(snapshot.rules?.[el.dataset.ruleStats]);
 });
}
async function updateMetrics(){
 try {snapshot=native?(await native.invoke('metrics')??{}):{};paintMetrics();}
 catch {report.textContent='—';}
}
new MutationObserver(paintMetrics).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
document.addEventListener('DOMContentLoaded',()=>{updateMetrics();setInterval(updateMetrics,1500)});

if (native) {
  const syncTrayLanguage = () => native.invoke('tray_locale',{locale:document.documentElement.lang}).catch(()=>{});
  new MutationObserver(syncTrayLanguage).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
  syncTrayLanguage();
}
