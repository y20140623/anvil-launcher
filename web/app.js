let STATE = null;
let LAST_RUNNING = false;
let LAST_TASK = null;
let VERSIONS = null;
let logCount = 0;
const $ = (s) => document.querySelector(s);
const $$ = (s) => Array.from(document.querySelectorAll(s));

document.addEventListener('DOMContentLoaded', init);

async function init() {
  bindTabs();
  bindControls();
  bindActions();
  bindLogs();
  bindWallpaper();
  bindWorlds();
  bindManage();
  bindJava();
  bindMirror();
  bindUpdateBanner();
  bindLoader();
  bindCrash();
  bindUpdate();
  loadJavaPanel();
  bindLanguage();
  await refreshState();
  // 语言：配置里已有就沿用，没有则是首次运行 —— 按系统语言预选并弹选择框
  const cfgLang = STATE && STATE.config && STATE.config.lang;
  if (cfgLang) {
    I18N.setLang(cfgLang, true);
  } else {
    const pref = (navigator.language || '').toLowerCase().startsWith('zh') ? 'zh' : 'en';
    I18N.setLang(pref, true);
    showLangGate(pref);
  }
  renderAll();
  loadWalls();
  const hashTab = (location.hash || '').replace('#', '');
  if (hashTab) await activateTab(hashTab);
  setInterval(() => refreshState(true), 900);
}

// ---------------- 背景壁纸 ----------------
function applyWall(url, isVideo) {
  const layer = $('.bg-layer');
  if (!layer) return;
  layer.querySelectorAll('video').forEach((v) => v.remove());
  if (isVideo) {
    layer.style.backgroundImage = 'none';
    const v = document.createElement('video');
    v.src = url;
    v.autoplay = true;
    v.muted = true;
    v.loop = true;
    v.playsInline = true;
    v.setAttribute('disablepictureinpicture', '');
    v.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;object-fit:cover';
    layer.appendChild(v);
  } else {
    layer.style.backgroundImage = `url("${url}")`;
  }
}

async function loadWalls() {
  let r;
  try {
    r = await api('/api/walls');
  } catch (e) {
    return;
  }
  if (!r || !r.ok) return;
  const grid = $('#wall-grid');
  const cur = r.current;
  const customVideo = !!r.custom_video;
  const customUrl = '/wall/custom?t=' + Date.now();
  const thumb = (url, title, on, pid) => {
    const d = document.createElement('div');
    d.className = 'wall-item' + (on ? ' on' : '');
    d.innerHTML = `<img src="${url}" alt=""><span>${title}</span>`;
    d.addEventListener('click', () => setWall(pid));
    return d;
  };
  grid.innerHTML = '';
  (r.items || []).forEach((it) => grid.appendChild(thumb(it.url, it.title, cur === it.id, it.id)));
  if (r.custom) {
    const c = document.createElement('div');
    c.className = 'wall-item' + (cur === 'custom' ? ' on' : '');
    const inner = customVideo
      ? `<video src="${customUrl}" preload="metadata" muted loop playsinline></video>`
      : `<img src="${customUrl}" alt="">`;
    c.innerHTML = `${inner}<span>${T('wall.custom')}</span>`;
    c.addEventListener('click', () => setWall('custom'));
    grid.appendChild(c);
  }
  // 应用当前壁纸
  if (cur === 'custom' && r.custom) {
    applyWall(customUrl, customVideo);
  } else {
    const hit = (r.items || []).find((x) => x.id === cur);
    applyWall(hit ? hit.url : '/bg.jpg', false);
  }
  $('#wall-hint').textContent = cur === 'custom' ? T('wall.curCustom') : T('wall.curBuiltin');
}

async function setWall(id) {
  const r = await api('/api/wall/set', { id });
  if (!r || !r.ok) {
    toast(r && r.error ? r.error : T('toast.wallFail'), true);
    return;
  }
  await loadWalls();
  toast(T('toast.wallSet'));
}


// ---------------- 版本管理 ----------------
let INSTALLED = null;
let MG_TAB = 'versions';

const LOADER_NAME = {
  vanilla: '原版', forge: 'Forge', fabric: 'Fabric', quilt: 'Quilt',
  neoforge: 'NeoForge', optifine: 'OptiFine'
};

function verIcon(v) {
  if (v.loader && v.loader !== 'vanilla') return '/gold.png';
  if (v.type === 'snapshot') return '/cmd.png';
  if (String(v.type || '').indexOf('old') === 0) return '/cobble.png';
  return '/grass.png';
}

function cmpVer(a, b) {
  const ra = /^(\d+)\.(\d+)(?:\.(\d+))?/.exec(a.id || '');
  const rb = /^(\d+)\.(\d+)(?:\.(\d+))?/.exec(b.id || '');
  const na = ra ? [+ra[1], +ra[2], +(ra[3] || 0)] : null;
  const nb = rb ? [+rb[1], +rb[2], +(rb[3] || 0)] : null;
  if (na && nb) {
    for (let i = 0; i < 3; i++) {
      if (na[i] !== nb[i]) return nb[i] - na[i];
    }
    return String(a.id).localeCompare(String(b.id));
  }
  if (na) return -1;
  if (nb) return 1;
  return String(b.id).localeCompare(String(a.id));
}

function updateHomeIcon() {
  const cur = STATE && STATE.config && STATE.config.version;
  const hit = (INSTALLED || []).find((v) => v.id === cur);
  const src = hit ? verIcon(hit) : '/grass.png';
  // 首页版本下拉的小图标 + 左栏「当前版本」卡的大图标，共用同一套判定
  ['.vs-ico', '#side-ico'].forEach((sel) => {
    const el = $(sel);
    if (el && el.getAttribute('src') !== src) el.setAttribute('src', src);
  });
}

function typeLabel(v) {
  const t = v.type || 'release';
  const s = T('mg.type.' + t);
  return s === 'mg.type.' + t ? t : s;
}

async function loadInstalled() {
  const box = $('#mg-list');
  if (!box) return;
  box.innerHTML = `<div class="pcl-empty">${T('mg.loading')}</div>`;
  let r;
  try {
    r = await api('/api/installed');
  } catch (e) {
    box.innerHTML = `<div class="pcl-empty">${T('dl.netErr')}</div>`;
    return;
  }
  if (!r || !r.ok) {
    box.innerHTML = `<div class="pcl-empty">${T('mg.readFail')}</div>`;
    return;
  }
  INSTALLED = r.installed || [];
  renderInstalled();
}

function renderInstalled() {
  const box = $('#mg-list');
  if (!box) return;
  const hint = $('#mg-dir-hint');
  if (hint) {
    const dir = (STATE && STATE.config && STATE.config.game_dir) || '';
    hint.textContent = (INSTALLED || []).length ? T('mg.dir', { n: (INSTALLED || []).length, dir }) : dir;
  }
  const list = (INSTALLED || []).slice().sort(cmpVer);
  if (!list.length) {
    box.innerHTML = `<div class="pcl-empty">${T('mg.empty')}</div>`;
    return;
  }
  box.innerHTML = '';
  const frag = document.createDocumentFragment();
  list.forEach((v) => {
    const row = document.createElement('div');
    row.className = 'mg-card' + (v.current ? ' current' : '');
    const loader = v.loader === 'vanilla' ? T('mg.vanilla') : (LOADER_NAME[v.loader] || v.loader);
    row.innerHTML = `
      <div class="mg-ico"><img src="${verIcon(v)}" alt=""></div>
      <div class="mg-main">
        <div class="mg-line">
          <span class="mg-title">${esc(v.id)}</span>
          ${v.current ? `<span class="mg-badge">${T('mg.current')}</span>` : ''}
        </div>
        <div class="mg-sub">${esc([typeLabel(v), loader, fmtSize(v.size)].join(' · '))}</div>
      </div>
      <div class="mg-actions">
        <button class="pcl-btn sm" data-act="use">${v.current ? T('mg.inUse') : T('mg.use')}</button>
        <button class="pcl-btn sm ghost" data-act="open">${T('mg.openDir')}</button>
      </div>`;
    row.addEventListener('click', (e) => {
      if (e.target.closest('button')) return;
      if (!v.current) switchVersion(v.id);
    });
    row.querySelectorAll('button[data-act]').forEach((b) => {
      b.addEventListener('click', () => {
        if (b.dataset.act === 'use') switchVersion(v.id);
        else openVersionDir(v.id);
      });
    });
    frag.appendChild(row);
  });
  box.appendChild(frag);
  updateHomeIcon();
}

async function switchVersion(id) {
  const cfg = Object.assign({}, STATE ? STATE.config : {}, { version: id });
  if (STATE) STATE.config = cfg;
  const sel = $('#version-select');
  if (sel) sel.value = id;
  const r = await api('/api/config', cfg);
  if (r && r.ok) {
    toast(T('mg.switched', { v: id }));
    await refreshState();
    await loadInstalled();
  } else {
    toast((r && r.error) || T('mg.switchFail'), true);
  }
}

async function openVersionDir(id) {
  const r = await api('/api/versions/open', { name: id || '' });
  if (!(r && r.ok)) toast((r && r.error) || T('mg.openFail'), true);
}

function bindManage() {
  const mb = $('#manage-btn');
  if (mb) {
    mb.addEventListener('click', () => {
      history.replaceState(null, '', '#manage');
      activateTab('manage');
    });
  }
  const mode = $('#mg-mode');
  if (mode) {
    mode.querySelectorAll('.pcl-tab').forEach((t) => {
      t.addEventListener('click', () => {
        MG_TAB = t.dataset.mg;
        mode.querySelectorAll('.pcl-tab').forEach((x) => x.classList.toggle('active', x === t));
        const vp = $('#mg-versions');
        const wp = $('#mg-worlds');
        if (vp) vp.classList.toggle('hidden', MG_TAB !== 'versions');
        if (wp) wp.classList.toggle('hidden', MG_TAB !== 'worlds');
        if (MG_TAB === 'worlds') loadWorlds();
      });
    });
  }
  const rf = $('#mg-refresh');
  if (rf) rf.addEventListener('click', loadInstalled);
  const od = $('#mg-open-dir');
  if (od) od.addEventListener('click', () => openVersionDir(''));
}

// ---------------- 世界（本地存档） ----------------
let WORLDS = null;

function fmtSize(n) {
  n = Number(n) || 0;
  if (n < 1024) return n + ' B';
  if (n < 1024 * 1024) return (n / 1024).toFixed(0) + ' KB';
  if (n < 1024 * 1024 * 1024) return (n / 1024 / 1024).toFixed(1) + ' MB';
  return (n / 1024 / 1024 / 1024).toFixed(2) + ' GB';
}

function fmtTime(ms) {
  let v = Number(ms) || 0;
  if (v <= 0) return '';
  if (v < 1e11) v *= 1000; // 秒级时间戳（部分存档的 LastPlayed / 文件 mtime）补成毫秒
  const d = new Date(v);
  if (isNaN(d.getTime())) return '';
  const p = (x) => String(x).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

function worldModeKey(t) {
  const keys = ['world.mode.survival', 'world.mode.creative', 'world.mode.adventure', 'world.mode.spectator'];
  const names = ['survival', 'creative', 'adventure', 'spectator'];
  let i = -1;
  if (typeof t === 'number') i = t;
  else if (typeof t === 'string') {
    i = names.indexOf(t.toLowerCase());
    if (i < 0 && /^\d+$/.test(t)) i = Number(t);
  }
  return keys[i] || 'world.mode.survival';
}

async function loadWorlds() {
  const box = $('#world-list');
  if (!box) return;
  box.innerHTML = `<div class="pcl-empty">${T('world.loading')}</div>`;
  let r;
  try {
    r = await api('/api/saves');
  } catch (e) {
    box.innerHTML = `<div class="pcl-empty">${T('dl.netErr')}</div>`;
    return;
  }
  if (!r || !r.ok) {
    box.innerHTML = `<div class="pcl-empty">${T('world.readFail')}</div>`;
    return;
  }
  WORLDS = r.saves || [];
  const hint = $('#world-dir-hint');
  if (hint) hint.textContent = T('world.dir', { path: r.dir || '' });
  renderWorlds();
}

function renderWorlds() {
  const box = $('#world-list');
  if (!box) return;
  const list = WORLDS || [];
  if (!list.length) {
    box.innerHTML = `<div class="pcl-empty">${T('world.empty')}</div>`;
    return;
  }
  box.innerHTML = '';
  const frag = document.createDocumentFragment();
  list.forEach((w) => {
    const row = document.createElement('div');
    row.className = 'w-item';
    const iconImg = `<img class="w-icon-img" src="/grass.png" alt="">`;
    const ver = w.version || T('world.unknownVer');
    const parts = [ver, T(worldModeKey(w.game_type)), fmtSize(w.size)];
    const sub = parts.join(' · ');
    const when = fmtTime(w.last_played) || fmtTime(w.modified);
    row.innerHTML = `
      <div class="w-icon has">
        ${iconImg}
      </div>
      <div class="w-main">
        <div class="w-line">
          <span class="w-title">${esc(w.title || w.folder)}</span>
          ${w.hardcore ? `<span class="w-badge">${T('world.hardcore')}</span>` : ''}
        </div>
        <div class="w-sub">${esc(sub)}</div>
        <div class="w-time">${when ? T('world.lastPlayed', { t: when }) : T('world.neverPlayed')}</div>
      </div>
      <div class="w-actions">
        <button class="pcl-btn sm" data-act="rename">${T('world.rename')}</button>
        <button class="pcl-btn sm" data-act="backup">${T('world.backup')}</button>
        <button class="pcl-btn sm" data-act="open">${T('world.open')}</button>
        <button class="pcl-btn sm danger" data-act="delete">${T('world.delete')}</button>
      </div>`;
    const img = row.querySelector('.w-icon-img');
    if (img) img.addEventListener('error', () => img.parentNode.classList.remove('has'));
    row.querySelectorAll('button[data-act]').forEach((b) => {
      b.addEventListener('click', () => worldAction(b.dataset.act, w, b));
    });
    frag.appendChild(row);
  });
  box.appendChild(frag);
}

function startRename(w, row) {
  if (!row) return;
  const titleEl = row.querySelector('.w-title');
  if (!titleEl || row.querySelector('.w-rename')) return;
  const input = document.createElement('input');
  input.className = 'w-rename';
  input.value = w.folder;   // 改的是目录名，不是 level.dat 里的显示名
  titleEl.replaceWith(input);
  input.focus();
  input.select();
  let done = false;
  const commit = async () => {
    if (done) return;
    done = true;
    const to = input.value.trim();
    if (!to || to === w.folder) {
      await loadWorlds();
      return;
    }
    const r = await api('/api/saves/rename', { name: w.folder, to });
    if (r && r.ok) toast(T('world.renamed', { name: to }));
    else toast((r && r.error) || T('world.renameFail'), true);
    await loadWorlds();
  };
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') commit();
    if (e.key === 'Escape') { done = true; loadWorlds(); }
  });
  input.addEventListener('blur', commit);
}

async function worldAction(act, w, btn) {
  if (act === 'rename') {
    startRename(w, btn.closest('.w-item'));
    return;
  }
  if (act === 'open') {
    const r = await api('/api/saves/open', { name: w.folder });
    if (r && !r.ok) toast(r.error || T('world.openFail'), true);
    return;
  }
  if (act === 'backup') {
    btn.disabled = true;
    try {
      const r = await api('/api/saves/backup', { name: w.folder });
      if (r && r.ok) toast(T('world.backupOk', { path: r.path }));
      else toast((r && r.error) || T('world.backupFail'), true);
    } finally {
      btn.disabled = false;
    }
    return;
  }
  if (act === 'delete') {
    // 二次点击才算确认，避免手滑删档
    if (btn.dataset.arm !== '1') {
      btn.dataset.arm = '1';
      btn.textContent = T('world.deleteConfirm');
      setTimeout(() => {
        if (btn.dataset.arm === '1') {
          btn.dataset.arm = '';
          btn.textContent = T('world.delete');
        }
      }, 4000);
      return;
    }
    btn.disabled = true;
    const r = await api('/api/saves/delete', { name: w.folder });
    if (r && r.ok) {
      toast(T('world.deleted'));
      await loadWorlds();
    } else {
      toast((r && r.error) || T('world.deleteFail'), true);
      btn.disabled = false;
    }
  }
}

function bindWorlds() {
  const imp = $('#world-import');
  if (imp) {
    imp.addEventListener('click', async () => {
      if (imp.dataset.busy === '1') return;
      imp.dataset.busy = '1';
      imp.disabled = true;
      try {
        const r = await api('/api/saves/import', {});
        if (!r || r.cancelled) return;
        if (!r.ok) {
          toast(r.error || T('world.importFail'), true);
          return;
        }
        toast(T('world.importOk'));
        await loadWorlds();
      } finally {
        imp.dataset.busy = '';
        imp.disabled = false;
      }
    });
  }
  const rf = $('#world-refresh');
  if (rf) rf.addEventListener('click', loadWorlds);
  const od = $('#world-open-dir');
  if (od) {
    od.addEventListener('click', async () => {
      const r = await api('/api/saves/open', { name: '' });
      if (r && !r.ok) toast(r.error || T('world.openFail'), true);
    });
  }
}

function bindWallpaper() {
  const btn = $('#pick-wall');
  btn.addEventListener('click', async () => {
    // 文件选择框是模态的，连点会叠框，提交前先锁住按钮
    if (btn.dataset.busy === '1') return;
    btn.dataset.busy = '1';
    try {
      const r = await api('/api/wall/pick', {});
      if (!r) return;
      if (r.cancelled) return;
      if (!r.ok) {
        toast(r.error || T('toast.wallPickFail'), true);
        return;
      }
      await loadWalls();
      toast(T('toast.wallPicked'));
    } finally {
      btn.dataset.busy = '';
    }
  });
}


function toast(msg, isErr) {
  const t = $('#toast');
  t.textContent = msg;
  t.className = 'toast show' + (isErr ? ' err' : '');
  clearTimeout(t._h);
  t._h = setTimeout(() => (t.className = 'toast'), 3200);
}

async function api(path, body) {
  const opt = body ? { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) } : {};
  const res = await fetch(path, opt);
  return await res.json();
}

// 已自动处理过的登录口令，避免轮询时重复复制/打开
let msHandledCode = '';

async function copyText(text) {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch (e) {}
  try {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    document.execCommand('copy');
    document.body.removeChild(ta);
    return true;
  } catch (e) {
    return false;
  }
}

async function openExternal(url) {
  if (!url) return;
  await api('/api/open', { url });
}

/* ---------------- 状态 ---------------- */
async function refreshState(light) {
  let st;
  try {
    st = await api('/api/state');
  } catch (e) {
    $('#status-dot').className = 'dot error';
    $('#status-text').textContent = T('status.disconnected');
    return;
  }
  // 上次退出后已在启动时替换成功：提示一次
  if (st.update_applied && !window.__updAppliedShown) {
    window.__updAppliedShown = true;
    toast(T('upd.applied', { v: st.update_applied }));
  }
  // 启动后静默查一次更新（配了仓库、且距上次检查超过 6 小时才查，避免反复请求被 GitHub 限流）
  if (st.config && (st.config.update_repo || '').trim() && !window.__updChecked) {
    const at = st.config.update_check_at || 0;
    if (Date.now() / 1000 - at > 21600) {
      window.__updChecked = true;
      checkUpdate(false);
    }
  }
  // 安装任务刚结束：把版本列表重画一次，否则行里还写着"需要下载"
  const wasTaskRunning = !!(LAST_TASK && LAST_TASK.running);
  LAST_TASK = st.task;
  if (wasTaskRunning && !((st.task || {}).running)) {
    setTimeout(() => { loadInstalled(); loadVersions(); }, 400);
  }
  // 游戏从运行变成已退出：抓一次崩溃归类
  if (LAST_RUNNING && !st.game_running) {
    setTimeout(() => checkCrash({ popup: true }), 600);
  }
  LAST_RUNNING = !!st.game_running;
  STATE = st;
  renderUpdateBanner(st);
  const av = document.getElementById('app-ver');
  if (av && st.app_version_label) av.textContent = 'v' + st.app_version_label;
  renderHeader(st);
  renderTask(st.task);
  renderAccount(st);
  if (!light) {
    renderConfig(st);
  }
  renderLaunchButton(st);
}

/* ---------------- 账号 ---------------- */
// 原版 Steve 头像：从官方默认皮肤（MHF_Steve 64×64 skin）裁出 8×8 正面，最近邻放大到 64×64
// 不要用 AI 生成或手绘，老玩家一眼能看出材质不对
const LOCAL_AVATAR = '/avatar.png';

// Azure 应用 ID 是标准 UUID；全 0 这种占位值也算没填，否则点登录一定 Invalid app registration
function validClientId(raw) {
  const s = String(raw || '').trim().toLowerCase();
  if (!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(s)) return false;
  if (s === '00000000-0000-0000-0000-000000000000') return false;
  return true;
}

function renderAccount(st) {
  const acc = st.account;
  const ms = st.ms || {};
  const rawCid = ((st.config && st.config.ms_client_id) || '').trim();
  const cid = validClientId(rawCid) ? rawCid : '';
  const btn = $('#ms-login-btn');
  if (acc) {
    $('#acc-name').textContent = acc.username;
    btn.textContent = T('acc.signout');
    btn.disabled = false;
    btn.title = '';
    $('#player-input').disabled = true;
  } else {
    $('#acc-name').textContent = T('acc.offline');
    btn.textContent = T('acc.signin');
    // 没填客户端 ID 时正版登录不可用，按钮直接置灰（BUG-05）
    btn.disabled = !cid;
    btn.title = cid ? '' : (rawCid ? T('acc.badClientId') : T('acc.needClientId'));
    $('#player-input').disabled = false;
  }
  const img = $('#avatar-img');
  const who = acc ? (acc.uuid || acc.username) : ($('#player-input').value || 'Steve');
  if (img.getAttribute('data-who') !== who) {
    img.setAttribute('data-who', who);
    const enc = encodeURIComponent(who);
    // 境外头像服务不通时退回内置像素头像，避免首屏黑方块（BUG-09）
    const avatars = [
      'https://minotar.net/helm/' + enc + '/100.png',
      'https://cravatar.eu/helmavatar/' + enc + '/100.png',
      LOCAL_AVATAR,
    ];
    let stage = 0;
    img.onerror = () => {
      stage += 1;
      img.src = stage < avatars.length ? avatars[stage] : LOCAL_AVATAR;
    };
    img.onload = () => { img.style.visibility = 'visible'; };
    img.style.visibility = 'visible';
    img.src = avatars[0];
  }
  const panel = $('#ms-panel');
  const waiting = ms.state === 'waiting';
  const showPanel = waiting || ms.state === 'done' || ms.state === 'error';
  panel.classList.toggle('hidden', !showPanel);
  if (waiting) {
    const code = ms.user_code || '';
    $('#ms-code').textContent = code || '······';
    $('#ms-uri').textContent = ms.verification_uri || '';
    $('#ms-status').textContent = ms.message || T('ms.waiting');
    // 口令出现后自动复制并拉起默认浏览器，每个口令只做一次
    if (code && code !== msHandledCode) {
      msHandledCode = code;
      copyText(code).then((ok) =>
        toast(ok ? T('toast.msAuto') : T('toast.msAutoFail', { code }))
      );
      openExternal(ms.verification_uri);
    }
  } else if (ms.state === 'done') {
    msHandledCode = '';
    $('#ms-code').textContent = T('ms.ok');
    $('#ms-uri').textContent = '';
    $('#ms-status').textContent = ms.message || T('ms.okMsg');
  } else if (ms.state === 'error') {
    msHandledCode = '';
    $('#ms-code').textContent = T('ms.bad');
    $('#ms-uri').textContent = '';
    $('#ms-status').textContent = ms.message || '';
  }
}

function renderHeader(st) {
  const dot = $('#status-dot');
  const txt = $('#status-text');
  if (st.task.error) {
    dot.className = 'dot error';
    txt.textContent = T('task.failed') + st.task.error.slice(0, 80);
  } else if (st.task.running) {
    dot.className = 'dot busy';
    txt.textContent = st.task.stage || T('status.working');
  } else if (st.game_running) {
    dot.className = 'dot busy';
    txt.textContent = T('status.running');
  } else {
    dot.className = 'dot';
    txt.textContent = T('status.ready');
  }
  $('#java-chip').textContent = st.java ? st.java : T('status.javaMissing');
  $('#os-chip').textContent = ((st.app && st.app.os) || '') + ' / ' + ((st.app && st.app.arch) || '');
  const ver = (st && (st.app_version_label || st.app_version || (st.app && st.app.version))) || '';
  $('#app-ver').textContent = ver ? 'v' + ver : '';
  const about = document.getElementById('about-version');
  if (about) about.textContent = ver ? 'Anvil Launcher v' + ver : 'Anvil Launcher';
}

function classifyError(raw) {
  const low = String(raw || '').toLowerCase();
  if (/sha1|checksum|hash mismatch|校验/.test(low)) return T('err.sha1');
  if (/no space|disk full|os error 28|磁盘/.test(low)) return T('err.disk');
  if (/permission|access is denied|denied|拒绝|os error 5/.test(low)) return T('err.perm');
  if (/404|not found|找不到/.test(low)) return T('err.notfound');
  if (/timed out|timeout|connection|connect|dns|refused|reset|网络/.test(low)) return T('err.net');
  return '';
}

// 下载速率的单位换算：字节/秒 → 人类可读
function fmtSize(b) {
  if (!b) return '0 B';
  const u = ['B', 'KB', 'MB', 'GB'];
  let i = 0, v = b;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return (v >= 100 ? v.toFixed(0) : v.toFixed(1)) + ' ' + u[i];
}
function fmtSpeed(bps) {
  if (!bps || bps < 1) return '';
  return fmtSize(bps) + '/s';
}
function fmtEta(sec) {
  if (!sec || sec <= 0 || !isFinite(sec)) return '';
  if (sec < 60) return T('task.etaSec', { n: Math.ceil(sec) });
  const m = Math.floor(sec / 60);
  const s2 = Math.round(sec % 60);
  return T('task.etaMin', { m: m, s: s2 });
}

// 任务开始时刻，用来算「剩余时间」
let TASK_T0 = 0;

// 按「已处理文件数 / 已用时间」估剩余秒数，样本太少就不显示
function etaSeconds(task) {
  if (!task.running || !TASK_T0 || task.done <= 0 || task.total <= task.done) return 0;
  const used = (Date.now() - TASK_T0) / 1000;
  return (used / task.done) * (task.total - task.done);
}

function renderTask(task) {
  const running = !!task.running;
  if (running && !TASK_T0) TASK_T0 = Date.now();
  if (!running) TASK_T0 = 0;

  $('#task-stage').textContent = running ? task.stage : (task.stage || T('dock.noTask'));
  const pct = task.total > 0 ? Math.min(100, (task.done / task.total) * 100) : (running ? 5 : 0);
  $('#bar-fill').style.width = pct.toFixed(1) + '%';
  $('#task-pct').textContent = running ? pct.toFixed(1) + '%' : '';
  $('#task-count').textContent = task.total ? `${task.done} / ${task.total}` : '';
  $('#task-bytes').textContent = task.bytes ? fmtSize(task.bytes) : '';
  const sp = $('#task-speed');
  if (sp) sp.textContent = running ? fmtSpeed(task.speed) : '';
  const eta = $('#task-eta');
  if (eta) {
    const left = etaSeconds(task);
    eta.textContent = left ? T('task.etaPrefix') + fmtEta(left) : '';
  }
  renderDlTask(task, pct, running);
  // 把人话提示放前面，原始错误保留在后面，便于排查（BUG-14）
  const rawErr = task.error || '';
  const hint = rawErr ? classifyError(rawErr) : '';
  $('#task-error').textContent = hint && rawErr ? `${hint}（${rawErr.slice(0, 110)}）` : rawErr;
}

function renderDlTask(task, pct, running) {
  const box = $('#dl-task');
  if (!box) return;
  const show = running && ['install', 'java', 'loader', 'mod'].includes(task.kind);
  box.classList.toggle('hidden', !show);
  if (!show) return;
  $('#dl-task-title').textContent = task.stage || T('status.working');
  $('#dl-task-pct').textContent = pct.toFixed(1) + '%';
  $('#dl-bar-fill').style.width = pct.toFixed(1) + '%';
  const parts = [];
  if (task.speed) parts.push(fmtSpeed(task.speed));
  if (task.bytes) parts.push(fmtSize(task.bytes));
  if (task.total) parts.push(`${task.done} / ${task.total}`);
  const left = etaSeconds(task);
  if (left) parts.push(T('task.etaPrefix') + fmtEta(left));
  $('#dl-task-meta').textContent = parts.join(' · ');
}

function renderLaunchButton(st) {
  const btn = $('#launch-btn');
  const running = st.task.running;
  btn.disabled = running;
  btn.querySelector('.big-btn-t').textContent = running ? T('status.working') : T('dock.launch');
  $('#install-current-btn').disabled = running;
  $('#kill-btn').disabled = !st.game_running;
}

/* ---------------- 配置 ---------------- */
function renderConfig(st) {
  const c = st.config;
  const sel = $('#version-select');
  const list = st.installed.slice();
  if (c.version && !list.includes(c.version)) list.unshift(c.version);
  sel.innerHTML = '';
  if (list.length === 0) {
    const o = document.createElement('option');
    o.value = '';
    o.textContent = T('ver.noInstalled');
    sel.appendChild(o);
  }
  list.forEach((v) => {
    const o = document.createElement('option');
    o.value = v;
    o.textContent = v;
    if (v === c.version) o.selected = true;
    sel.appendChild(o);
  });
  // 没选过版本时，默认落到下拉里第一个（已安装的），保证按钮和显示一致
  if (!c.version && list.length) sel.value = list[0];
  const shownVer = sel.value || c.version;
  $('#side-version').textContent = shownVer || T('ver.none');
  $('#side-version').title = shownVer || '';
  $('#player-input').value = (st.account && st.account.username) || c.player;
  const memMode = c.mem_mode === 'custom' ? 'custom' : 'auto';
  $(`#mem-mode-${memMode}`).checked = true;
  const resMb = c.mem_reserved_mb || 2048;
  $('#mem-res-range').value = resMb;
  $('#mem-res-label').textContent = (resMb / 1024).toFixed(1) + ' GB';
  $('#priority-select').value = c.process_priority || 'normal';
  setAutoOpt(c.mem_opt !== false);
  updateMemPanel();
  $('#java-input').value = c.java_path;
  $('#jvm-input').value = c.jvm_args;
  $('#ms-clientid-input').value = c.ms_client_id || '';
  if ($('#update-repo-input')) $('#update-repo-input').value = c.update_repo || '';
  if ($('#mirror-mode')) $('#mirror-mode').value = c.mirror_mode || 'auto';
  if ($('#update-auto')) $('#update-auto').checked = c.update_auto !== false;
  $('#width-input').value = c.width;
  $('#height-input').value = c.height;
  $('#fullscreen-input').checked = c.fullscreen;
  $('#assets-input').checked = c.download_assets;
  $('#gamedir-input').value = c.game_dir;
  const iso = $('#isolate-input');
  if (iso) iso.checked = !!c.isolate;
  const playerName = (st.account && st.account.username) || c.player;
  const memText = c.mem_mode === 'custom'
    ? T('home.memReserved', { n: (c.mem_reserved_mb / 1024).toFixed(1) })
    : T('home.memAuto', { n: (((st.mem && st.mem.heap_preview_mb) || 0) / 1024).toFixed(1) });
  $('#hero-sub').textContent = T('home.line', { ver: shownVer || T('ver.none'), player: playerName, mem: memText });

  $('#info-dir').textContent = c.game_dir;
  $('#info-dir').title = c.game_dir;
  $('#info-player').textContent = playerName;
  const vinfo = (VERSIONS || []).find((v) => v.id === c.version);
  $('#info-type').textContent = vinfo ? vinfo.type : (c.version ? T('ver.local') : '—');

  const meta = st.version_meta;
  const rows = $('#version-meta');
  if (!meta) {
    rows.innerHTML = '<div class="meta-row"><span>' + T('meta.empty') + '</span></div>';
  } else {
    rows.innerHTML = [
      [T('meta.type'), meta.type || '—'],
      [T('meta.libs'), T('meta.libsN', { n: meta.libs })],
      [T('meta.assets'), meta.assets || '—'],
      [T('meta.java'), meta.java ? 'Java ' + meta.java : T('meta.javaNone')],
      [T('meta.main'), meta.main_class || '—'],
    ].map(([k, v]) => `<div class="meta-row"><span>${k}</span><b title="${esc(v)}">${esc(v)}</b></div>`).join('');
  }
  $('#java-hint').textContent = st.java || T('set.javaMissing');
}

function collectConfig() {
  const base = STATE ? STATE.config : {};
  return Object.assign({}, base, {
    game_dir: $('#gamedir-input').value.trim(),
    version: $('#version-select').value,
    player: $('#player-input').value.trim() || 'Steve',
    mem_mode: document.querySelector('input[name="mem-mode"]:checked')?.value || 'auto',
    mem_reserved_mb: parseInt($('#mem-res-range').value, 10) || 2048,
    process_priority: $('#priority-select').value,
    mem_opt: $('#auto-opt-btn').classList.contains('on'),
    memory_mb: base.memory_mb || 2048,
    java_path: $('#java-input').value.trim(),
    jvm_args: $('#jvm-input').value,
    ms_client_id: $('#ms-clientid-input').value.trim(),
    update_repo: (($('#update-repo-input') || {}).value || '').trim(),
    mirror_mode: (($('#mirror-mode') || {}).value) || base.mirror_mode || 'auto',
    update_auto: $('#update-auto') ? $('#update-auto').checked : (base.update_auto !== false),
    width: parseInt($('#width-input').value, 10) || 854,
    height: parseInt($('#height-input').value, 10) || 480,
    fullscreen: $('#fullscreen-input').checked,
    download_assets: $('#assets-input').checked,
    isolate: $('#isolate-input') ? $('#isolate-input').checked : !!base.isolate,
    port: base.port || 7410,
  });
}

let saveTimer = null;
function saveConfigSoon() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(saveConfig, 500);
}

async function saveConfig(showToast) {
  const cfg = collectConfig();
  const r = await api('/api/config', { config: cfg });
  if (!r.ok) {
    toast(r.error || T('toast.saveFail'), true);
    return;
  }
  if (showToast) toast(T('toast.saved'));
  await refreshState();
}

function setAutoOpt(on) {
  $('#auto-opt-btn').classList.toggle('on', !!on);
  const h = $('#auto-opt-hint');
  if (h) {
    h.textContent = on ? T('set.autoOptOn') : T('set.autoOptOff');
  }
}

function updateMemPanel() {
  const custom = $('#mem-mode-custom').checked;
  $('#mem-custom-box').style.opacity = custom ? '1' : '0.45';
  const resMb = parseInt($('#mem-res-range').value, 10) || 2048;
  $('#mem-res-label').textContent = (resMb / 1024).toFixed(1) + ' GB';
  const mem = (STATE && STATE.mem) || {};
  const ram = mem.total_mb || (STATE && STATE.ram_mb) || 0;
  const avail = mem.avail_mb || 0;
  if (!ram) {
    $('#mem-estimate').textContent = T('mem.autoPick');
    return;
  }
  if (custom) {
    const heap = Math.max(1024, Math.min(16384, ram - resMb));
    $('#mem-estimate').textContent = T('mem.customEst', { total: (ram / 1024).toFixed(1), heap: (heap / 1024).toFixed(1) });
  } else {
    const heap = mem.heap_preview_mb || 0;
    $('#mem-estimate').textContent = T('mem.autoEst', { total: (ram / 1024).toFixed(1), avail: (avail / 1024).toFixed(1), heap: (heap / 1024).toFixed(1) });
  }
}

async function optimizeMemory() {
  const hint = $('#mem-opt-hint');
  hint.textContent = T('mem.optimizing');
  const r = await api('/api/mem/optimize', {});
  if (!r.ok) { hint.textContent = r.error || T('mem.optFail'); return; }
  hint.textContent = T('mem.optDone', { n: r.processed, freed: (r.freed_mb / 1024).toFixed(1), avail: (r.avail_mb / 1024).toFixed(1) });
  toast(T('mem.optToast'));
  await refreshState();
}

function bindControls() {
  $('#mem-mode-auto').addEventListener('change', () => { updateMemPanel(); saveConfigSoon(); });
  $('#mem-mode-custom').addEventListener('change', () => { updateMemPanel(); saveConfigSoon(); });
  $('#mem-res-range').addEventListener('input', () => { updateMemPanel(); saveConfigSoon(); });
  $('#priority-select').addEventListener('change', () => saveConfigSoon());
  $('#auto-opt-btn').addEventListener('click', () => {
    setAutoOpt(!$('#auto-opt-btn').classList.contains('on'));
    saveConfigSoon();
  });
  $('#mem-opt-btn').addEventListener('click', optimizeMemory);
  ['#player-input', '#java-input', '#jvm-input', '#ms-clientid-input', '#width-input', '#height-input',
   '#fullscreen-input', '#assets-input', '#gamedir-input'].forEach((s) => {
    $(s).addEventListener('change', () => saveConfigSoon());
  });
  $('#version-select').addEventListener('change', () => saveConfigSoon());
  const mm = $('#mirror-mode');
  if (mm) mm.addEventListener('change', () => { saveConfigSoon(); loadMirrorHint(); });
  const ua = $('#update-auto');
  if (ua) ua.addEventListener('change', () => saveConfigSoon());
}

/* ---------------- 自动更新提示条 ---------------- */
let ubDismissed = '';
/** 提示条显隐后重算布局：把提示条高度写给 .home-stage，左侧配置卡据此下移，避免被盖住 */
function syncBannerLayout() {
  const bar = $('#update-banner');
  const stage = document.querySelector('.home-stage');
  if (!bar || !stage) return;
  const on = !bar.classList.contains('hidden');
  stage.classList.toggle('has-banner', on);
  stage.style.setProperty('--ub-h', on ? (bar.offsetHeight + 12) + 'px' : '0px');
}

function renderUpdateBanner(st) {
  const bar = $('#update-banner');
  if (!bar) return;
  const u = st.update;
  if (!u || !u.has_update || !u.latest) { bar.classList.add('hidden'); syncBannerLayout(); return; }
  if (ubDismissed === u.latest) { bar.classList.add('hidden'); syncBannerLayout(); return; }
  $('#ub-title').textContent = T('ub.newVer', { ver: u.latest });
  const notes = (u.notes || '').split('\n')[0].trim();
  $('#ub-notes').textContent = notes ? '· ' + notes.slice(0, 80) : '';
  bar.classList.remove('hidden');
  syncBannerLayout();
}
/* --------- 一键更新：后台下载 + 进度轮询 ---------
   服务器端把下载放到后台线程了，这里只要轮询 /api/update/progress。
   之前是同步等一个几分钟的请求，fetch 先超时，用户看到的就是「报错/卡住」。 */
function updMb(n) {
  return ((n || 0) / 1048576).toFixed(1);
}
function updProgressText(p) {
  if (!p) return T('ub.updating');
  if (p.stage === 'verify') return T('upd.verifying');
  if (p.total > 0) {
    const pct = Math.max(0, Math.min(100, Math.floor((p.done || 0) * 100 / p.total)));
    return T('upd.progressPct', { pct: pct, done: updMb(p.done), total: updMb(p.total) });
  }
  return T('upd.progressBytes', { done: updMb(p.done) });
}
function waitUpdateDone(onTick) {
  return new Promise((resolve) => {
    const t0 = Date.now();
    const timer = setInterval(async () => {
      if (Date.now() - t0 > 15 * 60 * 1000) {
        clearInterval(timer);
        resolve({ ok: false, error: T('upd.timeout') });
        return;
      }
      let p = null;
      try { p = await api('/api/update/progress'); } catch (e) { return; }
      if (!p) return;
      if (p.stage === 'done' || p.stage === 'fail' || p.stage === 'idle') {
        clearInterval(timer);
        resolve(p);
        return;
      }
      if (onTick) onTick(p);
    }, 1000);
  });
}
function startUpdate() {
  return api('/api/update/download', {}).then((r) => {
    if (!r || r.ok === false) return Promise.resolve({ ok: false, error: (r && r.error) || '' });
    return waitUpdateDone((p) => toast(updProgressText(p)));
  });
}

function bindUpdateBanner() {
  const upd = $('#ub-update');
  if (!upd) return;
  window.addEventListener('resize', syncBannerLayout);
  upd.addEventListener('click', async () => {
    upd.disabled = true;
    toast(T('ub.updating'));
    const r = await startUpdate();
    if (r && r.ok) { toast(T('ub.updated')); $('#update-banner').classList.add('hidden'); syncBannerLayout(); }
    else { toast(T('ub.failed', { error: (r && r.error) || '' }), true); upd.disabled = false; }
  });
  $('#ub-notes-btn').addEventListener('click', async () => {
    const u = (STATE && STATE.update) || {};
    await openExternal(u.url || ((STATE.app && STATE.app.repo) || '') + '/releases');
  });
  $('#ub-dismiss').addEventListener('click', () => {
    const u = (STATE && STATE.update) || {};
    ubDismissed = u.latest || '';
    $('#update-banner').classList.add('hidden');
    syncBannerLayout();
  });
}

async function activateTab(tab) {
  $$('[data-tab]').forEach((x) => x.classList.toggle('active', x.dataset.tab === tab));
  $$('.tab-page').forEach((p) => p.classList.add('hidden'));
  const page = $('#page-' + tab);
  if (page) page.classList.remove('hidden');
  if (tab === 'versions') { await loadVersions(); await loadMods(); }
  if (tab === 'manage') {
    if (MG_TAB === 'worlds') await loadWorlds();
    else { await loadInstalled(); loadLoaderPanel(); }
  }
  if (tab === 'settings') { await refreshState(); loadJavaPanel(); loadMirrorHint(); }
  if (tab === 'logs') await checkCrash();
}

function bindTabs() {
  $$('[data-tab]').forEach((b) => {
    b.addEventListener('click', () => {
      history.replaceState(null, '', '#' + b.dataset.tab);
      activateTab(b.dataset.tab);
    });
  });
  window.addEventListener('hashchange', () => {
    const t = (location.hash || '').replace('#', '');
    if (t) activateTab(t);
  });
}

function bindActions() {
  $('#launch-btn').addEventListener('click', launch);
  $('#install-current-btn').addEventListener('click', () => {
    const v = $('#version-select').value;
    if (!v) return toast(T('toast.pickVer'), true);
    install(v);
  });
  $('#kill-btn').addEventListener('click', async () => {
    const r = await api('/api/kill', {});
    toast(r.ok ? T('toast.killed') : r.error, !r.ok);
    await refreshState();
  });
  $('#ms-login-btn').addEventListener('click', async () => {
    const acc = STATE && STATE.account;
    if (acc) {
      await api('/api/ms/logout', {});
      toast(T('toast.signout'));
      await refreshState();
      return;
    }
    if (!STATE.config.ms_client_id) {
      toast(T('toast.needCid'), true);
      activateTab('settings');
      return;
    }
    const r = await api('/api/ms/start', {});
    if (!r.ok) return toast(r.error || T('toast.msFail'), true);
    toast(T('toast.msStarting'));
    await refreshState();
    // 设备码在后台线程生成，稍等片刻再刷一次状态，触发自动复制/打开
    setTimeout(refreshState, 700);
  });
  $('#ms-open-link').addEventListener('click', () => {
    const uri = STATE.ms && STATE.ms.verification_uri;
    if (uri) openExternal(uri);
  });
  $('#ms-copy-code').addEventListener('click', async () => {
    const code = STATE.ms && STATE.ms.user_code;
    if (!code) return;
    const ok = await copyText(code);
    toast(ok ? T('toast.codeCopied', { code }) : T('toast.copyFail', { code }), !ok);
  });
  $('#ms-cancel').addEventListener('click', async () => {
    await api('/api/ms/cancel', {});
    await refreshState();
  });
  $('#save-settings').addEventListener('click', () => saveConfig(true));

  /* ---------------- 关于与反馈 ---------------- */
  $('#fb-issue').addEventListener('click', async () => {
    const r = await api('/api/feedback');
    if (!r.ok) return toast(T('fb.failed', { error: r.error || '' }), true);
    const repo = (STATE.app && STATE.app.repo) || r.repo;
    const body = [
      '### ' + (T('fb.beta') === 'Beta' ? 'What happened' : '发生了什么'),
      '',
      '',
      '### ' + (T('fb.beta') === 'Beta' ? 'Steps to reproduce' : '复现步骤'),
      '1. ',
      '',
      '<details><summary>Diagnostics / 诊断信息</summary>',
      '',
      '```',
      (r.report || '').slice(0, 5500),
      '```',
      '',
      '</details>',
    ].join('\n');
    const url = repo + '/issues/new?title=' + encodeURIComponent(T('fb.issueTitle'))
      + '&body=' + encodeURIComponent(body);
    await openExternal(url);
    toast(T('fb.copied'));
  });
  $('#fb-copy').addEventListener('click', async () => {
    const r = await api('/api/feedback');
    if (!r.ok) return toast(T('fb.failed', { error: r.error || '' }), true);
    const ok = await copyText(r.report || '');
    toast(ok ? T('fb.copied') : T('fb.copyFail'), !ok);
  });
  $('#fb-pack').addEventListener('click', async () => {
    const r = await api('/api/feedback/pack', {});
    if (!r.ok) return toast(T('fb.failed', { error: r.error || '' }), true);
    toast(T('fb.packed', { path: r.path }));
  });
  $('#fb-repo').addEventListener('click', async () => {
    await openExternal((STATE.app && STATE.app.repo) || 'https://github.com/y20140623/anvil-launcher');
  });
  $('#fb-release').addEventListener('click', async () => {
    await openExternal(((STATE.app && STATE.app.repo) || 'https://github.com/y20140623/anvil-launcher') + '/releases');
  });
  $('#detect-java').addEventListener('click', async () => {
    const r = await api('/api/detect_java', {});
    if (!r.ok) return toast(T('toast.detectFail'), true);
    if (!r.candidates.length) return toast(T('toast.noJava'), true);
    $('#java-input').value = r.candidates[0].path;
    $('#java-hint').textContent = r.candidates[0].version || T('toast.unknownVer');
    await saveConfig();
    toast(T('toast.selected', { path: r.candidates[0].path }));
  });
  $('#apply-java').addEventListener('click', async () => {
    await saveConfig(true);
    await refreshState();
  });
  $('#open-game').addEventListener('click', () => api('/api/open', { target: 'game' }));
  $('#open-logs').addEventListener('click', () => api('/api/open', { target: 'logs' }));
  $('#open-logs2').addEventListener('click', () => api('/api/open', { target: 'logs' }));
  $('#clear-logs').addEventListener('click', async () => {
    await api('/api/clear_logs', {});
    $('#console').textContent = '';
    $('#mini-console').textContent = '';
  });
  $('#refresh-manifest').addEventListener('click', () => loadVersions(true));
  $('#version-search').addEventListener('input', () => renderVersions());
  $$('#version-tabs .pcl-tab').forEach((t) => t.addEventListener('click', () => {
    $$('#version-tabs .pcl-tab').forEach((x) => x.classList.toggle('active', x === t));
    versionTab = t.dataset.group;
    renderVersions();
  }));
  $('#mod-search-btn').addEventListener('click', loadMods);
  $('#mod-search').addEventListener('keydown', (e) => { if (e.key === 'Enter') loadMods(); });
  $$('#mod-tabs .pcl-tab').forEach((t) => t.addEventListener('click', () => {
    $$('#mod-tabs .pcl-tab').forEach((x) => x.classList.toggle('active', x === t));
    MOD_KIND = t.dataset.kind;
    loadMods();
  }));
  $$('#dl-mode .pcl-tab').forEach((t) => t.addEventListener('click', () => {
    $$('#dl-mode .pcl-tab').forEach((x) => x.classList.toggle('active', x === t));
    const res = t.dataset.mode === 'resource';
    $('#version-section').classList.toggle('hidden', res);
    $('#mod-section').classList.toggle('hidden', !res);
  }));
}

async function launch() {
  const v = $('#version-select').value;
  if (!v) return toast(T('toast.noVer'), true);
  await saveConfig();
  const r = await api('/api/launch', { version: v });
  if (!r.ok) return toast(r.error || T('toast.launchFail'), true);
  toast(T('toast.launching', { ver: v }));
  await refreshState();
}

async function install(v) {
  const r = await api('/api/install', { version: v });
  if (!r.ok) return toast(r.error || T('toast.installFail'), true);
  toast(T('toast.installStart', { ver: v }));
  await refreshState();
}

/* ---------------- 版本库 ---------------- */
let versionTab = 'all';
const GROUP_LABEL = { release: 'dl.release', snapshot: 'dl.snapshot', old: 'dl.old', installed: 'dl.installed' };

function groupOf(v) {
  if (v.installed) return 'installed';
  if (v.type === 'release') return 'release';
  if (v.type === 'snapshot') return 'snapshot';
  return 'old';
}

async function loadVersions(force) {
  const box = $('#version-list');
  if (!VERSIONS || force) {
    if (box.children.length === 0) box.innerHTML = '<div class="pcl-empty">' + T('dl.loading') + '</div>';
    const r = await api('/api/versions' + (force ? '?refresh=1' : ''));
    if (!r.ok) {
      box.innerHTML = `<div class="pcl-empty">${r.error || T('dl.loadFail')}${T('dl.offlineOnly')}</div>`;
      return;
    }
    VERSIONS = r.versions;
  }
  renderVersions();
}

function renderVersions() {
  const box = $('#version-list');
  const kw = ($('#version-search').value || '').trim().toLowerCase();
  let list = (VERSIONS || []).slice();
  // 已安装的版本不在官方清单里也要显示
  const installed = (STATE && STATE.installed) || [];
  installed.forEach((i) => {
    if (!list.some((x) => x.id === i)) list.unshift({ id: i, type: 'installed', releaseTime: '', installed: true, localId: i });
  });
  // 本地装了带 loader 的副本时，对应基础版本也算已安装（BUG-02）
  list = list.map((v) => {
    if (v.installed) return Object.assign({}, v, { localId: v.localId || v.id });
    const local = installed.find((i) => i === v.id || i.startsWith(v.id + '-'));
    return local ? Object.assign({}, v, { installed: true, localId: local }) : v;
  });
  if (kw) list = list.filter((v) => v.id.toLowerCase().includes(kw));
  if (versionTab !== 'all') list = list.filter((v) => groupOf(v) === versionTab);
  if (!list.length) {
    box.innerHTML = '<div class="pcl-empty">' + T('dl.noMatchVer') + '</div>';
    return;
  }

  const groups = { release: [], snapshot: [], old: [], installed: [] };
  list.forEach((v) => groups[groupOf(v)].push(v));

  const frag = document.createDocumentFragment();
  Object.keys(GROUP_LABEL).forEach((g) => {
    const items = groups[g];
    if (!items.length) return;
    const group = document.createElement('div');
    group.className = 'pcl-group' + (g === 'release' ? ' open' : '');
    group.innerHTML = `
      <button class="pcl-group-head" type="button">
        <span class="pcl-group-title">${T(GROUP_LABEL[g])}</span>
        <span class="pcl-count">${items.length}</span>
        <span class="pcl-chevron">▾</span>
      </button>
      <div class="pcl-group-body"></div>`;
    const body = group.querySelector('.pcl-group-body');
    const shown = items.slice(0, 400);
    shown.forEach((v) => body.appendChild(buildVersionRow(v)));
    if (items.length > shown.length) {
      const tip = document.createElement('div');
      tip.className = 'pcl-hint';
      tip.textContent = T('dl.moreHint', { n: items.length });
      body.appendChild(tip);
    }
    group.querySelector('.pcl-group-head').addEventListener('click', () => group.classList.toggle('open'));
    frag.appendChild(group);
  });
  box.innerHTML = '';
  box.appendChild(frag);
}

function loaderOfId(id) {
  const l = String(id || '').toLowerCase();
  if (l.indexOf('neoforge') >= 0) return 'NeoForge';
  if (l.indexOf('forge') >= 0) return 'Forge';
  if (l.indexOf('quilt') >= 0) return 'Quilt';
  if (l.indexOf('fabric') >= 0) return 'Fabric';
  if (l.indexOf('optifine') >= 0) return 'OptiFine';
  return '';
}

const LOADER_PICKS = {};   // 版本 id -> 上次选的加载器（重渲染后还原，免得又要点一次）
const LOADER_CACHE = {};   // "mc|kind" -> {ok, versions}
const LOADER_LABEL = { fabric: 'Fabric', quilt: 'Quilt', forge: 'Forge', neoforge: 'NeoForge' };

async function loaderVersionsOf(mc, kind) {
  const key = mc + '|' + kind;
  if (LOADER_CACHE[key]) return LOADER_CACHE[key];
  let out;
  try {
    const r = await api(`/api/loader/list?mc=${encodeURIComponent(mc)}&kind=${kind}`);
    if (!r || !r.ok) out = { ok: false, error: (r && r.error) || T('ld.listFail') };
    else if (!(r.versions || []).length) out = { ok: false, error: r.note || T('ld.empty') };
    else out = { ok: true, versions: r.versions };
  } catch (e) {
    out = { ok: false, error: T('dl.loaderRetry') };
  }
  LOADER_CACHE[key] = out;
  return out;
}

function buildVersionRow(v) {
  const g = groupOf(v);
  const date = v.releaseTime ? v.releaseTime.slice(0, 10) : '';
  const local = v.localId || v.id;
  const loader = v.installed ? loaderOfId(local) : '';
  const div = document.createElement('div');
  div.className = 'v-item' + (v.installed ? ' installed' : '');
  const picker = v.installed ? '' : `
        <select class="v-lsel" data-role="loader" title="${esc(T('ld.kind'))}">
          <option value="">${esc(T('dl.vanilla'))}</option>
          <option value="fabric">Fabric</option>
          <option value="quilt">Quilt</option>
          <option value="forge">Forge</option>
          <option value="neoforge">NeoForge</option>
        </select>
        <select class="v-lsel hidden" data-role="lver" title="${esc(T('ld.ver'))}"></select>`;
  div.innerHTML = `
    <div class="v-icon ${g}"></div>
    <div class="v-main">
      <div class="v-line"><span class="v-id">${esc(v.id)}</span><span class="v-badge ${g}">${T(GROUP_LABEL[g])}</span>${loader ? `<span class="v-badge loader">${esc(loader)}</span>` : ''}</div>
      <div class="v-date">${date || T('ver.local')} · ${v.installed ? T('dl.canLaunch') : T('dl.needDownload')}</div>
    </div>
    <div class="v-actions">${picker}
      ${v.installed ? '<button class="pcl-btn primary" data-act="launch">' + T('dl.launch') + '</button>' : ''}
      <button class="pcl-btn" data-act="install">${v.installed ? T('dock.complete') : T('dl.install')}</button>
      ${v.installed ? '<button class="pcl-btn ghost" data-act="select">' + T('dl.setCurrent') + '</button>' : ''}
    </div>`;

  const kindSel = div.querySelector('[data-role="loader"]');
  const verSel = div.querySelector('[data-role="lver"]');
  const instBtn = div.querySelector('[data-act="install"]');

  // 选了加载器才展开它的版本下拉；原版就直接装原版
  const syncLoaderUI = async () => {
    if (!kindSel || !verSel || !instBtn) return;
    const kind = kindSel.value;
    if (!kind) {
      verSel.classList.add('hidden');
      verSel.innerHTML = '';
      instBtn.textContent = T('dl.install');
      return;
    }
    verSel.classList.remove('hidden');
    verSel.innerHTML = `<option value="">${esc(T('ld.loading'))}</option>`;
    const r = await loaderVersionsOf(v.id, kind);
    if (!r.ok) {
      verSel.classList.add('hidden');
      verSel.innerHTML = '';
      kindSel.value = '';
      delete LOADER_PICKS[v.id];
      instBtn.textContent = T('dl.install');
      toast(r.error, true);
      return;
    }
    verSel.innerHTML = r.versions
      .slice(0, 80)
      .map((x) => `<option value="${esc(x.version)}">${esc(x.version)}${x.stable ? '' : ' · beta'}</option>`)
      .join('');
    instBtn.textContent = T('dl.installWith', { kind: LOADER_LABEL[kind] || kind });
  };
  if (kindSel) {
    kindSel.value = LOADER_PICKS[v.id] || '';
    kindSel.addEventListener('change', () => {
      LOADER_PICKS[v.id] = kindSel.value;
      syncLoaderUI();
    });
    if (kindSel.value) syncLoaderUI();
  }

  div.querySelectorAll('button').forEach((b) => {
    b.addEventListener('click', async () => {
      const act = b.dataset.act;
      if (b.disabled) return;
      if (act === 'install') {
        const kind = kindSel ? kindSel.value : '';
        // 原版：走原来的安装；选了加载器：一次性把原版+加载器都装上
        if (!kind) {
          install(v.id);
          return;
        }
        const lver = verSel ? verSel.value : '';
        if (!lver) {
          toast(T('ld.needPick'), true);
          return;
        }
        b.disabled = true;
        const r = await api('/api/loader/install', { mc: v.id, kind, version: lver });
        b.disabled = false;
        if (!r.ok) {
          toast(r.error || T('ld.fail'), true);
          return;
        }
        toast(T('ld.started', { kind: LOADER_LABEL[kind] || kind }));
        await refreshState(true);
      } else if (act === 'launch') {
        await api('/api/config', { config: Object.assign({}, STATE.config, { version: local }) });
        launchWith(local);
      } else if (!v.installed) {
        toast(T('dl.notInstalled'), true);
      } else {
        await api('/api/config', { config: Object.assign({}, STATE.config, { version: local }) });
        toast(T('toast.verSwitched', { ver: local }));
        await refreshState();
      }
    });
  });
  return div;
}

async function launchWith(v) {
  const r = await api('/api/launch', { version: v });
  toast(r.ok ? T('toast.launching', { ver: v }) : (r.error || T('toast.launchFail')), !r.ok);
  await refreshState();
}

/* ---------------- 资源下载（模组/资源包/光影/数据包/整合包） ---------------- */
let MODS = [];
let MOD_KIND = 'mod';

const KIND_META = {
  mod: { key: 'dl.mod', icon: '🧩' },
  resourcepack: { key: 'dl.resourcepack', icon: '📦' },
  shader: { key: 'dl.shader', icon: '✨' },
  datapack: { key: 'dl.datapack', icon: '🗺️' },
  modpack: { key: 'dl.modpack', icon: '📚' },
};

async function loadMods() {
  const box = $('#mod-list');
  const v = $('#version-select').value || (STATE && STATE.config.version) || '';
  const q = ($('#mod-search').value || '').trim();
  box.innerHTML = '<div class="pcl-empty">' + T('dl.searching') + '</div>';
  let res;
  try {
    const r = await fetch('/api/mods?query=' + encodeURIComponent(q) + '&version=' + encodeURIComponent(v) + '&kind=' + encodeURIComponent(MOD_KIND));
    res = await r.json();
  } catch (e) {
    box.innerHTML = '<div class="pcl-empty">' + T('dl.netErr') + '</div>';
    return;
  }
  if (!res.ok) { box.innerHTML = `<div class="pcl-empty">${res.error || T('dl.searchFail')}</div>`; return; }
  MODS = res.mods || [];
  const meta = KIND_META[MOD_KIND] || KIND_META.mod;
  $('#mod-hint').textContent = T('dl.modCount', { n: MODS.length, kind: T(meta.key) });
  renderMods();
}

function esc(s) {
  return String(s == null ? '' : s)
    .replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;').replace(/'/g, '&#39;');
}

function renderMods() {
  const box = $('#mod-list');
  if (!MODS.length) {
    box.innerHTML = '<div class="pcl-empty">' + T('dl.noRes') + '</div>';
    return;
  }
  const meta = KIND_META[MOD_KIND] || KIND_META.mod;
  const frag = document.createDocumentFragment();
  MODS.forEach((m) => {
    const wrap = document.createElement('div');
    wrap.className = 'm-wrap';
    const row = document.createElement('div');
    row.className = 'm-item';
    const dl = Number(m.downloads || 0).toLocaleString();
    const desc = (m.description || '').slice(0, 100);
    const icon = m.icon_url
      ? `<img class="m-icon-img" src="${esc(m.icon_url)}" alt="" onerror="this.remove()">`
      : `<span class="m-icon-fallback">${meta.icon}</span>`;
    row.innerHTML = `
      <div class="m-icon">${icon}</div>
      <div class="m-main">
        <div class="m-line"><span class="m-title">${esc(m.title)}</span><span class="m-author">${esc(m.author || '')}</span></div>
        <div class="m-desc">${esc(desc) || T('dl.noDesc')}</div>
        <div class="m-meta">${T('dl.downloads', { n: dl })}</div>
      </div>
      <div class="m-chevron">▸</div>`;
    const detail = document.createElement('div');
    detail.className = 'm-detail hidden';
    row.addEventListener('click', () => toggleDetail(m, wrap, detail));
    wrap.appendChild(row);
    wrap.appendChild(detail);
    frag.appendChild(wrap);
  });
  box.innerHTML = '';
  box.appendChild(frag);
}

function toggleDetail(m, wrap, detail) {
  // 先切换显示状态再拉数据：之前是 await 之后才 toggle，
  // 网络慢的时候点一下没反应，连点还会反复发请求。
  const opening = detail.classList.contains('hidden');
  detail.classList.toggle('hidden');
  wrap.classList.toggle('open');
  if (!opening || detail.dataset.loaded) return;
  detail.dataset.loaded = '1';
  detail.innerHTML = '<div class="pcl-empty">' + T('dl.verList') + '</div>';
  fetch('/api/mod/versions?slug=' + encodeURIComponent(m.slug))
    .then((r) => r.json())
    .then((res) => renderVersionGroups(detail, res.groups || []))
    .catch(() => {
      detail.dataset.loaded = '';
      detail.innerHTML = '<div class="pcl-empty">' + T('dl.verFail') + '</div>';
    });
}

function renderVersionGroups(detail, groups) {
  if (!groups.length) {
    detail.innerHTML = '<div class="pcl-empty">' + T('dl.noFile') + '</div>';
    return;
  }
  detail.innerHTML = '';
  groups.forEach((g) => {
    const gwrap = document.createElement('div');
    gwrap.className = 'vg-group';
    const ghead = document.createElement('div');
    ghead.className = 'vg-head';
    ghead.innerHTML = `<span class="vg-caret">▸</span><span class="vg-name">Minecraft ${esc(g.game_version)}</span><span class="vg-count">${T('dl.nVer', { n: g.versions.length })}</span>`;
    const vlist = document.createElement('div');
    vlist.className = 'vg-list';
    gwrap.classList.add('open');
    ghead.addEventListener('click', () => {
      vlist.classList.toggle('hidden');
      gwrap.classList.toggle('open');
    });
    g.versions.forEach((v) => {
      const row = document.createElement('div');
      row.className = 'v-row';
      const date = (v.date || '').slice(0, 10);
      const loader = v.loader ? ` · ${esc(v.loader)}` : '';
      row.innerHTML = `<div class="v-row-main"><div class="v-row-name">${esc(v.version || v.name)}</div><div class="v-row-sub">${date}${loader}</div></div>`;
      if (v.file && v.file.url) {
        const btn = document.createElement('button');
        btn.className = 'pcl-btn primary sm';
        btn.textContent = T('dl.download');
        btn.addEventListener('click', (e) => {
          e.stopPropagation();
          saveFile(v.file);
        });
        row.appendChild(btn);
      }
      vlist.appendChild(row);
    });
    gwrap.appendChild(ghead);
    gwrap.appendChild(vlist);
    detail.appendChild(gwrap);
  });
}

async function saveFile(file) {
  toast(T('dl.pickSave'));
  let res;
  try {
    const r = await fetch('/api/mod/save-file', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: file.url, filename: file.filename }),
    });
    res = await r.json();
  } catch (e) {
    return toast(T('dl.reqFail'), true);
  }
  if (res.cancelled) {
    toast(T('dl.cancelled'));
  } else if (res.ok) {
    toast(T('dl.saved', { name: file.filename }));
  } else {
    toast(res.error || T('dl.dlFail'), true);
  }
}


/* ---------------- 自动更新（GitHub Releases） ---------------- */
async function checkUpdate(manual) {
  const hint = $('#update-hint');
  const show = (txt, bad) => {
    if (!hint) return;
    hint.textContent = txt;
    hint.style.color = bad ? '#e07a7a' : '';
  };
  if (manual && hint) hint.textContent = T('upd.checking');
  let r;
  try {
    r = await api('/api/update/check');
  } catch (e) {
    if (manual) show(T('upd.fail'), true);
    return;
  }
  if (!r || r.ok === false) {
    if (manual) show(r && r.error ? r.error : T('upd.fail'), true);
    return;
  }
  if (r.skipped) {
    if (manual) show(T('upd.noRepo'));
    return;
  }
  if (r.error) {
    if (manual) show(T('upd.noRelease'), true);
    return;
  }
  if (r.has_update) {
    const v = r.latest || '';
    show(T('upd.available', { v }));
    toast(T('upd.available', { v }));
    // 有更新就把按钮变成“去下载”：能直连下载就下载并校验，否则退回浏览器打开
    const btn = $('#update-check-btn');
    if (btn) {
      btn.textContent = T('upd.open');
      btn.onclick = () => downloadUpdate(r.url);
    }
  } else if (manual) {
    show(T('upd.latest', { v: r.current }));
  }
}


async function downloadUpdate(pageUrl) {
  const btn = $('#update-check-btn');
  const hint = $('#update-hint');
  const setBtn = (txt, off) => {
    if (!btn) return;
    btn.textContent = txt;
    btn.disabled = !!off;
  };
  setBtn(T('upd.downloading'), true);
  if (hint) hint.textContent = T('upd.downloading');
  let r;
  try {
    r = await startUpdate();
    if (hint && r && r.stage) hint.textContent = T('upd.replaced', { v: r.version || '' });
  } catch (e) {
    r = { ok: false, error: String(e) };
  }
  if (!r || r.ok === false) {
    setBtn(T('upd.open'), false);
    toast((r && r.error) || T('upd.dlFail'), true);
    if (hint) hint.textContent = (r && r.error) || T('upd.dlFail');
    return;
  }
  setBtn(T('upd.again'), false);
  const v = r.version || '';
  toast(T('upd.dlOk', { v }));
  if (hint) {
    hint.textContent = (r.verified ? T('upd.verified') : '') + T('upd.replaced', { v: v || '' });
  }
  // 顺带给个“打开更新目录”的入口，方便手动替换
  if (btn) btn.onclick = () => api('/api/open', { target: 'update' });
}

/* ---------------- 日志 ---------------- */
// 日志走 SSE；但代理/杀软改掉 Content-Type 时 EventSource 会直接 abort，
// 这时必须能退化成轮询，否则用户排错时面对的是永远空白的控制台（复核报告 P1-2）
let LOG_FAIL = 0, LOG_POLL = null;

function shortJavaPath(p) {
  const parts = String(p || '').replace(/\\/g, '/').split('/').filter(Boolean);
  // .../jdk-21.0.13.1+2/bin/java → 要显示版本目录名，不是 bin
  const last = parts[parts.length - 1] || '';
  if (/^(java|javaw)(\.exe)?$/i.test(last)) return parts[parts.length - 3] || last;
  return parts.length >= 2 ? parts[parts.length - 2] : String(p || '');
}

function bindLogs() {
  connectLogs();
}

function connectLogs() {
  if (LOG_POLL) return;
  let es;
  try {
    es = new EventSource('/api/logs');
  } catch (e) {
    return startLogPolling();
  }
  es.onopen = () => { LOG_FAIL = 0; };
  es.onmessage = (e) => appendLog(e.data);
  es.onerror = () => {
    try { es.close(); } catch (e) {}
    LOG_FAIL++;
    if (LOG_FAIL >= 2) return startLogPolling();
    setTimeout(connectLogs, 1500);
  };
}

async function startLogPolling() {
  if (LOG_POLL) return;
  try { toast(T('log.pollMode') || '日志连接不稳定，已切换为轮询模式'); } catch (e) {}
  const main = $('#console');
  if (main) main.textContent = '';
  const pull = async () => {
    try {
      const r = await fetch('/api/logs?tail=300');
      const t = await r.text();
      if (!t) return;
      const lines = t.split('\n');
      const box = $('#console');
      if (!box) return;
      box.textContent = '';
      const mini = $('#mini-console');
      if (mini) mini.textContent = '';
      lines.forEach((l) => appendLog(l));
    } catch (e) {}
  };
  pull();
  LOG_POLL = setInterval(pull, 800);
}

function formatLog(line) {
  const ts = (line.match(/^\[[^\]]+\]/) || [''])[0];
  const cdata = line.match(/<!\[CDATA\[([\s\S]*)\]\]>/);
  if (cdata) return (ts ? ts + ' ' : '') + cdata[1].trim();
  if (/^\[[^\]]+\]\s*<?\/?[a-zA-Z:\-]+/.test(line) && line.trim().endsWith('>')) return null;
  return line;
}

function appendLog(line) {
  line = formatLog(line);
  if (!line) return;
  const main = $('#console');
  const mini = $('#mini-console');
  const isErr = /error|exception|失败|could not|崩溃/i.test(line);
  const span = document.createElement('div');
  if (isErr) span.className = 'log-err';
  span.textContent = line;
  main.appendChild(span);
  const span2 = span.cloneNode(true);
  mini.appendChild(span2);
  if (main.childElementCount > 1200) main.removeChild(main.firstChild);
  if (mini.childElementCount > 80) mini.removeChild(mini.firstChild);
  main.scrollTop = main.scrollHeight;
  mini.scrollTop = mini.scrollHeight;
}

/* ---------------- 语言切换 ---------------- */
function showLangGate(pref) {
  const gate = $('#lang-gate');
  if (!gate) return;
  $$('#lang-gate .lang-choice').forEach((b) => b.classList.toggle('on', b.dataset.lang === pref));
  gate.classList.remove('hidden');
}

function highlightLangSwitch() {
  const cur = I18N.current();
  $$('#lang-switch .lang-pill').forEach((b) => b.classList.toggle('on', b.dataset.lang === cur));
}

function renderAll() {
  if (!STATE) return;
  renderHeader(STATE);
  renderTask(STATE.task);
  renderAccount(STATE);
  renderConfig(STATE);
  renderLaunchButton(STATE);
  if (VERSIONS) renderVersions();
  if ((MODS || []).length) renderMods();
  highlightLangSwitch();
  loadWalls();
  if (WORLDS) loadWorlds();
  if (INSTALLED) loadInstalled();
}

function bindLanguage() {
  $$('#lang-gate .lang-choice').forEach((b) => {
    b.addEventListener('click', () => chooseLang(b.dataset.lang));
  });
  const sw = $('#lang-switch');
  if (sw) {
    sw.addEventListener('click', (e) => {
      const b = e.target.closest('[data-lang]');
      if (b) chooseLang(b.dataset.lang);
    });
  }
}

async function chooseLang(lang) {
  const l = I18N.setLang(lang);
  const gate = $('#lang-gate');
  if (gate) gate.classList.add('hidden');
  if (STATE && STATE.config) {
    STATE.config.lang = l;
    await saveConfig(false);
  }
  renderAll();
  // 下载源状态行是动态文本，切语言后要重画，否则会留着上一门语言
  if (typeof loadMirrorHint === 'function') loadMirrorHint();
}

/* ---------------- Java 运行环境（下载 / 切换） ---------------- */
async function loadJavaPanel() {
  const box = $('#java-list');
  if (!box) return;
  let r;
  try {
    r = await api('/api/java/runtimes');
  } catch (e) {
    return;
  }
  const locals = (r && r.runtimes) || [];
  if (!locals.length) {
    box.innerHTML = `<div class="java-empty">${T('java.none')}</div>`;
  } else {
    box.innerHTML = locals
      .map(
        (it) => `<div class="java-item${it.path === r.current ? ' current' : ''}" data-path="${esc(it.path)}">
          <span class="java-badge">Java ${it.major || '?'}</span>
          <span class="java-path" title="${esc(it.path)}">${esc(shortJavaPath(it.path))}</span>
          <span class="java-act">${it.path === r.current ? T('java.inUse') : T('java.use')}</span>
        </div>`
      )
      .join('');
    box.querySelectorAll('.java-item').forEach((el) => {
      el.addEventListener('click', async () => {
        const p = el.dataset.path;
        const cfg = Object.assign({}, STATE.config, { java_path: p });
        const res = await api('/api/config', { config: cfg });
        if (res.ok) {
          $('#java-input').value = p;
          toast(T('java.switched', { v: p.split(/[\\/]/).slice(-3, -2)[0] || p }));
          loadJavaPanel();
          refreshState();
        } else {
          toast(res.error || T('java.switchFail'), true);
        }
      });
    });
  }
}

function bindJava() {
  const iso = $('#isolate-input');
  if (iso) iso.addEventListener('change', saveConfigSoon);
  [8, 17, 21, 25].forEach((m) => {
    const b = $('#java-dl-' + m);
    if (!b) return;
    b.addEventListener('click', async () => {
      const res = await api('/api/java/install', { major: m });
      if (res.ok) {
        toast(T('java.downloading', { n: m }));
        $('#java-dl-hint').textContent = T('java.downloadingHint', { n: m });
      } else {
        toast(res.error || T('java.downloadFail'), true);
      }
    });
  });
}

/* ---------------- 模组加载器安装 ---------------- */
async function loadLoaderPanel() {
  const mcSel = $('#loader-mc');
  const kindSel = $('#loader-kind');
  const verSel = $('#loader-ver');
  const hint = $('#loader-hint');
  if (!mcSel || !kindSel || !verSel) return;
  // 版本列表空着的时候安装按钮应禁用，否则点了会报"缺少版本参数"
  const syncBtn = () => {
    const b = $('#loader-install');
    if (b) b.disabled = !verSel.value;
  };
  try {
  const inst = (STATE && STATE.installed) || [];
  const keep = mcSel.value;
  mcSel.innerHTML = inst.map((v) => `<option value="${esc(v)}">${esc(v)}</option>`).join('');
  if (keep && inst.includes(keep)) mcSel.value = keep;
  if (!inst.length && hint) hint.textContent = T('ld.noBase');

  const mc = mcSel.value;
  const kind = kindSel.value;
  if (!mc) {
    verSel.innerHTML = '';
    return;
  }
  verSel.innerHTML = `<option value="">${T('ld.loading')}</option>`;
  let r;
  try {
    r = await api(`/api/loader/list?mc=${encodeURIComponent(mc)}&kind=${kind}`);
  } catch (e) {
    verSel.innerHTML = '';
    return;
  }
  if (!r || !r.ok) {
    verSel.innerHTML = '';
    if (hint) hint.textContent = (r && r.error) || T('ld.listFail');
    return;
  }
  const list = r.versions || [];
  if (!list.length) {
    verSel.innerHTML = '';
    if (hint) hint.textContent = r.note || T('ld.empty');
    return;
  }
  verSel.innerHTML = list
    .slice(0, 60)
    .map((v) => `<option value="${esc(v.version)}">${esc(v.version)}${v.stable ? '' : ' · beta'}</option>`)
    .join('');
  if (hint) hint.textContent = T('ld.hint');
  } finally {
    syncBtn();
  }
}

let LOADER_BUSY = false;

function bindLoader() {
  const mcSel = $('#loader-mc');
  const kindSel = $('#loader-kind');
  const btn = $('#loader-install');
  if (!mcSel || !kindSel || !btn) return;
  mcSel.addEventListener('change', loadLoaderPanel);
  kindSel.addEventListener('change', loadLoaderPanel);
  btn.addEventListener('click', async () => {
    if (LOADER_BUSY) return;
    const mc = mcSel.value;
    const kind = kindSel.value;
    const version = $('#loader-ver').value;
    if (!mc || !version) {
      toast(T('ld.needPick'), true);
      return;
    }
    LOADER_BUSY = true;
    btn.disabled = true;
    const res = await api('/api/loader/install', { mc, kind, version });
    if (!res.ok) {
      toast(res.error || T('ld.fail'), true);
      LOADER_BUSY = false;
      btn.disabled = false;
      return;
    }
    toast(T('ld.started', { kind }));
    const wait = async () => {
      await refreshState(true);
      if (STATE && STATE.task && STATE.task.running) {
        setTimeout(wait, 900);
        return;
      }
      LOADER_BUSY = false;
      btn.disabled = false;
      if (STATE && STATE.task && STATE.task.error) {
        toast(STATE.task.error.slice(0, 120), true);
      } else {
        toast(T('ld.done', { kind }));
      }
      await loadInstalled();
      loadLoaderPanel();
      renderConfig(STATE);
    };
    setTimeout(wait, 900);
  });
  loadLoaderPanel();
}

/* ---------------- 崩溃归类卡片 ---------------- */
let CRASH_SEEN = '';
async function checkCrash(opts) {
  const card = $('#crash-card');
  if (!card) return;
  const exit = STATE && STATE.last_exit != null ? STATE.last_exit : '';
  let r;
  try {
    r = await api('/api/crash' + (exit !== '' ? '?exit=' + exit : ''));
  } catch (e) {
    return;
  }
  if (!r || !r.ok) return;
  const key = `${r.file}|${r.category}`;
  if (!r.found) {
    if (!CRASH_SEEN) card.classList.add('hidden');
    return;
  }
  if (key === CRASH_SEEN) return;
  CRASH_SEEN = key;
  $('#crash-badge').textContent = (r.source === 'crash-report' ? T('crash.report') : T('crash.log')) + ' · ' + (r.exitCode >= 0 ? 'exit ' + r.exitCode : '—');
  $('#crash-title').textContent = r.title || '—';
  $('#crash-advice').textContent = r.advice || '';
  $('#crash-evidence').textContent = r.evidence || '';
  card.classList.remove('hidden');
  // 启动崩溃时直接弹人话诊断窗，别让新手去翻日志
  if (opts && opts.popup && r.found && r.exitCode !== null && r.exitCode !== 0) showCrashModal(r);
}

/* ---------------- 崩溃诊断弹窗 ---------------- */
let CRASH_DATA = null;

function showCrashModal(d) {
  CRASH_DATA = d;
  const box = $('#crash-modal');
  if (!box) return;
  $('#cm-title').textContent = d.title || T('cm.unknown');
  const src = d.source === 'crash-report' ? T('crash.report') : d.source === 'launcher.log' ? T('cm.fromLauncher') : T('crash.log');
  $('#cm-sub').textContent = src + (d.exitCode >= 0 ? ' · exit ' + d.exitCode : '');
  $('#cm-what').textContent = d.what || '';
  const ol = $('#cm-steps');
  ol.innerHTML = '';
  (d.steps || []).forEach((t) => {
    const li = document.createElement('li');
    li.textContent = t;
    ol.appendChild(li);
  });
  $('#cm-evidence').textContent = d.evidence || T('cm.noEvidence');
  const fix = $('#cm-fix');
  const label =
    d.fix === 'deps' ? T('cm.fixDeps')
    : d.fix === 'java' ? T('cm.fixJava')
    : d.fix === 'complete' ? T('cm.fixComplete')
    : '';
  if (label) {
    fix.classList.remove('hidden');
    fix.textContent = label;
    fix.disabled = false;
  } else {
    fix.classList.add('hidden');
  }
  box.classList.remove('hidden');
}

function hideCrashModal() {
  const box = $('#crash-modal');
  if (box) box.classList.add('hidden');
}


function bindUpdate() {
  const btn = $('#update-check-btn');
  if (btn) btn.addEventListener('click', () => checkUpdate(true));
}

function bindCrash() {
  const close = $('#crash-close');
  if (close) close.addEventListener('click', () => $('#crash-card').classList.add('hidden'));

  const ok = $('#cm-ok');
  const cancel = $('#cm-cancel');
  const openlog = $('#cm-openlog');
  const fixBtn = $('#cm-fix');
  if (ok) ok.addEventListener('click', hideCrashModal);
  if (cancel) cancel.addEventListener('click', hideCrashModal);
  if (openlog) openlog.addEventListener('click', () => api('/api/open', { target: 'logs' }));
  if (fixBtn) {
    fixBtn.addEventListener('click', async () => {
      const d = CRASH_DATA || {};
      fixBtn.disabled = true;
      const origin = fixBtn.textContent;
      fixBtn.textContent = T('cm.fixing');
      try {
        await api('/api/crash/fix', {
          version: (STATE && STATE.config && STATE.config.version) || '',
          fix: d.fix || '',
          mods: d.mods || [],
        });
        toast(T('cm.fixStarted'));
        hideCrashModal();
      } catch (e) {
        toast(T('cm.fixFail', { msg: String(e).slice(0, 80) }), true);
        fixBtn.disabled = false;
        fixBtn.textContent = origin;
      }
    });
  }
}

/* ---------------- 下载节点（自动测速） ---------------- */
function mirrorText(r) {
  if (!r || !r.ok) return '—';
  const ms = (v) => (v ? v + ' ms' : T('mirror.down'));
  return T('mirror.line', {
    src: r.mirror ? T('mirror.local') : T('mirror.official'),
    off: ms(r.official_ms),
    loc: ms(r.local_ms),
  });
}

async function loadMirrorHint() {
  const hint = $('#mirror-hint');
  if (!hint) return;
  let r;
  try {
    r = await api('/api/mirror');
  } catch (e) {
    return;
  }
  hint.textContent = mirrorText(r);
}

function bindMirror() {
  const btn = $('#mirror-probe');
  if (!btn) return;
  btn.addEventListener('click', async () => {
    const hint = $('#mirror-hint');
    btn.disabled = true;
    if (hint) hint.textContent = T('mirror.probing');
    try {
      const r = await api('/api/mirror/probe', {});
      if (hint) hint.textContent = mirrorText(r);
      toast(T('mirror.reprobed', { src: r.mirror ? T('mirror.local') : T('mirror.official') }));
    } catch (e) {
      if (hint) hint.textContent = T('mirror.fail');
    }
    btn.disabled = false;
  });
  loadMirrorHint();
}
