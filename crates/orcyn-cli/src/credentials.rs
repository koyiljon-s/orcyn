//! What `orcyn login` saves: the API key and (optionally) the API address, in
//! ~/.config/orcyn/credentials, readable only by you (permissions 600).
//!
//! File format, one setting per line:
//!   api_url=https://api.orcyn.xyz
//!   api_key=orcyn_sk_...
//! (Older files hold just the key on one line; still accepted.)

use std::io::{BufRead, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

#[derive(Default)]
pub struct Saved {
    pub api_url: Option<String>,
    pub api_key: Option<String>,
}

fn path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".config/orcyn/credentials"))
}

pub fn login(api_url: Option<String>) -> Result<()> {
    eprint!("Paste your API key: ");
    std::io::stderr().flush()?;
    let mut key = String::new();
    std::io::stdin().lock().read_line(&mut key)?;
    let key = key.trim();
    if !key.starts_with("orcyn_sk_") {
        bail!("that doesn't look like an Orcyn API key (they start with orcyn_sk_)");
    }

    // Keep a previously saved address unless a new one is given.
    let api_url = api_url
        .map(|u| u.trim_end_matches('/').to_string())
        .or(load().api_url);
    let mut contents = String::new();
    if let Some(url) = &api_url {
        contents.push_str(&format!("api_url={url}\n"));
    }
    contents.push_str(&format!("api_key={key}\n"));

    let path = path()?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    println!("saved to {}", path.display());
    if let Some(url) = api_url {
        println!("API: {url}");
    }
    Ok(())
}

/// Whatever was saved; empty if nothing was.
pub fn load() -> Saved {
    let Ok(path) = path() else {
        return Saved::default();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Saved::default();
    };
    let mut saved = Saved::default();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(v) = line.strip_prefix("api_url=") {
            saved.api_url = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("api_key=") {
            saved.api_key = Some(v.to_string());
        } else if line.starts_with("orcyn_sk_") {
            saved.api_key = Some(line.to_string());
        }
    }
    saved
}
