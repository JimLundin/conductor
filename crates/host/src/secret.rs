#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Secret {
    Key([u8; 32]),
    Missing,
    Malformed,
}

#[must_use]
pub fn stored(text: Option<&str>) -> Secret {
    text.map_or(Secret::Missing, |hex| {
        data_encoding::HEXLOWER
            .decode(hex.trim().as_bytes())
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(Secret::Malformed, Secret::Key)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreFiles {
    pub slot: Option<[u8; 32]>,
    pub file: Option<[u8; 32]>,
    pub sealed: bool,
    pub file_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreKey {
    Keystore([u8; 32]),
    File([u8; 32]),
    NewInKeystore,
    NewInFile,
    Lost,
}

#[must_use]
pub const fn store_key(found: &StoreFiles) -> StoreKey {
    match (found.slot, found.file, found.sealed, found.file_only) {
        (Some(slot), ..) => StoreKey::Keystore(slot),
        (None, Some(key), ..) => StoreKey::File(key),
        (None, None, true, _) => StoreKey::Lost,
        (None, None, false, true) => StoreKey::NewInFile,
        (None, None, false, false) => StoreKey::NewInKeystore,
    }
}

#[cfg(test)]
mod tests;
