// Structural data for the for-agents landing page. All human-readable copy
// lives in the next-intl catalog (`pages.forAgents.*`) so every supported
// locale (sk/cs/de/en/pl/hu) renders translated text — see for-agents/page.tsx
// and src/i18n/for-agents-messages.test.ts. This file only carries the stable,
// locale-independent skeleton: ids, icons, numeric prices and layout flags.

export interface Feature {
  id: string;
  icon: string;
  /** `pages.forAgents.*` key for the card title. */
  titleKey: string;
  /** `pages.forAgents.*` key for the card description. */
  descKey: string;
}

export interface PricingPlan {
  id: string;
  price: number;
  currency: string;
  /** `pages.forAgents.*` key for the plan name. */
  nameKey: string;
  /** `pages.forAgents.*` key resolving to a string[] of plan features. */
  featuresKey: string;
  highlighted?: boolean;
}

export const FEATURES: Feature[] = [
  { id: 'listings', icon: '📋', titleKey: 'featureListingsTitle', descKey: 'featureListingsDesc' },
  { id: 'leads', icon: '📨', titleKey: 'featureLeadsTitle', descKey: 'featureLeadsDesc' },
  {
    id: 'analytics',
    icon: '📊',
    titleKey: 'featureAnalyticsTitle',
    descKey: 'featureAnalyticsDesc',
  },
  { id: 'crm', icon: '🤝', titleKey: 'featureCrmTitle', descKey: 'featureCrmDesc' },
  { id: 'brand', icon: '🎨', titleKey: 'featureBrandTitle', descKey: 'featureBrandDesc' },
  { id: 'team', icon: '👥', titleKey: 'featureTeamTitle', descKey: 'featureTeamDesc' },
];

export const PRICING: PricingPlan[] = [
  {
    id: 'starter',
    price: 29,
    currency: '€',
    nameKey: 'planStarterName',
    featuresKey: 'planStarterFeatures',
  },
  {
    id: 'pro',
    price: 79,
    currency: '€',
    highlighted: true,
    nameKey: 'planProName',
    featuresKey: 'planProFeatures',
  },
  {
    id: 'agency',
    price: 199,
    currency: '€',
    nameKey: 'planAgencyName',
    featuresKey: 'planAgencyFeatures',
  },
];
