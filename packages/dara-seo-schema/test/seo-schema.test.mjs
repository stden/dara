import assert from 'node:assert/strict';
import test from 'node:test';
import {
	breadcrumbSchema,
	canonicalUrl,
	eventSchema,
	faqPageSchema,
	graphSchema,
	hreflangLinks,
	localBusinessSchema,
	offerCatalogSchema,
	organizationSchema,
	serializeJsonLd,
	serviceSchema
} from '../src/index.mjs';

test('serializeJsonLd escapes script-breaking characters', () => {
	const out = serializeJsonLd({ name: 'A & B </script>\u2028\u2029' });
	assert.ok(!out.includes('</script>'));
	assert.ok(out.includes('\\u003c/script\\u003e'));
	assert.ok(out.includes('\\u0026'));
	assert.ok(out.includes('\\u2028\\u2029'));
});

test('canonicalUrl and hreflangLinks normalize paths and include x-default', () => {
	assert.equal(canonicalUrl('https://example.test/extra', '/pricing/?lang=en#top'), 'https://example.test/pricing');
	assert.equal(canonicalUrl('https://example.test', 'about/'), 'https://example.test/about');
	assert.equal(canonicalUrl('https://example.test', ''), 'https://example.test/');
	assert.equal(canonicalUrl('https://example.test'), 'https://example.test/');

	const links = hreflangLinks('https://example.test', { en: '/', ru: '/ru/' }, 'en');
	assert.deepEqual(links, [
		{ hreflang: 'en', href: 'https://example.test/' },
		{ hreflang: 'ru', href: 'https://example.test/ru' },
		{ hreflang: 'x-default', href: 'https://example.test/' }
	]);

	const fallbackFirst = hreflangLinks('https://example.test', { de: '/de' }, 'en');
	assert.equal(fallbackFirst[1].href, 'https://example.test/de');

	const emptyFallback = hreflangLinks('https://example.test', {}, 'en');
	assert.equal(emptyFallback[0].href, 'https://example.test/');
});

test('organization, localBusiness, service, catalog, and graph builders cover optional fields', () => {
	const orgMin = organizationSchema({ name: 'Acme', url: 'https://example.test' });
	assert.equal(orgMin['@type'], 'Organization');
	assert.equal(orgMin['@id'], undefined);

	const orgFull = organizationSchema({
		id: 'https://example.test/#org',
		name: 'Acme',
		url: 'https://example.test',
		logo: 'https://example.test/logo.png',
		sameAs: ['https://github.com/acme'],
		email: 'hello@example.test'
	});
	assert.equal(orgFull.email, 'hello@example.test');
	assert.equal(orgFull.sameAs.length, 1);

	const bizMin = localBusinessSchema({
		name: 'Acme Studio',
		url: 'https://example.test',
		addressLocality: 'Tallinn',
		addressCountry: 'EE'
	});
	assert.equal(bizMin.address.streetAddress, undefined);

	const bizFull = localBusinessSchema({
		id: 'https://example.test/#biz',
		name: 'Acme Studio',
		url: 'https://example.test',
		addressLocality: 'Tallinn',
		addressCountry: 'EE',
		streetAddress: 'Main 1',
		priceRange: '$$'
	});
	assert.equal(bizFull.priceRange, '$$');

	const svcMin = serviceSchema({
		name: 'Audit',
		description: 'Technical SEO audit',
		url: 'https://example.test/audit'
	});
	assert.equal(svcMin.offers, undefined);

	const svcFull = serviceSchema({
		name: 'Audit',
		description: 'Technical SEO audit',
		url: 'https://example.test/audit',
		providerId: 'https://example.test/#org',
		price: 290
	});
	assert.equal(svcFull.offers.price, 290);

	const catalog = offerCatalogSchema({ name: 'Services', items: [svcFull] });
	assert.equal(catalog.itemListElement[0].position, 1);

	const graph = graphSchema([orgFull, bizFull, catalog]);
	assert.equal(graph['@graph'].length, 3);
});

test('event, faq, and breadcrumb builders produce valid Schema.org structures', () => {
	const evMin = eventSchema({
		name: 'Meetup',
		description: 'Open talk',
		url: 'https://example.test/events/meetup',
		startDate: '2026-12-20T18:00:00Z'
	});
	assert.equal(evMin.offers.price, 0);
	assert.equal(evMin.location, undefined);

	const evLocNoAddr = eventSchema({
		name: 'Meetup',
		description: 'Open talk',
		url: 'https://example.test/events/meetup',
		startDate: '2026-12-20T18:00:00Z',
		locationName: 'Hall A'
	});
	assert.equal(evLocNoAddr.location.address, undefined);

	const evFull = eventSchema({
		name: 'Meetup',
		description: 'Open talk',
		url: 'https://example.test/events/meetup',
		startDate: '2026-12-20T18:00:00Z',
		endDate: '2026-12-20T20:00:00Z',
		image: 'https://example.test/cover.webp',
		locationName: 'Hall A',
		locationAddress: 'Main 1, Tallinn',
		organizerName: 'Acme Club',
		performerName: 'Ada Lovelace',
		price: 25,
		currency: 'EUR'
	});
	assert.equal(evFull.performer.name, 'Ada Lovelace');
	assert.equal(evFull.organizer.name, 'Acme Club');
	assert.equal(evFull.location.address, 'Main 1, Tallinn');

	const faq = faqPageSchema([{ question: 'How fast?', answer: 'Very fast.' }]);
	assert.equal(faq.mainEntity[0].acceptedAnswer.text, 'Very fast.');

	const crumbs = breadcrumbSchema([
		{ name: 'Home', url: 'https://example.test/' },
		{ name: 'Docs', url: 'https://example.test/docs' }
	]);
	assert.equal(crumbs.itemListElement[1].position, 2);
});

test('serializeJsonLd round-trips valid JSON after escaping adversarial script breakouts', () => {
	const payload = {
		'@context': 'https://schema.org',
		'@type': 'WebPage',
		name: '<!--</script><script>alert("xss")</script>--> & \u2028\u2029'
	};
	const serialized = serializeJsonLd(payload);
	assert.ok(!serialized.includes('<'));
	assert.ok(!serialized.includes('>'));
	assert.ok(!serialized.includes('&'));
	assert.deepEqual(JSON.parse(serialized), payload);
});

test('hreflangLinks preserves all locale entries and normalizes trailing slashes consistently', () => {
	const links = hreflangLinks(
		'https://example.test/subpath?ignored=1',
		{ et: '/', ru: '/ru/teenused/', en: 'en/services/?q=1#hero' },
		'et'
	);
	assert.deepEqual(links, [
		{ hreflang: 'et', href: 'https://example.test/' },
		{ hreflang: 'ru', href: 'https://example.test/ru/teenused' },
		{ hreflang: 'en', href: 'https://example.test/en/services' },
		{ hreflang: 'x-default', href: 'https://example.test/' }
	]);
});
