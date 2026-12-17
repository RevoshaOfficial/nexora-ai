//! Embedded zero-network Control Center UI for the native Fedora KDE Plasma 6 app.

pub const CONTROL_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>Freefall — Fedora KDE</title>
<style>
  :root {
    --bg: #12151c;
    --card: #1a1f2b;
    --card-2: #222938;
    --border: rgba(255,255,255,0.09);
    --text: #eef2f8;
    --muted: #93a0b8;
    --accent: #3daee9; /* KDE Breeze Blue */
    --accent-2: #1d99f3;
    --green: #2ecc71;
    --amber: #f39c12;
    --red: #e74c3c;
    --purple: #9b59b6;
  }
  * { box-sizing: border-box; font-family: "Noto Sans", "Inter", system-ui, sans-serif; }
  body { margin: 0; background: var(--bg); color: var(--text); font-size: 13px; overflow-x: hidden; }
  .wrap { padding: 14px; display: flex; flex-direction: column; gap: 11px; }
  .header { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .brand { display: flex; align-items: center; gap: 9px; font-weight: 700; font-size: 15px; }
  .orb { width: 14px; height: 14px; border-radius: 50%; background: radial-gradient(circle at 35% 35%, #7de2ff, var(--accent-2)); box-shadow: 0 0 12px rgba(61,174,233,0.7); }
  .orb.listening { background: radial-gradient(circle at 35% 35%, #a8f9ff, #00d2ff); box-shadow: 0 0 16px #00d2ff; }
  .orb.working { background: radial-gradient(circle at 35% 35%, #8bf5b5, var(--green)); box-shadow: 0 0 14px var(--green); }
  .orb.thinking { background: radial-gradient(circle at 35% 35%, #d6a4ff, var(--purple)); box-shadow: 0 0 14px var(--purple); }
  .orb.stopped { background: var(--red); box-shadow: 0 0 12px var(--red); }
  .pill { font-size: 11px; padding: 3px 9px; border-radius: 999px; background: var(--card-2); color: var(--muted); border: 1px solid var(--border); }
  .pill.ok { color: var(--green); border-color: rgba(46,204,113,0.35); }
  .pill.warn { color: var(--amber); border-color: rgba(243,156,18,0.4); }
  .pill.err { color: var(--red); border-color: rgba(231,76,60,0.4); }
  .tabs { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; background: var(--card); padding: 4px; border-radius: 10px; border: 1px solid var(--border); }
  .tab { background: transparent; border: none; color: var(--muted); padding: 7px; border-radius: 7px; cursor: pointer; font-weight: 600; font-size: 12px; }
  .tab.active { background: var(--card-2); color: var(--text); }
  .card { background: var(--card); border: 1px solid var(--border); border-radius: 12px; padding: 11px 12px; display: flex; flex-direction: column; gap: 9px; }
  .row { display: flex; align-items: center; gap: 7px; }
  .row.between { justify-content: space-between; }
  .grid4 { display: grid; grid-template-columns: repeat(4, 1fr); gap: 6px; }
  .grid2 { display: grid; grid-template-columns: repeat(2, 1fr); gap: 7px; }
  input[type=text], input[type=password], select {
    width: 100%; background: var(--bg); color: var(--text); border: 1px solid var(--border);
    border-radius: 8px; padding: 7px 10px; font-size: 12.5px; outline: none;
  }
  input:focus, select:focus { border-color: var(--accent); }
  select { color-scheme: dark; }
  button {
    background: var(--card-2); color: var(--text); border: 1px solid var(--border);
    border-radius: 8px; padding: 6px 10px; cursor: pointer; font-weight: 600; font-size: 12px;
    transition: background .12s, border-color .12s;
  }
  button:hover { background: #2a3347; }
  button.primary { background: var(--accent-2); border-color: var(--accent); color: #fff; }
  button.primary:hover { background: #2aa3ff; }
  button.danger { background: rgba(231,76,60,0.18); border-color: rgba(231,76,60,0.5); color: #ff8075; }
  button.active { background: rgba(61,174,233,0.22); border-color: var(--accent); color: #8ce0ff; }
  button.prov { padding: 7px 6px; font-size: 11.5px; display: flex; flex-direction: column; align-items: center; gap: 2px; }
  button.prov .dot { font-size: 9.5px; font-weight: 500; color: var(--muted); }
  button.prov.ready .dot { color: var(--green); }
  button.talk { width: 100%; padding: 9px; font-size: 13px; display: flex; align-items: center; justify-content: center; gap: 8px; }
  button.talk.live { background: rgba(0,210,255,0.22); border-color: #00d2ff; color: #9cf5ff; }
  .meter { height: 5px; width: 100%; border-radius: 4px; background: var(--bg); overflow: hidden; }
  .meter > div { height: 100%; width: 0%; background: linear-gradient(90deg, var(--accent), #00f5d4); transition: width 45ms linear; }
  .label { font-size: 11px; text-transform: uppercase; letter-spacing: 0.05em; color: var(--muted); font-weight: 700; }
  .steps { display: flex; flex-direction: column; gap: 6px; max-height: 200px; overflow-y: auto; }
  .step { background: var(--bg); border: 1px solid var(--border); border-radius: 8px; padding: 7px 9px; display: flex; flex-direction: column; gap: 4px; }
  .step-top { display: flex; justify-content: space-between; gap: 6px; font-size: 12px; }
  .clocks { display: flex; flex-wrap: wrap; gap: 4px; font-size: 10.5px; color: var(--muted); }
  .clk { background: var(--card); padding: 1px 6px; border-radius: 5px; }
  .say { background: rgba(61,174,233,0.10); border-left: 3px solid var(--accent); padding: 8px 10px; border-radius: 6px; white-space: pre-wrap; line-height: 1.4; }
  .confirm-box { background: rgba(243,156,18,0.12); border: 1px solid rgba(243,156,18,0.5); border-radius: 10px; padding: 10px; display: flex; flex-direction: column; gap: 8px; }
  .hidden { display: none !important; }
  .small { font-size: 11.5px; color: var(--muted); }
  .switch { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .kv { display: flex; align-items: center; gap: 6px; }
</style>
</head>
<body>
<div class="wrap">
  <div class="header">
    <div class="brand">
      <div id="orb" class="orb"></div>
      <span>Freefall</span>
      <span id="statusPill" class="pill">Starting…</span>
    </div>
    <div class="row">
      <button onclick="send({cmd:'stop'})" title="Parar ação atual (Meta+Esc)">Stop</button>
      <button onclick="send({cmd:'minimize_to_tray'})" title="Minimizar para a bandeja do KDE">— Bandeja</button>
      <button class="danger" onclick="send({cmd:'quit'})" title="Fechar Freefall e encerrar brain">✕ Fechar</button>
    </div>
  </div>

  <div class="tabs">
    <button class="tab active" id="tabBtnMain" onclick="setTab('main')">Control</button>
    <button class="tab" id="tabBtnSettings" onclick="setTab('settings')">Models &amp; Keys</button>
    <button class="tab" id="tabBtnHistory" onclick="setTab('history')">History</button>
  </div>

  <!-- MAIN CONTROL TAB -->
  <div id="tabMain" class="wrap" style="padding:0">
    <div id="errorBox" class="confirm-box hidden" style="background:rgba(231,76,60,0.14);border-color:rgba(231,76,60,0.55)">
      <div class="row between">
        <span class="label" style="color:#ff8075">Erro / Diagnóstico</span>
        <button onclick="send({cmd:'reconnect'})">Reconectar</button>
      </div>
      <div id="errorText" style="color:#ffb3ac;font-size:12px;word-break:break-word"></div>
    </div>

    <div id="dryRunBanner" class="confirm-box hidden" style="background:rgba(61,174,233,0.10);border-color:rgba(61,174,233,0.45)">
      <div class="row between">
        <span class="small" style="color:#8ce0ff">Modo <b>Dry-run</b>: só planeja, não clica nem digita.</span>
        <button class="primary" onclick="send({cmd:'enable_drive'})">Ativar Drive</button>
      </div>
    </div>

    <div id="confirmBox" class="confirm-box hidden">
      <div class="label" style="color:var(--amber)">Action Confirmation Required</div>
      <div id="confirmText"></div>
      <div class="row">
        <button class="primary" style="flex:1" onclick="replyConfirm(true)">Allow</button>
        <button class="danger" style="flex:1" onclick="replyConfirm(false)">Deny</button>
      </div>
    </div>

    <div class="card">
      <div class="row">
        <input id="promptInput" type="text" placeholder="Tell Freefall what to do… (Enter)" onkeydown="if(event.key==='Enter') runText()"/>
        <button class="primary" onclick="runText()">Run</button>
      </div>
      <button id="talkBtn" class="talk" onclick="send({cmd:'toggle_talk'})">
        <span id="talkLabel">🎤 Start Push-to-Talk (Ctrl+Space)</span>
      </button>
      <div class="row">
        <span class="small" style="white-space:nowrap">🎤 Microfone</span>
        <select id="micSelect" onchange="send({cmd:'set_mic', device:this.value})">
          <option value="">Padrão do sistema</option>
        </select>
        <button onclick="send({cmd:'refresh_mics'})" title="Atualizar lista de microfones">↻</button>
      </div>
      <div class="meter"><div id="micMeter"></div></div>
      <div class="row between small">
        <span id="backendInfo">PipeWire + EIS</span>
        <span id="shortcutInfo">Stop: Meta+Esc</span>
      </div>
    </div>

    <!-- QUICK AI MODEL SWITCHER -->
    <div class="card">
      <div class="row between">
        <span class="label">AI Model</span>
        <span id="activeModelBadge" class="pill">chatgpt:default</span>
      </div>
      <div class="grid4" id="quickProviders">
        <button class="prov" id="qp_chatgpt" onclick="quickPick('chatgpt')">
          <span>ChatGPT</span><span class="dot" id="qd_chatgpt">Plano</span>
        </button>
        <button class="prov" id="qp_gemini" onclick="quickPick('gemini')">
          <span>Gemini</span><span class="dot" id="qd_gemini">Google</span>
        </button>
        <button class="prov" id="qp_anthropic" onclick="quickPick('anthropic')">
          <span>Claude</span><span class="dot" id="qd_anthropic">Anthropic</span>
        </button>
        <button class="prov" id="qp_deepseek" onclick="quickPick('deepseek')">
          <span>DeepSeek</span><span class="dot" id="qd_deepseek">Flash</span>
        </button>
      </div>
      <div class="grid4">
        <button class="prov" id="qp_openai" onclick="quickPick('openai')">
          <span>OpenAI API</span><span class="dot" id="qd_openai">API</span>
        </button>
        <button class="prov" id="qp_openrouter" onclick="quickPick('openrouter')">
          <span>OpenRouter</span><span class="dot" id="qd_openrouter">Multi</span>
        </button>
        <button class="prov" id="qp_ollama" onclick="quickPick('ollama')">
          <span>Ollama</span><span class="dot" id="qd_ollama">Local</span>
        </button>
        <button class="prov" id="qp_fake" onclick="quickPick('fake')">
          <span>Demo</span><span class="dot" id="qd_fake">No key</span>
        </button>
      </div>
    </div>

    <div class="card">
      <div class="row between">
        <span class="label">Mode</span>
        <span id="modeHint" class="small">Plans only, clicks nothing</span>
      </div>
      <div class="grid4">
        <button id="mDryRun" onclick="setMode('dry-run')">Dry-run</button>
        <button id="mBackground" onclick="setMode('background')">Background</button>
        <button id="mGuide" onclick="setMode('guide')">Guide</button>
        <button id="mDrive" onclick="setMode('drive')">Drive</button>
      </div>
      <div id="driveConsentRow" class="switch hidden" style="padding-top:4px;border-top:1px solid var(--border)">
        <span class="small" style="color:var(--amber)">Allow Drive mode to control mouse &amp; keyboard (EIS)</span>
        <button id="driveConsentBtn" onclick="send({cmd:'toggle_drive_consent'})">Grant</button>
      </div>
      <div class="switch" style="padding-top:4px;border-top:1px solid var(--border)">
        <span id="fullAccessHint" class="small">Pede confirmação antes de enviar, apagar, pagar ou usar senha</span>
        <button id="btnFullAccess" style="white-space:nowrap" onclick="send({cmd:'toggle_confirmations'})">Permissão total: Off</button>
      </div>
      <div class="row between" style="padding-top:4px;border-top:1px solid var(--border)">
        <span class="label">Capture Scope</span>
        <div class="row">
          <button id="sScreen" onclick="setScope('screen')">Full Screen</button>
          <button id="sPrivate" onclick="setScope('private')">Private App</button>
        </div>
      </div>
      <div id="privateRow" class="row hidden">
        <input id="privateApp" type="text" placeholder="App name or pid:1234 (e.g. firefox, kate, dolphin)"/>
        <button onclick="applyScope()">Bind</button>
      </div>
      <div class="grid2" style="padding-top:4px;border-top:1px solid var(--border)">
        <button id="btnLive" onclick="send({cmd:'toggle_live'})">Live Mode: Off</button>
        <button id="btnSpeech" onclick="send({cmd:'toggle_speech'})">Speak Replies: Off</button>
        <button id="btnOverlay" onclick="send({cmd:'toggle_overlay'})">Companion: On</button>
        <button onclick="send({cmd:'clear_drawings'})">Clear Drawings</button>
      </div>
    </div>

    <div id="sayCard" class="card hidden">
      <div class="row between">
        <span class="label">Latest Reply</span>
        <button onclick="send({cmd:'insert_last_answer'})">Insert</button>
      </div>
      <div id="sayText" class="say"></div>
    </div>

    <div class="card">
      <div class="row between">
        <span class="label">Activity &amp; Six Clocks</span>
        <button onclick="send({cmd:'run_demo'})">Run Demo</button>
      </div>
      <div id="activeTask" class="small">Idle — ready for voice or text.</div>
      <div id="stepsList" class="steps"></div>
    </div>
  </div>

  <!-- MODELS, SETTINGS & KDE WALLET TAB -->
  <div id="tabSettings" class="wrap hidden" style="padding:0">
    <div class="card">
      <span class="label">Provider &amp; Model</span>
      <div class="grid2">
        <div>
          <div class="small">Provider</div>
          <select id="cfgVendor" onchange="onVendorChange()">
            <option value="chatgpt">ChatGPT (Plano / Codex CLI — sem API key)</option>
            <option value="openai">ChatGPT / OpenAI (API Key)</option>
            <option value="gemini">Google Gemini (API Key)</option>
            <option value="anthropic">Anthropic Claude (API Key)</option>
            <option value="deepseek">DeepSeek (API Key)</option>
            <option value="openrouter">OpenRouter (Multi-model)</option>
            <option value="ollama">Ollama (Local GPU/CPU)</option>
            <option value="fake">Demo (Scripted, no key)</option>
          </select>
        </div>
        <div>
          <div class="small">Preset Model</div>
          <select id="cfgPreset" onchange="onPresetChange()"></select>
        </div>
      </div>
      <div class="small">Full provider spec (`vendor:model` — editable)</div>
      <input id="cfgProvider" type="text" placeholder="chatgpt:default"/>
      <div id="vendorHint" class="small" style="color:var(--accent)"></div>

      <div class="grid2">
        <div>
          <div class="small">Safety Decision Model</div>
          <select id="cfgDeciderSelect" onchange="document.getElementById('cfgDecider').value=this.value">
            <option value="local">Local heuristic (instant, free)</option>
            <option value="openai:gpt-6-luna">OpenAI gpt-6-luna</option>
            <option value="gemini:gemini-3.1-flash-lite">Gemini 3.1 Flash Lite</option>
            <option value="anthropic:claude-haiku-5-5">Claude Haiku 5.5</option>
            <option value="deepseek:deepseek-flash">DeepSeek Flash</option>
          </select>
          <input id="cfgDecider" type="text" placeholder="local" style="margin-top:4px"/>
        </div>
        <div>
          <div class="small">Speech-to-Text (STT)</div>
          <select id="cfgSttSelect" onchange="document.getElementById('cfgStt').value=this.value">
            <option value="whisper:small">Whisper Small ONNX (local, PT-BR ✓)</option>
            <option value="parakeet:v3">Parakeet v3 ONNX (local)</option>
            <option value="whisper:turbo">Whisper Turbo ONNX (local)</option>
            <option value="whisper-local">Whisper Local Server (127.0.0.1:8178)</option>
            <option value="openai:gpt-4o-mini-transcribe">OpenAI Transcribe (API)</option>
          </select>
          <input id="cfgStt" type="text" placeholder="whisper:small" style="margin-top:4px"/>
        </div>
      </div>
      <div class="grid2">
        <div>
          <div class="small">Language (ISO)</div>
          <select id="cfgLang">
            <option value="pt-BR">Português (pt-BR)</option>
            <option value="en">English (en)</option>
            <option value="es">Español (es)</option>
            <option value="auto">Auto-detect</option>
          </select>
        </div>
        <div>
          <div class="small">TTS Engine</div>
          <select id="cfgTtsEngine">
            <option value="system">On-device (espeak-ng / spd)</option>
            <option value="piper">Piper – Faber (pt-BR)</option>
            <option value="openai">OpenAI Streamed (gpt-4o-mini-tts)</option>
          </select>
        </div>
      </div>
      <button class="primary" onclick="saveSettings()">Save &amp; Restart Brain</button>
    </div>

    <div class="card">
      <span class="label">KDE Wallet API Keys (ksecretd)</span>
      <div class="small">Salvo com segurança no KDE Wallet — nunca gravado em texto puro.</div>
      <div id="keyBadges" class="clocks"></div>
      <div class="kv">
        <select id="keyVendor" style="width:155px">
          <option value="openai">ChatGPT / OpenAI</option>
          <option value="gemini">Google Gemini</option>
          <option value="anthropic">Anthropic Claude</option>
          <option value="deepseek">DeepSeek</option>
          <option value="openrouter">OpenRouter</option>
          <option value="deepgram">Deepgram</option>
        </select>
        <input id="keyValue" type="password" placeholder="Cole sua API key…"/>
        <button class="primary" onclick="saveKey()">Save</button>
      </div>
    </div>

    <div class="card">
      <span class="label">Wayland Portal Permissions</span>
      <div class="small">KDE Plasma lembra suas permissões de ScreenCast e RemoteDesktop via restore token.</div>
      <div class="row">
        <button onclick="send({cmd:'reconnect'})">Reconnect Session</button>
        <button class="danger" onclick="send({cmd:'reset_portal_tokens'})">Reset Portal Tokens</button>
      </div>
    </div>
  </div>

  <!-- HISTORY TAB -->
  <div id="tabHistory" class="wrap hidden" style="padding:0">
    <div class="card">
      <span class="label">Recent Tasks</span>
      <div id="historyList" class="steps" style="max-height:520px"></div>
    </div>
  </div>
</div>

<script>
const CATALOG = {
  chatgpt: {
    hint: 'Usa seu plano ChatGPT via Codex CLI (codex login) — sem API key!',
    models: [
      { spec: 'chatgpt:default', label: 'ChatGPT Default (Codex CLI)' }
    ]
  },
  openai: {
    hint: 'API OpenAI (OPENAI_API_KEY em platform.openai.com/api-keys)',
    models: [
      { spec: 'openai:gpt-6-luna', label: 'GPT-6 Luna (rápido)' },
      { spec: 'openai:gpt-5', label: 'GPT-5' },
      { spec: 'openai:gpt-4.1', label: 'GPT-4.1' },
      { spec: 'openai:gpt-4o', label: 'GPT-4o' },
      { spec: 'openai-realtime:gpt-realtime', label: 'OpenAI Realtime (Live)' }
    ]
  },
  gemini: {
    hint: 'API Google Gemini (GEMINI_API_KEY em aistudio.google.com/apikey)',
    models: [
      { spec: 'gemini:gemini-3.1-flash-lite', label: 'Gemini 3.1 Flash Lite (ultra-rápido)' },
      { spec: 'gemini:gemini-2.5-flash', label: 'Gemini 2.5 Flash' },
      { spec: 'gemini:gemini-2.5-pro', label: 'Gemini 2.5 Pro' },
      { spec: 'gemini-computer-use:gemini-2.5-computer-use-preview-10-2025', label: 'Gemini Computer Use' },
      { spec: 'gemini-live:gemini-2.5-flash-native-audio-preview-12-2025', label: 'Gemini Live (Áudio Nativo)' }
    ]
  },
  anthropic: {
    hint: 'API Anthropic Claude (ANTHROPIC_API_KEY em console.anthropic.com/settings/keys)',
    models: [
      { spec: 'anthropic:claude-haiku-5-5', label: 'Claude Haiku 5.5 (rápido)' },
      { spec: 'anthropic:claude-sonnet-4-6', label: 'Claude Sonnet 4.6' },
      { spec: 'anthropic:claude-opus-4-6', label: 'Claude Opus 4.6' }
    ]
  },
  deepseek: {
    hint: 'API DeepSeek Vision (DEEPSEEK_API_KEY em platform.deepseek.com/api_keys)',
    models: [
      { spec: 'deepseek:deepseek-flash', label: 'DeepSeek Flash (Vision, rápido)' }
    ]
  },
  openrouter: {
    hint: 'Uma chave para todos os modelos (OPENROUTER_API_KEY em openrouter.ai/keys)',
    models: [
      { spec: 'openrouter:google/gemini-3.1-flash-lite', label: 'Gemini 3.1 Flash Lite (via OpenRouter)' },
      { spec: 'openrouter:anthropic/claude-sonnet-4.6', label: 'Claude Sonnet 4.6 (via OpenRouter)' },
      { spec: 'openrouter:openai/gpt-4.1', label: 'GPT-4.1 (via OpenRouter)' },
      { spec: 'openrouter:deepseek/deepseek-chat', label: 'DeepSeek (via OpenRouter)' }
    ]
  },
  ollama: {
    hint: 'Roda 100% local no seu PC com Ollama (sem API key)',
    models: [
      { spec: 'ollama:qwen2.5vl:7b', label: 'Qwen 2.5 VL 7B (Local)' },
      { spec: 'ollama:llama3.2-vision:11b', label: 'Llama 3.2 Vision 11B (Local)' }
    ]
  },
  fake: {
    hint: 'Modo Demo roteirizado para testar a interface sem chave e sem internet.',
    models: [
      { spec: 'fake:demo', label: 'Demo (Dry-run)' }
    ]
  }
};

let currentState = {};
let activeConfirmId = null;

function send(obj) {
  if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.freefall) {
    window.webkit.messageHandlers.freefall.postMessage(JSON.stringify(obj));
  }
}

function setTab(t) {
  ['Main','Settings','History'].forEach(name => {
    const low = name.toLowerCase();
    document.getElementById('tab' + name).classList.toggle('hidden', low !== t);
    document.getElementById('tabBtn' + name).classList.toggle('active', low === t);
  });
}

function vendorFromSpec(spec) {
  const raw = (spec || '').split(':')[0].toLowerCase();
  if (raw === 'gemini-live' || raw === 'gemini-computer-use' || raw === 'google') return 'gemini';
  if (raw === 'openai-realtime' || raw === 'openai-responses' || raw === 'realtime') return 'openai';
  if (raw === 'claude') return 'anthropic';
  if (raw === 'codex') return 'chatgpt';
  return CATALOG[raw] ? raw : 'chatgpt';
}

function populatePresets(vendor, currentSpec) {
  const cat = CATALOG[vendor] || CATALOG.chatgpt;
  const sel = document.getElementById('cfgPreset');
  sel.innerHTML = '';
  cat.models.forEach(m => {
    const opt = document.createElement('option');
    opt.value = m.spec;
    opt.textContent = m.label;
    sel.appendChild(opt);
  });
  if (currentSpec && cat.models.some(m => m.spec === currentSpec)) {
    sel.value = currentSpec;
  }
  document.getElementById('vendorHint').textContent = cat.hint;
}

function onVendorChange() {
  const vendor = document.getElementById('cfgVendor').value;
  populatePresets(vendor);
  const first = (CATALOG[vendor] || CATALOG.chatgpt).models[0].spec;
  document.getElementById('cfgProvider').value = first;
}

function onPresetChange() {
  document.getElementById('cfgProvider').value = document.getElementById('cfgPreset').value;
}

function quickPick(vendor) {
  const cat = CATALOG[vendor];
  if (!cat) return;
  const spec = cat.models[0].spec;
  document.getElementById('cfgVendor').value = vendor;
  populatePresets(vendor, spec);
  document.getElementById('cfgProvider').value = spec;
  send({ cmd: 'set_provider', provider: spec });
}

function runText() {
  const inp = document.getElementById('promptInput');
  const text = inp.value.trim();
  if (!text) return;
  send({ cmd: 'text', text });
  inp.value = '';
}

function setMode(mode) { send({ cmd: 'set_mode', mode }); }
function setScope(scope) {
  document.getElementById('privateRow').classList.toggle('hidden', scope !== 'private');
  if (scope === 'screen') send({ cmd: 'set_scope', scope: 'screen', app: '' });
}
function applyScope() {
  const app = document.getElementById('privateApp').value.trim();
  if (app) send({ cmd: 'set_scope', scope: 'private', app });
}
function replyConfirm(approved) {
  if (!activeConfirmId) return;
  send({ cmd: 'confirm_reply', id: activeConfirmId, approved });
  activeConfirmId = null;
  document.getElementById('confirmBox').classList.add('hidden');
}
function saveSettings() {
  const cur = (currentState && currentState.settings) || {};
  send({
    cmd: 'save_settings',
    provider: document.getElementById('cfgProvider').value.trim() || cur.provider || 'chatgpt:default',
    decider: document.getElementById('cfgDecider').value.trim() || cur.decider || 'local',
    stt: document.getElementById('cfgStt').value.trim() || cur.stt || 'whisper:small',
    stt_language: document.getElementById('cfgLang').value || cur.stt_language || 'pt-BR',
    tts_engine: document.getElementById('cfgTtsEngine').value || cur.tts_engine || 'system',
  });
}
function saveKey() {
  const vendor = document.getElementById('keyVendor').value;
  const val = document.getElementById('keyValue').value.trim();
  send({ cmd: 'save_key', vendor, value: val });
  document.getElementById('keyValue').value = '';
}

window.__ffState = function(s) {
  currentState = s;
  const orb = document.getElementById('orb');
  orb.className = 'orb ' + (s.listening ? 'listening' : (s.status_kind || ''));
  const pill = document.getElementById('statusPill');
  pill.textContent = s.status_text || 'Ready';
  pill.className = 'pill ' + (s.connected ? 'ok' : (s.error ? 'err' : 'warn'));

  const errBox = document.getElementById('errorBox');
  if (s.error) {
    document.getElementById('errorText').textContent = s.error;
    errBox.classList.remove('hidden');
  } else {
    errBox.classList.add('hidden');
  }
  document.getElementById('dryRunBanner').classList.toggle('hidden', s.mode !== 'dry-run');

  const talkBtn = document.getElementById('talkBtn');
  talkBtn.disabled = !!(s.live || s.live_pending);
  talkBtn.classList.toggle('live', !!s.listening);
  document.getElementById('talkLabel').textContent = s.live ? '🎤 Live microphone active'
    : s.listening ? '⏹ Stop Talking & Send (Ctrl+Space)' : '🎤 Start Push-to-Talk (Ctrl+Space)';
  document.getElementById('micMeter').style.width = Math.round((s.audio_level || 0) * 100) + '%';
  document.getElementById('backendInfo').textContent = s.backend_info || 'PipeWire + Wayland';

  // Populate microphone selector when list changes
  const mics = s.microphones || [];
  const micKey = JSON.stringify(mics) + '|' + ((s.settings && s.settings.mic_device) || '');
  if (window.__lastMicKey !== micKey) {
    window.__lastMicKey = micKey;
    const sel = document.getElementById('micSelect');
    const chosen = (s.settings && s.settings.mic_device) || '';
    sel.innerHTML = '';
    const defOpt = document.createElement('option');
    defOpt.value = '';
    defOpt.textContent = 'Padrão do sistema (KDE/PipeWire)';
    sel.appendChild(defOpt);
    mics.forEach(m => {
      const opt = document.createElement('option');
      opt.value = m.name;
      opt.textContent = m.label;
      sel.appendChild(opt);
    });
    sel.value = chosen;
  }

  // Highlight active AI provider + readiness
  const activeSpec = (s.settings && s.settings.provider) || 'chatgpt:default';
  const activeVendor = vendorFromSpec(activeSpec);
  const saved = new Set(s.saved_keys || []);
  document.getElementById('activeModelBadge').textContent = activeSpec;

  const readyMap = {
    chatgpt: !!s.codex_ready,
    openai: saved.has('openai'),
    gemini: saved.has('gemini'),
    anthropic: saved.has('anthropic'),
    deepseek: saved.has('deepseek'),
    openrouter: saved.has('openrouter'),
    ollama: true,
    fake: true,
  };
  Object.keys(readyMap).forEach(v => {
    const btn = document.getElementById('qp_' + v);
    const dot = document.getElementById('qd_' + v);
    if (!btn || !dot) return;
    btn.classList.toggle('active', activeVendor === v);
    btn.classList.toggle('ready', readyMap[v]);
    if (v === 'chatgpt') dot.textContent = s.codex_ready ? 'Codex ✓' : 'Login';
    else if (v === 'ollama') dot.textContent = 'Local ✓';
    else if (v === 'fake') dot.textContent = 'Demo ✓';
    else dot.textContent = readyMap[v] ? 'Key ✓' : 'Set key';
  });

  // Mode buttons
  const modes = { 'dry-run': 'mDryRun', 'background': 'mBackground', 'guide': 'mGuide', 'drive': 'mDrive' };
  const hints = {
    'dry-run': 'Plans every action, posts nothing',
    'background': 'Acts via AT-SPI, pointer untouched',
    'guide': 'Explains, points & draws on overlay — never acts',
    'drive': 'Direct EIS sub-ms mouse & keyboard control'
  };
  Object.entries(modes).forEach(([k, id]) => {
    document.getElementById(id).classList.toggle('active', s.mode === k);
  });
  document.getElementById('modeHint').textContent = hints[s.mode] || '';
  document.getElementById('driveConsentRow').classList.toggle('hidden', s.mode !== 'drive' && !s.wants_drive);
  const dcb = document.getElementById('driveConsentBtn');
  dcb.textContent = s.drive_consent ? 'Granted ✓' : 'Grant Consent';
  dcb.classList.toggle('active', !!s.drive_consent);

  // Scope
  document.getElementById('sScreen').classList.toggle('active', !s.private_app);
  document.getElementById('sPrivate').classList.toggle('active', !!s.private_app);
  if (s.private_app) {
    document.getElementById('privateRow').classList.remove('hidden');
    if (document.activeElement !== document.getElementById('privateApp')) {
      document.getElementById('privateApp').value = s.private_app;
    }
  }

  // Toggles
  const bLive = document.getElementById('btnLive');
  bLive.disabled = !!s.live_pending;
  bLive.textContent = s.live_pending ? 'Live Mode: Waiting…' : 'Live Mode: ' + (s.live ? 'On' : 'Off');
  bLive.classList.toggle('active', !!s.live);
  const bSp = document.getElementById('btnSpeech');
  bSp.textContent = 'Speak Replies: ' + (s.speech_enabled ? 'On' : 'Off');
  bSp.classList.toggle('active', !!s.speech_enabled);
  const full = s.confirmations === false;
  const bFull = document.getElementById('btnFullAccess');
  bFull.textContent = 'Permissão total: ' + (full ? 'On' : 'Off');
  bFull.classList.toggle('danger', full);
  const hFull = document.getElementById('fullAccessHint');
  hFull.textContent = full
    ? 'Age sem pedir confirmação. Continuam bloqueados sudo, rm -rf e curl|sh no terminal, e fechar ou sair de um app ainda pergunta.'
    : 'Pede confirmação antes de enviar, apagar, pagar ou usar senha';
  hFull.style.color = full ? 'var(--red)' : '';
  const bOv = document.getElementById('btnOverlay');
  bOv.textContent = 'Companion: ' + (s.show_overlay ? 'On' : 'Off');
  bOv.classList.toggle('active', !!s.show_overlay);

  // Confirmation
  if (s.pending_confirm) {
    activeConfirmId = s.pending_confirm.id;
    document.getElementById('confirmText').textContent = s.pending_confirm.summary;
    document.getElementById('confirmBox').classList.remove('hidden');
  } else {
    activeConfirmId = null;
    document.getElementById('confirmBox').classList.add('hidden');
  }

  // Say card
  if (s.last_say) {
    document.getElementById('sayCard').classList.remove('hidden');
    document.getElementById('sayText').textContent = s.last_say;
  } else {
    document.getElementById('sayCard').classList.add('hidden');
  }

  // Active task & steps
  document.getElementById('activeTask').textContent = s.active_task || (s.error ? ('Error: ' + s.error) : 'Idle — ready.');
  const stepsEl = document.getElementById('stepsList');
  stepsEl.innerHTML = '';
  (s.steps || []).slice(-20).reverse().forEach(st => {
    const div = document.createElement('div');
    div.className = 'step';
    let clocks = '';
    if (st.clocks) {
      ['see','send','think','act','app','check'].forEach(k => {
        if (st.clocks[k] != null) clocks += `<span class="clk">${k} ${Math.round(st.clocks[k])}ms</span>`;
      });
    }
    div.innerHTML = `<div class="step-top"><span>${esc(st.line)}</span><span style="color:${st.ok?'var(--green)':'var(--red)'}">${st.ok?'✓':'✕'} ${esc(st.via||'')}</span></div>`
      + (clocks ? `<div class="clocks">${clocks}</div>` : '');
    stepsEl.appendChild(div);
  });

  // History
  const histEl = document.getElementById('historyList');
  histEl.innerHTML = '';
  (s.history || []).slice(0, 40).forEach(h => {
    const div = document.createElement('div');
    div.className = 'step';
    div.innerHTML = `<div class="step-top"><span>${esc(h.title)}</span><span class="pill">${esc(h.state)}</span></div>`
      + `<div class="row between small"><span>${esc(h.mode)}</span><button onclick="send({cmd:'replay',text:${JSON.stringify(h.title)}})">Replay</button></div>`;
    histEl.appendChild(div);
  });

  // Sync settings inputs once on initial load
  if (!window.__settingsLoaded && s.settings) {
    window.__settingsLoaded = true;
    const v = vendorFromSpec(s.settings.provider);
    document.getElementById('cfgVendor').value = v;
    populatePresets(v, s.settings.provider);
    document.getElementById('cfgProvider').value = s.settings.provider || '';
    document.getElementById('cfgDecider').value = s.settings.decider || '';
    document.getElementById('cfgStt').value = s.settings.stt || '';
    document.getElementById('cfgLang').value = s.settings.stt_language || 'pt-BR';
    document.getElementById('cfgTtsEngine').value = s.settings.tts_engine || 'system';
  }

  // KDE Wallet status badges for ChatGPT, Gemini, Claude, DeepSeek, OpenRouter
  const kb = document.getElementById('keyBadges');
  kb.innerHTML = '';
  [
    ['chatgpt', 'ChatGPT (Codex)', !!s.codex_ready],
    ['openai', 'OpenAI API', saved.has('openai')],
    ['gemini', 'Gemini', saved.has('gemini')],
    ['anthropic', 'Claude', saved.has('anthropic')],
    ['deepseek', 'DeepSeek', saved.has('deepseek')],
    ['openrouter', 'OpenRouter', saved.has('openrouter')],
  ].forEach(([id, label, ok]) => {
    const sp = document.createElement('span');
    sp.className = 'pill ' + (ok ? 'ok' : '');
    sp.textContent = label + (ok ? ' ✓' : ' —');
    kb.appendChild(sp);
  });
};

function esc(s) {
  return String(s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;');
}

window.addEventListener('DOMContentLoaded', () => {
  send({ cmd: 'ready' });
  setTimeout(() => { if (!currentState.status_text) send({ cmd: 'ready' }); }, 300);
});
</script>
</body>
</html>
"##;
