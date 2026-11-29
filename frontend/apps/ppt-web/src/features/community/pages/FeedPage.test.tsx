/// <reference types="vitest/globals" />
/**
 * FeedPage — wired to the real Community client over a mocked `fetch`.
 */

import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BUILDING_ID,
  ME,
  mockApi,
  rawGroupWithMembership,
  rawPost,
  renderPage,
  unitsRoute,
} from '../test/communityTestUtils';
import { FeedPage } from './FeedPage';

const h = vi.hoisted(() => ({
  showToast: vi.fn(),
  user: { id: 'user-me', role: 'owner' } as { id: string; role?: string },
}));

vi.mock('../../../contexts', () => ({ useAuth: () => ({ user: h.user }) }));
vi.mock('../../../components', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../../components')>()),
  useToast: () => ({ showToast: h.showToast }),
}));

const groupsPath = `/api/v1/community/buildings/${BUILDING_ID}/groups`;

beforeEach(() => {
  h.showToast.mockReset();
  h.user = { id: ME, role: 'owner' };
});
afterEach(() => vi.unstubAllGlobals());

describe('FeedPage', () => {
  it('shows posts from the groups the user belongs to, and only fetches those', async () => {
    const api = mockApi([
      unitsRoute,
      {
        method: 'GET',
        path: groupsPath,
        reply: {
          body: [
            rawGroupWithMembership({ id: 'g-1', name: 'Gardeners' }, { is_member: true }),
            rawGroupWithMembership({ id: 'g-2', name: 'Chess' }),
          ],
        },
      },
      { method: 'GET', path: '/api/v1/community/groups/g-1/posts', reply: { body: [rawPost()] } },
    ]);

    renderPage(<FeedPage />, '/community', '/community');

    expect(await screen.findByText('Tomatoes are ripe!')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Gardeners' })).toBeInTheDocument();
    expect(api.find('GET', '/api/v1/community/groups/g-1/posts')[0].search).toBe('?limit=20');
    expect(api.find('GET', '/api/v1/community/groups/g-2/posts')).toHaveLength(0);
  });

  it('publishes a post to the chosen group and likes a post', async () => {
    const user = userEvent.setup();
    const api = mockApi([
      unitsRoute,
      {
        method: 'GET',
        path: groupsPath,
        reply: { body: [rawGroupWithMembership({ id: 'g-1' }, { is_member: true })] },
      },
      { method: 'GET', path: '/api/v1/community/groups/g-1/posts', reply: { body: [rawPost()] } },
      {
        method: 'POST',
        path: '/api/v1/community/groups/g-1/posts',
        reply: { status: 201, body: rawPost({ id: 'p-2', content: 'Hello neighbours' }) },
      },
      { method: 'POST', path: '/api/v1/community/posts/p-1/reactions', reply: { status: 200 } },
    ]);

    renderPage(<FeedPage />, '/community', '/community');
    await screen.findByText('Tomatoes are ripe!');

    await user.type(screen.getByLabelText("What's on your mind?"), 'Hello neighbours');
    await user.click(screen.getByRole('button', { name: 'Post' }));

    await waitFor(() =>
      expect(api.find('POST', '/api/v1/community/groups/g-1/posts')[0]?.body).toEqual({
        content: 'Hello neighbours',
        post_type: 'text',
      })
    );
    await waitFor(() =>
      expect(h.showToast).toHaveBeenCalledWith(expect.objectContaining({ type: 'success' }))
    );

    await user.click(screen.getByRole('button', { name: 'Like' }));
    await waitFor(() =>
      expect(api.find('POST', '/api/v1/community/posts/p-1/reactions')[0]?.body).toEqual({
        reaction_type: 'like',
      })
    );
  });

  it('reflects the newly created post in the feed after publishing', async () => {
    // Guards the end-to-end create path: submit -> POST -> cache invalidation
    // -> feed refetch -> the new post is rendered. A stateful mock serves the
    // created post only once it has been POSTed, so the post can appear in the
    // feed only if the create actually persists AND the feed truly refreshes.
    // (Regression guard for the "community feed create is a no-op" finding.)
    const user = userEvent.setup();
    const posts = [rawPost()];
    mockApi([
      unitsRoute,
      {
        method: 'GET',
        path: groupsPath,
        reply: { body: [rawGroupWithMembership({ id: 'g-1' }, { is_member: true })] },
      },
      {
        method: 'GET',
        path: '/api/v1/community/groups/g-1/posts',
        reply: () => ({ body: posts }),
      },
      {
        method: 'POST',
        path: '/api/v1/community/groups/g-1/posts',
        reply: () => {
          const created = rawPost({
            id: 'p-2',
            content: 'Hello neighbours',
            created_at: '2026-11-05T10:00:00Z',
          });
          posts.unshift(created);
          return { status: 201, body: created };
        },
      },
    ]);

    renderPage(<FeedPage />, '/community', '/community');
    await screen.findByText('Tomatoes are ripe!');
    // The created post is not in the initial feed response.
    expect(screen.queryByText('Hello neighbours')).not.toBeInTheDocument();

    await user.type(screen.getByLabelText("What's on your mind?"), 'Hello neighbours');
    await user.click(screen.getByRole('button', { name: 'Post' }));

    await waitFor(() => expect(screen.getByText('Hello neighbours')).toBeInTheDocument());
  });

  it('narrows the merged feed to one group via the "Show" picker', async () => {
    // Characterises the group picker (rendered only for members of >1 group):
    // it filters the already-merged feed client-side, so a reviewer's "the
    // filter is wired but does nothing" claim would fail here.
    const user = userEvent.setup();
    mockApi([
      unitsRoute,
      {
        method: 'GET',
        path: groupsPath,
        reply: {
          body: [
            rawGroupWithMembership({ id: 'g-1', name: 'Gardeners' }, { is_member: true }),
            rawGroupWithMembership({ id: 'g-2', name: 'Chess' }, { is_member: true }),
          ],
        },
      },
      {
        method: 'GET',
        path: '/api/v1/community/groups/g-1/posts',
        reply: { body: [rawPost({ id: 'p-1', content: 'Tomatoes are ripe!' })] },
      },
      {
        method: 'GET',
        path: '/api/v1/community/groups/g-2/posts',
        reply: { body: [rawPost({ id: 'p-2', group_id: 'g-2', content: 'Checkmate tonight' })] },
      },
    ]);

    renderPage(<FeedPage />, '/community', '/community');
    expect(await screen.findByText('Tomatoes are ripe!')).toBeInTheDocument();
    expect(await screen.findByText('Checkmate tonight')).toBeInTheDocument();

    await user.selectOptions(screen.getByLabelText('Show'), 'g-1');
    expect(screen.getByText('Tomatoes are ripe!')).toBeInTheDocument();
    expect(screen.queryByText('Checkmate tonight')).not.toBeInTheDocument();
  });

  it('invites the user to join a group when they belong to none', async () => {
    mockApi([
      unitsRoute,
      { method: 'GET', path: groupsPath, reply: { body: [rawGroupWithMembership()] } },
    ]);
    renderPage(<FeedPage />, '/community', '/community');
    expect(await screen.findByText('Your feed is empty')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Browse groups' }));
    expect(screen.getByTestId('location')).toHaveTextContent(
      `/community/groups?building=${BUILDING_ID}`
    );
  });

  it('shows an error with retry when the groups request fails', async () => {
    mockApi([
      unitsRoute,
      { method: 'GET', path: groupsPath, reply: { status: 500, body: { code: 'DATABASE_ERROR' } } },
    ]);
    renderPage(<FeedPage />, '/community', '/community');
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not load the data');
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('explains the missing building when the user has none', async () => {
    mockApi([{ method: 'GET', path: '/api/v1/users/me/units', reply: { body: [] } }]);
    renderPage(<FeedPage />, '/community', '/community');
    expect(await screen.findByText('No building available')).toBeInTheDocument();
  });
});
