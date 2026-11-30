use super::{MAX_FRAME_LEN, body_len, header};

#[test]
fn a_header_announces_its_body_length_big_endian()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(header(0x0001_0203)?, [0x00, 0x01, 0x02, 0x03]);
    assert_eq!(
        body_len([0x00, 0x01, 0x02, 0x03], MAX_FRAME_LEN)?,
        0x0001_0203
    );
    Ok(())
}

#[test]
fn a_frame_over_16_mib_is_refused_both_ways()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(header(16_777_216)?, [0x01, 0x00, 0x00, 0x00]);
    assert_eq!(body_len([0x01, 0x00, 0x00, 0x00], usize::MAX)?, 16_777_216);
    let refused = "frame of 16777217 bytes exceeds the 16777216-byte limit";
    assert_eq!(
        header(16_777_217).map_err(|error| error.to_string()),
        Err(String::from(refused))
    );
    assert_eq!(
        body_len([0x01, 0x00, 0x00, 0x01], usize::MAX)
            .map_err(|error| error.to_string()),
        Err(String::from(refused))
    );
    Ok(())
}

#[test]
fn a_frame_over_the_readers_limit_is_refused() {
    assert_eq!(
        body_len([0x00, 0x00, 0x10, 0x01], 4096)
            .map_err(|error| error.to_string()),
        Err(String::from(
            "frame of 4097 bytes exceeds the 4096-byte limit"
        ))
    );
}
