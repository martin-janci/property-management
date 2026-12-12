-- Persistent meter-reading-reminder dedup (gap audit R19.2).
--
-- `send_meter_reminders` runs on a ~60s scheduler tick and re-selected every
-- open submission window closing within `meter_reminder_days_before` days on
-- every tick. The only guard was the NotificationService's in-memory 5-minute
-- dedup map (cleared on restart), so residents were re-reminded roughly every
-- 5 minutes for up to 3 days.
--
-- Add a persistent per-window stamp (mirroring votes.last_reminder_at and
-- invoices.last_payment_reminder_at) so the scheduler reminds each window once.
ALTER TABLE reading_submission_windows
    ADD COLUMN IF NOT EXISTS last_reminder_at TIMESTAMPTZ;
