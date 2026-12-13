//! Compiles every `.proto` file under the checkout's `proto/` and generates its messages, its
//! clients and its services: bytes fields as `Bytes`, so output passes on without a copy, and
//! each message named, so it can travel as a status's detail.

use std::path::{Path, PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../proto");
    let mut files = Vec::new();
    collect(&root, &root, &mut files)?;
    files.sort();
    println!("cargo:rerun-if-changed={}", root.display());
    for file in &files {
        println!("cargo:rerun-if-changed={}", root.join(file).display());
    }
    let descriptors = protox::compile(&files, [&root])?;
    let mut config = tonic_prost_build::Config::new();
    config.enable_type_names();
    tonic_prost_build::configure()
        .bytes(".")
        .compile_fds_with_config(descriptors, config)?;
    Ok(())
}

/// Every `.proto` file under `dir`, named from `root`.
fn collect(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(root, &path, files)?;
        } else if path.extension().is_some_and(|extension| extension == "proto")
            && let Ok(named) = path.strip_prefix(root)
        {
            files.push(named.to_path_buf());
        }
    }
    Ok(())
}
