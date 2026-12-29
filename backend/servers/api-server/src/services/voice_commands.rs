//! Voice command processing service (Epic 93: Voice Assistant & OAuth Completion).
//!
//! Story 93.2: Voice Command Processing
//! - Command parsing and intent detection
//! - Action execution (report fault, check balance, etc.)
//! - Spoken response generation

use db::models::{
    fault_category, voice_intent, CreateFault, ParsedVoiceCommand, VoiceActionResult,
    VoiceAssistantDevice, VoiceCard, VoiceCommandHistory,
};
use db::repositories::{
    AnnouncementRepository, FaultRepository, LlmDocumentRepository, MeterRepository,
    OrganizationRepository, UnitRepository,
};
use serde_json::json;
use sqlx::PgConnection;
use std::time::Instant;
use thiserror::Error;
use uuid::Uuid;

/// Voice command processing errors.
#[derive(Debug, Error)]
pub enum VoiceCommandError {
    #[error("Device not found: {0}")]
    DeviceNotFound(Uuid),

    #[error("Device not linked to user")]
    DeviceNotLinked,

    #[error("Invalid intent: {0}")]
    InvalidIntent(String),

    #[error("Missing required slot: {0}")]
    MissingSlot(String),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("Action failed: {0}")]
    ActionFailed(String),

    #[error("Unauthorized: {0}")]
    Unauthorized(String),
}

/// Voice command processor for handling voice assistant requests.
#[derive(Clone)]
pub struct VoiceCommandProcessor {
    llm_document_repo: LlmDocumentRepository,
    fault_repo: FaultRepository,
    unit_repo: UnitRepository,
    announcement_repo: AnnouncementRepository,
    meter_repo: MeterRepository,
    organization_repo: OrganizationRepository,
}

impl VoiceCommandProcessor {
    /// Create a new voice command processor.
    pub fn new(
        llm_document_repo: LlmDocumentRepository,
        fault_repo: FaultRepository,
        unit_repo: UnitRepository,
        announcement_repo: AnnouncementRepository,
        meter_repo: MeterRepository,
        organization_repo: OrganizationRepository,
    ) -> Self {
        Self {
            llm_document_repo,
            fault_repo,
            unit_repo,
            announcement_repo,
            meter_repo,
            organization_repo,
        }
    }

    /// Parse a voice command to extract intent and slots.
    pub fn parse_command(&self, raw_text: &str, locale: &str) -> ParsedVoiceCommand {
        let text_lower = raw_text.to_lowercase();
        let language = Self::extract_language(locale);

        // Simple intent detection based on keywords
        let (intent, confidence, slots) = if text_lower.contains("balance")
            || text_lower.contains("owe")
            || text_lower.contains("payment")
            || text_lower.contains("zostatok")
            || text_lower.contains("platba")
        {
            (voice_intent::CHECK_BALANCE.to_string(), 0.9, json!({}))
        } else if text_lower.contains("fault")
            || text_lower.contains("problem")
            || text_lower.contains("issue")
            || text_lower.contains("broken")
            || text_lower.contains("porucha")
        {
            // Try to extract fault description
            let description = Self::extract_fault_description(&text_lower);
            (
                voice_intent::REPORT_FAULT.to_string(),
                0.85,
                json!({ "description": description }),
            )
        } else if text_lower.contains("announcement")
            || text_lower.contains("news")
            || text_lower.contains("message")
            || text_lower.contains("oznam")
            || text_lower.contains("sprav")
        {
            (
                voice_intent::CHECK_ANNOUNCEMENTS.to_string(),
                0.9,
                json!({}),
            )
        } else if text_lower.contains("book")
            || text_lower.contains("reserve")
            || text_lower.contains("facility")
            || text_lower.contains("room")
            || text_lower.contains("rezerv")
            || text_lower.contains("miestnos")
        {
            (voice_intent::BOOK_FACILITY.to_string(), 0.8, json!({}))
        } else if text_lower.contains("meter")
            || text_lower.contains("reading")
            || text_lower.contains("consumption")
            || text_lower.contains("meranie")
            || text_lower.contains("spotreba")
        {
            (voice_intent::CHECK_METER.to_string(), 0.85, json!({}))
        } else if text_lower.contains("contact")
            || text_lower.contains("manager")
            || text_lower.contains("speak")
            || text_lower.contains("kontakt")
            || text_lower.contains("spravca")
        {
            (voice_intent::CONTACT_MANAGER.to_string(), 0.9, json!({}))
        } else if text_lower.contains("help")
            || text_lower.contains("what can")
            || text_lower.contains("pomoc")
            || text_lower.contains("co mozes")
        {
            (voice_intent::GET_HELP.to_string(), 0.95, json!({}))
        } else {
            // Unknown intent - provide help
            (voice_intent::GET_HELP.to_string(), 0.5, json!({}))
        };

        ParsedVoiceCommand {
            raw_text: raw_text.to_string(),
            intent,
            confidence,
            slots,
            language,
        }
    }

    /// Execute a voice command action.
    ///
    /// `conn` is threaded through so intents that mutate state (e.g.
    /// [`voice_intent::REPORT_FAULT`]) can persist through the caller's
    /// RLS-scoped connection.
    pub async fn execute_action(
        &self,
        conn: &mut PgConnection,
        device: &VoiceAssistantDevice,
        parsed: &ParsedVoiceCommand,
    ) -> Result<VoiceActionResult, VoiceCommandError> {
        match parsed.intent.as_str() {
            voice_intent::CHECK_BALANCE => self.action_check_balance(device, parsed).await,
            voice_intent::REPORT_FAULT => self.action_report_fault(conn, device, parsed).await,
            voice_intent::CHECK_ANNOUNCEMENTS => {
                self.action_check_announcements(conn, device, parsed).await
            }
            voice_intent::BOOK_FACILITY => self.action_book_facility(device, parsed).await,
            voice_intent::CHECK_METER => self.action_check_meter(conn, device, parsed).await,
            voice_intent::CONTACT_MANAGER => {
                self.action_contact_manager(conn, device, parsed).await
            }
            voice_intent::GET_HELP => self.action_get_help(device, parsed).await,
            _ => Err(VoiceCommandError::InvalidIntent(parsed.intent.clone())),
        }
    }

    /// Process a complete voice command from device ID to response.
    ///
    /// PAP-108 (PAP-80): the repository is stateless, so the caller supplies
    /// the connection — in webhook handlers this is the `RlsConnection`'s
    /// context-set connection (`&mut **rls.conn()`).
    pub async fn process_command(
        &self,
        conn: &mut PgConnection,
        device_id: Uuid,
        command_text: &str,
        locale: &str,
    ) -> Result<(VoiceActionResult, VoiceCommandHistory), VoiceCommandError> {
        let start_time = Instant::now();

        // Find the device
        let device = self
            .llm_document_repo
            .find_voice_device(&mut *conn, device_id)
            .await?
            .ok_or(VoiceCommandError::DeviceNotFound(device_id))?;

        if !device.is_active {
            return Err(VoiceCommandError::DeviceNotLinked);
        }

        // Parse the command
        let parsed = self.parse_command(command_text, locale);

        // Execute the action
        let result = self.execute_action(&mut *conn, &device, &parsed).await;

        let processing_time_ms = start_time.elapsed().as_millis() as i32;

        // Record the command in history
        let (success, error_message, response_text) = match &result {
            Ok(r) => (r.success, None, r.response_text.clone()),
            Err(e) => (false, Some(e.to_string()), format!("Error: {}", e)),
        };

        let history = self
            .llm_document_repo
            .create_voice_command(
                &mut *conn,
                device_id,
                device.user_id,
                command_text,
                Some(&parsed.intent),
                &response_text,
                result.as_ref().ok().map(|r| r.action_type.as_str()),
                success,
                error_message.as_deref(),
                processing_time_ms,
            )
            .await?;

        // Update device last used timestamp. This is a best-effort side
        // effect — a stale `last_used_at` must not fail an otherwise-successful
        // voice command — but the error must never be silently swallowed.
        Self::record_last_used_update(
            device_id,
            self.llm_document_repo
                .update_voice_device_last_used(&mut *conn, device_id)
                .await,
        );

        Ok((
            result.unwrap_or_else(|e| VoiceActionResult {
                success: false,
                action_type: "error".to_string(),
                response_text: self.localized_error(&parsed.language, &e.to_string()),
                ssml: None,
                card: None,
                should_end_session: true,
                data: None,
            }),
            history,
        ))
    }

    /// Record the outcome of the best-effort "last used" timestamp bump.
    ///
    /// The update is non-critical (a stale `last_used_at` must not fail a voice
    /// command that otherwise succeeded), but a failure must never be silently
    /// swallowed: surface it as a WARN so a degraded device-tracking path is
    /// observable in the logs, mirroring the best-effort logging pattern used
    /// across the notification services.
    fn record_last_used_update(device_id: Uuid, result: Result<(), sqlx::Error>) {
        if let Err(e) = result {
            tracing::warn!(
                device_id = %device_id,
                error = %e,
                "Failed to update voice device last-used timestamp"
            );
        }
    }

    // =========================================================================
    // Action Handlers
    // =========================================================================

    async fn action_check_balance(
        &self,
        _device: &VoiceAssistantDevice,
        parsed: &ParsedVoiceCommand,
    ) -> Result<VoiceActionResult, VoiceCommandError> {
        // No financial repository is wired into the voice processor yet, so
        // there is no real balance to report. This used to fabricate a
        // "your balance is zero" success response on this live webhook path
        // (code review: fabricated success) — a resident could be told they
        // owe nothing when the actual balance was never queried. Fail
        // honestly instead: tell the caller the feature isn't available yet
        // rather than making up a number.
        let response = match parsed.language.as_str() {
            "sk" => "Kontrola zostatku hlasom momentalne nie je dostupna. Prosim, pouzite mobilnu aplikaciu alebo webovy portal.",
            "cs" => "Kontrola zustatku hlasem momentalne neni dostupna. Prosim, pouzijte mobilni aplikaci nebo webovy portal.",
            _ => "Balance checking is not yet available via voice assistant. Please use the mobile app or web portal.",
        };

        Ok(VoiceActionResult {
            success: false,
            action_type: voice_intent::CHECK_BALANCE.to_string(),
            response_text: response.to_string(),
            ssml: Some(format!("<speak>{}</speak>", response)),
            card: None,
            should_end_session: true,
            data: None,
        })
    }

    async fn action_report_fault(
        &self,
        conn: &mut PgConnection,
        device: &VoiceAssistantDevice,
        parsed: &ParsedVoiceCommand,
    ) -> Result<VoiceActionResult, VoiceCommandError> {
        let description = parsed
            .slots
            .get("description")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Issue reported via voice assistant")
            .to_string();

        // A fault must be anchored to a building. The voice device is linked to
        // a unit; resolve its building so the persisted fault lands in the right
        // tenant scope (RLS is enforced through the caller's `conn`).
        let unit_id = device.unit_id.ok_or_else(|| {
            VoiceCommandError::ActionFailed(
                "voice device is not linked to a unit; cannot file a fault".to_string(),
            )
        })?;
        let unit = self
            .unit_repo
            .find_by_id_rls(&mut *conn, unit_id)
            .await?
            .ok_or_else(|| VoiceCommandError::ActionFailed(format!("unit {unit_id} not found")))?;

        // Persist the fault via the shared repository so it actually exists and
        // the returned ticket number references a real row (previously this
        // handler fabricated a throwaway UUID and never wrote anything).
        let create = CreateFault {
            organization_id: device.organization_id,
            building_id: unit.building_id,
            unit_id: Some(unit_id),
            reporter_id: device.user_id,
            title: Self::build_fault_title(&description),
            description: description.clone(),
            location_description: None,
            category: fault_category::OTHER.to_string(),
            priority: None,
            idempotency_key: None,
        };
        create
            .validate()
            .map_err(|e| VoiceCommandError::ActionFailed(e.to_string()))?;

        let fault = self.fault_repo.create_rls(&mut *conn, create).await?;
        let fault_id = fault.id;

        let response = match parsed.language.as_str() {
            "sk" => format!(
                "Porucha bola nahlasena. Cislo tiketu je {}. Spravca bude coskoro kontaktovany.",
                &fault_id.to_string()[..8]
            ),
            "cs" => format!(
                "Porucha byla nahlasena. Cislo tiketu je {}. Spravce bude brzy kontaktovan.",
                &fault_id.to_string()[..8]
            ),
            _ => format!(
                "Fault has been reported. Your ticket number is {}. The manager will be notified shortly.",
                &fault_id.to_string()[..8]
            ),
        };

        Ok(VoiceActionResult {
            success: true,
            action_type: voice_intent::REPORT_FAULT.to_string(),
            response_text: response.clone(),
            ssml: Some(format!("<speak>{}</speak>", response)),
            card: Some(VoiceCard {
                title: self.localize("Fault Reported", &parsed.language),
                content: format!("{}\n\nDescription: {}", response, description),
                image_url: None,
            }),
            should_end_session: true,
            data: Some(json!({
                "fault_id": fault_id,
                "description": description,
                "unit_id": Some(unit_id),
                "building_id": unit.building_id,
                "reported_at": fault.created_at.to_rfc3339()
            })),
        })
    }

    /// Derive a concise fault title from the spoken description, kept well
    /// under `CreateFault`'s 255-character cap and truncated on a UTF-8
    /// character boundary.
    fn build_fault_title(description: &str) -> String {
        const MAX_TITLE_BYTES: usize = 120;
        let trimmed = description.trim();
        if trimmed.is_empty() {
            return "Voice-reported fault".to_string();
        }
        let mut title = String::new();
        for ch in trimmed.chars() {
            if title.len() + ch.len_utf8() > MAX_TITLE_BYTES {
                title.push('…');
                break;
            }
            title.push(ch);
        }
        title
    }

    async fn action_check_announcements(
        &self,
        conn: &mut PgConnection,
        device: &VoiceAssistantDevice,
        parsed: &ParsedVoiceCommand,
    ) -> Result<VoiceActionResult, VoiceCommandError> {
        // Actually query the resident's unread published announcements before
        // answering. This handler used to fabricate a "you have no new
        // announcements" success response with an empty `data` payload without
        // ever consulting a repository (code review: fabricated empty success)
        // — a resident could be told there is nothing new when announcements
        // were never queried. Now we count genuinely-unread announcements on
        // the caller's RLS-scoped connection and only report an empty inbox
        // when the query truly returned zero.
        let unread = self
            .announcement_repo
            .count_unread_rls(&mut *conn, device.organization_id, device.user_id)
            .await?;

        let response = if unread == 0 {
            match parsed.language.as_str() {
                "sk" => "Nemate ziadne nove oznamy.".to_string(),
                "cs" => "Nemate zadna nova oznameni.".to_string(),
                _ => "You have no new announcements.".to_string(),
            }
        } else {
            match parsed.language.as_str() {
                "sk" => format!(
                    "Mate {unread} novych oznamov. Podrobnosti najdete v mobilnej aplikacii alebo na webovom portali."
                ),
                "cs" => format!(
                    "Mate {unread} novych oznameni. Podrobnosti najdete v mobilni aplikaci nebo na webovem portalu."
                ),
                _ => format!(
                    "You have {unread} new announcement(s). Open the mobile app or web portal to read them."
                ),
            }
        };

        Ok(VoiceActionResult {
            success: true,
            action_type: voice_intent::CHECK_ANNOUNCEMENTS.to_string(),
            response_text: response.clone(),
            ssml: Some(format!("<speak>{}</speak>", response)),
            card: Some(VoiceCard {
                title: self.localize("Announcements", &parsed.language),
                content: response.clone(),
                image_url: None,
            }),
            should_end_session: true,
            data: Some(json!({ "unread_count": unread })),
        })
    }

    async fn action_book_facility(
        &self,
        _device: &VoiceAssistantDevice,
        parsed: &ParsedVoiceCommand,
    ) -> Result<VoiceActionResult, VoiceCommandError> {
        // No facility-booking service is wired into the voice processor yet, so
        // no reservation is actually created on this live webhook path. This
        // used to report `success: true` while telling the caller booking "is
        // not yet available" (code review: fabricated success) — a no-op was
        // recorded as a successful action in the command history and surfaced
        // as success to the assistant platform, even though nothing was booked.
        // Fail honestly instead: the booking was neither performed nor possible,
        // so report `success: false` with no fabricated `data` payload.
        let response = match parsed.language.as_str() {
            "sk" => "Rezervacia zariadeni momentalne nie je dostupna cez hlasoveho asistenta. Prosim, pouzite mobilnu aplikaciu alebo webovy portal.",
            "cs" => "Rezervace zarizeni momentalne neni dostupna pres hlasoveho asistenta. Prosim, pouzijte mobilni aplikaci nebo webovy portal.",
            _ => "Facility booking is not yet available via voice assistant. Please use the mobile app or web portal."
        };

        Ok(VoiceActionResult {
            success: false,
            action_type: voice_intent::BOOK_FACILITY.to_string(),
            response_text: response.to_string(),
            ssml: Some(format!("<speak>{}</speak>", response)),
            card: None,
            should_end_session: true,
            data: None,
        })
    }

    async fn action_check_meter(
        &self,
        conn: &mut PgConnection,
        device: &VoiceAssistantDevice,
        parsed: &ParsedVoiceCommand,
    ) -> Result<VoiceActionResult, VoiceCommandError> {
        // Actually query the resident's pending meter readings before
        // answering. This handler used to fabricate a "there are no pending
        // readings" success response with an empty `data` payload without ever
        // consulting a repository (code review: fabricated empty success) — a
        // resident could be told their readings are up to date when the meter
        // state was never queried. The device is linked to a unit; resolve it
        // and count genuinely-pending readings on the caller's RLS-scoped
        // connection, only reporting "nothing pending" when the query truly
        // returned zero.
        let unit_id = device.unit_id.ok_or_else(|| {
            VoiceCommandError::ActionFailed(
                "voice device is not linked to a unit; cannot check meter readings".to_string(),
            )
        })?;

        let pending = self
            .meter_repo
            .get_pending_readings_for_unit_rls(&mut *conn, unit_id)
            .await?;
        let pending_count = pending.len();

        let response = if pending_count == 0 {
            match parsed.language.as_str() {
                "sk" => "Nemate ziadne cakajuce odcitania meracov.".to_string(),
                "cs" => "Nemate zadne cekajici odecty meracu.".to_string(),
                _ => "You have no pending meter readings.".to_string(),
            }
        } else {
            match parsed.language.as_str() {
                "sk" => format!(
                    "Mate {pending_count} cakajucich odcitani meracov. Podrobnosti najdete v mobilnej aplikacii alebo na webovom portali."
                ),
                "cs" => format!(
                    "Mate {pending_count} cekajicich odectu meracu. Podrobnosti najdete v mobilni aplikaci nebo na webovem portalu."
                ),
                _ => format!(
                    "You have {pending_count} pending meter reading(s). Open the mobile app or web portal for details."
                ),
            }
        };

        Ok(VoiceActionResult {
            success: true,
            action_type: voice_intent::CHECK_METER.to_string(),
            response_text: response.clone(),
            ssml: Some(format!("<speak>{}</speak>", response)),
            card: Some(VoiceCard {
                title: self.localize("Meter Readings", &parsed.language),
                content: response.clone(),
                image_url: None,
            }),
            should_end_session: true,
            data: Some(json!({ "pending_count": pending_count })),
        })
    }

    async fn action_contact_manager(
        &self,
        conn: &mut PgConnection,
        device: &VoiceAssistantDevice,
        parsed: &ParsedVoiceCommand,
    ) -> Result<VoiceActionResult, VoiceCommandError> {
        // Surface the organization's real contact email rather than a hardcoded
        // placeholder. This handler previously answered with a fixed
        // `manager@example.com` (code review: voice contact-manager placeholder
        // email) on this live webhook path — a resident asking how to reach
        // their manager was handed an address that routes nowhere. Resolve the
        // device's organization on the caller's RLS-scoped connection and read
        // its genuine `contact_email`; fail honestly if the organization can't
        // be resolved instead of inventing an address.
        let organization = self
            .organization_repo
            .find_by_id_rls(&mut *conn, device.organization_id)
            .await?
            .ok_or_else(|| {
                VoiceCommandError::ActionFailed(format!(
                    "organization {} not found; cannot resolve manager contact",
                    device.organization_id
                ))
            })?;
        let contact_email = organization.contact_email;

        // `contact_email` is `NOT NULL` but has no non-empty CHECK (migration
        // 00004), so an organization can legitimately hold a blank address.
        // Answering `success: true` with an empty email would hand the resident
        // a dead "contact the manager at " line and record the no-op as a
        // successful action in the command history (code review: fabricated
        // success when the underlying operation did not actually succeed). #3511
        // replaced the old hardcoded placeholder with the real `contact_email`
        // but left this blank-email hole open. Fail honestly instead: no usable
        // contact could be resolved, so report `success: false` with no
        // fabricated `data` payload.
        if contact_email.trim().is_empty() {
            let response = match parsed.language.as_str() {
                "sk" => "Kontakt na spravcu momentalne nie je k dispozicii. Prosim, pouzite mobilnu aplikaciu alebo webovy portal.",
                "cs" => "Kontakt na spravce momentalne neni k dispozici. Prosim, pouzijte mobilni aplikaci nebo webovy portal.",
                _ => "A manager contact is not available right now. Please use the mobile app or web portal.",
            };
            return Ok(VoiceActionResult {
                success: false,
                action_type: voice_intent::CONTACT_MANAGER.to_string(),
                response_text: response.to_string(),
                ssml: Some(format!("<speak>{}</speak>", response)),
                card: None,
                should_end_session: true,
                data: None,
            });
        }

        let response = match parsed.language.as_str() {
            "sk" => format!(
                "Spravcu mozete kontaktovat prostrednictvom aplikacie alebo emailom na adrese {contact_email}. Chcete nahlasit poruchu namiesto toho?"
            ),
            "cs" => format!(
                "Spravce muzete kontaktovat prostrednictvim aplikace nebo emailem na adrese {contact_email}. Chcete nahlasit poruchu misto toho?"
            ),
            _ => format!(
                "You can contact the manager through the app or via email at {contact_email}. Would you like to report a fault instead?"
            ),
        };

        Ok(VoiceActionResult {
            success: true,
            action_type: voice_intent::CONTACT_MANAGER.to_string(),
            response_text: response.clone(),
            ssml: Some(format!("<speak>{}</speak>", response)),
            card: Some(VoiceCard {
                title: self.localize("Contact Manager", &parsed.language),
                content: contact_email.clone(),
                image_url: None,
            }),
            should_end_session: false,
            data: Some(json!({
                "manager_email": contact_email
            })),
        })
    }

    async fn action_get_help(
        &self,
        _device: &VoiceAssistantDevice,
        parsed: &ParsedVoiceCommand,
    ) -> Result<VoiceActionResult, VoiceCommandError> {
        let response = match parsed.language.as_str() {
            "sk" => "Mozem vam pomoct s nasledovnym: skontrolovat zostatok, nahlasit poruchu, skontrolovat oznamy, skontrolovat stav meracov, alebo kontaktovat spravcu. Co by ste chceli urobit?",
            "cs" => "Mohu vam pomoct s nasledujicim: zkontrolovat zustatek, nahlasit poruchu, zkontrolovat oznameni, zkontrolovat stav meracu, nebo kontaktovat spravce. Co byste chteli udelat?",
            _ => "I can help you with the following: check your balance, report a fault, check announcements, check meter readings, or contact the manager. What would you like to do?"
        };

        Ok(VoiceActionResult {
            success: true,
            action_type: voice_intent::GET_HELP.to_string(),
            response_text: response.to_string(),
            ssml: Some(format!("<speak>{}</speak>", response)),
            card: Some(VoiceCard {
                title: self.localize("Help", &parsed.language),
                content: self.get_help_card_content(&parsed.language),
                image_url: None,
            }),
            should_end_session: false,
            data: None,
        })
    }

    // =========================================================================
    // Helper Methods
    // =========================================================================

    fn extract_language(locale: &str) -> String {
        // Extract language code from locale (e.g., "en-US" -> "en", "sk-SK" -> "sk")
        locale.split('-').next().unwrap_or("en").to_lowercase()
    }

    fn extract_fault_description(text: &str) -> String {
        // Simple extraction - in production, use NLP/LLM
        let prefixes = [
            "report a fault",
            "report fault",
            "there is a problem with",
            "broken",
            "issue with",
            "problem with",
            "porucha",
            "problem s",
        ];

        for prefix in prefixes {
            if let Some(idx) = text.find(prefix) {
                let description = &text[idx + prefix.len()..];
                let trimmed = description.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }

        "General issue reported via voice".to_string()
    }

    fn localize(&self, key: &str, language: &str) -> String {
        match (key, language) {
            ("Balance", "sk") => "Zostatok".to_string(),
            ("Balance", "cs") => "Zustatek".to_string(),
            ("Fault Reported", "sk") => "Porucha nahlasena".to_string(),
            ("Fault Reported", "cs") => "Porucha nahlasena".to_string(),
            ("Announcements", "sk") => "Oznamy".to_string(),
            ("Announcements", "cs") => "Oznameni".to_string(),
            ("Meter Readings", "sk") => "Odcitanie meracov".to_string(),
            ("Meter Readings", "cs") => "Odecty meracu".to_string(),
            ("Contact Manager", "sk") => "Kontakt na spravcu".to_string(),
            ("Contact Manager", "cs") => "Kontakt na spravce".to_string(),
            ("Help", "sk") => "Pomocnik".to_string(),
            ("Help", "cs") => "Napoveda".to_string(),
            _ => key.to_string(),
        }
    }

    fn localized_error(&self, language: &str, error: &str) -> String {
        match language {
            "sk" => format!(
                "Prepáčte, nastala chyba: {}. Skúste to prosím znova.",
                error
            ),
            "cs" => format!(
                "Promiňte, nastala chyba: {}. Zkuste to prosím znovu.",
                error
            ),
            _ => format!("Sorry, an error occurred: {}. Please try again.", error),
        }
    }

    fn get_help_card_content(&self, language: &str) -> String {
        match language {
            "sk" => "Dostupne prikazy:\n\
                 - Skontroluj zostatok\n\
                 - Nahlas poruchu\n\
                 - Skontroluj oznamy\n\
                 - Skontroluj merace\n\
                 - Kontaktuj spravcu"
                .to_string(),
            "cs" => "Dostupne prikazy:\n\
                 - Zkontroluj zustatek\n\
                 - Nahlas poruchu\n\
                 - Zkontroluj oznameni\n\
                 - Zkontroluj merace\n\
                 - Kontaktuj spravce"
                .to_string(),
            _ => "Available commands:\n\
                 - Check my balance\n\
                 - Report a fault\n\
                 - Check announcements\n\
                 - Check meter readings\n\
                 - Contact manager"
                .to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_processor() -> VoiceCommandProcessor {
        // Use a dummy pool - parse_command doesn't hit the database
        let pool = sqlx::PgPool::connect_lazy("postgres://localhost/test").unwrap();
        VoiceCommandProcessor::new(
            LlmDocumentRepository::new(pool.clone()),
            FaultRepository::new(pool.clone()),
            UnitRepository::new(pool.clone()),
            AnnouncementRepository::new(pool.clone()),
            MeterRepository::new(pool.clone()),
            OrganizationRepository::new(pool),
        )
    }

    fn processor_with_pool(pool: sqlx::PgPool) -> VoiceCommandProcessor {
        VoiceCommandProcessor::new(
            LlmDocumentRepository::new(pool.clone()),
            FaultRepository::new(pool.clone()),
            UnitRepository::new(pool.clone()),
            AnnouncementRepository::new(pool.clone()),
            MeterRepository::new(pool.clone()),
            OrganizationRepository::new(pool),
        )
    }

    /// Build an in-memory linked, active voice device pointing at the given
    /// tenant graph. `execute_action` only reads `organization_id`, `user_id`
    /// and `unit_id`, so no device row needs to exist for the report-fault path.
    fn make_device(org_id: Uuid, user_id: Uuid, unit_id: Option<Uuid>) -> VoiceAssistantDevice {
        let now = chrono::Utc::now();
        VoiceAssistantDevice {
            id: Uuid::new_v4(),
            organization_id: org_id,
            user_id,
            unit_id,
            platform: "alexa".to_string(),
            device_id: "test-device".to_string(),
            device_name: None,
            linked_at: now,
            last_used_at: None,
            access_token_encrypted: None,
            refresh_token_encrypted: None,
            token_expires_at: None,
            is_active: true,
            capabilities: json!([]),
            access_token_hash: None,
            created_at: now,
            updated_at: now,
        }
    }

    async fn seed_org(pool: &sqlx::PgPool, slug: &str) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO organizations (name, slug, contact_email, status)
            VALUES ($1, $2, $3, 'active') RETURNING id
            "#,
        )
        .bind(format!("Voice Org {slug}"))
        .bind(format!("voice-{slug}"))
        .bind(format!("{slug}@voice.test"))
        .fetch_one(pool)
        .await
        .expect("seed org")
    }

    async fn seed_user(pool: &sqlx::PgPool, email: &str) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO users (email, password_hash, name, status, email_verified_at)
            VALUES ($1, 'test_hash', 'Voice Resident', 'active', NOW())
            RETURNING id
            "#,
        )
        .bind(email)
        .fetch_one(pool)
        .await
        .expect("seed user")
    }

    async fn seed_building(pool: &sqlx::PgPool, org_id: Uuid, slug: &str) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO buildings (organization_id, street, city, postal_code, country)
            VALUES ($1, $2, 'Bratislava', '81101', 'Slovakia') RETURNING id
            "#,
        )
        .bind(org_id)
        .bind(format!("{slug} Street 1"))
        .fetch_one(pool)
        .await
        .expect("seed building")
    }

    async fn seed_unit(pool: &sqlx::PgPool, building_id: Uuid, designation: &str) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO units (building_id, designation, floor)
            VALUES ($1, $2, 1) RETURNING id
            "#,
        )
        .bind(building_id)
        .bind(designation)
        .fetch_one(pool)
        .await
        .expect("seed unit")
    }

    #[tokio::test]
    async fn test_parse_command_balance() {
        let processor = create_test_processor();
        let parsed = processor.parse_command("What is my balance?", "en-US");
        assert_eq!(parsed.intent, voice_intent::CHECK_BALANCE);
        assert!(parsed.confidence > 0.8);
    }

    #[tokio::test]
    async fn test_parse_command_fault() {
        let processor = create_test_processor();
        let parsed = processor.parse_command("Report a fault with the elevator", "en-US");
        assert_eq!(parsed.intent, voice_intent::REPORT_FAULT);
        assert!(parsed.slots.get("description").is_some());
    }

    #[tokio::test]
    async fn test_parse_command_help() {
        let processor = create_test_processor();
        let parsed = processor.parse_command("What can you do?", "en-US");
        assert_eq!(parsed.intent, voice_intent::GET_HELP);
    }

    #[tokio::test]
    async fn test_parse_command_slovak() {
        let processor = create_test_processor();
        let parsed = processor.parse_command("Skontroluj moj zostatok", "sk-SK");
        assert_eq!(parsed.intent, voice_intent::CHECK_BALANCE);
        assert_eq!(parsed.language, "sk");
    }

    /// Regression (code-review: voice check-balance fabricated success): the
    /// handler used to unconditionally report `success: true` with a
    /// hardcoded "your balance is zero" response on this live webhook path,
    /// without ever consulting a financial repository. No balance service is
    /// wired in yet, so it must now fail honestly — `success: false`, no
    /// fabricated `data` (balance/currency), and a response that tells the
    /// caller the feature isn't available rather than inventing a number.
    #[tokio::test]
    async fn test_check_balance_fails_honestly_instead_of_fabricating_success() {
        let processor = create_test_processor();
        let org = Uuid::new_v4();
        let user = Uuid::new_v4();
        let unit = Uuid::new_v4();
        let device = make_device(org, user, Some(unit));
        let parsed = processor.parse_command("What is my balance?", "en-US");

        // action_check_balance doesn't touch the database, so it can be
        // called directly without acquiring a real connection.
        let result = processor
            .action_check_balance(&device, &parsed)
            .await
            .expect("check-balance must not error, it must fail honestly in-band");

        assert!(
            !result.success,
            "check-balance must not report fabricated success"
        );
        assert!(
            result.data.is_none(),
            "no balance/currency data must be fabricated when no financial repository was queried"
        );
        assert!(
            !result.response_text.to_lowercase().contains("zero"),
            "response must not claim a fabricated zero balance"
        );
    }

    /// Regression (code-review: voice book-facility fabricated success): the
    /// handler used to unconditionally report `success: true` while telling the
    /// caller that facility booking "is not yet available via voice assistant".
    /// No booking service is wired in, so nothing was ever reserved — recording
    /// that no-op as a successful action (in the command history and to the
    /// assistant platform) is a false positive. It must now fail honestly:
    /// `success: false` and no fabricated `data` payload, since no reservation
    /// was performed.
    #[tokio::test]
    async fn test_book_facility_fails_honestly_instead_of_fabricating_success() {
        let processor = create_test_processor();
        let org = Uuid::new_v4();
        let user = Uuid::new_v4();
        let unit = Uuid::new_v4();
        let device = make_device(org, user, Some(unit));
        let parsed = processor.parse_command("Book the gym for tomorrow", "en-US");

        // action_book_facility doesn't touch the database, so it can be called
        // directly without acquiring a real connection.
        let result = processor
            .action_book_facility(&device, &parsed)
            .await
            .expect("book-facility must not error, it must fail honestly in-band");

        assert!(
            !result.success,
            "book-facility must not report fabricated success when no reservation was made"
        );
        assert!(
            result.data.is_none(),
            "no booking data must be fabricated when no reservation was performed"
        );
    }

    /// Regression (code-review: voice check-announcements fabricated empty
    /// success): the handler used to unconditionally report "you have no new
    /// announcements" with an empty `data` payload without ever consulting an
    /// announcement repository — a resident could be told there is nothing new
    /// when announcements were never queried. It must now actually query the
    /// resident's unread announcements and only report an empty inbox when the
    /// query genuinely returned zero. Skipped by the offline verify gate (no
    /// DATABASE_URL); runs under backend.yml CI.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_check_announcements_reports_empty_only_when_query_is_empty(pool: sqlx::PgPool) {
        let org = seed_org(&pool, "ann").await;
        let user = seed_user(&pool, "ann@voice.test").await;

        let processor = processor_with_pool(pool.clone());
        let device = make_device(org, user, Some(Uuid::new_v4()));
        let parsed = processor.parse_command("Any new announcements?", "en-US");
        assert_eq!(parsed.intent, voice_intent::CHECK_ANNOUNCEMENTS);

        // With no announcements in the org, the genuine query returns zero and
        // the handler reports a real empty inbox.
        let mut conn = pool.acquire().await.expect("acquire connection");
        let empty = processor
            .action_check_announcements(&mut conn, &device, &parsed)
            .await
            .expect("check-announcements should succeed");
        assert!(empty.success);
        assert_eq!(
            empty.data.as_ref().and_then(|d| d.get("unread_count")),
            Some(&json!(0)),
            "empty-inbox count must reflect the real query result"
        );
        assert!(empty
            .response_text
            .to_lowercase()
            .contains("no new announcements"));

        // Publish an announcement the user has not read; the query must now see
        // it and the handler must report a non-empty inbox.
        sqlx::query(
            r#"
            INSERT INTO announcements
                (organization_id, author_id, title, content, target_type, target_ids, status, published_at)
            VALUES ($1, $2, 'Roof works', 'Scheduled maintenance', 'all', '[]'::jsonb, 'published', NOW())
            "#,
        )
        .bind(org)
        .bind(user)
        .execute(&pool)
        .await
        .expect("insert published announcement");

        let non_empty = processor
            .action_check_announcements(&mut conn, &device, &parsed)
            .await
            .expect("check-announcements should succeed");
        assert!(non_empty.success);
        assert_eq!(
            non_empty.data.as_ref().and_then(|d| d.get("unread_count")),
            Some(&json!(1)),
            "the handler must report the real unread count, not a fabricated empty inbox"
        );
        assert!(!non_empty
            .response_text
            .to_lowercase()
            .contains("no new announcements"));
    }

    /// Regression (code-review: voice check-meter fabricated empty success):
    /// the handler used to unconditionally report "there are no pending
    /// readings" with an empty `data` payload without ever consulting a meter
    /// repository — a resident could be told their readings are up to date when
    /// the meter state was never queried. It must now actually query the
    /// resident's pending readings and only report nothing pending when the
    /// query genuinely returned zero. Skipped by the offline verify gate (no
    /// DATABASE_URL); runs under backend.yml CI.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_check_meter_reports_empty_only_when_query_is_empty(pool: sqlx::PgPool) {
        use db::models::meter::{RegisterMeter, SubmitReading};

        let org = seed_org(&pool, "mtr").await;
        let user = seed_user(&pool, "mtr@voice.test").await;
        let building = seed_building(&pool, org, "MTR").await;
        let unit = seed_unit(&pool, building, "MTR-1").await;

        let processor = processor_with_pool(pool.clone());
        let device = make_device(org, user, Some(unit));
        let parsed = processor.parse_command("Do I have any pending meter readings?", "en-US");
        assert_eq!(parsed.intent, voice_intent::CHECK_METER);

        // With no readings on the unit's meters, the genuine query returns zero
        // and the handler reports a real "nothing pending".
        let mut conn = pool.acquire().await.expect("acquire connection");
        let empty = processor
            .action_check_meter(&mut conn, &device, &parsed)
            .await
            .expect("check-meter should succeed");
        assert!(empty.success);
        assert_eq!(
            empty.data.as_ref().and_then(|d| d.get("pending_count")),
            Some(&json!(0)),
            "empty count must reflect the real query result"
        );
        assert!(empty
            .response_text
            .to_lowercase()
            .contains("no pending meter readings"));

        // Register a meter on the unit and submit a manual reading (which lands
        // in `pending` status). The query must now see it.
        let meter = processor
            .meter_repo
            .register_meter(
                org,
                RegisterMeter {
                    building_id: building,
                    unit_id: Some(unit),
                    meter_number: "MTR-0001".to_string(),
                    meter_type: db::models::meter::MeterType::Water,
                    location: None,
                    description: None,
                    initial_reading: rust_decimal::Decimal::from(0),
                    unit_of_measure: "m3".to_string(),
                    is_shared: false,
                    installed_at: None,
                },
            )
            .await
            .expect("register meter");
        processor
            .meter_repo
            .submit_reading(
                user,
                SubmitReading {
                    meter_id: meter.id,
                    reading: rust_decimal::Decimal::from(42),
                    reading_date: None,
                    reading_time: None,
                    source: db::models::meter::ReadingSource::Manual,
                    photo_url: None,
                },
            )
            .await
            .expect("submit pending reading");

        let non_empty = processor
            .action_check_meter(&mut conn, &device, &parsed)
            .await
            .expect("check-meter should succeed");
        assert!(non_empty.success);
        assert_eq!(
            non_empty.data.as_ref().and_then(|d| d.get("pending_count")),
            Some(&json!(1)),
            "the handler must report the real pending count, not a fabricated empty result"
        );
        assert!(!non_empty
            .response_text
            .to_lowercase()
            .contains("no pending meter readings"));
    }

    #[test]
    fn test_build_fault_title() {
        // Short descriptions pass through verbatim.
        assert_eq!(
            VoiceCommandProcessor::build_fault_title("elevator is broken"),
            "elevator is broken"
        );
        // Blank falls back to a fixed title (CreateFault rejects empty titles).
        assert_eq!(
            VoiceCommandProcessor::build_fault_title("   "),
            "Voice-reported fault"
        );
        // Overlong input is truncated on a char boundary and stays under the
        // 255-char cap CreateFault::validate enforces.
        let long = "a".repeat(500);
        let title = VoiceCommandProcessor::build_fault_title(&long);
        assert!(title.len() <= 255);
        assert!(title.ends_with('…'));
    }

    /// Regression (code-review: voice report-fault not persisted): the handler
    /// used to fabricate a throwaway `Uuid::new_v4()` and report success
    /// without ever writing a row. It must now persist a real fault via the
    /// repository and return that row's id. Skipped by the offline verify gate
    /// (no DATABASE_URL); runs under backend.yml CI.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_report_fault_persists_fault(pool: sqlx::PgPool) {
        let org = seed_org(&pool, "rf").await;
        let user = seed_user(&pool, "rf@voice.test").await;
        let building = seed_building(&pool, org, "RF").await;
        let unit = seed_unit(&pool, building, "RF-1").await;

        let processor = processor_with_pool(pool.clone());
        let device = make_device(org, user, Some(unit));
        let parsed = processor.parse_command("Report a fault with the elevator", "en-US");

        let mut conn = pool.acquire().await.expect("acquire connection");
        let result = processor
            .execute_action(&mut conn, &device, &parsed)
            .await
            .expect("report fault should succeed");

        assert!(result.success);
        // The returned id must reference a persisted row, not a throwaway UUID.
        let fault_id = result
            .data
            .as_ref()
            .and_then(|d| d.get("fault_id"))
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .expect("fault_id present in action data");

        let persisted: (Uuid, Uuid, Uuid) =
            sqlx::query_as("SELECT id, building_id, reporter_id FROM faults WHERE id = $1")
                .bind(fault_id)
                .fetch_one(&pool)
                .await
                .expect("fault row must exist in the database");
        assert_eq!(persisted.0, fault_id);
        assert_eq!(persisted.1, building);
        assert_eq!(persisted.2, user);
    }

    /// A voice device not linked to a unit has no building to anchor the fault,
    /// so the action must surface an error instead of the old fake success.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_report_fault_without_unit_errors(pool: sqlx::PgPool) {
        let org = seed_org(&pool, "nou").await;
        let user = seed_user(&pool, "nou@voice.test").await;

        let processor = processor_with_pool(pool.clone());
        let device = make_device(org, user, None);
        let parsed = processor.parse_command("Report a fault with the elevator", "en-US");

        let mut conn = pool.acquire().await.expect("acquire connection");
        let err = processor
            .execute_action(&mut conn, &device, &parsed)
            .await
            .expect_err("unit-less device must not silently succeed");
        assert!(matches!(err, VoiceCommandError::ActionFailed(_)));

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM faults")
            .fetch_one(&pool)
            .await
            .expect("count faults");
        assert_eq!(
            count, 0,
            "no fault row must be created when there is no unit"
        );
    }

    /// Regression (code-review: voice contact-manager placeholder email): the
    /// handler used to answer with a hardcoded `manager@example.com` (and the
    /// Slovak/Czech `spravca@example.com` / `spravce@example.com`) on this live
    /// webhook path, regardless of which organization the device belonged to —
    /// a resident asking how to reach their manager was handed an address that
    /// routes nowhere. It must now surface the organization's real
    /// `contact_email` in the spoken response, the card and the `data` payload.
    /// Skipped by the offline verify gate (no DATABASE_URL); runs under
    /// backend.yml CI.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_contact_manager_uses_real_org_contact_email(pool: sqlx::PgPool) {
        // seed_org sets contact_email = "<slug>@voice.test".
        let org = seed_org(&pool, "cm").await;
        let user = seed_user(&pool, "cm@voice.test").await;
        let expected_email = "cm@voice.test";

        let processor = processor_with_pool(pool.clone());
        let device = make_device(org, user, Some(Uuid::new_v4()));
        let parsed = processor.parse_command("How do I contact the manager?", "en-US");
        assert_eq!(parsed.intent, voice_intent::CONTACT_MANAGER);

        let mut conn = pool.acquire().await.expect("acquire connection");
        let result = processor
            .execute_action(&mut conn, &device, &parsed)
            .await
            .expect("contact-manager should succeed");

        assert!(result.success);

        // The data payload must carry the org's real contact email, never the
        // old placeholder.
        let manager_email = result
            .data
            .as_ref()
            .and_then(|d| d.get("manager_email"))
            .and_then(|v| v.as_str())
            .expect("manager_email present in action data");
        assert_eq!(
            manager_email, expected_email,
            "contact-manager must surface the org's real contact_email, not a placeholder"
        );
        assert!(
            result.response_text.contains(expected_email),
            "spoken response must mention the org's real contact email"
        );
        assert!(
            !result.response_text.contains("manager@example.com")
                && !result.response_text.contains("spravca@example.com")
                && !result.response_text.contains("spravce@example.com"),
            "response must not contain the old hardcoded placeholder email"
        );
        assert_eq!(
            result.card.as_ref().map(|c| c.content.as_str()),
            Some(expected_email),
            "contact card must show the org's real contact email"
        );
    }

    /// Regression (code review: voice facility-contact fabricated success when
    /// the underlying operation did not succeed): `organizations.contact_email`
    /// is `NOT NULL` but carries no non-empty CHECK constraint (migration
    /// 00004), so an organization can legitimately hold a blank address. After
    /// #3511 replaced the hardcoded placeholder with the org's real
    /// `contact_email`, a *blank* email still slipped through as
    /// `success: true` — the resident was handed a dead "contact the manager
    /// at " line and the no-op was recorded as a successful action in the
    /// command history. The handler must now fail honestly: `success: false`,
    /// no fabricated `manager_email` data, and a response that does not claim a
    /// usable contact. Skipped by the offline verify gate (no DATABASE_URL);
    /// runs under backend.yml CI.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_contact_manager_fails_honestly_when_org_has_no_contact_email(pool: sqlx::PgPool) {
        // Seed an org whose contact_email is blank — allowed by the schema
        // (NOT NULL, but no non-empty CHECK).
        let org = sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO organizations (name, slug, contact_email, status)
            VALUES ('Blank Contact Org', 'voice-blank-contact', '', 'active')
            RETURNING id
            "#,
        )
        .fetch_one(&pool)
        .await
        .expect("seed org with blank contact_email");
        let user = seed_user(&pool, "blank@voice.test").await;

        let processor = processor_with_pool(pool.clone());
        let device = make_device(org, user, Some(Uuid::new_v4()));
        let parsed = processor.parse_command("How do I contact the manager?", "en-US");
        assert_eq!(parsed.intent, voice_intent::CONTACT_MANAGER);

        let mut conn = pool.acquire().await.expect("acquire connection");
        let result = processor
            .execute_action(&mut conn, &device, &parsed)
            .await
            .expect("contact-manager must fail honestly in-band, not error");

        assert!(
            !result.success,
            "contact-manager must not report success when no usable contact email exists"
        );
        assert!(
            result.data.is_none(),
            "no manager_email data must be fabricated when the org has no contact email"
        );
        assert!(
            !result.response_text.contains("at ."),
            "response must not dangle an empty email address"
        );
    }

    #[test]
    fn test_extract_language() {
        assert_eq!(
            VoiceCommandProcessor::extract_language("en-US"),
            "en".to_string()
        );
        assert_eq!(
            VoiceCommandProcessor::extract_language("sk-SK"),
            "sk".to_string()
        );
        assert_eq!(
            VoiceCommandProcessor::extract_language("cs"),
            "cs".to_string()
        );
    }

    /// Regression (code review: swallowed error): the best-effort "last used"
    /// timestamp update used to be discarded with `let _ = ...`, so a DB
    /// failure on that path was silently swallowed. It must now be surfaced as
    /// a WARN instead of hidden — while still not failing the voice command.
    /// Capture the tracing output and assert a warning is emitted on error and
    /// nothing is logged on success.
    #[test]
    fn test_last_used_update_error_is_logged_not_swallowed() {
        use std::io::Write;
        use std::sync::{Arc, Mutex};

        #[derive(Clone)]
        struct BufWriter(Arc<Mutex<Vec<u8>>>);
        impl Write for BufWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for BufWriter {
            type Writer = BufWriter;
            fn make_writer(&'a self) -> Self::Writer {
                self.clone()
            }
        }

        let capture = |result: Result<(), sqlx::Error>, device_id: Uuid| -> String {
            let buf = Arc::new(Mutex::new(Vec::new()));
            let subscriber = tracing_subscriber::fmt()
                .with_max_level(tracing::Level::WARN)
                .with_writer(BufWriter(buf.clone()))
                .without_time()
                .finish();
            tracing::subscriber::with_default(subscriber, || {
                VoiceCommandProcessor::record_last_used_update(device_id, result);
            });
            let bytes = buf.lock().unwrap().clone();
            String::from_utf8(bytes).unwrap()
        };

        let device_id = Uuid::new_v4();

        // Error path: the failure must be surfaced, not swallowed.
        let logged = capture(Err(sqlx::Error::RowNotFound), device_id);
        assert!(
            logged.contains("last-used"),
            "last-used update failure must be logged, not swallowed; got: {logged:?}"
        );
        assert!(
            logged.contains(&device_id.to_string()),
            "log line must identify the device; got: {logged:?}"
        );

        // Success path: nothing to report.
        let quiet = capture(Ok(()), device_id);
        assert!(
            quiet.is_empty(),
            "successful update must not log a warning; got: {quiet:?}"
        );
    }
}
