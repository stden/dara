# dara-seo-schema

Zero-dependency Node 22+ ESM builders for script-safe Schema.org JSON-LD (`Organization`, `LocalBusiness`, `Event`, `FAQPage`, `Service`, `OfferCatalog`, `BreadcrumbList`), canonical URL normalization, and `hreflang` link sets.

## Example

```js
import { eventSchema, serializeJsonLd } from 'dara-seo-schema';

const jsonLd = serializeJsonLd(
	eventSchema({
		name: 'Acme Engineering Meetup',
		description: 'Practical talks on web reliability.',
		url: 'https://example.test/events/meetup',
		startDate: '2026-12-20T18:00:00Z',
		locationName: 'Main Hall',
		performerName: 'Ada Lovelace'
	})
);
```
