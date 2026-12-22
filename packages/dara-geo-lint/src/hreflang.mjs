// hreflang alternates for multilingual pages, shared by `<link rel="alternate">`
// head tags and `<xhtml:link>` sitemap entries.

import { isValidHttpUrl, requireNonEmptyArray, resolveHttpUrl } from './validate.mjs';

export const X_DEFAULT = 'x-default';

// BCP 47 language tag shape accepted by hreflang: a 2-3 letter language plus
// optional script/region subtags joined by hyphens (`en`, `en-GB`, `zh-Hant-TW`).
const HREFLANG_LOCALE = /^[a-z]{2,3}(?:-[a-z0-9]{2,8})*$/i;

/**
 * @typedef {object} Alternate
 * @property {string} hreflang Locale tag or `x-default`.
 * @property {string} href Absolute http(s) URL.
 */

/**
 * @typedef {object} AlternatesInput
 * @property {string} origin Absolute http(s) site origin, e.g. `https://example.com`.
 * @property {string} path Locale-neutral path starting with `/`.
 * @property {string[]} locales hreflang locale tags, e.g. `['en', 'de-AT']`.
 * @property {string} defaultLocale Locale that `x-default` points to; must be in `locales`.
 * @property {(locale: string, path: string) => string} [localePath] Maps a locale
 *   and path to that locale's path or absolute URL. Defaults to leaving the
 *   default locale unprefixed and prefixing the others (`/de/pricing`).
 */

/**
 * True when `value` is a locale tag usable as an hreflang value (not `x-default`).
 * @param {unknown} value
 * @returns {boolean}
 */
export function isHreflangLocale(value) {
  return typeof value === 'string' && HREFLANG_LOCALE.test(value);
}

/**
 * @param {string} locale
 * @param {string} path
 * @param {string} defaultLocale
 * @returns {string}
 */
function prefixNonDefaultLocale(locale, path, defaultLocale) {
  if (locale === defaultLocale) {
    return path;
  }
  return path === '/' ? `/${locale}` : `/${locale}${path}`;
}

/**
 * @param {string[]} locales
 * @param {string} defaultLocale
 * @param {string} label
 */
function requireLocales(locales, defaultLocale, label) {
  requireNonEmptyArray(locales, `${label}: locales`);
  const seen = new Set();
  for (const locale of locales) {
    if (!isHreflangLocale(locale)) {
      throw new Error(`${label}: invalid hreflang locale "${locale}"`);
    }
    if (seen.has(locale)) {
      throw new Error(`${label}: duplicate locale "${locale}"`);
    }
    seen.add(locale);
  }
  if (!seen.has(defaultLocale)) {
    throw new Error(`${label}: defaultLocale "${defaultLocale}" is not in locales`);
  }
}

/**
 * Build the hreflang alternates for one page: one entry per locale, in
 * `locales` order, followed by `x-default` pointing at the default locale.
 * @param {AlternatesInput} input
 * @returns {Alternate[]}
 */
export function buildAlternates({ origin, path, locales, defaultLocale, localePath }) {
  const label = 'buildAlternates';
  if (!isValidHttpUrl(origin)) {
    throw new Error(`${label}: origin must be an absolute http(s) URL`);
  }
  if (typeof path !== 'string' || !path.startsWith('/')) {
    throw new Error(`${label}: path must start with "/"`);
  }
  requireLocales(locales, defaultLocale, label);
  const toPath =
    localePath ?? ((locale, neutralPath) => prefixNonDefaultLocale(locale, neutralPath, defaultLocale));
  /** @param {string} locale */
  const hrefFor = (locale) =>
    resolveHttpUrl(toPath(locale, path), origin, `${label}: href for "${locale}"`);
  return [
    ...locales.map((locale) => ({ hreflang: locale, href: hrefFor(locale) })),
    { hreflang: X_DEFAULT, href: hrefFor(defaultLocale) },
  ];
}
