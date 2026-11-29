use home::ProjectId;
use home::backend::Selection;
use home::milestone::Record;
use redb::{ReadableDatabase, TableDefinition, TableError};
use std::path::{Path, PathBuf};

use crate::storage::{FILE, opened};

const MILESTONES: TableDefinition<&[u8], &[u8]> =
    TableDefinition::new("milestones/1");

pub struct MilestoneCache {
    path: PathBuf,
    key: Vec<u8>,
}

fn failed(error: impl std::fmt::Display) -> String {
    format!("the milestone cache: {error}")
}

impl MilestoneCache {
    pub fn new(
        data: &Path,
        project: ProjectId,
        selection: Option<&Selection>,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(data).map_err(failed)?;
        Ok(Self {
            path: data.join(FILE),
            key: postcard::to_stdvec(&(project, selection)).map_err(failed)?,
        })
    }

    pub fn load(&self) -> Result<Vec<Record>, String> {
        let storage = opened(&self.path).map_err(failed)?;
        let txn = storage.database.begin_read().map_err(failed)?;
        let table = match txn.open_table(MILESTONES) {
            Ok(table) => table,
            Err(TableError::TableDoesNotExist(_)) => return Ok(Vec::new()),
            Err(error) => return Err(failed(error)),
        };
        table
            .get(self.key.as_slice())
            .map_err(failed)?
            .map(|bytes| postcard::from_bytes(bytes.value()))
            .transpose()
            .map_err(failed)
            .map(Option::unwrap_or_default)
    }

    pub fn keep(&self, records: &[Record]) -> Result<(), String> {
        let storage = opened(&self.path).map_err(failed)?;
        let txn = storage.database.begin_write().map_err(failed)?;
        let bytes = postcard::to_stdvec(records).map_err(failed)?;
        let mut table = txn.open_table(MILESTONES).map_err(failed)?;
        table
            .insert(self.key.as_slice(), bytes.as_slice())
            .map_err(failed)?;
        drop(table);
        txn.commit().map_err(failed)
    }
}
