-- Index et contraintes, créés après le chargement en masse. Idempotent.
-- Le non-chevauchement des réservations actives d'un membre du personnel est tenu par l'application :
-- toute création prend un verrou consultatif sur ce membre avant de vérifier puis d'insérer (Bookings::create).
-- Une contrainte EXCLUDE (gist) le doublerait, mais sa construction coûte 6 s sur 200 000 lignes à l'import.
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
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'bookings_client_fk') THEN
        ALTER TABLE bookings
            ADD CONSTRAINT bookings_client_fk FOREIGN KEY (client_id) REFERENCES users (id),
            ADD CONSTRAINT bookings_staff_fk FOREIGN KEY (staff_id) REFERENCES users (id),
            ADD CONSTRAINT bookings_service_fk FOREIGN KEY (service_id) REFERENCES services (id),
            ADD CONSTRAINT bookings_code_fk FOREIGN KEY (code_id) REFERENCES codes (id);
    END IF;
END $$;
