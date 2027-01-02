//! CLI entry point — a thin clap shell over [`eventgap_cli`] (the
//! logic lives in the lib for coverage; ADR-0005).

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use eventgap_cli::{
    default_state_dir, run_analyze, run_archive, run_digest, run_outcome, run_rank,
    run_review_queue, run_scrape,
};

#[derive(Parser)]
#[command(
    name = "eventgap",
    version,
    about = "Event-driven business opportunity pipeline"
)]
struct Cli {
    /// State directory (default $HOME/.local/share/eventgap).
    #[arg(long, global = true, default_value_os_t = default_state_dir())]
    state_dir: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Ingest every enabled lane from `sources.toml`.
    Scrape {
        /// Config file.
        #[arg(long, default_value = "sources.toml")]
        config: PathBuf,
        /// Deterministic now-override (RFC 3339) for tests/replays.
        #[arg(long)]
        now: Option<String>,
    },
    /// Cluster events, propose + verify + gate hypotheses.
    Analyze {
        /// Config file (lanes drive cross-verification).
        #[arg(long, default_value = "sources.toml")]
        config: PathBuf,
        /// Deterministic now-override (RFC 3339).
        #[arg(long)]
        now: Option<String>,
        /// Use the deterministic fake hypothesizer (offline).
        #[arg(long)]
        fake: bool,
        /// LLM API key file (else `$EVENTGAP_LLM_API_KEY` / relay default).
        #[arg(long)]
        llm_key_file: Option<PathBuf>,
    },
    /// Rank verified hypotheses with an explainable profile.
    Rank {
        /// Profile file (weights + thresholds).
        #[arg(long)]
        profile: Option<PathBuf>,
        /// How many entries to show/persist.
        #[arg(long, default_value_t = 10)]
        top: usize,
    },
    /// Render (and optionally send) the Telegram digest.
    Digest {
        /// Entries to include.
        #[arg(long, default_value_t = 5)]
        top: usize,
        /// Send via Telegram (else print).
        #[arg(long)]
        send: bool,
    },
    /// Record hit/miss outcomes from a review JSON (the eval corpus).
    Outcome {
        /// Review file: {"reviews":[{"id":"<key>","verdict":"hit|miss","notes":"…"}]}.
        #[arg(long)]
        review: PathBuf,
    },
    /// List expired hypotheses awaiting an outcome review.
    Review,
    /// Move terminal-state hypotheses older than N days into the archive envelope.
    Archive {
        /// Archive hypotheses that expired more than this many days ago.
        #[arg(long, default_value_t = 90)]
        before_days: i64,
    },
    /// scrape → analyze → rank → digest (print).
    Run {
        /// Config file.
        #[arg(long, default_value = "sources.toml")]
        config: PathBuf,
        /// Profile file.
        #[arg(long)]
        profile: Option<PathBuf>,
        /// Offline fake hypothesizer.
        #[arg(long)]
        fake: bool,
        /// Entries in the digest.
        #[arg(long, default_value_t = 5)]
        top: usize,
    },
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let cli = Cli::parse();
    let result = match &cli.command {
        Command::Scrape { config, now } => run_scrape(config, &cli.state_dir, now.as_deref()).await,
        Command::Analyze {
            config,
            now,
            fake,
            llm_key_file,
        } => {
            run_analyze(
                config,
                &cli.state_dir,
                now.as_deref(),
                *fake,
                llm_key_file.as_deref(),
            )
            .await
        }
        Command::Rank { profile, top } => run_rank(&cli.state_dir, profile.as_deref(), *top),
        Command::Digest { top, send } => run_digest(&cli.state_dir, *top, *send).await,
        Command::Outcome { review } => run_outcome(&cli.state_dir, review),
        Command::Review => run_review_queue(&cli.state_dir),
        Command::Archive { before_days } => run_archive(&cli.state_dir, *before_days),
        Command::Run {
            config,
            profile,
            fake,
            top,
        } => {
            let scrape = run_scrape(config, &cli.state_dir, None).await;
            let analyze = run_analyze(config, &cli.state_dir, None, *fake, None).await;
            let rank = run_rank(&cli.state_dir, profile.as_deref(), *top);
            let digest = run_digest(&cli.state_dir, *top, false).await;
            Ok(format!(
                "run results\n  scrape: {}\n  analyze: {}\n  rank: {}\n  digest:\n{}",
                format_result(scrape),
                format_result(analyze),
                format_result(rank),
                format_result(digest),
            ))
        }
    };
    match result {
        Ok(text) => {
            println!("{text}");
        }
        Err(text) => {
            eprintln!("error: {text}");
            std::process::exit(1);
        }
    }
}

/// Render an inner Result as a printable line (run pipeline keeps
/// going on lane failure; errors print inline).
fn format_result(result: Result<String, String>) -> String {
    match result {
        Ok(text) => text,
        Err(text) => format!("FAILED: {text}"),
    }
}
