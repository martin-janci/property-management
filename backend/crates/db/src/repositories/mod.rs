//! Repository pattern implementations.
//! Each repository handles database operations for a specific domain.

pub mod accounting;
// ACC Invoicing/Accounting MVP — per-epic repository files (one file per coder).
pub mod acc_accounts;
pub mod acc_catalog;
pub mod acc_config;
pub mod acc_contacts;
pub mod acc_invoicing;
pub mod acc_platform;
pub mod accounting_provider;
pub mod accounting_test;
pub mod agency_branding;
#[cfg(test)]
pub mod agency_branding_test;
pub mod agency_domain;
pub mod announcement;
pub mod audit_log;
pub mod building;
pub mod critical_notification;
pub mod data_export;
pub mod data_export_test;
pub mod delegation;
pub mod device_push_token;
pub mod document;
pub mod document_template;
pub mod e_signature_nonce;
pub mod facility;
pub mod fault;
pub mod feature_flag;
pub mod feedback;
pub mod financial;
pub mod granular_notification;
pub mod granular_notification_test;
pub mod health_monitoring;
pub mod help;
pub mod layout;
pub mod membership;
pub mod membership_test;
pub mod messaging;
pub mod meter;
pub mod mobile_config;
pub mod notification_event;
pub mod notification_preference;
pub mod oauth;
pub mod oauth_token_event;
pub mod onboarding;
pub mod organization;
pub mod organization_member;
pub mod password_reset;
pub mod person_month;
pub mod person_month_submissions;
pub mod platform_admin;
pub mod portal_password_reset;
pub mod role;
pub mod session;
pub mod signature_request;
pub mod system_announcement;
pub mod two_factor_auth;
pub mod unit;
pub mod unit_resident;
pub mod user;
pub mod user_invite;
pub mod vote;

// Epic 13: AI Assistant & Automation
pub mod ai_chat;
pub mod equipment;
pub mod sentiment;
pub mod workflow;

// Epic 14: IoT & Smart Building
pub mod sensor;

// Epic 15: Property Listings & Multi-Portal Sync
pub mod listing;

// Epic 16: Portal Search & Discovery
pub mod portal;

// Epic 17: Agency & Realtor Management
pub mod agency;

// Epic 18: Short-Term Rental Integration
pub mod rental;

pub use accounting::AccountingRepository;
// ACC Invoicing/Accounting MVP — repository re-exports.
pub use acc_accounts::{AccAccountsRepository, AccCompanyAccess};
pub use acc_catalog::AccCatalogRepository;
pub use acc_config::AccConfigRepository;
pub use acc_contacts::AccContactsRepository;
pub use acc_invoicing::AccInvoicingRepository;
pub use acc_platform::AccPlatformRepository;
pub use accounting_provider::AccountingProviderRepository;
pub use ai_chat::AiChatRepository;
pub use equipment::EquipmentRepository;
pub use sentiment::SentimentRepository;
pub use workflow::{WorkflowRepository, MAX_RETRY_COUNT, MAX_RETRY_DELAY_SECONDS};

// Epic 14: IoT & Smart Building
pub use sensor::SensorRepository;

pub use agency_branding::AgencyBrandingRepository;
pub use agency_domain::{
    AgencyDomainCacheInvalidator, AgencyDomainRepository, NoopDomainCacheInvalidator,
};
pub use announcement::AnnouncementRepository;
pub use audit_log::AuditLogRepository;
pub use building::BuildingRepository;
pub use critical_notification::CriticalNotificationRepository;
pub use data_export::DataExportRepository;
pub use delegation::DelegationRepository;
pub use device_push_token::DevicePushTokenRepository;
pub use document::DocumentRepository;
pub use document_template::DocumentTemplateRepository;
pub use e_signature_nonce::{
    ConsumeOutcome, ESignatureNonceRepository, NonceState, RecordNonceError,
};
pub use facility::FacilityRepository;
pub use fault::FaultRepository;
pub use feature_flag::{
    FeatureFlagRepository, FeatureFlagWithCount, FeatureFlagWithOverrides, ResolvedFeatureFlag,
};
pub use feedback::{FeedbackRecord, FeedbackRepository, NewFeedback};
pub use financial::{FinancialRepository, PaymentListFilter};
pub use granular_notification::{
    GranularNotificationRepository, InactiveDigestCandidate, PendingDigestEmail,
};
pub use health_monitoring::{
    CurrentMetric, HealthDashboard, HealthMonitoringRepository, MetricDataPoint, MetricHistory,
    MetricStats, MetricStatus,
};
pub use help::{FaqEntry, HelpArticle, HelpCategory, HelpRepository, Tooltip};
pub use layout::{LayoutChangeEventKind, LayoutPublishError, LayoutRepository};
pub use membership::MembershipRepository;
pub use messaging::MessagingRepository;
pub use meter::MeterRepository;
pub use mobile_config::{MobileConfig, MobileConfigPatch, MobileConfigRepository};
pub use notification_event::{total_counts, NotificationEventRepository};
pub use notification_preference::NotificationPreferenceRepository;
pub use oauth::OAuthRepository;
pub use oauth_token_event::OAuthTokenEventRepository;
pub use onboarding::{
    OnboardingRepository, OnboardingTour, TourStep, TourWithProgress, UserOnboardingProgress,
};
pub use organization::OrganizationRepository;
pub use organization_member::OrganizationMemberRepository;
pub use password_reset::PasswordResetRepository;
pub use person_month::PersonMonthRepository;
pub use platform_admin::{
    PlatformAdminRepository, PlatformStats, SupportActivityLog, SupportData,
    SupportDataViewedProps, SupportSessionsRevokedProps, SupportToolingEventKind,
    SupportToolingEventRow, SupportUserInfo, SupportUserMembership, SupportUserSearchedProps,
    SupportUserSession,
};
pub use portal_password_reset::PortalPasswordResetRepository;
pub use role::RoleRepository;
pub use session::SessionRepository;
pub use signature_request::SignatureRequestRepository;
pub use system_announcement::{ActiveAnnouncement, SystemAnnouncementRepository};
pub use two_factor_auth::TwoFactorAuthRepository;
pub use unit::UnitRepository;
pub use unit_resident::UnitResidentRepository;
pub use user::UserRepository;
pub use user_invite::{ConsumeInviteOutcome, UserInviteRepository};
pub use vote::VoteRepository;

// Epic 15: Property Listings & Multi-Portal Sync
pub use listing::ListingRepository;

// Epic 16: Portal Search & Discovery
pub use portal::PortalRepository;

// Epic 17: Agency & Realtor Management
pub use agency::AgencyRepository;

// Epic 18: Short-Term Rental Integration
pub use rental::RentalRepository;

// Epic 19: Lease Management & Tenant Screening
pub mod lease;

pub use lease::LeaseRepository;

// Epic 20: Maintenance Scheduling & Work Orders
pub mod work_order;

pub use work_order::WorkOrderRepository;

// Epic 21: Supplier & Vendor Management
pub mod vendor;

pub use vendor::VendorRepository;

// Epic 22: Insurance Management
pub mod insurance;

pub use insurance::InsuranceRepository;

// Epic 23: Emergency Management
pub mod emergency;

pub use emergency::EmergencyRepository;

// Epic 24: Budget & Financial Planning
pub mod budget;

pub use budget::BudgetRepository;

// Epic 25: Legal Document & Compliance
pub mod legal;

pub use legal::LegalRepository;

// Epic 26: Platform Subscription & Billing
pub mod subscription;

pub use subscription::SubscriptionRepository;

// Epic 30: Government Portal Integration
pub mod government_portal;

pub use government_portal::GovernmentPortalRepository;

// Epics 31-34: Reality Portal Professional
pub mod reality_portal;

pub use reality_portal::{
    FavoriteAlertReadOutcome, FavoriteError, RealityPortalRepository, SavedSearchError,
    MAX_SAVED_SEARCHES_PER_USER,
};

// Epic 37: Community & Social Features
pub mod community;

pub use community::CommunityRepository;

// Epic 38: Workflow Automation
pub mod automation;

// Epic 54: Forms Management
pub mod form;

// Epic 58: Package & Visitor Management
pub mod package_visitor;

pub use automation::AutomationRepository;

// Epic 54: Forms Management
pub use form::FormRepository;

// Epic 58: Package & Visitor Management
pub use package_visitor::PackageVisitorRepository;

// Epic 59: News & Media Management
pub mod news_article;

pub use news_article::NewsArticleRepository;

// Epic 61: External Integrations Suite
pub mod integration;

pub use integration::IntegrationRepository;

// Epic 66: Platform Migration & Data Import
pub mod migration;

pub use migration::MigrationRepository;

// Epic 65: Energy & Sustainability Tracking
pub mod energy;

pub use energy::EnergyRepository;

// Epic 64: Advanced AI & LLM Capabilities
pub mod llm_document;
// Story 84.5: pgvector RAG retrieval-quality observability.
pub mod rag_metrics;

pub use llm_document::LlmDocumentRepository;

// Epic 57: Pet & Vehicle Registry
pub mod registry;

pub use registry::RegistryRepository;

// Epic 73: Infrastructure & Operations
pub mod operations;

pub use operations::OperationsRepository;

// Epic 74: Owner Investment Analytics
pub mod owner_analytics;

pub use owner_analytics::OwnerAnalyticsRepository;

// Epic 77: Dispute Resolution
pub mod dispute;

pub use dispute::{DisputeChild, DisputeRepository, UpdateAttendanceData, UpdateSessionData};

// Epic 71: Background Jobs Infrastructure (Phase 1.3)
pub mod background_jobs;

pub use background_jobs::BackgroundJobRepository;

// Epic 89: Feature Flags & Health Monitoring
pub mod infrastructure;

pub use infrastructure::InfrastructureRepository;

// Epic 94: Workflow Execution Engine
pub mod workflow_templates;

pub use workflow_templates::WorkflowTemplateRepository;

// Epic 100: Enhanced Due Diligence (AML/DSA Compliance)
pub mod edd;

pub use edd::{EddRepository, EddStatistics};

// Epic 67: DSA Compliance & Content Moderation
pub mod compliance;

pub use compliance::{
    ComplianceRepository, ModerationQueueStats, PriorityCount, ViolationTypeCount,
};

// Epic 108: Feature Packages & Bundles
pub mod feature_package;

pub use feature_package::FeaturePackageRepository;

// Epic 109: User Type Feature Experience
pub mod feature_analytics;

pub use feature_analytics::FeatureAnalyticsRepository;

// UC-12: Utility Outages
pub mod outage;

pub use outage::OutageRepository;

// Epic 132: Dynamic Rent Pricing & Market Analytics
pub mod market_pricing;
#[cfg(test)]
mod market_pricing_test;

pub use market_pricing::MarketPricingRepository;

// Epic 133: AI Lease Abstraction & Document Intelligence
pub mod lease_abstraction;

pub use lease_abstraction::LeaseAbstractionRepository;

// Epic 134: Predictive Maintenance & Equipment Intelligence
pub mod predictive_maintenance;

pub use predictive_maintenance::PredictiveMaintenanceRepository;

// Epic 140: Multi-Property Portfolio Analytics
pub mod portfolio_analytics;

pub use portfolio_analytics::PortfolioAnalyticsRepository;

// Epic 135: Enhanced Tenant Screening with AI Risk Scoring
pub mod enhanced_tenant_screening;

pub use enhanced_tenant_screening::EnhancedTenantScreeningRepository;

// Epic 136: ESG Reporting Dashboard
pub mod esg_reporting;

pub use esg_reporting::EsgReportingRepository;

// Epic 137: Smart Building Certification
pub mod building_certification;

pub use building_certification::BuildingCertificationRepository;

// Epic 138: Automated Property Valuation Model
pub mod property_valuation;

pub use property_valuation::PropertyValuationRepository;

// Epic 139: Investor Portal & ROI Reporting
pub mod investor_portal;

pub use investor_portal::InvestorPortalRepository;

// Epic 141: Reserve Fund Management
pub mod reserve_funds;

pub use reserve_funds::ReserveFundRepository;

// Epic 142: Violation Tracking & Enforcement
pub mod violations;
#[cfg(test)]
mod violations_test;

pub use violations::ViolationRepository;

// Epic 143: Board Meeting Management
pub mod board_meetings;

pub use board_meetings::BoardMeetingRepository;

// Epic 144: Portfolio Performance Analytics
pub mod portfolio_performance;

pub use portfolio_performance::PortfolioPerformanceRepository;

// Epic 145: Multi-Currency & Cross-Border Support
pub mod multi_currency;

pub use multi_currency::MultiCurrencyRepository;

// Epic 150: API Ecosystem Expansion
pub mod api_ecosystem;

pub use api_ecosystem::ApiEcosystemRepository;

// Epic 68: Service Provider Marketplace
pub mod marketplace;

pub use marketplace::MarketplaceRepository;

// Phase 3: Hosting & Theming — per-tenant feature flags + kill switches.
pub mod tenant_feature_flag;

pub use tenant_feature_flag::TenantFeatureFlagRepository;

// Phase 2.5 (N1): unified write path for portal/public users that mirrors
// to BOTH `users` and `portal_users` so Phase 2's "one identity per human"
// invariant actually holds for updates and SSO upserts (not just inserts).
pub mod unified_portal_user;

pub use unified_portal_user::{UnifiedPortalError, UnifiedPortalUserRepo, UpdateProfile};

// Epic 81: Report Schedule Management & Execution History
pub mod report_schedule;

pub use report_schedule::ReportScheduleRepository;

// Epic 146: Data Residency Controls
pub mod data_residency;

pub use data_residency::DataResidencyRepository;

// Epic 72: Regional Legal Compliance
pub mod regional_compliance;

pub use regional_compliance::RegionalComplianceRepository;
