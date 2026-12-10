// Translations. zh-TW is the default and the fallback for missing keys.

import zhTW from './locales/zh-TW.js';
import zhCN from './locales/zh-CN.js';
import en from './locales/en.js';
import ja from './locales/ja.js';

export const LANGS = [['zh-TW', '繁體中文'], ['zh-CN', '简体中文'], ['en', 'English'], ['ja', '日本語']];

const TABLES = { 'zh-TW': zhTW, 'zh-CN': zhCN, en, ja };
let current = 'zh-TW';

export function setLanguage(lang) {
  current = TABLES[lang] ? lang : 'zh-TW';
}

export function language() {
  return current;
}

/** Look up `key`, filling `{name}` placeholders from `vars`. Values may also be functions(vars). */
export function t(key, vars = {}) {
  const v = TABLES[current][key] ?? zhTW[key] ?? en[key] ?? key;
  if (typeof v === 'function') return v(vars);
  return v.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m));
}
