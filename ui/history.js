// Display only allowlisted metadata. History stays in the native process.
(() => {
  const by = id => document.getElementById(id);
  Object.assign(messages, {
    historyTitle:['Request history','请求历史','請求歷程','요청 기록','リクエスト履歴','Historique des requêtes','Anfrageverlauf'],
    historyLimit:['Last 200 · Memory only','最近 200 条 · 仅保存在内存中','最近 200 筆 · 僅存於記憶體','최근 200건 · 메모리에만 저장','直近200件 · メモリのみ','200 dernières · En mémoire uniquement','Letzte 200 · Nur im Arbeitsspeicher'],
    allPorts:['All ports','全部端口','所有連接埠','모든 포트','全ポート','Tous les ports','Alle Ports'],
    clearHistory:['Clear all','清空全部','全部清除','모두 지우기','すべて消去','Tout effacer','Alle löschen'],
    historyEmpty:['No requests','暂无请求','暫無請求','요청 없음','履歴なし','Aucune requête','Keine Anfragen'],
    historyError:['History unavailable','历史记录不可用','歷程無法使用','기록을 볼 수 없습니다','履歴を取得できません','Historique indisponible','Verlauf nicht verfügbar'],
    imageCount:['Inline images','内联图片','內嵌圖片','인라인 이미지','埋め込み画像','Images intégrées','Eingebettete Bilder'],
    conversionTime:['Conversion','转换耗时','轉換時間','변환 시간','変換時間','Conversion','Umwandlung']
  });
  const filter=by('history-port'), list=by('history-list'), clear=by('history-clear');
  let records=[], revision=0;
  const num=v=>Number.isSafeInteger(v)&&v>=0?v:'—';
  function render(){
    const lang=document.documentElement.lang;
    const t=k=>messages[k][languages.indexOf(lang)]??messages[k][0];
    const rows=records.filter(r=>!filter.value||r.port===Number(filter.value));
    const fragment=document.createDocumentFragment();
    if(!rows.length) node(fragment,'p',t('historyEmpty'));
    for(const r of rows){
      const entry=node(fragment,'li');
      const protocol=['Chat Completions','Responses','Messages'].includes(r.protocol)?r.protocol:'—';
      node(entry,'strong',`${new Date(r.timestamp).toLocaleString(lang)} · ${num(r.port)} · ${protocol} · ${num(r.status)}`);
      const ms=Number.isSafeInteger(r.conversion_us)?(r.conversion_us/1000).toLocaleString(lang):'—';
      node(entry,'p',`${t('imageCount')}: ${num(r.images)} · ${t('conversionTime')}: ${ms} ms · ${t('sizes')}: ${traffic(r.input)} → ${traffic(r.output)}`);
    }
    list.replaceChildren(fragment);
    clear.disabled=!records.length;
  }
  async function refreshHistory(reset=false){
    const token=++revision;
    clear.disabled=by('history-refresh').disabled=true;
    try {
      if(reset && native) await native.invoke('clear_history');
      const data=reset||!native?[]:await native.invoke('request_history',{port:null});
      if(token!==revision)return;
      records=Array.isArray(data)?data.slice(0,200):[];
      const selected=filter.value;
      filter.length=1;
      const ports=new Set(records.map(r=>r.port).filter(p=>Number.isInteger(p)&&p>0&&p<=65535));
      for(const port of [...ports].sort((a,b)=>a-b))filter.add(new Option(String(port),String(port)));
      filter.value=ports.has(Number(selected))?selected:'';
      render();
    } catch {
      if(token===revision){list.replaceChildren();translate(node(list,'li'),'historyError');clear.disabled=!records.length;}
    } finally {if(token===revision)by('history-refresh').disabled=false;}
  }
  filter.onchange=render;
  clear.onclick=()=>refreshHistory(true);
  by('history-refresh').onclick=()=>refreshHistory();
  by('history-panel').ontoggle=()=>{if(by('history-panel').open)refreshHistory()};
  new MutationObserver(render).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
})();
