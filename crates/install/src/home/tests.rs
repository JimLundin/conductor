use super::Home;

#[test]
fn a_home_gets_its_config_once() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir()
        .join(format!("conductor-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config = claude::profile().config;
    let home = Home::private(&dir, "work", &config)?;
    let settings = dir.join("home/work/settings.json");
    let written = std::fs::read_to_string(&settings)?;
    std::fs::write(&settings, "{}")?;
    let again = Home::private(&dir, "work", &config)?;
    let other = Home::private(&dir, "personal", &config)?;
    assert_eq!(
        (
            home,
            again,
            other,
            written,
            std::fs::read_to_string(&settings)?
        ),
        (
            Home::Private(dir.join("home/work")),
            Home::Private(dir.join("home/work")),
            Home::Private(dir.join("home/personal")),
            config.contents,
            String::from("{}")
        )
    );
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
