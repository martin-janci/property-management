/**
 * PhotoGallery — out-of-bounds selectedIndex guard (#code-review reality-web
 * agent: PhotoGallery never resets selectedIndex when the `photos` prop
 * changes).
 *
 * Before the fix, `selectedIndex` (advanced by the thumbnail buttons and the
 * lightbox arrows) was never clamped or reset when the `photos` prop changed.
 * Re-rendering the same mounted instance with a SHORTER `photos` array while
 * `selectedIndex` pointed past its new end left `photos[selectedIndex]`
 * `undefined`, so the very next `mainPhoto.url` / `photos[selectedIndex].url`
 * dereference threw `TypeError: Cannot read properties of undefined` and
 * crashed the whole client subtree of the listing-detail page.
 *
 * The regression guard below renders the REAL PhotoGallery, advances
 * `selectedIndex` to 4 via the 5th thumbnail, then re-renders the same instance
 * with a 2-photo array. On `dev` the re-render throws inside render (test
 * fails); with the clamp/reset fix it renders the clamped photo and settles the
 * counter back to "1 / 2".
 *
 * next-intl is mocked globally by src/test/setup.tsx (`t(key) => key`), so the
 * assertions pin behaviour (the counter numbers), not any one locale's copy.
 */
/// <reference types="vitest/globals" />

import type { ListingPhoto } from '@ppt/reality-api-client';
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { PhotoGallery } from './PhotoGallery';

function makePhotos(n: number): ListingPhoto[] {
  return Array.from({ length: n }, (_, i) => ({
    id: `photo-${i}`,
    url: `https://example.com/photo-${i}.jpg`,
    thumbnailUrl: `https://example.com/thumb-${i}.jpg`,
    caption: `Caption ${i}`,
    isPrimary: i === 0,
    order: i,
  }));
}

describe('PhotoGallery', () => {
  it('renders the selected photo counter', () => {
    render(<PhotoGallery photos={makePhotos(12)} title="Test listing" />);
    expect(screen.getByText('1 / 12')).toBeInTheDocument();
  });

  it('advances the selected index when a thumbnail is clicked', () => {
    render(<PhotoGallery photos={makePhotos(12)} title="Test listing" />);
    // Thumbnails (slice 0..5) share the mocked 'viewPhoto' label; the 5th
    // selects index 4.
    const thumbnails = screen.getAllByRole('button', { name: 'viewPhoto' });
    fireEvent.click(thumbnails[4]);
    expect(screen.getByText('5 / 12')).toBeInTheDocument();
  });

  it('does not crash and resets the index when photos shrink below selectedIndex', () => {
    const { rerender } = render(<PhotoGallery photos={makePhotos(12)} title="Test listing" />);

    // Advance selectedIndex to 4 (past the end of the shorter array below).
    const thumbnails = screen.getAllByRole('button', { name: 'viewPhoto' });
    fireEvent.click(thumbnails[4]);
    expect(screen.getByText('5 / 12')).toBeInTheDocument();

    // Re-render the SAME instance with a 2-photo array. Pre-fix this throws on
    // the out-of-bounds `photos[4].url` dereference.
    expect(() =>
      rerender(<PhotoGallery photos={makePhotos(2)} title="Test listing" />)
    ).not.toThrow();

    // The stale index is reset, so the counter settles back to the first photo.
    expect(screen.getByText('1 / 2')).toBeInTheDocument();
  });
});
