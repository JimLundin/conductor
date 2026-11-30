use anyhow::Context;
use std::path::Path;

use host::log::{Epoch, Event};
use host::session::SessionId;
use link::CommandId;
use link::CommandResult;
use redb::{
    Database, ReadableDatabase, ReadableTable, TableDefinition,
    WriteTransaction,
};
use serde::{Serialize, de::DeserializeOwned};

const EVENTS: TableDefinition<u64, Vec<u8>> = TableDefinition::new("events");
const META: TableDefinition<&str, Vec<u8>> = TableDefinition::new("metadata");
const RECEIPTS: TableDefinition<u128, Vec<u8>> =
    TableDefinition::new("command_receipts");
const CONVERSATIONS: TableDefinition<u128, Vec<u8>> =
    TableDefinition::new("conversations");

pub struct Storage {
    database: Database,
}

impl Storage {
    pub(crate) fn open(path: &Path) -> anyhow::Result<Self> {
        let database = Database::create(path)?;
        let write = database.begin_write()?;
        let _ = write.open_table(EVENTS)?;
        let _ = write.open_table(RECEIPTS)?;
        let _ = write.open_table(CONVERSATIONS)?;
        {
            let mut meta = write.open_table(META)?;
            let created = meta.get("epoch")?.is_none();
            let format = meta
                .get("format")?
                .map(|value| decode::<u32>(&value.value()))
                .transpose()?;
            let fresh = host::log::opens(created, format)
                .map_err(anyhow::Error::msg)
                .with_context(|| path.display().to_string())?;
            if fresh {
                let _ =
                    meta.insert("epoch", &encode(&crate::random_epoch()?)?)?;
                let _ = meta.insert("format", &encode(&host::log::FORMAT)?)?;
            }
        }
        write.commit()?;
        Ok(Self { database })
    }

    pub(crate) fn epoch(&self) -> anyhow::Result<Epoch> {
        let read = self.database.begin_read()?;
        let table = read.open_table(META)?;
        let value = table.get("epoch")?.context("missing database epoch")?;
        decode(&value.value())
    }

    pub(crate) fn events(&self) -> anyhow::Result<Vec<Event>> {
        let read = self.database.begin_read()?;
        let table = read.open_table(EVENTS)?;
        table
            .iter()?
            .map(|row| {
                let (_, value) = row?;
                decode(&value.value())
            })
            .collect()
    }

    pub(crate) fn conversation(
        &self,
        session: SessionId,
    ) -> anyhow::Result<Option<String>> {
        let read = self.database.begin_read()?;
        let table = read.open_table(CONVERSATIONS)?;
        table
            .get(session.0)?
            .map(|value| decode(&value.value()))
            .transpose()
    }

    pub(crate) fn begin(&self) -> anyhow::Result<WriteTransaction> {
        Ok(self.database.begin_write()?)
    }

    pub(crate) fn receipt(
        &self,
        key: CommandId,
    ) -> anyhow::Result<Option<CommandResult>> {
        let read = self.database.begin_read()?;
        let table = read.open_table(RECEIPTS)?;
        table
            .get(key.0.as_u128())?
            .map(|value| decode(&value.value()))
            .transpose()
    }
}

fn event(write: &WriteTransaction, event: &Event) -> anyhow::Result<()> {
    let encoded = encode(event)?;
    let _ = write.open_table(EVENTS)?.insert(event.seq.0, &encoded)?;
    Ok(())
}

fn conversation(
    write: &WriteTransaction,
    session: SessionId,
    id: &str,
) -> anyhow::Result<()> {
    let encoded = encode(&id.to_owned())?;
    let _ = write
        .open_table(CONVERSATIONS)?
        .insert(session.0, &encoded)?;
    Ok(())
}

pub fn store_receipt(
    write: &WriteTransaction,
    key: CommandId,
    result: &CommandResult,
) -> anyhow::Result<()> {
    let encoded = encode(result)?;
    let _ = write
        .open_table(RECEIPTS)?
        .insert(key.0.as_u128(), &encoded)?;
    Ok(())
}

pub fn write(
    write: &WriteTransaction,
    what: &host::log::Write,
) -> anyhow::Result<()> {
    match what {
        host::log::Write::Event(logged) => event(write, logged),
        host::log::Write::Conversation(session, id) => {
            conversation(write, *session, id)
        }
    }
}

fn encode<T: Serialize>(value: &T) -> anyhow::Result<Vec<u8>> {
    Ok(postcard::to_stdvec(value)?)
}

fn decode<T: DeserializeOwned>(value: &[u8]) -> anyhow::Result<T> {
    Ok(postcard::from_bytes(value)?)
}

#[cfg(test)]
mod trace;

#[cfg(test)]
mod tests;
