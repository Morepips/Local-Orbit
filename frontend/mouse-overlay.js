'use strict';
const overlayApi = window.__TAURI__;
const pointer = document.getElementById('pointer');
const trace = document.getElementById('cursor-trace');
let pointerAnimation;
let traceTimer;
const here = overlayApi?.webviewWindow?.getCurrentWebviewWindow?.().label;
function showPointer({ x, y, phase, target }) {
  pointerAnimation?.cancel();
  if (target && here && target !== here) return;
  pointer.style.left = `${x * 100}%`;
  pointer.style.top = `${y * 100}%`;
  pointer.classList.toggle('clicked', phase === 'click');
  pointerAnimation = pointer.animate([
    { opacity: 1, transform: 'translate(-50%, -50%) scale(0.82)', offset: 0 },
    { opacity: 1, transform: 'translate(-50%, -50%) scale(1)', offset: 0.25 },
    { opacity: 1, transform: 'translate(-50%, -50%) scale(1)', offset: 0.75 },
    { opacity: 0, transform: 'translate(-50%, -50%) scale(1.25)', offset: 1 },
  ], { duration: phase === 'click' ? 2400 : 900 });
}
function showMotion({ x, y, target }) {
  if (target && here && target !== here) { trace.hidden = true; return; }
  trace.style.left = `${x * 100}%`;
  trace.style.top = `${y * 100}%`;
  trace.hidden = false;
  clearTimeout(traceTimer);
  traceTimer = setTimeout(() => { trace.hidden = true; }, 600);
}
function renderOverlay(state) {
  if (!state || typeof state !== 'object') return;
  if (!state.active) {
    pointerAnimation?.cancel();
    clearTimeout(traceTimer);
    trace.hidden = true;
  }
  if (typeof state.accent === 'string' && /^#[0-9a-f]{3,8}$/i.test(state.accent)) {
    document.documentElement.style.setProperty('--accent', state.accent);
  }
  const action = state.action || 'Working on your desktop';
  document.getElementById('action').textContent = action;
  document.querySelector('.activity-mark').classList.toggle('paused', action.startsWith('Waiting for approval'));
}
if (overlayApi?.event?.listen && overlayApi?.core?.invoke) {
  overlayApi.event.listen('mouse-overlay:update', (event) => renderOverlay(event.payload));
  trace.hidden = true;
  overlayApi.event.listen('mouse-overlay:motion', (event) => showMotion(event.payload));
  overlayApi.event.listen('mouse-overlay:pointer', (event) => showPointer(event.payload));
}
