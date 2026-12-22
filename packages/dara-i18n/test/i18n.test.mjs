import assert from 'node:assert/strict';
import test from 'node:test';
import {
	auditLocaleCompleteness,
	createLocaleStore,
	normalizeLocale,
	pickLocale,
	translateWithFallback
} from '../src/index.mjs';

test('normalizeLocale handles exact tags, regional subtags, blanks, and invalid inputs', () => {
	const supported = ['en', 'ru', 'et', 'fi'];
	assert.equal(normalizeLocale('en', supported), 'en');
	assert.equal(normalizeLocale('RU_ru', supported), 'ru');
	assert.equal(normalizeLocale('et-EE', supported), 'et');
	assert.equal(normalizeLocale('de-DE', supported, 'en'), 'en');
	assert.equal(normalizeLocale('   ', supported, 'fi'), 'fi');
	assert.equal(normalizeLocale(null, supported, 'ru'), 'ru');
});

test('pickLocale, translateWithFallback, and auditLocaleCompleteness handle fallbacks', () => {
	assert.equal(pickLocale({ en: 'Hi', ru: 'Привет' }, 'ru'), 'Привет');
	assert.equal(pickLocale({ en: 'Hi' }, 'fi', 'en'), 'Hi');
	assert.equal(pickLocale({ et: 'Tere' }, 'fi', 'en'), 'Tere');
	assert.equal(pickLocale({}, 'fi', 'en'), undefined);

	assert.equal(translateWithFallback({ hero: 'Custom' }, 'hero', 'Default'), 'Custom');
	assert.equal(translateWithFallback({ hero: '   ' }, 'hero', 'Default'), 'Default');
	assert.equal(translateWithFallback(null, 'hero', 'Default'), 'Default');

	assert.deepEqual(
		auditLocaleCompleteness({ en: 'Ok', ru: '   ', et: { title: 'Tere' } }, ['en', 'ru', 'et', 'fi']),
		['ru', 'fi']
	);
});

test('createLocaleStore notifies subscribers on change and supports pick()', () => {
	assert.throws(() => createLocaleStore([]), /non-empty array/);

	const store = createLocaleStore(['en', 'ru', 'et'], 'ru-RU');
	assert.equal(store.get(), 'ru');

	const seen = [];
	const unsub = store.subscribe((val) => seen.push(val));
	assert.deepEqual(seen, ['ru']);

	assert.equal(store.set('ru'), 'ru');
	assert.deepEqual(seen, ['ru']);

	assert.equal(store.set('et-EE'), 'et');
	assert.deepEqual(seen, ['ru', 'et']);
	assert.equal(store.pick({ en: 'Hello', et: 'Tere' }), 'Tere');

	unsub();
	store.set('en');
	assert.deepEqual(seen, ['ru', 'et']);
});

test('createLocaleStore supports multiple independent subscribers and BCP-47 regional tags', () => {
	const store = createLocaleStore(['en-us', 'pt-br', 'et'], 'PT_BR');
	assert.equal(store.get(), 'pt-br');

	const first = [];
	const second = [];
	const unsubFirst = store.subscribe((loc) => first.push(loc));
	const unsubSecond = store.subscribe((loc) => second.push(loc));

	store.set('et-EE');
	unsubFirst();
	store.set('unknown-XX');

	assert.deepEqual(first, ['pt-br', 'et']);
	assert.deepEqual(second, ['pt-br', 'et', 'en-us']);
	assert.equal(store.pick({ 'pt-br': 'Olá', et: 'Tere' }, 'et'), 'Tere');
	unsubSecond();
});

test('auditLocaleCompleteness flags null, undefined, and empty strings while preserving falsy non-strings', () => {
	assert.deepEqual(
		auditLocaleCompleteness({ en: '', ru: null, et: undefined, fi: 0, de: false }, [
			'en',
			'ru',
			'et',
			'fi',
			'de'
		]),
		['en', 'ru', 'et']
	);
	assert.deepEqual(auditLocaleCompleteness(null, ['en', 'et']), ['en', 'et']);
});
