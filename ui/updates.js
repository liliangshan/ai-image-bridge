// No network access until the user explicitly checks for updates.
(() => {
  Object.assign(messages, {
    updatesTitle:['Updates','软件更新','軟體更新','업데이트','更新','Mises à jour','Updates'],
    checkUpdate:['Check for updates','检查更新','檢查更新','업데이트 확인','更新を確認','Rechercher des mises à jour','Nach Updates suchen'],
    getUpdate:['Download and verify','下载并验证','下載並驗證','다운로드 및 검증','ダウンロードして検証','Télécharger et vérifier','Herunterladen und prüfen'],
    openUpdate:['Open verified installer','打开已验证的安装包','開啟已驗證的安裝程式','검증된 설치 파일 열기','検証済みインストーラを開く','Ouvrir l’installateur vérifié','Geprüftes Installationsprogramm öffnen'],
    rollbackUpdate:['Roll back to','回滚到','回復至','이전 버전 복원','以前の版に戻す','Revenir à','Zurück zu'],
    upToDate:['Up to date','已是最新版本','已是最新版本','최신 버전','最新版です','À jour','Auf dem neuesten Stand'],
    updateFailure:['Update unavailable or verification failed','更新不可用或验证失败','更新無法使用或驗證失敗','업데이트 또는 검증 실패','更新または検証に失敗','Mise à jour indisponible ou non vérifiée','Update nicht verfügbar oder Prüfung fehlgeschlagen'],
    updateBusy:['Stop listeners and wait for streams to finish.','请先停止监听并等待活跃流结束。','請先停止監聽並等候串流結束。','리스너를 중지하고 스트림이 끝날 때까지 기다리세요.','リスナーを停止し、配信終了を待ってください。','Arrêtez les écouteurs et attendez la fin des flux.','Listener stoppen und laufende Übertragungen abwarten.'],
    updateOffline:['Cannot reach the release server','无法连接更新服务器','無法連線至更新伺服器','서버 연결 실패','サーバーに接続できません','Serveur inaccessible','Server nicht erreichbar']
  });
  const by=id=>document.getElementById(id), next=by('next-update'), cancel=by('abort-update'), previous=by('previous');
  let info={}, release, step, message, busy=false;
  function paint(){
    const t=k=>messages[k][languages.indexOf(document.documentElement.lang)]??messages[k][0];
    by('installed').textContent=info.current?'v'+info.current:'—';
    previous.hidden=!info.previous;
    previous.textContent=t('rollbackUpdate')+' '+(info.previous||'');
    by('update-notes').textContent=release?`v${release.version}\n${release.notes||''}`:'';
    by('update-status').textContent=busy?'…':message?t(message):'';
    next.hidden=cancel.hidden=!step;
    next.textContent=t(step==='prepare'?'getUpdate':'openUpdate');
    by('updates').querySelectorAll('button').forEach(b=>b.disabled=busy);
  }
  function reset(){step=message=release=null;paint();}
  async function run(op){
    if(busy)return;
    busy=true;message=null;paint();
    try{
      const result=await native.invoke('updates',{op,version:release?.version,signature:release?.signature});
      if(op==='status')info=result||{};
      else if(op==='check'){release=result;step=result?'prepare':null;if(!result)message='upToDate';}
      else if(op==='prepare')step='install';
      else reset();
    }catch(e){if(e!=='busy')reset();message=e==='busy'?'updateBusy':e==='offline'?'updateOffline':'updateFailure';}
    finally{busy=false;paint();}
  }
  by('updates').ontoggle=()=>{if(by('updates').open)run('status')};
  by('check-update').onclick=()=>run('check');
  previous.onclick=()=>{reset();release={version:info.previous};step='rollback';paint()};
  cancel.onclick=reset;next.onclick=()=>run(step);
  new MutationObserver(paint).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
})();
