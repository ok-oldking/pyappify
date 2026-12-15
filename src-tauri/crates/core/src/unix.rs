use std::path::Path;

pub(crate) fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(source, destination)
}

pub(crate) fn interpreter(_gui: bool) -> &'static str {
    "bin/python3"
}
