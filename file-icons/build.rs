// Embeds the Material Icon Theme's SVGs, sorted by name for a binary search.
use std::path::Path;
use std::{env, fs};

fn main() {
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("material-icon-theme/icons");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut names: Vec<String> = fs::read_dir(&dir)
        .expect("material-icon-theme/icons")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".svg"))
        .collect();
    names.sort();
    let mut code = String::from("const SVGS: &[(&str, &[u8])] = &[\n");
    for name in names {
        code += &format!("    ({name:?}, include_bytes!({:?})),\n", dir.join(&name).to_str().unwrap());
    }
    code += "];\n";
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("svgs.rs"), code).unwrap();
}
