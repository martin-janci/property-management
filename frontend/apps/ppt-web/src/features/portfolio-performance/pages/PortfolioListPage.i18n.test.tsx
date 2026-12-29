/// <reference types="vitest/globals" />
/**
 * i18n regression: the Portfolio List page (Epic 144) must route every
 * user-facing string through `t('portfolio.list.*')` rather than shipping
 * hardcoded English literals. This test mounts the page under the Slovak
 * locale and asserts the Slovak copy renders (and the old English literals do
 * not). On the pre-fix tree — where the header, summary tiles, empty state and
 * error/loading copy were hardcoded English — the English strings render
 * regardless of the active language, so these assertions fail; once the strings
 * are keyed they pass.
 */

import { render, screen } from '@testing-library/react';
import i18n from 'i18next';
import type React from 'react';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import sk from '../../../../messages/sk.json';
import { PortfolioListPage } from './PortfolioListPage';

const h = vi.hoisted(() => ({
  usePortfolios: vi.fn(),
}));

vi.mock('@ppt/api-client', () => ({
  usePortfolios: () => h.usePortfolios(),
}));

function renderPage() {
  const Wrapper: React.FC = () => (
    <PortfolioListPage onSelectPortfolio={() => {}} onCreatePortfolio={() => {}} />
  );
  return render(<Wrapper />);
}

describe('PortfolioListPage i18n', () => {
  beforeAll(async () => {
    // The shared test i18n instance only ships the English bundle; add Slovak
    // so we can prove the copy actually follows the active language.
    i18n.addResourceBundle('sk', 'translation', sk, true, true);
    await i18n.changeLanguage('sk');
  });

  afterAll(async () => {
    await i18n.changeLanguage('en');
  });

  it('renders the Slovak header/subtitle, not the hardcoded English literals', () => {
    h.usePortfolios.mockReturnValue({ data: [], isLoading: false, isError: false });
    renderPage();

    expect(screen.getByRole('heading', { name: 'Investičné portfóliá' })).toBeInTheDocument();
    expect(
      screen.getByText('Spravujte a analyzujte svoje investičné portfóliá nehnuteľností')
    ).toBeInTheDocument();
    // The pre-fix hardcoded English copy must be gone.
    expect(screen.queryByText('Investment Portfolios')).not.toBeInTheDocument();
    expect(
      screen.queryByText('Manage and analyze your property investment portfolios')
    ).not.toBeInTheDocument();
  });

  it('renders the Slovak empty state', () => {
    h.usePortfolios.mockReturnValue({ data: [], isLoading: false, isError: false });
    renderPage();

    expect(screen.getByText('Žiadne portfóliá')).toBeInTheDocument();
    expect(
      screen.getByText('Začnite vytvorením svojho prvého investičného portfólia.')
    ).toBeInTheDocument();
    expect(screen.queryByText('No portfolios')).not.toBeInTheDocument();
  });

  it('renders the Slovak loading and error copy', () => {
    const { unmount } = (() => {
      h.usePortfolios.mockReturnValue({ data: undefined, isLoading: true, isError: false });
      return renderPage();
    })();
    expect(screen.getByText('Načítavajú sa portfóliá…')).toBeInTheDocument();
    expect(screen.queryByText('Loading portfolios…')).not.toBeInTheDocument();
    unmount();

    h.usePortfolios.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      error: new Error('boom'),
      refetch: vi.fn(),
    });
    renderPage();
    expect(screen.getByText('Nepodarilo sa načítať portfóliá')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Skúsiť znova' })).toBeInTheDocument();
    expect(screen.queryByText('Failed to load portfolios')).not.toBeInTheDocument();
  });
});
