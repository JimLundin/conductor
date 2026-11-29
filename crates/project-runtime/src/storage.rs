use std::fs::{File, OpenOptions};
use std::path::Path;

use redb::Database;

pub const CACHE_BYTES: usize = 1024 * 1024;

pub const FILE: &str = "issue-cache.redb";

pub fn private(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)
}

pub struct Storage {
    pub database: Database,
    _lease: File,
}

pub fn opened(path: &Path) -> Result<Storage, String> {
    let lease = private(&path.with_extension("lock"))
        .map_err(|error| error.to_string())?;
    lease.lock().map_err(|error| error.to_string())?;
    let file = private(path).map_err(|error| error.to_string())?;
    let database = Database::builder()
        .set_cache_size(CACHE_BYTES)
        .create_file(file)
        .map_err(|error| error.to_string())?;
    Ok(Storage {
        database,
        _lease: lease,
    })
}
