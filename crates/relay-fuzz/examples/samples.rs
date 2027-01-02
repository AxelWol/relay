//! Writes the genuine samples into a folder, for `fuzz/` to begin with: samples FOLDER
fn main() {
    let to = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder"));
    for r in relay_fuzz::READERS {
        let d = to.join(r.name);
        std::fs::create_dir_all(&d).unwrap();
        for (i, s) in (r.samples)().iter().enumerate() { std::fs::write(d.join(format!("sample{i}")), s).unwrap(); }
    }
}
