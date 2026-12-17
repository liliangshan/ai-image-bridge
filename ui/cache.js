// Only an explicit confirmation can submit the current native preview token.
(() => {
  const el = key => document.getElementById('cache-'+key);
  Object.assign(messages, {
    cacheTitle:['Image cache','图片缓存','圖片快取','이미지 캐시','画像キャッシュ','Cache des images','Bildcache'],
    cacheHint:['Clearing local links keeps cloud objects and retention records.','清除本地链接会保留云端对象和保留期记录。','清除本機連結會保留雲端物件與保留期限記錄。','로컬 링크를 지워도 클라우드 객체와 보존 기록은 유지됩니다.','ローカルリンクを消去してもクラウドの画像と保持記録は残ります。','Les objets distants et leur durée de conservation sont préservés.','Cloud-Objekte und Aufbewahrungsdaten bleiben beim lokalen Löschen erhalten.'],
    cacheClear:['Clear local links','清除本地链接','清除本機連結','로컬 링크 삭제','ローカルリンクを消去','Effacer les liens locaux','Lokale Links löschen'],
    cachePreview:['Preview cloud deletion','预览云端删除','預覽雲端刪除','클라우드 삭제 미리보기','クラウド削除をプレビュー','Aperçu de la suppression distante','Löschung in der Cloud prüfen'],
    cacheDelete:['Confirm cloud deletion','确认从云端删除','確認從雲端刪除','클라우드 삭제 확인','クラウドからの削除を確定','Confirmer la suppression distante','Löschung in der Cloud bestätigen'],
    cacheObjects:['Tracked objects','跟踪对象','追蹤物件','추적 객체','管理対象','Objets suivis','Erfasste Objekte'],
    cacheLinks:['Links','链接','連結','링크','リンク','Liens','Links'],
    cacheDisk:['Local index','本地索引','本機索引','로컬 색인','ローカル索引','Index local','Lokaler Index'],
    cacheLast:['Last cleanup','上次清理','上次清理','최근 정리','前回の整理','Dernier nettoyage','Letzte Bereinigung'],
    cacheOff:['Cloud cleanup disabled','云端清理未启用','雲端清理未啟用','클라우드 정리 꺼짐','クラウド整理は無効です','Nettoyage distant désactivé','Cloud-Bereinigung deaktiviert'],
    cachePlan:['Expired objects in current account','当前账号已过期对象','目前帳號已過期物件','현재 계정의 만료된 객체','現在のアカウントの期限切れ対象','Objets expirés du compte actif','Abgelaufene Objekte im aktuellen Konto'],
    cacheDone:['Removed','已移除','已移除','제거됨','削除済み','Supprimés','Entfernt'],
    cacheFailed:['Failed','失败','失敗','실패','失敗','Échecs','Fehlgeschlagen'],
    cacheError:['Refresh and preview again.','请刷新后重新预览。','請重新整理後再次預覽。','새로 고친 후 다시 미리 보세요.','更新して再度プレビューしてください。','Actualisez puis vérifiez à nouveau.','Aktualisieren und erneut prüfen.']
  });
  let status, plan, outcome, busy=false, error=false;
  function paint(){
    const lang=document.documentElement.lang;
    const t=k=>messages[k][languages.indexOf(lang)]??messages[k][0];
    const bytes=n=>n.toLocaleString(lang)+' B';
    const s=status?.stats, last=status?.cleanup;
    el('info').textContent=s?`${t('cacheObjects')}: ${s.objects} · ${t('cacheLinks')}: ${s.links} · ${t('cacheDisk')}: ${bytes(s.bytes)}`:'—';
    el('last').textContent=`${t('cacheLast')}: ${last?.last?new Date(last.last*1000).toLocaleString(lang):'—'}`+(last?.failed?' · '+t('cacheFailed'):'')+(status&&!status.enabled?' · '+t('cacheOff'):'');
    el('result').textContent=busy?'…':error?t('cacheError'):plan?`${t('cachePlan')}: ${plan.count} · ${bytes(plan.bytes)}`:outcome?`${t('cacheDone')}: ${outcome.removed} · ${t('cacheFailed')}: ${outcome.failed}`:'';
    el('choice').hidden=busy||!plan?.count||!plan.token;
    el('refresh').disabled=busy;
    el('clear').disabled=busy||!s?.links;
    el('preview').disabled=busy||!status?.enabled;
  }
  async function run(op){
    if(busy)return;
    const confirmation=plan?.token;
    if(op==='confirm'&&!confirmation)return;
    busy=true;error=false;plan=outcome=null;paint();
    try{
      if(op==='clear')await native.invoke('cache_clear_local');
      if(op==='confirm')outcome=await native.invoke('cache_remote',{confirmation});
      status=native?await native.invoke('cache_status'):{stats:{objects:0,links:0,bytes:0}};
      if(op==='preview'&&status?.enabled)plan=await native.invoke('cache_remote',{confirmation:null});
    }catch{error=true;status=plan=null;}
    finally{busy=false;paint();}
  }
  for(const op of ['refresh','preview','confirm','clear'])el(op).onclick=()=>run(op);
  el('cancel').onclick=()=>{plan=null;paint();};
  el('panel').ontoggle=()=>{if(el('panel').open)run('refresh');};
  new MutationObserver(paint).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
})();
