//! Shared checks for packaging, launch and update preflight.
use anyhow::{ensure, Context, Result};
use semver::Version;

pub fn check_launcher(installed: &str, minimum: Option<&str>) -> Result<()> {
    let Some(minimum) = minimum else {
        return Ok(());
    };
    let parse = |s: &str| Version::parse(s.strip_prefix('v').unwrap_or(s));
    let actual = parse(installed).context("Invalid launcher version")?;
    let required =
        parse(minimum).with_context(|| format!("Invalid minimum_launcher_version: {minimum}"))?;
    ensure!(!actual.cmp_precedence(&required).is_lt(),
        "This app requires launcher {required} or later (installed {actual}). Download the full installer.");
    Ok(())
}

/// Profile values are a series or patch, not a floating-point number or a PEP 440 range.
pub fn python_series(spec: &str) -> Result<(u32, u32)> {
    let parts = spec
        .split('.')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .with_context(|| format!("Invalid requires_python: {spec:?}"))?;
    ensure!(
        matches!(parts.len(), 2 | 3),
        "Expected requires_python X.Y or X.Y.Z, got {spec:?}"
    );
    let series = (parts[0], parts[1]);
    ensure!(
        series >= (3, 10),
        "Python {spec} requires launcher 1.x. Launcher 2.x needs Python 3.10 or later."
    );
    Ok(series)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimum_compares_prereleases_and_ignores_build_metadata() {
        assert!(check_launcher("v2.1.0-beta.2", Some("2.1.0")).is_err());
        assert!(check_launcher("v2.1.0-beta.12", Some("2.1.0-beta.2")).is_ok());
        assert!(check_launcher("2.1.0", Some("2.1.0+build")).is_ok());
        assert!(check_launcher("2.0.1", Some("2.x")).is_err());
        assert!(check_launcher("2.0.0", None).is_ok());
    }

    #[test]
    fn python_minimum_is_numeric() {
        for value in ["3.9", "3.8.11", "3.10.rc", "3", "3.10.1.2"] {
            assert!(python_series(value).is_err(), "{value}");
        }
        assert_eq!(python_series("3.10.16").unwrap(), (3, 10));
    }
}
