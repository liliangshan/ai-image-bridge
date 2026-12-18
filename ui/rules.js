// Local forwarding rules and browser preview.
const rulesBox = document.querySelector('#rules');
Object.assign(messages, {
 conversion:['Image conversion','图片转换','圖片轉換','이미지 변환','画像変換','Conversion des images','Bildkonvertierung'],
 inherit:['Use global setting','继承全局设置','沿用全域設定','전역 설정 사용','全体設定を使用','Réglage global','Globale Einstellung'],
 convertOn:['On with consent','授权后开启','授權後啟用','승인 후 사용','承認後に有効','Avec autorisation','Mit Zustimmung'],
 convertOff:['Pass through','原文透传','原文轉發','원본 전달','そのまま転送','Sans conversion','Unverändert'],
 add:['Add rule','新增规则','新增規則','규칙 추가','ルール追加','Ajouter','Hinzufügen'],
 editRule:['Edit rule','编辑规则','編輯規則','규칙 편집','ルールを編集','Modifier la règle','Regel bearbeiten'],
 edit:['Edit','编辑','編輯','편집','編集','Modifier','Bearbeiten'],
 remove:['Delete','删除','刪除','삭제','削除','Supprimer','Löschen'],
 save:['Save','保存','儲存','저장','保存','Enregistrer','Speichern'],
 cancel:['Cancel','取消','取消','취소','キャンセル','Annuler','Abbrechen'],
 start:['Start','启动','啟動','시작','開始','Démarrer','Starten'],
 stop:['Stop','停止','停止','중지','停止','Arrêter','Stoppen'],
 running:['Running','运行中','執行中','실행 중','実行中','Actif','Aktiv'],
 idle:['Stopped','已停止','已停止','중지됨','停止中','Arrêté','Inaktiv'],
 name:['Name','名称','名稱','이름','名前','Nom','Name'],
 port:['Local port','本地端口','本機連接埠','로컬 포트','ローカルポート','Port local','Lokaler Port'],
 upstream:['Upstream Base URL','上游 Base URL','上游 Base URL','업스트림 URL','上流 URL','URL de base amont','Upstream-URL'],
 copy:['Copy','复制','複製','복사','コピー','Copier','Kopieren'],
 copied:['Copied','已复制','已複製','복사됨','コピー済み','Copié','Kopiert'],
 copyFailed:['Copy failed','复制失败','複製失敗','복사 실패','コピー失敗','Échec de copie','Kopieren fehlgeschlagen'],
 conflict:['Port already in use','端口已占用','連接埠已使用','포트 사용 중','ポート使用中','Port déjà utilisé','Port bereits belegt'],
 invalid:['Check name, port and HTTPS URL','请检查名称、端口及 HTTPS 地址','請檢查名稱、連接埠與 HTTPS 位址','이름, 포트 및 HTTPS URL 확인','名前、ポート、HTTPS URL を確認','Vérifiez le nom, le port et l’URL HTTPS','Name, Port und HTTPS-URL prüfen'],
 ruleError:['Rule update failed','规则更新失败','規則更新失敗','규칙 변경 실패','更新失敗','Échec de modification','Änderung fehlgeschlagen']
});
let rows = [], active = [];
let draft = null;
let writing = false;
let revision = 0;
const addRule = document.querySelector('#add-rule');
function node(parent, tag, text) {
 const el = document.createElement(tag);
 if (text !== undefined) el.textContent = text;
 parent.append(el);
 return el;
}
function action(parent,key,fn) {
 const el=node(parent,'button'); el.type='button'; translate(el,key);el.onclick=fn;return el;
}
async function command(op, old=null, rule=null) {
 if (native) return native.invoke('rules',{op,old,rule});
 const index=rows.findIndex(r=>r.port===old);
 if(op==='save') {
   if(rows.some(r=>r.port===rule.port && r.port!==old)) throw 'conflict';
   rule.id=rows[index]?.id??crypto.randomUUID();
   if(index<0) rows.push(rule); else rows[index]=rule;
   active=active.map(p=>p===old?rule.port:p);
 }
 if(op==='start') active.push(old);
 if(op==='stop'||op==='remove') active=active.filter(p=>p!==old);
 if(op==='remove') rows.splice(index,1);
 return [rows,active];
}
function updateLocks() {
 const locked = writing || !!draft;
 addRule.disabled = locked;
 document.querySelector('#refresh').disabled = writing;
 rulesBox.querySelectorAll('article > .actions button,article .rule-toggle').forEach(b => b.disabled = locked);
 draft?.querySelectorAll('button,input,select').forEach(el => el.disabled = writing);
}
function closeDraft() {
 const dialog=draft?.closest('dialog');
 dialog?.close();
 dialog?.remove();
 draft = null;
 updateLocks();
}
async function change(op,old,error,rule=null){
 if(writing)return;
 writing=true;
 ++revision;
 updateLocks();
 try {
   const snapshot=await command(op,old,rule);
   closeDraft();
   renderRules(snapshot);
 } catch(e) {
   translate(error,['conflict','invalid','retest'].includes(e)?e:'ruleError');
 } finally {
   writing=false;
   updateLocks();
 }
}
function editor(rule){
 if(draft||writing)return;
 ++revision;
 const dialog=node(rulesBox,'dialog');dialog.id='rule-dialog';
 dialog.setAttribute('aria-labelledby','rule-title');
 const form=node(dialog,'form');
 const title=node(form,'h2');title.id='rule-title';translate(title,rule?'editRule':'add');
 const fields=node(form,'div');fields.className='rule-fields';
 function cancel(){if(!writing){closeDraft();refresh()}}
 dialog.oncancel=e=>{e.preventDefault();cancel()};
 draft=form;
 updateLocks();
 let port=17890;while(rows.some(r=>r.port===port))port++;
 function input(key,value,type){const label=node(fields,'label');translate(node(label,'span'),key);const el=node(label,'input');el.type=type;el.required=true;el.value=value;el.name=key;return el;}
 const name=input('name',rule?.name??'','text');
 const local=input('port',rule?.port??port,'number');local.min=1;local.max=65535;
 const upstream=input('upstream',rule?.base_url??'','url');upstream.placeholder='https://api.example.com/v1';
 function choice(key,title,options){
   const label=node(fields,'label');translate(node(label,'span'),title);
   const select=node(label,'select');select.name=key;
   for(const [value,text] of Object.entries(options)){
     const option=node(select,'option');option.value=value;translate(option,text);
   }
   select.value=rule?.[key]??(!rule&&key==='conversion'?'on':'inherit');return select;
 }
 const conversion=choice('conversion','conversion',{inherit:'inherit',on:'convertOn',off:'convertOff'});
 const failure=choice('failure','policy',{inherit:'inherit',inline:'inline',stop:'abortRequest'});
 conversion.onchange=()=>{failure.parentElement.hidden=conversion.value==='off'};
 conversion.onchange();
 const error=node(form,'p');error.role='alert';
 const controls=node(form,'footer');controls.className='actions';
 action(controls,'cancel',cancel);
 const save=action(controls,'save',null);save.type='submit';

 form.onsubmit=async e=>{
 e.preventDefault();const base_url=upstream.value.trim();
 try {const u=new URL(base_url);if(!name.value.trim()||u.protocol!=='https:'||u.username||u.password||u.hash||['localhost','127.0.0.1','[::1]'].includes(u.hostname))throw Error();}
 catch {translate(error,'invalid');return;}
 save.disabled=true;await change('save',rule?.port??null,error,{name:name.value.trim(),port:local.valueAsNumber,base_url,conversion:conversion.value,failure:failure.value});save.disabled=false;
 };
 dialog.showModal();name.focus();
}
addRule.onclick=()=>editor(null);
async function loadRules(){
 if(writing)return;
 const request=++revision;
 try {
   const snapshot=await command('list');
   if(request!==revision)return;
   // Do not detach a focused editor, even when its parent rule is being refreshed.
   if(draft){showPorts(snapshot[1]);return;}
   renderRules(snapshot);
 } catch {
   if(request===revision)translate(statusText,'failed');
 }
}
function showPorts(ports){
 if(!ports.length){translate(statusText,'stopped');return;}
 delete statusText.dataset.i18n;
 statusText.textContent=ports.join(', ');
}
function snapshotMetrics(id){return snapshot.rules?.[id];}
function renderRules(snapshot){
 [rows,active]=snapshot;
 showPorts(active);
 rulesBox.replaceChildren();
 for(const r of rows){
 const card=node(rulesBox,'article');card.dataset.port=r.port;
 const bar=node(card,'div');bar.className='actions';node(bar,'strong',r.name);
 const live=active.includes(r.port);translate(node(bar,'small'),live?'running':'idle');
 const error=document.createElement('p');error.role='alert';
 const control=node(bar,'label');control.className='rule-conversion';
 const toggle=node(control,'input');toggle.type='checkbox';toggle.className='rule-toggle';toggle.setAttribute('role','switch');
 toggle.checked=r.conversion!=='off';translate(node(control,'span'),'conversion');
 toggle.onchange=async()=>{
   const conversion=toggle.checked?'on':'off';
   toggle.checked=r.conversion!=='off';
   await change('save',r.port,error,{...r,conversion});
   if(!toggle.isConnected)rulesBox.querySelector(`article[data-port="${r.port}"] .rule-toggle`)?.focus({preventScroll:true});
 };
 if(!live)action(bar,'start',()=>change('start',r.port,error));
 action(bar,'edit',()=>editor(r));
 action(bar,'remove',()=>change('remove',r.port,error));
 node(card,'p',r.base_url.split('?')[0]);
 if(r.conversion!=='off'){
   const policy=node(card,'p');
   translate(node(policy,'small'),'policy');node(policy,'small',': ');
   translate(node(policy,'small'),({inline:'inline',stop:'abortRequest'})[r.failure]??'inherit');
 }
 for(const [label,suffix] of [['Chat / Responses','/v1'],['Messages','']]){
 const address=`http://127.0.0.1:${r.port}${suffix}`;
 const row=node(card,'div');row.className='endpoint';const text=node(row,'div');node(text,'small',label);node(text,'code',address);
 const copy=action(row,'copy',async()=>{
 try{await navigator.clipboard.writeText(address);error.textContent='';delete error.dataset.i18n;translate(copy,'copied');setTimeout(()=>translate(copy,'copy'),1500)}
 catch{translate(error,'copyFailed')}
 });
 }
 const stats=node(card,'details');
 translate(node(stats,'summary'),'ruleStats');
 const values=node(stats,'p');values.dataset.ruleStats=r.id||String(r.port);
 values.textContent=describeMetrics(snapshotMetrics(values.dataset.ruleStats));
 card.append(error);
 }
 updateLocks();
}
