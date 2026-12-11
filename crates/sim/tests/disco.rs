//! Compara la tabla de senos con la de libgte del SLUS, si se indica la imagen del disco en
//! `OPENPATTERSON_DISC` (un `.cue`, `.bin` o `.iso`). Sin la variable, se salta.

/// La tabla de un cuarto de seno que lee `sin_1` (0x8001C9E4: `lui at, 0x8003` y `lh v0, 0x47EC(at)`).
const TABLA_SLUS: u32 = 0x8003_47EC;

#[test]
fn senos_como_libgte() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let slus = disc
        .files()
        .into_iter()
        .map(|(p, _)| p)
        .find(|p| p.starts_with("SLUS_"))
        .expect("el ejecutable SLUS");
    let data = disc.read_file(&slus).expect("leer el SLUS");
    let exe = assets::exe::PsxExe::parse(&data).expect("PS-X EXE");
    let img = exe.image();
    let off = img.offset(TABLA_SLUS).expect("tabla dentro del texto");
    for i in 0..=1024usize {
        let b = &img.bytes[off + 2 * i..off + 2 * i + 2];
        let v = i32::from(i16::from_le_bytes([b[0], b[1]]));
        assert_eq!(sim::trig::rsin(i as i32), v, "entrada {i}");
    }
}

/// La tabla de 192 raíces de `SquareRoot0` (⌊√k · 512⌋ para k de 64 a 255) está en el SLUS tal como la
/// calcula [`sim::trig::raiz0`].
#[test]
fn raices_como_libgte() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let slus = disc
        .files()
        .into_iter()
        .map(|(p, _)| p)
        .find(|p| p.starts_with("SLUS_"))
        .expect("el ejecutable SLUS");
    let data = disc.read_file(&slus).expect("leer el SLUS");
    let exe = assets::exe::PsxExe::parse(&data).expect("PS-X EXE");
    let img = exe.image();
    let tabla: Vec<u8> = (64u64..256)
        .flat_map(|k| (sim::trig::isqrt(k << 18) as u16).to_le_bytes())
        .collect();
    assert!(
        img.bytes
            .windows(tabla.len())
            .any(|w| w == tabla.as_slice()),
        "la tabla de SquareRoot0 no está en el SLUS"
    );
}
