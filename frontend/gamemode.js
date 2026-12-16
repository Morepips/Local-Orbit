(function () {
  var btn = document.getElementById('gameModeBtn');
  var inv = window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke;
  if (!btn || !inv) return;
  var st = document.createElement('style');
  st.textContent = '#gameModeBtn svg{width:18px;height:18px;display:block;margin:auto}#gameModeBtn.gm-on{color:#8be9a0}#gameModeBtn.gm-busy{opacity:.5;pointer-events:none}';
  document.head.appendChild(st);
  var busy = false, known = null, token = 0, wrapped = false;
  try { if (localStorage.getItem('gmOn') === '1') known = { state: 'on', program: null, message: 'Game Mode is on.' }; } catch (e) {}
  var GM_TEXT = 'Game Mode on - model unloaded';
  function say(m) { try { if (typeof toast === 'function') { toast(m); return; } } catch (e) {} btn.title = m; }
  function addr() {
    try { if (typeof endpoint === 'string' && endpoint) return endpoint; } catch (e) {}
    var el = document.getElementById('endpoint');
    return el ? String(el.value || '').trim() : '';
  }
  function paint(i) {
    known = i; try { localStorage.setItem('gmOn', i.state === 'on' ? '1' : '0'); } catch (e) {}
    btn.classList.toggle('gm-on', i.state === 'on');
    btn.title = i.state === 'on' ? 'Game Mode is on. Click to bring the model back.' : i.state === 'off' ? 'Game Mode: click to free the GPU (right-click for settings)' : i.message;
  }
  async function refresh() {
    var a = addr();
    if (!a || busy) return;
    try { paint(await inv('game_mode_status', { baseUrl: a })); } catch (e) {}
  }
  function wrapStatus() {
    if (wrapped || typeof setStatus !== 'function') return;
    wrapped = true;
    var orig = setStatus;
    window.setStatus = function (message) {
      var r = orig.apply(this, arguments);
      try {
        var m = String(message);
        if (/^Not connected/.test(m) && /503|unavailable/i.test(m)) {
          if (known && known.state === 'on') orig(GM_TEXT, false);
          else if (!known) refresh().then(function () { if (known && known.state === 'on') orig(GM_TEXT, false); });
        }
      } catch (e) {}
      return r;
    };
  }
  wrapStatus();
  document.addEventListener('DOMContentLoaded', wrapStatus);
  window.addEventListener('load', wrapStatus);
  async function reconnect(a, mine) {
    var url = a.replace(/\/$/, '');
    for (var n = 0; n < 100; n++) {
      if (mine !== token) return;
      try {
        var list = await inv('list_models', { endpoint: url });
        if (list && list.length) {
          if (mine !== token) return;
          if (typeof connectProvider === 'function') await connectProvider();
          return;
        }
      } catch (e) {}
      await new Promise(function (r) { setTimeout(r, 3000); });
    }
    if (mine === token) say('The model did not finish loading. Click Connect a model when it is ready.');
  }
  async function run(a, enable) {
    var mine = ++token;
    busy = true; btn.classList.add('gm-busy');
    try {
      say(enable ? 'Stopping the model server...' : 'Starting the model server. Loading can take a minute...');
      var r = await inv('game_mode_set', { baseUrl: a, enable: enable });
      paint(r); say(r.message);
      if (enable) { try { if (typeof setStatus === 'function') setStatus(GM_TEXT, false); } catch (e) {} }
      else reconnect(a, mine);
    } catch (e) { known = null; say('Game Mode: ' + e); }
    finally { busy = false; btn.classList.remove('gm-busy'); }
  }
  async function openSetup() {
    if (document.getElementById('gmSetup')) return;
    var cfg = {};
    try { cfg = (await inv('game_mode_config_get', {})) || {}; } catch (e) {}
    var wrap = document.createElement('div');
    wrap.id = 'gmSetup';
    wrap.style.cssText = 'position:fixed;inset:0;background:rgba(0,0,0,.55);display:flex;align-items:center;justify-content:center;z-index:99999';
    var box = document.createElement('div');
    box.style.cssText = 'background:#101614;color:#e6efe9;border:1px solid #2a3a34;border-radius:14px;padding:20px;width:min(560px,92vw);font:13px/1.45 system-ui,sans-serif';
    var h = document.createElement('div');
    h.style.cssText = 'font-size:16px;font-weight:700;margin-bottom:6px';
    h.textContent = 'Game Mode setup';
    var p = document.createElement('div');
    p.style.cssText = 'opacity:.75;margin-bottom:12px';
    p.textContent = 'Enter a command that stops your model server (frees the GPU) and one that starts it again. Orbit runs them as you and checks that the model answers on its address.';
    function field(label, value, ph) {
      var l = document.createElement('label');
      l.style.cssText = 'display:block;margin:8px 0 2px;opacity:.85';
      l.textContent = label;
      var i = document.createElement('input');
      i.type = 'text'; i.value = value || ''; i.placeholder = ph;
      i.style.cssText = 'width:100%;box-sizing:border-box;background:#0a0f0d;color:#e6efe9;border:1px solid #2a3a34;border-radius:8px;padding:8px 10px;font:12px Consolas,monospace';
      box.appendChild(l); box.appendChild(i);
      return i;
    }
    box.appendChild(h); box.appendChild(p);
    var stopIn = field('Stop command', cfg.stop, 'schtasks /run /tn MyModelStop');
    var startIn = field('Start command', cfg.start, 'schtasks /run /tn MyModelStart');
    var row = document.createElement('div');
    row.style.cssText = 'display:flex;gap:8px;justify-content:flex-end;margin-top:14px';
    function mk(t, primary) {
      var b = document.createElement('button');
      b.type = 'button'; b.textContent = t;
      b.style.cssText = 'padding:7px 14px;border-radius:8px;border:1px solid #2a3a34;cursor:pointer;color:' + (primary ? '#06210f' : '#e6efe9') + ';background:' + (primary ? '#8be9a0' : '#17211d');
      return b;
    }
    var cancel = mk('Cancel', false), save = mk('Save', true);
    function close() { wrap.remove(); }
    cancel.onclick = close;
    wrap.addEventListener('click', function (e) { if (e.target === wrap) close(); });
    save.onclick = async function () {
      var s = stopIn.value.trim(), t = startIn.value.trim();
      if (!s || !t) { say('Enter both commands, or Cancel.'); return; }
      try { await inv('game_mode_config_set', { stop: s, start: t }); close(); known = null; say('Game Mode saved.'); setTimeout(refresh, 300); }
      catch (e) { say('Could not save: ' + e); }
    };
    row.appendChild(cancel); row.appendChild(save); box.appendChild(row); wrap.appendChild(box); document.body.appendChild(wrap);
    stopIn.focus();
  }
  btn.addEventListener('contextmenu', function (e) { e.preventDefault(); openSetup(); });
  btn.addEventListener('click', async function () {
    if (busy) return;
    var a = addr();
    if (!a) { say('Connect a model first.'); return; }
    if (!known || (known.state !== 'off' && known.state !== 'on')) {
      busy = true; btn.classList.add('gm-busy');
      try { paint(await inv('game_mode_status', { baseUrl: a })); } catch (e) { say('Game Mode: ' + e); }
      finally { busy = false; btn.classList.remove('gm-busy'); }
      if (!known) return;
    }
    var cfg = {};
    try { cfg = (await inv('game_mode_config_get', {})) || {}; } catch (e) {}
    var has = !!(cfg.stop && cfg.start);
    if (!has && known.state !== 'off' && known.state !== 'on') { say(known.message + ' Right-click Game Mode for manual setup.'); return; }
    if (known.state === 'off') run(a, true);
    else if (known.state === 'on') run(a, false);
    else say(known.message);
  });
  if (known) paint(known);
  setTimeout(refresh, 300);
  window.addEventListener('focus', refresh);
})();