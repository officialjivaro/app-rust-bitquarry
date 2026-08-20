# ADR 0002: Safe asynchronous additions

- Status: accepted
- Date: 2026-08-11

## Context

Resolving magnet metadata can take an unbounded amount of time. Waiting for it
inside the engine command actor prevents unrelated pause, remove, snapshot, and
shutdown commands from running. Allowing the backend to overwrite destination
files by default also creates an unacceptable data-loss path.

## Decision

Adding a torrent is a two-stage operation. The actor first validates and accepts
the request, publishes a pending queue item, and returns its stable ID. Metadata
resolution and backend attachment run in a cancellable background job with a
deadline. Results return to the actor as internal events, so normal commands stay
responsive.

Existing destination files are rejected by default. Reusing verified torrent
data is a separate, explicit policy and still does not grant permission to
blindly overwrite unrelated bytes. Paths that traverse links, reparse points, or
BitQuarry's internal per-user state folders are rejected.

Recurring snapshots contain queue summaries only. File lists are fetched in
bounded pages when the inspector needs them.

## Consequences

- Pending additions can be cancelled or retried without freezing the queue.
- The UI must represent pending and failed states.
- The engine retains enough private request state for an in-process retry, but
  persisted metadata never stores raw magnet URIs.
- Callers explicitly request file pages, reducing IPC and allocation cost for
  large torrents.
