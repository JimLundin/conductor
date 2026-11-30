use install::Home;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::path::Path;

use codex::CodexCredential;
use codex::Edit;
use toml_edit::{DocumentMut, Item, Table, TableLike, value};

use super::server::Error;

pub fn write(
    home: &Home,
    credential: Option<&CodexCredential>,
) -> Result<(), Error> {
    let Home::Private(dir) = home else {
        return Ok(());
    };
    let path = dir.join("config.toml");
    let failed = |err| Error::Command(format!("{}: {err}", path.display()));
    let text = read_or_empty(&path).map_err(failed)?;
    let config = with_provider(&text, credential).map_err(|reason| {
        Error::Command(format!("{}: {reason}", path.display()))
    })?;
    replace(&path, |file| file.write_all(config.as_bytes())).map_err(failed)
}

fn replace(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("missing config directory"))?;
    let mut next = tempfile::NamedTempFile::new_in(dir)?;
    write(next.as_file_mut())?;
    next.rewind()?;
    let mut staged = String::new();
    next.read_to_string(&mut staged)?;
    staged.parse::<DocumentMut>().map_err(|_| {
        io::Error::new(ErrorKind::InvalidData, "invalid replacement TOML")
    })?;
    match path.metadata() {
        Ok(metadata) => {
            next.as_file().set_permissions(metadata.permissions())?;
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    next.as_file().sync_all()?;
    next.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn read_or_empty(path: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(String::new()),
        read => read,
    }
}

fn with_provider(
    text: &str,
    credential: Option<&CodexCredential>,
) -> Result<String, String> {
    let mut config = text
        .parse::<DocumentMut>()
        .map_err(|_| String::from("invalid TOML"))?;
    for edit in codex::config_edits(credential) {
        apply(config.as_table_mut(), edit)?;
    }
    Ok(config.to_string())
}

fn apply(root: &mut Table, edit: Edit) -> Result<(), String> {
    match edit {
        Edit::Remove(path) => {
            let _ = edit_nested_key(root, &path, false, |table, key| {
                table.remove(key);
            });
            Ok(())
        }
        Edit::Set { path, value: text } => {
            edit_nested_key(root, &path, true, |table, key| {
                table.insert(key, value(text));
            })
        }
        Edit::Table { path, entries } => {
            edit_nested_key(root, &path, true, |table, key| {
                table.insert(key, Item::Table(entries.into_iter().collect()));
            })
        }
        Edit::RemoveIfEmpty(path) => {
            let _ = edit_nested_key(root, &path, false, |table, key| {
                if table
                    .get(key)
                    .and_then(Item::as_table_like)
                    .is_some_and(TableLike::is_empty)
                {
                    table.remove(key);
                }
            });
            Ok(())
        }
    }
}

fn edit_nested_key(
    root: &mut dyn TableLike,
    path: &[String],
    create: bool,
    change: impl FnOnce(&mut dyn TableLike, &str),
) -> Result<(), String> {
    let (key, tables) = path.split_last().ok_or("empty config key")?;
    let table = tables.iter().try_fold(root, |table, name| {
        if create && !table.contains_key(name) {
            let mut implicit = Table::new();
            implicit.set_implicit(true);
            table.insert(name, Item::Table(implicit));
        }
        table
            .get_mut(name)
            .and_then(Item::as_table_like_mut)
            .ok_or_else(|| format!("{name} must be a table"))
    })?;
    change(table, key);
    Ok(())
}

#[cfg(test)]
mod tests;
