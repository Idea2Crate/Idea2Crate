import {startDesktop, desktopFailed} from './workspace.mjs';

async function boot() {
  if (!document.querySelector('#desktop[data-no-service-worker]') && !crossOriginIsolated && window.parent === window) {
    const {reloadForIsolation} = await import('./site-isolation.mjs');
    if (await reloadForIsolation()) return;
  }
  await startDesktop();
}

boot().catch(desktopFailed);
