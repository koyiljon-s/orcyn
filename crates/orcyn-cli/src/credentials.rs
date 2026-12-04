//! Where `orcyn login` keeps the API key: ~/.config/orcyn/credentials,
//! readable only by you (permissions 600).

use std::io::{BufRead, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

fn path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".config/orcyn/credentials"))
}

pub fn login() -> Result<()> {
    eprint!("Paste your API key: ");
    std::io::stderr().flush()?;
    let mut key = String::new();
    std::io::stdin().lock().read_line(&mut key)?;
    let key = key.trim();
    if !key.starts_with("orcyn_sk_") {
        bail!("that doesn't look like an Orcyn API key (they start with orcyn_sk_)");
    }

    let path = path()?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, format!("{key}\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    println!("saved to {}", path.display());
    Ok(())
}

pub fn load() -> Result<String> {
    let path = path()?;
    let key = std::fs::read_to_string(&path)
        .with_context(|| format!("no API key: run `orcyn login` or set ORCYN_API_KEY ({} not found)", path.display()))?;
    Ok(key.trim().to_string())
}
