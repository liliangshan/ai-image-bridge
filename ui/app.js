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
let languageRevision=0;
async function readLanguage() {
  const revision=++languageRevision;
  retry.disabled=picker.disabled=true;
  let slow, deadline;
  const read=Promise.resolve().then(()=>api.invoke('language',{value:null})).then(saved=>{
    if(revision!==languageRevision)return;
    picker.value=languages.includes(saved)?saved:'auto';
    applyLanguage(picker.value);
    warning.hidden=true;
  }).catch(error=>{
    if(revision!==languageRevision)return;
    picker.value='auto';
    applyLanguage('auto');
    if(error==='Keychain'){
      translate(document.querySelector('#boot p'),'keyRecovery');
      translate(document.querySelector('#boot a'),'restart');
      document.querySelector('main').hidden=true;
      document.querySelector('#boot').hidden=false;
      return false;
    }
    warning.hidden=false;
  }).finally(()=>{
    clearTimeout(slow);clearTimeout(deadline);
    if(revision===languageRevision)retry.disabled=picker.disabled=false;
  });
  // Render with the system locale while the original native read is still pending.
  return Promise.race([read,new Promise(resolve=>{
    slow=setTimeout(()=>{
      if(revision===languageRevision){picker.value='auto';applyLanguage('auto');}
      resolve();
    },2500);
    deadline=setTimeout(()=>{
      if(revision!==languageRevision)return;
      warning.hidden=false;
      retry.disabled=picker.disabled=false;
    },15000);
  })]);
}
function showZoneCode(){
  const banner=document.getElementById('zonecode');
  if(!banner.hidden)return;
  const [large,small]=banner.querySelectorAll('img');
  if(native)banner.onclick=async e=>{
    e.preventDefault();
    try{await native.invoke('open_zonecode');}
    catch{const hint=document.getElementById('zonecode-url');hint.textContent=banner.href;hint.hidden=false;}
  };
  const titles={en:'AI coding tools','zh-cn':'AI 编程开发工具','zh-tw':'AI 程式開發工具',ja:'AI 開発ツール',ko:'AI 개발 도구',fr:'Développez avec l’IA',de:'KI für Entwickler'};
  let collapseTimer,locale;
  function localize(){
    const lang=document.documentElement.lang;
    const next=languages.includes(lang)?lang:'en';
    if(next===locale)return;
    clearTimeout(collapseTimer);
    locale=next;
    const prefix=next==='zh-cn'?'zonecode':`zonecode-${next}`;
    banner.setAttribute('aria-label',`ZoneCode · ${titles[next]}`);
    large.src=`${prefix}-large.png`;
    small.src=`${prefix}-small.png`;
  }
  large.onload=()=>{
    banner.hidden=false;
    clearTimeout(collapseTimer);
    banner.classList.remove('compact');
    collapseTimer=setTimeout(()=>banner.classList.add('compact'),5000);
  };
  large.onerror=small.onerror=()=>{banner.hidden=true};
  new MutationObserver(localize).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
  localize();
}
async function start() {
  const boot = document.querySelector('#boot');
  if (typeof loadRules !== 'function' || !document.querySelector('#cloud-kind') ||
      (!native && location.protocol === 'tauri:')) return;
  document.querySelector('#mode').dataset.i18n = native ? 'desktop' : 'preview';
  if (await readLanguage() === false) return;
  retry.addEventListener('click', readLanguage);
  document.querySelector('main').hidden = false;
  showZoneCode();
  boot.hidden = true;
  picker.addEventListener('change', async () => {
    ++languageRevision;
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
messages.bandwidthNote=['Reusing images may reduce bandwidth and delivery time to the model gateway, not inference time. Storage and traffic may cost extra. Token charges generally stay the same.','复用图片可节省带宽，可能缩短请求传到模型网关的时间，不会加快模型推理。存储和流量可能额外收费，Token 费用通常不变。','重用圖片可節省頻寬，可能縮短請求傳送至模型閘道的時間，不會加速推論。儲存和流量可能另計，Token 費用通常不變。','이미지 재사용은 전송량과 게이트웨이 전송 시간을 줄일 수 있지만 추론을 가속하지 않습니다. 저장 및 트래픽 비용이 추가될 수 있으며 토큰 비용은 보통 같습니다.','画像の再利用で帯域とゲートウェイへの転送時間を節約できますが、推論は高速化しません。保存・通信に追加料金が生じる場合があります。トークン料金は通常変わりません。','Réutiliser les images peut réduire la bande passante et le délai vers la passerelle, pas le temps d’inférence. Stockage et trafic parfois payants. Coût des jetons généralement inchangé.','Wiederverwendung kann Bandbreite und Übertragungszeit zum Gateway sparen, beschleunigt aber nicht die Inferenz. Speicher und Datenverkehr können extra kosten. Tokenkosten bleiben meist gleich.'];
function traffic(n){
 if(!Number.isFinite(n))return '—';
 let unit=0;while(Math.abs(n)>=1024&&unit<4){n/=1024;unit++}
 return n.toLocaleString(document.documentElement.lang,{maximumFractionDigits:2})+' '+['B','KB','MB','GB','TB'][unit];
}
let snapshot = {};
function describeMetrics(m={}) {
 const lang=document.documentElement.lang;
 const t=k=>messages[k][languages.indexOf(lang)]??messages[k][0];
 const {requests=0,errors=0,puts=0,uploads=0,uploaded_bytes=0,hits=0,lookups=0,original=0,forwarded=0,error=0}=m;
 const rate=lookups?(hits/ lookups).toLocaleString(lang,{style:'percent',maximumFractionDigits:1}):'—';
 const delta=traffic(original-forwarded);
 return [`${t('requests')}: ${requests}`,`${t('errors')}: ${errors}`,`PUT: ${puts}`,`${t('uploads')}: ${uploads} (${traffic(uploaded_bytes)})`,`${t('hits')}: ${hits}/${lookups} (${rate})`,`${t('sizes')}: ${traffic(original)} → ${traffic(forwarded)}`,`${t('delta')}: ${delta}`,`${t('lastError')}: ${error||'—'}`].join(' · ');
}
function paintMetrics(){
 const {original=0,forwarded=0,uploaded_bytes=0,requests=0}=snapshot;
 const cards=[['requests',requests],['sizes',traffic(original)+' → '+traffic(forwarded)],['delta',traffic(original-forwarded)],['uploads',traffic(uploaded_bytes)]];
 document.querySelector('#overview').replaceChildren(...cards.map(([label,value])=>{
   const cell=document.createElement('div');translate(node(cell,'small'),label);node(cell,'strong',String(value));return cell;
 }));
 report.textContent=describeMetrics(snapshot).split(' · ').filter((_,i)=>[1,2,3,4,7].includes(i)).join(' · ');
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
