'use strict';
const overlayApi = window.__TAURI__;
const pointer = document.getElementById('pointer');
let pointerAnimation;
function showPointer({ x, y, phase }) {
  pointerAnimation?.cancel();
  pointer.style.left = `${x * 100}%`;
  pointer.style.top = `${y * 100}%`;
  pointer.classList.toggle('clicked', phase === 'click');
  pointerAnimation = pointer.animate([
    { opacity: 1, transform: 'translate(-50%, -50%) scale(0.82)', offset: 0 },
    { opacity: 1, transform: 'translate(-50%, -50%) scale(1)', offset: 0.25 },
    { opacity: 1, transform: 'translate(-50%, -50%) scale(1)', offset: 0.75 },
    { opacity: 0, transform: 'translate(-50%, -50%) scale(1.25)', offset: 1 },
  ], { duration: phase === 'target' ? 700 : 1200 });
}
function renderOverlay(state) {
  if (!state || typeof state !== 'object') return;
  if (!state.active) pointerAnimation?.cancel();
  if (typeof state.accent === 'string' && /^#[0-9a-f]{3,8}$/i.test(state.accent)) {
    document.documentElement.style.setProperty('--accent', state.accent);
  }
  document.getElementById('action').textContent = state.action || 'Working on your desktop';
}
if (overlayApi?.event?.listen && overlayApi?.core?.invoke) {
  overlayApi.event.listen('mouse-overlay:update', (event) => renderOverlay(event.payload));
  overlayApi.event.listen('mouse-overlay:pointer', (event) => showPointer(event.payload));
}
