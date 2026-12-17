// Only display the sanitized preview returned by the native validator.
(() => {
  Object.assign(messages, {
    transferTitle:['Configuration transfer','配置迁移','設定移轉','설정 이전','設定の移行','Transfert de configuration','Konfiguration übertragen'],
    transferHint:['Copy or paste JSON. Applying replaces all rules and storage, disables uploads and turns off listener restoration.','复制或粘贴 JSON。应用后将替换全部规则和存储配置，关闭上传及监听恢复。','複製或貼上 JSON。套用後將取代所有規則與儲存設定，停用上傳與監聽還原。','JSON을 복사하거나 붙여 넣으세요. 적용하면 모든 규칙과 저장소 설정이 교체되고 업로드 및 리스너 복원이 꺼집니다.','JSON をコピーまたは貼り付けます。全ルールとストレージ設定を置換し、アップロードとリスナー復元を無効にします。','Copiez ou collez le JSON. Toutes les règles et le stockage seront remplacés, les envois et la restauration désactivés.','JSON kopieren oder einfügen. Alle Regeln und Speichereinstellungen werden ersetzt, Uploads und Listener-Wiederherstellung deaktiviert.'],
    exportJson:['Export JSON','导出 JSON','匯出 JSON','JSON 내보내기','JSON を出力','Exporter JSON','JSON exportieren'],
    importJson:['Preview import','预览导入','預覽匯入','가져오기 미리보기','インポートを確認','Aperçu de l’import','Import prüfen'],
    rollbackJson:['Preview rollback','预览回滚','預覽回復','복원 미리보기','復元を確認','Aperçu de la restauration','Wiederherstellung prüfen'],
    replaceAll:['Confirm replacement','确认替换','確認取代','교체 확인','置換を確定','Confirmer le remplacement','Ersetzen bestätigen'],
    overlaps:['Port or ID conflicts','端口或 ID 冲突','連接埠或 ID 衝突','포트 또는 ID 충돌','ポートまたは ID の競合','Conflits de port ou ID','Port- oder ID-Konflikte'],
    discarded:['Removed ports','移除端口','移除連接埠','제거된 포트','削除するポート','Ports supprimés','Entfernte Ports'],
    mustStop:['Stop all listeners first.','请先停止所有监听器。','請先停止所有監聽器。','먼저 모든 리스너를 중지하세요.','全リスナーを停止してください。','Arrêtez tous les écouteurs.','Zuerst alle Listener stoppen.'],
    transferFail:['Check the JSON or backup and preview again.','请检查 JSON 或备份后重新预览。','請檢查 JSON 或備份並重新預覽。','JSON 또는 백업을 확인하세요.','JSON またはバックアップを確認してください。','Vérifiez le JSON ou la sauvegarde.','JSON oder Sicherung prüfen und erneut versuchen.']
  });
  const by=id=>document.getElementById(id), area=document.querySelector('#transfer textarea'), output=by('impact');
  let plan=null, error=null;
  function paint(){
    const t=k=>messages[k][languages.indexOf(document.documentElement.lang)]??messages[k][0];
    by('apply-row').hidden=!plan;
    output.textContent=error?t(error):plan?[t(plan.op==='import'?'importJson':'rollbackJson'),`${t('overlaps')}: ${plan.conflicts.join(', ')||'—'}`,`${t('discarded')}: ${plan.removed.join(', ')||'—'}`,JSON.stringify(plan.target,null,2)].join('\n'):'';
  }
  function reset(){plan=error=null;paint();}
  async function run(op,confirmation=null){
    const controls=document.querySelectorAll('#transfer button,#transfer textarea');
    controls.forEach(el=>el.disabled=true);reset();
    try{
      const data=await native.invoke('config_transfer',{op,raw:op==='import'?area.value:null,confirmation});
      if(confirmation){location.reload();return;}
      if(op==='export'){area.value=JSON.stringify(data,null,2);}
      else plan={...data,op};
    }catch(e){error=e==='active'?'mustStop':'transferFail';}
    finally{controls.forEach(el=>el.disabled=false);paint();}
    if(op==='export'&&!error)area.select();
  }
  area.oninput=by('transfer-cancel').onclick=reset;
  for(const op of ['export','import','rollback'])by(op+'-json').onclick=()=>run(op);
  by('transfer-apply').onclick=()=>{if(plan?.token)run(plan.op,plan.token)};
  new MutationObserver(paint).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
})();
