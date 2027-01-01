/// <reference types="vitest/globals" />
/**
 * i18n regression: the Portfolio Card (Epic 144 — Portfolio Performance
 * Analytics) must route every user-facing string through `t('portfolio.card.*')`
 * rather than shipping hardcoded English literals. On the pre-fix tree the
 * status badge ("Active"/"Inactive") and the stat labels ("Total Value",
 * "Total Equity", "Properties", "LTV Ratio", "Target Return") were hardcoded
 * English, so they rendered regardless of the active language. This test mounts
 * the card under the Slovak locale and asserts the Slovak copy renders and the
 * old English literals do not — failing on the pre-fix tree and passing once the
 * strings are keyed.
 */

import { render, screen } from '@testing-library/react';
import i18n from 'i18next';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import sk from '../../../../messages/sk.json';
import { PortfolioCard } from './PortfolioCard';

const baseProps = {
  id: 'pf-1',
  name: 'Core Investment Portfolio',
  totalValue: 2_500_000,
  totalEquity: 1_200_000,
  totalDebt: 1_300_000,
  propertyCount: 4,
  targetReturnPct: 8,
  currency: 'EUR',
  isActive: true,
};

describe('PortfolioCard i18n', () => {
  beforeAll(async () => {
    // The shared test i18n instance only ships the English bundle; add Slovak
    // so we can prove the copy actually follows the active language.
    i18n.addResourceBundle('sk', 'translation', sk, true, true);
    await i18n.changeLanguage('sk');
  });

  afterAll(async () => {
    await i18n.changeLanguage('en');
  });

  it('renders the Slovak status badge and stat labels, not the English literals', () => {
    render(<PortfolioCard {...baseProps} />);

    // Slovak copy from portfolio.card.*
    expect(screen.getByText('Aktívne')).toBeInTheDocument();
    expect(screen.getByText('Celková hodnota')).toBeInTheDocument();
    expect(screen.getByText('Celkový vlastný kapitál')).toBeInTheDocument();
    expect(screen.getByText('Nehnuteľnosti')).toBeInTheDocument();
    expect(screen.getByText('Pomer LTV')).toBeInTheDocument();
    expect(screen.getByText('Cieľový výnos')).toBeInTheDocument();

    // The pre-fix hardcoded English literals must be gone.
    expect(screen.queryByText('Active')).not.toBeInTheDocument();
    expect(screen.queryByText('Total Value')).not.toBeInTheDocument();
    expect(screen.queryByText('Total Equity')).not.toBeInTheDocument();
    expect(screen.queryByText('Properties')).not.toBeInTheDocument();
    expect(screen.queryByText('LTV Ratio')).not.toBeInTheDocument();
    expect(screen.queryByText('Target Return')).not.toBeInTheDocument();
  });

  it('renders the Slovak inactive badge', () => {
    render(<PortfolioCard {...baseProps} isActive={false} />);

    expect(screen.getByText('Neaktívne')).toBeInTheDocument();
    expect(screen.queryByText('Inactive')).not.toBeInTheDocument();
  });
});
