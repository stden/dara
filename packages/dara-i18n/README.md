# dara-i18n

Zero-dependency Node 22+ ESM multilingual locale helpers, a Svelte-compatible reactive locale store, and a locale completeness auditor.

## Example

```js
import { createLocaleStore } from 'dara-i18n';

const locale = createLocaleStore(['en', 'ru', 'et', 'fi'], 'en-US');
locale.set('et-EE');
const label = locale.pick({ en: 'Pricing', et: 'Hinnad' });
```
