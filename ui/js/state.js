// Application state and persistence.
//
// notes.json:
//   { version: 1, modified, pristine,
//     folders: [{ id, name, color, created, updated, notes: [{ id, text, color, created, updated }] }],
//     trash:   [{ id, note, folderId, folderName, deletedAt }],
//     tombstones: { <note or folder id>: deletedAt } }
//
// Notes are always stored as Markdown. Rust only writes what we send ("save").

import { send } from './bridge.js';
import { t } from './i18n.js';
import { COLORS, hotkeyLabel, now, uid } from './util.js';

export const DEFAULT_SETTINGS = {
  theme: 'dark', fontSize: 'm', side: 'right', width: 330, opacity: 1, edgeSwipe: true, hideOnBlur: true,
  showHandle: true, handlePosition: 0.5, hotkey: '', launchAtLogin: false, language: 'zh-TW',
  editorMode: 'rich', colorTheme: '',
  sync: { enabled: false, provider: 's3', endpoint: '', region: 'us-east-1', bucket: '', prefix: 'floatnotes', accessKey: '', pathStyle: true, intervalMin: 5, gitDir: '', gitRemote: '', gitBranch: 'main' },
};

export const store = {
  data: { version: 1, folders: [], trash: [], tombstones: {}, modified: 0, pristine: false },
  settings: JSON.parse(JSON.stringify(DEFAULT_SETTINGS)),
  meta: { version: '', dataDir: '' },
  booted: false,
  secretSaved: false,
  syncStatus: { state: 'idle', lastSync: null, code: null, detail: null },
  /** The active SideNotes theme (file name + parsed JSON; data null = built-in look) and the installed ones. */
  theme: { name: '', data: null },
  /** [{ name, bundled }] */
  themes: [],
  /** [{ name, bundled, data }] for the gallery's previews; null until loaded. */
  gallery: null,
  downloadingThemes: false,
  /** Something changed underneath an open editor / rename / menu; re-render when it closes. */
  pendingRender: false,
};

export const ui = {
  view: 'folders', // folders | folder | search | trash | settings
  folderId: null,
  stack: [],
  editing: null, // id of the note being edited
  renaming: null, // id of the folder being renamed
  query: '',
  kb: -1, // keyboard cursor into [data-nav] items
  recording: false, // recording a global shortcut
  lastFolderId: null,
  caretToEnd: false,
};

// ---------------------------------------------------------------- persistence

let saveTimer = null;
let dirty = false;

/** Call after every user change: marks the document modified and schedules a write. */
export function save() {
  store.data.modified = now();
  store.data.pristine = false;
  dirty = true;
  clearTimeout(saveTimer);
  saveTimer = setTimeout(flush, 350);
}

export function flush() {
  clearTimeout(saveTimer);
  saveTimer = null;
  if (!dirty || !store.booted) return;
  dirty = false;
  send('save', { data: store.data });
}

/** Write now even if nothing is marked dirty (seeding, quitting). */
export function forceFlush() {
  dirty = true;
  flush();
}

// ---------------------------------------------------------------- document shape

export function normalize(raw) {
  if (!raw || typeof raw !== 'object' || !Array.isArray(raw.folders)) return null;
  const str = (v, d = '') => (typeof v === 'string' ? v : d);
  const num = (v, d = 0) => (Number.isFinite(v) ? v : d);
  const note = (n) => {
    const created = num(n && n.created, num(n && n.updated, 0));
    return {
      id: str(n && n.id) || uid(),
      text: str(n && n.text),
      color: COLORS.includes(n && n.color) ? n.color : '',
      created,
      updated: num(n && n.updated, created),
    };
  };
  const tombstones = {};
  if (raw.tombstones && typeof raw.tombstones === 'object') {
    for (const [k, v] of Object.entries(raw.tombstones)) if (Number.isFinite(v)) tombstones[k] = v;
  }
  return {
    version: 1,
    modified: num(raw.modified, 0),
    pristine: raw.pristine === true,
    folders: raw.folders.filter((f) => f && typeof f === 'object').map((f) => {
      const created = num(f.created, 0);
      return {
        id: str(f.id) || uid(),
        name: str(f.name, 'Untitled'),
        color: COLORS.includes(f.color) ? f.color : '',
        created,
        updated: num(f.updated, created),
        notes: Array.isArray(f.notes) ? f.notes.filter(Boolean).map(note) : [],
      };
    }),
    trash: Array.isArray(raw.trash)
      ? raw.trash.filter((x) => x && x.note).map((x) => ({
        id: str(x.id) || uid(),
        note: note(x.note),
        folderId: str(x.folderId),
        folderName: str(x.folderName, 'Notes'),
        deletedAt: num(x.deletedAt, 0),
      }))
      : [],
    tombstones,
  };
}

/** Welcome notes for a fresh install, in the current language. */
export function seed() {
  const ts = now();
  const mk = (text, color = '') => ({ id: uid(), text, color, created: ts, updated: ts });
  const folder = (name, color, notes = []) => ({ id: uid(), name, color, created: ts, updated: ts, notes });
  const key = hotkeyLabel(store.settings.hotkey) || '⌃⌥N';
  return {
    version: 1,
    modified: 0,
    pristine: true, // replaced wholesale if a synced bucket already has notes
    folders: [
      folder(t('seed.welcome'), 'green', [
        mk(t('seed.note1', { key }), 'green'),
        mk(t('seed.note2'), 'blue'),
        mk(t('seed.note4'), 'purple'),
        mk(t('seed.note3'), 'yellow'),
      ]),
      folder(t('seed.notes'), ''),
      folder(t('seed.ideas'), 'purple'),
    ],
    trash: [],
    tombstones: {},
  };
}

export const folderById = (id) => store.data.folders.find((f) => f.id === id);

export function findNote(id) {
  for (const folder of store.data.folders) {
    const index = folder.notes.findIndex((n) => n.id === id);
    if (index >= 0) return { folder, note: folder.notes[index], index };
  }
  return null;
}
