-- Import : on repart de zéro (données, pièces jointes, boîte d'envoi, jetons, sessions).
SET client_min_messages = warning;
SET synchronous_commit = off;
DROP TABLE IF EXISTS attachments, sessions, api_tokens, reset_tokens, outbox, bookings, codes, services, users, imp_users, imp_bookings CASCADE;
\ir schema.sql
CREATE UNLOGGED TABLE imp_users (id bigint, name text, email text, password text, role text);
CREATE UNLOGGED TABLE imp_bookings (
    id bigint, client_id bigint, staff_id bigint, service_id bigint, start timestamptz, duration_min int, price_cents int,
    code_id bigint, discount_percent int, discount_cents int, total_cents int, status text, cancel_reason text,
    created_at timestamptz, reminded_at timestamptz
);
