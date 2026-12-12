//! Compila el C del decomp para el nativo (tools/nativo/README.md).
//!
//! Sin `OPENPATTERSON_DECOMP` no se compila nada del juego: el programa y las pruebas se saltan con un aviso.
//! Con él:
//! 1. copia a `OUT_DIR/c` las unidades de LEVEL y las del SLUS que son del juego (`units.json`), con sus cabeceras;
//! 2. aplica los parches de `parches/` a las copias (el decomp no se toca);
//! 3. pasa a C el asm transliterado del dibujo del SLUS (`traductor.rs`), sobre el C ya preprocesado;
//! 4. compila cada unidad con clang para i686-pc-windows-msvc, y el C propio del arnés (`c/`);
//! 5. resuelve los símbolos: los datos del juego, a su dirección original (los carga el arnés del disco); las
//!    funciones del SDK, al arnés en Rust; y escribe la tabla de funciones (dirección de MIPS -> la del x86);
//! 6. lo junta todo en una biblioteca estática que enlaza Rust.

#[path = "parches.rs"]
mod parches;
#[path = "simbolos.rs"]
mod simbolos;
#[path = "traductor.rs"]
mod traductor;

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Unidades del SLUS que se compilan: el código del juego. El resto de las unidades `game` del SLUS son bibliotecas
/// de PSY-Q sin firma escritas en C contra los registros del hardware (libgpu, libspu, libsnd, libds, libpad, libcd,
/// contadores, crt0, FntPrint); las sustituye el arnés, como al resto del SDK.
const SLUS_JUEGO: &[&str] = &[
    "src/main/main_text2.c",
    "src/main/game_80010000.c",
    "src/main/game_800169FC.c",
];

/// Unidades del SLUS escritas en asm transliterado, que pasan por el traductor.
const SLUS_ASM: &[&str] = &["src/main/game_80010000.c", "src/main/game_800169FC.c"];

/// Opciones de clang para el C del juego (plan, fase N1).
const CFLAGS: &[&str] = &[
    "--target=i686-pc-windows-msvc",
    "-DPORTABLE",
    "-std=gnu89",
    "-ffreestanding",
    "-nostdinc",
    "-O1",
    "-fwrapv",
    "-fno-strict-aliasing",
    "-fno-omit-frame-pointer",
    "-fno-delete-null-pointer-checks",
    // Coma flotante de precisión simple exacta (la de la consola es software IEEE): SSE, no x87.
    "-msse2",
    "-mfpmath=sse",
    "-fno-ms-extensions",
    "-fno-ms-compatibility",
    // Sin builtins: memcpy & co. son las de la consola (renombradas en nativo.h).
    "-fno-builtin",
    "-gcodeview",
    "-w",
    "-Wno-error=implicit-function-declaration",
    "-Wno-error=int-conversion",
    "-Wno-error=incompatible-pointer-types",
    "-Wno-error=return-type",
    "-Wno-error=implicit-int",
];

fn main() {
    println!("cargo::rustc-check-cfg=cfg(sin_decomp)");
    println!("cargo::rerun-if-env-changed=OPENPATTERSON_DECOMP");
    println!("cargo::rerun-if-env-changed=NATIVO_CLANG");
    for dir in ["build", "parches", "include", "c"] {
        println!("cargo::rerun-if-changed={dir}");
    }
    let Some(decomp) = env::var_os("OPENPATTERSON_DECOMP").map(PathBuf::from) else {
        println!(
            "cargo::warning=OPENPATTERSON_DECOMP no está definida: el nativo se compila sin el C del juego y no corre"
        );
        println!("cargo::rustc-cfg=sin_decomp");
        return;
    };
    let raiz = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let clang = buscar_clang();
    let bin = clang.parent().unwrap().to_path_buf();

    // 1. Copias.
    let c = out.join("c");
    let _ = fs::remove_dir_all(&c);
    let unidades_level = unidades(&decomp, "level");
    let mut fuentes: Vec<String> = unidades_level.clone();
    fuentes.extend(SLUS_JUEGO.iter().map(|s| s.to_string()));
    copiar_dir(&decomp.join("src/level"), &c.join("src/level"));
    copiar_dir(&decomp.join("src/main"), &c.join("src/main"));
    let _ = fs::remove_dir_all(c.join("src/main/sdk"));

    // 2. Parches.
    let aplicados = parches::aplicar(&raiz.join("parches"), &c);
    fs::write(out.join("parches_aplicados.txt"), aplicados.join("\n")).unwrap();

    // Opciones comunes.
    let mut flags: Vec<String> = CFLAGS.iter().map(|s| s.to_string()).collect();
    flags.push(format!("-I{}", raiz.join("include").display()));
    flags.push(format!("-I{}", decomp.join("include").display()));
    flags.push("-include".into());
    flags.push(raiz.join("include/nativo.h").display().to_string());

    // 3 y 4. Compilación (en paralelo).
    let obj = out.join("obj");
    let _ = fs::remove_dir_all(&obj);
    fs::create_dir_all(&obj).unwrap();
    let simbolos = simbolos::Simbolos::leer(&decomp);
    let mut trabajos: Vec<(PathBuf, PathBuf, Vec<String>)> = Vec::new();
    for f in &fuentes {
        let src = c.join(f);
        let mut extra = Vec::new();
        if f.starts_with("src/level/") {
            extra.push(format!("-I{}", c.join("src/level").display()));
        }
        let src = if SLUS_ASM.contains(&f.as_str()) {
            let pre = obj.join(format!("{}.pre.c", nombre_obj(f)));
            preprocesar(&clang, &flags, &extra, &src, &pre);
            let texto = fs::read_to_string(&pre).unwrap();
            let traducido = traductor::traducir(&texto, f).unwrap_or_else(|e| panic!("{f}: {e}"));
            let dst = obj.join(format!("{}.trad.c", nombre_obj(f)));
            fs::write(&dst, traducido).unwrap();
            dst
        } else {
            src
        };
        let o = obj.join(format!("{}.obj", nombre_obj(f)));
        trabajos.push((src, o, extra));
    }
    // El C propio del arnés.
    for e in fs::read_dir(raiz.join("c")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "c") {
            let o = obj.join(format!(
                "arnes_{}.obj",
                p.file_stem().unwrap().to_string_lossy()
            ));
            trabajos.push((
                p,
                o,
                vec![
                    format!("-I{}", raiz.join("c").display()),
                    format!("-I{}", c.join("src/level").display()),
                ],
            ));
        }
    }
    compilar_todo(&clang, &flags, &trabajos);

    // 5. Símbolos.
    let nm = bin.join("llvm-nm.exe");
    let mut definidos: BTreeMap<String, (char, String)> = BTreeMap::new();
    let mut indefinidos: BTreeSet<String> = BTreeSet::new();
    for (_, o, _) in &trabajos {
        let salida = Command::new(&nm).arg(o).output().expect("llvm-nm");
        let unidad = o.file_stem().unwrap().to_string_lossy().to_string();
        for linea in String::from_utf8_lossy(&salida.stdout).lines() {
            let partes: Vec<&str> = linea.split_whitespace().collect();
            match partes.as_slice() {
                ["U", nombre] => {
                    indefinidos.insert(sin_guion(nombre));
                }
                [_, tipo, nombre] => {
                    let t = tipo.chars().next().unwrap();
                    if t != 'a' && t != 'A' {
                        definidos.insert(sin_guion(nombre), (t, unidad.clone()));
                    }
                }
                _ => {}
            }
        }
    }
    let mut absolutos: BTreeMap<String, u32> = BTreeMap::new();
    let mut del_arnes: BTreeSet<String> = BTreeSet::new();
    for s in &indefinidos {
        if definidos.contains_key(s) {
            continue;
        }
        match simbolos.clasificar(s) {
            simbolos::Clase::Dato(dir) => {
                absolutos.insert(s.clone(), dir);
            }
            simbolos::Clase::Funcion(_) | simbolos::Clase::Desconocido => {
                del_arnes.insert(s.clone());
            }
        }
    }
    let mut asm = String::from(
        "# Datos del juego en su dirección original (los carga el arnés del disco).\n",
    );
    for (s, d) in &absolutos {
        asm.push_str(&format!(".globl _{s}\n_{s} = 0x{d:08X}\n"));
    }
    let abs_s = obj.join("absolutos.s");
    fs::write(&abs_s, asm).unwrap();
    let abs_o = obj.join("absolutos.obj");
    ejecutar(
        Command::new(&clang)
            .arg("--target=i686-pc-windows-msvc")
            .arg("-c")
            .arg(&abs_s)
            .arg("-o")
            .arg(&abs_o),
    );

    // Tabla de funciones: dirección de MIPS -> función del x86, para corregir los punteros a función de los datos
    // del disco. Las del juego (definidas en el C) y las del SDK que pide el juego (en el arnés).
    let mut tabla = String::from(
        "/* Generado por build/main.rs: dirección de MIPS de cada función -> la función del nativo. */\n\
         typedef struct { unsigned int mips; void *nat; const char *nombre; } NatFn;\n",
    );
    let mut entradas: Vec<(u32, String)> = Vec::new();
    for (s, (t, _)) in &definidos {
        if *t == 'T'
            && let simbolos::Clase::Funcion(d) = simbolos.clasificar(&nombre_decomp(s))
        {
            entradas.push((d, s.clone()));
        }
    }
    for s in &del_arnes {
        if let simbolos::Clase::Funcion(d) = simbolos.clasificar(&nombre_decomp(s)) {
            entradas.push((d, s.clone()));
        }
    }
    entradas.sort();
    for (_, s) in &entradas {
        tabla.push_str(&format!("extern void {s}(void);\n"));
    }
    tabla.push_str("const NatFn nat_tabla_funciones[] = {\n");
    for (d, s) in &entradas {
        tabla.push_str(&format!("    {{ 0x{d:08X}u, (void *) {s}, \"{s}\" }},\n"));
    }
    tabla.push_str("};\n");
    tabla.push_str(&format!(
        "const int nat_num_funciones = {};\n",
        entradas.len()
    ));
    let tabla_c = obj.join("tabla_funciones.c");
    fs::write(&tabla_c, tabla).unwrap();
    let tabla_o = obj.join("tabla_funciones.obj");
    ejecutar(
        Command::new(&clang)
            .args([
                "--target=i686-pc-windows-msvc",
                "-ffreestanding",
                "-nostdinc",
                "-w",
                "-c",
            ])
            .arg(&tabla_c)
            .arg("-o")
            .arg(&tabla_o),
    );

    // Lo que el juego pide al arnés (para el README y las pruebas).
    let mut lista = String::new();
    for s in &del_arnes {
        let clase = match simbolos.clasificar(&nombre_decomp(s)) {
            simbolos::Clase::Funcion(d) => format!("0x{d:08X}"),
            _ => "-".into(),
        };
        lista.push_str(&format!("{s}\t{clase}\n"));
    }
    fs::write(out.join("pedidas_al_arnes.txt"), lista).unwrap();

    // 6. Biblioteca.
    let lib = out.join("nativo_c.lib");
    let _ = fs::remove_file(&lib);
    let mut ar = Command::new(bin.join("llvm-ar.exe"));
    ar.arg("rcs").arg(&lib);
    for (_, o, _) in &trabajos {
        ar.arg(o);
    }
    ar.arg(&abs_o).arg(&tabla_o);
    ejecutar(&mut ar);
    // Solo para el programa y sus pruebas unitarias: las de integración no llevan el arnés (lanzan el programa).
    // El enlazador tiene que ver todo el C aunque Rust no lo nombre (las funciones solo se citan por la tabla).
    println!("cargo::rustc-link-arg-bins={}", lib.display());
    println!("cargo::rustc-link-arg-bins=/WHOLEARCHIVE:{}", lib.display());
    println!("cargo::rustc-link-arg-bins=/LARGEADDRESSAWARE");
    println!("cargo::rustc-link-arg-bins=/DYNAMICBASE:NO");
    println!("cargo::rustc-link-arg-bins=/FIXED");
    println!("cargo::rustc-link-arg-bins=/STACK:16777216");
    // Mapa de símbolos, para traducir a función una dirección del registro de excepciones.
    println!(
        "cargo::rustc-link-arg-bins=/MAP:{}",
        out.join("nativo_level.map").display()
    );
    println!("cargo::rustc-env=NATIVO_OUT_DIR={}", out.display());
}

/// El nombre del decomp de una función que el nativo ve con el prefijo `psx_` (include/nativo.h).
fn nombre_decomp(s: &str) -> String {
    match s {
        "psx_builtin_new" => "__builtin_new".into(),
        "psx_builtin_delete" => "__builtin_delete".into(),
        "psx_abs" => "libc_abs".into(),
        "psx_labs" => "libc_labs".into(),
        _ => s.strip_prefix("psx_").unwrap_or(s).to_string(),
    }
}

fn sin_guion(s: &str) -> String {
    s.strip_prefix('_').unwrap_or(s).to_string()
}

fn nombre_obj(f: &str) -> String {
    f.trim_start_matches("src/").replace(['/', '.'], "_")
}

fn buscar_clang() -> PathBuf {
    if let Some(c) = env::var_os("NATIVO_CLANG") {
        return PathBuf::from(c);
    }
    let msys = PathBuf::from("C:/msys64/clang64/bin/clang.exe");
    if msys.exists() {
        return msys;
    }
    panic!("no se encuentra clang: define NATIVO_CLANG");
}

/// Las unidades `game` de un ejecutable, en el orden de `units.json`.
fn unidades(decomp: &Path, exe: &str) -> Vec<String> {
    let texto = fs::read_to_string(decomp.join("config/units.json")).expect("config/units.json");
    let mut r = Vec::new();
    // Cada unidad es un objeto con "exe", "source" y "category"; basta leer las tres cadenas en orden.
    let mut resto = texto.as_str();
    while let Some(i) = resto.find("\"exe\": \"") {
        resto = &resto[i + 8..];
        let e = &resto[..resto.find('"').unwrap()];
        let Some(j) = resto.find("\"source\": \"") else {
            break;
        };
        let bloque_fin = resto.find('}').unwrap_or(resto.len());
        if j > bloque_fin {
            continue;
        }
        let s = &resto[j + 11..];
        let s = &s[..s.find('"').unwrap()];
        let k = resto.find("\"category\": \"").unwrap();
        let cat = &resto[k + 13..];
        let cat = &cat[..cat.find('"').unwrap()];
        if e == exe && cat == "game" {
            r.push(s.to_string());
        }
    }
    assert!(!r.is_empty(), "units.json sin unidades de {exe}");
    r
}

fn copiar_dir(de: &Path, a: &Path) {
    fs::create_dir_all(a).unwrap();
    for e in fs::read_dir(de).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        if p.is_dir() {
            copiar_dir(&p, &a.join(e.file_name()));
        } else {
            fs::copy(&p, a.join(e.file_name())).unwrap();
        }
    }
}

fn preprocesar(clang: &Path, flags: &[String], extra: &[String], src: &Path, dst: &Path) {
    ejecutar(
        Command::new(clang)
            .args(flags)
            .args(extra)
            .args(["-E", "-P"])
            .arg(src)
            .arg("-o")
            .arg(dst),
    );
}

fn compilar_todo(clang: &Path, flags: &[String], trabajos: &[(PathBuf, PathBuf, Vec<String>)]) {
    let hilos = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let siguiente = std::sync::atomic::AtomicUsize::new(0);
    let errores = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..hilos {
            s.spawn(|| {
                loop {
                    let i = siguiente.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some((src, o, extra)) = trabajos.get(i) else {
                        break;
                    };
                    let r = Command::new(clang)
                        .args(flags)
                        .args(extra)
                        .arg("-c")
                        .arg(src)
                        .arg("-o")
                        .arg(o)
                        .output();
                    match r {
                        Ok(r) if r.status.success() => {}
                        Ok(r) => errores.lock().unwrap().push(format!(
                            "{}:\n{}",
                            src.display(),
                            String::from_utf8_lossy(&r.stderr)
                        )),
                        Err(e) => errores
                            .lock()
                            .unwrap()
                            .push(format!("{}: {e}", src.display())),
                    }
                }
            });
        }
    });
    let errores = errores.into_inner().unwrap();
    if !errores.is_empty() {
        panic!(
            "clang falló en {} unidades:\n{}",
            errores.len(),
            errores.join("\n")
        );
    }
}

fn ejecutar(c: &mut Command) {
    let r = c.output().unwrap_or_else(|e| panic!("{c:?}: {e}"));
    if !r.status.success() {
        panic!(
            "{c:?}:\n{}\n{}",
            String::from_utf8_lossy(&r.stdout),
            String::from_utf8_lossy(&r.stderr)
        );
    }
}
