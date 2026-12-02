//! What was built: the version from `Cargo.toml` and the git commit (see `build.rs`).

/// The workspace version, e.g. `0.1.0`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The full git commit the binary was built from, if the build knew it.
pub fn commit() -> Option<&'static str> {
    option_env!("SSHRR_BUILD_SHA").filter(|s| !s.is_empty())
}

/// `<program> <version>`, plus ` (<short commit>)` when the commit is known.
pub fn version_line(program: &str) -> String {
    match commit() {
        Some(sha) => format!("{program} {VERSION} ({})", &sha[..sha.len().min(12)]),
        None => format!("{program} {VERSION}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_version_line_names_the_program_and_version() {
        let line = super::version_line("sshrr");
        assert!(line.starts_with("sshrr ") && line.contains(super::VERSION), "{line}");
    }
}
