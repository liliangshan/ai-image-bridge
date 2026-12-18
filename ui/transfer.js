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
    badRecipient:['Select a valid .aibpub file from the recipient.','请选择接收方生成的有效 .aibpub 公钥文件。','請選擇接收方產生的有效 .aibpub 公鑰檔案。','수신자의 .aibpub 파일을 선택하세요.','受信者の .aibpub ファイルを選択してください。','Sélectionnez une clé .aibpub valide.','Gültige .aibpub-Datei auswählen.'],
    noReshare:['Imported credentials cannot be exported again. Use the original device.','导入的凭据不能再次导出，请在最初配置密钥的设备上导出。','匯入的憑證不能再次匯出，請使用原始裝置。','가져온 자격 증명은 원래 기기에서 내보내세요.','インポートした認証情報は元の端末で出力してください。','Exportez depuis l’appareil d’origine.','Importierte Zugangsdaten nur vom Ursprungsgerät exportieren.'],
    noStorageKeys:['Save storage credentials before exporting.','存储配置缺少密钥，请先在图片存储中填写、测试并保存。','請先填寫、測試並儲存金鑰。','저장소 키를 먼저 저장하세요.','先にストレージの認証情報を保存してください。','Enregistrez les identifiants de stockage.','Zuerst Zugangsdaten speichern.'],
    downloadWrite:['Cannot save to Downloads. Check permissions and disk space.','无法写入下载目录，请检查应用的下载文件夹权限和剩余空间。','無法寫入下載目錄，請檢查權限和空間。','다운로드 폴더 권한과 공간을 확인하세요.','ダウンロード先の権限と空き容量を確認してください。','Vérifiez les droits et l’espace dans Téléchargements.','Berechtigungen und Platz im Downloadordner prüfen.'],
    profileRead:['Cannot open local settings. Check the system keychain.','无法读取本地配置，请检查系统钥匙串是否已解锁。','請檢查系統鑰匙圈是否已解鎖。','키체인을 확인하세요.','キーチェーンを確認してください。','Vérifiez le trousseau système.','Schlüsselbund prüfen.'],
    invalidProfile:['Check saved rules and storage settings.','请检查已保存的转发规则和存储配置。','請檢查轉發規則與儲存設定。','규칙과 저장소 설정을 확인하세요.','ルールとストレージ設定を確認してください。','Vérifiez les règles et le stockage.','Regeln und Speicher prüfen.'],
    sealFailed:['Could not encrypt the configuration.','配置加密失败，未生成文件。','設定加密失敗。','설정 암호화 실패','暗号化できませんでした。','Échec du chiffrement.','Verschlüsselung fehlgeschlagen.'],
    localHint:['The recipient saves a public key. Select it to encrypt rules and storage credentials. Import replaces settings; test storage before enabling.','接收方先保存公钥。发送方选择该公钥，加密规则和存储凭据。导入将替换原配置，存储需重新测试后启用。','接收方先儲存公鑰。選取公鑰加密規則與儲存憑證。匯入會取代設定，請重新測試。','받는 사람이 공개 키를 저장합니다. 해당 키로 규칙과 자격 증명을 암호화하세요. 가져온 후 다시 테스트하세요.','受信者の公開鍵でルールと認証情報を暗号化します。設定の置換後は再テストしてください。','Utilisez la clé publique du destinataire pour chiffrer règles et identifiants. Après remplacement, testez à nouveau.','Regeln und Zugangsdaten mit dem öffentlichen Empfängerschlüssel verschlüsseln. Nach dem Ersetzen erneut testen.'],
    myKey:['Save my public key','保存我的公钥','儲存我的公鑰','공개 키 저장','公開鍵を保存','Enregistrer ma clé publique','Öffentlichen Schlüssel speichern'],
    sendFile:['Encrypt and export','加密导出','加密匯出','암호화 내보내기','暗号化して出力','Exporter et chiffrer','Verschlüsselt exportieren'],
    getFile:['Import file','选择文件导入','匯入檔案','파일 가져오기','ファイルを読み込む','Importer un fichier','Datei importieren'],
    checkKey:['Verify this public key with the recipient first.','请先与接收方核对上方公钥。','請先核對接收方公鑰。','수신자 공개 키를 확인하세요.','受信者の公開鍵を確認してください。','Vérifiez la clé avec le destinataire.','Schlüssel mit dem Empfänger abgleichen.'],
    savedLocal:['Saved in Downloads','已保存到下载目录','已儲存至下載資料夾','다운로드에 저장됨','ダウンロードに保存','Dossier Téléchargements','Im Downloadordner gespeichert'],
    localFail:['Check the file, recipient and export permissions.','请检查文件、接收设备和导出权限。','請檢查檔案、接收裝置和匯出權限。','파일 및 권한 확인','ファイルと権限を確認してください。','Vérifiez le fichier et les autorisations.','Datei und Berechtigungen prüfen.']
  });
  Object.assign(messages,{
    dropHint:['Drop one .aib file anywhere in this window.','可将单个 .aib 文件拖入应用窗口。','可將單一 .aib 檔案拖入視窗。','창에 .aib 파일 하나를 놓으세요.','.aib ファイルを1つドロップできます。','Déposez un fichier .aib dans la fenêtre.','Eine .aib-Datei ins Fenster ziehen.'],
    importAsk:['Import configuration?','是否导入配置？','是否匯入設定？','설정을 가져올까요?','設定を読み込みますか？','Importer la configuration ?','Konfiguration importieren?'],
    importWarn:['Check the sender and destinations. This replaces all rules and storage settings. Uploads and listener restoration will be off.','请核对来源和目标地址。导入会替换全部规则和存储配置，并关闭上传和监听恢复。','請確認來源與目標。匯入會取代所有規則與儲存設定，並停用上傳和監聽還原。','출처와 대상을 확인하세요. 규칙과 저장소 설정을 교체하고 업로드 및 리스너 복원을 끕니다.','送信元と接続先を確認してください。全ルールとストレージ設定を置換し、アップロードとリスナー復元を停止します。','Vérifiez la source et les destinations. Les règles et le stockage seront remplacés, les envois et la restauration désactivés.','Quelle und Ziele prüfen. Alle Regeln und Speichereinstellungen werden ersetzt. Uploads und Listener-Wiederherstellung werden deaktiviert.'],
    decryptFailed:['Decryption failed','解密失败','解密失敗','복호화 실패','復号に失敗しました','Échec du déchiffrement','Entschlüsselung fehlgeschlagen'],
    wrongDevice:['The file may be damaged or encrypted for another device.','文件可能已损坏，或不是用这台设备的公钥加密的。','檔案可能已損毀或並非使用本機公鑰加密。','파일이 손상되었거나 다른 기기용입니다.','ファイルが壊れているか、別の端末用です。','Fichier endommagé ou destiné à un autre appareil.','Die Datei ist beschädigt oder für ein anderes Gerät verschlüsselt.'],
    invalidDrop:['Choose one readable .aib file up to 2 MB.','请选择一个可读取且不超过 2 MB 的 .aib 文件。','請選擇一個可讀取且不超過 2 MB 的 .aib 檔案。','2MB 이하의 .aib 파일 하나를 선택하세요.','2 MB 以下の .aib ファイルを1つ選択してください。','Choisissez un seul fichier .aib lisible de 2 Mo maximum.','Eine lesbare .aib-Datei mit maximal 2 MB auswählen.'],
    dismiss:['Close','关闭','關閉','닫기','閉じる','Fermer','Schließen']
  });
  const by=id=>document.getElementById(id), output=by('impact');
  const dialog=by('import-dialog'),confirm=by('import-confirm'),dismiss=by('import-dismiss');
  let plan, error, key, file, saved, busy=false;
  function showImport(){
    translate(by('import-title'),error==='decryptFailed'?'decryptFailed':error?'getFile':'importAsk');
    translate(by('import-message'),error==='decryptFailed'?'wrongDevice':error||'importWarn');
    translate(dismiss,error?'dismiss':'cancel');
    const t=k=>messages[k][languages.indexOf(document.documentElement.lang)]??messages[k][0];
    const storage=plan?.target?.storage;
    by('import-preview').textContent=plan?[
      `${t('forward')} · ${plan.target.listeners.length}`,
      ...plan.target.listeners.map(r=>`${r.port} → ${r.base_url}`),
      '',`${t('storage')}: ${storage?[storage.kind,storage.endpoint,storage.region,storage.bucket,storage.prefix].filter(Boolean).join(' · '):'—'}`,
      `${t('overlaps')}: ${plan.conflicts.join(', ')||'—'}`,
      `${t('discarded')}: ${plan.removed.join(', ')||'—'}`
    ].join('\n'):'';
    confirm.hidden=!plan?.token;
    if(!dialog.open)dialog.showModal();
    dismiss.focus();
  }
  dismiss.onclick=()=>dialog.close();
  dialog.oncancel=e=>{if(busy)e.preventDefault()};
  dialog.onclose=()=>{
    reset();by('pick-pack').value='';
    for(const id of ['import-preview','import-message','import-title']){
      by(id).textContent='';delete by(id).dataset.i18n;
    }
  };
  confirm.onclick=()=>{if(plan?.op==='import'&&plan.token)run('import',plan.token)};
  function paint(){
    const t=k=>messages[k][languages.indexOf(document.documentElement.lang)]??messages[k][0];
    by('apply-row').hidden=plan?.op!=='rollback';
    confirm.disabled=dismiss.disabled=busy;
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
    }catch(e){
      const known=['badRecipient','noReshare','noStorageKeys','downloadWrite','profileRead','invalidProfile','sealFailed','retest','decryptFailed'];
      error=e==='active'?'mustStop':known.includes(e)?e:'localFail';
      if(op==='export'&&error==='downloadWrite')key=raw;
    }
    finally{busy=false;paint();if(op==='import'&&(!confirmation||error))showImport();}
  }
  async function readFile(files,pub=false){
    if(busy||dialog.open||!files.length)return;
    busy=true;reset();
    try{
      const selected=files[0];
      if(files.length!==1||selected.size>(pub?128:2097152)||(!pub&&!/\.aib$/i.test(selected.name)))throw Error();
      const text=(await selected.text()).trim();
      if(pub){if(!/^[A-Za-z0-9+/]{43}=$/.test(text))throw Error();key=text;}
      else if(!text.startsWith('AIB1:'))error='decryptFailed';
      else file=text;
    }catch{error=pub?'badRecipient':'invalidDrop';}finally{busy=false;paint()}
    if(file)await run('import');else if(!pub)showImport();
  }
  for(const [button,id,pub] of [['export-json','pick-key',true],['import-json','pick-pack',false]]){
    const input=by(id);
    by(button).onclick=()=>{reset();input.value='';input.click()};
    input.onchange=()=>readFile(input.files,pub);
  }
  window.addEventListener('dragover',e=>{
    if(e.dataTransfer?.types.includes('Files')){e.preventDefault();e.dataTransfer.dropEffect='copy'}
  });
  window.addEventListener('drop',e=>{
    if(!e.dataTransfer?.types.includes('Files'))return;
    e.preventDefault();
    if(document.querySelector('main').hidden||document.querySelector('dialog[open]'))return;
    readFile(e.dataTransfer.files);
  });
  by('recipient').onclick=()=>run('recipient');by('seal').onclick=()=>run('export');
  by('rollback-json').onclick=()=>run('rollback');by('transfer-cancel').onclick=reset;
  by('transfer-apply').onclick=()=>{if(plan?.token)run(plan.op,plan.token)};
  new MutationObserver(paint).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
})();
