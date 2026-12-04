-- When proving started (latest attempt) and when the job was fulfilled.
-- Used for measurements (paper Session B): queue wait = started_at - created_at,
-- proving time = finished_at - started_at. A group's finished_at is when its
-- aggregation finished, so finished_at - created_at is the end-to-end time.
ALTER TABLE proof_requests
    ADD COLUMN started_at  TIMESTAMPTZ,
    ADD COLUMN finished_at TIMESTAMPTZ;
