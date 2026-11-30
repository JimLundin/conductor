use crate::fleet::Reply;

use super::{decode, encode};

#[test]
fn fleet_traffic_is_postcard() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(encode(&Reply::Refused)?, b"\x04");
    assert_eq!(decode::<Reply>(b"\x04")?, Reply::Refused);
    Ok(())
}
