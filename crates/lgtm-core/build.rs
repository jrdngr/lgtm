fn main() {
    // Grammars with no crate, vendored from their repos.
    grammar("gorp", &["parser.c"]);
    grammar("roc", &["parser.c", "scanner.c"]);
}

fn grammar(name: &str, files: &[&str]) {
    let src = format!("grammars/{name}/src");
    let mut build = cc::Build::new();
    build
        .include(&src)
        .flag_if_supported("-Wno-unused-parameter")
        .flag_if_supported("-Wno-unused-function");
    for file in files {
        build.file(format!("{src}/{file}"));
    }
    build.compile(&format!("tree-sitter-{name}"));
    println!("cargo:rerun-if-changed={src}");
}
