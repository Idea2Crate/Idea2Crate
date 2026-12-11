import {t} from './i18n.mjs';

const byId = id => document.getElementById(id);
const dialog = byId('file-dialog');
const list = byId('file-entries');
const up = byId('file-up');
const path = byId('file-path');
const name = byId('file-name');
const status = byId('file-info');
const submit = byId('file-submit');

export function closeFileDialog(appId) {
  if (dialog.open && dialog.dataset.appId === appId) dialog.close();
}

export async function chooseFile(appId, {save, directory, port}) {
  if (typeof save !== 'boolean' || typeof directory !== 'string' ||
      !(port instanceof MessagePort) || document.querySelector('dialog[open]')) {
    port?.close();
    throw Error(t('fileDialogUnavailable'));
  }

  dialog.dataset.appId = appId;
  byId('file-dialog-title').textContent = submit.textContent = t(save ? 'saveFileAs' : 'openFile');
  byId('file-name-field').hidden = !save;
  name.value = '';
  let current;
  let items = [];
  let busy = true;
  let chosen = null;
  const selected = () => items[list.selectedIndex];
  const join = child => current.replace(/\/$/, '') + '/' + child;
  function update() {
    const candidate = name.value.trim();
    const exists = save && items.some(([label]) => label === candidate);
    const badName = !candidate || ['.', '..'].includes(candidate) || /[/\\\0]/.test(candidate);
    up.disabled = busy || !current || current === '/' || current === '/workspace';
    list.disabled = busy;
    submit.disabled = busy || !current ||
      (save ? (!selected()?.[1] && (badName || exists)) : !selected());
    status.textContent = busy ? t('runtimeLoading') : !current ? t('cannotListFolder') :
      exists ? t('fileExists') : !items.length ? t('emptyFolder') : '';
  }
  function browse(folder) {
    busy = true;
    list.replaceChildren();
    path.value = folder;
    update();
    port.postMessage(folder);
  }
  function accept(event) {
    event.preventDefault();
    if (submit.disabled) return;
    const entry = selected();
    if (entry?.[1]) browse(join(entry[0]));
    else {
      chosen = join(save ? name.value.trim() : entry[0]);
      dialog.close();
    }
  }

  port.onmessage = ({data}) => {
    busy = false;
    if (data.value) {
      [current, items] = data.value;
    } else if (!current && directory !== '.') {
      directory = '.';
      browse(directory);
      return;
    } else if (!current) {
      items = [];
    } else {
      path.value = current;
    }
    path.value = current ?? path.value;
    path.title = path.value;
    list.replaceChildren(...items.map(([label, isFolder]) =>
      new Option(label + (isFolder ? '/' : ''), join(label))));
    update();
    if (data.error) status.textContent = t('cannotListFolder');
  };
  const form = dialog.querySelector('form');
  form.onsubmit = accept;
  list.ondblclick = accept;
  list.onkeydown = event => {
    if (event.key === 'Enter') accept(event);
  };
  list.onchange = update;
  name.oninput = () => {
    list.selectedIndex = -1;
    update();
  };
  up.onclick = () => browse(current.slice(0, current.lastIndexOf('/')) || '/');
  byId('file-cancel').onclick = () => dialog.close();
  try {
    const closed = new Promise(resolve => dialog.addEventListener('close', resolve, {once: true}));
    dialog.showModal();
    browse(directory);
    await closed;
    return chosen;
  } finally {
    port.close();
    delete dialog.dataset.appId;
    form.onsubmit = list.ondblclick = list.onkeydown = list.onchange = name.oninput = up.onclick = null;
  }
}
