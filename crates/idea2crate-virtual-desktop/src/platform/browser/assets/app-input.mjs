// Translate browser input for one desktop canvas and its text input target.
const modifiers = event => Number(event.ctrlKey) | (Number(event.metaKey) << 1) |
  (Number(event.shiftKey) << 2) | (Number(event.altKey) << 3);

export function bindInput(canvas, pointer, send, activate, clipboard, signal) {
  const text = document.createElement('textarea');
  text.className = 'app-ime';
  text.tabIndex = -1;
  text.setAttribute('aria-label', canvas.title);
  document.body.append(text);
  signal.addEventListener('abort', () => text.remove(), {once: true});
  const owns = target => target === canvas || target === text;
  let ime;
  function focus() { (ime ? text : canvas).focus({preventScroll: true}); }
  for (const kind of ['move', 'down', 'up', 'leave', 'cancel']) {
    pointer.addEventListener('pointer' + kind, event => {
      if (kind === 'down') {
        activate();
        event.preventDefault();
        focus();
        pointer.setPointerCapture(event.pointerId);
      }
      send({type: 'pointer', kind: kind === 'cancel' ? 'leave' : kind,
        x: event.offsetX, y: event.offsetY, button: event.button, modifiers: modifiers(event)});
    }, {signal});
  }
  pointer.addEventListener('contextmenu', event => event.preventDefault(), {signal});
  pointer.addEventListener('wheel', event => {
    event.preventDefault();
    send({type: 'wheel', x: -event.deltaX, y: -event.deltaY, mode: event.deltaMode, modifiers: modifiers(event)});
  }, {signal, passive: false});
  const operations = {c: 'copy', x: 'cut', v: 'paste'};
  for (const target of [canvas, text]) {
    for (const type of ['focus', 'blur']) {
      target.addEventListener(type, event => {
        if (!owns(event.relatedTarget)) send({type: 'focused', focused: type === 'focus'});
      }, {signal});
    }
    for (const type of ['keydown', 'keyup']) {
      target.addEventListener(type, event => {
        if (event.isComposing) return;
        const pressed = type === 'keydown';
        const key = event.key;
        const command = event.metaKey || event.ctrlKey;
        const operation = operations[key.toLowerCase()];
        if (pressed && command && !event.altKey && !event.shiftKey && operation) {
          // A normal browser paste event carries system data during the user gesture.
          if (operation === 'paste' && clipboard.connected()) return;
          event.preventDefault();
          if (operation === 'paste') clipboard.paste();
          else send({type: 'clipboard', operation});
          return;
        }
        const printable = key.length === 1 && !command;
        if (pressed && (target === canvas || !printable) && key !== 'Tab') event.preventDefault();
        send({type: 'keyboard', key, code: event.code, pressed, repeat: event.repeat, modifiers: modifiers(event)});
        if (pressed && printable && target === canvas) send({type: 'text', text: key});
      }, {signal});
    }
    for (const operation of ['copy', 'cut', 'paste']) {
      target.addEventListener(operation, event => {
        event.preventDefault();
        if (operation === 'paste') clipboard.paste(event.clipboardData);
        else send({type: 'clipboard', operation});
      }, {signal});
    }
  }
  for (const phase of ['update', 'end']) {
    text.addEventListener('composition' + phase, event => {
      send({type: 'ime', phase, text: event.data});
      if (phase === 'end') text.value = '';
    }, {signal});
  }
  text.addEventListener('input', event => {
    if (event.isComposing || event.inputType === 'insertCompositionText') return;
    const value = text.value;
    text.value = '';
    if (value) send({type: 'text', text: value});
  }, {signal});
  return {focus, update(rect) {
    ime = rect;
    if (rect) {
      const surface = canvas.getBoundingClientRect();
      text.style.left = surface.left + rect[0] + 'px';
      text.style.top = surface.top + rect[3] + 'px';
    }
    if (owns(document.activeElement)) focus();
  }};
}
