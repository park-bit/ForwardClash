const $ = id => document.getElementById(id);
let token = '';
let tab = 'home';
let locked = false;
let imageKey = '';
let toastTimer = 0;
let pairPollTimer = 0;
let overviewData = null;
let procs = [];
let phoneApps = [];
let activeThread = null;
let selectedNotifKey = '';
let notifFilter = 'all';
let notifMode = 'active';
let callListMode = 'recent';
let activeAlbum = 'all';
let viewerPhotoId = null;
let pcScreenTimer = 0;
let webcamTimer = 0;
let gyroEnabled = false;
let lastTouch = null;

function adoptToken(raw) {
  if (!raw) return false;
  let next = raw;
  try { next = decodeURIComponent(raw); } catch {}
  if (!next) return false;
  token = next;
  try {
    localStorage.setItem('ll_token', token);
    document.cookie = 'll=' + token + '; Path=/; SameSite=Strict; Max-Age=31536000';
  } catch {}
  return true;
}

try {
  const sp = new URLSearchParams(location.search);
  if (!adoptToken(location.hash.slice(1)) && !adoptToken(sp.get('t'))) {
    token = localStorage.getItem('ll_token') || '';
  }
  if (location.hash || sp.has('t')) {
    sp.delete('t');
    const qs = sp.toString();
    history.replaceState(null, '', location.pathname + (qs ? '?' + qs : ''));
  }
  if (token) document.cookie = 'll=' + token + '; Path=/; SameSite=Strict; Max-Age=31536000';
} catch {}

function deviceId() {
  let id = '';
  try { id = localStorage.getItem('fc_dev_id') || ''; } catch {}
  if (!id) {
    id = 'web-' + Math.random().toString(36).slice(2, 10) + Date.now().toString(36);
    try { localStorage.setItem('fc_dev_id', id); } catch {}
  }
  return id;
}

function detectDeviceName() {
  const ua = navigator.userAgent || '';
  const android = ua.match(/Android[^;)]*;\s*([^;)]+)/i);
  if (android && android[1]) {
    const clean = android[1].replace(/\s+Build\/.*$/i, '').trim();
    if (clean && clean !== 'K') return clean;
  }
  if (/iPhone/i.test(ua)) return 'iPhone';
  if (/iPad/i.test(ua)) return 'iPad';
  if (/Android/i.test(ua)) return 'Android Phone';
  if (/Windows/i.test(ua)) return 'Windows Browser';
  if (/Macintosh/i.test(ua)) return 'Mac Browser';
  return 'Phone Browser';
}

function say(text, kind) {
  const el = $('msg');
  el.textContent = text;
  el.className = 'show ' + (kind || 'ok');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.className = ''; }, 3400);
}

function setStatus(kind, text) {
  $('status').className = 'pill ' + kind;
  $('statusText').textContent = text;
}

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

function clear(node) {
  node.replaceChildren();
}

function initials(name) {
  const s = (name || '?').trim();
  if (!s) return '?';
  const parts = s.split(/\s+/);
  return (parts.length > 1 ? parts[0][0] + parts[1][0] : s.slice(0, 2)).toUpperCase();
}

const fmtBytes = n => n >= 1e9 ? (n / 1e9).toFixed(1) + ' GB'
  : n >= 1e6 ? (n / 1e6).toFixed(1) + ' MB'
  : Math.ceil(n / 1e3) + ' KB';

function fmtTime(sec) {
  if (!sec) return '';
  return new Date(sec * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}

function authHeaders(extra) {
  return Object.assign({ 'X-Token': token, 'X-Device-Id': deviceId() }, extra || {});
}

async function api(path, body) {
  const opts = { headers: authHeaders(), cache: 'no-store' };
  if (body !== undefined) {
    opts.method = 'POST';
    opts.body = body instanceof Blob ? body : JSON.stringify(body);
    if (!(body instanceof Blob)) opts.headers['Content-Type'] = 'application/json';
  }
  if (typeof AbortSignal !== 'undefined' && AbortSignal.timeout) opts.signal = AbortSignal.timeout(10000);
  let res;
  try {
    res = await fetch(path, opts);
  } catch {
    setStatus('off', 'Offline');
    throw new Error('Cannot reach PC');
  }
  if (!res.ok) {
    let msg = 'HTTP ' + res.status;
    try { const d = await res.json(); if (d.error) msg = d.error; } catch {}
    const err = new Error(msg);
    err.status = res.status;
    if (res.status === 401) lock();
    throw err;
  }
  setStatus('on', 'Connected');
  return res;
}

async function apiJson(path, body) {
  const r = await api(path, body);
  return r.json();
}

function lock() {
  if (locked) return;
  locked = true;
  setStatus('off', 'Not paired');
  $('pairHost').textContent = location.host;
  if (!$('devName').value) $('devName').value = detectDeviceName();
  $('auth').hidden = false;
  submitPairRequest();
  clearInterval(pairPollTimer);
  pairPollTimer = setInterval(async () => {
    if (!locked) return;
    try {
      const r = await fetch('/api/pair/poll?id=' + encodeURIComponent(deviceId()));
      const d = await r.json();
      if (d && d.status === 'approved' && d.token && adoptToken(d.token)) {
        unlock();
        say('Connected to PC');
      }
    } catch {}
  }, 1200);
}

function unlock() {
  clearInterval(pairPollTimer);
  pairPollTimer = 0;
  locked = false;
  $('auth').hidden = true;
  setStatus('on', 'Connected');
  refreshAll();
}

async function submitPairRequest() {
  const name = ($('devName').value || detectDeviceName()).trim() || 'Phone Browser';
  $('devName').value = name;
  $('authHint').textContent = 'Click "' + name + '" on your PC tray menu or Home screen to connect.';
  try {
    await fetch('/api/pair/request', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ id: deviceId(), name })
    });
  } catch {}
}

function switchTab(next) {
  tab = next;
  let heading = 'Home';
  document.querySelectorAll('.nav-btn').forEach(b => {
    const active = b.dataset.tab === next;
    b.classList.toggle('on', active);
    if (active && b.dataset.title) heading = b.dataset.title;
  });
  $('topTitle').textContent = heading;
  document.querySelectorAll('.page').forEach(p => p.classList.toggle('on', p.id === 'tab-' + next));
  if (next === 'timeline') loadTimeline();
  if (next === 'pc') loadProcesses();
  if (next === 'settings') loadDoctor();
  if (next === 'photos' && !$('pfTransfersView').hidden) loadFiles();
  if (next === 'messages' && activeThread) loadThreadMessages(activeThread);
}

document.querySelectorAll('.nav-btn').forEach(btn => {
  btn.addEventListener('click', () => switchTab(btn.dataset.tab));
});

// Theme Swatches
function applyTheme(name) {
  const active = name || 'obsidian';
  document.documentElement.setAttribute('data-theme', active);
  document.querySelectorAll('.swatch').forEach(s => s.classList.toggle('on', s.dataset.swatch === active));
  if ($('pTheme')) $('pTheme').value = active;
}

document.querySelectorAll('.swatch').forEach(btn => {
  btn.onclick = async () => {
    const next = btn.dataset.swatch;
    applyTheme(next);
    await apiJson('/api/prefs', { theme: next }).catch(() => {});
  };
});

// ------------------------------------------------------------------ Overview & Island

async function refreshAll() {
  if (locked) return;
  try {
    const [ov, devRes] = await Promise.all([apiJson('/api/overview'), apiJson('/api/devices')]);
    overviewData = ov;
    applyTheme(ov.prefs && ov.prefs.theme);
    renderDevices(devRes);
    renderIsland(ov.island);
    renderTelemetry(ov.telemetry);
    renderPhoneMedia(ov.phoneMedia);
    renderQueue(ov.queue);
    renderNotifications(ov.notifications);
    renderCalls(ov.calls);
    renderDeck(ov.deck);
    renderCaptures(ov.cameraCaptures, ov.voiceNotes);
    renderPrefs(ov.prefs, ov.permissions, devRes.devices || []);
    renderRules(ov.rules);
    if (tab === 'pc') renderTasks(ov.tasks);
  } catch {}
  refreshClip();
}

function renderIsland(isl) {
  const bar = $('islandBar');
  if (!isl || !isl.enabled) {
    bar.hidden = true;
    return;
  }
  const bits = [];
  if (isl.calls && isl.calls.length) {
    const c = isl.calls[0];
    bits.push({ kind: 'call', label: (c.name || c.number || 'Call') + ' (' + (c.state || 'active') + ')', call: c });
  }
  if (isl.otp && isl.otp.code) {
    bits.push({ kind: 'otp', label: 'OTP ' + isl.otp.code, code: isl.otp.code });
  }
  if (isl.tasks && isl.tasks.length) {
    bits.push({ kind: 'task', label: 'Task: ' + isl.tasks[0].label });
  }
  if (isl.queued > 0) {
    bits.push({ kind: 'queue', label: isl.queued + ' waiting' });
  }
  if (!bits.length) {
    bar.hidden = true;
    return;
  }
  clear(bar);
  bar.hidden = false;
  bits.forEach(item => {
    if (item.kind === 'call') {
      bar.append(el('span', 'chip warn', item.label));
      if (item.call.state === 'ringing') {
        const ans = el('button', 'primary sm', 'Answer');
        ans.onclick = () => apiJson('/api/phone/calls/action', { op: 'answer', deviceId: item.call.deviceId });
        const dec = el('button', 'danger sm', 'Decline');
        dec.onclick = () => apiJson('/api/phone/calls/action', { op: 'decline', deviceId: item.call.deviceId });
        bar.append(ans, dec);
      } else {
        const end = el('button', 'danger sm', 'Hang up');
        end.onclick = () => apiJson('/api/phone/calls/action', { op: 'hangup', deviceId: item.call.deviceId });
        bar.append(end);
      }
    } else if (item.kind === 'otp') {
      const btn = el('button', 'primary sm', 'Copy OTP ' + item.code);
      btn.onclick = () => copyText(item.code);
      bar.append(btn);
    } else {
      bar.append(el('span', 'chip', item.label));
    }
  });
}

function renderDevices(data) {
  const list = data.devices || [];
  $('activeIpNote').textContent = data.activeIp ? 'IP ' + data.activeIp : 'LAN active';
  const paired = list.find(d => d.paired) || list[0];
  if (paired) {
    $('heroAvatar').textContent = initials(paired.name);
    $('heroPhoneName').textContent = paired.name;
    const parts = [paired.transport, paired.ip || (paired.usb ? 'USB' : '')].filter(Boolean);
    $('heroPhoneSub').textContent = (paired.paired ? 'Connected' : 'Ready to connect') + (parts.length ? ' · ' + parts.join(' · ') : '');
    if (paired.battery !== undefined) {
      $('heroBatChip').hidden = false;
      $('heroBatChip').textContent = paired.battery + '% battery';
    } else {
      $('heroBatChip').hidden = true;
    }
    $('topDevPill').hidden = false;
    $('topDevPill').textContent = paired.name + (paired.battery !== undefined ? ' · ' + paired.battery + '%' : '');
  } else {
    $('heroAvatar').textContent = 'FC';
    $('heroPhoneName').textContent = 'No phone paired yet';
    $('heroPhoneSub').textContent = 'Open ForwardClash on your phone or plug USB to pair';
    $('heroBatChip').hidden = true;
    $('topDevPill').hidden = true;
  }

  const box = $('homeDevices');
  clear(box);
  if (!list.length) {
    box.append(el('div', 'empty', 'No phones visible yet. Open ForwardClash on phone or plug USB.'));
    return;
  }
  list.forEach(d => {
    const row = el('div', 'row');
    const av = el('div', 'av' + (d.paired ? ' p' : ''), initials(d.name));
    const main = el('div', 'row-main');
    const bat = d.battery !== undefined ? ' · ' + d.battery + '%' : '';
    main.append(el('div', 'row-title', d.name + bat));
    const sub = [d.transport, d.ip || (d.usb ? 'USB' : ''), d.telemetry && d.telemetry.wifi].filter(Boolean).join(' · ');
    main.append(el('div', 'row-sub', sub));
    const acts = el('div', 'row-actions');
    if (d.paired) {
      acts.append(el('span', 'chip ok', 'Connected'));
      const disc = el('button', 'ghost sm', 'Disconnect');
      disc.onclick = () => apiJson('/api/devices/disconnect', { id: d.id }).then(() => refreshAll());
      acts.append(disc);
    } else {
      const conn = el('button', 'primary sm', 'Connect');
      conn.onclick = () => apiJson('/api/devices/connect', { id: d.id }).then(() => { say('Connected ' + d.name); refreshAll(); }).catch(e => say(e.message, 'err'));
      acts.append(conn);
    }
    const rem = el('button', 'danger sm', 'Remove');
    rem.onclick = () => apiJson('/api/devices/remove', { id: d.id }).then(() => refreshAll());
    acts.append(rem);
    row.append(av, main, acts);
    box.append(row);
  });
}

function renderTelemetry(map) {
  const entries = Object.values(map || {});
  if (!entries.length) return;
  const t = entries[0];
  const ch = t.charging ? ' (Charging)' : '';
  $('telSummary').textContent = (t.battery ?? '-') + '%' + ch + ' · ' + (t.powerTier || 'standard');
  if (typeof t.volume === 'number') $('volSlider').value = String(t.volume);
  if (typeof t.brightness === 'number') $('briSlider').value = String(t.brightness);
}

// ------------------------------------------------------------------ Clipboard

async function refreshClip() {
  if (locked) return;
  try {
    const c = await apiJson('/api/clip');
    const meta = $('clipMetaBadge');
    const wrap = $('clipImgWrap');
    const entBox = $('clipEntities');
    clear(entBox);
    if (c.redacted) {
      $('clipIn').value = '';
      meta.textContent = 'Protected';
      wrap.hidden = true;
      return;
    }
    meta.textContent = c.kind === 'image' ? 'PNG ' + c.width + 'x' + c.height : (c.kind === 'text' ? c.text.length + ' chars' : 'Empty');
    if (c.kind === 'text') {
      $('clipIn').value = c.text;
      wrap.hidden = true;
      imageKey = '';
      const e = c.entities || {};
      if (e.otp) addEntityChip(entBox, 'Copy OTP ' + e.otp, () => copyText(e.otp));
      (e.urls || []).slice(0, 2).forEach(u => addEntityChip(entBox, 'Open URL', () => apiJson('/api/handoff', { url: u, target: 'pc' })));
      (e.phones || []).slice(0, 1).forEach(p => addEntityChip(entBox, 'Call ' + p, () => apiJson('/api/phone/calls/action', { op: 'dial', number: p })));
      if (e.tracking) addEntityChip(entBox, 'Track ' + e.tracking, () => copyText(e.tracking));
    } else if (c.kind === 'image') {
      $('clipIn').value = '';
      if (c.key !== imageKey) {
        imageKey = c.key;
        const r = await api('/api/clip/image');
        const blobUrl = URL.createObjectURL(await r.blob());
        $('clipInImg').src = blobUrl;
        $('clipSaveImg').href = blobUrl;
      }
      wrap.hidden = false;
    } else {
      $('clipIn').value = '';
      wrap.hidden = true;
    }
  } catch {}
}

function addEntityChip(box, label, onClick) {
  const b = el('button', 'chip action', label);
  b.type = 'button';
  b.onclick = onClick;
  box.append(b);
}

function copyText(t) {
  if (navigator.clipboard) navigator.clipboard.writeText(t).then(() => say('Copied'));
}

$('homeRefreshClip').onclick = refreshClip;
$('homeCopyBtn').onclick = () => {
  const txt = $('clipIn').value;
  if (txt) copyText(txt);
};
$('clipSendBtn').onclick = async () => {
  const text = $('clipOut').value;
  if (!text) return say('Type text first', 'err');
  await apiJson('/api/clip', { text });
  say('Updated PC clipboard');
  refreshClip();
};
$('clipPicInput').onchange = async e => {
  const f = e.target.files[0];
  if (!f) return;
  const img = new Image();
  img.onload = () => {
    const cvs = document.createElement('canvas');
    cvs.width = img.naturalWidth;
    cvs.height = img.naturalHeight;
    cvs.getContext('2d').drawImage(img, 0, 0);
    cvs.toBlob(async png => {
      await api('/api/clip/image', png);
      say('Copied picture to PC clipboard');
      refreshClip();
    }, 'image/png');
  };
  img.src = URL.createObjectURL(f);
};
$('stageExplorerFiles').onclick = async () => {
  const res = await apiJson('/api/clip/files/stage', {});
  say('Staged ' + (res.staged || 0) + ' copied file(s) for phone');
};

// ------------------------------------------------------------------ Phone Toggles, Media, Handoff

document.querySelectorAll('[data-ptoggle]').forEach(btn => {
  btn.onclick = async () => {
    await apiJson('/api/phone/toggle', { kind: btn.dataset.ptoggle, value: btn.dataset.val || 'toggle' });
    say('Sent ' + btn.dataset.ptoggle + ' toggle');
  };
});
$('volSlider').onchange = e => apiJson('/api/phone/toggle', { kind: 'volume', value: Number(e.target.value) });
$('briSlider').onchange = e => apiJson('/api/phone/toggle', { kind: 'brightness', value: Number(e.target.value) });
$('btnRingPhone').onclick = () => apiJson('/api/phone/ring', {}).then(() => say('Ringing phone'));
$('btnStopRing').onclick = () => apiJson('/api/phone/ring', { stop: true }).then(() => say('Stopped ringing'));
$('btnRefreshDevices').onclick = refreshAll;
$('btnRefreshOverview').onclick = refreshAll;
$('btnMirrorQuick').onclick = () => apiJson('/api/mirror', {}).then(() => say('Launched screen mirror')).catch(e => say(e.message, 'err'));
$('homeOpenAlertsBtn').onclick = () => switchTab('notifications');

$('handoffPhoneBtn').onclick = async () => {
  const url = $('handoffUrl').value.trim();
  if (!url) return;
  await apiJson('/api/handoff', { url, target: 'phone' });
  say('Sent link to phone');
};
$('handoffPcBtn').onclick = async () => {
  const url = $('handoffUrl').value.trim();
  if (!url) return;
  await apiJson('/api/handoff', { url, target: 'pc' });
  say('Opened link on PC');
};

document.querySelectorAll('[data-mtarget]').forEach(btn => {
  btn.onclick = () => apiJson('/api/media/cmd', { target: btn.dataset.mtarget, action: btn.dataset.mact }).then(() => say('Sent media command'));
});

function renderPhoneMedia(map) {
  const items = Object.values(map || {});
  if (!items.length) return;
  const m = items[0];
  $('pmTitle').textContent = m.title || 'Nothing playing';
  $('pmArtist').textContent = [m.artist, m.package].filter(Boolean).join(' · ') || 'Phone media';
}

function renderQueue(items) {
  const box = $('offlineQueueList');
  clear(box);
  if (!items || !items.length) {
    box.append(el('div', 'empty', 'No offline items waiting'));
    return;
  }
  items.forEach(it => {
    const row = el('div', 'row');
    const main = el('div', 'row-main');
    main.append(el('div', 'row-title', it.title), el('div', 'row-sub', it.kind + ' · ' + it.status));
    const cancel = el('button', 'ghost sm', 'Cancel');
    cancel.onclick = () => apiJson('/api/queue/cancel', { id: it.id }).then(() => refreshAll());
    row.append(main, cancel);
    box.append(row);
  });
}

$('camSnapBtn').onclick = () => apiJson('/api/camera/request', { mode: 'photo' }).then(() => say('Requested phone camera shot'));
$('camScanBtn').onclick = () => apiJson('/api/camera/request', { mode: 'scan' }).then(() => say('Requested document scan'));
$('voiceRecBtn').onclick = () => apiJson('/api/camera/request', { mode: 'voice' }).then(() => say('Requested phone voice note'));

// ------------------------------------------------------------------ Notifications (Split View + Home Preview)

function renderNotifications(snap) {
  if (!snap) return;
  const active = snap.active || [];
  const hist = snap.history || [];
  const badge = $('badgeNotif');
  badge.hidden = active.length === 0;
  badge.textContent = String(active.length);

  // Home recent alerts preview
  const homeAlerts = $('homeRecentAlerts');
  clear(homeAlerts);
  if (!active.length) {
    homeAlerts.append(el('div', 'empty', 'No active phone notifications'));
  } else {
    active.slice(0, 3).forEach(n => {
      const row = el('div', 'row');
      row.append(el('div', 'av p', initials(n.app || n.title || 'A')));
      const main = el('div', 'row-main');
      main.append(el('div', 'row-title', (n.title || n.app || 'Alert')), el('div', 'row-sub', n.text || ''));
      row.append(main);
      if (n.otp) {
        const b = el('button', 'primary sm', 'Copy ' + n.otp);
        b.onclick = () => copyText(n.otp);
        row.append(b);
      }
      homeAlerts.append(row);
    });
  }

  const otpEl = $('otpHighlight');
  if (snap.latestOtp && snap.latestOtp.code) {
    otpEl.hidden = false;
    clear(otpEl);
    otpEl.append(el('strong', '', 'Verification code: ' + snap.latestOtp.code));
    const cp = el('button', 'primary sm', 'Copy OTP');
    cp.onclick = () => copyText(snap.latestOtp.code);
    otpEl.append(cp);
  } else {
    otpEl.hidden = true;
  }

  const q = $('notifSearch').value.trim().toLowerCase();
  const src = notifMode === 'history' ? hist : active;
  const filtered = src.filter(n => {
    if (notifFilter === 'messages' && !n.canReply) return false;
    if (notifFilter === 'codes' && !n.otp) return false;
    if (!q) return true;
    return ((n.app || '') + ' ' + (n.title || '') + ' ' + (n.text || '')).toLowerCase().includes(q);
  });

  const feed = $('notifFeed');
  clear(feed);
  if (!filtered.length) {
    feed.append(el('div', 'empty', notifMode === 'history' ? 'No dismissed notifications yet' : 'No matching notifications'));
    $('notifDetailEmpty').hidden = false;
    $('notifDetailBody').hidden = true;
    return;
  }

  let selected = filtered.find(n => (n.key || String(n.ts) + n.title) === selectedNotifKey);
  if (!selected) {
    selected = filtered[0];
    selectedNotifKey = selected.key || String(selected.ts) + selected.title;
  }

  filtered.forEach(n => {
    const k = n.key || String(n.ts) + n.title;
    const item = el('button', 'feed-item' + (k === selectedNotifKey ? ' on' : ''));
    item.type = 'button';
    const av = el('div', 'av' + (k === selectedNotifKey ? ' p' : ''), initials(n.app || n.title || 'A'));
    const tx = el('div', 'tx');
    const h = el('h5');
    h.append(document.createTextNode(n.title || n.app || 'Notification'), el('span', '', fmtTime(n.ts)));
    tx.append(h, el('p', '', (n.app || '') + (n.text ? ' · ' + n.text : '')));
    item.append(av, tx);
    item.onclick = () => {
      selectedNotifKey = k;
      renderNotifications(overviewData.notifications);
    };
    feed.append(item);
  });

  renderNotifDetail(selected);
}

function renderNotifDetail(n) {
  if (!n) {
    $('notifDetailEmpty').hidden = false;
    $('notifDetailBody').hidden = true;
    return;
  }
  $('notifDetailEmpty').hidden = true;
  const body = $('notifDetailBody');
  body.hidden = false;
  clear(body);

  const head = el('div', 'detail-head');
  head.append(el('div', 'av p', initials(n.app || n.title || 'A')));
  const meta = el('div');
  meta.append(el('h3', '', n.title || n.app || 'Notification'));
  meta.append(el('span', 'hint', [n.app, n.deviceName, fmtTime(n.ts)].filter(Boolean).join(' · ')));
  head.append(meta, el('div', 'grow'));
  if (notifMode === 'active') {
    const dis = el('button', 'ghost sm', 'Dismiss on phone');
    dis.onclick = () => apiJson('/api/phone/notifications/action', { op: 'dismiss', key: n.key, deviceId: n.deviceId }).then(() => refreshAll());
    head.append(dis);
  }
  body.append(head);

  const content = el('div', 'detail-content');
  if (n.otp) {
    const otpBox = el('div', 'otp-banner');
    otpBox.append(el('strong', '', 'Code: ' + n.otp));
    const cp = el('button', 'primary sm', 'Copy code');
    cp.onclick = () => copyText(n.otp);
    otpBox.append(cp);
    content.append(otpBox);
  }
  const msgCard = el('div', 'card');
  msgCard.append(el('div', 'row-title', n.title || n.app || ''), el('div', '', n.text || '(No text body)'));
  if (notifMode === 'active' && (n.actions || []).length) {
    const actRow = el('div', 'btn-row');
    n.actions.forEach((title, idx) => {
      const ab = el('button', 'tonal sm', title);
      ab.onclick = () => apiJson('/api/phone/notifications/action', { op: 'action', key: n.key, deviceId: n.deviceId, actionIndex: idx, actionTitle: title }).then(() => say('Triggered: ' + title));
      actRow.append(ab);
    });
    msgCard.append(actRow);
  }
  content.append(msgCard);
  body.append(content);

  if (notifMode === 'active' && n.canReply) {
    const comp = el('div', 'composer');
    const rep = el('input');
    rep.placeholder = 'Reply to ' + (n.title || n.app || 'sender') + '...';
    const send = el('button', 'send-btn');
    send.type = 'button';
    send.innerHTML = '<svg><use href="#i-send"/></svg>';
    const doSend = async () => {
      if (!rep.value.trim()) return;
      await apiJson('/api/phone/notifications/action', { op: 'reply', key: n.key, deviceId: n.deviceId, text: rep.value });
      rep.value = '';
      say('Reply sent');
    };
    send.onclick = doSend;
    rep.onkeydown = e => { if (e.key === 'Enter') { e.preventDefault(); doSend(); } };
    comp.append(rep, send);
    body.append(comp, el('div', 'via', 'Replies are sent through ' + (n.app || 'the app') + ' on your phone'));
  }
}

$('nfAll').onclick = () => setNotifFilter('all');
$('nfMsg').onclick = () => setNotifFilter('messages');
$('nfCode').onclick = () => setNotifFilter('codes');
function setNotifFilter(f) {
  notifFilter = f;
  $('nfAll').classList.toggle('on', f === 'all');
  $('nfMsg').classList.toggle('on', f === 'messages');
  $('nfCode').classList.toggle('on', f === 'codes');
  overviewData && renderNotifications(overviewData.notifications);
}

$('notifSearch').oninput = () => overviewData && renderNotifications(overviewData.notifications);
$('notifModeActive').onclick = () => {
  notifMode = 'active';
  $('notifModeActive').classList.add('on');
  $('notifModeHist').classList.remove('on');
  overviewData && renderNotifications(overviewData.notifications);
};
$('notifModeHist').onclick = () => {
  notifMode = 'history';
  $('notifModeHist').classList.add('on');
  $('notifModeActive').classList.remove('on');
  overviewData && renderNotifications(overviewData.notifications);
};
$('notifClearAll').onclick = () => apiJson('/api/phone/notifications/action', { op: 'clear_all' }).then(() => refreshAll());

// ------------------------------------------------------------------ Messages (Split Inbox)

async function loadThreads() {
  try {
    const snap = await apiJson('/api/phone/messages/thread');
    const q = $('msgFilter').value.trim().toLowerCase();
    const list = $('msgThreads');
    clear(list);
    const threads = (snap.threads || []).filter(t => !q || ((t.name || '') + ' ' + (t.address || '') + ' ' + (t.snippet || '')).toLowerCase().includes(q));
    if (!threads.length) {
      list.append(el('div', 'empty', 'No conversations yet. Click Sync above.'));
      return;
    }
    threads.forEach(t => {
      const isCur = activeThread && activeThread.threadId === t.threadId;
      const item = el('button', 'feed-item' + (isCur ? ' on' : ''));
      item.type = 'button';
      item.append(el('div', 'av' + (isCur ? ' p' : ''), initials(t.name || t.address || 'C')));
      const tx = el('div', 'tx');
      const h = el('h5');
      h.append(document.createTextNode(t.name || t.address || 'Chat'), el('span', '', t.app || 'SMS'));
      tx.append(h, el('p', '', t.snippet || ''));
      item.append(tx);
      item.onclick = () => openThread(t);
      list.append(item);
    });
  } catch {}
}

async function openThread(t) {
  activeThread = t;
  $('msgThreadAv').textContent = initials(t.name || t.address || 'C');
  $('msgThreadTitle').textContent = t.name || t.address || 'Conversation';
  $('msgThreadApp').textContent = (t.app || 'SMS') + (t.address ? ' · ' + t.address : '');
  $('msgViaNote').textContent = 'Sent via ' + (t.app || 'SMS') + ' on your phone';
  $('msgCallPersonBtn').hidden = !(t.address && /\d/.test(t.address));
  $('msgCallPersonBtn').onclick = () => apiJson('/api/phone/calls/action', { op: 'dial', number: t.address }).then(() => say('Dialing ' + t.address));
  loadThreads();
  await loadThreadMessages(t);
}

async function loadThreadMessages(t) {
  const qs = '?id=' + encodeURIComponent(t.threadId || '') + '&deviceId=' + encodeURIComponent(t.deviceId || '');
  const data = await apiJson('/api/phone/messages/thread' + qs);
  const body = $('msgBody');
  clear(body);
  const msgs = data.messages || [];
  if (!msgs.length) {
    body.append(el('div', 'empty', 'Loading messages from phone...'));
    return;
  }
  msgs.forEach(m => {
    const b = el('div', 'bubble' + (m.outgoing ? ' me' : ''));
    b.append(document.createTextNode(m.text || ''), el('small', '', fmtTime(m.ts)));
    body.append(b);
  });
  body.scrollTop = body.scrollHeight;
}

$('msgSyncBtn').onclick = () => apiJson('/api/phone/messages/send', { op: 'sync' }).then(() => { setTimeout(loadThreads, 1500); say('Syncing SMS'); });
$('msgFilter').oninput = loadThreads;
$('msgNewBtn').onclick = () => { $('newMsgBar').hidden = !$('newMsgBar').hidden; };
$('newMsgCancel').onclick = () => { $('newMsgBar').hidden = true; };
$('newMsgSendBtn').onclick = async () => {
  const address = $('newMsgTo').value.trim();
  const text = $('newMsgText').value.trim();
  if (!address || !text) return;
  await apiJson('/api/phone/messages/send', { op: 'send', address, text });
  $('newMsgText').value = '';
  $('newMsgBar').hidden = true;
  say('Queued SMS to ' + address);
};
async function sendThreadReply() {
  if (!activeThread) return say('Pick a conversation first', 'err');
  const text = $('msgComposer').value.trim();
  if (!text) return;
  const isChat = activeThread.app && activeThread.app !== 'SMS' && activeThread.notifKey;
  await apiJson('/api/phone/messages/send', {
    op: isChat ? 'reply_chat' : 'send',
    deviceId: activeThread.deviceId || '*',
    address: activeThread.address || '',
    threadId: activeThread.threadId || '',
    key: activeThread.notifKey || '',
    text,
  });
  $('msgComposer').value = '';
  say('Sent');
  setTimeout(() => loadThreadMessages(activeThread), 1200);
}
$('msgSendBtn').onclick = sendThreadReply;
$('msgComposer').onkeydown = e => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); sendThreadReply(); } };

// ------------------------------------------------------------------ Calls & Contacts (Split View)

$('callTabRecent').onclick = () => setCallListMode('recent');
$('callTabContacts').onclick = () => setCallListMode('contacts');
function setCallListMode(m) {
  callListMode = m;
  $('callTabRecent').classList.toggle('on', m === 'recent');
  $('callTabContacts').classList.toggle('on', m === 'contacts');
  $('callLogList').hidden = m !== 'recent';
  $('contactsList').hidden = m !== 'contacts';
}

function renderCalls(c) {
  if (!c) return;
  const active = c.active || [];
  const badge = $('badgeCall');
  badge.hidden = active.length === 0;

  const card = $('activeCallCard');
  if (active.length) {
    const call = active[0];
    card.hidden = false;
    clear(card);
    card.append(el('strong', '', (call.state === 'ringing' ? 'Incoming call: ' : 'Active call: ') + (call.name || call.number || 'Unknown')));
    const acts = el('div', 'btn-row');
    if (call.state === 'ringing') {
      const a = el('button', 'primary sm', 'Answer');
      a.onclick = () => apiJson('/api/phone/calls/action', { op: 'answer', deviceId: call.deviceId });
      const d = el('button', 'danger sm', 'Decline');
      d.onclick = () => apiJson('/api/phone/calls/action', { op: 'decline', deviceId: call.deviceId });
      acts.append(a, d);
    } else {
      const s = el('button', 'ghost sm', 'Speaker');
      s.onclick = () => apiJson('/api/phone/calls/action', { op: 'speaker', deviceId: call.deviceId });
      const m = el('button', 'ghost sm', 'Mute');
      m.onclick = () => apiJson('/api/phone/calls/action', { op: 'mute', deviceId: call.deviceId });
      const h = el('button', 'danger sm', 'Hang up');
      h.onclick = () => apiJson('/api/phone/calls/action', { op: 'hangup', deviceId: call.deviceId });
      acts.append(s, m, h);
    }
    card.append(acts);
  } else {
    card.hidden = true;
  }

  const q = $('contactSearch').value.trim().toLowerCase();
  const logBox = $('callLogList');
  clear(logBox);
  const logs = (c.logs || []).filter(e => !q || ((e.name || '') + ' ' + (e.number || '')).toLowerCase().includes(q));
  if (!logs.length) logBox.append(el('div', 'empty', 'No call log yet'));
  logs.slice(0, 50).forEach(entry => {
    const item = el('div', 'feed-item');
    item.append(el('div', 'av', initials(entry.name || entry.number || '?')));
    const tx = el('div', 'tx');
    const h = el('h5');
    h.append(document.createTextNode(entry.name || entry.number || 'Unknown'), el('span', '', entry.kind || ''));
    tx.append(h, el('p', '', [entry.number, entry.duration ? entry.duration + 's' : ''].filter(Boolean).join(' · ')));
    const cb = el('button', 'tonal sm', 'Call');
    cb.onclick = e => { e.stopPropagation(); apiJson('/api/phone/calls/action', { op: 'dial', number: entry.number }); };
    item.append(tx, cb);
    item.onclick = () => {
      $('dialInput').value = entry.number || '';
      $('dialMatchedCard').hidden = false;
      $('dialMatchedName').textContent = entry.name || entry.number || 'Unknown';
      $('dialMatchedSub').textContent = entry.number || '';
    };
    logBox.append(item);
  });

  renderContacts(c.contacts || []);
}

function renderContacts(contacts) {
  const q = $('contactSearch').value.trim().toLowerCase();
  const box = $('contactsList');
  clear(box);
  const rows = contacts.filter(c => !q || ((c.name || '') + ' ' + (c.number || '')).toLowerCase().includes(q));
  if (!rows.length) {
    box.append(el('div', 'empty', 'No contacts matching filter'));
    return;
  }
  rows.slice(0, 80).forEach(c => {
    const item = el('div', 'feed-item');
    item.append(el('div', 'av p', initials(c.name || '?')));
    const tx = el('div', 'tx');
    tx.append(el('h5', '', c.name || 'Contact'), el('p', '', c.number || ''));
    const callB = el('button', 'tonal sm', 'Call');
    callB.onclick = e => { e.stopPropagation(); apiJson('/api/phone/calls/action', { op: 'dial', number: c.number }); };
    const smsB = el('button', 'ghost sm', 'Text');
    smsB.onclick = e => {
      e.stopPropagation();
      switchTab('messages');
      $('newMsgBar').hidden = false;
      $('newMsgTo').value = c.number || '';
    };
    item.append(tx, callB, smsB);
    item.onclick = () => {
      $('dialInput').value = c.number || '';
      $('dialMatchedCard').hidden = false;
      $('dialMatchedName').textContent = c.name || 'Contact';
      $('dialMatchedSub').textContent = c.number || '';
    };
    box.append(item);
  });
}

document.querySelectorAll('.kbtn').forEach(b => { b.onclick = () => { $('dialInput').value += b.textContent; }; });
$('dialClearBtn').onclick = () => { $('dialInput').value = ''; $('dialMatchedCard').hidden = true; };
$('dialBtn').onclick = async () => {
  const number = $('dialInput').value.trim();
  if (!number) return;
  await apiJson('/api/phone/calls/action', { op: 'dial', number });
  say('Dialing ' + number + ' on phone');
};
$('contactSearch').oninput = () => overviewData && overviewData.calls && renderCalls(overviewData.calls);
$('callSyncBtn').onclick = () => apiJson('/api/phone/calls/action', { op: 'sync' }).then(() => setTimeout(refreshAll, 1200));

// ------------------------------------------------------------------ Photos & Files

function setPhotosSubtab(which) {
  $('pfPhotosView').hidden = which !== 'photos';
  $('pfStorageView').hidden = which !== 'storage';
  $('pfTransfersView').hidden = which !== 'transfers';
  $('pfTabPhotos').className = which === 'photos' ? 'on' : '';
  $('pfTabStorage').className = which === 'storage' ? 'on' : '';
  $('pfTabTransfers').className = which === 'transfers' ? 'on' : '';
  if (which === 'transfers') loadFiles();
}
$('pfTabPhotos').onclick = () => setPhotosSubtab('photos');
$('pfTabStorage').onclick = () => setPhotosSubtab('storage');
$('pfTabTransfers').onclick = () => setPhotosSubtab('transfers');

document.querySelectorAll('.album-btn').forEach(b => {
  b.onclick = () => {
    activeAlbum = b.dataset.album;
    document.querySelectorAll('.album-btn').forEach(x => x.classList.toggle('primary', x === b));
    loadPhonePhotos();
  };
});

async function loadPhonePhotos() {
  const grid = $('photosGrid');
  clear(grid);
  grid.append(el('div', 'empty', 'Requesting photos from phone...'));
  try {
    const data = await apiJson('/api/phone/photos?album=' + encodeURIComponent(activeAlbum) + '&limit=60');
    clear(grid);
    const items = data.items || [];
    if (!items.length) {
      grid.append(el('div', 'empty', 'No photos in this album'));
      return;
    }
    items.forEach(p => {
      const tile = el('div', 'photo-tile');
      const img = document.createElement('img');
      img.alt = p.name || 'Photo';
      loadAuthImg(img, '/api/phone/photo/thumb?id=' + encodeURIComponent(p.id));
      tile.append(img);
      tile.onclick = () => openPhotoViewer(p);
      grid.append(tile);
    });
  } catch (e) {
    clear(grid);
    grid.append(el('div', 'empty', e.message));
  }
}

async function loadAuthImg(imgEl, url) {
  try {
    const r = await api(url);
    imgEl.src = URL.createObjectURL(await r.blob());
  } catch {}
}

function openPhotoViewer(p) {
  viewerPhotoId = p.id;
  $('viewerTitle').textContent = p.name || 'Photo';
  $('viewer').hidden = false;
  loadAuthImg($('viewerImg'), '/api/phone/photo/full?id=' + encodeURIComponent(p.id));
}
$('viewerCloseBtn').onclick = () => { $('viewer').hidden = true; };
$('viewerSaveBtn').onclick = async () => {
  if (!viewerPhotoId) return;
  const r = await api('/api/phone/photo/full?id=' + encodeURIComponent(viewerPhotoId));
  const a = document.createElement('a');
  a.href = URL.createObjectURL(await r.blob());
  a.download = $('viewerTitle').textContent || 'photo.jpg';
  a.click();
};
$('viewerTrashBtn').onclick = async () => {
  if (!viewerPhotoId) return;
  await apiJson('/api/phone/photo/action', { op: 'trash', id: viewerPhotoId });
  $('viewer').hidden = true;
  say('Moved photo to trash');
  loadPhonePhotos();
};
$('loadPhotosBtn').onclick = loadPhonePhotos;

async function browsePhoneStorage(path) {
  $('storPathInput').value = path;
  const box = $('storEntries');
  clear(box);
  box.append(el('div', 'empty', 'Loading folder...'));
  try {
    const data = await apiJson('/api/phone/storage?path=' + encodeURIComponent(path));
    clear(box);
    const items = data.entries || [];
    if (!items.length) box.append(el('div', 'empty', 'Folder empty'));
    items.forEach(item => {
      const row = el('div', 'row');
      const main = el('div', 'row-main');
      main.append(el('div', 'row-title', (item.isDir ? '[Folder] ' : '') + item.name), el('div', 'row-sub', item.isDir ? 'Directory' : fmtBytes(item.size || 0)));
      const acts = el('div', 'row-actions');
      if (item.isDir) {
        const open = el('button', 'ghost sm', 'Open');
        open.onclick = () => browsePhoneStorage(item.path);
        acts.append(open);
      } else {
        const dl = el('button', 'primary sm', 'Download');
        dl.onclick = async () => {
          const r = await api('/api/phone/storage/download?path=' + encodeURIComponent(item.path));
          const a = document.createElement('a');
          a.href = URL.createObjectURL(await r.blob());
          a.download = item.name;
          a.click();
        };
        acts.append(dl);
      }
      row.append(main, acts);
      box.append(row);
    });
  } catch (e) {
    clear(box);
    box.append(el('div', 'empty', e.message));
  }
}
$('storGoBtn').onclick = () => browsePhoneStorage($('storPathInput').value.trim() || '/sdcard');
$('storUpBtn').onclick = () => {
  const cur = $('storPathInput').value.replace(/\/+$/, '');
  const idx = cur.lastIndexOf('/');
  browsePhoneStorage(idx > 0 ? cur.slice(0, idx) : '/sdcard');
};
$('storMkdirBtn').onclick = async () => {
  const name = prompt('New folder name');
  if (!name) return;
  const path = $('storPathInput').value.replace(/\/+$/, '') + '/' + name.trim();
  await apiJson('/api/phone/storage/action', { op: 'mkdir', path });
  browsePhoneStorage($('storPathInput').value);
};

async function loadFiles() {
  try {
    const data = await apiJson('/api/files/all');
    $('inboxDirLabel').textContent = data.inboxDir || '';
    renderFileList($('outboxList'), data.outbox || [], 'outbox');
    renderFileList($('inboxList'), data.inbox || [], 'inbox');
    renderLocalSend(data.localSend || []);
  } catch {}
}

function renderFileList(box, list, boxKind) {
  clear(box);
  if (!list.length) {
    box.append(el('div', 'empty', 'No files'));
    return;
  }
  list.forEach(f => {
    const row = el('div', 'row');
    const main = el('div', 'row-main');
    main.append(el('div', 'row-title', f.name), el('div', 'row-sub', fmtBytes(f.size)));
    const acts = el('div', 'row-actions');
    const dl = el('a', 'btn primary sm', 'Download');
    dl.href = '/api/download?box=' + boxKind + '&name=' + encodeURIComponent(f.name);
    dl.download = f.name;
    const del = el('button', 'ghost sm', 'Delete');
    del.onclick = () => apiJson('/api/files/delete', { name: f.name, box: boxKind }).then(loadFiles);
    acts.append(dl, del);
    row.append(main, acts);
    box.append(row);
  });
}

function renderLocalSend(peers) {
  const box = $('localsendList');
  clear(box);
  if (!peers.length) {
    box.append(el('div', 'empty', 'No LocalSend peers discovered yet'));
    return;
  }
  peers.forEach(p => {
    const row = el('div', 'row');
    const main = el('div', 'row-main');
    main.append(el('div', 'row-title', p.alias), el('div', 'row-sub', p.ip + ':' + p.port + ' (' + p.protocol + ')'));
    box.append(row);
    row.append(main);
  });
}

$('up').onchange = e => uploadFiles(e.target.files);
$('upDrop').ondragover = e => { e.preventDefault(); $('upDrop').classList.add('over'); };
$('upDrop').ondragleave = () => $('upDrop').classList.remove('over');
$('upDrop').ondrop = e => { e.preventDefault(); $('upDrop').classList.remove('over'); uploadFiles(e.dataTransfer.files); };

function uploadFiles(files) {
  const list = Array.from(files || []);
  if (!list.length) return;
  let i = 0;
  function next() {
    if (i >= list.length) {
      $('upBox').hidden = true;
      say('Uploaded ' + list.length + ' file(s)');
      loadFiles();
      return;
    }
    const f = list[i++];
    $('upBox').hidden = false;
    $('upName').textContent = f.name;
    const xhr = new XMLHttpRequest();
    xhr.open('POST', '/api/upload?name=' + encodeURIComponent(f.name));
    xhr.setRequestHeader('X-Token', token);
    xhr.upload.onprogress = ev => {
      if (ev.lengthComputable) {
        $('bar').value = ev.loaded / ev.total;
        $('upPct').textContent = Math.round((ev.loaded / ev.total) * 100) + '%';
      }
    };
    xhr.onload = next;
    xhr.onerror = () => say('Upload failed', 'err');
    xhr.send(f);
  }
  next();
}
$('refreshFilesBtn').onclick = loadFiles;

async function browsePcFolder(path) {
  try {
    const data = await apiJson('/api/pc/browse?path=' + encodeURIComponent(path || ''));
    $('pcPathInput').value = data.path || '';
    const roots = $('pcRoots');
    clear(roots);
    (data.roots || []).forEach(r => {
      const b = el('button', 'ghost sm', r.label);
      b.onclick = () => browsePcFolder(r.path);
      roots.append(b);
    });
    const list = $('pcEntries');
    clear(list);
    (data.entries || []).forEach(ent => {
      const row = el('div', 'row');
      const main = el('div', 'row-main');
      main.append(el('div', 'row-title', (ent.isDir ? '[Folder] ' : '') + ent.name), el('div', 'row-sub', ent.isDir ? '' : fmtBytes(ent.size)));
      const acts = el('div', 'row-actions');
      if (ent.isDir) {
        const op = el('button', 'ghost sm', 'Open');
        op.onclick = () => browsePcFolder(ent.path);
        acts.append(op);
      } else {
        const dl = el('a', 'btn primary sm', 'Download');
        dl.href = '/api/pc/file?path=' + encodeURIComponent(ent.path);
        dl.download = ent.name;
        acts.append(dl);
      }
      row.append(main, acts);
      list.append(row);
    });
  } catch (e) {
    say(e.message, 'err');
  }
}
$('pcBrowseBtn').onclick = () => browsePcFolder($('pcPathInput').value);
$('pcUpBtn').onclick = () => {
  const cur = $('pcPathInput').value;
  const idx = Math.max(cur.lastIndexOf('\\'), cur.lastIndexOf('/'));
  if (idx > 2) browsePcFolder(cur.slice(0, idx));
};

// ------------------------------------------------------------------ Mirror, Apps, Webcam, Type

$('mirrorGoBtn').onclick = async () => {
  const body = {
    fps: Number($('mFps').value),
    maxSize: Number($('mSize').value),
    port: $('mPort').value.trim(),
    pairPort: $('mPairPort').value.trim(),
    code: $('mCode').value.trim(),
    screenOff: $('mScreenOff').checked,
    stayAwake: $('mStayAwake').checked,
    noAudio: $('mNoAudio').checked,
    record: $('mRecord').checked,
  };
  await apiJson('/api/mirror', body);
  say('Screen mirror launched');
};

$('typeSendBtn').onclick = async () => {
  const text = $('typePhoneBox').value;
  if (!text) return;
  await apiJson('/api/phone/type', { text, enter: false });
  say('Sent text to phone');
};
$('typeSendEnterBtn').onclick = async () => {
  const text = $('typePhoneBox').value;
  await apiJson('/api/phone/type', { text, enter: true });
  $('typePhoneBox').value = '';
  say('Sent + Enter');
};
$('typePastePcBtn').onclick = () => {
  if ($('clipIn').value) $('typePhoneBox').value = $('clipIn').value;
};

$('loadAppsBtn').onclick = async () => {
  const data = await apiJson('/api/phone/apps?refresh=1');
  phoneApps = data.apps || [];
  renderPhoneApps();
};
$('appSearch').oninput = renderPhoneApps;

function renderPhoneApps() {
  const q = $('appSearch').value.trim().toLowerCase();
  const box = $('phoneAppsList');
  clear(box);
  const rows = phoneApps.filter(a => !q || ((a.label || '') + ' ' + (a.package || '')).toLowerCase().includes(q));
  if (!rows.length) {
    box.append(el('div', 'empty', 'No apps loaded yet'));
    return;
  }
  rows.forEach(a => {
    const row = el('div', 'row');
    row.append(el('div', 'av p', initials(a.label || a.package)));
    const main = el('div', 'row-main');
    main.append(el('div', 'row-title', a.label || a.package), el('div', 'row-sub', a.package));
    const open = el('button', 'primary sm', 'Open Window');
    open.onclick = () => apiJson('/api/mirror', { startApp: a.package }).then(() => say('Opening ' + a.label)).catch(e => say(e.message, 'err'));
    row.append(main, open);
    box.append(row);
  });
}

$('webcamStartBtn').onclick = async () => {
  await apiJson('/api/camera/request', { mode: 'webcam_start' });
  $('webcamWrap').hidden = false;
  clearInterval(webcamTimer);
  webcamTimer = setInterval(() => loadAuthImg($('webcamImg'), '/api/webcam/frame.jpg?ts=' + Date.now()), 250);
  say('Webcam started on phone');
};
$('webcamStopBtn').onclick = async () => {
  clearInterval(webcamTimer);
  $('webcamWrap').hidden = true;
  await apiJson('/api/camera/request', { mode: 'webcam_stop' });
};

function renderCaptures(caps, voices) {
  const cbox = $('capturesList');
  clear(cbox);
  if (!caps || !caps.length) cbox.append(el('div', 'empty', 'No camera shots yet'));
  else caps.slice(0, 10).forEach(c => {
    const row = el('div', 'row');
    row.append(el('div', 'row-title', c.name + ' (' + c.mode + ')'));
    const dl = el('a', 'btn ghost sm', 'Open');
    dl.href = '/api/download?box=inbox&name=' + encodeURIComponent(c.path);
    row.append(dl);
    cbox.append(row);
  });

  const vbox = $('voiceList');
  clear(vbox);
  if (!voices || !voices.length) vbox.append(el('div', 'empty', 'No voice recordings yet'));
  else voices.slice(0, 10).forEach(v => {
    const row = el('div', 'row');
    row.append(el('div', 'row-title', v.name));
    const dl = el('a', 'btn ghost sm', 'Download');
    dl.href = '/api/download?box=inbox&name=' + encodeURIComponent(v.path);
    row.append(dl);
    vbox.append(row);
  });
}

// ------------------------------------------------------------------ Remote Input, Screen View, Deck

const pad = $('touchpad');
pad.addEventListener('pointerdown', e => { lastTouch = { x: e.clientX, y: e.clientY, moved: false }; });
pad.addEventListener('pointermove', e => {
  if (!lastTouch) return;
  const dx = Math.round((e.clientX - lastTouch.x) * 1.8);
  const dy = Math.round((e.clientY - lastTouch.y) * 1.8);
  if (Math.abs(dx) > 0 || Math.abs(dy) > 0) {
    lastTouch.moved = true;
    lastTouch.x = e.clientX;
    lastTouch.y = e.clientY;
    apiJson('/api/remote/input', { kind: 'move', dx, dy }).catch(() => {});
  }
});
pad.addEventListener('pointerup', () => {
  if (lastTouch && !lastTouch.moved) {
    apiJson('/api/remote/input', { kind: 'click', button: 'left', action: 'click' }).catch(e => say(e.message, 'err'));
  }
  lastTouch = null;
});

$('padLeft').onclick = () => apiJson('/api/remote/input', { kind: 'click', button: 'left', action: 'click' }).catch(e => say(e.message, 'err'));
$('padMiddle').onclick = () => apiJson('/api/remote/input', { kind: 'click', button: 'middle', action: 'click' }).catch(e => say(e.message, 'err'));
$('padRight').onclick = () => apiJson('/api/remote/input', { kind: 'click', button: 'right', action: 'click' }).catch(e => say(e.message, 'err'));
$('padScrollUp').onclick = () => apiJson('/api/remote/input', { kind: 'scroll', dy: 120 });
$('padScrollDn').onclick = () => apiJson('/api/remote/input', { kind: 'scroll', dy: -120 });

document.querySelectorAll('.deck-key').forEach(b => {
  b.onclick = () => apiJson('/api/remote/input', { kind: 'key', key: b.dataset.k, mods: [] }).catch(e => say(e.message, 'err'));
});
$('remoteTypeBtn').onclick = () => {
  const txt = $('remoteTypeInput').value;
  if (!txt) return;
  apiJson('/api/remote/input', { kind: 'text', text: txt }).then(() => { $('remoteTypeInput').value = ''; }).catch(e => say(e.message, 'err'));
};

$('gyroToggle').onchange = e => { gyroEnabled = e.target.checked; };
addEventListener('devicemotion', e => {
  if (!gyroEnabled || !e.rotationRate) return;
  const dx = Math.round(-(e.rotationRate.beta || 0) * 0.45);
  const dy = Math.round(-(e.rotationRate.alpha || 0) * 0.45);
  if (dx || dy) apiJson('/api/remote/input', { kind: 'move', dx, dy }).catch(() => {});
});

$('pcViewToggle').onclick = () => {
  if (pcScreenTimer) {
    clearInterval(pcScreenTimer);
    pcScreenTimer = 0;
    $('pcViewToggle').textContent = 'Start Live View';
    return;
  }
  $('pcScreenImg').hidden = false;
  $('pcScreenIdle').hidden = true;
  $('pcViewToggle').textContent = 'Stop View';
  const tickScreen = () => loadAuthImg($('pcScreenImg'), '/api/pc/screen.png?w=960&ts=' + Date.now());
  tickScreen();
  pcScreenTimer = setInterval(tickScreen, 650);
};
$('pcScreenImg').onclick = e => {
  const rect = e.target.getBoundingClientRect();
  const x = (e.clientX - rect.left) / rect.width;
  const y = (e.clientY - rect.top) / rect.height;
  apiJson('/api/remote/input', { kind: 'abs', x, y }).then(() => apiJson('/api/remote/input', { kind: 'click', button: 'left', action: 'click' }));
};

function renderDeck(tiles) {
  const grid = $('deckGrid');
  clear(grid);
  (tiles || []).forEach(t => {
    const btn = el('button', 'deck-tile');
    const ic = el('span', 'ic', t.category.slice(0, 2).toUpperCase());
    const foot = el('div');
    foot.append(el('strong', '', t.label), el('br'), el('small', '', t.category + ' · ' + t.action));
    btn.append(ic, foot);
    btn.onclick = () => apiJson('/api/deck/press', { id: t.id }).then(() => say(t.label)).catch(e => say(e.message, 'err'));
    grid.append(btn);
  });
}
$('deckAddBtn').onclick = () => { $('deckEditor').hidden = !$('deckEditor').hidden; };
$('dSaveBtn').onclick = async () => {
  const label = $('dLabel').value.trim();
  const action = $('dAction').value;
  const arg = $('dArg').value.trim();
  if (!label || !arg) return;
  const cur = (overviewData && overviewData.deck) || [];
  cur.push({ id: 'c-' + Date.now(), label, category: 'Custom', action, arg });
  await apiJson('/api/deck', { tiles: cur });
  $('deckEditor').hidden = true;
  $('dLabel').value = '';
  $('dArg').value = '';
  refreshAll();
};

// ------------------------------------------------------------------ Timeline & PC Monitor

async function loadTimeline() {
  const q = encodeURIComponent($('tlSearch').value.trim());
  const kind = encodeURIComponent($('tlKind').value);
  const data = await apiJson('/api/timeline?kind=' + kind + '&q=' + q);
  const box = $('tlList');
  clear(box);
  const items = data.items || [];
  if (!items.length) return box.append(el('div', 'empty', 'No timeline events yet'));
  items.forEach(item => {
    const row = el('div', 'row');
    const main = el('div', 'row-main');
    main.append(el('div', 'row-title', '[' + item.kind.toUpperCase() + '] ' + item.title));
    main.append(el('div', 'row-sub', [item.device, fmtTime(item.ts), item.detail].filter(Boolean).join(' · ')));
    row.append(main);
    box.append(row);
  });
}
$('tlSearch').oninput = loadTimeline;
$('tlKind').onchange = loadTimeline;
$('tlClearBtn').onclick = () => apiJson('/api/timeline/clear', {}).then(loadTimeline);

async function loadProcesses() {
  try {
    const d = await apiJson('/api/processes');
    $('cpuVal').textContent = Math.round(d.cpu || 0) + '%';
    $('cpuBar').style.width = Math.min(100, d.cpu || 0) + '%';
    $('memVal').textContent = fmtBytes(d.used || 0) + ' / ' + fmtBytes(d.total || 0);
    $('memBar').style.width = d.total ? Math.round((d.used / d.total) * 100) + '%' : '0%';
    $('hostNote').textContent = [d.host, d.os].filter(Boolean).join(' · ');
    procs = d.list || [];
    renderProcs();
  } catch {}
}

function renderProcs() {
  const q = $('procSearch').value.trim().toLowerCase();
  const box = $('procsList');
  clear(box);
  const rows = procs.filter(p => !q || p.name.toLowerCase().includes(q));
  $('procCount').textContent = rows.length + ' listed';
  rows.forEach(p => {
    const row = el('div', 'row');
    row.append(el('span', 'row-title', p.name + ' (PID ' + p.pid + ')'), el('span', 'hint', p.cpu.toFixed(0) + '% · ' + fmtBytes(p.mem)));
    box.append(row);
  });
}

function renderTasks(tasks) {
  const box = $('tasksList');
  clear(box);
  if (!tasks || !tasks.length) return box.append(el('div', 'empty', 'No tasks watched yet'));
  tasks.forEach(t => {
    const row = el('div', 'row');
    row.append(el('div', 'row-title', t.label), el('span', 'chip ' + (t.status === 'done' ? 'ok' : t.status === 'failed' ? 'err' : 'warn'), t.status));
    box.append(row);
  });
}
$('procSearch').oninput = renderProcs;
$('pcLockBtn').onclick = () => apiJson('/api/pc/power', { action: 'lock' }).then(() => say('PC Locked'));
$('pcSleepBtn').onclick = () => apiJson('/api/pc/power', { action: 'sleep' });

// ------------------------------------------------------------------ Doctor, Settings & Rules (Split View)

document.querySelectorAll('.set-item').forEach(btn => {
  btn.onclick = () => {
    const target = btn.dataset.set;
    document.querySelectorAll('.set-item').forEach(b => b.classList.toggle('on', b === btn));
    document.querySelectorAll('.set-pane').forEach(p => { p.hidden = p.id !== 'set-' + target; });
  };
});

async function loadDoctor() {
  const box = $('doctorChecks');
  clear(box);
  try {
    const d = await apiJson('/api/doctor');
    const checks = d.checks || [];
    const okCount = checks.filter(c => c.status === 'ok').length;
    $('docHeroTitle').textContent = okCount === checks.length ? 'All systems ready' : okCount + ' of ' + checks.length + ' checks passed';
    $('docHeroSub').textContent = (d.ip || '127.0.0.1') + ':' + (d.port || 8765) + ' · Local network & Android ADB bridge';
    checks.forEach(c => {
      const row = el('div', 'row');
      const main = el('div', 'row-main');
      main.append(el('div', 'row-title', c.title), el('div', 'row-sub', c.detail));
      const acts = el('div', 'row-actions');
      acts.append(el('span', 'chip ' + c.status, c.status.toUpperCase()));
      if (c.fix) {
        const fb = el('button', 'primary sm', c.fixLabel || 'Fix');
        fb.onclick = async () => {
          const r = await apiJson('/api/doctor/fix', { fix: c.fix });
          say(r.message || 'Done');
          loadDoctor();
        };
        acts.append(fb);
      }
      row.append(main, acts);
      box.append(row);
    });
  } catch (e) {
    box.append(el('div', 'empty', e.message));
  }
}
$('runDoctorBtn').onclick = loadDoctor;

function renderPrefs(prefs, perms, devs) {
  if (!prefs) return;
  applyTheme(prefs.theme || 'obsidian');
  $('pIncognito').checked = !!prefs.incognitoClipboard;
  $('pClipHist').checked = !!prefs.clipboardHistoryEnabled;
  $('pAutoOtp').checked = !!prefs.autoCopyOtp;
  $('pClearOtp').checked = !!prefs.clearCopiedOtp;
  $('pSyncPass').checked = !!prefs.syncPasswords;
  $('pCopyRecv').checked = !!prefs.copyReceivedFiles;
  $('pDesktopToasts').checked = !!prefs.desktopNotifications;
  $('pIsland').checked = !!prefs.islandEnabled;
  $('pPauseCall').checked = prefs.mediaDuringCall !== 'nothing';
  $('pAllowPcFiles').checked = !!prefs.allowPcFiles;
  $('pLocalSend').checked = !!prefs.localsendEnabled;
  $('pBackupDir').value = prefs.photoBackupDir || '';

  const exBox = $('exclList');
  clear(exBox);
  (prefs.excludedApps || []).forEach((item, idx) => {
    const c = el('span', 'chip', item.exe + ' (x)');
    c.style.cursor = 'pointer';
    c.onclick = async () => {
      prefs.excludedApps.splice(idx, 1);
      await apiJson('/api/prefs', { excludedApps: prefs.excludedApps });
      refreshAll();
    };
    exBox.append(c);
  });

  const wBox = $('wolList');
  clear(wBox);
  (prefs.wolTargets || []).forEach(t => {
    const b = el('button', 'chip action', 'Wake ' + t.name + ' (' + t.mac + ')');
    b.onclick = () => apiJson('/api/pc/power', { action: 'wol', mac: t.mac }).then(() => say('Sent Wake-on-LAN packet'));
    wBox.append(b);
  });

  const pbox = $('permMatrix');
  clear(pbox);
  if (!devs.length) {
    pbox.append(el('div', 'empty', 'Connect a phone to configure switches'));
    return;
  }
  devs.forEach(d => {
    const key = d.deviceId || d.id;
    const p = (perms && perms[key]) || d.permissions || {};
    const wrap = el('div', 'card');
    wrap.append(el('strong', '', d.name));
    const fields = [
      ['notifications', 'Notifications sync'],
      ['messages', 'SMS & Chat'],
      ['calls', 'Calls & Dialer'],
      ['contacts', 'Contacts'],
      ['photos', 'Photos gallery'],
      ['storage', 'Phone storage browser'],
      ['remoteInput', 'Remote mouse, keyboard & Deck'],
      ['commands', 'Custom shell commands in Deck'],
      ['cameraMic', 'Continuity Camera & Webcam'],
    ];
    fields.forEach(([fk, label]) => {
      const row = el('div', 'row');
      row.append(el('span', 'row-title', label));
      const right = el('div', 'row-actions');
      right.append(el('span', 'chip ' + (p[fk] ? 'ok' : ''), p[fk] ? 'On' : 'Opt-in'));
      const cb = document.createElement('input');
      cb.type = 'checkbox';
      cb.checked = !!p[fk];
      cb.onchange = () => apiJson('/api/permissions', { deviceId: key, [fk]: cb.checked }).then(() => refreshAll());
      right.append(cb);
      row.append(right);
      wrap.append(row);
    });
    pbox.append(wrap);
  });
}

$('savePrefsBtn').onclick = async () => {
  await apiJson('/api/prefs', {
    theme: $('pTheme').value,
    incognitoClipboard: $('pIncognito').checked,
    clipboardHistoryEnabled: $('pClipHist').checked,
    autoCopyOtp: $('pAutoOtp').checked,
    clearCopiedOtp: $('pClearOtp').checked,
    syncPasswords: $('pSyncPass').checked,
    copyReceivedFiles: $('pCopyRecv').checked,
    desktopNotifications: $('pDesktopToasts').checked,
    islandEnabled: $('pIsland').checked,
    mediaDuringCall: $('pPauseCall').checked ? 'pause' : 'nothing',
    allowPcFiles: $('pAllowPcFiles').checked,
    localsendEnabled: $('pLocalSend').checked,
    photoBackupDir: $('pBackupDir').value.trim(),
  });
  say('Saved preferences');
  refreshAll();
};

$('pTheme').onchange = () => applyTheme($('pTheme').value);

$('addExclBtn').onclick = async () => {
  const exe = $('exclExeInput').value.trim();
  if (!exe || !overviewData) return;
  const list = overviewData.prefs.excludedApps || [];
  list.push({ exe, mode: 'excluded' });
  await apiJson('/api/prefs', { excludedApps: list });
  $('exclExeInput').value = '';
  refreshAll();
};

$('addWolBtn').onclick = async () => {
  const name = $('wolNameInput').value.trim();
  const mac = $('wolMacInput').value.trim();
  if (!name || !mac || !overviewData) return;
  const list = overviewData.prefs.wolTargets || [];
  list.push({ name, mac });
  await apiJson('/api/prefs', { wolTargets: list });
  $('wolNameInput').value = '';
  $('wolMacInput').value = '';
  refreshAll();
};

function renderRules(rules) {
  const box = $('rulesList');
  clear(box);
  (rules || []).forEach(r => {
    const row = el('div', 'row');
    row.append(el('div', 'row-title', r.name), el('span', 'hint', r.trigger + ' -> ' + r.action));
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.checked = !!r.enabled;
    cb.onchange = async () => {
      r.enabled = cb.checked;
      await apiJson('/api/rules', { rules });
      say('Updated automation rule');
    };
    row.append(cb);
    box.append(row);
  });
}

// ------------------------------------------------------------------ Shelf & Command Palette

async function openShelf() {
  $('shelf').hidden = false;
  const data = await apiJson('/api/clip/history');
  const box = $('shelfClips');
  clear(box);
  const items = data.items || [];
  if (!items.length) return box.append(el('div', 'empty', 'No saved clips yet'));
  items.forEach(c => {
    const row = el('div', 'card');
    row.append(el('div', 'row-sub', c.device + ' · ' + fmtTime(c.createdAt) + (c.pinned ? ' [Pinned]' : '')));
    if (c.kind === 'image') {
      const img = document.createElement('img');
      loadAuthImg(img, '/api/clip/thumb?key=' + encodeURIComponent(c.imageKey));
      img.style.maxHeight = '120px';
      row.append(img);
    } else {
      row.append(el('div', 'row-title', c.text.slice(0, 140)));
    }
    const acts = el('div', 'btn-row');
    const cp = el('button', 'primary sm', 'Copy');
    cp.onclick = () => apiJson('/api/clip/copy-history', { id: c.id }).then(() => { say('Restored to PC clipboard'); refreshClip(); });
    const pin = el('button', 'ghost sm', c.pinned ? 'Unpin' : 'Pin');
    pin.onclick = () => apiJson('/api/clip/pin', { id: c.id, pinned: !c.pinned }).then(openShelf);
    const del = el('button', 'danger sm', 'Delete');
    del.onclick = () => apiJson('/api/clip/delete', { id: c.id }).then(openShelf);
    acts.append(cp, pin, del);
    row.append(acts);
    box.append(row);
  });
}

$('openShelf').onclick = openShelf;
$('closeShelf').onclick = () => { $('shelf').hidden = true; };
$('shelfClearUnpinned').onclick = () => apiJson('/api/clip/delete', { clear: true, keepPinned: true }).then(openShelf);

const PALETTE_CMDS = [
  { name: 'Mirror phone screen', run: () => apiJson('/api/mirror', {}) },
  { name: 'Ring / Find my phone', run: () => apiJson('/api/phone/ring', {}) },
  { name: 'Take photo with phone (Continuity Camera)', run: () => apiJson('/api/camera/request', { mode: 'photo' }) },
  { name: 'Scan document with phone', run: () => apiJson('/api/camera/request', { mode: 'scan' }) },
  { name: 'Lock PC screen', run: () => apiJson('/api/pc/power', { action: 'lock' }) },
  { name: 'Open Notifications', run: () => switchTab('notifications') },
  { name: 'Open Messages', run: () => switchTab('messages') },
  { name: 'Open Calls & Contacts', run: () => switchTab('calls') },
  { name: 'Open Photos & Storage', run: () => switchTab('photos') },
  { name: 'Open Phone Apps & Mirror', run: () => switchTab('mirror') },
  { name: 'Open Remote & Stream Deck', run: () => switchTab('remote') },
  { name: 'Open Timeline', run: () => switchTab('timeline') },
  { name: 'Run Connection Doctor', run: () => { switchTab('settings'); loadDoctor(); } },
  { name: 'Open Edge Shelf', run: openShelf },
];

function openPalette() {
  $('palette').hidden = false;
  $('palInput').value = '';
  renderPalette();
  $('palInput').focus();
}

function renderPalette() {
  const q = $('palInput').value.trim().toLowerCase();
  const box = $('palList');
  clear(box);
  PALETTE_CMDS.filter(c => !q || c.name.toLowerCase().includes(q)).forEach(c => {
    const b = el('button', 'row', c.name);
    b.onclick = () => { $('palette').hidden = true; Promise.resolve(c.run()).catch(e => say(e.message, 'err')); };
    box.append(b);
  });
}
$('openPalette').onclick = openPalette;
$('palInput').oninput = renderPalette;
$('palette').onclick = e => { if (e.target === $('palette')) $('palette').hidden = true; };

addEventListener('keydown', e => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); openPalette(); }
  if (e.ctrlKey && e.altKey && e.key.toLowerCase() === 's') { e.preventDefault(); openShelf(); }
  if (e.key === 'Escape') { $('palette').hidden = true; $('shelf').hidden = true; $('viewer').hidden = true; }
});

// Pairing UI controls
$('reqPairBtn').onclick = submitPairRequest;
$('useTokBtn').onclick = () => {
  if (adoptToken($('manualTokInput').value.trim())) unlock();
};

// Bootstrapping from URL parameters or local loopback token
(async function boot() {
  const params = new URLSearchParams(location.search);
  const startTab = params.get('tab');
  if (startTab && document.getElementById('tab-' + startTab)) switchTab(startTab);

  if (!token && (location.hostname === '127.0.0.1' || location.hostname === 'localhost')) {
    try {
      const r = await fetch('/api/pair/auto');
      if (r.ok) {
        const d = await r.json();
        if (d.token) adoptToken(d.token);
      }
    } catch {}
  }

  if (!token) {
    lock();
  } else {
    await refreshAll();
    loadThreads();
  }

  if (params.get('palette') === '1') openPalette();
  if (params.get('shelf') === '1') openShelf();

  setInterval(() => { if (!locked) refreshAll(); }, 3500);
})();
