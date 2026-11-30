use iroh::RelayUrl;
use url::Url;

#[must_use]
pub fn n0_relays() -> iroh::RelayMap {
    iroh::defaults::prod::default_relay_map()
        .urls::<Vec<RelayUrl>>()
        .iter()
        .map(without_root_dot)
        .collect()
}

#[must_use]
pub fn without_root_dot(url: &RelayUrl) -> RelayUrl {
    let plain = Url::from(url.clone());
    plain
        .host_str()
        .and_then(|dotted| dotted.strip_suffix('.'))
        .map(str::to_owned)
        .and_then(|host| {
            let mut undotted = plain.clone();
            undotted.set_host(Some(&host)).ok().map(|()| undotted)
        })
        .map_or_else(|| url.clone(), RelayUrl::from)
}

#[cfg(test)]
mod tests;
