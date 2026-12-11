//! Terminal output. Colors are plain ANSI codes, turned off when NO_COLOR is
//! set or output isn't a terminal.

use std::fmt::Write as _;
use std::io::{IsTerminal, Write as _};
use std::time::Duration;

use orcyn_types::{GroupJob, JobKind, JobStatus, ProofGroup, ProofRequest};

fn color_on() -> bool {
    std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal()
}

fn paint(status: JobStatus) -> String {
    let text = format!("{:<9}", status.as_str());
    if !color_on() {
        return text;
    }
    let code = match status {
        JobStatus::Fulfilled => "32",                     // green
        JobStatus::Failed => "31",                        // red
        JobStatus::Proving | JobStatus::Assigned => "33", // yellow
        JobStatus::Queued | JobStatus::Waiting => "2",    // dim
    };
    format!("\x1b[{code}m{text}\x1b[0m")
}

fn bar(done: usize, total: usize) -> String {
    const WIDTH: usize = 24;
    let filled = (done * WIDTH).checked_div(total).unwrap_or(0);
    format!("[{}{}]", "█".repeat(filled), "░".repeat(WIDTH - filled))
}

fn job_line(out: &mut String, label: &str, job: &GroupJob) {
    let worker = job.worker_id.as_deref().unwrap_or("-");
    let retry = if job.attempts > 1 {
        format!("  attempt {}", job.attempts)
    } else {
        String::new()
    };
    let _ = writeln!(out, "  {label:<10} {}  {worker}{retry}", paint(job.status));
    if let (JobStatus::Failed, Some(err)) = (job.status, &job.error) {
        let _ = writeln!(out, "             {err}");
    }
}

pub fn group(g: &ProofGroup, watched: Duration) -> String {
    let mut out = String::new();
    let r = &g.request;
    let total = g.chunks.len();
    let _ = writeln!(
        out,
        "group {}  {}  {}  {}/{} chunks fulfilled  ({}s)",
        r.id,
        paint(r.status),
        r.mode.as_str(),
        g.chunks_fulfilled,
        total,
        watched.as_secs()
    );
    // The aggregate counts as one more step after the chunks.
    let steps_done = g.chunks_fulfilled + usize::from(g.aggregate.status == JobStatus::Fulfilled);
    let _ = writeln!(out, "{}", bar(steps_done, total + 1));
    for job in &g.chunks {
        job_line(
            &mut out,
            &format!("chunk {}", job.chunk_index.unwrap_or_default()),
            job,
        );
    }
    job_line(&mut out, "aggregate", &g.aggregate);
    match r.status {
        JobStatus::Fulfilled => {
            let _ = writeln!(out, "done: orcyn download {}", r.id);
        }
        JobStatus::Failed => {
            let _ = writeln!(
                out,
                "failed: {}",
                r.error.as_deref().unwrap_or("unknown error")
            );
        }
        _ => {}
    }
    out
}

pub fn request(r: &ProofRequest, watched: Duration) -> String {
    let mut out = String::new();
    let worker = r.worker_id.as_deref().unwrap_or("-");
    let _ = writeln!(
        out,
        "request {}  {}  {}  {worker}  ({}s)",
        r.id,
        paint(r.status),
        r.mode.as_str(),
        watched.as_secs()
    );
    if let Some(err) = &r.error {
        let _ = writeln!(out, "  {err}");
    }
    out
}

pub fn list(requests: &[ProofRequest]) {
    if requests.is_empty() {
        println!("no requests yet");
        return;
    }
    for r in requests {
        let kind = if r.kind == JobKind::Group {
            "group "
        } else {
            "single"
        };
        println!(
            "{}  {kind}  {}  {:<10}  {}",
            r.id,
            paint(r.status),
            r.mode.as_str(),
            r.created_at.format("%Y-%m-%d %H:%M")
        );
    }
}

/// Redraws the screen in place for `--watch`: clear, move to the top, print.
pub fn redraw(screen: &str) {
    let mut stdout = std::io::stdout();
    if stdout.is_terminal() {
        let _ = write!(stdout, "\x1b[2J\x1b[H");
    }
    let _ = write!(stdout, "{screen}");
    let _ = stdout.flush();
}
