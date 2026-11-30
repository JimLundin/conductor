#[test]
fn a_provider_travels_as_the_name_its_plugin_declares()
-> Result<(), Box<dyn std::error::Error>> {
    let gemini = super::Provider::new("gemini");
    assert_eq!(serde_json::to_string(&gemini)?, "\"gemini\"");
    assert_eq!(
        serde_json::from_str::<super::Provider>("\"gemini\"")?,
        gemini
    );
    assert_eq!(
        postcard::from_bytes::<super::Provider>(&postcard::to_allocvec(
            &gemini
        )?)?,
        gemini
    );
    assert_eq!(gemini.name(), "gemini");
    Ok(())
}
