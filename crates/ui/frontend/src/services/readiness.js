// "Be ready" checklist on the Overview page: the content and settings an
// offline/off-grid Fyr box should have before the network goes away. Each
// item links to where an admin fixes it (Content Manager folder or Settings).
// Order is priority: the first three are the essentials.

const ITEMS = [
  { id: 'map', countKey: 'maps', to: '/content?category=maps' },
  { id: 'reference', countKey: 'books', to: '/content?category=books' },
  { id: 'location', to: '/settings' },
  { id: 'poi', countKey: 'poi', to: '/content?category=poi', optional: true },
  { id: 'assistant', countKey: 'models', to: '/content?category=models', optional: true }
]

/**
 * @param {Record<string, number>|null|undefined} contentCount `/api/status` content_count
 * @param {boolean} hasLocation whether a location is saved
 * @returns {{id: string, to: string, optional: boolean, done: boolean}[]}
 */
export const buildReadinessChecklist = (contentCount, hasLocation) => ITEMS.map((item) => ({
  id: item.id,
  to: item.to,
  optional: Boolean(item.optional),
  done: item.countKey ? Number(contentCount?.[item.countKey] || 0) > 0 : Boolean(hasLocation)
}))
