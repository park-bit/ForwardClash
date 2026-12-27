(() => {
  'use strict';

  const $ = id => document.getElementById(id);
  const TOKEN_KEY = 'forwardclash.token';
  const DEVICE_KEY = 'forwardclash.deviceId';
  const initialParams = new URLSearchParams(location.search);
  const initialTab = initialParams.get('tab');
  const initialShelf = initialParams.get('shelf') === '1';
  const initialPalette = initialParams.get('palette') === '1';

  let token = '';
  let pollTimer = null;
  let overviewCache = {};
  let devicesCache = { devices: [], activeIp: null };
  let activeTab = 'home';
  let activeThread = null;
  let activeNotifFilter = 'all';
  let activeNotifApp = 'all';
  let activeMsgKind = 'all';
  let notifViewMode = 'active';
  let activeCallTab = 'recent';
  let activeAlbum = 'all';
  let photoSelectMode = false;
  let selectedPhotoIds = new Set();
  let photosList = [];
  let viewerPhotoIndex = -1;
  let uploadDestBox = 'inbox';
  let storagePath = '/sdcard';
  let pcPath = '';
  let appsCache = [];
  let pinnedApps = new Set(JSON.parse(localStorage.getItem('fc.pinnedApps') || '[]'));
  let deckCategory = 'all';
  let deckTilesCache = [];
  let webcamTimer = null;
  let pcScreenTimer = null;
  let procsCache = [];
  let prefsCache = {};
  let rulesCache = [];
  let dismissedNotifs = new Map();
  let lastDismissedBatch = [];
  let undoTimer = null;
  let paletteIdx = 0;
  let dirtyThemeUntil = 0;
  let selectedDeviceKey = '';
  try { selectedDeviceKey = localStorage.getItem('fc.selectedDevice') || ''; } catch (_) {}
  let pairUrl = '';
  let startupSupported = true;

  function deviceKey(d) {
    return d ? String(d.deviceId || d.id || '') : '';
  }

  function selectedDevice(list) {
    const devices = list || devicesCache.devices || [];
    if (selectedDeviceKey) {
      const hit = devices.find(d => deviceKey(d) === selectedDeviceKey);
      if (hit) return hit;
    }
    return devices.find(d => d.paired) || devices[0] || null;
  }

  function mirrorTarget() {
    const dev = selectedDevice();
    if (dev && dev.paired) return dev;
    return (devicesCache.devices || []).find(d => d.paired) || dev;
  }

  function mirrorDevice(dev, extra) {
    const body = Object.assign({}, extra || {});
    if (dev) {
      body.deviceId = dev.id || dev.deviceId;
      if (dev.ip) body.ip = dev.ip;
    }
    return apiJson('/api/mirror', body);
  }

  function selectedDeviceId() {
    const dev = selectedDevice();
    return (dev && (dev.deviceId || dev.id)) || '';
  }

  function selectedTelemetry() {
    const map = overviewCache.telemetry || {};
    const key = selectedDeviceId();
    return (key && map[key]) || Object.values(map)[0] || null;
  }

  function authUrl(path) {
    if (!token) return path;
    return path + (path.includes('?') ? '&' : '?') + 't=' + encodeURIComponent(token);
  }

  function ringPayload(extra) {
    const dev = selectedDevice();
    const body = Object.assign({}, extra || {});
    if (dev && dev.deviceId) body.deviceId = dev.deviceId;
    return body;
  }

  function adoptToken(raw) {
    if (!raw || raw.length < 16) return false;
    token = raw.trim();
    try { localStorage.setItem(TOKEN_KEY, token); } catch (_) {}
    try { document.cookie = 'll=' + encodeURIComponent(token) + '; Path=/; SameSite=Lax'; } catch (_) {}
    return true;
  }

  function loadStoredToken() {
    const hash = new URLSearchParams(location.hash.slice(1));
    const q = new URLSearchParams(location.search);
    const fragment = location.hash.slice(1);
    const rawToken = /^[a-f0-9]{16,}$/i.test(fragment) ? fragment : '';
    if (adoptToken(hash.get('token') || rawToken || q.get('token') || q.get('t'))) {
      history.replaceState(null, '', location.pathname);
      return;
    }
    try {
      const saved = localStorage.getItem(TOKEN_KEY);
      if (saved && saved.length >= 16) token = saved;
    } catch (_) {}
  }

  function deviceId() {
    let id = '';
    try { id = localStorage.getItem(DEVICE_KEY) || ''; } catch (_) {}
    if (!id) {
      id = 'fc_' + Array.from(crypto.getRandomValues(new Uint8Array(8)), b => b.toString(16).padStart(2, '0')).join('');
      try { localStorage.setItem(DEVICE_KEY, id); } catch (_) {}
    }
    return id;
  }

  function detectDeviceName() {
    const ua = navigator.userAgent || '';
    if (/Android/i.test(ua)) return 'Android Browser';
    if (/Macintosh/i.test(ua)) return 'Mac Desktop';
    if (/Windows/i.test(ua)) return 'Windows Desktop';
    return 'Web Desktop';
  }

  function say(text, kind) {
    const box = $('msg');
    box.textContent = text;
    box.className = 'show' + (kind === 'err' ? ' err' : '');
    clearTimeout(say._t);
    say._t = setTimeout(() => box.classList.remove('show'), 2600);
  }

  function setStatus(kind, text) {
    const pill = $('status');
    pill.className = 'status-pill ' + (kind || '');
    const label = $('statusText');
    if (label.textContent !== text) label.textContent = text;
  }

  function el(tag, cls, text) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function clear(node) {
    while (node.firstChild) node.removeChild(node.firstChild);
  }

  function isIpText(s) {
    return /^(\d{1,3}\.){3}\d{1,3}$/.test(String(s || '').trim());
  }

  function friendlyDeviceName(d) {
    if (!d) return 'No phone paired yet';
    const raw = (d.name || '').trim();
    const model = d.telemetry && (d.telemetry.model || d.telemetry.deviceModel || d.telemetry.name);
    if (model && isIpText(raw)) return String(model);
    if (isIpText(raw)) return 'Android Phone';
    return raw || 'Android Phone';
  }

  function initials(name) {
    const parts = String(name || '?').trim().split(/\s+/).filter(Boolean);
    if (!parts.length) return '?';
    if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
    return (parts[0][0] + parts[parts.length - 1][0]).toUpperCase();
  }

  function fmtTime(sec) {
    if (!sec) return '';
    return new Date(sec * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  }

  function fmtDayHeader(sec) {
    if (!sec) return 'Recent';
    const d = new Date(sec * 1000);
    const today = new Date();
    const diffDays = Math.floor((new Date(today.toDateString()) - new Date(d.toDateString())) / 86400000);
    if (diffDays === 0) return 'Today';
    if (diffDays === 1) return 'Yesterday';
    return d.toLocaleDateString([], { month: 'short', day: 'numeric', year: 'numeric' });
  }

  function authHeaders(extra) {
    return Object.assign({ 'X-Token': token, 'X-Device-Id': deviceId(), 'X-Device-Name': detectDeviceName() }, extra || {});
  }

  async function api(path, body, rawBytes) {
    const init = { headers: authHeaders(rawBytes ? {} : body !== undefined ? { 'Content-Type': 'application/json' } : {}) };
    if (body !== undefined) {
      init.method = 'POST';
      init.body = rawBytes ? body : JSON.stringify(body);
    }
    const r = await fetch(path, init);
    if (r.status === 401) {
      requirePairing('Approval needed. Request pairing or paste token.');
      throw new Error('Unauthorized');
    }
    return r;
  }

  async function apiJson(path, body) {
    const r = await api(path, body);
    const d = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(d.error || r.statusText);
    return d;
  }

  function requirePairing(reason) {
    $('authHint').textContent = reason || 'Approve from the hub Devices list or enter pairing token.';
    $('pairHost').textContent = location.host;
    $('auth').hidden = false;
    setStatus('err', 'Locked');
  }

  function applyInitialRoute() {
    if (initialTab && document.getElementById('tab-' + initialTab)) {
      switchTab(initialTab);
    }
    if (initialShelf) openShelf();
    if (initialPalette) openPalette();
  }

  function activateSession() {
    $('auth').hidden = true;
    clearInterval(pollTimer);
    pollTimer = null;
    refreshAll();
    loadFiles();
    loadTimeline();
    loadPairInfo();
    loadStartup();
    pollTimer = setInterval(() => {
      if (document.visibilityState === 'visible') refreshAll();
    }, 3000);
    applyInitialRoute();
  }

  async function submitPairRequest() {
    const name = ($('devName').value || detectDeviceName()).trim();
    const r = await fetch('/api/pair/request', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ id: deviceId(), name })
    });
    if (r.ok) {
      say('Requested approval on host hub');
      const timer = setInterval(async () => {
        const pr = await fetch('/api/pair/poll?id=' + encodeURIComponent(deviceId())).then(x => x.json()).catch(() => ({}));
        if (pr.token) {
          clearInterval(timer);
          adoptToken(pr.token);
          activateSession();
        }
      }, 1500);
      setTimeout(() => clearInterval(timer), 60000);
    }
  }

  /* THEME SYSTEM (Hive / Bloom 6 seeds / Graphite) */
  function normalizeThemePrefs(p) {
    let theme = p.theme || 'hive';
    let mode = p.mode || 'dark';
    let seed = p.seed || 'honey';
    if (theme === 'obsidian') { theme = 'bloom'; mode = 'dark'; seed = 'cobalt'; }
    else if (theme === 'amber') { theme = 'hive'; mode = 'dark'; }
    else if (theme === 'honey' || theme === 'sage' || theme === 'lavender') {
      seed = theme;
      theme = 'bloom';
    }
    return { theme, mode, seed };
  }

  function applyTheme(nextTheme, nextMode, nextSeed, save) {
    const root = document.documentElement;
    root.dataset.theme = nextTheme || 'hive';
    root.dataset.mode = nextMode || 'dark';
    root.dataset.seed = nextSeed || 'honey';

    const tMeta = document.querySelector('meta[name="theme-color"]');
    if (tMeta) {
      tMeta.content = getComputedStyle(root).getPropertyValue('--surface').trim() || '#0B0D10';
    }

    document.querySelectorAll('#themeSeg button').forEach(b => b.classList.toggle('on', b.dataset.th === nextTheme));
    document.querySelectorAll('#modeSeg button').forEach(b => b.classList.toggle('on', b.dataset.md === nextMode));
    document.querySelectorAll('#seedDots button').forEach(b => b.classList.toggle('on', b.dataset.seed === nextSeed));
    if ($('seedPrefRow')) $('seedPrefRow').hidden = nextTheme !== 'bloom';

    prefsCache.theme = nextTheme;
    prefsCache.mode = nextMode;
    prefsCache.seed = nextSeed;

    if (save) {
      dirtyThemeUntil = Date.now() + 3000;
      if (token) {
        apiJson('/api/prefs', { theme: nextTheme, mode: nextMode, seed: nextSeed }).catch(() => {});
      }
    }
  }

  /* NAVIGATION */
  // Custom file labels and selectable rows need keyboard activation too.
  function enableKeys(item) {
    item.tabIndex = 0;
    item.addEventListener('keydown', e => {
      if (e.target !== item || !['Enter', ' '].includes(e.key)) return;
      e.preventDefault();
      item.click();
    });
  }
  document.querySelectorAll('label[role="button"]').forEach(enableKeys);

  const rail = document.querySelector('.nav-list');
  function updateRail() {
    $('railBack').disabled = rail.scrollLeft <= 1;
    $('railNext').disabled = rail.scrollLeft + rail.clientWidth >= rail.scrollWidth - 1;
  }
  rail.addEventListener('scroll', updateRail, { passive: true });
  window.addEventListener('resize', updateRail);
  $('railBack').onclick = () => rail.scrollBy({ left: -rail.clientWidth });
  $('railNext').onclick = () => rail.scrollBy({ left: rail.clientWidth });
  updateRail();

  function switchTab(next) {
    activeTab = next;
    document.querySelectorAll('.nav-btn').forEach(b => {
      const selected = b.dataset.tab === next;
      b.classList.toggle('on', selected);
      if (selected) b.setAttribute('aria-current', 'page');
      else b.removeAttribute('aria-current');
    });
    document.querySelectorAll('.page').forEach(p => p.classList.toggle('on', p.id === 'tab-' + next));
    const activeBtn = document.querySelector(`.nav-btn[data-tab="${next}"]`);
    if (activeBtn && rail.scrollWidth > rail.clientWidth) {
      activeBtn.scrollIntoView({block:'nearest', inline:'nearest'});
    }
    const topTitles = {
      home: 'Workspace', notifications: 'Notifications', messages: 'Messages',
      calls: 'Calls', photos: 'Photos & Files', mirror: 'Apps & Mirror',
      remote: 'Deck & Touchpad', pc: 'This PC', timeline: 'Timeline',
      guide: 'Features guide', settings: 'Settings'
    };
    $('workspace').scrollTop = 0;
    $('topTitle').textContent = topTitles[next] || (activeBtn ? activeBtn.dataset.title : 'Home');
    $('btnCustomizeHome').hidden = next !== 'home';
    if (next !== 'home') setCustomizeMode(false);

    if (next === 'messages') loadThreads();
    if (next === 'mirror') loadPhoneApps(false);
    if (next === 'photos') { loadFiles(); loadPhonePhotos(); }
    if (next === 'pc') loadProcesses();
    if (next === 'timeline') loadTimeline();
    if (next === 'settings') { loadDoctor(); loadStartup(); }
    if (next === 'guide') renderFeaturesGuide();
  }

  /* CUSTOMIZE HOME BENTO LAYOUT */
  function setCustomizeMode(on) {
    document.body.classList.toggle('customizing', on);
    $('homeCustomizeBar').hidden = !on;
    $('btnCustomizeHome').classList.toggle('primary', on);
    $('btnCustomizeHome').classList.toggle('ghost', !on);
    if (on) renderHiddenTray();
  }

  function applyHomeLayout(layout) {
    if (!layout || !Array.isArray(layout.hidden)) return;
    const hiddenSet = new Set(layout.hidden);
    document.querySelectorAll('[data-card-id]').forEach(card => {
      card.hidden = hiddenSet.has(card.dataset.cardId);
    });
    if (Array.isArray(layout.mainOrder)) {
      const col = $('homeColMain');
      layout.mainOrder.forEach(id => {
        const elCard = col.querySelector(`[data-card-id="${id}"]`);
        if (elCard) col.appendChild(elCard);
      });
    }
    if (Array.isArray(layout.sideOrder)) {
      const col = $('homeColSide');
      layout.sideOrder.forEach(id => {
        const elCard = col.querySelector(`[data-card-id="${id}"]`);
        if (elCard) col.appendChild(elCard);
      });
    }
    renderHiddenTray();
  }

  function readCurrentHomeLayout() {
    const hidden = [];
    document.querySelectorAll('[data-card-id]').forEach(c => {
      if (c.hidden) hidden.push(c.dataset.cardId);
    });
    const mainOrder = Array.from($('homeColMain').querySelectorAll(':scope > [data-card-id]')).map(c => c.dataset.cardId);
    const sideOrder = Array.from($('homeColSide').querySelectorAll(':scope > [data-card-id]')).map(c => c.dataset.cardId);
    return { hidden, mainOrder, sideOrder };
  }

  function saveHomeLayout() {
    const layout = readCurrentHomeLayout();
    prefsCache.homeLayout = layout;
    apiJson('/api/prefs', { homeLayout: layout }).catch(() => {});
  }

  function renderHiddenTray() {
    const tray = $('homeHiddenTray');
    clear(tray);
    document.querySelectorAll('[data-card-id]').forEach(card => {
      if (card.dataset.cardId === 'hero') return;
      const chip = el('button', 'chip' + (card.hidden ? '' : ' on'), card.dataset.title || card.dataset.cardId);
      chip.type = 'button';
      chip.onclick = () => {
        card.hidden = !card.hidden;
        chip.classList.toggle('on', !card.hidden);
        saveHomeLayout();
      };
      tray.appendChild(chip);
    });
  }

  /* DATA REFRESH */
  function isPhoneSyncing(telemetry) {
    return Date.now() / 1000 - (telemetry?.updatedAt ?? 0) < 20;
  }

  async function refreshAll() {
    if (!token) return;
    try {
      const [ov, devRes] = await Promise.all([apiJson('/api/overview'), apiJson('/api/devices')]);
      overviewCache = ov || {};
      devicesCache = devRes || { devices: [] };
      const telemetry = ov.telemetry || {};
      const syncing = Object.values(telemetry).some(isPhoneSyncing);
      const paired = (devicesCache.devices || []).some(d => d.paired);
      if (syncing) setStatus('ok', 'Connected');
      else if (paired) setStatus('', 'Waiting for phone');
      else setStatus('ok', 'Ready');
      $('btnRefreshDevices').classList.remove('spinning');
      renderIsland(ov.island || {});
      renderDevices(devicesCache, telemetry);
      renderTelemetry(telemetry);
      renderPhoneMedia(ov.phoneMedia || {});
      renderNotifications(ov.notifications || {});
      renderCalls(ov.calls || {});
      renderDeck(ov.deck || []);
      renderRules(ov.rules || []);
      renderQueue(ov.queue || []);
      renderCaptures(ov.cameraCaptures || [], ov.voiceNotes || []);
      renderLocalSend(ov.localSend || []);
      renderTasks(ov.tasks || []);
      renderPrefs(ov.prefs || {}, ov.permissions || {}, devicesCache.devices || []);
      if (activeTab === 'guide') renderFeaturesGuide();
      await refreshClip().catch(e => { $('clipInText').textContent = e.message; });
      return true;
    } catch (e) {
      if (e.message !== 'Unauthorized') setStatus('err', 'Desktop unavailable');
    }
  }

  async function loadPairInfo() {
    try {
      const info = await apiJson('/api/pair/info');
      pairUrl = info.url || '';
      $('pairQrBox').innerHTML = info.qrSvg || '';
      const link = $('pairUrlLink');
      if (pairUrl) link.href = pairUrl;
      else link.removeAttribute('href');
      link.textContent = pairUrl;
    } catch (_) {}
  }

  async function loadStartup() {
    try {
      const data = await apiJson('/api/startup');
      startupSupported = data.supported !== false;
      const cb = $('pStartWithWindows');
      cb.checked = Boolean(data.enabled);
      cb.disabled = !startupSupported;
      $('startupHint').textContent = startupSupported
        ? 'ForwardClash starts minimized to the tray when you sign in to Windows.'
        : 'Windows startup is only available when ForwardClash runs on Windows.';
    } catch (e) {
      $('startupHint').textContent = e.message || 'Could not read startup setting.';
    }
  }

  function renderIsland(isl) {
    const bar = $('islandBar');
    if (!isl || !isl.items || !isl.items.length || !prefsCache.islandEnabled) {
      bar.hidden = true;
      return;
    }
    const item = isl.items[0];
    clear(bar);
    bar.hidden = false;
    if (item.kind === 'call') {
      bar.appendChild(el('strong', '', `${item.call.state === 'ringing' ? 'Incoming call' : 'On call'}: ${item.call.name || item.call.number || 'Unknown'}`));
      if (item.call.state === 'ringing') {
        const ans = el('button', 'primary xs', 'Answer');
        ans.onclick = () => apiJson('/api/phone/calls/action', { op: 'answer', deviceId: item.call.deviceId });
        const dec = el('button', 'danger xs', 'Decline');
        dec.onclick = () => apiJson('/api/phone/calls/action', { op: 'decline', deviceId: item.call.deviceId });
        bar.append(ans, dec);
      } else {
        const end = el('button', 'danger xs', 'Hang up');
        end.onclick = () => apiJson('/api/phone/calls/action', { op: 'hangup', deviceId: item.call.deviceId });
        bar.appendChild(end);
      }
    } else if (item.kind === 'media') {
      bar.appendChild(el('span', '', `${item.media.title || 'Media'} - ${item.media.artist || 'Phone'}`));
    }
  }

  function updateBatterySilhouette(pct, charging, net) {
    const ring = $('batArc');
    const txt = $('silBatTxt');
    const st = $('silBatState');
    const sNet = $('silNet');
    if (sNet) sNet.textContent = net || 'Wi-Fi';
    if (pct == null || !Number.isFinite(Number(pct))) {
      txt.textContent = '--%';
      st.textContent = 'Ready';
      ring.style.strokeDashoffset = 163.36;
      return;
    }
    const p = Math.max(0, Math.min(100, Number(pct)));
    txt.textContent = p + '%';
    st.textContent = charging ? 'Charging' : 'Battery';
    ring.style.strokeDashoffset = 163.36 * (1 - p / 100);
    ring.style.stroke = p < 20 ? 'var(--err)' : 'var(--ok)';
  }

  function selectPhone(d) {
    const key = deviceKey(d);
    if (!key || key === selectedDeviceKey) return;
    selectedDeviceKey = key;
    try { localStorage.setItem('fc.selectedDevice', key); } catch (_) {}
    renderDevices(devicesCache, overviewCache.telemetry || {});
    renderTelemetry(overviewCache.telemetry || {});
    renderPhoneMedia(overviewCache.phoneMedia || {});
    if (activeTab === 'photos') loadPhonePhotos();
    if (activeTab === 'mirror') loadPhoneApps(false);
  }

  function renderDevices(data, telemetry) {
    const list = data.devices || [];
    const box = $('homeDevices');
    clear(box);
    const active = selectedDevice(list);
    const activeKey = deviceKey(active);
    document.querySelector('.device-path').hidden = !active?.paired;

    if (active) {
      const fName = friendlyDeviceName(active);
      $('heroPhoneName').textContent = fName;
      const modeLabel = active.usb && active.wifi ? 'USB and Wi-Fi' : active.usb ? 'USB' : 'Wi-Fi';
      $('heroPhoneSub').textContent = active.paired ? 'Paired phone' : 'Discovered on network';
      $('activeIpNote').textContent = active.ip ? active.ip : modeLabel;
      $('topDevPill').textContent = fName;
      $('topDevPill').hidden = false;

      const actWrap = $('heroDeviceActions');
      const heroBtn = $('heroConnectBtn');
      if (!active.paired) {
        actWrap.hidden = false;
        heroBtn.onclick = () => apiJson('/api/devices/connect', { id: active.id }).then(() => { say('Connected ' + fName); refreshAll(); }).catch(e => say(e.message, 'err'));
      } else {
        actWrap.hidden = true;
      }
    } else {
      $('heroBatChip').hidden = true;
      $('activeIpNote').textContent = 'Discovery active';
      $('heroPhoneName').textContent = 'No phone paired yet';
      $('heroPhoneSub').textContent = 'Connect a phone over Wi-Fi or USB';
      $('topDevPill').hidden = true;
      $('heroDeviceActions').hidden = true;
      updateBatterySilhouette(null, false, 'LAN');
    }

    if (!list.length) {
      box.appendChild(el('div', 'empty', 'No Android devices found yet. Open the app on phone or connect USB.'));
      return;
    }

    list.forEach(d => {
      const fName = friendlyDeviceName(d);
      const isSelected = deviceKey(d) === activeKey;
      const row = el('div', 'row-item click' + (isSelected ? ' selected' : ''));
      row.tabIndex = 0;
      row.title = 'Select phone';
      row.onclick = () => selectPhone(d);
      row.onkeydown = e => {
        if ((e.key === 'Enter' || e.key === ' ') && e.target === row) {
          e.preventDefault();
          selectPhone(d);
        }
      };
      const av = el('div', 'av' + (d.paired ? ' p' : ''), initials(fName));
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', fName));
      const status = isPhoneSyncing(telemetry[d.deviceId]) ? 'Connected' : 'Paired';
      const meta = [];
      if (isSelected) meta.push('Selected');
      meta.push(d.paired ? status : (d.pending ? 'Tap to pair' : 'Available'));
      if (d.ip) meta.push(d.ip);
      if (d.usb) meta.push('USB');
      info.appendChild(el('span', '', meta.join(' / ')));

      const acts = el('div', 'btn-row');
      if (d.paired) {
        const mir = el('button', 'ghost xs', 'Mirror');
        mir.type = 'button';
        mir.title = 'Mirror ' + fName;
        mir.onclick = ev => {
          ev.stopPropagation();
          mirrorDevice(d).then(() => say('Launched screen mirror')).catch(e => say(e.message, 'err'));
        };
        acts.appendChild(mir);
        const disc = el('button', 'ghost xs', 'Disconnect');
        disc.type = 'button';
        disc.onclick = async ev => {
          ev.stopPropagation();
          try {
            await apiJson('/api/devices/disconnect', { id: d.id });
            say('Disconnected ' + fName);
            refreshAll();
          } catch (e) { say(e.message, 'err'); }
        };
        acts.appendChild(disc);
      } else {
        const conn = el('button', 'primary xs', 'Connect');
        conn.type = 'button';
        conn.onclick = async ev => {
          ev.stopPropagation();
          try {
            await apiJson('/api/devices/connect', { id: d.id });
            say('Connected ' + fName);
            refreshAll();
          } catch (e) { say(e.message, 'err'); }
        };
        acts.appendChild(conn);
      }
      const rem = el('button', 'danger xs', 'Remove');
      rem.type = 'button';
      rem.onclick = async ev => {
        ev.stopPropagation();
        try {
          await apiJson('/api/devices/remove', { id: d.id });
          if (selectedDeviceKey === deviceKey(d)) {
            selectedDeviceKey = '';
            try { localStorage.removeItem('fc.selectedDevice'); } catch (_) {}
          }
          say('Removed ' + fName);
          refreshAll();
        } catch (e) { say(e.message, 'err'); }
      };
      acts.appendChild(rem);

      row.append(av, info, acts);
      box.appendChild(row);
    });
  }

  function renderTelemetry(map) {
    const entries = Object.values(map || {});
    if (!entries.length) return;
    const key = selectedDeviceId();
    const t = (key && map[key]) || entries[0];
    const pct = t.battery;
    const chg = t.charging;
    updateBatterySilhouette(pct, chg, t.network || t.wifi || 'Wi-Fi');
    if (pct !== undefined) {
      $('heroBatChip').textContent = `${pct}% ${chg ? 'Charging' : ''}`.trim();
      $('heroBatChip').hidden = false;
    }
    if (t.dnd !== undefined) {
      const dndBtn = document.querySelector('[data-ptoggle="dnd"]');
      if (dndBtn) dndBtn.classList.toggle('on', Boolean(t.dnd));
    }
    if (t.flashlight !== undefined) {
      const torchBtn = document.querySelector('[data-ptoggle="flashlight"]');
      if (torchBtn) torchBtn.classList.toggle('on', Boolean(t.flashlight));
    }
    if (t.ringer !== undefined) {
      const soundBtn = document.querySelector('[data-ptoggle="ringer"][data-val="normal"]');
      const vibBtn = document.querySelector('[data-ptoggle="ringer"][data-val="vibrate"]');
      if (soundBtn) soundBtn.classList.toggle('on', t.ringer === 'normal');
      if (vibBtn) vibBtn.classList.toggle('on', t.ringer === 'vibrate');
    }
    if (Number.isFinite(Number(t.volume)) && document.activeElement !== $('volSlider')) {
      if (Number.isFinite(Number(t.maxVolume)) && Number(t.maxVolume) > 0) {
        $('volSlider').max = String(t.maxVolume);
      }
      $('volSlider').value = String(t.volume);
      $('volValLbl').textContent = String(t.volume);
    }
    if (Number.isFinite(Number(t.brightness)) && document.activeElement !== $('briSlider')) {
      $('briSlider').value = String(t.brightness);
      $('briValLbl').textContent = Math.round((Number(t.brightness) / 255) * 100) + '%';
    }
  }

  /* CLIPBOARD BRIDGE */
  let currentClipText = '';
  async function refreshClip() {
    const c = await apiJson('/api/clip');
    const txt = c.text || '';
    currentClipText = txt;
    const box = $('clipInText');
    if (txt) {
      box.textContent = txt;
      box.classList.remove('muted');
    } else {
      box.textContent = 'Nothing on the clipboard yet';
      box.classList.add('muted');
    }

    if (c.source) {
      $('clipMetaBadge').textContent = `${c.source}${c.ownerExe ? ' / ' + c.ownerExe : ''}`;
      $('clipMetaBadge').hidden = false;
    } else {
      $('clipMetaBadge').hidden = true;
    }

    const entBox = $('clipEntities');
    clear(entBox);
    const e = c.entities || {};
    if (e.otp) {
      const chip = el('button', 'chip on', 'Copy OTP ' + e.otp);
      chip.onclick = () => copyText(e.otp);
      entBox.appendChild(chip);
    }
    (e.urls || []).slice(0, 2).forEach(u => {
      const chip = el('button', 'chip', 'Open URL');
      chip.onclick = () => apiJson('/api/handoff', { url: u, target: 'pc' }).then(() => say('Opened URL'));
      entBox.appendChild(chip);
    });
    (e.phones || []).slice(0, 1).forEach(p => {
      const chip = el('button', 'chip', 'Call ' + p);
      chip.onclick = () => apiJson('/api/phone/calls/action', { op: 'dial', number: p }).then(() => say('Dialing ' + p));
      entBox.appendChild(chip);
    });

    if (c.hasImage) {
      const r = await api('/api/clip/image');
      if (r.ok) {
        const blob = await r.blob();
        const url = URL.createObjectURL(blob);
        $('clipInImg').src = url;
        $('clipSaveImg').href = url;
        $('clipImgWrap').hidden = false;
      }
    } else {
      $('clipImgWrap').hidden = true;
    }
  }

  function copyText(t) {
    navigator.clipboard.writeText(t).then(() => say('Copied to clipboard')).catch(() => say('Clipboard unavailable', 'err'));
  }

  $('pairCopyLinkBtn').onclick = () => {
    if (pairUrl) copyText(pairUrl);
  };
  $('homeCopyBtn').onclick = () => {
    if (!currentClipText) { say('Clipboard is empty', 'err'); return; }
    copyText(currentClipText);
  };
  $('homeRefreshClip').onclick = () => refreshClip().then(() => say('Clipboard synced')).catch(e => say(e.message, 'err'));
  $('clipSendBtn').onclick = async () => {
    const text = $('clipOut').value.trim();
    if (!text) {
      $('clipOut').focus();
      say('Enter text to push', 'err');
      return;
    }
    try {
      await apiJson('/api/clip', { text });
      $('clipOut').value = '';
      say('Pushed to PC and phone clipboard');
      refreshClip();
    } catch (e) { say(e.message, 'err'); }
  };
  $('clipPicInput').onchange = async e => {
    const f = e.target.files[0];
    if (!f) return;
    const bmp = await createImageBitmap(f);
    const canvas = document.createElement('canvas');
    canvas.width = bmp.width;
    canvas.height = bmp.height;
    canvas.getContext('2d').drawImage(bmp, 0, 0);
    const png = await new Promise(res => canvas.toBlob(res, 'image/png'));
    await api('/api/clip/image', png, true);
    say('Synced clipboard image');
    refreshClip();
  };
  $('stageExplorerFiles').onclick = async () => {
    try {
      const res = await apiJson('/api/clip/files/stage', {});
      say(res.staged ? `Staged ${res.staged} file(s) for phone` : 'No files on PC clipboard');
    } catch (e) { say(e.message, 'err'); }
  };

  /* QUICK ACTIONS & PHONE CONTROLS */
  $('btnMirrorQuick').onclick = () => {
    mirrorDevice(mirrorTarget())
      .then(() => say('Launched screen mirror'))
      .catch(e => say(e.message, 'err'));
  };
  $('openTransfers').onclick = () => {
    switchTab('photos');
    $('pfTabTransfers').click();
  };
  const sendPad = $('qaSendFilesBtn');
  sendPad.ondragover = event => {
    event.preventDefault();
    sendPad.classList.add('drag');
  };
  sendPad.ondragleave = () => sendPad.classList.remove('drag');
  sendPad.ondrop = event => {
    event.preventDefault();
    sendPad.classList.remove('drag');
    if (event.dataTransfer.files.length) uploadFiles(event.dataTransfer.files, 'outbox');
  };
  $('qaSendFilesBtn').onclick = () => $('qaQuickFileInput').click();
  $('qaQuickFileInput').onchange = e => {
    if (e.target.files.length) uploadFiles(e.target.files, 'outbox');
    e.target.value = '';
  };
  $('qaSendClipBtn').onclick = () => {
    const val = $('clipOut').value.trim();
    if (val) {
      $('clipSendBtn').click();
    } else if (navigator.clipboard && navigator.clipboard.readText) {
      navigator.clipboard.readText().then(t => {
        if (!t) {
          $('clipOut').focus();
          say('Clipboard is empty; type text to push');
          return;
        }
        apiJson('/api/clip', { text: t })
          .then(() => { say('Sent clipboard to phone'); refreshClip(); })
          .catch(e => say(e.message, 'err'));
      }).catch(() => {
        refreshClip().catch(() => {});
        $('clipOut').focus();
        say('Paste text in Clipboard bridge to push');
      });
    } else {
      $('clipOut').focus();
      say('Paste text in Clipboard bridge to push');
    }
  };
  let ringingPhone = false;
  $('btnRingPhone').onclick = () => {
    ringingPhone = !ringingPhone;
    $('btnRingPhone').classList.toggle('active', ringingPhone);
    $('qaRingLabel').textContent = ringingPhone ? 'Stop ringing' : 'Find phone';
    apiJson('/api/phone/ring', ringingPhone ? ringPayload() : ringPayload({ stop: true }))
      .then(() => say(ringingPhone ? 'Ringing phone' : 'Stopped ringing'))
      .catch(e => say(e.message, 'err'));
  };
  $('btnStopRing').onclick = () => {
    ringingPhone = false;
    $('btnRingPhone').classList.remove('active');
    $('qaRingLabel').textContent = 'Find phone';
    apiJson('/api/phone/ring', ringPayload({ stop: true }))
      .then(() => say('Muted ringing'))
      .catch(e => say(e.message, 'err'));
  };

  document.querySelectorAll('[data-ptoggle]').forEach(btn => {
    btn.onclick = async () => {
      const kind = btn.dataset.ptoggle;
      const t = selectedTelemetry();
      if (kind === 'dnd' && t && t.dndAccess === false) {
        say('Allow Do Not Disturb access in the ForwardClash phone app first', 'err');
        return;
      }
      if (kind === 'ringer' && t && t.ringer === 'silent' && t.dndAccess === false) {
        say('Allow Do Not Disturb access in the ForwardClash phone app to exit silent mode', 'err');
        return;
      }
      const wasOn = btn.classList.contains('on');
      if (kind !== 'ringer') btn.classList.toggle('on', !wasOn);
      try {
        await apiJson('/api/phone/toggle', ringPayload({ kind, value: btn.dataset.val || 'toggle' }));
        say('Sent ' + kind);
        setTimeout(() => refreshAll().catch(() => {}), 700);
      } catch (e) {
        if (kind !== 'ringer') btn.classList.toggle('on', wasOn);
        say(e.message, 'err');
      }
    };
  });
  $('volSlider').oninput = e => { $('volValLbl').textContent = e.target.value; };
  $('volSlider').onchange = e => apiJson('/api/phone/toggle', ringPayload({ kind: 'volume', value: Number(e.target.value) }))
    .then(() => say('Sent volume ' + e.target.value))
    .catch(err => say(err.message, 'err'));
  $('briSlider').oninput = e => { $('briValLbl').textContent = Math.round((Number(e.target.value) / 255) * 100) + '%'; };
  $('briSlider').onchange = e => {
    const t = selectedTelemetry();
    if (t && t.writeSettings === false) {
      say('Allow Modify system settings in the ForwardClash phone app first', 'err');
      return;
    }
    apiJson('/api/phone/toggle', ringPayload({ kind: 'brightness', value: Number(e.target.value) }))
      .then(() => say('Sent brightness'))
      .catch(err => say(err.message, 'err'));
  };

  $('handoffPhoneBtn').onclick = () => {
    const url = $('handoffUrl').value.trim();
    if (!url) { $('handoffUrl').focus(); say('Enter a URL first', 'err'); return; }
    apiJson('/api/handoff', { url, target: 'phone' }).then(() => say('Opened on phone')).catch(e => say(e.message, 'err'));
  };
  $('handoffPcBtn').onclick = () => {
    const url = $('handoffUrl').value.trim();
    if (!url) { $('handoffUrl').focus(); say('Enter a URL first', 'err'); return; }
    apiJson('/api/handoff', { url, target: 'pc' }).then(() => say('Opened on PC')).catch(e => say(e.message, 'err'));
  };

  document.querySelectorAll('[data-mact]').forEach(btn => {
    btn.onclick = () => {
      const payload = { target: btn.dataset.mtarget, action: btn.dataset.mact };
      const dev = selectedDevice();
      if (payload.target === 'phone' && dev && dev.deviceId) payload.deviceId = dev.deviceId;
      apiJson('/api/media/cmd', payload).then(() => say('Media command sent')).catch(e => say(e.message, 'err'));
    };
  });
  function renderPhoneMedia(map) {
    const dev = selectedDevice();
    const m = (dev && dev.deviceId && map && map[dev.deviceId]) || Object.values(map || {})[0];
    if (!m || (!m.title && !m.artist && !m.package && !m.app)) {
      $('pmTitle').textContent = 'Nothing playing';
      $('pmArtist').textContent = 'Phone player';
      $('pmSourceBadge').textContent = 'PHONE';
      return;
    }
    const pkg = m.package ? String(m.package).split('.').pop() : '';
    $('pmTitle').textContent = m.title || 'Nothing playing';
    $('pmArtist').textContent = m.artist || 'Phone player';
    $('pmSourceBadge').textContent = (m.app || pkg || 'PHONE').toUpperCase();
  }

  $('camSnapBtn').onclick = () => apiJson('/api/camera/request', ringPayload({ mode: 'photo' })).then(() => say('Requested camera shot')).catch(e => say(e.message, 'err'));
  $('camScanBtn').onclick = e => { e.stopPropagation(); apiJson('/api/camera/request', ringPayload({ mode: 'scan' })).then(() => say('Requested document scan')).catch(err => say(err.message, 'err')); };
  $('qaWebcamBtn').onclick = () => { switchTab('mirror'); document.querySelector('.app-sub-tab[data-apane="camera"]').click(); $('webcamStartBtn').click(); };
  $('voiceRecBtn').onclick = e => { e.stopPropagation(); apiJson('/api/camera/request', ringPayload({ mode: 'voice' })).then(() => say('Requested voice note')).catch(err => say(err.message, 'err')); };

  $('homeTypeToggleBtn').onclick = () => {
    const drw = $('homeTypeDrawer');
    drw.hidden = !drw.hidden;
    $('homeTypeToggleBtn').textContent = drw.hidden ? 'Start' : 'Hide';
    if (!drw.hidden) $('homeTypeInput').focus();
  };
  $('homeTypeSendBtn').onclick = async () => {
    const text = $('homeTypeInput').value;
    if (!text) { $('homeTypeInput').focus(); say('Enter text to type', 'err'); return; }
    try {
      const res = await apiJson('/api/phone/type', ringPayload({ text, enter: false }));
      $('homeTypeInput').value = '';
      say(res.via === 'adb' ? 'Typed on phone (adb)' : 'Typed on phone');
    } catch (e) {
      say(e.message, 'err');
    }
  };

  /* NOTIFICATIONS WITH UNDO DISMISS & APP FILTERS */
  function showUndo(label, items) {
    lastDismissedBatch = items;
    $('homeUndoText').textContent = label;
    $('notifUndoText').textContent = label;
    $('homeUndoBanner').hidden = false;
    $('notifUndoBanner').hidden = false;
    clearTimeout(undoTimer);
    undoTimer = setTimeout(clearUndoState, 6000);
  }
  function clearUndoState() {
    $('homeUndoBanner').hidden = true;
    $('notifUndoBanner').hidden = true;
    lastDismissedBatch = [];
  }
  function applyUndo() {
    lastDismissedBatch.forEach(k => dismissedNotifs.delete(k));
    clearUndoState();
    renderNotifications(overviewCache.notifications || {});
    say('Notification restored');
  }
  $('homeUndoBtn').onclick = applyUndo;
  $('notifUndoBtn').onclick = applyUndo;
  $('homeUndoClose').onclick = clearUndoState;
  $('notifUndoClose').onclick = clearUndoState;

  function dismissLocalNotif(n) {
    const k = n.key || (n.appName + ':' + n.title + ':' + n.postTime);
    dismissedNotifs.set(k, Date.now());
    showUndo(`Dismissed ${n.appName || 'notification'}`, [k]);
    renderNotifications(overviewCache.notifications || {});
    apiJson('/api/phone/notifications/action', { op: 'dismiss', key: n.key, deviceId: n.deviceId }).catch(() => {});
  }

  function renderNotifications(snap) {
    const rawList = notifViewMode === 'history' ? (snap.history || []) : (snap.active || []);
    const activeClean = (snap.active || []).filter(n => !dismissedNotifs.has(n.key || (n.appName + ':' + n.title + ':' + n.postTime)));
    const list = rawList.filter(n => !dismissedNotifs.has(n.key || (n.appName + ':' + n.title + ':' + n.postTime)));

    $('badgeNotif').textContent = activeClean.length;
    $('badgeNotif').hidden = !activeClean.length;
    $('badgeNotifDot').hidden = !activeClean.length;
    $('homeNotifCount').textContent = activeClean.length;

    const appFilterBox = $('notifAppFilters');
    clear(appFilterBox);
    const apps = Array.from(new Set(list.map(n => n.appName).filter(Boolean)));
    if (apps.length > 1) {
      const allChip = el('button', 'chip' + (activeNotifApp === 'all' ? ' on' : ''), 'All apps');
      allChip.type = 'button';
      allChip.onclick = () => { activeNotifApp = 'all'; renderNotifications(overviewCache.notifications || {}); };
      appFilterBox.appendChild(allChip);
      apps.forEach(appName => {
        const c = el('button', 'chip' + (activeNotifApp === appName ? ' on' : ''), appName);
        c.type = 'button';
        c.onclick = () => { activeNotifApp = appName; renderNotifications(overviewCache.notifications || {}); };
        appFilterBox.appendChild(c);
      });
    }

    const q = ($('notifSearch').value || '').toLowerCase();
    const filtered = list.filter(n => {
      if (activeNotifFilter === 'msg' && !n.canReply) return false;
      if (activeNotifFilter === 'code' && !n.otp) return false;
      if (activeNotifApp !== 'all' && n.appName !== activeNotifApp) return false;
      if (!q) return true;
      return `${n.appName || ''} ${n.title || ''} ${n.text || ''}`.toLowerCase().includes(q);
    });

    const otpItem = activeClean.find(n => n.otp);
    const otpBox = $('otpHighlight');
    if (otpItem) {
      clear(otpBox);
      otpBox.hidden = false;
      otpBox.appendChild(el('strong', '', `Verification code ${otpItem.otp} from ${otpItem.appName || 'Phone'}`));
      const cp = el('button', 'primary sm', 'Copy code');
      cp.onclick = () => copyText(otpItem.otp);
      otpBox.appendChild(cp);
    } else {
      otpBox.hidden = true;
    }

    const homeBox = $('homeRecentAlerts');
    clear(homeBox);
    if (!activeClean.length) {
      homeBox.appendChild(el('div', 'empty', 'No active phone notifications'));
    } else {
      activeClean.slice(0, 5).forEach(n => {
        const row = el('div', 'row-item');
        const av = el('div', 'av', initials(n.appName || 'N'));
        const info = el('div', 'row-info');
        info.appendChild(el('strong', '', `${n.appName || 'Notification'} - ${n.title || ''}`));
        info.appendChild(el('span', '', n.text || ''));
        const acts = el('div', 'btn-row');
        if (n.otp) {
          const ob = el('button', 'primary xs', 'Copy ' + n.otp);
          ob.onclick = () => copyText(n.otp);
          acts.appendChild(ob);
        }
        if (n.canReply) {
          const rp = el('button', 'tonal xs', 'Reply');
          rp.onclick = () => { switchTab('notifications'); renderNotifDetail(n); };
          acts.appendChild(rp);
        }
        const ds = el('button', 'icon-btn sm', '');
        ds.innerHTML = '<svg><use href="#i-close"/></svg>';
        ds.title = 'Dismiss';
        ds.onclick = () => dismissLocalNotif(n);
        acts.appendChild(ds);
        row.append(av, info, acts);
        homeBox.appendChild(row);
      });
    }

    const feed = $('notifFeed');
    clear(feed);
    if (!filtered.length) {
      feed.appendChild(el('div', 'empty', 'No matching notifications'));
      return;
    }
    filtered.forEach(n => {
      const it = el('button', 'feed-item');
      const av = el('div', 'av', initials(n.appName || 'N'));
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', n.title || n.appName || 'Notification'));
      info.appendChild(el('span', '', `${n.appName || ''} - ${fmtTime(n.postTime)}`));
      it.append(av, info);
      if (n.otp) it.appendChild(el('span', 'chip on', n.otp));
      it.onclick = () => {
        feed.querySelectorAll('.feed-item').forEach(x => x.classList.remove('on'));
        it.classList.add('on');
        renderNotifDetail(n);
      };
      feed.appendChild(it);
    });
  }

  function renderNotifDetail(n) {
    $('notifDetailEmpty').hidden = true;
    const body = $('notifDetailBody');
    body.hidden = false;
    clear(body);

    const head = el('div', 'card-head');
    head.appendChild(el('span', 'hint', n.appName || 'App'));
    const ds = el('button', 'ghost sm', 'Dismiss');
    ds.onclick = () => { dismissLocalNotif(n); body.hidden = true; $('notifDetailEmpty').hidden = false; };
    head.appendChild(ds);
    body.appendChild(head);
    if (n.title) body.appendChild(el('h3', '', n.title));
    body.appendChild(el('p', '', n.text || ''));

    if (n.otp) {
      const row = el('div', 'btn-row');
      const cp = el('button', 'primary sm', 'Copy code ' + n.otp);
      cp.onclick = () => copyText(n.otp);
      row.appendChild(cp);
      body.appendChild(row);
    }

    if (n.actions && n.actions.length) {
      const arow = el('div', 'btn-row');
      n.actions.forEach((a, idx) => {
        const title = a.title || a;
        const ab = el('button', 'tonal sm', title);
        ab.onclick = () => apiJson('/api/phone/notifications/action', { op: 'action', key: n.key, deviceId: n.deviceId, actionIndex: idx, actionTitle: title })
          .then(() => say(title))
          .catch(e => say(e.message, 'err'));
        arow.appendChild(ab);
      });
      body.appendChild(arow);
    }

    if (n.canReply) {
      const form = el('div', 'inline-form');
      const rep = el('input');
      rep.type = 'text';
      rep.placeholder = 'Reply directly on phone...';
      const send = el('button', 'primary sm', 'Reply');
      send.onclick = async () => {
        if (!rep.value.trim()) { rep.focus(); say('Enter a reply first', 'err'); return; }
        try {
          await apiJson('/api/phone/notifications/action', { op: 'reply', key: n.key, deviceId: n.deviceId, text: rep.value });
          rep.value = '';
          say('Sent inline reply');
        } catch (e) { say(e.message, 'err'); }
      };
      form.append(rep, send);
      body.appendChild(form);
    }
  }

  $('nfAll').onclick = () => { activeNotifFilter = 'all'; renderNotifications(overviewCache.notifications || {}); };
  $('nfMsg').onclick = () => { activeNotifFilter = 'msg'; renderNotifications(overviewCache.notifications || {}); };
  $('nfCode').onclick = () => { activeNotifFilter = 'code'; renderNotifications(overviewCache.notifications || {}); };
  $('notifModeActive').onclick = () => { notifViewMode = 'active'; $('notifModeActive').classList.add('on'); $('notifModeHist').classList.remove('on'); renderNotifications(overviewCache.notifications || {}); };
  $('notifModeHist').onclick = () => { notifViewMode = 'history'; $('notifModeHist').classList.add('on'); $('notifModeActive').classList.remove('on'); renderNotifications(overviewCache.notifications || {}); };
  $('notifSearch').oninput = () => renderNotifications(overviewCache.notifications || {});
  $('notifClearAll').onclick = () => apiJson('/api/phone/notifications/action', ringPayload({ op: 'clear_all' }))
    .then(() => { clearUndoState(); refreshAll(); say('Cleared notifications'); })
    .catch(e => say(e.message, 'err'));
  $('notifOpenTimelineBtn').onclick = () => switchTab('timeline');
  $('homeClearAlertsBtn').onclick = () => $('notifClearAll').click();
  $('homeOpenAlertsBtn').onclick = () => switchTab('notifications');

  /* MESSAGES */
  async function loadThreads() {
    const snap = await apiJson('/api/phone/messages/thread').catch(() => ({ threads: [] }));
    const box = $('msgThreads');
    clear(box);
    const q = ($('msgFilter').value || '').toLowerCase();
    const list = (snap.threads || []).filter(t => {
      const isSms = !t.app || /sms|messages/i.test(t.app);
      if (activeMsgKind === 'sms' && !isSms) return false;
      if (activeMsgKind === 'chat' && isSms) return false;
      if (!q) return true;
      return `${t.contact || ''} ${t.address || ''} ${t.snippet || ''}`.toLowerCase().includes(q);
    });
    if (!list.length) {
      box.appendChild(el('div', 'empty', 'No conversations match'));
      return;
    }
    list.forEach(t => {
      const title = t.name || t.contact || t.address || 'Conversation';
      const it = el('button', 'feed-item' + (activeThread && activeThread.threadId === t.threadId ? ' on' : ''));
      it.appendChild(el('div', 'av', initials(title)));
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', title));
      info.appendChild(el('span', '', t.snippet || t.app || ''));
      it.appendChild(info);
      it.onclick = () => openThread(t);
      box.appendChild(it);
    });
  }

  async function openThread(t) {
    activeThread = t;
    const title = t.name || t.contact || t.address || 'Conversation';
    $('msgThreadAv').textContent = initials(title);
    $('msgThreadTitle').textContent = title;
    $('msgThreadApp').textContent = `${t.app || 'SMS'} ${t.address ? '/ ' + t.address : ''}`;
    $('msgCallPersonBtn').hidden = !t.address;
    $('msgCallPersonBtn').onclick = () => apiJson('/api/phone/calls/action', { op: 'dial', number: t.address, deviceId: t.deviceId || selectedDeviceId() })
      .then(() => say('Dialing ' + t.address))
      .catch(e => say(e.message, 'err'));
    const qs = `?id=${encodeURIComponent(t.threadId)}&deviceId=${encodeURIComponent(t.deviceId || '')}`;
    const data = await apiJson('/api/phone/messages/thread' + qs).catch(() => ({ messages: [] }));
    const body = $('msgBody');
    clear(body);
    (data.messages || []).forEach(m => {
      const b = el('div', 'bubble ' + (m.outgoing ? 'out' : 'in'));
      b.appendChild(document.createTextNode(m.text || m.body || ''));
      const sm = el('small', '', fmtTime(m.ts));
      b.appendChild(sm);
      body.appendChild(b);
    });
    body.scrollTop = body.scrollHeight;
  }

  document.querySelectorAll('.msg-kind-chip').forEach(c => {
    c.onclick = () => {
      activeMsgKind = c.dataset.mkind;
      document.querySelectorAll('.msg-kind-chip').forEach(x => x.classList.toggle('on', x === c));
      loadThreads();
    };
  });
  $('msgFilter').oninput = loadThreads;
  $('msgSyncBtn').onclick = () => apiJson('/api/phone/messages/send', ringPayload({ op: 'sync' }))
    .then(() => { setTimeout(loadThreads, 1200); say('Syncing SMS'); })
    .catch(e => say(e.message, 'err'));
  $('msgNewBtn').onclick = () => { $('newMsgBar').hidden = !$('newMsgBar').hidden; };
  $('newMsgCancel').onclick = () => { $('newMsgBar').hidden = true; };
  $('newMsgSendBtn').onclick = async () => {
    const address = $('newMsgTo').value.trim();
    const text = $('newMsgText').value.trim();
    if (!address || !text) {
      if (!address) $('newMsgTo').focus(); else $('newMsgText').focus();
      say('Enter recipient and message', 'err');
      return;
    }
    try {
      await apiJson('/api/phone/messages/send', ringPayload({ op: 'send', address, text }));
      $('newMsgBar').hidden = true;
      $('newMsgText').value = '';
      say('SMS queued for phone');
    } catch (e) { say(e.message, 'err'); }
  };
  async function sendThreadReply() {
    if (!activeThread) { say('Select a conversation first', 'err'); return; }
    const text = $('msgComposer').value.trim();
    if (!text) { $('msgComposer').focus(); say('Enter a message first', 'err'); return; }
    try {
      await apiJson('/api/phone/messages/send', {
        op: activeThread.notifKey ? 'reply_chat' : 'send',
        threadId: activeThread.threadId,
        address: activeThread.address,
        deviceId: activeThread.deviceId || selectedDeviceId(),
        key: activeThread.notifKey,
        text
      });
      $('msgComposer').value = '';
      say('Message queued for phone');
      openThread(activeThread);
    } catch (e) { say(e.message, 'err'); }
  }
  $('msgSendBtn').onclick = sendThreadReply;
  $('msgComposer').onkeydown = e => { if (e.key === 'Enter') sendThreadReply(); };
  $('msgAttachInput').onchange = e => {
    if (e.target.files.length) uploadFiles(e.target.files, 'outbox');
    e.target.value = '';
  };

  /* CALLS */
  function renderCalls(c) {
    const active = c.active || {};
    const calls = Object.values(active);
    $('badgeCall').hidden = !calls.length;
    const ban = $('activeCallCard');
    if (calls.length) {
      const call = calls[0];
      ban.hidden = false;
      clear(ban);
      const row = el('div', 'row-between');
      row.appendChild(el('strong', '', `${call.state === 'ringing' ? 'Incoming call' : 'Active call'}: ${call.name || call.number || 'Unknown'}`));
      const acts = el('div', 'btn-row');
      if (call.state === 'ringing') {
        const a = el('button', 'primary sm', 'Answer');
        a.onclick = () => apiJson('/api/phone/calls/action', { op: 'answer', deviceId: call.deviceId }).then(() => say('Answered')).catch(e => say(e.message, 'err'));
        const d = el('button', 'danger sm', 'Decline');
        d.onclick = () => apiJson('/api/phone/calls/action', { op: 'decline', deviceId: call.deviceId }).then(() => say('Declined')).catch(e => say(e.message, 'err'));
        acts.append(a, d);
      } else {
        const s = el('button', 'ghost sm', 'Speaker');
        s.onclick = () => apiJson('/api/phone/calls/action', { op: 'speaker', deviceId: call.deviceId }).then(() => say('Toggled speaker')).catch(e => say(e.message, 'err'));
        const m = el('button', 'ghost sm', 'Mute');
        m.onclick = () => apiJson('/api/phone/calls/action', { op: 'mute', deviceId: call.deviceId }).then(() => say('Toggled mute')).catch(e => say(e.message, 'err'));
        const h = el('button', 'danger sm', 'Hang up');
        h.onclick = () => apiJson('/api/phone/calls/action', { op: 'hangup', deviceId: call.deviceId }).then(() => say('Ended call')).catch(e => say(e.message, 'err'));
        acts.append(s, m, h);
      }
      row.appendChild(acts);
      ban.appendChild(row);
    } else {
      ban.hidden = true;
    }

    const q = ($('contactSearch').value || '').toLowerCase();
    const recentBox = $('callLogList');
    clear(recentBox);
    (c.logs || []).filter(entry => !q || `${entry.name || ''} ${entry.number || ''}`.toLowerCase().includes(q)).forEach(entry => {
      const it = el('div', 'feed-item');
      it.appendChild(el('div', 'av', initials(entry.name || entry.number || 'C')));
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', entry.name || entry.number || 'Call'));
      info.appendChild(el('span', '', `${entry.kind || 'call'} - ${fmtTime(entry.ts)}`));
      const cb = el('button', 'tonal xs', 'Dial');
      cb.onclick = ev => { ev.stopPropagation(); apiJson('/api/phone/calls/action', ringPayload({ op: 'dial', number: entry.number })).then(() => say('Dialing ' + entry.number)).catch(e => say(e.message, 'err')); };
      it.append(info, cb);
      enableKeys(it);
      it.onclick = () => { $('dialInput').value = entry.number || ''; matchDialContact(); };
      recentBox.appendChild(it);
    });

    const ctBox = $('contactsList');
    clear(ctBox);
    (c.contacts || []).filter(ct => !q || `${ct.name || ''} ${ct.number || ''}`.toLowerCase().includes(q)).forEach(ct => {
      const it = el('div', 'feed-item');
      it.appendChild(el('div', 'av', initials(ct.name || ct.number || 'C')));
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', ct.name || ct.number));
      info.appendChild(el('span', '', ct.number || ''));
      const cb = el('button', 'tonal xs', 'Call');
      cb.onclick = ev => { ev.stopPropagation(); apiJson('/api/phone/calls/action', ringPayload({ op: 'dial', number: ct.number })).then(() => say('Dialing ' + ct.number)).catch(e => say(e.message, 'err')); };
      it.append(info, cb);
      enableKeys(it);
      it.onclick = () => { $('dialInput').value = ct.number || ''; matchDialContact(); };
      ctBox.appendChild(it);
    });
  }

  function matchDialContact() {
    const val = $('dialInput').value.replace(/\D/g, '');
    const hit = ((overviewCache.calls && overviewCache.calls.contacts) || []).find(ct => ct.number && ct.number.replace(/\D/g, '').includes(val));
    if (val && hit) {
      $('dialMatchedName').textContent = hit.name;
      $('dialMatchedSub').textContent = hit.number;
      $('dialMatchedCard').hidden = false;
    } else {
      $('dialMatchedCard').hidden = true;
    }
  }
  $('dialInput').oninput = matchDialContact;
  document.querySelectorAll('.kbtn').forEach(b => {
    b.onclick = () => {
      $('dialInput').value += b.querySelector('strong').textContent;
      matchDialContact();
    };
  });
  $('dialClearBtn').onclick = () => { $('dialInput').value = ''; $('dialMatchedCard').hidden = true; };
  $('dialBtn').onclick = () => {
    const number = $('dialInput').value.trim();
    if (!number) { $('dialInput').focus(); say('Enter a phone number', 'err'); return; }
    apiJson('/api/phone/calls/action', ringPayload({ op: 'dial', number }))
      .then(() => say('Dialing ' + number))
      .catch(e => say(e.message, 'err'));
  };
  $('callSyncBtn').onclick = () => apiJson('/api/phone/calls/action', ringPayload({ op: 'sync' }))
    .then(() => { say('Syncing calls'); setTimeout(refreshAll, 1200); })
    .catch(e => say(e.message, 'err'));
  $('callTabRecent').onclick = () => { activeCallTab = 'recent'; $('callTabRecent').classList.add('on'); $('callTabContacts').classList.remove('on'); $('callLogList').hidden = false; $('contactsList').hidden = true; };
  $('callTabContacts').onclick = () => { activeCallTab = 'contacts'; $('callTabContacts').classList.add('on'); $('callTabRecent').classList.remove('on'); $('callLogList').hidden = true; $('contactsList').hidden = false; };
  $('contactSearch').oninput = () => renderCalls(overviewCache.calls || {});

  /* PHOTOS & FILES */
  async function loadAuthImg(imgEl, url) {
    const r = await api(url).catch(() => null);
    if (r && r.ok) {
      const b = await r.blob();
      const objectUrl = URL.createObjectURL(b);
      imgEl.onload = imgEl.onerror = () => URL.revokeObjectURL(objectUrl);
      imgEl.src = objectUrl;
    }
  }

  async function loadPhonePhotos() {
    const devId = selectedDeviceId();
    const qs = `album=${encodeURIComponent(activeAlbum)}&limit=60` + (devId ? `&deviceId=${encodeURIComponent(devId)}` : '');
    const data = await apiJson('/api/phone/photos?' + qs).catch(() => ({ photos: [] }));
    photosList = data.items || data.photos || [];
    const container = $('photosGrid');
    clear(container);
    if (!photosList.length) {
      container.appendChild(el('div', 'empty', 'No photos loaded yet. Grant Media access on your phone and click Refresh gallery.'));
      return;
    }
    const thumbnails = [];
    const byDay = new Map();
    photosList.forEach((p, idx) => {
      const label = fmtDayHeader(p.ts || p.dateAdded);
      if (!byDay.has(label)) byDay.set(label, []);
      byDay.get(label).push({ p, idx });
    });

    byDay.forEach((entries, dayLabel) => {
      const grp = el('div', 'day-group');
      grp.appendChild(el('h4', '', dayLabel));
      const grid = el('div', 'photo-grid');
      entries.forEach(({ p, idx }) => {
        const tile = el('div', 'photo-tile' + (photoSelectMode ? ' selectable' : '') + (selectedPhotoIds.has(p.id) ? ' selected' : ''));
        const img = el('img');
        img.alt = p.name || 'Photo';
        thumbnails.push({ img, id: p.id });
        const chk = el('div', 'photo-check');
        chk.innerHTML = '<svg style="width:14px;height:14px"><use href="#i-check"/></svg>';
        tile.append(img, chk);
        tile.onclick = () => {
          if (photoSelectMode) {
            if (selectedPhotoIds.has(p.id)) selectedPhotoIds.delete(p.id);
            else selectedPhotoIds.add(p.id);
            tile.classList.toggle('selected', selectedPhotoIds.has(p.id));
            $('photosDownloadSelBtn').textContent = `Save selected (${selectedPhotoIds.size})`;
            $('photosDownloadSelBtn').hidden = !selectedPhotoIds.size;
          } else {
            openPhotoViewer(idx);
          }
        };
        grid.appendChild(tile);
      });
      grp.appendChild(grid);
      container.appendChild(grp);
    });
    async function loadThumbnails() {
      while (thumbnails.length && activeTab === 'photos') {
        const { img, id } = thumbnails.shift();
        if (!img.isConnected) return;
        const devId = selectedDeviceId();
        await loadAuthImg(img, '/api/phone/photo/thumb?id=' + encodeURIComponent(id) + (devId ? '&deviceId=' + encodeURIComponent(devId) : ''));
      }
    }
    await Promise.all([loadThumbnails(), loadThumbnails()]);
  }

  function openPhotoViewer(idx) {
    if (idx < 0 || idx >= photosList.length) return;
    viewerPhotoIndex = idx;
    const p = photosList[idx];
    $('viewerTitle').textContent = p.name || 'Photo';
    const devId = selectedDeviceId();
    loadAuthImg($('viewerImg'), '/api/phone/photo/full?id=' + encodeURIComponent(p.id) + (devId ? '&deviceId=' + encodeURIComponent(devId) : ''));
    $('viewer').hidden = false;
  }
  $('viewerPrevBtn').onclick = () => openPhotoViewer(Math.max(0, viewerPhotoIndex - 1));
  $('viewerNextBtn').onclick = () => openPhotoViewer(Math.min(photosList.length - 1, viewerPhotoIndex + 1));
  $('viewerCloseBtn').onclick = () => { $('viewer').hidden = true; };
  $('viewerSaveBtn').onclick = async () => {
    const p = photosList[viewerPhotoIndex];
    if (!p) return;
    try {
      const devId = selectedDeviceId();
      const r = await api('/api/phone/photo/full?id=' + encodeURIComponent(p.id) + (devId ? '&deviceId=' + encodeURIComponent(devId) : ''));
      if (!r.ok) throw new Error('Could not download photo');
      const blob = await r.blob();
      const a = el('a');
      a.href = URL.createObjectURL(blob);
      a.download = p.name || 'photo.jpg';
      a.click();
      say('Saved ' + (p.name || 'photo.jpg'));
    } catch (e) { say(e.message, 'err'); }
  };
  $('viewerTrashBtn').onclick = async () => {
    const p = photosList[viewerPhotoIndex];
    if (!p) return;
    try {
      await apiJson('/api/phone/photo/action', ringPayload({ op: 'trash', id: p.id }));
      $('viewer').hidden = true;
      say('Deleted photo');
      loadPhonePhotos();
    } catch (e) { say(e.message, 'err'); }
  };

  $('photosSelectBtn').onclick = () => {
    photoSelectMode = !photoSelectMode;
    if (!photoSelectMode) selectedPhotoIds.clear();
    $('photosSelectBtn').textContent = photoSelectMode ? 'Done' : 'Select';
    $('photosDownloadSelBtn').hidden = !photoSelectMode || !selectedPhotoIds.size;
    loadPhonePhotos();
  };
  $('photosDownloadSelBtn').onclick = async () => {
    try {
      const devId = selectedDeviceId();
      for (const id of selectedPhotoIds) {
        const p = photosList.find(x => x.id === id);
        if (!p) continue;
        const r = await api('/api/phone/photo/full?id=' + encodeURIComponent(p.id) + (devId ? '&deviceId=' + encodeURIComponent(devId) : ''));
        if (!r.ok) throw new Error('Could not download ' + (p.name || 'photo'));
        const blob = await r.blob();
        const a = el('a');
        a.href = URL.createObjectURL(blob);
        a.download = p.name || 'photo.jpg';
        a.click();
      }
      say('Saved selected photos');
    } catch (e) { say(e.message, 'err'); }
  };
  document.querySelectorAll('.album-btn').forEach(b => {
    b.onclick = () => {
      activeAlbum = b.dataset.album;
      document.querySelectorAll('.album-btn').forEach(x => x.classList.toggle('on', x === b));
      loadPhonePhotos();
    };
  });
  $('loadPhotosBtn').onclick = loadPhonePhotos;

  function setPhotosSubtab(which) {
    $('pfTabPhotos').classList.toggle('on', which === 'photos');
    $('pfTabStorage').classList.toggle('on', which === 'storage');
    $('pfTabTransfers').classList.toggle('on', which === 'transfers');
    $('pfPhotosView').hidden = which !== 'photos';
    $('pfStorageView').hidden = which !== 'storage';
    $('pfTransfersView').hidden = which !== 'transfers';
    $('photosToolbar').hidden = which !== 'photos';
  }
  $('pfTabPhotos').onclick = () => setPhotosSubtab('photos');
  $('pfTabStorage').onclick = () => { setPhotosSubtab('storage'); browsePhoneStorage(storagePath); };
  $('pfTabTransfers').onclick = () => { setPhotosSubtab('transfers'); loadFiles(); browsePcFolder(pcPath); };

  async function browsePhoneStorage(path) {
    storagePath = path || '/sdcard';
    $('storPathInput').value = storagePath;
    const requestedPath = storagePath;
    const box = $('storEntries');
    const devId = selectedDeviceId();
    let data;
    try {
      data = await apiJson('/api/phone/storage?path=' + encodeURIComponent(requestedPath) + (devId ? '&deviceId=' + encodeURIComponent(devId) : ''));
    } catch (e) {
      if (requestedPath !== storagePath) return;
      clear(box);
      const feedback = el('div', 'empty', e.message);
      feedback.setAttribute('role', 'status');
      box.appendChild(feedback);
      return;
    }
    if (requestedPath !== storagePath) return;
    clear(box);
    const entries = data.entries || [];
    if (!entries.length) box.appendChild(el('div', 'empty', 'This folder is empty.'));
    entries.forEach(it => {
      const row = el('div', 'row-item' + (it.isDir ? ' click' : ''));
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', it.name));
      info.appendChild(el('span', '', it.isDir ? 'Folder' : `${it.size || 0} B`));
      row.appendChild(info);
      if (it.isDir) {
        enableKeys(row);
        row.onclick = () => browsePhoneStorage(it.path);
      } else {
        const dl = el('button', 'tonal xs', 'Download');
        dl.onclick = async () => {
          try {
            const dId = selectedDeviceId();
            const r = await api('/api/phone/storage/download?path=' + encodeURIComponent(it.path) + (dId ? '&deviceId=' + encodeURIComponent(dId) : ''));
            if (!r.ok) throw new Error('Could not download ' + it.name);
            const b = await r.blob();
            const a = el('a');
            a.href = URL.createObjectURL(b);
            a.download = it.name;
            a.click();
            say('Downloaded ' + it.name);
          } catch (e) { say(e.message, 'err'); }
        };
        row.appendChild(dl);
      }
      box.appendChild(row);
    });
  }
  $('storGoBtn').onclick = () => browsePhoneStorage($('storPathInput').value);
  $('storUpBtn').onclick = () => {
    const parts = storagePath.replace(/\/+$/, '').split('/');
    if (parts.length > 2) parts.pop();
    browsePhoneStorage(parts.join('/') || '/sdcard');
  };
  $('storMkdirBtn').onclick = async () => {
    const name = prompt('Folder name');
    if (name && name.trim()) {
      try {
        await apiJson('/api/phone/storage/action', ringPayload({ op: 'mkdir', path: storagePath.replace(/\/$/, '') + '/' + name.trim() }));
        say('Created folder ' + name.trim());
        browsePhoneStorage(storagePath);
      } catch (e) { say(e.message, 'err'); }
    }
  };

  /* TRANSFERS, OUTBOX & LOCALSEND */
  async function loadFiles() {
    const data = await apiJson('/api/files/all').catch(() => null);
    if (!data) {
      for (const id of ['inboxList', 'outboxList']) {
        const retry = el('button', 'ghost sm', 'Retry');
        retry.onclick = loadFiles;
        $(id).replaceChildren(el('span', 'hint', 'Could not load files.'), retry);
      }
      return;
    }
    if (data.inboxDir) $('inboxDirLabel').textContent = data.inboxDir;
    renderFileList($('inboxList'), data.inbox || [], 'inbox');
    renderFileList($('outboxList'), data.outbox || [], 'outbox');
  }
  function renderFileList(box, list, boxKind) {
    clear(box);
    if (!list.length) {
      box.appendChild(el('div', 'empty', boxKind === 'outbox' ? 'No staged files yet' : 'No received files yet'));
      return;
    }
    list.forEach(f => {
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', f.name));
      info.appendChild(el('span', '', `${f.size || 0} B`));
      const acts = el('div', 'btn-row');
      const dl = el('a', 'btn tonal xs', 'Download');
      dl.href = authUrl(`/api/download?box=${boxKind}&name=${encodeURIComponent(f.name)}`);
      dl.download = f.name;
      const del = el('button', 'ghost xs', 'Remove');
      del.onclick = () => {
        if (!confirm('Remove ' + f.name + ' from this PC?')) return;
        apiJson('/api/files/delete', { name: f.name, box: boxKind })
        .then(() => { say('Removed ' + f.name); loadFiles(); })
        .catch(e => say(e.message, 'err'));
      };
      acts.append(dl, del);
      row.append(info, acts);
      box.appendChild(row);
    });
  }
  function uploadFiles(files, boxMode) {
    const dest = boxMode || uploadDestBox;
    const queue = Array.from(files);
    $('upBox').hidden = false;
    let i = 0;
    function next() {
      if (i >= queue.length) {
        $('upBox').hidden = true;
        loadFiles();
        say(dest === 'outbox' ? 'Staged files for phone' : 'Uploaded to PC');
        return;
      }
      const f = queue[i++];
      const xhr = new XMLHttpRequest();
      xhr.open('POST', `/api/upload?name=${encodeURIComponent(f.name)}&box=${encodeURIComponent(dest)}`);
      const h = authHeaders();
      Object.keys(h).forEach(k => xhr.setRequestHeader(k, h[k]));
      xhr.upload.onprogress = ev => {
        if (ev.lengthComputable) {
          $('upName').textContent = f.name;
          $('upPct').textContent = Math.round((ev.loaded / ev.total) * 100) + '%';
          $('bar').value = ev.loaded / ev.total;
        }
      };
      function failed() {
        $('upBox').hidden = true;
        loadFiles();
        say('Upload stopped at ' + f.name + '. Choose the remaining files to retry.', 'err');
      }
      xhr.onerror = failed;
      xhr.onload = () => {
        if (xhr.status >= 200 && xhr.status < 300) next();
        else failed();
      };
      xhr.send(f);
    }
    next();
  }
  $('upDestInbox').onclick = () => { uploadDestBox = 'inbox'; $('upDestInbox').classList.add('on'); $('upDestOutbox').classList.remove('on'); $('upSubLabel').textContent = 'Saved into Downloads\\ForwardClash\\received'; };
  $('upDestOutbox').onclick = () => { uploadDestBox = 'outbox'; $('upDestOutbox').classList.add('on'); $('upDestInbox').classList.remove('on'); $('upSubLabel').textContent = 'Staged in send folder for phone and LocalSend'; };
  $('up').onchange = e => { if (e.target.files.length) uploadFiles(e.target.files); e.target.value = ''; };
  const dropZone = $('upDrop');
  dropZone.ondragover = e => { e.preventDefault(); dropZone.classList.add('drag'); };
  dropZone.ondragleave = () => dropZone.classList.remove('drag');
  dropZone.ondrop = e => { e.preventDefault(); dropZone.classList.remove('drag'); if (e.dataTransfer.files.length) uploadFiles(e.dataTransfer.files); };
  $('refreshFilesBtn').onclick = loadFiles;
  $('openInboxFolderBtn').onclick = () => apiJson('/api/files/open', { box: 'inbox' })
    .then(() => say('Opened received folder'))
    .catch(e => say(e.message, 'err'));
  $('openSendFolderBtn').onclick = () => apiJson('/api/files/open', { box: 'outbox' })
    .then(() => say('Opened send folder'))
    .catch(e => say(e.message, 'err'));
  $('lsPickSendBtn').onclick = () => { $('upDestOutbox').click(); $('up').click(); };

  function renderLocalSend(peers) {
    const box = $('localsendList');
    clear(box);
    if (!peers || !peers.length) {
      box.appendChild(el('div', 'empty', 'No nearby LocalSend peers detected on LAN'));
      return;
    }
    peers.forEach(p => {
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', p.alias || p.deviceModel || 'LocalSend Peer'));
      info.appendChild(el('span', '', `${p.ip}:${p.port}`));
      const btn = el('button', 'primary xs', 'Send staged');
      btn.onclick = async () => {
        try {
          const files = await apiJson('/api/files/all');
          const out = files.outbox || [];
          if (!out.length) { say('Stage a file in the send folder first', 'err'); return; }
          await apiJson('/api/localsend/send', { fingerprint: p.fingerprint, name: out[0].name });
          say(`Sent ${out[0].name} to ${p.alias || 'peer'}`);
        } catch (e) { say(e.message, 'err'); }
      };
      row.append(info, btn);
      box.appendChild(row);
    });
  }

  async function browsePcFolder(path) {
    const list = $('pcEntries');
    let d;
    try {
      d = await apiJson('/api/pc/browse?path=' + encodeURIComponent(path || ''));
    } catch (e) {
      clear(list);
      list.appendChild(el('div', 'empty', e.message));
      return;
    }
    pcPath = d.path || '';
    $('pcPathInput').value = pcPath;
    const rootsBox = $('pcRoots');
    if (d.roots && !rootsBox.children.length) {
      d.roots.forEach(rt => {
        const rb = el('button', 'ghost xs', rt.name);
        rb.onclick = () => browsePcFolder(rt.path);
        rootsBox.appendChild(rb);
      });
    }
    clear(list);
    if (!(d.entries || []).length) {
      list.appendChild(el('div', 'empty', 'This folder is empty'));
      return;
    }
    (d.entries || []).forEach(ent => {
      const row = el('div', 'row-item' + (ent.isDir ? ' click' : ''));
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', ent.name));
      info.appendChild(el('span', '', ent.isDir ? 'Folder' : `${ent.size || 0} B`));
      row.appendChild(info);
      if (ent.isDir) {
        enableKeys(row);
        row.onclick = () => browsePcFolder(ent.path);
      } else {
        const dl = el('a', 'btn tonal xs', 'Open');
        dl.href = authUrl('/api/pc/file?path=' + encodeURIComponent(ent.path));
        row.appendChild(dl);
      }
      list.appendChild(row);
    });
  }
  $('pcBrowseBtn').onclick = () => browsePcFolder($('pcPathInput').value);
  $('pcUpBtn').onclick = () => {
    const p = pcPath.replace(/[\\/]+$/, '');
    const sep = Math.max(p.lastIndexOf('\\'), p.lastIndexOf('/'));
    if (sep > 0) browsePcFolder(p.slice(0, sep + 1));
  };

  /* APPS GRID, APK INSTALL, MIRROR & WEBCAM */
  document.querySelectorAll('.app-sub-tab').forEach(b => {
    b.onclick = () => {
      document.querySelectorAll('.app-sub-tab').forEach(x => x.classList.toggle('on', x === b));
      ['apps', 'mirror', 'camera'].forEach(k => { $('apane-' + k).hidden = b.dataset.apane !== k; });
    };
  });

  async function installApkFile(f) {
    if (!f || !f.name.toLowerCase().endsWith('.apk')) {
      say('Select a valid .apk file', 'err');
      return;
    }
    say('Installing ' + f.name + ' onto phone...');
    try {
      const res = await api(`/api/phone/install-apk?name=${encodeURIComponent(f.name)}`, f, true);
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || 'Install failed');
      say('Installed ' + f.name);
      loadPhoneApps();
    } catch (e) { say(e.message, 'err'); }
  }
  $('apkInstallInput').onchange = e => { if (e.target.files[0]) installApkFile(e.target.files[0]); e.target.value = ''; };
  $('apane-apps').ondragover = e => e.preventDefault();
  $('apane-apps').ondrop = e => {
    e.preventDefault();
    const apk = Array.from(e.dataTransfer.files || []).find(f => f.name.toLowerCase().endsWith('.apk'));
    if (apk) installApkFile(apk);
  };

  async function loadPhoneApps(refresh = true) {
    const devId = selectedDeviceId();
    const qs = (refresh ? '?refresh=1' : '') + (devId ? (refresh ? '&' : '?') + 'deviceId=' + encodeURIComponent(devId) : '');
    const d = await apiJson('/api/phone/apps' + qs).catch(() => ({ apps: [] }));
    appsCache = d.apps || [];
    renderPhoneApps();
  }
  function makeAppTile(a) {
    const tile = el('div', 'app-tile');
    const pin = el('button', 'app-pin-btn' + (pinnedApps.has(a.package) ? ' pinned' : ''), pinnedApps.has(a.package) ? 'Pin' : '+');
    pin.type = 'button';
    pin.title = 'Pin app';
    pin.onclick = ev => {
      ev.stopPropagation();
      if (pinnedApps.has(a.package)) pinnedApps.delete(a.package);
      else pinnedApps.add(a.package);
      localStorage.setItem('fc.pinnedApps', JSON.stringify(Array.from(pinnedApps)));
      renderPhoneApps();
    };
    const palette = ['#8A5100', '#2F628C', '#65558F', '#3B6939', '#8F4A47', '#3B4858'];
    let h = 0;
    for (let i = 0; i < (a.label || a.package).length; i++) h = (h * 31 + (a.label || a.package).charCodeAt(i)) | 0;
    const icon = el('div', 'app-icon', initials(a.label || a.package));
    icon.style.background = palette[Math.abs(h) % palette.length];
    const lbl = el('span', 'app-name', a.label || a.package);
    tile.append(pin, icon, lbl);
    tile.onclick = () => {
      mirrorDevice(mirrorTarget(), { startApp: a.package })
        .then(() => say('Opening ' + (a.label || a.package)))
        .catch(e => say(e.message, 'err'));
    };
    return tile;
  }
  function renderPhoneApps() {
    const q = ($('appSearch').value || '').toLowerCase();
    const list = appsCache.filter(a => !q || `${a.label || ''} ${a.package || ''}`.toLowerCase().includes(q));
    const pinWrap = $('pinnedAppsWrap');
    const pinGrid = $('pinnedAppsGrid');
    clear(pinGrid);
    const pinnedList = appsCache.filter(a => pinnedApps.has(a.package));
    if (pinnedList.length && !q) {
      pinWrap.hidden = false;
      pinnedList.forEach(a => pinGrid.appendChild(makeAppTile(a)));
    } else {
      pinWrap.hidden = true;
    }

    const box = $('phoneAppsList');
    clear(box);
    if (!list.length) {
      box.appendChild(el('div', 'empty', 'Click Scan apps to load installed phone packages'));
      return;
    }
    list.forEach(a => box.appendChild(makeAppTile(a)));
  }
  $('loadAppsBtn').onclick = loadPhoneApps;
  $('appSearch').oninput = renderPhoneApps;

  document.querySelectorAll('.preset-chip').forEach(btn => {
    btn.onclick = () => {
      document.querySelectorAll('.preset-chip').forEach(x => x.classList.toggle('on', x === btn));
      $('mFps').value = btn.dataset.fps || '60';
      $('mSize').value = btn.dataset.size || '0';
      $('mScreenOff').checked = btn.dataset.screenoff === '1';
      $('mRecord').checked = btn.dataset.record === '1';
    };
  });
  $('mirrorGoBtn').onclick = () => {
    const extra = {
      fps: Number($('mFps').value),
      maxSize: Number($('mSize').value) || undefined,
      port: Number($('mPort').value) || undefined,
      pairPort: Number($('mPairPort').value) || undefined,
      code: $('mCode').value.trim() || undefined,
      screenOff: $('mScreenOff').checked,
      stayAwake: $('mStayAwake').checked,
      noAudio: $('mNoAudio').checked,
      record: $('mRecord').checked
    };
    mirrorDevice(mirrorTarget(), extra).then(() => say('Started screen mirror')).catch(e => say(e.message, 'err'));
  };

  $('typeSendBtn').onclick = () => {
    const text = $('typePhoneBox').value;
    if (!text) { $('typePhoneBox').focus(); say('Enter text to type', 'err'); return; }
    apiJson('/api/phone/type', ringPayload({ text, enter: false }))
      .then(res => { $('typePhoneBox').value = ''; say(res.via === 'adb' ? 'Typed on phone (adb)' : 'Typed on phone'); })
      .catch(e => say(e.message, 'err'));
  };
  $('typeSendEnterBtn').onclick = () => {
    const text = $('typePhoneBox').value;
    if (!text) { $('typePhoneBox').focus(); say('Enter text to type', 'err'); return; }
    apiJson('/api/phone/type', ringPayload({ text, enter: true }))
      .then(res => { $('typePhoneBox').value = ''; say(res.via === 'adb' ? 'Sent with Enter (adb)' : 'Sent with Enter'); })
      .catch(e => say(e.message, 'err'));
  };
  $('typePastePcBtn').onclick = () => apiJson('/api/clip').then(c => {
    if (c.text) $('typePhoneBox').value = c.text;
    else say('Clipboard is empty', 'err');
  }).catch(e => say(e.message, 'err'));

  $('webcamStartBtn').onclick = async () => {
    try {
      await apiJson('/api/camera/request', ringPayload({ mode: 'webcam_start' }));
      $('webcamWrap').hidden = false;
      clearInterval(webcamTimer);
      webcamTimer = setInterval(() => loadAuthImg($('webcamImg'), '/api/webcam/frame.jpg?ts=' + Date.now()), 250);
    } catch (e) { say(e.message, 'err'); }
  };
  $('webcamStopBtn').onclick = async () => {
    clearInterval(webcamTimer);
    $('webcamWrap').hidden = true;
    await apiJson('/api/camera/request', ringPayload({ mode: 'webcam_stop' })).catch(e => say(e.message, 'err'));
  };
  $('webcamSnapBtn').onclick = () => {
    const img = $('webcamImg');
    if (!img.naturalWidth) { say('Start the phone webcam first', 'err'); return; }
    const cv = document.createElement('canvas');
    cv.width = img.naturalWidth;
    cv.height = img.naturalHeight;
    cv.getContext('2d').drawImage(img, 0, 0);
    cv.toBlob(b => {
      if (!b) return;
      api('/api/clip/image', b, true).then(() => say('Webcam snapshot copied to clipboard'));
      const a = el('a');
      a.href = URL.createObjectURL(b);
      a.download = `webcam-${Date.now()}.png`;
      a.click();
    }, 'image/png');
  };

  function renderCaptures(caps, voices) {
    const cBox = $('capturesList');
    clear(cBox);
    if (!caps.length) cBox.appendChild(el('div', 'empty', 'No camera scans yet'));
    caps.forEach(c => {
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', c.name || 'Capture'));
      info.appendChild(el('span', '', fmtTime(c.ts)));
      const dl = el('a', 'btn tonal xs', 'Save');
      dl.href = authUrl('/api/download?box=inbox&name=' + encodeURIComponent(c.path));
      dl.download = c.name;
      row.append(info, dl);
      cBox.appendChild(row);
    });
    const vBox = $('voiceList');
    clear(vBox);
    if (!voices.length) vBox.appendChild(el('div', 'empty', 'No voice notes yet'));
    voices.forEach(v => {
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', v.name || 'Voice note'));
      info.appendChild(el('span', '', `${Math.round((v.durationMs || 0) / 1000)}s`));
      const dl = el('a', 'btn tonal xs', 'Play / Save');
      dl.href = authUrl('/api/download?box=inbox&name=' + encodeURIComponent(v.path));
      row.append(info, dl);
      vBox.appendChild(row);
    });
  }

  /* STREAM DECK, TOUCHPAD & LIVE PC */
  function renderDeck(tiles) {
    deckTilesCache = tiles || [];
    const box = $('deckGrid');
    clear(box);
    const filtered = deckCategory === 'all' ? deckTilesCache : deckTilesCache.filter(t => t.action === deckCategory);
    if (!filtered.length) {
      box.appendChild(el('div', 'empty', 'No tiles in this category'));
      return;
    }
    filtered.forEach(t => {
      const tile = el('div', 'deck-tile');
      tile.tabIndex = 0;
      tile.role = 'button';
      const del = el('button', 'icon-btn sm deck-del', '');
      del.innerHTML = '<svg><use href="#i-close"/></svg>';
      del.onclick = ev => {
        ev.stopPropagation();
        const next = deckTilesCache.filter(x => x.id !== t.id);
        apiJson('/api/deck', { tiles: next }).then(() => { say('Deleted tile'); refreshAll(); }).catch(e => say(e.message, 'err'));
      };
      tile.append(el('strong', '', t.label || 'Action'), el('span', '', `${t.action}: ${t.arg || ''}`), del);
      tile.onclick = () => apiJson('/api/deck/press', { id: t.id }).then(() => say(t.label)).catch(e => say(e.message, 'err'));
      box.appendChild(tile);
    });
  }
  document.querySelectorAll('.deck-cat').forEach(b => {
    b.onclick = () => {
      deckCategory = b.dataset.dcat;
      document.querySelectorAll('.deck-cat').forEach(x => x.classList.toggle('on', x === b));
      renderDeck(deckTilesCache);
    };
  });
  $('deckAddBtn').onclick = () => { $('deckEditor').hidden = !$('deckEditor').hidden; };
  $('dCancelBtn').onclick = () => { $('deckEditor').hidden = true; };
  $('dSaveBtn').onclick = async () => {
    try {
      const cur = deckTilesCache.slice();
      cur.push({ id: 't_' + Date.now(), label: $('dLabel').value || 'Action', action: $('dAction').value, arg: $('dArg').value, icon: 'bolt', color: '#CDF568' });
      await apiJson('/api/deck', { tiles: cur });
      $('deckEditor').hidden = true;
      $('dLabel').value = '';
      $('dArg').value = '';
      say('Saved tile');
      refreshAll();
    } catch (e) { say(e.message, 'err'); }
  };
  $('deckExportBtn').onclick = () => {
    const blob = new Blob([JSON.stringify(deckTilesCache, null, 2)], { type: 'application/json' });
    const a = el('a');
    a.href = URL.createObjectURL(blob);
    a.download = 'forwardclash-deck.json';
    a.click();
  };

  /* TOUCHPAD */
  const pad = $('touchpad');
  let lastTouch = null;
  pad.addEventListener('pointerdown', e => { lastTouch = { x: e.clientX, y: e.clientY, t: Date.now() }; });
  pad.addEventListener('pointermove', e => {
    if (!lastTouch || e.buttons === 0) return;
    const dx = Math.round((e.clientX - lastTouch.x) * 1.4);
    const dy = Math.round((e.clientY - lastTouch.y) * 1.4);
    lastTouch.x = e.clientX;
    lastTouch.y = e.clientY;
    if (dx || dy) apiJson('/api/remote/input', { kind: 'move', dx, dy }).catch(() => {});
  });
  pad.addEventListener('pointerup', e => {
    if (lastTouch && Date.now() - lastTouch.t < 200) {
      apiJson('/api/remote/input', { kind: 'click', button: e.button === 2 ? 'right' : 'left', action: 'click' }).catch(() => {});
    }
    lastTouch = null;
  });
  pad.addEventListener('contextmenu', e => e.preventDefault());
  $('padLeft').onclick = () => apiJson('/api/remote/input', { kind: 'click', button: 'left', action: 'click' }).catch(e => say(e.message, 'err'));
  $('padMiddle').onclick = () => apiJson('/api/remote/input', { kind: 'click', button: 'middle', action: 'click' }).catch(e => say(e.message, 'err'));
  $('padRight').onclick = () => apiJson('/api/remote/input', { kind: 'click', button: 'right', action: 'click' }).catch(e => say(e.message, 'err'));
  $('padScrollUp').onclick = () => apiJson('/api/remote/input', { kind: 'scroll', dy: 120 }).catch(e => say(e.message, 'err'));
  $('padScrollDn').onclick = () => apiJson('/api/remote/input', { kind: 'scroll', dy: -120 }).catch(e => say(e.message, 'err'));
  document.querySelectorAll('.deck-key').forEach(b => {
    b.onclick = () => apiJson('/api/remote/input', { kind: 'key', key: b.dataset.k, mods: [] }).catch(e => say(e.message, 'err'));
  });
  $('remoteTypeBtn').onclick = () => {
    const txt = $('remoteTypeInput').value;
    if (!txt) { $('remoteTypeInput').focus(); say('Enter text to type', 'err'); return; }
    apiJson('/api/remote/input', { kind: 'text', text: txt }).then(() => { $('remoteTypeInput').value = ''; }).catch(e => say(e.message, 'err'));
  };
  function onGyro(e) {
    if (!$('gyroToggle').checked) return;
    const dx = Math.round((e.rotationRate?.gamma || 0) * 0.5);
    const dy = Math.round((e.rotationRate?.alpha || 0) * -0.5);
    if (dx || dy) apiJson('/api/remote/input', { kind: 'move', dx, dy }).catch(() => {});
  }
  $('gyroToggle').onchange = e => {
    if (e.target.checked) window.addEventListener('devicemotion', onGyro);
    else window.removeEventListener('devicemotion', onGyro);
  };

  $('pcViewToggle').onclick = () => {
    if (pcScreenTimer) {
      clearInterval(pcScreenTimer);
      pcScreenTimer = null;
      $('pcScreenImg').hidden = true;
      $('pcScreenIdle').hidden = false;
      $('pcViewToggle').textContent = 'Start live view';
      return;
    }
    $('pcScreenImg').hidden = false;
    $('pcScreenIdle').hidden = true;
    $('pcViewToggle').textContent = 'Stop live view';
    const tick = () => loadAuthImg($('pcScreenImg'), '/api/pc/screen.png?w=960&ts=' + Date.now());
    tick();
    pcScreenTimer = setInterval(tick, 900);
  };
  $('pcScreenImg').onclick = e => {
    const r = e.target.getBoundingClientRect();
    const x = Math.round((e.clientX - r.left) / r.width * 65535);
    const y = Math.round((e.clientY - r.top) / r.height * 65535);
    apiJson('/api/remote/input', { kind: 'abs', x, y })
      .then(() => apiJson('/api/remote/input', { kind: 'click', button: 'left', action: 'click' }))
      .catch(err => say(err.message, 'err'));
  };

  /* TIMELINE & PC MONITOR & GUIDE */
  async function loadTimeline() {
    const kind = $('tlKind').value || 'all';
    const q = encodeURIComponent($('tlSearch').value || '');
    const data = await apiJson(`/api/timeline?kind=${kind}&q=${q}`).catch(() => ({ events: [] }));
    const list = data.items || data.events || [];
    const hBox = $('homeTimeline');
    clear(hBox);
    if (!list.length) hBox.appendChild(el('div', 'empty', 'No recent activity'));
    list.slice(0, 4).forEach(ev => {
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', ev.title || ev.kind));
      info.appendChild(el('span', '', `${ev.device || ''} - ${fmtTime(ev.ts)}`));
      row.appendChild(info);
      hBox.appendChild(row);
    });

    const box = $('tlList');
    clear(box);
    if (!list.length) box.appendChild(el('div', 'empty', 'No events recorded yet'));
    list.forEach(ev => {
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', `[${ev.kind}] ${ev.title || ''}`));
      info.appendChild(el('span', '', `${ev.device || ''} - ${ev.detail || ''}`));
      row.append(info, el('span', 'hint', fmtTime(ev.ts)));
      box.appendChild(row);
    });
  }
  $('tlSearch').oninput = loadTimeline;
  $('tlKind').onchange = loadTimeline;
  $('tlClearBtn').onclick = () => apiJson('/api/timeline/clear', {}).then(() => { loadTimeline(); say('Timeline cleared'); }).catch(e => say(e.message, 'err'));
  $('openTimelineTop').onclick = () => switchTab('timeline');
  $('homeViewTimelineBtn').onclick = () => switchTab('timeline');

  async function loadProcesses() {
    const d = await apiJson('/api/processes').catch(() => ({}));
    const cpuRatio = Math.max(0, Math.min(1, (d.cpu || 0) / 100));
    $('cpuVal').textContent = Math.round(d.cpu || 0) + '%';
    $('cpuBar').style.transform = `scaleX(${cpuRatio})`;
    const usedPct = d.total ? Math.round((d.used / d.total) * 100) : 0;
    const memRatio = Math.max(0, Math.min(1, usedPct / 100));
    $('memVal').textContent = usedPct + '%';
    $('memBar').style.transform = `scaleX(${memRatio})`;
    $('hostNote').textContent = `${d.host || 'PC'} (${d.os || 'Desktop'})`;
    procsCache = d.list || [];
    renderProcs();
  }
  function renderProcs() {
    const box = $('procsList');
    clear(box);
    const q = ($('procSearch').value || '').toLowerCase();
    const list = procsCache.filter(p => !q || (p.name || '').toLowerCase().includes(q));
    $('procCount').textContent = list.length + ' active';
    list.slice(0, 40).forEach(p => {
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', p.name));
      info.appendChild(el('span', '', `PID ${p.pid}`));
      row.append(info, el('span', 'chip subtle', `${Math.round((p.mem || 0) / 1048576)} MiB`));
      box.appendChild(row);
    });
  }
  $('procSearch').oninput = renderProcs;
  $('pcLockBtn').onclick = () => apiJson('/api/pc/power', { action: 'lock' }).then(() => say('PC locked')).catch(e => say(e.message, 'err'));
  $('pcSleepBtn').onclick = () => apiJson('/api/pc/power', { action: 'sleep' }).catch(e => say(e.message, 'err'));

  function renderTasks(tasks) {
    const box = $('tasksList');
    clear(box);
    if (!tasks.length) { box.appendChild(el('div', 'empty', 'No watched commands running')); return; }
    tasks.forEach(t => {
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', t.command || 'Task'));
      info.appendChild(el('span', '', t.status || ''));
      row.appendChild(info);
      box.appendChild(row);
    });
  }

  function renderQueue(items) {
    const wrap = $('offlineQueueWrap');
    const box = $('offlineQueueList');
    clear(box);
    if (!items || !items.length) { wrap.hidden = true; return; }
    wrap.hidden = false;
    items.forEach(it => {
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', it.kind || 'Queued'));
      info.appendChild(el('span', '', it.target || 'Waiting for device'));
      const c = el('button', 'danger xs', 'Cancel');
      c.onclick = () => apiJson('/api/queue/cancel', { id: it.id }).then(() => { say('Cancelled queued item'); refreshAll(); }).catch(e => say(e.message, 'err'));
      row.append(info, c);
      box.appendChild(row);
    });
  }

  function renderFeaturesGuide() {
    const box = $('guideMatrix');
    clear(box);
    const activeDev = (devicesCache.devices || []).find(d => d.paired);
    const perms = activeDev && activeDev.permissions ? activeDev.permissions : {};
    const capabilities = [
      { title: 'Clipboard sync', ok: true, note: 'Instant text, images, URLs, and 45s OTP timer' },
      { title: 'Notifications bridge', ok: perms.notifications !== false, note: 'App filters, inline reply, OTP detection' },
      { title: 'Messages & SMS', ok: perms.messages !== false, note: 'Split inbox, new SMS, MMS file attach' },
      { title: 'Calls & Contacts', ok: perms.calls !== false, note: 'Live call banner, audio controls, dialer' },
      { title: 'Photos & Files', ok: perms.photos !== false, note: 'Day-grouped gallery, multi-select, /sdcard' },
      { title: 'Apps & Mirroring', ok: Boolean(activeDev && (activeDev.adb || activeDev.usb)), note: 'Single app windows, scrcpy presets, .apk drop' },
      { title: 'Continuity Camera & Mic', ok: Boolean(activeDev), note: 'Trigger phone camera, scan doc, voice notes' },
      { title: 'Stream Deck & Remote', ok: true, note: 'Touchpad, shortcuts, presentation, PC live screen' },
      { title: 'LocalSend LAN', ok: Boolean(prefsCache.localsendEnabled), note: 'Cross-device LAN share with nearby peers' }
    ];
    capabilities.forEach(cap => {
      const card = el('article', 'bento-card');
      const top = el('div', 'row-between');
      top.appendChild(el('strong', '', cap.title));
      top.appendChild(el('span', 'chip' + (cap.ok ? ' on' : ''), cap.ok ? 'Ready' : 'Check settings'));
      card.append(top, el('p', 'hint', cap.note));
      box.appendChild(card);
    });
  }
  $('guideRunDoctorBtn').onclick = () => { switchTab('settings'); document.querySelector('[data-set="doctor"]').click(); loadDoctor(); };

  /* SETTINGS, DOCTOR, PREFS */
  document.querySelectorAll('.set-item').forEach(b => {
    b.onclick = () => {
      document.querySelectorAll('.set-item').forEach(x => x.classList.toggle('on', x === b));
      document.querySelectorAll('.set-pane').forEach(p => { p.hidden = p.id !== 'set-' + b.dataset.set; });
    };
  });

  document.querySelectorAll('#themeSeg button').forEach(b => {
    b.onclick = () => applyTheme(b.dataset.th, document.documentElement.dataset.mode, document.documentElement.dataset.seed, true);
  });
  document.querySelectorAll('#modeSeg button').forEach(b => {
    b.onclick = () => applyTheme(document.documentElement.dataset.theme, b.dataset.md, document.documentElement.dataset.seed, true);
  });
  document.querySelectorAll('#seedDots button').forEach(b => {
    b.onclick = () => applyTheme('bloom', document.documentElement.dataset.mode, b.dataset.seed, true);
  });

  async function loadDoctor() {
    const d = await apiJson('/api/doctor').catch(() => ({ checks: [] }));
    const box = $('doctorChecks');
    clear(box);
    let okCount = 0;
    (d.checks || []).forEach(c => {
      const ok = c.status ? c.status === 'ok' : Boolean(c.ok);
      if (ok) okCount++;
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', `${ok ? '[OK]' : '[CHECK]'} ${c.title || c.label || c.id}`));
      info.appendChild(el('span', '', c.detail || ''));
      row.appendChild(info);
      if (c.fix) {
        const fb = el('button', 'primary sm', c.fixLabel || 'Fix');
        fb.onclick = async () => {
          try {
            const r = await apiJson('/api/doctor/fix', { fix: c.fix });
            say(r.message || 'Done');
            loadDoctor();
          } catch (e) { say(e.message, 'err'); }
        };
        row.appendChild(fb);
      }
      box.appendChild(row);
    });
    $('docHeroTitle').textContent = `${okCount} / ${(d.checks || []).length} checks passed`;
  }
  $('runDoctorBtn').onclick = loadDoctor;
  $('pStartWithWindows').onchange = async () => {
    const want = $('pStartWithWindows').checked;
    try {
      const data = await apiJson('/api/startup', { enabled: want });
      $('pStartWithWindows').checked = Boolean(data.enabled);
      say(data.enabled ? 'Startup enabled' : 'Startup disabled');
      loadStartup();
    } catch (e) {
      $('pStartWithWindows').checked = !want;
      say(e.message, 'err');
    }
  };

  function renderPrefs(prefs, perms, devs) {
    prefsCache = prefs || {};
    if (Date.now() > dirtyThemeUntil) {
      const norm = normalizeThemePrefs(prefsCache);
      applyTheme(norm.theme, norm.mode, norm.seed, false);
    }
    if (prefsCache.homeLayout && !document.body.classList.contains('customizing')) {
      applyHomeLayout(prefsCache.homeLayout);
    }

    $('pIncognito').checked = Boolean(prefs.incognitoClipboard);
    $('pClipHist').checked = prefs.clipboardHistoryEnabled !== false;
    $('pAutoOtp').checked = Boolean(prefs.autoCopyOtp);
    $('pClearOtp').checked = prefs.clearCopiedOtp !== false;
    $('pSyncPass').checked = Boolean(prefs.syncPasswords);
    $('pCopyRecv').checked = Boolean(prefs.copyReceivedFiles);
    $('pDesktopToasts').checked = prefs.desktopNotifications !== false;
    $('pIsland').checked = prefs.islandEnabled !== false;
    $('pPauseCall').checked = prefs.mediaDuringCall !== 'nothing';
    $('pAllowPcFiles').checked = Boolean(prefs.allowPcFiles);
    $('pLocalSend').checked = Boolean(prefs.localsendEnabled);
    if (prefs.photoBackupDir !== undefined) $('pBackupDir').value = prefs.photoBackupDir || '';

    const exBox = $('exclList');
    clear(exBox);
    (prefs.excludedApps || []).forEach(e => {
      const c = el('button', 'chip', `${e.exe} (remove)`);
      c.onclick = async () => {
        prefs.excludedApps = prefs.excludedApps.filter(x => x.exe !== e.exe);
        await apiJson('/api/prefs', { excludedApps: prefs.excludedApps });
        refreshAll();
      };
      exBox.appendChild(c);
    });

    const wBox = $('wolList');
    clear(wBox);
    (prefs.wolTargets || []).forEach(t => {
      const b = el('button', 'chip', `Wake ${t.name}`);
      b.onclick = () => apiJson('/api/pc/power', { action: 'wol', mac: t.mac }).then(() => say('Sent Wake-on-LAN'));
      wBox.appendChild(b);
    });

    const pBox = $('permMatrix');
    clear(pBox);
    const list = devs && devs.length ? devs : [{ id: '*', name: 'Default Device', permissions: perms['*'] || {} }];
    list.forEach(d => {
      const card = el('article', 'bento-card');
      card.appendChild(el('strong', '', friendlyDeviceName(d)));
      const key = d.deviceId || d.id;
      const cur = d.permissions || perms[key] || {};
      const fields = [
        ['clipboard', 'Clipboard Sync'], ['files', 'Files & Transfers'], ['notifications', 'Notifications'],
        ['messages', 'Messages & SMS'], ['calls', 'Calls & Dialer'], ['photos', 'Photo Gallery'],
        ['media', 'Media Controls'], ['commands', 'Custom Shell Commands'],
        ['remoteInput', 'Mouse, Keys & Deck'], ['cameraMic', 'Camera & Mic']
      ];
      fields.forEach(([fk, fl]) => {
        const lbl = el('label', 'toggle-line');
        lbl.appendChild(el('span', '', fl));
        const cb = el('input');
        cb.type = 'checkbox';
        cb.checked = cur[fk] !== false && ((fk !== 'remoteInput' && fk !== 'commands' && fk !== 'cameraMic') || cur[fk] === true);
        cb.onchange = () => apiJson('/api/permissions', { deviceId: key, [fk]: cb.checked })
          .then(() => refreshAll())
          .catch(e => { cb.checked = !cb.checked; say(e.message, 'err'); });
        lbl.appendChild(cb);
        card.appendChild(lbl);
      });
      pBox.appendChild(card);
    });
  }

  $('savePrefsBtn').onclick = async () => {
    try {
      await apiJson('/api/prefs', {
        theme: document.documentElement.dataset.theme,
        mode: document.documentElement.dataset.mode,
        seed: document.documentElement.dataset.seed,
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
        photoBackupDir: $('pBackupDir').value.trim()
      });
      say('Saved settings');
    } catch (e) { say(e.message, 'err'); }
  };

  $('addExclBtn').onclick = async () => {
    const exe = $('exclExeInput').value.trim();
    if (!exe) return;
    const list = (prefsCache.excludedApps || []).slice();
    list.push({ exe, mode: 'excluded' });
    try {
      await apiJson('/api/prefs', { excludedApps: list });
      $('exclExeInput').value = '';
      refreshAll();
    } catch (e) { say(e.message, 'err'); }
  };
  $('addWolBtn').onclick = async () => {
    const name = $('wolNameInput').value.trim();
    const mac = $('wolMacInput').value.trim();
    if (!name || !mac) return;
    const list = (prefsCache.wolTargets || []).slice();
    list.push({ name, mac });
    try {
      await apiJson('/api/prefs', { wolTargets: list });
      $('wolNameInput').value = '';
      $('wolMacInput').value = '';
      refreshAll();
    } catch (e) { say(e.message, 'err'); }
  };

  function renderRules(rules) {
    rulesCache = rules || [];
    const box = $('rulesList');
    clear(box);
    rulesCache.forEach(r => {
      const row = el('div', 'row-item');
      const info = el('div', 'row-info');
      info.appendChild(el('strong', '', r.name || 'Rule'));
      info.appendChild(el('span', '', `When ${r.when} -> ${r.then}`));
      const cb = el('input');
      cb.type = 'checkbox';
      cb.checked = Boolean(r.enabled);
      cb.onchange = async () => {
        r.enabled = cb.checked;
        try {
          await apiJson('/api/rules', { rules: rulesCache });
        } catch (e) {
          r.enabled = !cb.checked;
          cb.checked = r.enabled;
          say(e.message, 'err');
        }
      };
      row.append(info, cb);
      box.appendChild(row);
    });
  }

  /* SHELF & COMMAND PALETTE & HOME CUSTOMIZE EVENTS */
  async function openShelf() {
    $('shelf').hidden = false;
    const data = await apiJson('/api/clip/history').catch(() => ({ items: [] }));
    const box = $('shelfClips');
    clear(box);
    (data.items || []).slice(0, 30).forEach(c => {
      const card = el('div', 'bento-card');
      const top = el('div', 'row-between');
      top.appendChild(el('strong', '', c.kind === 'image' ? 'Image' : 'Snippet'));
      top.appendChild(el('span', 'hint', fmtTime(c.ts)));
      card.appendChild(top);
      if (c.text) card.appendChild(el('p', 'clip-text', c.text));
      if (c.imageKey) {
        const img = el('img');
        img.style.maxHeight = '96px';
        img.style.borderRadius = '8px';
        loadAuthImg(img, '/api/clip/thumb?key=' + encodeURIComponent(c.imageKey));
        card.appendChild(img);
      }
      const acts = el('div', 'btn-row');
      const cp = el('button', 'tonal xs', 'Copy');
      cp.onclick = () => apiJson('/api/clip/copy-history', { id: c.id }).then(() => { say('Restored to clipboard'); refreshClip(); }).catch(e => say(e.message, 'err'));
      const pin = el('button', 'ghost xs', c.pinned ? 'Unpin' : 'Pin');
      pin.onclick = () => apiJson('/api/clip/pin', { id: c.id, pinned: !c.pinned }).then(openShelf).catch(e => say(e.message, 'err'));
      const del = el('button', 'ghost xs', 'Remove');
      del.onclick = () => apiJson('/api/clip/delete', { id: c.id }).then(openShelf).catch(e => say(e.message, 'err'));
      acts.append(cp, pin, del);
      card.appendChild(acts);
      box.appendChild(card);
    });
  }
  $('openShelf').onclick = openShelf;
  $('closeShelf').onclick = () => { $('shelf').hidden = true; };
  $('shelfClearUnpinned').onclick = () => apiJson('/api/clip/delete', { clear: true, keepPinned: true }).then(() => { say('Cleared unpinned clips'); openShelf(); }).catch(e => say(e.message, 'err'));

  const PALETTE_CMDS = [
    { name: 'Mirror phone screen', run: () => $('btnMirrorQuick').click() },
    { name: 'Ring or find my phone', run: () => $('btnRingPhone').click() },
    { name: 'Take photo with Continuity Camera', run: () => $('camSnapBtn').click() },
    { name: 'Scan document with phone', run: () => apiJson('/api/camera/request', { mode: 'scan' }).then(() => say('Requested scan')) },
    { name: 'Switch to Hive Dark theme', run: () => applyTheme('hive', 'dark', 'honey', true) },
    { name: 'Switch to Bloom Light theme', run: () => applyTheme('bloom', 'light', 'lavender', true) },
    { name: 'Switch to Graphite Paper theme', run: () => applyTheme('graphite', 'light', 'black', true) },
    { name: 'Open Messages', run: () => switchTab('messages') },
    { name: 'Open Photos & Files', run: () => switchTab('photos') },
    { name: 'Open Apps & Mirror', run: () => switchTab('mirror') },
    { name: 'Open Stream Deck & Touchpad', run: () => switchTab('remote') },
    { name: 'Lock PC screen', run: () => apiJson('/api/pc/power', { action: 'lock' }) }
  ];
  function renderPalette() {
    const q = ($('palInput').value || '').toLowerCase();
    const list = PALETTE_CMDS.filter(c => c.name.toLowerCase().includes(q));
    const box = $('palList');
    clear(box);
    if (!list.length) box.appendChild(el('span', 'empty', 'No matching commands'));
    list.forEach((c, i) => {
      const it = el('button', 'row-item click' + (i === paletteIdx ? ' on' : ''));
      it.type = 'button';
      it.appendChild(el('strong', '', c.name));
      it.onclick = () => { $('palette').hidden = true; c.run(); };
      box.appendChild(it);
    });
  }
  function openPalette() {
    $('palette').hidden = false;
    paletteIdx = 0;
    $('palInput').value = '';
    renderPalette();
    $('palInput').focus();
  }
  $('openPalette').onclick = openPalette;
  $('palInput').oninput = () => { paletteIdx = 0; renderPalette(); };
  $('palInput').onkeydown = e => {
    const items = $('palList').querySelectorAll('button');
    if (!items.length || e.isComposing) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      if (!e.repeat) items[paletteIdx].click();
      return;
    }
    if (!['ArrowDown', 'ArrowUp'].includes(e.key)) return;
    e.preventDefault();
    items[paletteIdx].classList.remove('on');
    paletteIdx = (paletteIdx + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
    items[paletteIdx].classList.add('on');
    items[paletteIdx].scrollIntoView({block: 'nearest'});
  };
  $('palette').onclick = e => { if (e.target === $('palette')) $('palette').hidden = true; };

  /* TOP BAR, CUSTOMIZE, PROMO, PAIR GATE & KEYBOARD */
  $('btnCustomizeHome').onclick = () => setCustomizeMode(!document.body.classList.contains('customizing'));
  $('homeDoneLayoutBtn').onclick = () => setCustomizeMode(false);
  $('homeResetLayoutBtn').onclick = () => {
    document.querySelectorAll('[data-card-id]').forEach(c => { c.hidden = false; });
    saveHomeLayout();
    renderHiddenTray();
    say('Reset Home layout');
  };
  document.querySelectorAll('.card-hide-btn').forEach(btn => {
    btn.onclick = () => {
      const card = btn.closest('[data-card-id]');
      if (card) { card.hidden = true; saveHomeLayout(); renderHiddenTray(); }
    };
  });
  document.querySelectorAll('.card-mv-up').forEach(btn => {
    btn.onclick = () => {
      const card = btn.closest('[data-card-id]');
      if (card && card.previousElementSibling) {
        card.parentNode.insertBefore(card, card.previousElementSibling);
        saveHomeLayout();
      }
    };
  });
  document.querySelectorAll('.card-mv-dn').forEach(btn => {
    btn.onclick = () => {
      const card = btn.closest('[data-card-id]');
      if (card && card.nextElementSibling) {
        card.parentNode.insertBefore(card.nextElementSibling, card);
        saveHomeLayout();
      }
    };
  });

  if (!localStorage.getItem('fc.themePromoDismissed')) {
    $('themePromoBanner').hidden = false;
  }
  $('promoDismissBtn').onclick = () => {
    $('themePromoBanner').hidden = true;
    localStorage.setItem('fc.themePromoDismissed', '1');
  };
  $('promoOpenAppsBtn').onclick = () => {
    $('themePromoBanner').hidden = true;
    localStorage.setItem('fc.themePromoDismissed', '1');
    switchTab('settings');
    document.querySelector('[data-set="appearance"]').click();
  };

  $('openPairFab').onclick = () => requirePairing('Approve from the hub or enter pairing token.');
  $('btnAddDeviceInline').onclick = () => requirePairing('Click a phone on your LAN or approve pairing from the hub.');
  $('closePairModal').onclick = () => { $('auth').hidden = true; };
  $('reqPairBtn').onclick = submitPairRequest;
  $('useTokBtn').onclick = () => { if (adoptToken($('manualTokInput').value.trim())) activateSession(); };
  const refreshOverview = async () => {
    if (await refreshAll()) say('Overview refreshed');
  };
  $('btnRefreshDevices').onclick = refreshOverview;
  $('btnRefreshOverview').onclick = refreshOverview;

  document.querySelectorAll('.nav-btn').forEach(b => { b.onclick = () => switchTab(b.dataset.tab); });

  window.addEventListener('keydown', e => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); openPalette(); }
    if (e.ctrlKey && e.altKey && e.key.toLowerCase() === 's') { e.preventDefault(); openShelf(); }
    if (e.key === 'Escape') {
      $('palette').hidden = true;
      $('viewer').hidden = true;
      $('shelf').hidden = true;
      if (token) $('auth').hidden = true;
    }
    if (!$('viewer').hidden) {
      if (e.key === 'ArrowLeft') openPhotoViewer(Math.max(0, viewerPhotoIndex - 1));
      if (e.key === 'ArrowRight') openPhotoViewer(Math.min(photosList.length - 1, viewerPhotoIndex + 1));
    }
  });

  (async function boot() {
    loadStoredToken();
    try {
      const r = await fetch('/api/pair/auto');
      if (r.ok) {
        const d = await r.json().catch(() => ({}));
        if (d.token) adoptToken(d.token);
      }
    } catch (_) {}
    if (token) {
      activateSession();
    } else {
      requirePairing();
    }
  })();
})();
