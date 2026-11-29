/// <reference types="vitest/globals" />
/**
 * Regression test for the PortfolioCard "dead click" affordance.
 *
 * `onClick` is an optional prop, but before the fix the card unconditionally
 * rendered `cursor-pointer hover:shadow-lg` and attached `onClick={onClick}`.
 * When no handler was supplied the card looked clickable (pointer cursor +
 * hover lift) yet did nothing — a misleading affordance / dead click. This
 * matches the sibling `PropertyCard`, which already gates those classes behind
 * `interactive = typeof onClick === 'function'`.
 */

import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { PortfolioCard } from './PortfolioCard';

const baseProps = {
  id: 'pf-1',
  name: 'Core Investment Portfolio',
  totalValue: 2_500_000,
  totalEquity: 1_200_000,
  totalDebt: 1_300_000,
  propertyCount: 4,
  currency: 'EUR',
  isActive: true,
};

describe('PortfolioCard interactive affordance', () => {
  it('does NOT advertise a clickable affordance when no onClick is provided', () => {
    const { container } = render(<PortfolioCard {...baseProps} />);
    const card = container.firstChild as HTMLElement;

    // Before the fix this failed: the card always carried cursor-pointer /
    // hover:shadow-lg even though clicking it did nothing.
    expect(card.className).not.toContain('cursor-pointer');
    expect(card.className).not.toContain('hover:shadow-lg');
  });

  it('advertises and fires a clickable affordance when onClick is provided', async () => {
    const onClick = vi.fn();
    const { container } = render(<PortfolioCard {...baseProps} onClick={onClick} />);
    const card = container.firstChild as HTMLElement;

    expect(card.className).toContain('cursor-pointer');
    expect(card.className).toContain('hover:shadow-lg');

    await userEvent.click(screen.getByText('Core Investment Portfolio'));
    expect(onClick).toHaveBeenCalledTimes(1);
  });
});
