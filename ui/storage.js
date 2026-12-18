// Storage editor. Native commands own credentials and connection verification.
(() => {
const by = id => document.getElementById(id);
Object.assign(messages, {
 provider:['Provider','存储服务','儲存服務','공급자','サービス','Fournisseur','Anbieter'],
 bucket:['Bucket','存储桶','儲存桶','버킷','バケット','Compartiment','Bucket'],
 region:['Region','区域','區域','리전','リージョン','Région','Region'],
 prefix:['Key prefix','对象前缀','物件前綴','키 접두사','キー接頭辞','Préfixe','Schlüsselpräfix'],
 addressing:['Addressing style','寻址方式','定址方式','주소 지정','アドレス形式','Adressage','Adressierung'],
 ttl:['Link lifetime (min)','链接有效期（分钟）','連結有效期（分鐘）','링크 유효 시간(분)','リンク有効期間（分）','Validité du lien (min)','Linkgültigkeit (Min.)'],
 policy:['Upload failure','上传失败时','上傳失敗時','업로드 실패 시','アップロード失敗時','En cas d’échec','Bei Uploadfehler'],
 inline:['Send original','发送原始请求','傳送原始請求','원본 전송','元のリクエストを送信','Envoyer l’original','Original senden'],
 abortRequest:['Stop request','终止请求','停止請求','요청 중단','リクエストを中止','Arrêter la requête','Anfrage stoppen'],
 cleanup:['Auto-delete expired images','自动清理过期图片','自動清理過期圖片','만료된 이미지 자동 삭제','期限切れ画像を自動削除','Supprimer les images expirées','Abgelaufene Bilder automatisch löschen'],
 days:['Retention (days)','保留天数','保留天數','보관 일수','保持日数','Conservation (jours)','Aufbewahrung (Tage)'],
 uploadConsent:['Allow image uploads. Anyone with the link can view the image until it expires.','允许上传图片。链接有效期内，持有链接的人都能查看图片。','允許上傳圖片。連結到期前，持有者均可查看圖片。','이미지 업로드 허용. 링크 만료 전에는 누구나 볼 수 있습니다.','画像のアップロードを許可。有効期限まではリンクを持つ人が閲覧できます。','Autoriser les envois. Toute personne disposant du lien peut voir l’image avant expiration.','Uploads erlauben. Bis zum Ablauf kann jeder mit dem Link das Bild sehen.'],
 testCloud:['Test connection','测试连接','測試連線','연결 테스트','接続テスト','Tester','Verbindung testen'],
 probeHint:['Testing uploads a sample image and may incur charges.','测试会上传示例图片，可能产生费用。','測試會上傳範例圖片，可能產生費用。','테스트 이미지 업로드 시 비용이 발생할 수 있습니다.','テスト画像のアップロードには料金がかかる場合があります。','Le test envoie une image et peut être facturé.','Das Testbild kann Uploadkosten verursachen.'],
 testing:['Testing…','测试中…','測試中…','테스트 중…','テスト中…','Test en cours…','Test läuft…'],
 tested:['Test passed. Save to apply.','测试通过，请保存。','測試通過，請儲存。','테스트 통과. 저장하세요.','テスト成功。保存してください。','Test réussi. Enregistrez.','Test erfolgreich. Bitte speichern.'],
 retest:['Test again before saving.','请重新测试后保存。','請重新測試後儲存。','저장 전 다시 테스트하세요.','保存前に再テストしてください。','Refaites le test avant d’enregistrer.','Vor dem Speichern erneut testen.'],
 timedOut:['Test timed out.','测试超时。','測試逾時。','시간 초과','タイムアウト','Délai dépassé.','Zeitüberschreitung.'],
 cancelled:['Test cancelled.','测试已取消。','測試已取消。','테스트 취소됨','キャンセルしました。','Test annulé.','Test abgebrochen.'],
 cloudError:['Check storage settings and retry.','请检查存储配置后重试。','請檢查儲存設定後重試。','저장소 설정을 확인하세요.','ストレージ設定を確認してください。','Vérifiez la configuration du stockage.','Speichereinstellungen prüfen.'],
 enabled:['Enabled','已启用','已啟用','사용 중','有効','Activé','Aktiv'],
 mockHint:['Preview only. Use dummy keys. No upload.','仅模拟测试，请用虚拟密钥，不会上传。','僅模擬測試，請用虛擬金鑰，不會上傳。','미리보기입니다. 테스트 키만 사용하세요.','プレビューです。ダミーキーを使用してください。','Simulation sans envoi. Utilisez des clés fictives.','Simulation ohne Upload. Nur Testschlüssel verwenden.']
});
const dialog=by('cloud-dialog'), form=by('cloud-form'), fields=by('cloud-fields');
const save=by('cloud-save'), test=by('cloud-test'), cancel=by('cloud-cancel'), toggle=by('storage-enabled');
const feedback=key=>translate(by('cloud-feedback'),key);
Object.assign(messages,{
 credentials:['Credentials','凭据','憑證','자격 증명','認証情報','Identifiants','Zugangsdaten'],
 keepKeys:['Keep saved credentials','保留已存凭据','保留已存憑證','저장된 자격 증명 유지','保存済みの認証情報を保持','Conserver les identifiants','Zugangsdaten behalten'],
 replaceKeys:['Enter new credentials','更换凭据','更換憑證','새 자격 증명 입력','新しい認証情報を入力','Saisir de nouveaux identifiants','Zugangsdaten ersetzen'],
 clearKeys:['Clear credentials','清除凭据','清除憑證','자격 증명 삭제','認証情報を削除','Effacer les identifiants','Zugangsdaten löschen'],
 clearWarning:['Saving removes the saved keys and disables uploads.','保存后将清除已存凭据并停用上传。','儲存後將清除憑證並停用上傳。','저장하면 키가 삭제되고 업로드가 중지됩니다.','保存すると認証情報が削除され、アップロードが停止します。','Enregistrer efface les clés et désactive les envois.','Speichern löscht die Schlüssel und deaktiviert Uploads.'],
 targetChanged:['Enter new keys for this destination.','目标已更改，请输入新凭据。','目標已變更，請輸入新憑證。','새 대상의 키를 입력하세요.','変更した接続先のキーを入力してください。','Saisissez les clés de cette destination.','Neue Zugangsdaten für dieses Ziel eingeben.']
});
Object.assign(messages,{
 probeRisk:['A sample may remain under _probe/ if deletion fails.','删除失败时，示例图片可能留在 _probe/ 下。','刪除失敗時，範例圖片可能留在 _probe/ 下。','삭제 실패 시 _probe/에 이미지가 남을 수 있습니다.','削除できない場合は _probe/ に画像が残ります。','En cas d’échec de suppression, l’image peut rester dans _probe/.','Bei fehlgeschlagener Löschung bleibt das Testbild eventuell unter _probe/.'],
 probeWarning:['The probe may remain. Save without cleanup.','探针可能残留，可在关闭清理时保存。','探針可能殘留，可在關閉清理時儲存。','테스트 파일이 남을 수 있습니다. 정리 없이 저장하세요.','テスト画像が残る場合があります。自動削除なしで保存できます。','Image potentiellement conservée. Enregistrez sans nettoyage.','Testbild eventuell noch vorhanden. Ohne Bereinigung speichern.'],
 cleanupDenied:['Turn off cleanup and retest.','请关闭自动清理后重新测试。','請關閉自動清理後重新測試。','자동 정리를 끄고 다시 테스트하세요.','自動削除を無効にして再テストしてください。','Désactivez le nettoyage et refaites le test.','Bereinigung deaktivieren und erneut testen.'],
 Passed:['Passed','通过','通過','성공','成功','Réussi','Erfolgreich'],Denied:['Denied','拒绝','拒絕','거부','拒否','Refusé','Verweigert'],Failed:['Failed','失败','失敗','실패','失敗','Échec','Fehler'],Skipped:['Not tested','未测试','未測試','미검사','未確認','Non testé','Nicht geprüft'],Timeout:['Timeout','超时','逾時','시간 초과','タイムアウト','Délai dépassé','Zeitüberschreitung'],Cancelled:messages.cancelled
});
const capabilities=node(form,'p');capabilities.id='cloud-capabilities';capabilities.hidden=true;
by('cloud-feedback').before(capabilities);
function displayChecks(report){
 capabilities.replaceChildren();capabilities.hidden=false;
 for(const method of ['put','get','head','delete']){
   const item=node(capabilities,'span',method.toUpperCase()+': ');
   translate(node(item,'span'),report[method]||'Skipped');
 }
}
const controls={};
function field(key,title,attrs={},options=null){
 const label=node(fields,'label');
 const span=node(label,'span');
 if(messages[title]) span.dataset.i18n=title; else span.textContent=title;
 const el=node(label,options?'select':'input');
 Object.assign(el,{id:'cloud-'+key,name:key,required:true},attrs);
 if(options) for(const [value,text] of Object.entries(options)){
   const option=node(el,'option',text);option.value=value;
   if(messages[text])option.dataset.i18n=text;
 }
 controls[key]=el;return el;
}
field('name','name',{maxLength:64});
const kind=field('kind','provider',{}, {'aws-s3':'AWS S3','s3-compatible':'S3-compatible','tencent-cos':'Tencent COS','aliyun-oss':'Alibaba Cloud OSS'});
const hint=node(fields,'p');hint.className='full';hint.dataset.i18n=native?'probeHint':'mockHint';
const risk=node(fields,'p');risk.className='full';risk.dataset.i18n='probeRisk';
const bucket=field('bucket','bucket',{minLength:3,maxLength:63});
const region=field('region','region',{maxLength:63,pattern:'[a-z0-9][a-z0-9\\-]*'});
const endpoint=field('endpoint','Endpoint',{type:'url',placeholder:'https://storage.example.com',pattern:'https://.+'});
endpoint.parentElement.className='full';
const style=field('addressingStyle','addressing',{}, {'virtual-hosted':'Virtual hosted','path-style':'Path style'});
field('prefix','prefix',{maxLength:256});
field('signedUrlTtlMinutes','ttl',{type:'number',min:10,max:1440});
field('onFailure','policy',{}, {inline:'inline',stop:'abortRequest'});
const mode=field('credentials','credentials',{}, {keep:'keepKeys',replace:'replaceKeys',clear:'clearKeys'});
mode.parentElement.className='full';
const access=field('access','AccessKeyId',{type:'password',autocomplete:'new-password',maxLength:256});
const secret=field('secret','SecretAccessKey',{type:'password',autocomplete:'new-password',maxLength:1024});
const cleanup=field('cleanup','cleanup',{type:'checkbox',required:false});
const days=field('days','days',{type:'number',min:1,max:365});
function show(control,on){control.disabled=!on;control.parentElement.hidden=!on;}
const targetFields=['kind','region','bucket','prefix','endpoint','addressingStyle'];
function conditional(){
 const cos=kind.value==='tencent-cos',oss=kind.value==='aliyun-oss',custom=kind.value==='s3-compatible';
 show(endpoint,custom);show(style,custom);show(days,cleanup.checked);
 if(!custom)endpoint.value='';
 const same=saved?.hasCredentials && targetFields.every(k=>!controls[k].disabled ? controls[k].value===(saved[k]??'') : !saved[k]);
 mode.options[0].disabled=!same||!!saved?.requiresRetest;
 mode.options[2].disabled=!saved?.hasCredentials;
 if(mode.value==='keep' && mode.options[0].disabled){mode.value='replace';clearKeys();feedback('targetChanged');}
 const clearing=mode.value==='clear';
 save.formNoValidate=clearing;
 show(access,mode.value==='replace');show(secret,mode.value==='replace');
 test.disabled=clearing;save.disabled=!clearing;
 if(clearing)feedback('clearWarning');
 region.placeholder=cos?'ap-guangzhou':oss?'oss-cn-hangzhou':'us-east-1';
 bucket.placeholder=cos?'images-1234567890':'images';
 access.previousElementSibling.textContent=cos?'SecretId':'AccessKeyId';
 secret.previousElementSibling.textContent = cos ? 'SecretKey' : oss ? 'AccessKey' + 'Secret' : 'SecretAccessKey';
}
let saved=null, ticket=0, busy=false, expiry;
function clearKeys(){access.value='';secret.value='';}
function invalidate(){capabilities.hidden=true;clearTimeout(expiry);save.disabled=true;ticket++;}
function render(){
 toggle.disabled=!saved?.hasCredentials||!!saved.requiresRetest;toggle.checked=!!saved?.enabled;
 translate(by('storage-state'),toggle.checked?'enabled':'disabled');
 if(saved){const desc=by('storage-description');delete desc.dataset.i18n;desc.textContent=[saved.name,saved.bucket,saved.region,saved.endpoint].filter(Boolean).join(' · ');}
}
function profile(){
 const {access,secret,cleanup,days,credentials,...p}=Object.fromEntries(new FormData(form));
 p.signedUrlTtlMinutes=Number(p.signedUrlTtlMinutes);p.enabled=false;
 return {profile:p,retentionDays:cleanup?Number(days):null};
}
by('storage-edit').onclick=()=>{
 invalidate();form.reset();clearKeys();mode.value=saved?.hasCredentials&&!saved.requiresRetest?'keep':'replace';
 const defaults={prefix:'llsoai/images/',signedUrlTtlMinutes:60,days:saved?.retentionDays??7};
 for(const [key,value] of Object.entries({...defaults,...saved}))if(controls[key] && !['secret','access','cleanup'].includes(key))controls[key].value=value??'';
 cleanup.checked=!!saved?.retentionDays;conditional();feedback(saved?'retest':hint.dataset.i18n);dialog.showModal();fields.parentElement.scrollTop=0;
};
fields.oninput=e=>{
 if(!save.disabled)feedback('retest');invalidate();
 if(e.target===mode||targetFields.includes(e.target.name)){clearKeys();feedback('retest');}
 if(e.target===kind){clearKeys();region.value='';bucket.value='';}
 conditional();
};
function loading(on){busy=on;fields.disabled=on;test.disabled=on||mode.value==='clear';}
function cancelProbe(){
 invalidate();loading(false);feedback('cancelled');
 if(native)native.invoke('storage_cancel').catch(()=>{});
}
cancel.onclick=()=>busy?cancelProbe():dialog.close();
dialog.oncancel=e=>{if(busy){e.preventDefault();cancelProbe();}};
dialog.onclose=()=>{invalidate();clearKeys();};
async function probe(payload){
 if(native)return native.invoke('storage_test',payload);
 await new Promise(resolve=>setTimeout(resolve,350));
 if(payload.profile.bucket==='timeout')throw 'Timeout';
 const denied=payload.profile.bucket==='readonly-delete';
 const failed=payload.profile.bucket==='failure';
 return {put:'Passed',get:failed?'Denied':'Passed',head:'Passed',delete:denied?'Denied':'Passed',retained:denied,allowed:!failed&&(!denied||!payload.retentionDays)};
}
test.onclick=async()=>{
 if(!form.reportValidity())return;
 const data=profile();
 if((kind.value==='tencent-cos'&&!/^[a-z0-9-]+-\d+$/.test(bucket.value)) || (kind.value==='aliyun-oss'&&(!region.value.startsWith('oss-')||region.value.endsWith('-internal')||bucket.value.includes('.'))))return feedback('cloudError');
 invalidate();const id=ticket;loading(true);feedback('testing');
 try{
 const request={...data,credentialMode:mode.value,revision:saved?.revision??null};
 if(mode.value==='replace')request.credentials={access_key:access.value,secret_key:secret.value};
 const report=await probe(request);
 if(ticket!==id)return;
 displayChecks(report);
 if(!report.allowed){
   if(Object.values(report).includes('Timeout'))return feedback('timedOut');
   return feedback(report.delete==='Denied'&&cleanup.checked?'cleanupDenied':'cloudError');
 }
 feedback(report.retained?'probeWarning':'tested');save.disabled=false;
 expiry=setTimeout(()=>{invalidate();feedback('retest')},300000);
 }catch(e){if(ticket===id)feedback(e==='Timeout'?'timedOut':'cloudError');}
 finally{if(ticket===id)loading(false);}
};
// Never infer committed state from an IPC result: publication can precede a sync error.
const edit=by('storage-edit');
const result=by('storage-result');
async function syncStorage(command,args){
 edit.disabled=toggle.disabled=true;
 let failed=false;
 try {
   if(command) await native.invoke(command,args);
 } catch(e) {failed=e==='retest'?'retest':true;}
 try {
   saved=await native.invoke('storage_state');
   toggle.indeterminate=false;
   render();
 } catch {
   toggle.disabled=true;
   toggle.indeterminate=true;
   translate(by('storage-state'),'cloudError');
   failed=true;
 } finally {edit.disabled=false;}
 if(failed){translate(result,failed==='retest'?'retest':'cloudError');return false;}
 if(saved?.requiresRetest){translate(result,'retest');return false;}
 delete result.dataset.i18n;result.textContent='';return true;
}
form.onsubmit=async e=>{
 e.preventDefault();if(save.disabled||busy)return;
 const clearing=mode.value==='clear';
 const data=profile();invalidate();loading(true);cancel.disabled=true;
 try{
   if(native){
     const ok=clearing?await syncStorage('storage_clear',{revision:saved.revision}):await syncStorage('storage_save');
     if(!ok){feedback('cloudError');return;}
   }else{
     saved=clearing?{...saved,enabled:false,hasCredentials:false}:{...data.profile,retentionDays:data.retentionDays,hasCredentials:true};render();
   }
   clearKeys();dialog.close();
 }finally{loading(false);cancel.disabled=false;}
};
toggle.onchange=async()=>{
 const enabled=toggle.checked;
 if(!native){saved.enabled=enabled;render();return;}
 toggle.checked=!!saved?.enabled;
 await syncStorage('storage_enable',{enabled});
};
Object.assign(messages,{
 lastScan:['Last check','最近检查','最近檢查','마지막 확인','前回の確認','Dernière vérification','Letzte Prüfung'],
 nextScan:['Next check','下次检查','下次檢查','다음 확인','次回の確認','Prochaine vérification','Nächste Prüfung'],
 removedCount:['Removed','已清理','已清理','삭제됨','削除済み','Supprimés','Entfernt'],
 cleanupRetry:['Cleanup failed. Retrying automatically.','清理失败，将自动重试。','清理失敗，將自動重試。','정리 실패. 자동으로 다시 시도합니다.','削除に失敗しました。自動で再試行します。','Échec du nettoyage. Nouvel essai automatique.','Bereinigung fehlgeschlagen. Automatischer Neuversuch.']
});
const summary=node(by('storage'),'p');
summary.id='cleanup-status';summary.hidden=true;
let pendingStatus=false;
async function updateCleanup(){
 const profile=saved;
 summary.hidden=!profile?.enabled || !profile.retentionDays;
 if(summary.hidden||pendingStatus)return;
 pendingStatus=true;
 try{
   const status=native?await native.invoke('cleanup_status'):null;
   if(profile!==saved)return;
   const lang=document.documentElement.lang;
   const text=k=>messages[k][languages.indexOf(lang)]??messages[k][0];
   const when=t=>t?new Date(t*1000).toLocaleString(lang):'—';
   summary.textContent=[`${text('lastScan')}: ${when(status?.last)}`,`${text('nextScan')}: ${when(status?.next)}`,`${text('removedCount')}: ${status?.removed??0}`,status?.failed?text('cleanupRetry'):''].filter(Boolean).join(' · ');
 }catch{summary.textContent=messages.cloudError[languages.indexOf(document.documentElement.lang)]??messages.cloudError[0];}
 finally{pendingStatus=false;}
}
new MutationObserver(updateCleanup).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
if(native){syncStorage();setInterval(updateCleanup,5000);}
})();
