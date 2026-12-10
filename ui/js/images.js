// Images pasted or dropped into notes are stored by Rust in images/ and
// referenced from Markdown as img/<name>.

import { on, send } from './bridge.js';
import { t } from './i18n.js';
import { uid } from './util.js';

const pending = new Map();
const EXT = {
  'image/png': 'png', 'image/jpeg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp',
  'image/heic': 'heic', 'image/tiff': 'tiff', 'image/bmp': 'bmp',
};

/** Resolves with the stored file name. */
export function uploadImage(file) {
  return new Promise((resolve, reject) => {
    const ext = EXT[file.type];
    if (!ext) return reject(new Error(t('err.imageType')));
    if (file.size > 25 * 1024 * 1024) return reject(new Error(t('err.imageTooBig')));
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error);
    reader.onload = () => {
      const id = uid();
      pending.set(id, { resolve, reject });
      send('saveImage', { id, name: `${uid()}.${ext}`, data: String(reader.result).split(',')[1] || '' });
      setTimeout(() => {
        if (pending.delete(id)) reject(new Error(t('err.imageTimeout')));
      }, 15000);
    };
    reader.readAsDataURL(file);
  });
}

on('imageSaved', (msg) => {
  const p = pending.get(msg.id);
  if (!p) return;
  pending.delete(msg.id);
  if (msg.error) p.reject(new Error(t('err.imageSave', { detail: msg.error })));
  else p.resolve(msg.name);
});
