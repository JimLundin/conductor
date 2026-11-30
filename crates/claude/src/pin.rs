use agents::pin::{Package, Pin};

use crate::prelude::*;

pub mod pins;

fn platform(os: &str, arch: &str, musl: bool) -> Option<&'static str> {
    Some(match (os, arch, musl) {
        ("linux", "x86_64", true) => "linux-x64-musl",
        ("linux", "aarch64", true) => "linux-arm64-musl",
        ("linux", "x86_64", false) => "linux-x64",
        ("linux", "aarch64", false) => "linux-arm64",
        ("macos", "x86_64", _) => "darwin-x64",
        ("macos", "aarch64", _) => "darwin-arm64",
        ("windows", "x86_64", _) => "win32-x64",
        ("windows", "aarch64", _) => "win32-arm64",
        _ => return None,
    })
}

#[must_use]
pub fn pin(os: &str, arch: &str, exe: &str, musl: bool) -> Option<Pin> {
    let platform = platform(os, arch, musl)?;
    Some(Pin {
        version: String::from(pins::VERSION),
        url: format!(
            "https://downloads.claude.ai/claude-code-releases/{}/{platform}/claude{exe}",
            pins::VERSION
        ),
        sha256: pins::sha256(platform)?,
        package: Package::Binary,
        binary: format!("claude{exe}"),
    })
}

#[cfg(test)]
mod tests;
