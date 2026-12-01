/**
 * ChangePasswordScreen (UC-14.6).
 *
 * Signed-in password change via `POST /api/v1/auth/password/change`
 * (`{ currentPassword, newPassword }`). The server revokes every other
 * session on success; the stored refresh token is sent as `X-Refresh-Token`
 * so this device's own session is the one that survives.
 *
 * ProfileScreen already had a "Change password" row, but App.tsx never passed
 * it a handler, so the row was never shown.
 */

import * as SecureStore from 'expo-secure-store';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  KeyboardAvoidingView,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';
import { apiRequest } from '../../hooks/useApi';
import { colors } from '../shared/screenStyles';

const REFRESH_TOKEN_KEY = 'ppt_refresh_token';

interface ChangePasswordScreenProps {
  onDonePress?: () => void;
}

/** UTF-8 byte length, which is what the server's `password.len()` counts. */
function utf8Length(value: string): number {
  let bytes = 0;
  for (const ch of value) {
    const cp = ch.codePointAt(0) ?? 0;
    bytes += cp < 0x80 ? 1 : cp < 0x800 ? 2 : cp < 0x10000 ? 3 : 4;
  }
  return bytes;
}

/**
 * Mirrors `AuthService::validate_password`: at least 8 UTF-8 bytes, one
 * uppercase letter and one numeric character, both Unicode-aware (so
 * `Červená12` passes, as it does on the server).
 */
export function isStrongPassword(value: string): boolean {
  return utf8Length(value) >= 8 && /\p{Uppercase}/u.test(value) && /\p{N}/u.test(value);
}

export function ChangePasswordScreen({ onDonePress }: ChangePasswordScreenProps) {
  const { t } = useTranslation();
  const [currentPassword, setCurrentPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [error, setError] = useState<string>();
  const [saving, setSaving] = useState(false);
  const [done, setDone] = useState(false);

  const handleSubmit = async () => {
    if (!currentPassword || !newPassword) {
      setError(t('auth.changePasswordForm.required', 'Fill in all fields.'));
      return;
    }
    if (!isStrongPassword(newPassword)) {
      setError(
        t(
          'auth.changePasswordForm.weak',
          'Use at least 8 characters with an uppercase letter and a number.'
        )
      );
      return;
    }
    if (newPassword !== confirmPassword) {
      setError(t('auth.changePasswordForm.mismatch', 'The new passwords do not match.'));
      return;
    }
    if (newPassword === currentPassword) {
      setError(
        t(
          'auth.changePasswordForm.sameAsCurrent',
          'Choose a password different from the current one.'
        )
      );
      return;
    }

    setError(undefined);
    setSaving(true);
    try {
      await apiRequest(
        '/api/v1/auth/password/change',
        { method: 'POST', body: { currentPassword, newPassword } },
        {
          // Read per attempt: if the access token had expired, apiRequest
          // refreshes (rotating the refresh token) and retries, and the retry
          // must name the NEW session or the server revokes it too.
          resolveHeaders: async (): Promise<Record<string, string>> => {
            const refreshToken = await SecureStore.getItemAsync(REFRESH_TOKEN_KEY);
            return refreshToken ? { 'X-Refresh-Token': refreshToken } : {};
          },
        }
      );
      setCurrentPassword('');
      setNewPassword('');
      setConfirmPassword('');
      setDone(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : t('common.error', 'Error'));
    } finally {
      setSaving(false);
    }
  };

  return (
    <KeyboardAvoidingView
      style={styles.container}
      behavior={Platform.OS === 'ios' ? 'padding' : 'height'}
    >
      <ScrollView contentContainerStyle={styles.content} keyboardShouldPersistTaps="handled">
        <Text style={styles.title}>{t('auth.changePassword', 'Change password')}</Text>

        {done ? (
          <View style={styles.form}>
            <Text style={styles.successText}>
              {t(
                'auth.changePasswordForm.success',
                'Password changed. Other devices have been signed out.'
              )}
            </Text>
            {onDonePress && (
              <Pressable style={styles.primaryButton} onPress={onDonePress}>
                <Text style={styles.primaryButtonText}>{t('common.done', 'Done')}</Text>
              </Pressable>
            )}
          </View>
        ) : (
          <View style={styles.form}>
            <View style={styles.inputGroup}>
              <Text style={styles.label}>
                {t('auth.changePasswordForm.current', 'Current password')}
              </Text>
              <TextInput
                style={styles.input}
                testID="change-password-current"
                value={currentPassword}
                onChangeText={setCurrentPassword}
                secureTextEntry
                autoComplete="password"
                editable={!saving}
              />
            </View>
            <View style={styles.inputGroup}>
              <Text style={styles.label}>{t('auth.changePasswordForm.new', 'New password')}</Text>
              <TextInput
                style={styles.input}
                testID="change-password-new"
                value={newPassword}
                onChangeText={setNewPassword}
                secureTextEntry
                autoComplete="password-new"
                editable={!saving}
              />
            </View>
            <View style={styles.inputGroup}>
              <Text style={styles.label}>
                {t('auth.changePasswordForm.confirm', 'Confirm new password')}
              </Text>
              <TextInput
                style={styles.input}
                testID="change-password-confirm"
                value={confirmPassword}
                onChangeText={setConfirmPassword}
                secureTextEntry
                autoComplete="password-new"
                editable={!saving}
              />
            </View>
            {error && <Text style={styles.errorText}>{error}</Text>}
            <Pressable
              style={[styles.primaryButton, saving && styles.buttonDisabled]}
              onPress={() => void handleSubmit()}
              disabled={saving}
            >
              <Text style={styles.primaryButtonText}>
                {t('auth.changePasswordForm.submit', 'Change password')}
              </Text>
            </Pressable>
          </View>
        )}
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, backgroundColor: colors.background },
  content: { flexGrow: 1, padding: 24, justifyContent: 'center' },
  title: {
    fontSize: 24,
    fontWeight: '600',
    color: colors.text,
    marginBottom: 24,
    textAlign: 'center',
  },
  form: { gap: 16 },
  inputGroup: { gap: 6 },
  label: { fontSize: 14, fontWeight: '500', color: colors.textSecondary },
  input: {
    backgroundColor: colors.surface,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: colors.borderStrong,
    padding: 12,
    fontSize: 16,
  },
  errorText: { color: colors.danger, fontSize: 13, textAlign: 'center' },
  primaryButton: {
    backgroundColor: colors.accent,
    borderRadius: 8,
    padding: 16,
    alignItems: 'center',
  },
  buttonDisabled: { opacity: 0.6 },
  primaryButtonText: { color: colors.surface, fontSize: 16, fontWeight: '600' },
  successText: {
    color: colors.successDark,
    fontSize: 16,
    backgroundColor: colors.successBg,
    paddingVertical: 12,
    paddingHorizontal: 16,
    borderRadius: 8,
    textAlign: 'center',
  },
});
