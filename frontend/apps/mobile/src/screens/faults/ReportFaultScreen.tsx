import { useQueryClient } from '@tanstack/react-query';
import * as ImagePicker from 'expo-image-picker';
import * as Location from 'expo-location';
import { useCallback, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  ActivityIndicator,
  Alert,
  Image,
  KeyboardAvoidingView,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';
import { PendingSyncIndicator } from '../../components/sync';
import { useOfflineSupport } from '../../hooks';
import { ApiError, apiRequest, useApiQuery, useTenantId } from '../../hooks/useApi';
import { isPermanentClientError } from '../../hooks/useOfflineSupport';
import { bytesToMb, compressImagesIfNeeded, generateIdempotencyKey } from '../../utils';
import { colors } from '../shared/screenStyles';
import type { FaultCategory, FaultPriority } from './FaultsListScreen';
import { uploadFaultPhotos } from './faultAttachments';

interface ReportFaultScreenProps {
  onSuccess?: () => void;
  onCancel?: () => void;
}

/** Subset of the api-server `BuildingSummary` the building picker needs. */
interface ApiBuildingSummary {
  id: string;
  name?: string | null;
  street?: string | null;
  city?: string | null;
}

interface ApiBuildingsListResponse {
  buildings: ApiBuildingSummary[];
}

/** Request body for `POST /api/v1/faults` (mirrors `CreateFaultRequest`). */
interface CreateFaultVariables {
  building_id: string;
  title: string;
  description: string;
  category: string;
  priority: string;
  location_description?: string;
  // Story 2B.7 idempotency key: the backend create dedupes on this, so a
  // create that is queued offline and replayed (possibly more than once) never
  // produces a duplicate fault.
  idempotency_key: string;
}

/** Response from `POST /api/v1/faults` (mirrors `CreateFaultResponse`). */
interface CreateFaultResult {
  id: string;
  message: string;
}

/** A building's display label: prefer its name, fall back to the address. */
function buildingLabel(b: ApiBuildingSummary): string {
  if (b.name?.trim()) return b.name;
  const address = [b.street, b.city].filter(Boolean).join(', ');
  return address || b.id;
}

const categories: Array<{ value: FaultCategory; labelKey: string; icon: string }> = [
  { value: 'plumbing', labelKey: 'categoryPlumbing', icon: '🚿' },
  { value: 'electrical', labelKey: 'categoryElectrical', icon: '⚡' },
  { value: 'structural', labelKey: 'categoryStructural', icon: '🏗️' },
  { value: 'heating', labelKey: 'categoryHvac', icon: '❄️' },
  { value: 'elevator', labelKey: 'categoryElevator', icon: '🛗' },
  { value: 'security', labelKey: 'categorySecurity', icon: '🔒' },
  { value: 'other', labelKey: 'categoryOther', icon: '🔧' },
];

const priorities: Array<{ value: FaultPriority; labelKey: string; color: string }> = [
  { value: 'low', labelKey: 'priorityLow', color: colors.priorityLowInk },
  { value: 'medium', labelKey: 'priorityMedium', color: colors.priorityMediumInk },
  { value: 'high', labelKey: 'priorityHigh', color: colors.priorityHighInk },
  { value: 'urgent', labelKey: 'priorityUrgent', color: colors.priorityUrgentInk },
];

export function ReportFaultScreen({ onSuccess, onCancel }: ReportFaultScreenProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [buildingId, setBuildingId] = useState<string | null>(null);
  const [title, setTitle] = useState('');
  const [description, setDescription] = useState('');
  const [category, setCategory] = useState<FaultCategory | null>(null);
  const [priority, setPriority] = useState<FaultPriority>('medium');
  const [location, setLocation] = useState('');
  const [photos, setPhotos] = useState<string[]>([]);
  const [isDetectingLocation, setIsDetectingLocation] = useState(false);
  const [isCompressing, setIsCompressing] = useState(false);
  const [compressionNotice, setCompressionNotice] = useState<string | null>(null);
  // True when the photos are still over the 10 MB limit after compression
  // (issue #1767) — drives a stronger "upload may be slow/fail" warning.
  const [photosStillOverLimit, setPhotosStillOverLimit] = useState(false);
  const [isSubmitting, setIsSubmitting] = useState(false);
  // True while the fault has been created and its photos are streaming to
  // storage via the presigned-upload pipeline (issue #2999).
  const [isUploadingPhotos, setIsUploadingPhotos] = useState(false);
  const [queuedOffline, setQueuedOffline] = useState(false);
  const [errors, setErrors] = useState<Record<string, string>>({});

  // Connectivity + the persisted offline action queue (AC 4.1). When the
  // device is offline the create is enqueued and the global sync machinery
  // (badge in the tab bar + `processQueue` on reconnect) replays it.
  const { isConnected, isInternetReachable, addToQueue } = useOfflineSupport();
  const isOffline = !isConnected || isInternetReachable === false;

  // One idempotency key per report attempt, generated lazily and reused across
  // every retry/replay so the backend returns the existing fault instead of
  // inserting a duplicate. Kept in a ref (not state) so it survives re-renders
  // without triggering them.
  const idempotencyKeyRef = useRef<string | null>(null);

  // The api-server requires a `building_id` on every fault. Load the
  // buildings the user belongs to so they can pick which one the fault is for.
  //
  // `GET /api/v1/buildings` requires `organization_id` as a query param
  // (a required, non-defaulted Uuid that must equal the RLS tenant) — without
  // it the request 400s/403s and the picker never loads. The org id is the
  // JWT `tenant_id` claim, surfaced here via `useTenantId`. We gate the query
  // on it (`enabled`) and key the cache on it so a tenant switch refetches.
  const { tenantId, isLoading: isTenantLoading } = useTenantId();
  const buildingsQuery = useApiQuery<ApiBuildingsListResponse>(
    ['buildings', 'list', tenantId],
    `/api/v1/buildings?organization_id=${tenantId ?? ''}`,
    { staleTime: 60_000, enabled: Boolean(tenantId) }
  );
  const buildings = buildingsQuery.data?.buildings ?? [];
  // Show the loading state while we resolve the tenant id too, otherwise the
  // gated-off query would flash the empty/"no buildings" state first.
  const isBuildingsLoading = isTenantLoading || buildingsQuery.isLoading;

  const validateForm = (): boolean => {
    const newErrors: Record<string, string> = {};

    if (!buildingId) {
      newErrors.building = t('faults.selectBuilding');
    }

    if (!title.trim()) {
      newErrors.title = t('faults.titleRequired');
    } else if (title.length < 5) {
      newErrors.title = t('faults.titleMinLength');
    }

    if (!description.trim()) {
      newErrors.description = t('faults.descriptionRequired');
    } else if (description.length < 20) {
      newErrors.description = t('faults.descriptionMinLength');
    }

    if (!category) {
      newErrors.category = t('faults.selectCategory');
    }

    if (!location.trim()) {
      newErrors.location = t('faults.locationRequired');
    }

    setErrors(newErrors);
    return Object.keys(newErrors).length === 0;
  };

  const pickImage = async (useCamera: boolean) => {
    try {
      if (useCamera) {
        const { status } = await ImagePicker.requestCameraPermissionsAsync();
        if (status !== 'granted') {
          Alert.alert(t('permissions.denied'), t('faults.cameraPermissionDenied'));
          return;
        }
      } else {
        const { status } = await ImagePicker.requestMediaLibraryPermissionsAsync();
        if (status !== 'granted') {
          Alert.alert(t('permissions.denied'), t('faults.photoLibraryPermissionDenied'));
          return;
        }
      }

      const result = await (useCamera
        ? ImagePicker.launchCameraAsync({
            mediaTypes: 'images',
            quality: 0.8,
            allowsEditing: true,
          })
        : ImagePicker.launchImageLibraryAsync({
            mediaTypes: 'images',
            quality: 0.8,
            allowsMultipleSelection: true,
            selectionLimit: 5 - photos.length,
          }));

      if (!result.canceled) {
        const newPhotos = result.assets.map((asset: { uri: string }) => asset.uri);
        const combined = [...photos, ...newPhotos].slice(0, 5);
        await applyPhotos(combined);
      }
    } catch (_error) {
      Alert.alert(t('common.error'), t('faults.failedToPickImage'));
    }
  };

  // Set the photo list, compressing first when the selection exceeds 10 MB
  // total (AC 4.1). Compression is lossy, so the user is warned once a pass
  // runs; under the limit the originals are kept untouched.
  const applyPhotos = async (next: string[]) => {
    setIsCompressing(true);
    try {
      const result = await compressImagesIfNeeded(next);
      setPhotos(result.uris);
      setPhotosStillOverLimit(result.stillOverLimit);
      if (result.compressed) {
        // When the compressed total is still over the limit, lead with the
        // stronger "still large" warning so the user isn't told it's now fine.
        const notice = result.stillOverLimit
          ? t('faults.photosStillLargeWarning', { final: bytesToMb(result.finalBytes) })
          : t('faults.photosCompressedWarning', {
              original: bytesToMb(result.originalBytes),
              final: bytesToMb(result.finalBytes),
            });
        setCompressionNotice(notice);
        Alert.alert(t('faults.photosCompressedTitle'), notice);
      } else {
        setCompressionNotice(null);
      }
    } finally {
      setIsCompressing(false);
    }
  };

  const removePhoto = (index: number) => {
    setPhotos((prev) => {
      const next = prev.filter((_, i) => i !== index);
      if (next.length === 0) {
        setCompressionNotice(null);
        setPhotosStillOverLimit(false);
      }
      return next;
    });
  };

  const detectLocation = useCallback(async () => {
    setIsDetectingLocation(true);
    try {
      const { status } = await Location.requestForegroundPermissionsAsync();
      if (status !== 'granted') {
        Alert.alert(t('permissions.denied'), t('permissions.locationRequired'));
        return;
      }

      const currentLocation = await Location.getCurrentPositionAsync({});
      const [address] = await Location.reverseGeocodeAsync({
        latitude: currentLocation.coords.latitude,
        longitude: currentLocation.coords.longitude,
      });

      if (address) {
        const locationText = [address.street, address.city].filter(Boolean).join(', ');
        setLocation(locationText || t('faults.locationDetected'));
      }
    } catch (_error) {
      Alert.alert(t('common.error'), t('faults.failedToDetectLocation'));
    } finally {
      setIsDetectingLocation(false);
    }
  }, [t]);

  // Surface a completion alert for the QUEUED (offline / request-failed) paths.
  // The fault create hasn't reached the server yet, so there's no fault id to
  // attach photos to and no presigned upload can run — the picked photos can't
  // be included in an offline replay (the queue only carries a JSON body). When
  // photos were selected we tell the user they were NOT uploaded rather than
  // dropping them silently (issue #2989); online, photos ARE uploaded via
  // finishOnlineCreate below (issue #2999).
  const finishWithAlert = (title: string, message: string) => {
    if (photos.length > 0) {
      Alert.alert(t('faults.photosNotUploadedTitle'), t('faults.photosNotUploadedWarning'), [
        { text: t('common.ok'), onPress: onSuccess },
      ]);
      return;
    }
    Alert.alert(title, message, [{ text: t('common.ok'), onPress: onSuccess }]);
  };

  // Complete a successful ONLINE create: upload the picked photos to storage via
  // the presigned-URL pipeline, register each against the new fault, then alert
  // the user with an outcome that reflects what actually got attached (issue
  // #2999). Uploads are best-effort per photo — a partial failure still keeps
  // whatever succeeded, and the alert says so instead of implying all or none.
  const finishOnlineCreate = async (faultId: string) => {
    if (photos.length === 0) {
      Alert.alert(t('common.done'), t('faults.successSubmit'), [
        { text: t('common.ok'), onPress: onSuccess },
      ]);
      return;
    }

    setIsUploadingPhotos(true);
    let outcome: { total: number; uploaded: number; failed: number };
    try {
      outcome = await uploadFaultPhotos(faultId, photos);
    } finally {
      setIsUploadingPhotos(false);
    }

    if (outcome.failed === 0) {
      Alert.alert(
        t('common.done'),
        t('faults.successSubmitWithPhotos', { count: outcome.uploaded }),
        [{ text: t('common.ok'), onPress: onSuccess }]
      );
    } else if (outcome.uploaded === 0) {
      Alert.alert(t('faults.photosNotUploadedTitle'), t('faults.photosNotUploadedWarning'), [
        { text: t('common.ok'), onPress: onSuccess },
      ]);
    } else {
      Alert.alert(
        t('faults.photosPartialTitle'),
        t('faults.photosPartialWarning', {
          uploaded: outcome.uploaded,
          total: outcome.total,
          failed: outcome.failed,
        }),
        [{ text: t('common.ok'), onPress: onSuccess }]
      );
    }
  };

  // Persist the create to the offline queue for replay on reconnect.
  const queueForLater = async (payload: CreateFaultVariables, message: string) => {
    await addToQueue({
      type: 'CREATE',
      endpoint: '/api/v1/faults',
      method: 'POST',
      body: payload,
    });
    setQueuedOffline(true);
    finishWithAlert(t('faults.queuedTitle'), message);
  };

  const handleSubmit = async () => {
    if (!validateForm() || !buildingId) {
      return;
    }

    // Reuse the same key across every retry/replay so the idempotent backend
    // create never produces a duplicate, even if the request below half-fails
    // and is later replayed from the queue.
    if (!idempotencyKeyRef.current) {
      idempotencyKeyRef.current = generateIdempotencyKey();
    }

    // `photos` holds local device URIs (compressed in-place when over 10 MB).
    // Online, once the fault exists they're uploaded via the presigned-URL
    // pipeline in finishOnlineCreate (issue #2999). Offline/queued creates can't
    // carry attachments (the queue only replays a JSON body), so those paths
    // warn that the photos weren't uploaded (issue #2989).
    const payload: CreateFaultVariables = {
      building_id: buildingId,
      title: title.trim(),
      description: description.trim(),
      category: category ?? 'other',
      priority,
      location_description: location.trim() || undefined,
      idempotency_key: idempotencyKeyRef.current,
    };

    setIsSubmitting(true);
    try {
      // Offline: queue immediately rather than firing a request that will fail.
      if (isOffline) {
        await queueForLater(payload, t('faults.queuedMessage'));
        return;
      }

      let created: CreateFaultResult;
      try {
        created = await apiRequest<CreateFaultResult>('/api/v1/faults', {
          method: 'POST',
          body: payload,
        });
      } catch (requestError) {
        // A PERMANENT client error (a 4xx that can never succeed on replay —
        // 403 permission denied, 400 bad payload, 404 gone, …) must be surfaced
        // as a FAILURE, not queued. Queuing it would show the "saved / will
        // sync" confirmation (via finishWithAlert → onSuccess) for a report the
        // server has permanently rejected, which the offline queue then drops
        // silently on replay — the user believes the fault was filed when it
        // never was (code-review-mobile-rn-reportfault-perm-4xx-false-saved).
        // The recoverable 4xx (401/408/429) and every 5xx / dropped-connection
        // error fall through to the queue: those can succeed on retry, and the
        // idempotency key guarantees a replay never duplicates a fault that was
        // in fact created. A failure to enqueue is handled by the outer catch.
        if (requestError instanceof ApiError && isPermanentClientError(requestError.status)) {
          Alert.alert(t('common.error'), t('faults.submitRejected'));
          return;
        }
        await queueForLater(payload, t('faults.queuedOnErrorMessage'));
        void requestError;
        return;
      }
      // Refresh the faults list so the new report shows on return.
      queryClient.invalidateQueries({ queryKey: ['faults', 'list'] });
      // The key has been consumed; a subsequent report gets a fresh one.
      idempotencyKeyRef.current = null;
      // Upload the picked photos to storage and attach them to the new fault,
      // then alert with the real outcome (issue #2999).
      await finishOnlineCreate(created.id);
    } catch (error) {
      // Persisting the create to the offline replay queue failed (e.g. an
      // AsyncStorage write error — device storage full / quota exceeded). This
      // path became reachable once addToQueue stopped swallowing write failures
      // (code-review-mobile-rn-queue-swallow-error); it fires on both the
      // offline branch and the online mid-flight-error fallback above. Surface
      // it to the reporter instead of leaving an unhandled rejection with no
      // user feedback (onPress doesn't await). Mirrors MeterReadingScreen.
      Alert.alert(t('common.error'), t('faults.submitFailed'));
      void error;
    } finally {
      setIsSubmitting(false);
    }
  };

  return (
    <KeyboardAvoidingView
      style={styles.container}
      behavior={Platform.OS === 'ios' ? 'padding' : 'height'}
    >
      {/* Header */}
      <View style={styles.header}>
        <Pressable style={styles.cancelButton} onPress={onCancel}>
          <Text style={styles.cancelText}>{t('common.cancel')}</Text>
        </Pressable>
        <Text style={styles.headerTitle}>{t('faults.reportFault')}</Text>
        <View style={styles.placeholder} />
      </View>

      <ScrollView style={styles.scrollView} keyboardShouldPersistTaps="handled">
        {/* Building */}
        <View style={styles.formGroup}>
          <Text style={styles.label}>{t('faults.buildingLabel')} *</Text>
          {isBuildingsLoading ? (
            <Text style={styles.helperText}>{t('faults.loadingBuildings')}</Text>
          ) : buildingsQuery.error ? (
            <Text style={styles.errorText}>{t('faults.buildingsLoadError')}</Text>
          ) : buildings.length === 0 ? (
            <Text style={styles.helperText}>{t('faults.noBuildings')}</Text>
          ) : (
            <View style={styles.categoryGrid}>
              {buildings.map((b) => (
                <Pressable
                  key={b.id}
                  style={[
                    styles.categoryButton,
                    buildingId === b.id && styles.categoryButtonSelected,
                  ]}
                  onPress={() => setBuildingId(b.id)}
                >
                  <Text
                    style={[
                      styles.categoryLabel,
                      buildingId === b.id && styles.categoryLabelSelected,
                    ]}
                  >
                    {buildingLabel(b)}
                  </Text>
                </Pressable>
              ))}
            </View>
          )}
          {errors.building && <Text style={styles.errorText}>{errors.building}</Text>}
        </View>

        {/* Title */}
        <View style={styles.formGroup}>
          <Text style={styles.label}>{t('faults.titleLabel')} *</Text>
          <TextInput
            style={[styles.input, errors.title ? styles.inputError : undefined]}
            placeholder={t('faults.titlePlaceholder')}
            value={title}
            onChangeText={setTitle}
            maxLength={100}
          />
          {errors.title && <Text style={styles.errorText}>{errors.title}</Text>}
        </View>

        {/* Category */}
        <View style={styles.formGroup}>
          <Text style={styles.label}>{t('faults.categoryLabel')} *</Text>
          <View style={styles.categoryGrid}>
            {categories.map((cat) => (
              <Pressable
                key={cat.value}
                style={[
                  styles.categoryButton,
                  category === cat.value && styles.categoryButtonSelected,
                ]}
                onPress={() => setCategory(cat.value)}
              >
                <Text style={styles.categoryIcon}>{cat.icon}</Text>
                <Text
                  style={[
                    styles.categoryLabel,
                    category === cat.value && styles.categoryLabelSelected,
                  ]}
                >
                  {t(`faults.${cat.labelKey}`)}
                </Text>
              </Pressable>
            ))}
          </View>
          {errors.category && <Text style={styles.errorText}>{errors.category}</Text>}
        </View>

        {/* Priority */}
        <View style={styles.formGroup}>
          <Text style={styles.label}>{t('faults.priorityLabel')}</Text>
          <View style={styles.priorityRow}>
            {priorities.map((p) => (
              <Pressable
                key={p.value}
                style={[
                  styles.priorityButton,
                  priority === p.value && { backgroundColor: p.color, borderColor: p.color },
                ]}
                onPress={() => setPriority(p.value)}
              >
                <Text
                  style={[
                    styles.priorityLabel,
                    priority === p.value && styles.priorityLabelSelected,
                  ]}
                >
                  {t(`faults.${p.labelKey}`)}
                </Text>
              </Pressable>
            ))}
          </View>
        </View>

        {/* Location */}
        <View style={styles.formGroup}>
          <Text style={styles.label}>{t('faults.locationLabel')} *</Text>
          <View style={styles.locationRow}>
            <TextInput
              style={[
                styles.input,
                styles.locationInput,
                errors.location ? styles.inputError : undefined,
              ]}
              placeholder={t('faults.locationPlaceholder')}
              value={location}
              onChangeText={setLocation}
            />
            <Pressable
              style={styles.detectButton}
              onPress={detectLocation}
              disabled={isDetectingLocation}
            >
              {isDetectingLocation ? (
                <ActivityIndicator size="small" color={colors.accent} />
              ) : (
                <Text style={styles.detectButtonText}>📍</Text>
              )}
            </Pressable>
          </View>
          {errors.location && <Text style={styles.errorText}>{errors.location}</Text>}
        </View>

        {/* Description */}
        <View style={styles.formGroup}>
          <Text style={styles.label}>{t('faults.descriptionLabel')} *</Text>
          <TextInput
            style={[
              styles.input,
              styles.textArea,
              errors.description ? styles.inputError : undefined,
            ]}
            placeholder={t('faults.descriptionPlaceholder')}
            value={description}
            onChangeText={setDescription}
            multiline
            numberOfLines={4}
            textAlignVertical="top"
          />
          {errors.description && <Text style={styles.errorText}>{errors.description}</Text>}
        </View>

        {/* Photos */}
        <View style={styles.formGroup}>
          <Text style={styles.label}>{t('faults.photosLabel')}</Text>
          <View style={styles.photosContainer}>
            {photos.map((photo, index) => (
              <View key={photo} style={styles.photoWrapper}>
                <Image source={{ uri: photo }} style={styles.photoPreview} />
                <Pressable style={styles.removePhoto} onPress={() => removePhoto(index)}>
                  <Text style={styles.removePhotoText}>✕</Text>
                </Pressable>
              </View>
            ))}
            {photos.length < 5 && (
              <View style={styles.photoActions}>
                <Pressable style={styles.photoButton} onPress={() => pickImage(true)}>
                  <Text style={styles.photoButtonIcon}>📷</Text>
                  <Text style={styles.photoButtonText}>{t('faults.cameraButton')}</Text>
                </Pressable>
                <Pressable style={styles.photoButton} onPress={() => pickImage(false)}>
                  <Text style={styles.photoButtonIcon}>🖼️</Text>
                  <Text style={styles.photoButtonText}>{t('faults.galleryButton')}</Text>
                </Pressable>
              </View>
            )}
          </View>
          <Text style={styles.photoHint}>{t('faults.photosHint', { current: photos.length })}</Text>
          {isCompressing && (
            <View style={styles.compressingRow}>
              <ActivityIndicator size="small" color={colors.accent} />
              <Text style={styles.compressingText}>{t('faults.compressingPhotos')}</Text>
            </View>
          )}
          {compressionNotice && (
            <View
              style={[
                styles.compressionNotice,
                photosStillOverLimit && styles.compressionNoticeOverLimit,
              ]}
            >
              <Text style={styles.compressionNoticeIcon}>{photosStillOverLimit ? '⚠️' : '🗜️'}</Text>
              <Text
                style={[
                  styles.compressionNoticeText,
                  photosStillOverLimit && styles.compressionNoticeTextOverLimit,
                ]}
              >
                {compressionNotice}
              </Text>
            </View>
          )}
        </View>

        {/* Offline / pending-sync status (AC 4.1) */}
        {queuedOffline ? (
          <PendingSyncIndicator status="pending" />
        ) : isOffline ? (
          <View style={styles.offlineHint}>
            <Text style={styles.offlineHintIcon}>📡</Text>
            <Text style={styles.offlineHintText}>{t('faults.offlineSubmitHint')}</Text>
          </View>
        ) : null}

        {/* Submit Button */}
        <Pressable
          style={[
            styles.submitButton,
            (isSubmitting || isCompressing) && styles.submitButtonDisabled,
          ]}
          onPress={handleSubmit}
          disabled={isSubmitting || isCompressing}
        >
          {isSubmitting ? (
            isUploadingPhotos ? (
              <View style={styles.uploadingRow}>
                <ActivityIndicator color={colors.surface} />
                <Text style={styles.submitButtonText}>{t('faults.uploadingPhotos')}</Text>
              </View>
            ) : (
              <ActivityIndicator color={colors.surface} />
            )
          ) : (
            <Text style={styles.submitButtonText}>
              {isOffline ? t('faults.submitButtonOffline') : t('faults.submitButton')}
            </Text>
          )}
        </Pressable>

        <View style={styles.bottomSpacer} />
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

const styles = StyleSheet.create({
  container: {
    flex: 1,
    backgroundColor: colors.background,
  },
  header: {
    flexDirection: 'row',
    justifyContent: 'space-between',
    alignItems: 'center',
    padding: 20,
    paddingTop: 60,
    backgroundColor: colors.surface,
    borderBottomWidth: 1,
    borderBottomColor: colors.border,
  },
  cancelButton: {
    padding: 4,
  },
  cancelText: {
    color: colors.textMuted,
    fontSize: 16,
  },
  headerTitle: {
    fontSize: 18,
    fontWeight: '600',
    color: colors.text,
  },
  placeholder: {
    width: 50,
  },
  scrollView: {
    flex: 1,
    padding: 16,
  },
  formGroup: {
    marginBottom: 20,
  },
  label: {
    fontSize: 14,
    fontWeight: '600',
    color: colors.textSecondary,
    marginBottom: 8,
  },
  input: {
    backgroundColor: colors.surface,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: colors.borderStrong,
    padding: 12,
    fontSize: 16,
  },
  inputError: {
    borderColor: colors.danger,
  },
  errorText: {
    color: colors.danger,
    fontSize: 12,
    marginTop: 4,
  },
  helperText: {
    color: colors.textMuted,
    fontSize: 13,
  },
  textArea: {
    minHeight: 100,
  },
  categoryGrid: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    gap: 8,
  },
  categoryButton: {
    flexDirection: 'row',
    alignItems: 'center',
    paddingHorizontal: 12,
    paddingVertical: 8,
    borderRadius: 8,
    backgroundColor: colors.surface,
    borderWidth: 1,
    borderColor: colors.borderStrong,
    gap: 6,
  },
  categoryButtonSelected: {
    backgroundColor: colors.accentSoft,
    borderColor: colors.accent,
  },
  categoryIcon: {
    fontSize: 18,
  },
  categoryLabel: {
    fontSize: 14,
    color: colors.textSecondary,
  },
  categoryLabelSelected: {
    color: colors.accent,
    fontWeight: '500',
  },
  priorityRow: {
    flexDirection: 'row',
    gap: 8,
  },
  priorityButton: {
    flex: 1,
    paddingVertical: 10,
    borderRadius: 8,
    backgroundColor: colors.surface,
    borderWidth: 1,
    borderColor: colors.borderStrong,
    alignItems: 'center',
  },
  priorityLabel: {
    fontSize: 14,
    color: colors.textSecondary,
    fontWeight: '500',
  },
  priorityLabelSelected: {
    color: colors.surface,
  },
  locationRow: {
    flexDirection: 'row',
    gap: 8,
  },
  locationInput: {
    flex: 1,
  },
  detectButton: {
    backgroundColor: colors.surface,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: colors.borderStrong,
    width: 48,
    alignItems: 'center',
    justifyContent: 'center',
  },
  detectButtonText: {
    fontSize: 20,
  },
  photosContainer: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    gap: 8,
  },
  photoWrapper: {
    position: 'relative',
  },
  photoPreview: {
    width: 80,
    height: 80,
    borderRadius: 8,
  },
  removePhoto: {
    position: 'absolute',
    top: -6,
    right: -6,
    backgroundColor: colors.danger,
    width: 22,
    height: 22,
    borderRadius: 11,
    alignItems: 'center',
    justifyContent: 'center',
  },
  removePhotoText: {
    color: colors.surface,
    fontSize: 12,
    fontWeight: 'bold',
  },
  photoActions: {
    flexDirection: 'row',
    gap: 8,
  },
  photoButton: {
    width: 80,
    height: 80,
    backgroundColor: colors.surface,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: colors.borderStrong,
    borderStyle: 'dashed',
    alignItems: 'center',
    justifyContent: 'center',
  },
  photoButtonIcon: {
    fontSize: 24,
    marginBottom: 4,
  },
  photoButtonText: {
    fontSize: 12,
    color: colors.textMuted,
  },
  photoHint: {
    fontSize: 12,
    color: colors.textSubtle,
    marginTop: 6,
  },
  compressingRow: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 8,
    marginTop: 8,
  },
  compressingText: {
    fontSize: 13,
    color: colors.textMuted,
  },
  compressionNotice: {
    flexDirection: 'row',
    alignItems: 'flex-start',
    gap: 8,
    marginTop: 8,
    padding: 10,
    borderRadius: 8,
    backgroundColor: colors.warningBg,
  },
  compressionNoticeIcon: {
    fontSize: 16,
  },
  compressionNoticeText: {
    flex: 1,
    fontSize: 13,
    color: colors.warningDark,
    lineHeight: 18,
  },
  // Stronger (danger) styling when the upload is still over the 10 MB limit
  // after compression (issue #1767).
  compressionNoticeOverLimit: {
    backgroundColor: colors.dangerBg,
  },
  compressionNoticeTextOverLimit: {
    color: colors.dangerDark,
  },
  offlineHint: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 8,
    padding: 10,
    borderRadius: 8,
    backgroundColor: colors.warningBg,
    marginBottom: 8,
  },
  offlineHintIcon: {
    fontSize: 16,
  },
  offlineHintText: {
    flex: 1,
    fontSize: 13,
    color: colors.warningDark,
    lineHeight: 18,
  },
  submitButton: {
    backgroundColor: colors.accent,
    borderRadius: 8,
    padding: 16,
    alignItems: 'center',
    marginTop: 8,
  },
  submitButtonDisabled: {
    backgroundColor: colors.accentDisabled,
  },
  submitButtonText: {
    color: colors.surface,
    fontSize: 16,
    fontWeight: '600',
  },
  uploadingRow: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 8,
  },
  bottomSpacer: {
    height: 40,
  },
});
