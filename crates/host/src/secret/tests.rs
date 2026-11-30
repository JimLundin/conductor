use super::{Secret, StoreFiles, StoreKey, store_key, stored};

#[test]
fn a_store_key_is_where_its_store_was_created() {
    let slot = Some([1; 32]);
    let file = Some([2; 32]);
    let files = |slot, file, sealed, file_only| StoreFiles {
        slot,
        file,
        sealed,
        file_only,
    };
    assert_eq!(
        [
            store_key(&files(slot, file, true, true)),
            store_key(&files(None, file, true, false)),
            store_key(&files(None, None, true, true)),
            store_key(&files(None, None, false, true)),
            store_key(&files(None, None, false, false)),
        ],
        [
            StoreKey::Keystore([1; 32]),
            StoreKey::File([2; 32]),
            StoreKey::Lost,
            StoreKey::NewInFile,
            StoreKey::NewInKeystore,
        ]
    );
}

#[test]
fn a_secret_is_64_hex_digits_or_missing() {
    let hex = "ab".repeat(32);
    assert_eq!(
        [
            stored(Some(&format!("{hex}\n"))),
            stored(None),
            stored(Some("nope")),
            stored(Some(&"ab".repeat(16))),
        ],
        [
            Secret::Key([0xab; 32]),
            Secret::Missing,
            Secret::Malformed,
            Secret::Malformed,
        ]
    );
}
