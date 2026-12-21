/**
 * Zero-dependency multilingual locale utilities and Svelte-compatible reactive locale store.
 */

/**
 * Normalize a raw locale tag (e.g., "en-US", "RU_ru") against `supported`, returning `fallback`
 * when no match is found.
 */
export function normalizeLocale(raw, supported, fallback = supported[0]) {
	if (typeof raw !== 'string') return fallback;
	const trimmed = raw.trim().toLowerCase().replaceAll('_', '-');
	if (!trimmed) return fallback;
	if (supported.includes(trimmed)) return trimmed;
	const primary = trimmed.split('-')[0];
	return supported.includes(primary) ? primary : fallback;
}

/**
 * Pick a localized value from a locale-keyed map with deterministic fallback order:
 * requested locale -> explicit fallback -> first defined entry.
 */
export function pickLocale(record, locale, fallback = 'en') {
	if (locale in record && record[locale] !== undefined) return record[locale];
	if (fallback in record && record[fallback] !== undefined) return record[fallback];
	const firstKey = Object.keys(record).find((k) => record[k] !== undefined);
	return firstKey === undefined ? undefined : record[firstKey];
}

/**
 * Look up a dynamic translation override in `dictionary`, ignoring missing or whitespace-only values.
 */
export function translateWithFallback(dictionary, key, fallback) {
	const value = dictionary?.[key];
	if (typeof value === 'string' && value.trim().length > 0) {
		return value;
	}
	return fallback;
}

/**
 * Audit a locale-keyed record and return any locales from `requiredLocales` that are missing,
 * nullish, or whitespace-only strings.
 */
export function auditLocaleCompleteness(record, requiredLocales) {
	return requiredLocales.filter((loc) => {
		const val = record?.[loc];
		if (val === undefined || val === null) return true;
		return typeof val === 'string' && val.trim().length === 0;
	});
}

/**
 * Create a lightweight reactive locale store implementing Svelte's `$store` contract
 * (`subscribe`, `set`, `get`, `pick`).
 */
export function createLocaleStore(supported, initial = supported[0]) {
	if (!Array.isArray(supported) || supported.length === 0) {
		throw new Error('supported locales must be a non-empty array');
	}
	const fallback = supported[0];
	let current = normalizeLocale(initial, supported, fallback);
	const listeners = new Set();

	return {
		get() {
			return current;
		},
		set(next) {
			const normalized = normalizeLocale(next, supported, fallback);
			if (normalized === current) return current;
			current = normalized;
			for (const listener of listeners) {
				listener(current);
			}
			return current;
		},
		subscribe(listener) {
			listeners.add(listener);
			listener(current);
			return () => {
				listeners.delete(listener);
			};
		},
		pick(record, fallbackLocale = fallback) {
			return pickLocale(record, current, fallbackLocale);
		}
	};
}
