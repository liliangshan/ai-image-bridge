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
  Object.assign(messages,{
    localHint:['The recipient saves a public key. Select it to encrypt rules and storage credentials. Import replaces settings; test storage before enabling.','接收方先保存公钥。发送方选择该公钥，加密规则和存储凭据。导入将替换原配置，存储需重新测试后启用。','接收方先儲存公鑰。選取公鑰加密規則與儲存憑證。匯入會取代設定，請重新測試。','받는 사람이 공개 키를 저장합니다. 해당 키로 규칙과 자격 증명을 암호화하세요. 가져온 후 다시 테스트하세요.','受信者の公開鍵でルールと認証情報を暗号化します。設定の置換後は再テストしてください。','Utilisez la clé publique du destinataire pour chiffrer règles et identifiants. Après remplacement, testez à nouveau.','Regeln und Zugangsdaten mit dem öffentlichen Empfängerschlüssel verschlüsseln. Nach dem Ersetzen erneut testen.'],
    myKey:['Save my public key','保存我的公钥','儲存我的公鑰','공개 키 저장','公開鍵を保存','Enregistrer ma clé publique','Öffentlichen Schlüssel speichern'],
    sendFile:['Encrypt and export','加密导出','加密匯出','암호화 내보내기','暗号化して出力','Exporter et chiffrer','Verschlüsselt exportieren'],
    getFile:['Import file','选择文件导入','匯入檔案','파일 가져오기','ファイルを読み込む','Importer un fichier','Datei importieren'],
    checkKey:['Verify this public key with the recipient first.','请先与接收方核对上方公钥。','請先核對接收方公鑰。','수신자 공개 키를 확인하세요.','受信者の公開鍵を確認してください。','Vérifiez la clé avec le destinataire.','Schlüssel mit dem Empfänger abgleichen.'],
    savedLocal:['Saved in Downloads','已保存到下载目录','已儲存至下載資料夾','다운로드에 저장됨','ダウンロードに保存','Dossier Téléchargements','Im Downloadordner gespeichert'],
    localFail:['Check the file, recipient and export permissions.','请检查文件、接收设备和导出权限。','請檢查檔案、接收裝置和匯出權限。','파일 및 권한 확인','ファイルと権限を確認してください。','Vérifiez le fichier et les autorisations.','Datei und Berechtigungen prüfen.']
  });
  const by=id=>document.getElementById(id), output=by('impact');
  let plan, error, key, file, saved, busy=false;
  function paint(){
    const t=k=>messages[k][languages.indexOf(document.documentElement.lang)]??messages[k][0];
    by('apply-row').hidden=!plan;
    by('recipient-key').textContent=key||'';
    by('confirm-share').hidden=!key;
    output.textContent=busy?'…':error?t(error):saved?`${t('savedLocal')}: ${saved}`:plan?[t(plan.op==='import'?'importJson':'rollbackJson'),`${t('overlaps')}: ${plan.conflicts.join(', ')||'—'}`,`${t('discarded')}: ${plan.removed.join(', ')||'—'}`,JSON.stringify(plan.target,null,2)].join('\n'):'';
    document.querySelectorAll('#transfer button').forEach(b=>b.disabled=busy);
  }
  function reset(){plan=error=key=file=saved=null;paint();}
  async function run(op,confirmation=null){
    if(busy)return;
    const raw=op==='import'?file:op==='export'?key:null;
    busy=true;reset();
    try{
      const data=await native.invoke('config_transfer',{op,raw,confirmation});
      if(confirmation){location.reload();return;}
      if(op==='export'||op==='recipient')saved=data;
      else {file=raw;plan={...data,op};}
    }catch(e){error=e==='active'?'mustStop':'localFail';}
    finally{busy=false;paint();}
  }
  for(const [button,id,pub] of [['export-json','pick-key',true],['import-json','pick-pack',false]]){
    const input=by(id);
    by(button).onclick=()=>{reset();input.value='';input.click()};
    input.onchange=async()=>{
      const selected=input.files[0];if(!selected||busy)return;
      busy=true;paint();
      try{
        if(selected.size>(pub?128:2097152))throw Error();
        const text=(await selected.text()).trim();
        if(pub){if(!/^[A-Za-z0-9+/]{43}=$/.test(text))throw Error();key=text;}
        else {if(!text.startsWith('AIB1:'))throw Error();file=text;}
      }catch{error='localFail';}finally{busy=false;paint()}
      if(file)await run('import');
    };
  }
  by('recipient').onclick=()=>run('recipient');by('seal').onclick=()=>run('export');
  by('rollback-json').onclick=()=>run('rollback');by('transfer-cancel').onclick=reset;
  by('transfer-apply').onclick=()=>{if(plan?.token)run(plan.op,plan.token)};
  new MutationObserver(paint).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
})();
