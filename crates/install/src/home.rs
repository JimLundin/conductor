use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use agents::{Config, HomeKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Home {
    User,
    Private(PathBuf),
}

impl Home {
    pub fn private(
        data_dir: &Path,
        instance: &str,
        config: &Config,
    ) -> std::io::Result<Self> {
        let dir = data_dir.join("home").join(instance);
        std::fs::create_dir_all(&dir)?;
        write_once(&dir.join(&config.file), &config.contents)?;
        Ok(Self::Private(dir))
    }

    #[must_use]
    pub const fn kind(&self) -> HomeKind {
        match self {
            Self::User => HomeKind::User,
            Self::Private(_) => HomeKind::Private,
        }
    }
}

fn write_once(path: &Path, contents: &str) -> std::io::Result<()> {
    let opened = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path);
    match opened {
        Ok(mut file) => file.write_all(contents.as_bytes()),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests;
