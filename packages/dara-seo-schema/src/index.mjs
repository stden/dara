/**
 * Script-safe Schema.org JSON-LD builders, canonical URL normalizer, and hreflang helper.
 * Zero runtime dependencies; works in Node 22+ ESM and browser bundlers.
 */

const SCHEMA_CONTEXT = 'https://schema.org';

/**
 * Serialize a Schema.org object into JSON safe for `<script type="application/ld+json">`.
 * Escapes `<`, `>`, `&`, U+2028, and U+2029 to prevent `</script>` breakouts.
 */
export function serializeJsonLd(value) {
	return JSON.stringify(value)
		.replaceAll('<', '\\u003c')
		.replaceAll('>', '\\u003e')
		.replaceAll('&', '\\u0026')
		.replaceAll('\u2028', '\\u2028')
		.replaceAll('\u2029', '\\u2029');
}

/**
 * Build a normalized canonical URL from `origin` and `pathname`, stripping query/hash
 * and trimming non-root trailing slashes.
 */
export function canonicalUrl(origin, pathname = '/') {
	const base = new URL(origin);
	const cleanPath = pathname.split(/[?#]/)[0] || '/';
	const normalized = cleanPath.startsWith('/') ? cleanPath : `/${cleanPath}`;
	const trimmed = normalized.length > 1 ? normalized.replace(/\/+$/, '') : '/';
	return `${base.origin}${trimmed}`;
}

/**
 * Generate alternating `hreflang` link descriptors plus an `x-default` entry.
 */
export function hreflangLinks(origin, localePaths, defaultLocale = 'en') {
	const entries = Object.entries(localePaths).map(([hreflang, path]) => ({
		hreflang,
		href: canonicalUrl(origin, path)
	}));
	const fallbackPath = localePaths[defaultLocale] ?? Object.values(localePaths)[0] ?? '/';
	entries.push({
		hreflang: 'x-default',
		href: canonicalUrl(origin, fallbackPath)
	});
	return entries;
}

/**
 * Wrap multiple Schema.org nodes into a single `@graph` document.
 */
export function graphSchema(nodes) {
	return {
		'@context': SCHEMA_CONTEXT,
		'@graph': nodes
	};
}

/**
 * Build an `Organization` Schema.org node.
 */
export function organizationSchema({ id, name, url, logo, sameAs = [], email }) {
	const node = {
		'@type': 'Organization',
		name,
		url
	};
	if (id) node['@id'] = id;
	if (logo) node.logo = logo;
	if (sameAs.length > 0) node.sameAs = sameAs;
	if (email) node.email = email;
	return node;
}

/**
 * Build a `LocalBusiness` Schema.org node.
 */
export function localBusinessSchema({
	id,
	name,
	url,
	addressLocality,
	addressCountry,
	streetAddress,
	priceRange
}) {
	const node = {
		'@type': 'LocalBusiness',
		name,
		url,
		address: {
			'@type': 'PostalAddress',
			addressLocality,
			addressCountry
		}
	};
	if (id) node['@id'] = id;
	if (streetAddress) node.address.streetAddress = streetAddress;
	if (priceRange) node.priceRange = priceRange;
	return node;
}

/**
 * Build a Google Rich Results compliant `Event` Schema.org node including optional
 * `offers`, `performer`, `organizer`, `location`, and `url`.
 */
export function eventSchema({
	name,
	description,
	url,
	startDate,
	endDate,
	image,
	locationName,
	locationAddress,
	organizerName,
	performerName,
	price = 0,
	currency = 'EUR',
	availability = 'https://schema.org/InStock'
}) {
	const node = {
		'@context': SCHEMA_CONTEXT,
		'@type': 'Event',
		name,
		description,
		url,
		startDate,
		eventStatus: 'https://schema.org/EventScheduled',
		offers: {
			'@type': 'Offer',
			price,
			priceCurrency: currency,
			availability,
			url
		}
	};
	if (endDate) node.endDate = endDate;
	if (image) node.image = image;
	if (locationName) {
		node.location = {
			'@type': 'Place',
			name: locationName,
			...(locationAddress ? { address: locationAddress } : {})
		};
	}
	if (organizerName) {
		node.organizer = { '@type': 'Organization', name: organizerName };
	}
	if (performerName) {
		node.performer = { '@type': 'Person', name: performerName };
	}
	return node;
}

/**
 * Build a `FAQPage` Schema.org document from `{ question, answer }` pairs.
 */
export function faqPageSchema(items) {
	return {
		'@context': SCHEMA_CONTEXT,
		'@type': 'FAQPage',
		mainEntity: items.map(({ question, answer }) => ({
			'@type': 'Question',
			name: question,
			acceptedAnswer: {
				'@type': 'Answer',
				text: answer
			}
		}))
	};
}

/**
 * Build a `Service` Schema.org node with optional `Offer` pricing and provider reference.
 */
export function serviceSchema({ name, description, url, providerId, price, currency = 'EUR' }) {
	const node = {
		'@type': 'Service',
		name,
		description,
		url
	};
	if (providerId) node.provider = { '@id': providerId };
	if (typeof price === 'number') {
		node.offers = {
			'@type': 'Offer',
			price,
			priceCurrency: currency
		};
	}
	return node;
}

/**
 * Build an `OfferCatalog` Schema.org node wrapping a list of service nodes.
 */
export function offerCatalogSchema({ name, items }) {
	return {
		'@type': 'OfferCatalog',
		name,
		itemListElement: items.map((item, idx) => ({
			'@type': 'ListItem',
			position: idx + 1,
			item
		}))
	};
}

/**
 * Build a `BreadcrumbList` Schema.org document from `{ name, url }` items.
 */
export function breadcrumbSchema(items) {
	return {
		'@context': SCHEMA_CONTEXT,
		'@type': 'BreadcrumbList',
		itemListElement: items.map(({ name, url }, idx) => ({
			'@type': 'ListItem',
			position: idx + 1,
			name,
			item: url
		}))
	};
}
