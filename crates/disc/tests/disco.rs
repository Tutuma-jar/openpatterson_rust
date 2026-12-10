//! Abre la imagen real del disco, si se indica en `OPENPATTERSON_DISC` (un `.cue`, `.bin` o `.iso`).
//! Sin la variable, la prueba se salta: el repositorio no contiene datos del disco.

#[test]
fn imagen_real() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let files = disc.files();
    assert!(files.len() > 600, "solo {} archivos", files.len());
    let cnf = disc.read_file("SYSTEM.CNF").expect("SYSTEM.CNF");
    assert!(cnf.starts_with(b"BOOT"), "SYSTEM.CNF inesperado");
    for (path, entry) in &files {
        assert!(
            entry.lba + entry.sectors() <= disc.image().sector_count(),
            "{path} se sale de la imagen"
        );
    }
}
