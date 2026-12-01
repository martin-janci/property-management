/**
 * LoginScreen — two-factor login step.
 *
 * The api-server answers a correct password for an MFA-enrolled account with
 * `{ mfaRequired: true }` and empty tokens. The app used to treat that as a
 * failed login ("Login failed"), so users with 2FA could not sign in on
 * mobile. The screen must ask for the code and retry with it.
 */

import { fireEvent, render, waitFor } from '@testing-library/react-native';
import { Alert } from 'react-native';
import { LoginScreen } from './LoginScreen';

const mockLogin = jest.fn();
jest.mock('../../contexts/AuthContext', () => ({
  useAuth: () => ({
    login: mockLogin,
    authenticateWithBiometric: jest.fn(),
    biometricAvailable: false,
    biometricEnabled: false,
    isLoading: false,
  }),
}));

describe('LoginScreen — MFA step', () => {
  beforeEach(() => {
    jest.clearAllMocks();
    jest.spyOn(Alert, 'alert').mockImplementation(() => {});
  });

  async function submitPassword() {
    const screen = await render(<LoginScreen />);
    await fireEvent.changeText(
      screen.getByPlaceholderText('auth.emailPlaceholder'),
      'ada@example.com'
    );
    await fireEvent.changeText(
      screen.getByPlaceholderText('auth.passwordPlaceholder'),
      'Secret123'
    );
    await fireEvent.press(screen.getByText('auth.signIn'));
    return screen;
  }

  it('asks for the code and retries login with it', async () => {
    mockLogin.mockResolvedValueOnce({ mfaRequired: true }).mockResolvedValueOnce({
      mfaRequired: false,
    });
    const screen = await submitPassword();

    await waitFor(() => expect(screen.getByText('auth.mfa.title')).toBeTruthy());
    expect(mockLogin).toHaveBeenCalledWith('ada@example.com', 'Secret123');
    expect(Alert.alert).not.toHaveBeenCalled();

    await fireEvent.changeText(screen.getByDisplayValue(''), '123456');
    await fireEvent.press(screen.getByText('auth.mfa.verify'));

    await waitFor(() =>
      expect(mockLogin).toHaveBeenLastCalledWith('ada@example.com', 'Secret123', '123456')
    );
  });

  it('shows the server error for a wrong code and stays on the code step', async () => {
    mockLogin
      .mockResolvedValueOnce({ mfaRequired: true })
      .mockRejectedValueOnce(new Error('Invalid verification code'));
    const screen = await submitPassword();

    await waitFor(() => expect(screen.getByText('auth.mfa.title')).toBeTruthy());
    await fireEvent.changeText(screen.getByDisplayValue(''), '000000');
    await fireEvent.press(screen.getByText('auth.mfa.verify'));

    await waitFor(() => expect(screen.getByText('Invalid verification code')).toBeTruthy());
    expect(screen.getByText('auth.mfa.title')).toBeTruthy();
  });

  it('requires a code before retrying', async () => {
    mockLogin.mockResolvedValueOnce({ mfaRequired: true });
    const screen = await submitPassword();

    await waitFor(() => expect(screen.getByText('auth.mfa.verify')).toBeTruthy());
    await fireEvent.press(screen.getByText('auth.mfa.verify'));

    await waitFor(() => expect(screen.getByText('auth.mfa.codeRequired')).toBeTruthy());
    expect(mockLogin).toHaveBeenCalledTimes(1);
  });
});
