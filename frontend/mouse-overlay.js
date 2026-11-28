'use strict';
const overlayApi = window.__TAURI__;
function renderOverlay(state) {
  if (!state || typeof state !== 'object') return;
  if (typeof state.accent === 'string' && /^#[0-9a-f]{3,8}$/i.test(state.accent)) {
    document.documentElement.style.setProperty('--accent', state.accent);
  }
  document.getElementById('action').textContent = state.action || 'Working on your desktop';
}
if (overlayApi?.event?.listen && overlayApi?.core?.invoke) {
  overlayApi.event.listen('mouse-overlay:update', (event) => renderOverlay(event.payload));
  overlayApi.core.invoke('get_mouse_overlay_state').then(renderOverlay).catch(() => {});
}
