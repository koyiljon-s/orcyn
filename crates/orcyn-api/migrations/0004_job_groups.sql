-- Job groups: one request proven as several chunk jobs plus one aggregation job
-- (cross-prover sharding, BluePrint §6).
--
--   group      the request the user sees. Never claimed by a worker. Its program
--              and stdin are the aggregator's, so its final proof is the
--              aggregation proof. Status 'proving' while children run.
--   chunk      a normal claimable job; chunk_index gives its place in the chain.
--   aggregate  starts as 'waiting'; becomes 'queued' when every chunk of the
--              group is fulfilled (see repo::queue::complete).
--   single     every request before this migration: one request = one job.

ALTER TABLE proof_requests
    ADD COLUMN kind TEXT NOT NULL DEFAULT 'single'
        CHECK (kind IN ('single', 'group', 'chunk', 'aggregate')),
    ADD COLUMN group_id UUID REFERENCES proof_requests(id) ON DELETE CASCADE,
    ADD COLUMN chunk_index INT CHECK (chunk_index >= 0);

-- Children (chunk, aggregate) and only children belong to a group.
ALTER TABLE proof_requests ADD CONSTRAINT proof_requests_group_kind_check
    CHECK ((kind IN ('chunk', 'aggregate')) = (group_id IS NOT NULL));

-- Only chunks have a position in the chain.
ALTER TABLE proof_requests ADD CONSTRAINT proof_requests_chunk_kind_check
    CHECK ((kind = 'chunk') = (chunk_index IS NOT NULL));

-- New status 'waiting': exists but may not be claimed yet.
-- (Postgres named the original inline CHECK proof_requests_status_check.)
ALTER TABLE proof_requests DROP CONSTRAINT proof_requests_status_check;
ALTER TABLE proof_requests ADD CONSTRAINT proof_requests_status_check
    CHECK (status IN ('waiting', 'queued', 'assigned', 'proving', 'fulfilled', 'failed'));

-- One chunk per position, one aggregation job per group.
CREATE UNIQUE INDEX proof_requests_chunk_position_idx
    ON proof_requests (group_id, chunk_index) WHERE kind = 'chunk';
CREATE UNIQUE INDEX proof_requests_one_aggregate_idx
    ON proof_requests (group_id) WHERE kind = 'aggregate';
