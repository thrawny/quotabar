# Show available commands
default:
    @just --list

# Print the snapshot with mock data
mock:
    cargo run -- snapshot --mock

# Fetch and update cache
fetch:
    cargo run -- fetch

# Install locally
install:
    cargo install --locked --path .

# Format, lint, and test
check: fmt _clippy-strict test

# Format code
fmt:
    cargo fmt

# Clippy with denied warnings (for CI/check)
_clippy-strict:
    cargo clippy -- -D warnings

# Run clippy (auto-fix)
clippy:
    cargo clippy --fix --allow-dirty

# Run tests
test:
    cargo test
