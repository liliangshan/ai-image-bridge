const languages = ['en','zh-cn','zh-tw','ko','ja','fr','de'];
const messages = {
  language: ['Language','语言','語言','언어','言語','Langue','Sprache'],
  auto: ['Follow system','跟随系统','跟隨系統','시스템 언어 사용','システムに従う','Langue du système','Systemsprache'],
  desktop: ['Desktop','桌面版','桌面版','데스크톱','デスクトップ','Bureau','Desktop'],
  preview: ['Browser preview','浏览器预览','瀏覽器預覽','브라우저 미리보기','ブラウザープレビュー','Aperçu web','Browservorschau'],
  forward: ['Local forwarding','本地转发','本機轉發','로컬 전달','ローカル転送','Transfert local','Lokale Weiterleitung'],
  refresh: ['Refresh','刷新','重新整理','새로 고침','更新','Actualiser','Aktualisieren'],
  checking: ['Checking listeners…','正在检查监听状态…','正在檢查監聽狀態…','확인 중…','確認中…','Vérification…','Status wird geprüft…'],
  stopped: ['Stopped · No active listeners','已停止 · 未监听任何端口','已停止 · 未監聽任何連接埠','중지됨 · 수신 포트 없음','停止中 · 待受ポートなし','Arrêté · Aucun port en écoute','Gestoppt · Keine aktiven Ports'],
  failed: ['Could not read listener status.','无法读取监听状态。','無法讀取監聽狀態。','상태를 읽을 수 없습니다.','状態を取得できません。','État indisponible.','Status nicht verfügbar.'],
  details: ['Connection details','连接详情','連線詳情','연결 정보','接続情報','Détails de connexion','Verbindungsdetails'],
  address: ['Local address: 127.0.0.1 · This device only','本地地址：127.0.0.1 · 仅限本机','本機位址：127.0.0.1 · 僅限本機','로컬 주소: 127.0.0.1 · 이 기기만','ローカルアドレス：127.0.0.1 · この端末のみ','Adresse locale : 127.0.0.1 · Cet appareil uniquement','Lokale Adresse: 127.0.0.1 · Nur dieses Gerät'],
  storage: ['Image storage','图片存储','圖片儲存','이미지 저장소','画像ストレージ','Stockage des images','Bildspeicher'],
  disabled: ['Disabled','未启用','未啟用','사용 안 함','無効','Désactivé','Deaktiviert'],
  empty: ['No storage configured. Images stay in the original request.','未配置存储，图片保留在原始请求中。','未設定儲存空間，圖片保留在原始請求中。','저장소가 설정되지 않아 이미지가 원래 요청에 유지됩니다.','ストレージ未設定のため、画像は元のリクエストに残ります。','Aucun stockage configuré. Les images restent dans la requête initiale.','Kein Speicher eingerichtet. Bilder bleiben in der ursprünglichen Anfrage.'],
  error: ['Language settings unavailable.','无法读写语言设置。','無法讀寫語言設定。','언어 설정에 접근할 수 없습니다.','言語設定にアクセスできません。','Paramètres de langue indisponibles.','Spracheinstellungen nicht verfügbar.']
};
function systemLanguage(locale = navigator.language) {
  const parts = locale.toLowerCase().replaceAll('_','-').split('-');
  if (parts[0] === 'zh') {
    const traditional = parts.includes('hant') || (!parts.includes('hans') && ['tw','hk','mo'].includes(parts[1]));
    return traditional ? 'zh-tw' : 'zh-cn';
  }
  return languages.includes(parts[0]) ? parts[0] : 'en';
}
function translate(node, key) {
  node.dataset.i18n = key;
  node.textContent = messages[key][languages.indexOf(document.documentElement.lang)] ?? messages[key][0];
}
function applyLanguage(value) {
  document.documentElement.lang = languages.includes(value) ? value : systemLanguage();
  document.querySelectorAll('[data-i18n]').forEach(node => translate(node, node.dataset.i18n));
}
