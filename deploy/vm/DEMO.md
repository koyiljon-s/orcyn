# Orcyn live demo: cheat sheet

Run everything from the project folder: `cd ~/workspaces/projects/orcyn`

## 0. Start the machines (only if they are not running)

```bash
gcloud compute instances list --project prover-network   # check what is running
deploy/vm/up.sh 2                                         # API + 2 workers, ~5–8 min
```

> If you start fresh after `down.sh`, first move the old key aside, or login fails:
> `mv deploy/vm/.state/api-key deploy/vm/.state/api-key.old`

## 1. Connect your terminal

```bash
source deploy/vm/env.sh
```

Prints `ORCYN_API_URL=http://<ip>:8080`. No comma at the end!

**"could not reach the Orcyn API"?** Your internet address changed (new Wi-Fi), and the firewall only lets in your old one. Allow your current address:

```bash
gcloud --project prover-network compute firewall-rules update orcyn-api-laptop --source-ranges "$(curl -sf https://checkip.amazonaws.com | tr -d '[:space:]')/32"
```

## 2. Live sharded proof (~4–7 min)

```bash
orcyn prove-group --watch deploy/vm/.state/plans/small
```

- 2 chunks × 2,000 steps = **4,000 steps ≈ 2.67M cycles** (+ ~1.36M for aggregation).
- Both chunks are proven **in parallel** on worker 1 and worker 2, then one worker aggregates.
- Ends with `fulfilled`. Start it first, then talk over the slides.

**Say:** "One proof is split into two chunks, two untrusted machines prove them in parallel, and the aggregator combines them into a single proof anyone can verify."

## 3. Download the proof

```bash
orcyn download <group-id> -o proof.bin
ls -lh proof.bin          # ~1.2 MB: one constant-size proof
xxd proof.bin | head -20  # raw bytes (it's a binary file, not text)
```

**Say:** "The worker verified this proof with the SP1 SDK before submitting it."

## 4. Attack: fake checkpoint (~4 min)

```bash
orcyn prove-group --watch deploy/vm/.state/plans/attack
```

- Chunk 2 gets a **fake starting point**.
- Both chunk proofs are valid on their own, but the aggregator refuses: **failed, no proof**.

**Say:** "A dishonest prover can waste time but can never produce a proof of a wrong result."

> Don't run the attack and the small job at the same time: with 2 workers, one waits for the other.

## 5. Show the summary

```bash
orcyn list                    # all requests: fulfilled vs failed
orcyn status <group-id>       # details of one request (each chunk + aggregate)
```

Backup if the live run fails, using today's successful rehearsal:
`orcyn status e7d27d22-ac92-45ec-ad04-f9f2c9d1baff`

## 6. After the presentation: delete everything

```bash
deploy/vm/down.sh
gcloud compute instances list --project prover-network   # should list nothing
```

> This deletes all proofs stored on the coordinator. Download anything you want to keep first.
> The machines cost about $0.65 an hour while running.

## Quick facts for questions

| Question | Answer |
|---|---|
| Where is the coordinator? | VM `orcyn-api`, project `prover-network`, zone `us-central1-a` (Iowa) |
| Where are proofs stored? | Coordinator VM disk, `/var/lib/orcyn/artifacts` (deleted with `down.sh`) |
| Workers? | `orcyn-worker-1`, `orcyn-worker-2`: n2-highmem-8 Spot, 8 vCPU, 64 GB, CPU only |
| Big-job results | 4 provers **1.67× faster** (813 s vs 1,355 s); memory **101 GB → 41 GB** per machine |
| When does splitting pay off? | Above ~10M cycles; the demo job is small, just to show the mechanism |
| Why the attack? | Proves nobody has to trust the provers: no false proof can exist |
| Can I verify the proof? | Worker verifies with the SP1 SDK; anyone can with SP1's verifier; `orcyn verify` is on the roadmap |
