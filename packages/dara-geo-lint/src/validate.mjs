// Shared input checks for the generators and builders. Every failure throws
// an Error whose message starts with the caller-supplied label.

const HTTP_PROTOCOLS = new Set(['http:', 'https:']);

/**
 * @param {unknown} target
 * @param {string | URL} [base]
 * @returns {URL | null}
 */
function parseHttpUrl(target, base) {
  try {
    const url = new URL(/** @type {string} */ (target), base);
    return HTTP_PROTOCOLS.has(url.protocol) ? url : null;
  } catch {
    return null;
  }
}

/**
 * True when `raw` parses as an absolute `http:` or `https:` URL.
 * @param {unknown} raw
 * @returns {boolean}
 */
export function isValidHttpUrl(raw) {
  return parseHttpUrl(raw) !== null;
}

/**
 * Return `value` unchanged when it is an absolute http(s) URL string.
 * @param {unknown} value
 * @param {string} label
 * @returns {string}
 */
export function requireHttpUrl(value, label) {
  if (typeof value !== 'string' || !isValidHttpUrl(value)) {
    throw new Error(`${label} must be an absolute http(s) URL`);
  }
  return value;
}

/**
 * Resolve a path (or an absolute URL) against `base` and return the normalised
 * absolute http(s) URL.
 * @param {unknown} target
 * @param {string | undefined} base
 * @param {string} label
 * @returns {string}
 */
export function resolveHttpUrl(target, base, label) {
  const url = typeof target === 'string' && target ? parseHttpUrl(target, base) : null;
  if (!url) {
    throw new Error(`${label} must be an absolute http(s) URL or a path on the origin`);
  }
  return url.href;
}

/**
 * Return the trimmed string, or throw when it is missing or blank.
 * @param {unknown} value
 * @param {string} label
 * @returns {string}
 */
export function requireText(value, label) {
  if (typeof value !== 'string' || !value.trim()) {
    throw new Error(`${label} is required`);
  }
  return value.trim();
}

/**
 * @template T
 * @param {T[] | readonly T[] | undefined} value
 * @param {string} label
 * @returns {readonly T[]}
 */
export function requireNonEmptyArray(value, label) {
  if (!Array.isArray(value) || value.length === 0) {
    throw new Error(`${label} must be a non-empty array`);
  }
  return value;
}
