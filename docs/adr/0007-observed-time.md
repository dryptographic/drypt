# ADR 0007 - Observed time

- Status: accepted (2026-12-14)
- Gate: none - node metadata, not consensus

## Context

A time-based graph needs a time. A drypt block header has none: `Header`
(`crates/drypt-ledger/src/lib.rs`) commits to height, the previous id, the note
and nullifier roots, the issuance root, the chain id and the producer - no
clock. Putting one in the header would change every block id and is a
consensus change (G1), not a charting detail.

The alternatives were:

1. a consensus timestamp in the header;
2. a wall clock sampled only by the portal while it is open;
3. an arrival time recorded by the node beside each block.

## Decision

Record the arrival time as **node metadata**: when a node first appends a block,
it writes `<unix_ms> <hex block>` to `blocks.log`, keeps the time beside the
block in memory, and serves it as `BlockHead.observed_at`. The asset `series`
RPC carries the same time on each supply point, and `/health` reports the height
and the tip's arrival time.

The time is never committed by the block id. A legacy bare-hex log line replays
with no time, and an untimed block is dropped from a timed wave rather than
placed at a guessed time. The UI labels the axis UTC and calls the series
observed.

## Consequences

- A wave is one node's view. Two nodes can place the same block at different
  times, and a fresh sync has no past before it started.
- Reopening a data directory reproduces the stored times exactly; the log is
  the record.
- `/health` can distinguish "answering" from "stalled" without a heartbeat
  block.
- A consensus timestamp remains a separate G1 decision. If it ever lands, the
  observed time stays useful as the node's local view and the header's time
  becomes the shared one.

## Alternatives considered

- **Consensus timestamp.** Rejected for now: it changes the block format and
  every id, needs G1 agreement, and a local observatory does not need it.
- **Portal-only wall clock.** Rejected: it starts empty on first open and adds a
  second sampler beside the node that already knows when it saw each block.
- **Height only.** Rejected: an ordinal axis is not a time-based graph.
