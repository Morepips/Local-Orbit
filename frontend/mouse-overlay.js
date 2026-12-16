'use strict';
const overlayApi = window.__TAURI__;
const pointer = document.getElementById('pointer');
const trace = document.getElementById('cursor-trace');
let pointerAnimation;
let traceTimer;
const here = overlayApi?.webviewWindow?.getCurrentWebviewWindow?.().label;
let frame = null;
let latest;
const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
function clearTrace() {
  if (frame !== null) cancelAnimationFrame(frame);
  frame = null;
  clearTimeout(traceTimer);
  trace.hidden = true;
}
function showPointer({ x, y, phase, target }) {
  clearTrace();
  if (target && here && target !== here) return;
  pointerAnimation?.cancel();
  if (phase !== 'move' && phase !== 'click') return;
  pointer.style.left = `${x * 100}%`;
  pointer.style.top = `${y * 100}%`;
  pointer.classList.toggle('clicked', phase === 'click');
  const still = reduced.matches;
  pointerAnimation = pointer.animate([
    { opacity: 1, transform: still ? 'translate(-50%, -50%)' : 'translate(-50%, -50%) scale(.65)' },
    { opacity: 0, transform: still ? 'translate(-50%, -50%)' : 'translate(-50%, -50%) scale(1.35)' },
  ], { duration: phase === 'click' ? 200 : 135, easing: 'ease-out' });
}
function showMotion({ x, y, target }) {
  pointerAnimation?.cancel();
  if (reduced.matches || (target && here && target !== here)) {
    clearTrace();
    return;
  }
  latest = { x, y };
  if (frame !== null) return;
  frame = requestAnimationFrame(() => {
    frame = null;
    trace.style.left = `${latest.x * 100}%`;
    trace.style.top = `${latest.y * 100}%`;
    trace.hidden = false;
    clearTimeout(traceTimer);
    traceTimer = setTimeout(clearTrace, 85);
  });
}
function renderOverlay(state) {
  if (!state || typeof state !== 'object') return;
  if (!state.active) {
    pointerAnimation?.cancel();
    clearTrace();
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
