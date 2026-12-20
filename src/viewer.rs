use anyhow::Context;
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
};

pub fn load_file(path: &Path) -> anyhow::Result<String> {
    let mut file = BufReader::with_capacity(
        64 * 1024,
        File::open(path).with_context(|| format!("could not open {}", path.display()))?,
    );
    let mut content = String::new();
    file.read_to_string(&mut content)
        .with_context(|| format!("could not read {}", path.display()))?;
    Ok(content)
}
