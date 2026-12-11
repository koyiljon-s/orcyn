//! `orcyn`: the command-line client for the Orcyn prover network.
//!
//!   orcyn login                                  save your API key
//!   orcyn prove --elf prog.elf --stdin in.bin    one proof request
//!   orcyn prove-group <dir>                      one request, proven in chunks by several provers
//!   orcyn status <id> [--watch]                  status (per chunk for a group)
//!   orcyn download <id> -o proof.bin             the finished proof
//!   orcyn list                                   your recent requests

mod api;
mod credentials;
mod render;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use orcyn_types::{JobKind, JobStatus, ProofMode};
use uuid::Uuid;

use crate::api::Client;

#[derive(Parser)]
#[command(name = "orcyn", version, about = "Orcyn prover network client")]
struct Cli {
    /// API base URL. Default: the one saved by `orcyn login --api`, else http://localhost:8080.
    #[arg(long, global = true, env = "ORCYN_API_URL")]
    api: Option<String>,
    /// API key. Default: the one saved by `orcyn login`.
    #[arg(long, global = true, env = "ORCYN_API_KEY", hide_env_values = true)]
    key: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Save your API key, and optionally the API address (`--api`).
    /// Reads the key from stdin, so it doesn't land in shell history.
    Login,
    /// Submit one proof request.
    Prove {
        #[arg(long)]
        elf: PathBuf,
        #[arg(long)]
        stdin: Option<PathBuf>,
        #[arg(long, default_value = "compressed")]
        mode: ProofMode,
        /// Keep showing the status until the proof is done.
        #[arg(long)]
        watch: bool,
    },
    /// Submit one request proven in chunks by several provers.
    ///
    /// <dir> holds chunk.elf, aggregator.elf, aggregator.bin (optional) and
    /// chunk-0.bin, chunk-1.bin, ... (e.g. written by `hashchain plan`).
    ProveGroup {
        dir: PathBuf,
        /// Mode of the final proof.
        #[arg(long, default_value = "compressed")]
        mode: ProofMode,
        #[arg(long)]
        watch: bool,
    },
    /// Show a request's status; for a group, every chunk.
    Status {
        id: Uuid,
        /// Refresh every second until it's fulfilled or failed.
        #[arg(long, short)]
        watch: bool,
    },
    /// Download a finished proof.
    Download {
        id: Uuid,
        #[arg(long, short, default_value = "proof.bin")]
        out: PathBuf,
    },
    /// Your most recent requests.
    List {
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    if let Cmd::Login = cli.cmd {
        return credentials::login(cli.api);
    }
    // Flags and environment variables win over what `orcyn login` saved.
    let saved = credentials::load();
    let api = cli
        .api
        .or(saved.api_url)
        .unwrap_or_else(|| "http://localhost:8080".to_string());
    let key = cli
        .key
        .or(saved.api_key)
        .context("no API key: run `orcyn login` or set ORCYN_API_KEY")?;
    let client = Client::new(&api, &key)?;

    match cli.cmd {
        Cmd::Login => unreachable!(),
        Cmd::Prove {
            elf,
            stdin,
            mode,
            watch,
        } => {
            let program = read(&elf)?;
            let stdin = match stdin {
                Some(p) => read(&p)?,
                None => Vec::new(),
            };
            let request = client.create_request(mode, program, stdin).await?;
            println!("submitted {}", request.id);
            if watch {
                status(&client, request.id.0, true).await?;
            }
        }
        Cmd::ProveGroup { dir, mode, watch } => {
            let chunks = chunk_files(&dir)?;
            let aggregator_stdin = dir.join("aggregator.bin");
            let group = client
                .create_group(
                    mode,
                    read(&dir.join("chunk.elf"))?,
                    read(&dir.join("aggregator.elf"))?,
                    if aggregator_stdin.exists() {
                        read(&aggregator_stdin)?
                    } else {
                        Vec::new()
                    },
                    chunks.iter().map(|p| read(p)).collect::<Result<_>>()?,
                )
                .await?;
            println!(
                "submitted group {} ({} chunks)",
                group.request.id,
                group.chunks.len()
            );
            if watch {
                status(&client, group.request.id.0, true).await?;
            }
        }
        Cmd::Status { id, watch } => status(&client, id, watch).await?,
        Cmd::Download { id, out } => {
            let bytes = client.proof(id).await?;
            std::fs::write(&out, &bytes).with_context(|| format!("writing {}", out.display()))?;
            println!("saved {} bytes to {}", bytes.len(), out.display());
        }
        Cmd::List { limit } => render::list(&client.list(limit).await?),
    }
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("reading {}", path.display()))
}

/// chunk-0.bin, chunk-1.bin, ... in numeric order (so chunk-10 comes after chunk-9).
fn chunk_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut chunks = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if let Some(n) = name
            .strip_prefix("chunk-")
            .and_then(|r| r.strip_suffix(".bin"))
        {
            chunks.push((
                n.parse::<u32>()
                    .with_context(|| format!("bad chunk file name {name}"))?,
                path,
            ));
        }
    }
    chunks.sort();
    for (expected, (n, _)) in chunks.iter().enumerate() {
        if *n as usize != expected {
            bail!(
                "chunk files must be chunk-0.bin, chunk-1.bin, ... without gaps (missing chunk-{expected}.bin)"
            );
        }
    }
    if chunks.is_empty() {
        bail!("no chunk-N.bin files in {}", dir.display());
    }
    Ok(chunks.into_iter().map(|(_, p)| p).collect())
}

async fn status(client: &Client, id: Uuid, watch: bool) -> Result<()> {
    let started = Instant::now();
    loop {
        let request = client.request(id).await?;
        let done = matches!(request.status, JobStatus::Fulfilled | JobStatus::Failed);
        let screen = if request.kind == JobKind::Group {
            render::group(&client.group(id).await?, started.elapsed())
        } else {
            render::request(&request, started.elapsed())
        };
        if watch {
            render::redraw(&screen);
        } else {
            print!("{screen}");
        }
        if !watch || done {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
