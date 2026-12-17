'use strict';

const $ = id => document.getElementById(id);
const descriptions = {
  'dry-run': 'Plans and shows each step. Nothing is clicked or typed.',
  background: 'Works inside the target app. Your pointer stays put.',
  drive: 'Moves the pointer and types for you. Esc twice stops.'
};
const bridge = window.chrome?.webview;
let state, current, noticeTimeout, lastEscape = -Infinity;
let screen = 'boot';
let live = false;

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  const use = document.createElementNS(svg.namespaceURI, 'use');
  use.setAttribute('href', '#' + name);
  svg.setAttribute('aria-hidden', 'true');
  svg.append(use);
  return svg;
}

function show(next) {
  if (next !== screen) {
    closeKey();
    $(screen).hidden = true;
    screen = next;
    $(screen).hidden = false;
    if (screen === 'settings') $('back').focus();
    if (screen === 'consent') $('decline').focus();
    if (screen === 'consent' || screen === 'settings') renderSpeech();
    if (screen === 'panel') $('task').focus();
  }
}

function notify(text, level) {
  clearTimeout(noticeTimeout);
  $('notice').classList.toggle('error', level === 'error');
  $('notice').hidden = false;
  $('notice').firstElementChild.textContent = text;
  noticeTimeout = setTimeout(() => $('notice').hidden = true, level === 'error' ? 9000 : 4500);
}

function setMode(mode) {
  for (const button of $('modes').children) {
    button.setAttribute('aria-pressed', button.dataset.mode === mode);
  }
  $('description').textContent = descriptions[mode];
}

function status() {
  const label = current ? 'Working' : /^(offline|demo)/i.test(state?.provider) ? 'Offline' : 'Ready';
  $('status').textContent = label;
  $('status').className = label;
  $('run').disabled = Boolean(current);
  $('now').hidden = !current;
}

function renderSpeech() {
  if (!['settings', 'consent'].includes(screen)) return;
  const speech = state.speech;
  const slot = $(screen + 'Speech');
  if ($('speech').parentNode !== slot) slot.append($('speech'));
  $('speech').hidden = !speech || (speech.ready && screen === 'settings');
  if (!speech) return;
  const percent = Math.round(speech.progress * 100);
  $('speechTitle').textContent = speech.ready ? 'Voice input is ready' : 'Voice input';
  $('speechDetail').textContent = speech.ready ? 'Speak to the drop or click it to type.'
    : speech.installing ? 'Downloading ' + speech.name + ' · ' + percent + '%'
    : 'Download ' + speech.name + ' for voice control, or click the drop to type without it.';
  $('install').textContent = 'Download (' + speech.sizeMb + ' MB)';
  $('install').hidden = speech.ready || speech.installing;
  $('progress').hidden = !speech.installing;
  $('progress').value = speech.progress || 0;
}

function requestSession() {
  if (live) send({ type: 'endSession' });
  else if (!state.consented) show('consent');
  else send({ type: 'startSession' });
}

function render(next) {
  const previous = state;
  state = next;
  if (state.brain !== 'ready') {
    if (current && state.brain === 'error') finish({ outcome: 'failed', detail: state.detail });
    show('boot');
    const error = state.brain === 'error';
    $('boot').querySelector('h1').textContent = error ? 'Freefall couldn’t start' : 'Starting Freefall…';
    $('detail').textContent = state.detail || '';
    $('error').hidden = !error;
    return;
  }

  show(state.needsSetup ? 'setup' : ['settings', 'consent'].includes(screen) ? screen : 'panel');
  setMode(state.mode);
  status();
  $('sharing').textContent = /^(demo|offline)/i.test(state.provider)
    ? 'In the offline demo, screenshots, typed requests and voice transcripts stay on this PC.'
    : 'During a session, Freefall sends screenshots, typed requests and transcripts of what you say to ' +
    (state.sharesWith || state.provider || 'your chosen provider') + '.' +
    (state.speech && !state.voiceSharesWith ? ' Your voice is turned into text on this PC: the audio never leaves it.' : '');
  renderSpeech();
  $('update').hidden = !state.update;
  $('update').firstElementChild.textContent = state.update ? 'Freefall ' + state.update.version + ' is ready' : '';
  $('checkUpdate').textContent = state.update ? 'Restart to update' : 'Check for updates';
  $('checkUpdate').dataset.send = state.update ? 'applyUpdate' : 'checkUpdate';
  $('provider').textContent = state.provider || 'Offline demo';
  $('version').textContent = state.version;
  $('account').textContent = state.claudeSignedIn ? 'Sign out' : 'Sign in';
  $('account').dataset.send = state.claudeSignedIn ? 'signOutClaude' : 'signInClaude';
  if (previous?.brain !== 'ready' || JSON.stringify(previous.providers) !== JSON.stringify(state.providers)) {
    renderKeys();
  }
}

function renderKeys() {
  const selected = $('vendor').value;
  $('vendor').replaceChildren();
  $('keys').replaceChildren();
  for (const { vendor, label, saved } of state.providers) {
    $('vendor').add(new Option(label, vendor));
    const row = element('div', 'row');
    const name = element('span', '', label);
    name.append(element('small', '', saved ? 'Saved' : 'Not saved'));
    const edit = element('button', '', saved ? 'Replace' : 'Add');
    edit.setAttribute('aria-label', edit.textContent + ' ' + label + ' key');
    edit.onclick = () => openKey(vendor);
    row.append(name, edit);
    if (saved) {
      const remove = element('button', 'remove', 'Remove');
      remove.setAttribute('aria-label', 'Remove ' + label + ' key');
      remove.onclick = () => {
        if (remove.textContent === 'Confirm') send({ type: 'removeKey', vendor });
        else remove.textContent = 'Confirm';
      };
      remove.onblur = () => remove.textContent = 'Remove';
      row.append(remove);
    }
    $('keys').append(row);
  }
  if (state.providers.some(p => p.vendor === selected)) $('vendor').value = selected;
  $('useKey').disabled = !state.providers.length;
}

function openKey(vendor) {
  $('secret').value = '';
  if (vendor) $('vendor').value = vendor;
  $('vendor').disabled = screen === 'settings';
  $(screen + 'Key').append($('keyForm'));
  $('keyForm').hidden = false;
  $('useKey').setAttribute('aria-expanded', 'true');
  $(vendor ? 'secret' : 'vendor').focus();
  $('keyForm').scrollIntoView({ block: 'nearest' });
}

function closeKey() {
  $('keyForm').hidden = true;
  $('secret').value = '';
  $('useKey').setAttribute('aria-expanded', 'false');
}

function duration(ms) {
  const seconds = Math.floor(ms / 1000);
  return Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0');
}

function mark(status) {
  const dot = element('i', 'mark');
  dot.setAttribute('role', 'img');
  dot.setAttribute('aria-label', status);
  if (status === 'done' || status === 'failed') dot.append(icon(status === 'done' ? 'check' : 'cross'));
  return dot;
}

function start(message) {
  current = { ...message, started: performance.now(), rows: new Map() };
  $('steps').replaceChildren();
  $('title').textContent = message.text;
  $('title').title = message.text;
  $('timer').textContent = '0:00';
  lastEscape = -Infinity;
  status();
}

function step(message) {
  const { index, label, status, ms } = message;
  const list = $('steps');
  const follow = list.scrollTop + list.clientHeight >= list.scrollHeight - 16;
  let row = current.rows.get(index);
  if (!row) {
    row = element('div');
    const later = [...current.rows.keys()].filter(i => i > index);
    list.insertBefore(row, current.rows.get(Math.min(...later)) || null);
    current.rows.set(index, row);
  }
  row.className = 'step ' + status;
  row.replaceChildren(mark(status), element('span', '', label));
  if (Number.isFinite(ms)) row.append(element('time', '', (ms / 1000).toFixed(1) + ' s'));
  if (follow) list.scrollTop = list.scrollHeight;
}

function finish({ outcome, detail }) {
  const item = element('details', outcome);
  const summary = element('summary');
  summary.append(mark(outcome), element('strong', '', current.text),
    element('time', '', duration(performance.now() - current.started)), icon('arrow'));
  const body = element('div');
  for (const row of current.rows.values()) {
    if (row.classList.contains('active')) {
      row.className = 'step ' + outcome;
      row.firstChild.replaceWith(mark(outcome));
    }
    if (row.classList.contains('pending')) row.remove();
  }
  body.append(...$('steps').childNodes);
  if (detail || !body.childElementCount) body.append(element('p', 'reply', detail || outcome));
  item.append(summary, body);
  $('empty').hidden = true;
  $('history').prepend(item);
  $('history').scrollTop = 0;
  current = null;
  status();
  if (outcome === 'failed' && detail) notify(detail, 'error');
  if (screen === 'panel' && document.activeElement === $('stop')) $('task').focus();
}

function receive(message) {
  if (!message) return;
  switch (message.type) {
    case 'state': render(message); break;
    case 'session':
      live = message.status !== 'off';
      $('sessionButton').textContent = live ? 'End session' : 'Start session';
      $('voiceHint').title = $('sessionButton').textContent;
      $('voice').setAttribute('aria-label', $('sessionButton').textContent);
      break;
    case 'focus':
      if (state?.brain === 'ready' && !state.needsSetup) {
        if (message.reason === 'session') show('consent');
        else {
          show('panel');
          $('task').focus();
        }
      }
      break;
    case 'notice': notify(message.text, message.level); break;
    case 'taskStarted': start(message); break;
    case 'step': if (current && current.id === message.id) step(message); break;
    case 'say':
      if (current && current.id === message.id) {
        $('steps').append(element('p', 'reply', message.text));
        $('steps').scrollTop = $('steps').scrollHeight;
      }
      break;
    case 'taskEnded': if (current && current.id === message.id) finish(message); break;
  }
}

setInterval(() => {
  if (current) $('timer').textContent = duration(performance.now() - current.started);
}, 250);

document.addEventListener('click', event => {
  const button = event.target.closest('button[data-send]');
  if (button) send({ type: button.dataset.send });
});
$('settingsButton').onclick = () => show('settings');
$('back').onclick = () => show('panel');
$('notice').onclick = () => $('notice').hidden = true;
$('useKey').onclick = () => $('keyForm').hidden ? openKey() : closeKey();
$('cancel').onclick = closeKey;
$('keyForm').onsubmit = event => {
  event.preventDefault();
  const key = $('secret').value.trim();
  if (!key) return $('secret').focus();
  closeKey();
  send({ type: 'saveKey', vendor: $('vendor').value, key });
};
$('composer').onsubmit = event => {
  event.preventDefault();
  const text = $('task').value.trim();
  if (!text || current) return;
  $('task').value = '';
  $('task').focus();
  send({ type: 'run', text, mode: state.mode });
};
$('modes').onclick = event => {
  const mode = event.target.dataset.mode;
  if (!mode) return;
  state.mode = mode;
  setMode(mode);
  send({ type: 'setMode', mode });
};
$('voice').onclick = $('sessionButton').onclick = requestSession;
$('voiceHint').title = 'Start session';
$('decline').onclick = $('later').onclick = () => show('panel');
$('agree').onclick = () => {
  show('panel');
  send({ type: 'giveConsent' });
  send({ type: 'startSession' });
};
document.addEventListener('keydown', event => {
  if (event.isComposing || event.repeat) return;
  if (!bridge && event.ctrlKey && event.code === 'Space' && screen === 'panel') {
    event.preventDefault();
    requestSession();
  }
  if (event.key !== 'Escape') return;
  const now = performance.now();
  if ((current || live) && now - lastEscape < 600) {
    send({ type: live ? 'endSession' : 'stop' });
    lastEscape = -Infinity;
    return;
  }
  lastEscape = now;
  if (!$('keyForm').hidden) closeKey();
  else if (screen === 'settings' || screen === 'consent') show('panel');
  else if (event.target === $('task')) {
    $('task').value = '';
    $('task').blur();
  } else if (!current && !live && screen === 'panel') send({ type: 'hide' });
});

const send = bridge ? message => bridge.postMessage(message) : mockHost();
if (bridge) bridge.addEventListener('message', event => receive(event.data));
send({ type: 'ready' });

// Browser-only preview. No credentials are retained or sent anywhere.
function mockHost() {
  const scene = new URLSearchParams(location.search).get('mock') || 'ready';
  const model = {
    type: 'state', brain: ['starting', 'error'].includes(scene) ? scene : 'ready',
    detail: 'The Freefall brain didn’t respond. Try starting it again or open the log for details.',
    needsSetup: scene === 'setup', provider: 'anthropic:claude-haiku-5-5',
    providers: ['Anthropic', 'OpenAI', 'Google'].map((label, index) => ({
      label, vendor: label.toLowerCase(), saved: !index && scene !== 'setup'
    })),
    claudeSignedIn: false, mode: 'background', voice: false, version: '0.4.1',
    consented: false, sharesWith: 'Anthropic',
    speech: { ready: scene === 'settings', installing: scene === 'download', progress: 0.42, sizeMb: 148, name: 'Whisper Base' },
    update: scene === 'update' ? { version: '0.4.2' } : null
  };
  const publish = () => receive(structuredClone(model));
  let sequence = 0;
  function simulate(text, soup = false) {
    const id = ++sequence;
    receive({ type: 'taskStarted', id, text, mode: model.mode });
    const labels = soup ? ['Heard “open the lentil soup recipe”', 'Clicked the address bar',
      'Typed the address', 'Pressed Return'] : ['Heard “' + text + '”', 'Planned the steps', 'Checked the result'];
    const emit = (index, status, ms) => receive({ type: 'step', id, index, label: labels[index], status, ms });
    if (soup) {
      current.started -= 2500;
      emit(0, 'active');
      setTimeout(() => {
        emit(0, 'done', 1000);
        emit(1, 'active');
      }, 1000);
      setTimeout(() => {
        emit(1, 'done', 400);
        emit(2, 'active');
        emit(3, 'pending');
      }, 1400);
    }
    function advance(index) {
      if (current?.id !== id) return;
      if (index === labels.length) {
        receive({ type: 'taskEnded', id, outcome: 'done' });
        return;
      }
      emit(index, 'active');
      setTimeout(() => {
        emit(index, 'done', 1400);
        advance(index + 1);
      }, 1400);
    }
    if (!soup) advance(0);
    else setTimeout(() => {
      emit(2, 'done', 3200);
      advance(3);
    }, 4600);
  }
  return message => {
    switch (message.type) {
      case 'ready':
        publish();
        if (scene === 'settings') show('settings');
        if (['consent', 'download'].includes(scene)) show('consent');
        if (['ready', 'update', 'running'].includes(scene)) {
          for (const [text, seconds] of [['Find the travel itinerary', 12], ['Open my calendar', 6], ['Look up tomorrow’s weather', 9]]) {
            const id = ++sequence;
            receive({ type: 'taskStarted', id, text, mode: model.mode });
            current.started -= seconds * 1000;
            receive({ type: 'step', id, index: 0, label: text, status: 'done', ms: seconds * 1000 });
            receive({ type: 'taskEnded', id, outcome: 'done' });
          }
        }
        if (scene === 'running') simulate('Open the soup recipe', true);
        return;
      case 'giveConsent': model.consented = true; break;
      case 'startSession': case 'endSession':
        receive({ type: 'session', status: message.type === 'startSession' ? 'listening' : 'off' });
        return;
      case 'installSpeech': {
        model.speech.installing = true;
        model.speech.progress = 0;
        const timer = setInterval(() => {
          model.speech.progress = Math.min(1, model.speech.progress + .05);
          if (model.speech.progress === 1) {
            clearInterval(timer);
            model.speech.ready = true;
            model.speech.installing = false;
          }
          publish();
        }, 200);
        break;
      }
      case 'run': simulate(message.text); return;
      case 'stop': receive({ type: 'taskEnded', id: current?.id, outcome: 'stopped' }); return;
      case 'setMode': model.mode = message.mode; break;
      case 'retry': model.brain = 'starting'; setTimeout(() => { model.brain = 'ready'; publish(); }, 900); break;
      case 'useDemo': model.needsSetup = false; model.provider = 'Offline demo'; break;
      case 'signInClaude':
        model.claudeSignedIn = true;
        model.needsSetup = false;
        model.provider = 'anthropic:claude-haiku-5-5';
        break;
      case 'signOutClaude':
        model.claudeSignedIn = false;
        model.needsSetup = !model.providers.some(p => p.saved);
        break;
      case 'saveKey':
      case 'removeKey': {
        const provider = model.providers.find(p => p.vendor === message.vendor);
        provider.saved = message.type === 'saveKey';
        const selected = provider.saved ? provider : model.providers.find(p => p.saved);
        model.provider = selected?.label || (model.claudeSignedIn ? 'Claude Console' : 'Offline demo');
        model.needsSetup = !selected && !model.claudeSignedIn;
        break;
      }
      case 'checkUpdate': model.update = { version: '0.4.2' }; break;
      case 'applyUpdate': model.version = model.update.version; model.update = null; break;
      case 'openLog': case 'hide': case 'quit':
        receive({ type: 'notice', level: 'info', text: 'This action is available in the desktop app.' });
        return;
    }
    publish();
  };
}
