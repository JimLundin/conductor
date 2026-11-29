use std::fs;
use std::path::Path;

use home::layout::HOME_FILE;
use toml_edit::{DocumentMut, InlineTable, Item, Table, TableLike, Value};

pub fn record(
    root: &Path,
    table: &[&str],
    entries: &str,
) -> Result<(), String> {
    let path = root.join(HOME_FILE);
    let failed = |why: String| format!("{}: {why}", path.display());
    let text =
        fs::read_to_string(&path).map_err(|err| failed(err.to_string()))?;
    let mut document: DocumentMut =
        text.parse().map_err(|err| failed(format!("{err}")))?;
    let added: DocumentMut =
        entries.parse().map_err(|err| failed(format!("{err}")))?;
    let target = table_at(document.as_table_mut(), table)
        .ok_or_else(|| failed(format!("{} is not a table", table.join("."))))?;
    for (key, item) in added.iter() {
        target.insert(key, item.clone());
    }
    fs::write(&path, document.to_string())
        .map_err(|err| failed(err.to_string()))
}

fn table_at<'a>(
    table: &'a mut Table,
    keys: &[&str],
) -> Option<&'a mut dyn TableLike> {
    let Some((key, rest)) = keys.split_first() else {
        return Some(table);
    };
    let implicit = || {
        let mut fresh = Table::new();
        fresh.set_implicit(true);
        Item::Table(fresh)
    };
    match table.entry(key).or_insert_with(implicit) {
        Item::Table(inner) => table_at(inner, rest),
        Item::Value(Value::InlineTable(inner)) => inline_at(inner, rest),
        _ => None,
    }
}

fn inline_at<'a>(
    table: &'a mut InlineTable,
    keys: &[&str],
) -> Option<&'a mut dyn TableLike> {
    let Some((key, rest)) = keys.split_first() else {
        return Some(table);
    };
    match table
        .entry(*key)
        .or_insert_with(|| Value::InlineTable(InlineTable::new()))
    {
        Value::InlineTable(inner) => inline_at(inner, rest),
        _ => None,
    }
}
