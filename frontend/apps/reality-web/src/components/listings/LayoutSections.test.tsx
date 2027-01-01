import type { ListingDetail } from '@ppt/reality-api-client';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { ResolvedScreen } from '../../lib/layout';
import { LayoutSections } from './LayoutSections';
import type { ListingRegistry } from './sections/registry';

// next-intl is already mocked globally in src/test/setup.tsx (key-echo)

const dummyListing = { id: 'test-listing-1' } as ListingDetail;

const registry: ListingRegistry = {
  'alpha.v1': { component: () => <div>ALPHA</div>, required: true, supportedModes: [] },
  'beta.v1': {
    component: ({ mode }) => <div>BETA:{mode ?? 'none'}</div>,
    required: false,
    supportedModes: ['list', 'grid'],
  },
  'boom.v1': {
    component: () => {
      throw new Error('section crash');
    },
    required: false,
    supportedModes: [],
  },
};

function layoutOf(sections: ResolvedScreen['sections']): ResolvedScreen {
  return { screen: 'test/screen', version: 1, sections };
}

describe('LayoutSections', () => {
  it('renders sections in resolved order with mode passed through', () => {
    render(
      <LayoutSections
        registry={registry}
        layout={layoutOf([
          { type: 'beta.v1', mode: 'grid', presentation: 'visible' },
          { type: 'alpha.v1', presentation: 'visible' },
        ])}
        listing={dummyListing}
      />
    );
    const texts = screen.getAllByText(/ALPHA|BETA/).map((n) => n.textContent);
    expect(texts).toEqual(['BETA:grid', 'ALPHA']);
  });

  it('renders a placeholder for presentation=placeholder and no component output', () => {
    render(
      <LayoutSections
        registry={registry}
        layout={layoutOf([{ type: 'alpha.v1', presentation: 'placeholder' }])}
        listing={dummyListing}
      />
    );
    expect(screen.queryByText('ALPHA')).toBeNull();
    expect(screen.getByRole('status')).toHaveTextContent('placeholderTitle');
  });

  it('skips unknown section types entirely and warns once per type', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    render(
      <LayoutSections
        registry={registry}
        layout={layoutOf([
          { type: 'specter.v77', presentation: 'visible' },
          { type: 'specter.v77', presentation: 'visible' },
          { type: 'alpha.v1', presentation: 'visible' },
        ])}
        listing={dummyListing}
      />
    );
    expect(screen.getByText('ALPHA')).toBeInTheDocument();
    expect(warn.mock.calls.filter((c) => String(c[0]).includes('specter.v77'))).toHaveLength(1);
    warn.mockRestore();
  });

  it('renders repeated section types without a duplicate React key warning', () => {
    // A server-resolved layout may legitimately repeat a section type (the
    // resolver only drops non-renderable sections — it never dedups by type).
    // Keying the row by `section.type` alone collides, which makes React log
    // "Encountered two children with the same key" and breaks reconciliation.
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    render(
      <LayoutSections
        registry={registry}
        layout={layoutOf([
          { type: 'alpha.v1', presentation: 'visible' },
          { type: 'alpha.v1', presentation: 'visible' },
          { type: 'beta.v1', mode: 'grid', presentation: 'placeholder' },
          { type: 'beta.v1', mode: 'grid', presentation: 'placeholder' },
        ])}
        listing={dummyListing}
      />
    );
    // Both duplicate-type rows still render.
    expect(screen.getAllByText('ALPHA')).toHaveLength(2);
    // No React key-collision warning was emitted.
    const sameKeyWarnings = err.mock.calls.filter((c) => String(c[0]).includes('same key'));
    expect(sameKeyWarnings).toHaveLength(0);
    err.mockRestore();
  });

  it('isolates a crashing section: placeholder for it, siblings render', () => {
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    render(
      <LayoutSections
        registry={registry}
        layout={layoutOf([
          { type: 'boom.v1', presentation: 'visible' },
          { type: 'alpha.v1', presentation: 'visible' },
        ])}
        listing={dummyListing}
      />
    );
    expect(screen.getByText('ALPHA')).toBeInTheDocument();
    expect(screen.getByRole('status')).toBeInTheDocument();
    err.mockRestore();
  });

  it('surfaces a crashing section error instead of silently swallowing it', () => {
    // Regression guard: the SectionBoundary must not swallow the caught error.
    // It renders a <Placeholder /> fallback (intentional sibling isolation) AND
    // logs the underlying error so the failure is observable in logs. Matching
    // on the boundary's own prefix keeps this independent of React's internal
    // error-boundary logging.
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    render(
      <LayoutSections
        registry={registry}
        layout={layoutOf([{ type: 'boom.v1', presentation: 'visible' }])}
        listing={dummyListing}
      />
    );
    const boundaryLogs = err.mock.calls.filter((c) =>
      String(c[0]).includes('reality-web layout section boundary caught:')
    );
    expect(boundaryLogs).toHaveLength(1);
    // The actual Error object is forwarded, not discarded.
    expect(boundaryLogs[0][1]).toBeInstanceOf(Error);
    expect((boundaryLogs[0][1] as Error).message).toBe('section crash');
    err.mockRestore();
  });

  // -------------------------------------------------------------------------
  // data-layout-section tagging
  // -------------------------------------------------------------------------
  describe('data-layout-section tagging', () => {
    it('wraps every visible section in a div with data-layout-section={type}', () => {
      const { container } = render(
        <LayoutSections
          registry={registry}
          layout={layoutOf([
            { type: 'alpha.v1', presentation: 'visible' },
            { type: 'beta.v1', mode: 'grid', presentation: 'visible' },
          ])}
          listing={dummyListing}
        />
      );
      expect(container.querySelector('[data-layout-section="alpha.v1"]')).toBeInTheDocument();
      expect(container.querySelector('[data-layout-section="beta.v1"]')).toBeInTheDocument();
    });

    it('wraps placeholder presentation rows in a div with data-layout-section={type}', () => {
      const { container } = render(
        <LayoutSections
          registry={registry}
          layout={layoutOf([{ type: 'alpha.v1', presentation: 'placeholder' }])}
          listing={dummyListing}
        />
      );
      expect(container.querySelector('[data-layout-section="alpha.v1"]')).toBeInTheDocument();
    });
  });

  // -------------------------------------------------------------------------
  // onSectionClick prop
  // -------------------------------------------------------------------------
  describe('onSectionClick prop', () => {
    it('fires onSectionClick with the section type when clicking inside a section', async () => {
      const onSectionClick = vi.fn();
      const user = userEvent.setup();
      render(
        <LayoutSections
          registry={registry}
          layout={layoutOf([
            { type: 'alpha.v1', presentation: 'visible' },
            { type: 'beta.v1', mode: 'grid', presentation: 'visible' },
          ])}
          listing={dummyListing}
          onSectionClick={onSectionClick}
        />
      );
      await user.click(screen.getByText('ALPHA'));
      expect(onSectionClick).toHaveBeenCalledWith('alpha.v1');
    });

    it('prevents default and stops propagation when onSectionClick is set', async () => {
      const onSectionClick = vi.fn();
      const outerClick = vi.fn();
      const user = userEvent.setup();
      const { container } = render(
        <div onClick={outerClick}>
          <LayoutSections
            registry={registry}
            layout={layoutOf([{ type: 'alpha.v1', presentation: 'visible' }])}
            listing={dummyListing}
            onSectionClick={onSectionClick}
          />
        </div>
      );
      const wrapper = container.querySelector('[data-layout-section="alpha.v1"]');
      await user.click(wrapper!);
      expect(onSectionClick).toHaveBeenCalledWith('alpha.v1');
      // stopPropagation prevents the outer click handler from firing
      expect(outerClick).not.toHaveBeenCalled();
    });

    it('passes clicks through normally when onSectionClick is not set', async () => {
      const outerClick = vi.fn();
      const user = userEvent.setup();
      const { container } = render(
        <div onClick={outerClick}>
          <LayoutSections
            registry={registry}
            layout={layoutOf([{ type: 'alpha.v1', presentation: 'visible' }])}
            listing={dummyListing}
          />
        </div>
      );
      const wrapper = container.querySelector('[data-layout-section="alpha.v1"]');
      await user.click(wrapper!);
      expect(outerClick).toHaveBeenCalled();
    });
  });
});
