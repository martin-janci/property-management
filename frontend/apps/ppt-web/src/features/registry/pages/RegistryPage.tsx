/**
 * RegistryPage Component
 *
 * Main page for building registries with tabs for pets and vehicles (Epic 57).
 * Wired to the registry API for CRUD operations.
 *
 * NOTE: not mounted on any route — the `registry` feature is intentionally
 * unwired (PAP-55; see `src/features/unwired-features.ts` and the
 * `src/test/unwired-features.test.ts` guard). This page being unreachable is
 * expected, not an orphaned route to "fix" by wiring or deleting.
 */

import type { RegistryStatus } from '@ppt/api-client';
import { useCallback, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { useToastOptional } from '../../../components';
import { useConfirmDialog } from '../../../components/useConfirmDialog';
import { PetRegistrationList } from '../components/PetRegistrationList';
import { ReviewRegistrationModal } from '../components/ReviewRegistrationModal';
import { VehicleRegistrationList } from '../components/VehicleRegistrationList';
import { useRegistryApi } from '../hooks/useRegistry';

export function RegistryPage() {
  const { t } = useTranslation();
  // SPA navigation via react-router: preserve client state (filters, tab,
  // query cache) and avoid a shell flash. Previously used
  // `window.location.href = …`, a full-page reload (code-review finding).
  const navigate = useNavigate();
  // Provider-tolerant: resolves to the app-level ToastProvider in production.
  // `useToastOptional` (not `useToast`) so the page also renders under the
  // auth-context regression suite, which mounts it without a ToastProvider.
  const showToast = useToastOptional()?.showToast;
  const { confirm, confirmDialog } = useConfirmDialog();
  const [activeTab, setActiveTab] = useState<'pets' | 'vehicles'>('pets');

  // The pending-registration under review in the approve/reject modal, or null
  // when the modal is closed. Opening it is how a manager reaches BOTH the
  // approve and the reject (with reason) paths — see handle{Pet,Vehicle}Review
  // and handleReviewSubmit below.
  const [reviewTarget, setReviewTarget] = useState<{
    type: 'pet' | 'vehicle';
    id: string;
    name: string;
  } | null>(null);

  // Pet state
  const [petPage, setPetPage] = useState(1);
  const [petSearch, setPetSearch] = useState('');
  const [petStatusFilter, setPetStatusFilter] = useState<RegistryStatus | undefined>(undefined);

  // Vehicle state
  const [vehiclePage, setVehiclePage] = useState(1);
  const [vehicleSearch, setVehicleSearch] = useState('');
  const [vehicleStatusFilter, setVehicleStatusFilter] = useState<RegistryStatus | undefined>(
    undefined
  );

  const pageSize = 10;

  // Registry API hooks carrying the current auth context (token rotates via
  // the canonical useBuildings.ts getToken() + useMemo pattern).
  const registryHooks = useRegistryApi();

  // Pet queries
  const {
    data: petsData,
    isLoading: petsLoading,
    error: petsError,
  } = registryHooks.usePetsList({
    page: petPage,
    pageSize,
    status: petStatusFilter,
    search: petSearch || undefined,
  });

  // Vehicle queries
  const {
    data: vehiclesData,
    isLoading: vehiclesLoading,
    error: vehiclesError,
  } = registryHooks.useVehiclesList({
    page: vehiclePage,
    pageSize,
    status: vehicleStatusFilter,
    search: vehicleSearch || undefined,
  });

  // Pet mutations
  const deletePetMutation = registryHooks.useDeletePet();
  const reviewPetMutation = registryHooks.useReviewPet();

  // Vehicle mutations
  const deleteVehicleMutation = registryHooks.useDeleteVehicle();
  const reviewVehicleMutation = registryHooks.useReviewVehicle();

  // Pet handlers
  const handlePetPageChange = useCallback((page: number) => {
    setPetPage(page);
  }, []);

  const handlePetStatusFilter = useCallback((status?: string) => {
    setPetStatusFilter(status as RegistryStatus | undefined);
    setPetPage(1); // Reset to first page when filter changes
  }, []);

  const handlePetSearchChange = useCallback((search: string) => {
    setPetSearch(search);
    setPetPage(1); // Reset to first page when search changes
  }, []);

  const handlePetView = useCallback(
    (id: string) => {
      navigate(`/registry/pets/${id}`);
    },
    [navigate]
  );

  const handlePetEdit = useCallback(
    (id: string) => {
      navigate(`/registry/pets/${id}/edit`);
    },
    [navigate]
  );

  const handlePetDelete = useCallback(
    async (id: string) => {
      if (
        await confirm({
          message: t('registry.confirm.deletePet'),
          confirmLabel: t('common.delete'),
          variant: 'danger',
        })
      ) {
        try {
          await deletePetMutation.mutateAsync(id);
          showToast?.({
            type: 'success',
            title: t('registry.toast.petDeleted'),
            message: t('registry.toast.petDeletedBody'),
          });
        } catch (error) {
          // Keep the console trace for diagnostics, but always surface the
          // failure via a persistent error toast (with the server's message
          // when we have one) so a failed delete can never look successful.
          console.error('Failed to delete pet registration:', error);
          showToast?.({
            type: 'error',
            title: t('registry.toast.petDeleteFailed'),
            message:
              error instanceof Error ? error.message : t('registry.toast.petDeleteFailedBody'),
          });
        }
      }
    },
    [deletePetMutation, confirm, t, showToast]
  );

  const handlePetReview = useCallback(
    (id: string) => {
      // Open the approve/reject modal rather than auto-approving. The modal
      // surfaces both outcomes: approve, and reject with a mandatory reason
      // (the backend's ReviewRegistrationRequest.rejectionReason). Previously
      // this handler confirmed-and-approved with no reject path at all
      // (code-review finding: registry review was Approve-only).
      const reg = petsData?.items.find((p) => p.id === id);
      setReviewTarget({ type: 'pet', id, name: reg?.name ?? '' });
    },
    [petsData]
  );

  const handlePetCreate = useCallback(() => {
    navigate('/registry/pets/new');
  }, [navigate]);

  // Vehicle handlers
  const handleVehiclePageChange = useCallback((page: number) => {
    setVehiclePage(page);
  }, []);

  const handleVehicleStatusFilter = useCallback((status?: string) => {
    setVehicleStatusFilter(status as RegistryStatus | undefined);
    setVehiclePage(1); // Reset to first page when filter changes
  }, []);

  const handleVehicleSearchChange = useCallback((search: string) => {
    setVehicleSearch(search);
    setVehiclePage(1); // Reset to first page when search changes
  }, []);

  const handleVehicleView = useCallback(
    (id: string) => {
      navigate(`/registry/vehicles/${id}`);
    },
    [navigate]
  );

  const handleVehicleEdit = useCallback(
    (id: string) => {
      navigate(`/registry/vehicles/${id}/edit`);
    },
    [navigate]
  );

  const handleVehicleDelete = useCallback(
    async (id: string) => {
      if (
        await confirm({
          message: t('registry.confirm.deleteVehicle'),
          confirmLabel: t('common.delete'),
          variant: 'danger',
        })
      ) {
        try {
          await deleteVehicleMutation.mutateAsync(id);
          showToast?.({
            type: 'success',
            title: t('registry.toast.vehicleDeleted'),
            message: t('registry.toast.vehicleDeletedBody'),
          });
        } catch (error) {
          // Keep the console trace for diagnostics, but always surface the
          // failure via a persistent error toast (with the server's message
          // when we have one) so a failed delete can never look successful.
          console.error('Failed to delete vehicle registration:', error);
          showToast?.({
            type: 'error',
            title: t('registry.toast.vehicleDeleteFailed'),
            message:
              error instanceof Error ? error.message : t('registry.toast.vehicleDeleteFailedBody'),
          });
        }
      }
    },
    [deleteVehicleMutation, confirm, t, showToast]
  );

  const handleVehicleReview = useCallback(
    (id: string) => {
      // Open the approve/reject modal (see handlePetReview) instead of the old
      // Approve-only confirm flow.
      const reg = vehiclesData?.items.find((v) => v.id === id);
      setReviewTarget({ type: 'vehicle', id, name: reg?.licensePlate ?? '' });
    },
    [vehiclesData]
  );

  const handleVehicleCreate = useCallback(() => {
    navigate('/registry/vehicles/new');
  }, [navigate]);

  // Unified submit for the review modal: runs the right mutation with the
  // chosen outcome. `approve=false` carries the mandatory rejectionReason the
  // modal collects, so the reject path is wired end-to-end to the API.
  const handleReviewSubmit = useCallback(
    async (approve: boolean, rejectionReason?: string) => {
      if (!reviewTarget) return;
      const { type, id } = reviewTarget;
      const mutation = type === 'pet' ? reviewPetMutation : reviewVehicleMutation;
      const keys =
        type === 'pet'
          ? {
              success: 'registry.toast.petReviewed',
              successBody: 'registry.toast.petReviewedBody',
              failed: 'registry.toast.petReviewFailed',
              failedBody: 'registry.toast.petReviewFailedBody',
            }
          : {
              success: 'registry.toast.vehicleReviewed',
              successBody: 'registry.toast.vehicleReviewedBody',
              failed: 'registry.toast.vehicleReviewFailed',
              failedBody: 'registry.toast.vehicleReviewFailedBody',
            };
      try {
        await mutation.mutateAsync({
          id,
          data: approve ? { approve: true } : { approve: false, rejectionReason },
        });
        showToast?.({
          type: 'success',
          title: t(keys.success),
          message: t(keys.successBody),
        });
        setReviewTarget(null);
      } catch (error) {
        // Keep the console trace for diagnostics, but always surface the
        // failure via a persistent error toast (with the server's message
        // when we have one) so a failed review can never look successful. The
        // modal stays open so the manager can retry.
        console.error(`Failed to review ${type} registration:`, error);
        showToast?.({
          type: 'error',
          title: t(keys.failed),
          message: error instanceof Error ? error.message : t(keys.failedBody),
        });
      }
    },
    [reviewTarget, reviewPetMutation, reviewVehicleMutation, showToast, t]
  );

  // Transform API response to component format
  const petListData = petsData
    ? {
        registrations: petsData.items,
        total: petsData.total,
        page: petsData.page,
        pageSize: petsData.pageSize,
      }
    : {
        registrations: [],
        total: 0,
        page: 1,
        pageSize,
      };

  const vehicleListData = vehiclesData
    ? {
        registrations: vehiclesData.items,
        total: vehiclesData.total,
        page: vehiclesData.page,
        pageSize: vehiclesData.pageSize,
      }
    : {
        registrations: [],
        total: 0,
        page: 1,
        pageSize,
      };

  return (
    <div className="max-w-7xl mx-auto px-4 sm:px-6 lg:px-8 py-8">
      <div className="mb-8">
        <h1 className="text-3xl font-bold text-gray-900">{t('registry.page.title')}</h1>
        <p className="mt-2 text-gray-600">{t('registry.page.subtitle')}</p>
      </div>

      {/* Tabs */}
      <div className="border-b border-gray-200 mb-6">
        <nav className="-mb-px flex space-x-8">
          <button
            type="button"
            onClick={() => setActiveTab('pets')}
            className={`${
              activeTab === 'pets'
                ? 'border-blue-500 text-blue-600'
                : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300'
            } whitespace-nowrap py-4 px-1 border-b-2 font-medium text-sm transition-colors`}
          >
            <div className="flex items-center gap-2">
              <svg className="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <title>{t('registry.page.tabs.pets')}</title>
                <path
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  strokeWidth={2}
                  d="M14.828 14.828a4 4 0 01-5.656 0M9 10h.01M15 10h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"
                />
              </svg>
              {t('registry.page.tabs.pets')}
              {petsData?.total ? (
                <span className="ml-1 px-2 py-0.5 text-xs bg-gray-100 text-gray-600 rounded-full">
                  {petsData.total}
                </span>
              ) : null}
            </div>
          </button>
          <button
            type="button"
            onClick={() => setActiveTab('vehicles')}
            className={`${
              activeTab === 'vehicles'
                ? 'border-blue-500 text-blue-600'
                : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300'
            } whitespace-nowrap py-4 px-1 border-b-2 font-medium text-sm transition-colors`}
          >
            <div className="flex items-center gap-2">
              <svg className="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <title>{t('registry.page.tabs.vehicles')}</title>
                <path
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  strokeWidth={2}
                  d="M8 7v8a2 2 0 002 2h6M8 7V5a2 2 0 012-2h4.586a1 1 0 01.707.293l4.414 4.414a1 1 0 01.293.707V15a2 2 0 01-2 2h-2M8 7H6a2 2 0 00-2 2v10a2 2 0 002 2h8a2 2 0 002-2v-2"
                />
              </svg>
              {t('registry.page.tabs.vehicles')}
              {vehiclesData?.total ? (
                <span className="ml-1 px-2 py-0.5 text-xs bg-gray-100 text-gray-600 rounded-full">
                  {vehiclesData.total}
                </span>
              ) : null}
            </div>
          </button>
        </nav>
      </div>

      {/* Error display */}
      {(petsError || vehiclesError) && (
        <div className="mb-6 p-4 bg-red-50 border border-red-200 rounded-lg">
          <p className="text-sm text-red-700">{t('registry.page.loadError')}</p>
        </div>
      )}

      {/* Tab Content */}
      <div className="bg-white rounded-lg shadow-sm border border-gray-200 p-6">
        {activeTab === 'pets' && (
          <PetRegistrationList
            registrations={petListData.registrations}
            total={petListData.total}
            page={petListData.page}
            pageSize={petListData.pageSize}
            onPageChange={handlePetPageChange}
            onStatusFilter={handlePetStatusFilter}
            onSearchChange={handlePetSearchChange}
            onView={handlePetView}
            onEdit={handlePetEdit}
            onDelete={handlePetDelete}
            onReview={handlePetReview}
            onCreate={handlePetCreate}
            isLoading={petsLoading}
          />
        )}

        {activeTab === 'vehicles' && (
          <VehicleRegistrationList
            registrations={vehicleListData.registrations}
            total={vehicleListData.total}
            page={vehicleListData.page}
            pageSize={vehicleListData.pageSize}
            onPageChange={handleVehiclePageChange}
            onStatusFilter={handleVehicleStatusFilter}
            onSearchChange={handleVehicleSearchChange}
            onView={handleVehicleView}
            onEdit={handleVehicleEdit}
            onDelete={handleVehicleDelete}
            onReview={handleVehicleReview}
            onCreate={handleVehicleCreate}
            isLoading={vehiclesLoading}
          />
        )}
      </div>

      {reviewTarget && (
        <ReviewRegistrationModal
          registrationType={reviewTarget.type}
          registrationName={reviewTarget.name}
          isOpen
          onClose={() => setReviewTarget(null)}
          onApprove={() => handleReviewSubmit(true)}
          onReject={(reason) => handleReviewSubmit(false, reason)}
          isSubmitting={reviewPetMutation.isPending || reviewVehicleMutation.isPending}
        />
      )}
      {confirmDialog}
    </div>
  );
}
