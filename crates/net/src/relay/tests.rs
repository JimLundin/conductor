use iroh::RelayUrl;

use super::without_root_dot;

#[test]
fn strips_the_root_dot_from_relay_hosts()
-> Result<(), Box<dyn std::error::Error>> {
    let fqdn = "https://euc1-1.relay.n0.iroh.link./".parse::<RelayUrl>()?;
    assert_eq!(
        without_root_dot(&fqdn).to_string(),
        "https://euc1-1.relay.n0.iroh.link/"
    );
    let plain = "https://relay.example.com/".parse::<RelayUrl>()?;
    assert_eq!(
        without_root_dot(&plain).to_string(),
        "https://relay.example.com/"
    );
    Ok(())
}
