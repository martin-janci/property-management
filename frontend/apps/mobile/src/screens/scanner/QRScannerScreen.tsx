/**
 * QRScannerScreen — scan a QR code and route it to its in-app consumer.
 *
 * Code-review finding (code-review-mobile-rn-qrscan-no-consumer-no-camera):
 * the QR scanning pipeline existed with no screen consuming it and no
 * camera-permission handling. This screen:
 *   1. Requests camera permission on mount (same `expo-image-picker` flow the
 *      meter/fault photo screens use — no new native dependency), and renders
 *      an explicit denied state + Alert when the user declines.
 *   2. Wires decoded values to {@link handleScannedValue}, which parses and
 *      dispatches them (navigation / external-URL open / contact / access).
 *
 * The live camera-decoder surface requires a dev client with a barcode module;
 * until that lands the granted state also offers manual code entry, which
 * exercises the exact same consumer path so the wiring is real and testable.
 */
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  ActivityIndicator,
  Alert,
  type AlertButton,
  Linking,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';
import type { BuildingAccessQRData, ContactQRData } from '../../qrcode';
import { colors } from '../shared/screenStyles';
import { requestCameraAccess } from './cameraPermission';
import { handleScannedValue } from './scanConsumer';

export interface QRScannerScreenProps {
  /** App navigation callback (`handleNavigate`). */
  onNavigate: (screen: string, params?: Record<string, unknown>) => void;
  /** Optional back handler for the header. */
  onBack?: () => void;
}

type PermissionState = 'checking' | 'granted' | 'denied';

export function QRScannerScreen({ onNavigate, onBack }: QRScannerScreenProps) {
  const { t } = useTranslation();
  const [permission, setPermission] = useState<PermissionState>('checking');
  const [manualValue, setManualValue] = useState('');

  const requestAccess = useCallback(async () => {
    setPermission('checking');
    const outcome = await requestCameraAccess(() =>
      Alert.alert(t('permissions.denied'), t('permissions.cameraRequired'))
    );
    setPermission(outcome);
  }, [t]);

  useEffect(() => {
    void requestAccess();
  }, [requestAccess]);

  // Open an external URL only after the user confirms it (QR codes can encode
  // arbitrary links — never auto-navigate out of the app).
  const openExternalUrl = useCallback(
    (url: string) =>
      new Promise<void>((resolve) => {
        Alert.alert(t('scanner.externalUrlTitle'), url, [
          { text: t('common.cancel'), style: 'cancel', onPress: () => resolve() },
          {
            text: t('scanner.openLink'),
            onPress: () => {
              void Linking.openURL(url);
              resolve();
            },
          },
        ]);
      }),
    [t]
  );

  // Present a scanned contact (vCard). No device-contacts write (no new native
  // dependency) — show the parsed details with quick call / email actions so a
  // scanned contact does something real instead of being silently dropped.
  const onSaveContact = useCallback(
    (contact: ContactQRData) => {
      const details = [contact.role, contact.phone, contact.email]
        .filter((line): line is string => Boolean(line))
        .join('\n');
      const buttons: AlertButton[] = [];
      if (contact.phone) {
        buttons.push({
          text: t('scanner.contactCall'),
          onPress: () => void Linking.openURL(`tel:${contact.phone}`),
        });
      }
      if (contact.email) {
        buttons.push({
          text: t('scanner.contactEmail'),
          onPress: () => void Linking.openURL(`mailto:${contact.email}`),
        });
      }
      buttons.push({ text: t('common.done'), style: 'cancel' });
      Alert.alert(contact.name || t('scanner.contactTitle'), details || undefined, buttons);
    },
    [t]
  );

  // Surface a building-access credential. The access-sensitive payload is shown
  // to the user (never silently swallowed); the NFC/credential issuance flow is
  // tracked separately.
  const onBuildingAccess = useCallback(
    (data: BuildingAccessQRData) => {
      const details = [
        `${t('scanner.building')}: ${data.buildingId}`,
        `${t('scanner.accessPoint')}: ${data.accessPoint}`,
        `${t('scanner.accessLevel')}: ${data.accessLevel}`,
        data.validUntil ? `${t('scanner.accessValidUntil')}: ${data.validUntil}` : null,
      ]
        .filter((line): line is string => Boolean(line))
        .join('\n');
      Alert.alert(t('scanner.accessTitle'), details, [{ text: t('common.ok') }]);
    },
    [t]
  );

  const onScanned = useCallback(
    async (raw: string) => {
      const value = raw.trim();
      if (!value) {
        return;
      }
      const outcome = await handleScannedValue(value, {
        onNavigate,
        openExternalUrl,
        onSaveContact,
        onBuildingAccess,
      });
      if (outcome.status === 'invalid' || outcome.status === 'unhandled') {
        Alert.alert(t('scanner.unrecognizedTitle'), t('scanner.unrecognizedMessage'));
      }
    },
    [onNavigate, openExternalUrl, onSaveContact, onBuildingAccess, t]
  );

  const submitManual = useCallback(() => {
    const value = manualValue.trim();
    if (!value) {
      return;
    }
    setManualValue('');
    void onScanned(value);
  }, [manualValue, onScanned]);

  return (
    <View style={styles.container}>
      <View style={styles.header}>
        {onBack ? (
          <Pressable onPress={onBack} accessibilityRole="button">
            <Text style={styles.back}>{'‹ '}</Text>
          </Pressable>
        ) : null}
        <Text style={styles.title}>{t('scanner.title')}</Text>
      </View>

      {permission === 'checking' ? (
        <View style={styles.centered}>
          <ActivityIndicator color={colors.accent} />
          <Text style={styles.muted}>{t('scanner.requestingPermission')}</Text>
        </View>
      ) : null}

      {permission === 'denied' ? (
        <View style={styles.centered}>
          <Text style={styles.deniedTitle}>{t('scanner.permissionDeniedTitle')}</Text>
          <Text style={styles.muted}>{t('permissions.cameraRequired')}</Text>
          <Pressable style={styles.primaryButton} onPress={() => void requestAccess()}>
            <Text style={styles.primaryButtonText}>{t('scanner.grantAccess')}</Text>
          </Pressable>
        </View>
      ) : null}

      {permission === 'granted' ? (
        <View style={styles.body}>
          <View style={styles.viewfinder}>
            <Text style={styles.viewfinderText}>{t('scanner.instruction')}</Text>
          </View>

          <View style={styles.manualBlock}>
            <Text style={styles.manualLabel}>{t('scanner.manualEntryLabel')}</Text>
            <TextInput
              style={styles.input}
              value={manualValue}
              onChangeText={setManualValue}
              placeholder={t('scanner.manualEntryPlaceholder')}
              placeholderTextColor={colors.textSubtle}
              autoCapitalize="none"
              autoCorrect={false}
            />
            <Pressable
              style={[styles.primaryButton, !manualValue.trim() && styles.primaryButtonDisabled]}
              onPress={submitManual}
              disabled={!manualValue.trim()}
            >
              <Text style={styles.primaryButtonText}>{t('scanner.scanButton')}</Text>
            </Pressable>
          </View>
        </View>
      ) : null}
    </View>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, backgroundColor: colors.background },
  header: {
    flexDirection: 'row',
    alignItems: 'center',
    padding: 20,
    paddingTop: 60,
    backgroundColor: colors.surface,
    borderBottomWidth: 1,
    borderBottomColor: colors.border,
  },
  back: { fontSize: 24, color: colors.accent },
  title: { fontSize: 22, fontWeight: 'bold', color: colors.text },
  centered: { flex: 1, alignItems: 'center', justifyContent: 'center', padding: 24, gap: 12 },
  muted: { fontSize: 14, color: colors.textMuted, textAlign: 'center' },
  deniedTitle: { fontSize: 18, fontWeight: '600', color: colors.text, textAlign: 'center' },
  body: { flex: 1, padding: 20, gap: 24 },
  viewfinder: {
    height: 240,
    borderRadius: 16,
    borderWidth: 2,
    borderColor: colors.accent,
    borderStyle: 'dashed',
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: colors.surfaceMuted,
    padding: 16,
  },
  viewfinderText: { fontSize: 14, color: colors.textSecondary, textAlign: 'center' },
  manualBlock: { gap: 10 },
  manualLabel: { fontSize: 14, fontWeight: '600', color: colors.text },
  input: {
    borderWidth: 1,
    borderColor: colors.borderStrong,
    borderRadius: 10,
    paddingHorizontal: 14,
    paddingVertical: 12,
    fontSize: 15,
    color: colors.text,
    backgroundColor: colors.surface,
  },
  primaryButton: {
    backgroundColor: colors.accent,
    borderRadius: 10,
    paddingVertical: 14,
    alignItems: 'center',
  },
  primaryButtonDisabled: { backgroundColor: colors.accentDisabled },
  primaryButtonText: { color: colors.white, fontSize: 16, fontWeight: '600' },
});
