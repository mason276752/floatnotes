// The settings page.

import { LANGS, t } from '../i18n.js';
import { store, ui } from '../state.js';
import { syncStatusText } from '../sync.js';
import { esc, hotkeyLabel, MAX_W, MIN_W } from '../util.js';

function seg(key, options) {
  const current = store.settings[key];
  return `<div class="seg" data-key="${key}">${options.map(([v, label]) =>
    `<button data-val="${v}" class="${current === v ? 'on' : ''}">${esc(label)}</button>`).join('')}</div>`;
}

const toggle = (key) => `<button class="switch${store.settings[key] ? ' on' : ''}" data-toggle="${key}"></button>`;
const syncToggle = (key) => `<button class="switch${store.settings.sync[key] ? ' on' : ''}" data-sync-toggle="${key}"></button>`;
const row = (label, control, hint = '') => `<div class="set-row"><span class="lbl">${esc(label)}${hint ? `<span class="hint">${esc(hint)}</span>` : ''}</span>${control}</div>`;

function syncField(key, label, ph = '', half = false) {
  return `<label class="field${half ? ' half' : ''}"><span>${esc(label)}</span><input type="text" data-sync="${key}" value="${esc(store.settings.sync[key] || '')}" placeholder="${esc(ph)}" spellcheck="false" autocomplete="off" autocorrect="off" autocapitalize="off"></label>`;
}

export function viewSettings() {
  const s = store.settings;
  const sync = s.sync;
  const hk = ui.recording ? t('set.hotkey.recording') : (hotkeyLabel(s.hotkey) || t('set.hotkey.none'));
  const langSelect = `<select class="select" data-select="language">${LANGS.map(([v, label]) =>
    `<option value="${v}"${s.language === v ? ' selected' : ''}>${label}</option>`).join('')}</select>`;
  const intervalSelect = `<select class="select" data-sync-select="intervalMin">${[0, 1, 5, 15, 30, 60].map((m) =>
    `<option value="${m}"${sync.intervalMin === m ? ' selected' : ''}>${esc(m ? t('set.sync.interval.min', { n: m }) : t('set.sync.interval.off'))}</option>`).join('')}</select>`;
  // Sync: off, S3 or git; only one at a time.
  const mode = sync.enabled ? (sync.provider === 'git' ? 'git' : 's3') : 'off';
  const modeSeg = `<div class="seg" data-sync-mode>${[['off', t('set.sync.mode.off')], ['s3', 'S3'], ['git', 'Git']].map(([v, label]) =>
    `<button data-val="${v}" class="${mode === v ? 'on' : ''}">${esc(label)}</button>`).join('')}</div>`;
  const range = (key, min, max, step, value) => `<input class="range" type="range" min="${min}" max="${max}" step="${step}" value="${value}" data-range="${key}">`;
  return `<div class="settings">
    <div class="set-group">
      <div class="section">${esc(t('set.appearance'))}</div>
      ${row(t('set.language'), langSelect)}
      ${row(t('set.theme'), seg('theme', [['dark', t('set.theme.dark')], ['light', t('set.theme.light')], ['system', t('set.theme.system')]]))}
      ${row(t('set.fontSize'), seg('fontSize', [['s', 'S'], ['m', 'M'], ['l', 'L']]))}
      ${row(t('set.colorTheme'), `<button class="btn" data-act="openThemes">${esc(s.colorTheme ? s.colorTheme.replace(/\.sntheme$/i, '') : t('set.colorTheme.builtin'))} ›</button>`, t('set.colorTheme.hint'))}
    </div>
    <div class="set-group">
      <div class="section">${esc(t('set.editor'))}</div>
      ${row(t('set.editorMode'), seg('editorMode', [['rich', t('set.editorMode.rich')], ['markdown', t('set.editorMode.markdown')]]), t('set.editorMode.hint'))}
    </div>
    <div class="set-group">
      <div class="section">${esc(t('set.panel'))}</div>
      ${row(t('set.side'), seg('side', [['left', t('set.side.left')], ['right', t('set.side.right')]]))}
      ${row(t('set.width'), range('width', MIN_W, MAX_W, 10, s.width))}
      ${row(t('set.opacity'), range('opacity', 30, 100, 5, Math.round(s.opacity * 100)))}
      ${row(t('set.edgeSwipe'), toggle('edgeSwipe'), t('set.edgeSwipe.hint'))}
      ${row(t('set.hideOnBlur'), toggle('hideOnBlur'), t('set.hideOnBlur.hint'))}
      ${row(t('set.handle'), toggle('showHandle'), t('set.handle.hint'))}
      ${row(t('set.handlePos'), range('handlePosition', 0, 100, 1, Math.round(s.handlePosition * 100)))}
    </div>
    <div class="set-group">
      <div class="section">${esc(t('set.general'))}</div>
      ${row(t('set.hotkey'), `<span><button class="kbd-btn${ui.recording ? ' recording' : ''}" id="hotkey-rec">${esc(hk)}</button>${s.hotkey && !ui.recording ? `<button class="kbd-clear" id="hotkey-clear" title="${esc(t('set.hotkey.clear'))}">✕</button>` : ''}</span>`)}
      ${row(t('set.login'), toggle('launchAtLogin'))}
    </div>
    <div class="set-group">
      <div class="section">${esc(t('set.sync'))}</div>
      ${row(t('set.sync.mode'), modeSeg, t('set.sync.mode.hint'))}
      ${mode === 's3' ? `<div class="fields">
        ${syncField('endpoint', t('set.sync.endpoint'), 'https://s3.us-east-1.amazonaws.com')}
        <div class="field-row">${syncField('region', t('set.sync.region'), 'us-east-1', true)}${syncField('bucket', t('set.sync.bucket'), 'my-notes', true)}</div>
        ${syncField('prefix', t('set.sync.prefix'), 'floatnotes')}
        ${syncField('accessKey', t('set.sync.accessKey'), 'AKIA…')}
        <label class="field"><span>${esc(t('set.sync.secret'))}</span><input type="password" id="sync-secret" placeholder="${esc(store.secretSaved ? t('set.sync.secret.saved') : t('set.sync.secret.ph'))}" autocomplete="off"></label>
      </div>
      ${row(t('set.sync.pathStyle'), syncToggle('pathStyle'), t('set.sync.pathStyle.hint'))}` : ''}
      ${mode === 'git' ? `<div class="fields">
        <div class="field"><span>${esc(t('set.sync.gitDir'))}</span><div class="dir-row"><input type="text" data-sync="gitDir" value="${esc(sync.gitDir || '')}" placeholder="~/Notes" spellcheck="false" autocomplete="off" autocorrect="off" autocapitalize="off"><button class="btn" data-act="chooseGitDir">${esc(t('set.sync.choose'))}</button></div></div>
        ${syncField('gitRemote', t('set.sync.gitRemote'), 'git@github.com:you/notes.git')}
        ${syncField('gitBranch', t('set.sync.gitBranch'), 'main')}
      </div>` : ''}
      ${mode !== 'off' ? `${row(t('set.sync.interval'), intervalSelect)}
      <div class="set-row buttons"><button class="btn" data-act="syncTest">${esc(t('set.sync.test'))}</button><button class="btn" data-act="syncNow">${esc(t('set.sync.now'))}</button></div>
      <div class="sync-status ${store.syncStatus.state}" id="sync-status">${esc(syncStatusText())}</div>
      <div class="hint-block">${esc(t(mode === 'git' ? 'set.sync.git.note' : 'set.sync.note'))}</div>` : ''}
    </div>
    <div class="set-group">
      <div class="section">${esc(t('set.data'))}</div>
      ${row(t('set.dataFolder'), `<button class="btn" data-act="reveal">${esc(t('set.revealBtn'))}</button>`, t('set.dataFolder.hint'))}
      ${row(t('set.export'), `<button class="btn" data-act="export">${esc(t('set.exportBtn'))}</button>`)}
    </div>
    <div class="set-group">
      ${row(t('set.quit'), `<button class="btn danger" data-act="quit">${esc(t('set.quitBtn'))}</button>`)}
    </div>
    <div class="about">FloatNotes ${esc(store.meta.version)}</div>
  </div>`;
}
