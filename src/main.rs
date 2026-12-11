#![allow(dead_code)]

use anyhow::Result;
use cache::CacheState;
use chrono::Utc;
use clap::{Parser, Subcommand};
use config::Config;
use models::{Provider, UsageSnapshot};
use providers::claude::ClaudeProvider;
use providers::codex::CodexProvider;
use providers::ProviderFetcher;
use std::collections::HashMap;

mod cache;
mod config;
mod mock;
mod models;
mod notifications;
mod pace;
mod providers;
mod snapshot;

const MIN_FETCH_INTERVAL_SECS: i64 = 300; // 5 minutes
const HIGH_USAGE_FETCH_INTERVAL_SECS: i64 = 30; // 30 seconds when usage >= 80%
const HIGH_USAGE_THRESHOLD: f64 = 80.0;

#[derive(Parser)]
#[command(name = "quotabar")]
#[command(about = "Monitor API quota/usage for AI coding tools")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Print the versioned, markup-free snapshot consumed by desktop shells
    Snapshot {
        /// Use fixtures without reading credentials, cache, or sending notifications
        #[arg(long)]
        mock: bool,
    },
    /// Print all provider status to terminal
    Status,
    /// Force fetch and update cache
    Fetch,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Snapshot { mock } => {
            let state = if mock {
                CacheState {
                    snapshots: mock::mock_snapshots(),
                    errors: HashMap::new(),
                    updated_at: Utc::now(),
                }
            } else {
                cached_state().await
            };
            println!(
                "{}",
                serde_json::to_string(&snapshot::build(&state, Utc::now()))?
            );
        }
        Commands::Status => {
            match fetch_claude().await {
                Ok(s) => print_status(&s),
                Err(e) => eprintln!("Claude: {}", e),
            }
            match fetch_codex().await {
                Ok(s) => print_status(&s),
                Err(e) => eprintln!("Codex: {}", e),
            }
        }
        Commands::Fetch => {
            let previous = CacheState::load().ok().flatten();
            let mut snapshots = HashMap::new();
            let mut errors = HashMap::new();

            match fetch_claude().await {
                Ok(s) => {
                    snapshots.insert(Provider::Claude, s);
                }
                Err(e) => {
                    cache::append_log(&format!("Claude fetch error: {}", e));
                    eprintln!("Failed to fetch Claude: {}", e);
                    errors.insert(Provider::Claude, e.to_string());
                    if let Some(prev) = previous
                        .as_ref()
                        .and_then(|c| c.get(Provider::Claude).cloned())
                    {
                        snapshots.insert(Provider::Claude, prev);
                    }
                }
            }

            match fetch_codex().await {
                Ok(s) => {
                    snapshots.insert(Provider::Codex, s);
                }
                Err(e) => {
                    cache::append_log(&format!("Codex fetch error: {}", e));
                    eprintln!("Failed to fetch Codex: {}", e);
                    errors.insert(Provider::Codex, e.to_string());
                    if let Some(prev) = previous
                        .as_ref()
                        .and_then(|c| c.get(Provider::Codex).cloned())
                    {
                        snapshots.insert(Provider::Codex, prev);
                    }
                }
            }

            let state = CacheState {
                snapshots,
                errors,
                updated_at: Utc::now(),
            };
            state.save()?;
            println!("Cache updated at {}", CacheState::cache_path().display());
        }
    }

    Ok(())
}

async fn fetch_claude() -> Result<models::UsageSnapshot> {
    let provider = ClaudeProvider::new();
    provider.fetch().await
}

async fn fetch_codex() -> Result<models::UsageSnapshot> {
    let provider = CodexProvider::new();
    provider.fetch().await
}

fn print_status(snapshot: &models::UsageSnapshot) {
    println!(
        "{} {} {}",
        snapshot.provider.icon(),
        snapshot.provider.display_name(),
        snapshot
            .identity
            .as_ref()
            .and_then(|i| i.plan.as_ref())
            .map(|p| format!("({})", p))
            .unwrap_or_default()
    );

    if let Some(ref primary) = snapshot.primary {
        println!(
            "  Current session:            {:.0}% used {}",
            primary.used_percent,
            primary.reset_description.as_deref().unwrap_or("")
        );
    }
    if let Some(ref secondary) = snapshot.secondary {
        println!(
            "  Current week (all models):  {:.0}% used {}",
            secondary.used_percent,
            secondary.reset_description.as_deref().unwrap_or("")
        );
    }
    if let Some(ref tertiary) = snapshot.tertiary {
        println!(
            "  Current week (Sonnet only): {:.0}% used {}",
            tertiary.used_percent,
            tertiary.reset_description.as_deref().unwrap_or("")
        );
    }
    for named in &snapshot.extra_rate_windows {
        println!(
            "  {}: {:.0}% used {}",
            named.title,
            named.window.used_percent,
            named.window.reset_description.as_deref().unwrap_or("")
        );
    }
    if let Some(ref cost) = snapshot.cost {
        println!(
            "  Cost:    ${:.2} / ${:.2} {}",
            cost.used,
            cost.limit,
            cost.period.as_deref().unwrap_or("")
        );
    }
    if let Some(ref reset_credits) = snapshot.codex_reset_credits {
        for line in reset_credits_status_lines(reset_credits, Utc::now()) {
            println!("  {}", line);
        }
    }
}

// Serve the cache while fresh; otherwise refresh both providers and notify.
async fn cached_state() -> CacheState {
    let config = Config::load().unwrap_or_default();
    // Serve from cache if fresh enough (poll faster when usage is high)
    if let Some(cached) = CacheState::load().ok().flatten() {
        let age = Utc::now().signed_duration_since(cached.updated_at);
        let interval = if max_usage(&cached.snapshots) >= HIGH_USAGE_THRESHOLD {
            HIGH_USAGE_FETCH_INTERVAL_SECS
        } else {
            MIN_FETCH_INTERVAL_SECS
        };
        if age.num_seconds() < interval {
            notifications::maybe_notify_expiring_codex_reset(
                &cached.snapshots,
                &config.notifications,
                Utc::now(),
            );
            return cached;
        }
    }

    // Cache is stale or missing, fetch fresh data
    let previous = CacheState::load().ok().flatten();
    let mut snapshots = HashMap::new();
    let mut errors = HashMap::new();

    let (claude, codex) =
        tokio::join!(bounded_fetch(fetch_claude()), bounded_fetch(fetch_codex()),);
    match claude {
        Ok(snapshot) => {
            snapshots.insert(Provider::Claude, snapshot);
        }
        Err(e) => {
            cache::append_log(&format!("Claude fetch error: {}", e));
            errors.insert(Provider::Claude, e.to_string());
            // Carry forward last known snapshot so reset times stay visible
            if let Some(prev) = previous
                .as_ref()
                .and_then(|c| c.get(Provider::Claude).cloned())
            {
                snapshots.insert(Provider::Claude, prev);
            }
        }
    }
    match codex {
        Ok(snapshot) => {
            snapshots.insert(Provider::Codex, snapshot);
        }
        Err(e) => {
            cache::append_log(&format!("Codex fetch error: {}", e));
            errors.insert(Provider::Codex, e.to_string());
            if let Some(prev) = previous
                .as_ref()
                .and_then(|c| c.get(Provider::Codex).cloned())
            {
                snapshots.insert(Provider::Codex, prev);
            }
        }
    }

    // Save to cache
    let state = CacheState {
        snapshots: snapshots.clone(),
        errors,
        updated_at: Utc::now(),
    };
    let _ = state.save();

    notifications::maybe_notify_expiring_codex_reset(&snapshots, &config.notifications, Utc::now());

    state
}

// A stalled provider must not hide the other provider or prevent stale-data output.
async fn bounded_fetch(
    fetch: impl std::future::Future<Output = Result<UsageSnapshot>>,
) -> Result<UsageSnapshot> {
    tokio::time::timeout(std::time::Duration::from_secs(45), fetch)
        .await
        .map_err(|_| anyhow::anyhow!("Provider refresh timed out"))?
}

/// Return the highest usage percentage across all providers and rate windows.
fn max_usage(snapshots: &HashMap<Provider, UsageSnapshot>) -> f64 {
    snapshots
        .values()
        .flat_map(|s| {
            [&s.primary, &s.secondary, &s.tertiary]
                .into_iter()
                .filter_map(|w| w.as_ref().map(|r| r.used_percent))
                .chain(
                    s.extra_rate_windows
                        .iter()
                        .map(|named| named.window.used_percent),
                )
        })
        .fold(0.0_f64, f64::max)
}

fn reset_credits_status_lines(
    snapshot: &models::CodexResetCreditsSnapshot,
    now: chrono::DateTime<Utc>,
) -> Vec<String> {
    let available = snapshot.available_credits(now);
    if available.is_empty() {
        return Vec::new();
    }

    let count = if available.len() == 1 {
        "1 available".to_string()
    } else {
        format!("{} available", available.len())
    };
    let expiries = available
        .iter()
        .map(|credit| {
            credit
                .expires_at
                .map(|expires_at| providers::format_reset_time(expires_at, now))
                .unwrap_or_else(|| "no expiry".to_string())
        })
        .collect::<Vec<_>>();
    vec![format!(
        "Limit reset credits: {} · expires {}",
        count,
        expiries.join(" · ")
    )]
}
