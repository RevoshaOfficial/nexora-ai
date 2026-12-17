'use strict';

const $ = id => document.getElementById(id);
const main = document.querySelector('main');
const bridge = window.chrome?.webview;
const labels = {
  starting: 'Starting', listening: 'Listening', hearing: 'Listening',
  thinking: 'Thinking', working: 'Working', paused: 'Paused', error: 'Error'
};
let session = { status: 'off', muted: false };
let caption = '', kind = '', confirmation = null, lastEscape = -Infinity;
let speechReady = true, reportPending = false, lastRects = '';

function reportRects() {
  if (reportPending) return;
  reportPending = true;
  requestAnimationFrame(() => {
    reportPending = false;
    const targets = [...main.querySelectorAll('button, input')];
    for (const node of [$('summary'), $('caption')]) {
      if (node.scrollHeight > node.clientHeight) targets.push(node);
    }
    const box = node => {
      const { left, top, right, bottom } = node.getBoundingClientRect();
      const x = Math.floor(left), y = Math.floor(top);
      return { x, y, w: Math.ceil(right) - x, h: Math.ceil(bottom) - y };
    };
    const rects = targets.filter(node => !node.disabled).map(box).filter(rect => rect.w && rect.h);
    // What is drawn: the host shows only these areas, so the rest of the
    // window is see-through and click-through.
    const shown = main.hidden ? [] : ['bar', 'caption', 'entry', 'confirmation']
      .map($).filter(node => !node.hidden).map(box).filter(rect => rect.w && rect.h);
    const serialized = JSON.stringify([rects, shown]);
    if (serialized !== lastRects) {
      lastRects = serialized;
      send({ type: 'overlayRects', rects, shown });
    }
  });
}

function level(value) {
  const enabled = !session.muted && ['listening', 'hearing'].includes(session.status);
  main.style.setProperty('--level', enabled ? Math.min(1, Math.max(0, value)) : 0);
}

function render() {
  const { status, muted, detail } = session;
  main.hidden = status === 'off';
  main.dataset.status = status;
  const waiting = confirmation !== null;
  const idle = status === 'listening' || status === 'hearing';
  $('drop').disabled = waiting;
  $('status').textContent = waiting ? 'Waiting for you'
    : idle && !speechReady ? 'Type a request' : idle && muted ? 'Muted' : labels[status];
  $('mute').hidden = !speechReady;
  $('mute').setAttribute('aria-pressed', Boolean(muted));
  $('mute').title = muted ? 'Unmute microphone' : 'Mute microphone';
  $('mute').setAttribute('aria-label', $('mute').title);
  $('confirmation').hidden = !waiting;
  let text = caption;
  if (status === 'paused' && kind !== 'heard') text = 'You have control. Ask me to continue.';
  else if (status === 'error') text = detail || 'Something went wrong. Please try again.';
  else if (idle && !speechReady) text = 'Click the drop to type.';
  else if (idle && muted) text = 'Microphone off. Click the drop to type.';
  else if (!text && idle) text = detail || 'Tell me what to do';
  else if (!text) text = detail;
  $('caption').hidden = waiting || !$('entry').hidden || !text;
  $('caption').className = status === 'error' ? 'error' : text === caption ? kind : '';
  if ($('caption').textContent !== text) {
    $('caption').textContent = text || '';
    $('caption').scrollTop = $('caption').scrollHeight;
  }
  reportRects();
}

function input(open) {
  if (open === !$('entry').hidden) return;
  $('entry').hidden = !open;
  $('drop').setAttribute('aria-expanded', open);
  $('drop').title = open ? 'Close text field' : 'Type a request';
  $('drop').setAttribute('aria-label', $('drop').title);
  if (!open) {
    $('text').value = '';
    $('text').blur();
  }
  send({ type: 'overlayInput', open });
  render();
  if (open) $('text').focus();
}

function receive(message) {
  switch (message?.type) {
    case 'state':
      speechReady = message.speech?.ready ?? message.voice ?? true;
      break;
    case 'session':
      if (message.status === 'off' || message.status === 'starting') {
        confirmation = null;
        caption = '';
        kind = '';
        input(false);
      }
      if (message.status === 'paused' && session.status !== 'paused') caption = kind = '';
      session = message;
      level(0);
      break;
    case 'level': level(message.value); return;
    case 'heard':
    case 'say':
      kind = message.type;
      caption = kind === 'heard' && message.text ? '“' + message.text + '”' : message.text;
      break;
    case 'confirmRequest':
      confirmation = message.id;
      input(false);
      $('summary').textContent = message.summary;
      $('allow').disabled = $('deny').disabled = false;
      break;
    case 'confirmClosed':
      if (confirmation !== message.id) return;
      confirmation = null;
      break;
    default: return;
  }
  render();
  if (message.type === 'confirmRequest') $('summary').scrollTop = 0;
}

function answer(allow) {
  if (confirmation === null || $('allow').disabled) return;
  $('allow').disabled = $('deny').disabled = true;
  reportRects();
  send({ type: 'confirm', id: confirmation, allow });
}

$('deny').onclick = () => answer(false);
$('allow').onclick = () => answer(true);
$('drop').onclick = () => input($('entry').hidden);
$('mute').onclick = () => send({ type: 'mute', on: !session.muted });
$('end').onclick = () => {
  input(false);
  send({ type: 'endSession' });
};
$('entry').onsubmit = event => {
  event.preventDefault();
  const text = $('text').value.trim();
  if (!text) return;
  input(false);
  send({ type: 'sessionText', text });
};
document.addEventListener('keydown', event => {
  if (event.key !== 'Escape' || event.repeat || event.isComposing) return;
  const now = performance.now();
  if (now - lastEscape < 600) $('end').click();
  else if (confirmation !== null) answer(false);
  else input(false);
  lastEscape = now;
});

const send = bridge ? message => bridge.postMessage(message) : mockHost();
if (bridge) bridge.addEventListener('message', event => receive(event.data));
const observer = new ResizeObserver(reportRects);
for (const node of [main, ...main.querySelectorAll('button, input, #summary, #caption')]) observer.observe(node);
window.addEventListener('resize', reportRects);
send({ type: 'ready' });

function mockHost() {
  const params = new URLSearchParams(location.search);
  const scene = params.get('mock') || 'listening';
  document.body.className = params.get('backdrop') === 'dark' ? 'dark' : 'light';
  const update = (status, muted = false) => receive({ type: 'session', status, muted,
    detail: status === 'error' ? 'Microphone unavailable. Click the drop to type.' : '' });
  return message => {
    switch (message.type) {
      case 'ready':
        update(({ heard: 'hearing', confirm: 'working', typing: 'listening', saying: 'listening' })[scene] || scene);
        if (scene === 'heard') receive({ type: 'heard', text: 'Open the lentil soup recipe', final: true });
        if (scene === 'working') receive({ type: 'say', text: 'Opening the recipe in your browser…' });
        if (scene === 'saying') receive({ type: 'say', text: 'The recipe serves four. Want me to double it?' });
        if (scene === 'confirm') receive({ type: 'confirmRequest', id: '1', summary: 'Send the lentil soup recipe to Maya by email?' });
        if (scene === 'typing') input(true);
        setInterval(() => receive({ type: 'level', value: .5 + .4 * Math.sin(performance.now() / 160) }), 70);
        break;
      case 'mute': update(session.status, message.on); break;
      case 'endSession': update('off'); break;
      case 'sessionText':
        update('working', session.muted);
        receive({ type: 'heard', text: message.text, final: true });
        break;
      case 'confirm':
        receive({ type: 'confirmClosed', id: message.id });
        update('listening', session.muted);
        receive({ type: 'say', text: message.allow ? 'Sent.' : 'I didn’t send it.' });
        break;
    }
  };
}
