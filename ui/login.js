// Display only OS-confirmed registration. No local preference or listener changes.
(() => {
  Object.assign(messages, {
    restoreLabel:['Restore listeners running at exit','恢复上次退出时运行的监听器','還原上次結束時執行中的監聽器','종료 시 실행 중이던 리스너 복원','終了時に稼働していたリスナーを復元','Restaurer les écouteurs actifs à la fermeture','Beim Beenden aktive Listener wiederherstellen'],
    restoreError:['Could not update listener settings','无法更新监听设置','無法更新監聽設定','리스너 설정 업데이트 실패','リスナー設定を更新できません','Paramètres des écouteurs indisponibles','Listener-Einstellungen konnten nicht aktualisiert werden'],
    startupTitle:['Startup','启动设置','啟動設定','시작 설정','起動設定','Démarrage','Startverhalten'],
    loginLabel:['Launch at login','登录时启动应用','登入時啟動應用程式','로그인 시 앱 실행','ログイン時に起動','Lancer à la connexion','Bei der Anmeldung starten'],
    loginApproval:['Approve in System Settings, or uncheck to cancel.','请在系统设置中批准，或取消勾选以撤销。','請在系統設定中批准，或取消勾選以撤銷。','시스템 설정에서 승인하거나 선택을 해제하세요.','システム設定で許可するか、チェックを外してください。','Autorisez dans les réglages système ou décochez pour annuler.','In den Systemeinstellungen erlauben oder zum Abbrechen abwählen.'],
    loginDenied:['Could not change the login item. Check system permissions.','无法更改登录项，请检查系统权限。','無法變更登入項目，請檢查系統權限。','로그인 항목을 변경할 수 없습니다. 권한을 확인하세요.','ログイン項目を変更できません。権限を確認してください。','Modification impossible. Vérifiez les autorisations système.','Änderung nicht möglich. Prüfen Sie die Systemberechtigungen.'],
    loginUnknown:['Login item unavailable','登录项不可用','登入項目無法使用','로그인 항목을 사용할 수 없습니다','ログイン項目を利用できません','Élément de connexion indisponible','Anmeldeobjekt nicht verfügbar']
  });
  const box=document.querySelector('#login-enabled'), note=document.querySelector('#login-status');
  let busy=false, current=null;
  async function update(value=null){
    if(busy)return;
    busy=box.disabled=true;
    box.checked=current==='on'||current==='approval';
    let failed=false;
    try {current=await native.invoke('login_item',{value});}
    catch {
      failed=true;
      try {current=value===null?null:await native.invoke('login_item',{value:null});}
      catch {current=null;}
    }
    const known=['on','off','approval'].includes(current);
    box.checked=current==='on'||current==='approval';
    box.indeterminate=current==='approval';
    box.disabled=!known;
    const key=!known?'loginUnknown':failed?'loginDenied':current==='approval'?'loginApproval':null;
    note.hidden=!key;
    if(key){note.dataset.i18n=key;translate(note,key);}
    busy=false;
  }
  box.onchange=()=>update(box.checked);
  window.addEventListener('focus',()=>update());
  update();
})();

(() => {
  const box=document.querySelector('#restore-enabled'), error=document.querySelector('#restore-error');
  let saved=false;
  async function sync(value=null){
    box.disabled=true;
    try {
      const result=await native.invoke('restore_preference',{value});
      if(typeof result!=='boolean')throw Error();
      saved=result;error.hidden=true;
    }catch{error.hidden=false;}
    box.checked=saved;box.disabled=!error.hidden&&value===null;
  }
  box.onchange=()=>sync(box.checked);
  if(native)sync();
})();
