-- Index et contraintes, créés après le chargement en masse. Idempotent.
CREATE UNIQUE INDEX IF NOT EXISTS users_email_key ON users (lower(email));
CREATE INDEX IF NOT EXISTS users_staff ON users (id) WHERE role = 'staff';
CREATE INDEX IF NOT EXISTS users_name_trgm ON users USING gin (name gin_trgm_ops);
CREATE INDEX IF NOT EXISTS bookings_start ON bookings (start_at, id);
CREATE INDEX IF NOT EXISTS bookings_client ON bookings (client_id, start_at, id);
CREATE INDEX IF NOT EXISTS bookings_status ON bookings (status, start_at, id) INCLUDE (total_cents, discount_cents);
CREATE INDEX IF NOT EXISTS bookings_staff_active ON bookings (staff_id, start_at) WHERE status IN ('pending', 'confirmed');
CREATE INDEX IF NOT EXISTS bookings_pending ON bookings (start_at) WHERE status = 'pending';
CREATE INDEX IF NOT EXISTS bookings_to_remind ON bookings (start_at) WHERE status = 'confirmed' AND reminded_at IS NULL;
CREATE INDEX IF NOT EXISTS attachments_booking ON attachments (booking_id, id);
CREATE INDEX IF NOT EXISTS sessions_user ON sessions (user_id);
CREATE INDEX IF NOT EXISTS reset_tokens_user ON reset_tokens (user_id);
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'bookings_no_overlap') THEN
        -- Deux réservations actives d'un même membre du personnel ne se chevauchent jamais.
        ALTER TABLE bookings ADD CONSTRAINT bookings_no_overlap
            EXCLUDE USING gist (staff_id WITH =, int8range(start_at, end_at) WITH &&)
            WHERE (status IN ('pending', 'confirmed'));
        ALTER TABLE bookings
            ADD CONSTRAINT bookings_client_fk FOREIGN KEY (client_id) REFERENCES users (id),
            ADD CONSTRAINT bookings_staff_fk FOREIGN KEY (staff_id) REFERENCES users (id),
            ADD CONSTRAINT bookings_service_fk FOREIGN KEY (service_id) REFERENCES services (id),
            ADD CONSTRAINT bookings_code_fk FOREIGN KEY (code_id) REFERENCES codes (id);
    END IF;
END $$;
