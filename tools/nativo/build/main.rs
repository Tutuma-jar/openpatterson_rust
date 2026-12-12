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

#[path = "generador.rs"]
mod generador;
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

/// Un programa del nativo: el C del SLUS con un overlay (plan, fase N1: cada overlay es un programa aparte para que no
/// choquen sus símbolos).
struct Programa {
    /// Nombre del ejecutable de cargo (`[[bin]]` en Cargo.toml).
    bin: &'static str,
    /// El overlay en `units.json` y en `config/symbols.<exe>.txt`.
    exe: &'static str,
    /// Carpetas del decomp que se copian (la primera es la del overlay, que va delante en la ruta de búsqueda).
    dirs: &'static [&'static str],
    /// Carpeta del C propio del arnés para este programa (además de `c/`).
    c_propio: &'static str,
    /// Unidades `game` del overlay que son bibliotecas de PSY-Q (las sustituye el arnés).
    sdk: &'static [&'static str],
    /// La tabla de clases de control sale de los comentarios de `level.h` (no la hay en la shell).
    clases_ctl: bool,
}

const PROGRAMAS: &[Programa] = &[
    Programa {
        bin: "nativo_level",
        exe: "level",
        dirs: &["src/level"],
        c_propio: "c/level",
        sdk: &[],
        clases_ctl: true,
    },
    Programa {
        bin: "nativo_level2p",
        exe: "level2p",
        dirs: &["src/level2p", "src/level"],
        c_propio: "c/level",
        sdk: &[],
        clases_ctl: true,
    },
    Programa {
        bin: "nativo_shell",
        exe: "shell",
        dirs: &["src/shell"],
        c_propio: "c/shell",
        // libmcrd (tarjeta), libpress (MDEC) y libcard: escritas contra el hardware y la BIOS.
        sdk: &[
            "src/shell/game_800768D0.c",
            "src/shell/game_800786F8.c",
            "src/shell/game_80078CD0.c",
            "src/shell/game_8007A1A0.c",
        ],
        clases_ctl: false,
    },
];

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
    // Locales sin iniciar a cero: el C de m2c lee alguna (Trigger_InCylinder lee `dx` antes de darle valor) y clang
    // toma esa lectura por inalcanzable y borra el cuerpo de la función (fase N2, UBSAN.md). En la consola el valor
    // es el que quede en el registro; con las dos ramas iguales da lo mismo.
    "-ftrivial-auto-var-init=zero",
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

/// Pila de los hilos del script: el JSON del AST de clang es profundo y serde_json lo lee y lo suelta con recursión
/// (con la pila de 1 MB del hilo principal de Windows el script llegó a caer con 0xC0000409).
const PILA: usize = 256 << 20;

fn main() {
    std::thread::Builder::new()
        .stack_size(PILA)
        .spawn(principal)
        .unwrap()
        .join()
        .unwrap();
}

fn principal() {
    println!("cargo::rustc-check-cfg=cfg(sin_decomp)");
    println!("cargo::rerun-if-env-changed=OPENPATTERSON_DECOMP");
    println!("cargo::rerun-if-env-changed=NATIVO_CLANG");
    println!("cargo::rerun-if-env-changed=NATIVO_MODO");
    println!("cargo::rustc-check-cfg=cfg(modo_normal, modo_limpio, modo_ubsan)");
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
    let out_base = PathBuf::from(env::var("OUT_DIR").unwrap());
    let modo = env::var("NATIVO_MODO").unwrap_or_default();
    println!(
        "cargo::rustc-cfg=modo_{}",
        if modo.is_empty() { "normal" } else { &modo }
    );
    println!("cargo::rerun-if-env-changed=NATIVO_CFLAGS");
    // Los tres programas a la vez: cada uno ya reparte sus unidades entre los núcleos, pero el generador y el
    // enlazado de cada uno van en serie.
    std::thread::scope(|s| {
        for p in PROGRAMAS {
            let (decomp, raiz, out_base, modo) = (&decomp, &raiz, &out_base, &modo);
            std::thread::Builder::new()
                .stack_size(PILA)
                .spawn_scoped(s, move || {
                    programa(p, decomp, raiz, &out_base.join(p.exe), modo)
                })
                .unwrap();
        }
    });
    println!("cargo::rustc-env=NATIVO_OUT_DIR={}", out_base.display());
}

/// Compila y junta un programa en `out` y le pasa al enlazador su biblioteca.
fn programa(p: &Programa, decomp: &Path, raiz: &Path, out: &Path, modo: &str) {
    let out = out.to_path_buf();
    let decomp = decomp.to_path_buf();
    let raiz = raiz.to_path_buf();
    let clang = buscar_clang();
    let bin = clang.parent().unwrap().to_path_buf();

    // 1. Copias.
    let c = out.join("c");
    let _ = fs::remove_dir_all(&c);
    let mut fuentes: Vec<String> = unidades(&decomp, p.exe)
        .into_iter()
        .filter(|u| !p.sdk.contains(&u.as_str()))
        .collect();
    fuentes.extend(SLUS_JUEGO.iter().map(|s| s.to_string()));
    for d in p.dirs {
        copiar_dir(&decomp.join(d), &c.join(d));
    }
    copiar_dir(&decomp.join("src/main"), &c.join("src/main"));
    let _ = fs::remove_dir_all(c.join("src/main/sdk"));
    let _ = fs::remove_dir_all(c.join("src/shell/sdk"));

    // 2. Parches.
    let aplicados = parches::aplicar(&raiz.join("parches"), &c, p.exe);
    fs::write(out.join("parches_aplicados.txt"), aplicados.join("\n")).unwrap();

    // Opciones comunes.
    let mut flags: Vec<String> = CFLAGS.iter().map(|s| s.to_string()).collect();
    flags.push(format!("-I{}", raiz.join("include").display()));
    flags.push(format!("-I{}", decomp.join("include").display()));
    flags.push("-include".into());
    flags.push(raiz.join("include/nativo.h").display().to_string());

    // Opciones del C del juego según el modo (README, «Modos»): el registro de llamadas y los vectores necesitan
    // -finstrument-functions; -fno-inline deja cada función con su propio marco (para leer sus argumentos).
    let mut flags_juego: Vec<String> = Vec::new();
    match modo {
        "" => flags_juego
            .extend(["-finstrument-functions-after-inlining", "-fno-inline"].map(String::from)),
        "limpio" => {}
        "ubsan" => flags_juego.extend(
            [
                "-finstrument-functions-after-inlining",
                "-fno-inline",
                "-fsanitize=undefined",
                "-fsanitize=signed-integer-overflow",
                "-fsanitize-recover=all",
                "-fno-sanitize=function",
                // Leer por un puntero nulo es legal en la consola (memoria baja) y el arnés lo atiende y lo cuenta
                // (--bajas); con este chequeo clang da por inalcanzable lo que sigue al aviso (UBSAN.md).
                "-fno-sanitize=null",
            ]
            .map(String::from),
        ),
        m => panic!("NATIVO_MODO desconocido: {m} (vacío, limpio o ubsan)"),
    }
    // Opciones de más para el C del juego, para depurar (no se usan en ninguna prueba).
    if let Ok(x) = env::var("NATIVO_CFLAGS") {
        flags_juego.extend(x.split_whitespace().map(String::from));
    }

    // 3 y 4. Compilación (en paralelo).
    let obj = out.join("obj");
    let _ = fs::remove_dir_all(&obj);
    fs::create_dir_all(&obj).unwrap();
    let simbolos = simbolos::Simbolos::leer(&decomp, p.exe);

    // Generadores desde clang (build/generador.rs): disposiciones, typedef y globales de game.h.
    let gdir = out.join("gen");
    let _ = fs::remove_dir_all(&gdir);
    fs::create_dir_all(&gdir).unwrap();
    let cab = gdir.join("cabecera.c");
    fs::write(&cab, "#include \"game.h\"\n").unwrap();
    // La carpeta del overlay delante: en LEVEL2P su game.h define LEVEL2P antes de incluir el de LEVEL.
    let inc_level = format!("-I{}", c.join(p.dirs[0]).display());
    let con = |extra: &[&str], f: &Path| -> Vec<String> {
        let mut a = flags.clone();
        a.push(inc_level.clone());
        a.extend(extra.iter().map(|s| s.to_string()));
        a.push(f.display().to_string());
        a
    };
    let disp_nativo =
        generador::leer_disposiciones(&String::from_utf8_lossy(&generador::clang_salida(
            &clang,
            &con(
                &["-Xclang", "-fdump-record-layouts-complete", "-fsyntax-only"],
                &cab,
            ),
        )));
    let (typedefs, globales_cab) = generador::leer_ast_cabecera(&generador::clang_salida(
        &clang,
        &con(&["-Xclang", "-ast-dump=json", "-fsyntax-only"], &cab),
    ));
    // La consola: mipsel sobre el decomp sin parchear y sin las cabeceras del nativo.
    let cab_psx = gdir.join("cabecera_psx.c");
    fs::write(&cab_psx, "#include \"game.h\"\n").unwrap();
    let disp_consola =
        generador::leer_disposiciones(&String::from_utf8_lossy(&generador::clang_salida(
            &clang,
            &[
                "--target=mipsel-unknown-unknown-elf".to_string(),
                "-DPORTABLE".into(),
                "-std=gnu89".into(),
                "-ffreestanding".into(),
                "-nostdinc".into(),
                "-w".into(),
                format!("-I{}", decomp.join("include").display()),
                format!("-I{}", decomp.join(p.dirs[0]).display()),
                "-Xclang".into(),
                "-fdump-record-layouts-complete".into(),
                "-fsyntax-only".into(),
                cab_psx.display().to_string(),
            ],
        )));
    let (informe, dif) = generador::comparar(&disp_nativo, &disp_consola);
    fs::write(gdir.join("disposicion.txt"), &informe).unwrap();
    if dif > 0 {
        println!(
            "cargo::warning={dif} diferencias de disposición entre el nativo y la consola: {}",
            gdir.join("disposicion.txt").display()
        );
    }
    let tipos = generador::Tipos::nuevo(typedefs, disp_nativo);
    // Globales con dirección en el disco; las tablas sin tamaño, hasta el símbolo siguiente.
    let mut globales = Vec::new();
    for g in &globales_cab {
        if g.nombre.starts_with("nat_") {
            continue;
        }
        let simbolos::Clase::Dato(dir) = simbolos.clasificar(&g.nombre) else {
            continue;
        };
        let t = tipos.tipo(&g.tipo);
        let cuenta = match &t {
            generador::Tipo::Void | generador::Tipo::FnPtr => continue,
            generador::Tipo::Tabla(e, d) => match d.first().copied().flatten() {
                Some(n) => n,
                None => {
                    let te = tipos.tam(e).max(1);
                    simbolos
                        .siguiente(dir)
                        .map_or(1, |s| ((s - dir) / te).max(1))
                }
            },
            _ => 1,
        };
        globales.push((g.nombre.clone(), t, cuenta));
    }
    let mut tipos_c = generador::escribir_tipos(&tipos, &globales, true);
    tipos_c.push_str(&generador::escribir_clases_ctl(&if p.clases_ctl {
        fs::read_to_string(c.join("src/level/level.h")).unwrap()
    } else {
        String::new()
    }));
    // Los datos con nombre del decomp (config/symbols*.txt), para nombrar lo que no está declarado en game.h.
    tipos_c.push_str(
        "
const NatSimbolo nat_simbolos[] = {
",
    );
    let datos = simbolos.datos();
    for (d, n) in &datos {
        tipos_c.push_str(&format!(
            "    {{ \"{n}\", 0x{d:08X}u }},
"
        ));
    }
    tipos_c.push_str(&format!(
        "}};
const int nat_num_simbolos = {};
",
        datos.len()
    ));
    fs::write(gdir.join("tipos.c"), tipos_c).unwrap();

    let mut trabajos: Vec<(PathBuf, PathBuf, Vec<String>)> = Vec::new();
    let mut unidades_gen: Vec<(String, String)> = Vec::new();
    for f in &fuentes {
        let src = c.join(f);
        let mut extra: Vec<String> = Vec::new();
        if !f.starts_with("src/main/") {
            extra.push(inc_level.clone());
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
        extra.extend(flags_juego.iter().cloned());
        unidades_gen.push((nombre_obj(f), f.clone()));
        trabajos.push((src, o, extra));
    }
    // Firmas de las funciones de cada unidad (AST de clang, en paralelo) y su tabla al final de la copia.
    let raiz_c = c.display().to_string().replace('\\', "/");
    en_paralelo(trabajos.len(), |i| {
        let (src, _, extra) = &trabajos[i];
        let mut a = flags.clone();
        a.extend(extra.iter().filter(|x| x.starts_with("-I")).cloned());
        a.extend(["-Xclang", "-ast-dump=json", "-fsyntax-only"].map(String::from));
        a.push(src.display().to_string());
        let json = generador::clang_salida(&clang, &a);
        let mut fs_ = generador::leer_ast_unidad(&json, &tipos, &raiz_c);
        if fs_.is_empty() {
            // El asm traducido (ya preprocesado, sin líneas): todas las funciones del archivo, con línea 0.
            fs_ = generador::leer_ast_unidad_suelta(
                &json,
                &tipos,
                &src.display().to_string().replace('\\', "/"),
            );
            for f in &mut fs_ {
                f.archivo = unidades_gen[i].1.clone();
                f.linea = 0;
            }
        }
        let mut texto = fs::read_to_string(src).unwrap();
        texto.push_str(&generador::escribir_funciones(&unidades_gen[i].0, &fs_));
        fs::write(src, texto).unwrap();
    });
    let mut fun_c = String::from(
        "/* Generado por build/generador.rs: las tablas de funciones de cada unidad. */\n#include \"gen.h\"\n",
    );
    for (id, _) in &unidades_gen {
        fun_c.push_str(&format!("extern const NatFnUnidad nat_fns_{id}[];\n"));
    }
    fun_c.push_str("const NatUnidad nat_unidades[] = {\n");
    for (id, f) in &unidades_gen {
        fun_c.push_str(&format!("    {{ nat_fns_{id}, \"{f}\" }},\n"));
    }
    fun_c.push_str(&format!(
        "}};\nconst int nat_num_unidades = {};\n",
        unidades_gen.len()
    ));
    fs::write(gdir.join("funciones.c"), fun_c).unwrap();
    for n in ["tipos", "funciones"] {
        trabajos.push((
            gdir.join(format!("{n}.c")),
            obj.join(format!("gen_{n}.obj")),
            vec![inc_level.clone()],
        ));
    }
    // El C propio del arnés: el común (c/) y el del programa.
    for d in ["c", p.c_propio] {
        for e in fs::read_dir(raiz.join(d)).unwrap() {
            let f = e.unwrap().path();
            if f.extension().is_some_and(|x| x == "c") {
                let o = obj.join(format!(
                    "arnes_{}.obj",
                    f.file_stem().unwrap().to_string_lossy()
                ));
                trabajos.push((
                    f,
                    o,
                    vec![format!("-I{}", raiz.join("c").display()), inc_level.clone()],
                ));
            }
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
    let b = p.bin;
    println!("cargo::rustc-link-arg-bin={b}={}", lib.display());
    println!(
        "cargo::rustc-link-arg-bin={b}=/WHOLEARCHIVE:{}",
        lib.display()
    );
    println!("cargo::rustc-link-arg-bin={b}=/LARGEADDRESSAWARE");
    println!("cargo::rustc-link-arg-bin={b}=/DYNAMICBASE:NO");
    println!("cargo::rustc-link-arg-bin={b}=/FIXED");
    println!("cargo::rustc-link-arg-bin={b}=/STACK:16777216");
    // clang pide su runtime de UBSan, que no existe para i686-pc-windows-msvc: los manejadores están en c/ubsan.c.
    if modo == "ubsan" {
        println!("cargo::rustc-link-arg-bin={b}=/NODEFAULTLIB:clang_rt.ubsan_standalone.lib");
        println!("cargo::rustc-link-arg-bin={b}=/NODEFAULTLIB:clang_rt.ubsan_standalone_cxx.lib");
    }
    // Mapa de símbolos, para traducir a función una dirección del registro de excepciones.
    println!(
        "cargo::rustc-link-arg-bin={b}=/MAP:{}",
        out.join(format!("{b}.map")).display()
    );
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

/// Corre `f(i)` para i en 0..n, repartido entre los núcleos.
fn en_paralelo(n: usize, f: impl Fn(usize) + Sync) {
    let hilos = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let siguiente = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..hilos {
            std::thread::Builder::new()
                .stack_size(PILA / 4)
                .spawn_scoped(s, || {
                    loop {
                        let i = siguiente.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        if i >= n {
                            break;
                        }
                        f(i);
                    }
                })
                .unwrap();
        }
    });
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
