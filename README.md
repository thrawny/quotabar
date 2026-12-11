# quotabar

Fetches and caches API quota and usage for AI coding tools, and prints it as JSON
for desktop shells to draw.

A Linux port of [CodexBar](https://github.com/steipete/CodexBar). The shells draw
their own quota UI from `quotabar snapshot`.

## Supported Providers

- Claude (Anthropic)
- Codex (OpenAI)

## Installation

```bash
cargo install --path .
```

## Usage

```bash
quotabar snapshot   # cached JSON snapshot for desktop shells
quotabar status     # fetch both providers and print a summary
quotabar fetch      # force a fetch and update the cache
```

### Structured snapshots

`quotabar snapshot` prints one JSON object for both Claude and Codex. It uses the
cache intervals described below and sends reset-credit notifications. Failed refreshes
retain the last successful provider snapshot and report an error. Each provider
refresh has a 45-second deadline; providers refresh concurrently.

The version 1 contract has `schema_version`, `generated_at`, `cache_updated_at`
and a `providers` array in Claude/Codex order. Each provider includes identity,
usage URL, availability, stale/error state, last successful update, plain-text
summaries, quota windows, cost/budget and reset credits. Windows include the raw
rate-window fields plus backend-computed expiry, severity, reset text, weekly
pace text and expected usage. Credit records include their complete lifecycle
and current availability. Frontends should reject unsupported schema versions,
keep their last valid snapshot on process failure, and show stale/error state.

Poll every 30 seconds. The backend fetches every five minutes normally and every
30 seconds when usage is high. `quotabar snapshot --mock` emits fixtures without
reading credentials/cache, contacting providers, or sending notifications.

### Expiring Codex reset credits

When an available Codex reset credit is less than six hours from expiry,
quotabar sends a critical desktop notification once per hour. During the final
hour it repeats every 15 minutes. Notifications are deduplicated across
concurrent `snapshot` calls and can be disabled in
`~/.config/quotabar/config.toml`:

```toml
[notifications]
enabled = false
```

## License

MIT - see [LICENSE](LICENSE) for details.

Inspired by [CodexBar](https://github.com/steipete/CodexBar) by Peter Steinberger.
