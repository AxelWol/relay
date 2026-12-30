//! `asset!` only takes files of this crate, so the shared design is copied in before each build.
use std::{fs, io, path::Path};

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    println!("cargo::rerun-if-changed={}", from.display());
    let new = fs::read(from)?;
    // Writing the same again would make every build start from the beginning.
    if fs::read(to).ok().as_ref() == Some(&new) { return Ok(()) }
    fs::create_dir_all(to.parent().unwrap_or(to))?;
    fs::write(to, new)
}

fn main() -> io::Result<()> {
    let (design, assets) = (Path::new("../../design"), Path::new("assets"));
    println!("cargo::rerun-if-changed=assets");
    for f in fs::read_dir(design)? {
        let name = f?.file_name();
        let n = name.to_string_lossy();
        let to = if n.ends_with(".woff2") || n.starts_with("FONT") || n == "font.css" { assets.join("fonts") } else { assets.into() };
        copy(&design.join(&name), &to.join(&name))?;
    }
    Ok(())
}
