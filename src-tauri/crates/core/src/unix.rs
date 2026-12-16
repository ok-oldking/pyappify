use std::path::Path;

pub(crate) fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(source, destination)
}

pub(crate) fn stop_with_launcher(_child: &tokio::process::Child) {}

pub(crate) fn interpreter(_gui: bool) -> &'static str {
    "bin/python3"
}
