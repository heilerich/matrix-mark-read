# matrix-mark-read

A tiny, temporary CLI that clears server-side unread counts on a Matrix
homeserver by marking **every joined room** as read. It replicates the logic of
the matrix-rust-sdk FFI method `Client::mark_all_rooms_as_read` (which has no
equivalent on the plain `matrix-sdk` crate): for each joined room it sends a
fully-read marker plus a private read receipt for the room's latest event, and
falls back to clearing the unread flag for rooms with no events.

Workaround for a Synapse bug where unread counts don't clear; throwaway tool.

## Usage

Log in by copying your access token from Element
(Settings → Help & About → Access Token).

```sh
# Token from env (preferred):
MATRIX_ACCESS_TOKEN='syt_...' cargo run --release -- --user-id @you:example.org

# Or omit the env var and you'll be prompted (hidden input):
cargo run --release -- --user-id @you:example.org
```

The homeserver is auto-discovered from the user id's domain via `.well-known`.

## Notes

- Built **without** the `e2e-encryption` feature. Read receipts are never
  encrypted, so crypto isn't needed — and skipping it means the tool never
  touches device keys and can't disturb your existing Element session.
- Receipts are sent as **private** read receipts (not broadcast to others),
  matching the FFI behaviour. If your server only clears the count on a *public*
  `m.read` receipt, switch `private_read_receipt` to a public one in `src/main.rs`.
- Requires Rust 1.93+ (matrix-sdk 0.18).
