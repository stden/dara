// Schema.org JSON-LD builders and a serializer that is safe to embed in
// `<script type="application/ld+json">`. Builders return plain objects with
// `@context`; spread a result to add any other schema.org property, and use
// `jsonLdGraph` to combine several nodes under one `@context`.

import { requireHttpUrl, requireNonEmptyArray, requireText, resolveHttpUrl } from './validate.mjs';

const SCHEMA_ORG = 'https://schema.org';

// Characters that could end the script element, open an HTML comment, or end
// a JavaScript string literal when the JSON is read as script source.
const JSON_LD_ESCAPES = Object.freeze({
  '<': '\\u003c',
  '>': '\\u003e',
  '&': '\\u0026',
  '\u2028': '\\u2028',
  '\u2029': '\\u2029',
});

const DAYS_OF_WEEK = new Set([
  'Monday',
  'Tuesday',
  'Wednesday',
  'Thursday',
  'Friday',
  'Saturday',
  'Sunday',
  'PublicHolidays',
]);
const TIME_OF_DAY = /^(?:[01]\d|2[0-3]):[0-5]\d(?::[0-5]\d)?$/;
const COUNTRY_CODE = /^[A-Z]{2}$/;

/** @typedef {Record<string, unknown>} JsonLdNode */

/**
 * @typedef {object} PostalAddressInput
 * @property {string} addressLocality City or town.
 * @property {string} addressCountry Two-letter ISO 3166-1 alpha-2 code, e.g. `US`.
 * @property {string} [streetAddress]
 * @property {string} [addressRegion]
 * @property {string} [postalCode]
 */

/**
 * @typedef {object} OrganizationInput
 * @property {string} name
 * @property {string} url Absolute http(s) URL.
 * @property {string} [id] Node identifier emitted as `@id`, e.g. `https://example.com/#organization`.
 * @property {string | string[]} [alternateName]
 * @property {string} [description]
 * @property {string} [logo] Absolute http(s) URL.
 * @property {string} [image] Absolute http(s) URL.
 * @property {string} [email]
 * @property {string} [telephone]
 * @property {PostalAddressInput} [address]
 * @property {string[]} [sameAs] Absolute http(s) profile URLs.
 */

/**
 * @typedef {object} GeoInput
 * @property {number} latitude Between -90 and 90.
 * @property {number} longitude Between -180 and 180.
 */

/**
 * @typedef {object} OpeningHoursInput
 * @property {string[]} dayOfWeek English day names (`Monday` ... `Sunday`) or `PublicHolidays`.
 * @property {string} opens `HH:MM` or `HH:MM:SS`.
 * @property {string} closes `HH:MM` or `HH:MM:SS`.
 */

/**
 * @typedef {object} LocalBusinessExtras
 * @property {string} telephone Required for a local business.
 * @property {PostalAddressInput} address Required for a local business.
 * @property {string | string[]} [type] Schema.org type(s); defaults to `LocalBusiness`.
 * @property {string} [priceRange]
 * @property {GeoInput} [geo]
 * @property {OpeningHoursInput[]} [openingHours] Emitted as `openingHoursSpecification`.
 * @property {Array<string | JsonLdNode>} [areaServed]
 * @property {string[]} [availableLanguage]
 */

/** @typedef {OrganizationInput & LocalBusinessExtras} LocalBusinessInput */

/**
 * @typedef {object} BreadcrumbItemInput
 * @property {string} name
 * @property {string} path Path resolved against `origin`, or an absolute http(s) URL.
 */

/**
 * @typedef {object} FaqItemInput
 * @property {string} question
 * @property {string} answer
 */

/**
 * @typedef {object} WebSiteInput
 * @property {string} name
 * @property {string} url Absolute http(s) URL.
 * @property {string} [id] Node identifier emitted as `@id`.
 * @property {string | string[]} [alternateName]
 * @property {string} [description]
 * @property {string | string[]} [inLanguage]
 * @property {string} [publisherId] `@id` of the publishing organization node.
 */

/**
 * @param {string} _key
 * @param {unknown} value
 * @returns {unknown}
 */
function rejectNonFinite(_key, value) {
  if (typeof value === 'number' && !Number.isFinite(value)) {
    throw new TypeError(`JSON-LD numbers must be finite, got ${value}`);
  }
  return value;
}

/**
 * Serialize a JSON-LD document so it can be embedded verbatim inside
 * `<script type="application/ld+json">`. Escapes `<`, `>`, `&`, U+2028 and
 * U+2029; the result still parses back to the same value.
 *
 * Throws `TypeError` when the root is not an object or array, or when the value
 * holds a BigInt, a cycle, `NaN`, or an infinite number.
 * @param {object} value
 * @returns {string}
 */
export function serializeJsonLd(value) {
  if (value === null || typeof value !== 'object') {
    throw new TypeError('JSON-LD root must be an object or an array');
  }
  return JSON.stringify(value, rejectNonFinite).replace(
    /[<>&\u2028\u2029]/g,
    (ch) => JSON_LD_ESCAPES[/** @type {keyof typeof JSON_LD_ESCAPES} */ (ch)]
  );
}

/**
 * Render a complete `<script type="application/ld+json">` element.
 * @param {object} value
 * @returns {string}
 */
export function renderJsonLdScript(value) {
  return `<script type="application/ld+json">${serializeJsonLd(value)}</script>`;
}

/**
 * @param {unknown} value
 * @returns {boolean}
 */
function isEmpty(value) {
  return value === undefined || value === null || (Array.isArray(value) && value.length === 0);
}

/**
 * Drop properties that are undefined, null, or empty arrays.
 * @param {JsonLdNode} node
 * @returns {JsonLdNode}
 */
function compact(node) {
  return Object.fromEntries(Object.entries(node).filter(([, value]) => !isEmpty(value)));
}

/**
 * @param {JsonLdNode} node
 * @returns {JsonLdNode}
 */
function withContext(node) {
  return { '@context': SCHEMA_ORG, ...compact(node) };
}

/**
 * Apply `build` to `value` unless it is undefined or null.
 * @template T, R
 * @param {T | undefined | null} value
 * @param {(present: T) => R} build
 * @returns {R | undefined}
 */
function optional(value, build) {
  return value === undefined || value === null ? undefined : build(value);
}

/**
 * @param {PostalAddressInput} address
 * @param {string} label
 * @returns {JsonLdNode}
 */
function postalAddress(address, label) {
  const locality = requireText(address.addressLocality, `${label}: address.addressLocality`);
  const country = address.addressCountry;
  if (typeof country !== 'string' || !COUNTRY_CODE.test(country)) {
    throw new Error(`${label}: address.addressCountry must be a two-letter ISO 3166-1 code`);
  }
  return compact({
    '@type': 'PostalAddress',
    streetAddress: address.streetAddress,
    addressLocality: locality,
    addressRegion: address.addressRegion,
    postalCode: address.postalCode,
    addressCountry: country,
  });
}

/**
 * @param {unknown} value
 * @param {number} limit
 * @param {string} label
 * @returns {number}
 */
function requireCoordinate(value, limit, label) {
  if (typeof value !== 'number' || !(Math.abs(value) <= limit)) {
    throw new Error(`${label} must be a number between -${limit} and ${limit}`);
  }
  return value;
}

/**
 * @param {GeoInput} geo
 * @param {string} label
 * @returns {JsonLdNode}
 */
function geoCoordinates(geo, label) {
  return {
    '@type': 'GeoCoordinates',
    latitude: requireCoordinate(geo.latitude, 90, `${label}: geo.latitude`),
    longitude: requireCoordinate(geo.longitude, 180, `${label}: geo.longitude`),
  };
}

/**
 * @param {unknown} value
 * @param {string} label
 * @returns {string}
 */
function requireTimeOfDay(value, label) {
  if (typeof value !== 'string' || !TIME_OF_DAY.test(value)) {
    throw new Error(`${label} must be HH:MM or HH:MM:SS`);
  }
  return value;
}

/**
 * @param {OpeningHoursInput} spec
 * @param {string} label
 * @returns {JsonLdNode}
 */
function openingHoursSpecification(spec, label) {
  const days = requireNonEmptyArray(spec.dayOfWeek, `${label}.dayOfWeek`);
  for (const day of days) {
    if (!DAYS_OF_WEEK.has(day)) {
      throw new Error(`${label}.dayOfWeek has unknown day "${day}"`);
    }
  }
  return {
    '@type': 'OpeningHoursSpecification',
    dayOfWeek: [...days],
    opens: requireTimeOfDay(spec.opens, `${label}.opens`),
    closes: requireTimeOfDay(spec.closes, `${label}.closes`),
  };
}

/**
 * Fields shared by `Organization` and `LocalBusiness`.
 * @param {OrganizationInput} input
 * @param {string} label
 * @returns {JsonLdNode}
 */
function organizationFields(input, label) {
  return {
    '@id': input.id,
    name: requireText(input.name, `${label}: name`),
    alternateName: input.alternateName,
    url: requireHttpUrl(input.url, `${label}: url`),
    description: input.description,
    logo: optional(input.logo, (logo) => requireHttpUrl(logo, `${label}: logo`)),
    image: optional(input.image, (image) => requireHttpUrl(image, `${label}: image`)),
    email: input.email,
    telephone: input.telephone,
    address: optional(input.address, (address) => postalAddress(address, label)),
    sameAs: optional(input.sameAs, (urls) =>
      urls.map((url, index) => requireHttpUrl(url, `${label}: sameAs[${index}]`))
    ),
  };
}

/**
 * Build a schema.org `Organization` node. `name` and `url` are required.
 * @param {OrganizationInput} input
 * @returns {JsonLdNode}
 */
export function organization(input) {
  return withContext({ '@type': 'Organization', ...organizationFields(input, 'organization') });
}

/**
 * Build a schema.org `LocalBusiness` node (or a subtype via `type`).
 * Requires `name`, `url`, `telephone`, and an `address` with locality and
 * country code; validates the optional `geo` and `openingHours`.
 * @param {LocalBusinessInput} input
 * @returns {JsonLdNode}
 */
export function localBusiness(input) {
  const label = 'localBusiness';
  const telephone = requireText(input.telephone, `${label}: telephone`);
  if (!input.address) {
    throw new Error(`${label}: address is required`);
  }
  return withContext({
    '@type': input.type ?? 'LocalBusiness',
    ...organizationFields(input, label),
    telephone,
    priceRange: input.priceRange,
    geo: optional(input.geo, (geo) => geoCoordinates(geo, label)),
    openingHoursSpecification: optional(input.openingHours, (hours) =>
      hours.map((spec, index) => openingHoursSpecification(spec, `${label}: openingHours[${index}]`))
    ),
    areaServed: input.areaServed,
    availableLanguage: input.availableLanguage,
  });
}

/**
 * Build a schema.org `BreadcrumbList`; each item path is resolved against `origin`.
 * @param {{ origin?: string, items: BreadcrumbItemInput[] }} input
 * @returns {JsonLdNode}
 */
export function breadcrumbList({ origin, items }) {
  const label = 'breadcrumbList';
  requireNonEmptyArray(items, `${label}: items`);
  return withContext({
    '@type': 'BreadcrumbList',
    itemListElement: items.map((entry, index) => ({
      '@type': 'ListItem',
      position: index + 1,
      name: requireText(entry.name, `${label}: items[${index}].name`),
      item: resolveHttpUrl(entry.path, origin, `${label}: items[${index}].path`),
    })),
  });
}

/**
 * Build a schema.org `FAQPage` from question/answer pairs.
 * @param {{ items: FaqItemInput[], url?: string, inLanguage?: string }} input
 * @returns {JsonLdNode}
 */
export function faqPage({ items, url, inLanguage }) {
  const label = 'faqPage';
  requireNonEmptyArray(items, `${label}: items`);
  return withContext({
    '@type': 'FAQPage',
    url: optional(url, (pageUrl) => requireHttpUrl(pageUrl, `${label}: url`)),
    inLanguage,
    mainEntity: items.map((entry, index) => ({
      '@type': 'Question',
      name: requireText(entry.question, `${label}: items[${index}].question`),
      acceptedAnswer: {
        '@type': 'Answer',
        text: requireText(entry.answer, `${label}: items[${index}].answer`),
      },
    })),
  });
}

/**
 * Build a schema.org `WebSite` node. `name` and `url` are required.
 * @param {WebSiteInput} input
 * @returns {JsonLdNode}
 */
export function webSite(input) {
  const label = 'webSite';
  return withContext({
    '@type': 'WebSite',
    '@id': input.id,
    name: requireText(input.name, `${label}: name`),
    alternateName: input.alternateName,
    url: requireHttpUrl(input.url, `${label}: url`),
    description: input.description,
    inLanguage: input.inLanguage,
    publisher: optional(input.publisherId, (id) => ({ '@id': id })),
  });
}

/**
 * Combine nodes into one `{ "@context", "@graph" }` document, removing each
 * node's own `@context`. Input nodes are not mutated.
 * @param {JsonLdNode[]} nodes
 * @returns {{ '@context': string, '@graph': JsonLdNode[] }}
 */
export function jsonLdGraph(nodes) {
  requireNonEmptyArray(nodes, 'jsonLdGraph: nodes');
  return {
    '@context': SCHEMA_ORG,
    '@graph': nodes.map((node) => {
      const copy = { ...node };
      delete copy['@context'];
      return copy;
    }),
  };
}
