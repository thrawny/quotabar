# quotabar

Data-only CLI that fetches, caches and prints AI coding tool quotas. Desktop shells
draw their own UI from `quotabar snapshot`.

## Development

```bash
just mock         # Print the snapshot with mock data
just fetch        # Force a fetch and update the cache
just check        # Format, lint, and test
just install      # Install to ~/.cargo/bin
```

Run `just install` after code changes (not needed for docs).

## Architecture

- `src/main.rs` - CLI entry point (`snapshot`, `status`, `fetch`) and the cache refresh policy
- `src/snapshot.rs` - Versioned JSON snapshot (schema_version 1) consumed by desktop shells
- `src/notifications.rs` - Expiring Codex reset-credit notifications
- `src/providers/` - Provider implementations (Claude, Codex)
