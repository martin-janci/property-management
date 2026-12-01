/**
 * TwoFactorScreen (UC-14.10).
 *
 * Manages TOTP two-factor authentication against the api-server MFA routes
 * (`/api/v1/auth/mfa/*`, all camelCase):
 *
 * - `GET  /status`  → `{ enabled, enabledAt, backupCodesRemaining }`
 * - `POST /setup`   → `{ secret, qrUri }` (pending secret, not yet enabled)
 * - `POST /verify`  `{ code }` → `{ enabled, recoveryCodes }` (enables 2FA)
 * - `POST /disable` `{ code }` (TOTP or backup code)
 * - `POST /backup-codes/regenerate` `{ code }` → `{ backupCodes }`
 *
 * The screen used to be a local-only scaffold that showed "enabled" for any
 * six digits without calling the server.
 */

import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  ActivityIndicator,
  KeyboardAvoidingView,
  Linking,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';
import { useApiMutation, useApiQuery } from '../../hooks/useApi';
import { colors } from '../shared/screenStyles';

interface MfaStatus {
  enabled: boolean;
  enabledAt?: string | null;
  backupCodesRemaining: number;
}

interface MfaSetup {
  secret: string;
  qrUri: string;
}

interface MfaVerifyResult {
  enabled: boolean;
  recoveryCodes: string[];
}

interface RegenerateResult {
  backupCodes: string[];
}

interface CodeBody {
  code: string;
}

type Step = 'overview' | 'verify' | 'codes';

interface TwoFactorScreenProps {
  onDonePress?: () => void;
}

const STATUS_KEY = ['auth', 'mfa', 'status'] as const;

export function TwoFactorScreen({ onDonePress }: TwoFactorScreenProps) {
  const { t } = useTranslation();
  const status = useApiQuery<MfaStatus>(STATUS_KEY, '/api/v1/auth/mfa/status');
  const setup = useApiMutation<MfaSetup, void>('/api/v1/auth/mfa/setup', 'POST');
  const verify = useApiMutation<MfaVerifyResult, CodeBody>('/api/v1/auth/mfa/verify', 'POST');
  const disable = useApiMutation<unknown, CodeBody>('/api/v1/auth/mfa/disable', 'POST');
  const regenerate = useApiMutation<RegenerateResult, CodeBody>(
    '/api/v1/auth/mfa/backup-codes/regenerate',
    'POST'
  );

  const [step, setStep] = useState<Step>('overview');
  const [pending, setPending] = useState<MfaSetup>();
  const [code, setCode] = useState('');
  const [codes, setCodes] = useState<string[]>([]);
  const [error, setError] = useState<string>();
  const [notice, setNotice] = useState<string>();

  const busy = setup.isPending || verify.isPending || disable.isPending || regenerate.isPending;

  const failure = (err: unknown) =>
    setError(err instanceof Error ? err.message : t('common.error', 'Error'));

  const requireCode = (): string | null => {
    const trimmed = code.trim();
    if (!trimmed) {
      setError(t('auth.mfa.codeRequired', 'Enter your verification code.'));
      return null;
    }
    return trimmed;
  };

  const handleStart = () => {
    setError(undefined);
    setNotice(undefined);
    setup.mutate(undefined, {
      onSuccess: (data) => {
        setPending(data);
        setCode('');
        setStep('verify');
      },
      onError: failure,
    });
  };

  const handleVerify = () => {
    if (!/^\d{6}$/.test(code.trim())) {
      setError(t('auth.enterSixDigitCode', 'Enter the 6-digit code from your authenticator app.'));
      return;
    }
    setError(undefined);
    verify.mutate(
      { code: code.trim() },
      {
        onSuccess: (data) => {
          setCodes(data.recoveryCodes ?? []);
          setPending(undefined);
          setCode('');
          setStep('codes');
          void status.refetch();
        },
        onError: failure,
      }
    );
  };

  const handleDisable = () => {
    const value = requireCode();
    if (!value) return;
    setError(undefined);
    disable.mutate(
      { code: value },
      {
        onSuccess: () => {
          setCode('');
          setNotice(t('auth.mfa.disabled', 'Two-factor authentication is turned off.'));
          void status.refetch();
        },
        onError: failure,
      }
    );
  };

  const handleRegenerate = () => {
    const value = requireCode();
    if (!value) return;
    setError(undefined);
    regenerate.mutate(
      { code: value },
      {
        onSuccess: (data) => {
          setCodes(data.backupCodes ?? []);
          setCode('');
          setStep('codes');
          void status.refetch();
        },
        onError: failure,
      }
    );
  };

  const openAuthenticator = () => {
    if (!pending) return;
    Linking.openURL(pending.qrUri).catch(() =>
      setError(
        t('auth.mfa.noAuthenticatorApp', 'No authenticator app found. Enter the key manually.')
      )
    );
  };

  const codeInput = (
    <View style={styles.inputGroup}>
      <Text style={styles.label}>{t('auth.verificationCode', 'Verification code')}</Text>
      <TextInput
        style={[styles.input, error ? styles.inputError : undefined]}
        value={code}
        onChangeText={(text) => setCode(text.replace(/[^0-9A-Za-z-]/g, '').slice(0, 16))}
        keyboardType={step === 'verify' ? 'number-pad' : 'default'}
        autoCapitalize="none"
        autoComplete="one-time-code"
        editable={!busy}
      />
      {error && <Text style={styles.errorText}>{error}</Text>}
    </View>
  );

  const renderOverview = () => {
    if (status.isLoading) {
      return <ActivityIndicator color={colors.accent} />;
    }
    if (status.error) {
      return (
        <View style={styles.form}>
          <Text style={styles.errorText}>{status.error.message}</Text>
          <Pressable style={styles.secondaryButton} onPress={() => void status.refetch()}>
            <Text style={styles.secondaryButtonText}>{t('common.retry', 'Retry')}</Text>
          </Pressable>
        </View>
      );
    }
    if (!status.data?.enabled) {
      return (
        <View style={styles.form}>
          {notice && <Text style={styles.successText}>{notice}</Text>}
          {error && <Text style={styles.errorText}>{error}</Text>}
          <Pressable
            style={[styles.primaryButton, busy && styles.buttonDisabled]}
            onPress={handleStart}
            disabled={busy}
          >
            <Text style={styles.primaryButtonText}>
              {t('auth.setUpTwoFactor', 'Set up two-factor authentication')}
            </Text>
          </Pressable>
        </View>
      );
    }
    return (
      <View style={styles.form}>
        <Text style={styles.successText}>
          {t('auth.twoFactorEnabled', 'Two-factor authentication is enabled.')}
        </Text>
        <Text style={styles.help}>
          {t('auth.mfa.backupCodesRemaining', {
            remaining: status.data.backupCodesRemaining,
            defaultValue: 'Backup codes left: {{remaining}}',
          })}
        </Text>
        <Text style={styles.help}>
          {t(
            'auth.mfa.manageHelp',
            'Enter a current code from your authenticator app to turn two-factor off or get new backup codes.'
          )}
        </Text>
        {codeInput}
        <Pressable
          style={[styles.secondaryButton, busy && styles.buttonDisabled]}
          onPress={handleRegenerate}
          disabled={busy}
        >
          <Text style={styles.secondaryButtonText}>
            {t('auth.mfa.regenerateCodes', 'Get new backup codes')}
          </Text>
        </Pressable>
        <Pressable
          style={[styles.dangerButton, busy && styles.buttonDisabled]}
          onPress={handleDisable}
          disabled={busy}
        >
          <Text style={styles.primaryButtonText}>
            {t('auth.mfa.disable', 'Turn off two-factor authentication')}
          </Text>
        </Pressable>
      </View>
    );
  };

  return (
    <KeyboardAvoidingView
      style={styles.container}
      behavior={Platform.OS === 'ios' ? 'padding' : 'height'}
    >
      <ScrollView contentContainerStyle={styles.content} keyboardShouldPersistTaps="handled">
        <Text style={styles.title}>{t('auth.twoFactor', 'Two-factor authentication')}</Text>
        <Text style={styles.subtitle}>
          {t(
            'auth.twoFactorSubtitle',
            'Add an extra layer of security by requiring a code from your authenticator app.'
          )}
        </Text>

        {step === 'overview' && renderOverview()}

        {step === 'verify' && pending && (
          <View style={styles.form}>
            <Text style={styles.help}>
              {t(
                'auth.mfa.addKeyHelp',
                'Add this key to your authenticator app, then enter the 6-digit code it shows.'
              )}
            </Text>
            <Text style={styles.secret} selectable>
              {pending.secret}
            </Text>
            <Pressable style={styles.secondaryButton} onPress={openAuthenticator}>
              <Text style={styles.secondaryButtonText}>
                {t('auth.mfa.openAuthenticator', 'Open authenticator app')}
              </Text>
            </Pressable>
            {codeInput}
            <Pressable
              style={[styles.primaryButton, busy && styles.buttonDisabled]}
              onPress={handleVerify}
              disabled={busy}
            >
              <Text style={styles.primaryButtonText}>
                {t('auth.verifyAndEnable', 'Verify and enable')}
              </Text>
            </Pressable>
          </View>
        )}

        {step === 'codes' && (
          <View style={styles.form}>
            <Text style={styles.help}>
              {t(
                'auth.mfa.saveCodesHelp',
                'Save these backup codes somewhere safe. Each one signs you in once if you lose your phone. They are shown only now.'
              )}
            </Text>
            <View style={styles.codes}>
              {codes.map((c) => (
                <Text key={c} style={styles.codeItem} selectable>
                  {c}
                </Text>
              ))}
            </View>
            <Pressable
              style={styles.primaryButton}
              onPress={() => {
                setCodes([]);
                setStep('overview');
                onDonePress?.();
              }}
            >
              <Text style={styles.primaryButtonText}>{t('common.done', 'Done')}</Text>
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
    marginBottom: 8,
    textAlign: 'center',
  },
  subtitle: { fontSize: 16, color: colors.textMuted, textAlign: 'center', marginBottom: 24 },
  form: { gap: 16 },
  help: { fontSize: 14, color: colors.textMuted, textAlign: 'center' },
  inputGroup: { gap: 6 },
  label: { fontSize: 14, fontWeight: '500', color: colors.textSecondary },
  input: {
    backgroundColor: colors.surface,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: colors.borderStrong,
    padding: 12,
    fontSize: 20,
    textAlign: 'center',
    letterSpacing: 4,
  },
  inputError: { borderColor: colors.danger },
  errorText: { color: colors.danger, fontSize: 12, textAlign: 'center' },
  secret: {
    fontSize: 16,
    fontWeight: '600',
    color: colors.text,
    textAlign: 'center',
    letterSpacing: 2,
    backgroundColor: colors.surface,
    padding: 12,
    borderRadius: 8,
  },
  codes: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    justifyContent: 'center',
    gap: 8,
  },
  codeItem: {
    fontSize: 16,
    color: colors.text,
    backgroundColor: colors.surface,
    paddingVertical: 6,
    paddingHorizontal: 10,
    borderRadius: 6,
  },
  primaryButton: {
    backgroundColor: colors.accent,
    borderRadius: 8,
    padding: 16,
    alignItems: 'center',
  },
  dangerButton: {
    backgroundColor: colors.danger,
    borderRadius: 8,
    padding: 16,
    alignItems: 'center',
  },
  secondaryButton: {
    backgroundColor: colors.surface,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: colors.borderStrong,
    padding: 14,
    alignItems: 'center',
  },
  secondaryButtonText: { color: colors.accent, fontSize: 16, fontWeight: '500' },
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
