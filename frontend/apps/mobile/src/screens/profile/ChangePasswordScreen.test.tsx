/**
 * ChangePasswordScreen — the profile "Change password" row was never shown
 * because App.tsx passed no handler. These tests pin the request the new
 * screen sends and its client-side checks.
 */

import { fireEvent, render, waitFor } from '@testing-library/react-native';
import { ChangePasswordScreen, isStrongPassword } from './ChangePasswordScreen';

const mockApiRequest = jest.fn();
jest.mock('../../hooks/useApi', () => ({
  apiRequest: (...args: unknown[]) => mockApiRequest(...args),
}));

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async (key: string) => (key === 'ppt_refresh_token' ? 'rt-1' : null)),
}));

async function fill(screen: Awaited<ReturnType<typeof render>>, values: string[]) {
  const ids = ['current', 'new', 'confirm'];
  for (let i = 0; i < values.length; i++) {
    await fireEvent.changeText(screen.getByTestId(`change-password-${ids[i]}`), values[i]);
  }
}

describe('ChangePasswordScreen', () => {
  beforeEach(() => jest.clearAllMocks());

  it('posts current + new password and keeps this device signed in', async () => {
    mockApiRequest.mockResolvedValueOnce({ message: 'ok' });
    const screen = await render(<ChangePasswordScreen />);
    await fill(screen, ['OldPass1', 'NewPass22', 'NewPass22']);
    await fireEvent.press(screen.getByText('auth.changePasswordForm.submit'));

    await waitFor(() => expect(mockApiRequest).toHaveBeenCalledTimes(1));
    const [path, init, options] = mockApiRequest.mock.calls[0];
    expect(path).toBe('/api/v1/auth/password/change');
    expect(init).toEqual({
      method: 'POST',
      body: { currentPassword: 'OldPass1', newPassword: 'NewPass22' },
    });
    // Resolved per attempt so a 401-refresh retry sends the rotated token.
    await expect(options.resolveHeaders()).resolves.toEqual({ 'X-Refresh-Token': 'rt-1' });
    await waitFor(() => expect(screen.getByText('auth.changePasswordForm.success')).toBeTruthy());
  });

  it('does not send when the confirmation differs', async () => {
    const screen = await render(<ChangePasswordScreen />);
    await fill(screen, ['OldPass1', 'NewPass22', 'NewPass23']);
    await fireEvent.press(screen.getByText('auth.changePasswordForm.submit'));

    expect(screen.getByText('auth.changePasswordForm.mismatch')).toBeTruthy();
    expect(mockApiRequest).not.toHaveBeenCalled();
  });

  it('shows the server error', async () => {
    mockApiRequest.mockRejectedValueOnce(new Error('Current password is incorrect'));
    const screen = await render(<ChangePasswordScreen />);
    await fill(screen, ['Wrong1234', 'NewPass22', 'NewPass22']);
    await fireEvent.press(screen.getByText('auth.changePasswordForm.submit'));

    await waitFor(() => expect(screen.getByText('Current password is incorrect')).toBeTruthy());
  });

  it('mirrors the server password rule', () => {
    expect(isStrongPassword('NewPass22')).toBe(true);
    expect(isStrongPassword('short1A')).toBe(false);
    expect(isStrongPassword('nouppercase1')).toBe(false);
    expect(isStrongPassword('NoDigitsHere')).toBe(false);
  });

  it('accepts non-ASCII passwords the server accepts', () => {
    expect(isStrongPassword('Červená12')).toBe(true); // uppercase Č
    expect(isStrongPassword('žltý1Ľ')).toBe(true); // 6 chars but 9 UTF-8 bytes
    expect(isStrongPassword('ščťž١')).toBe(false); // Arabic-Indic digit, no uppercase
  });
});
