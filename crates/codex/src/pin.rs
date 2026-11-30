use agents::pin::{Package, Pin};

use crate::prelude::*;

pub mod pins;

fn platform(os: &str, arch: &str) -> Option<&'static str> {
    Some(match (os, arch) {
        ("linux", "x86_64") => "x86_64-unknown-linux-musl",
        ("linux", "aarch64") => "aarch64-unknown-linux-musl",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        ("windows", "aarch64") => "aarch64-pc-windows-msvc",
        _ => return None,
    })
}

#[must_use]
pub fn pin(os: &str, arch: &str, exe: &str, _musl: bool) -> Option<Pin> {
    let platform = platform(os, arch)?;
    Some(Pin {
        version: String::from(pins::VERSION),
        url: format!(
            "https://github.com/openai/codex/releases/download/rust-v{}/codex-package-{platform}.tar.gz",
            pins::VERSION
        ),
        sha256: pins::sha256(platform)?,
        package: Package::Archive,
        binary: format!("bin/codex{exe}"),
    })
}

#[cfg(test)]
mod tests;
