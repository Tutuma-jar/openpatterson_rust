//! `nativo_level`: el C del decomp (LEVEL y el código del juego del SLUS) compilado para el x86 con un arnés propio,
//! que arranca directamente una misión y corre pasos de lógica sin pantalla. Ver tools/nativo/README.md.
//!
//! Uso: `nativo_level --disco <imagen.cue> [--mision 1] [--nivel 1] [--dificultad 1] [--semilla 0] [--pasos 10000]
//!       [--entrada <archivo>] [--volcado <archivo>] [--registro <archivo>]`

#![cfg_attr(sin_decomp, allow(dead_code, unused_imports))]

// Sin el C del juego solo se compilan las piezas que no lo necesitan (las demás citan sus símbolos).
#[cfg(not(sin_decomp))]
mod cd;
mod disco;
mod entrada;
#[cfg(not(sin_decomp))]
mod gpu;
mod gte;
#[cfg(not(sin_decomp))]
mod llamadas;
#[cfg(not(sin_decomp))]
mod mem;
#[cfg(not(sin_decomp))]
mod mips;
#[cfg(not(sin_decomp))]
mod registro;
#[cfg(not(sin_decomp))]
mod sdk;
#[cfg(not(sin_decomp))]
mod sistema;
#[cfg(not(sin_decomp))]
mod spu;
#[cfg(not(sin_decomp))]
mod tabla;
#[cfg(not(sin_decomp))]
mod tablas;
#[cfg(not(sin_decomp))]
mod traza;
#[cfg(not(sin_decomp))]
mod ubsan;
#[cfg(not(sin_decomp))]
mod visor;

use std::path::PathBuf;

struct Opciones {
    disco: PathBuf,
    mision: u32,
    nivel: u32,
    dificultad: u32,
    semilla: u32,
    pasos: u32,
    entrada: Option<PathBuf>,
    volcado: Option<PathBuf>,
    registro: Option<PathBuf>,
    traza: Option<PathBuf>,
    llamadas: Option<PathBuf>,
    cobertura: Option<PathBuf>,
    vectores: Option<PathBuf>,
    vectores_max: u32,
    vectores_dir: Option<PathBuf>,
    ubsan: Option<PathBuf>,
    bajas: Option<PathBuf>,
    png: Option<(i32, PathBuf)>,
    sdk_prueba: Option<(PathBuf, u32)>,
}

fn opciones() -> Result<Opciones, String> {
    let mut o = Opciones {
        disco: std::env::var_os("OPENPATTERSON_DISC")
            .map(PathBuf::from)
            .unwrap_or_default(),
        mision: 1,
        nivel: 1,
        dificultad: 1,
        semilla: 0,
        pasos: 10_000,
        entrada: None,
        volcado: None,
        registro: None,
        traza: None,
        llamadas: None,
        cobertura: None,
        vectores: None,
        vectores_max: 20,
        vectores_dir: None,
        ubsan: None,
        bajas: None,
        png: None,
        sdk_prueba: None,
    };
    let mut a = std::env::args().skip(1);
    while let Some(k) = a.next() {
        let mut v = || a.next().ok_or(format!("falta el valor de {k}"));
        let num = |s: String| -> Result<u32, String> {
            if let Some(h) = s.strip_prefix("0x") {
                u32::from_str_radix(h, 16).map_err(|e| e.to_string())
            } else {
                s.parse()
                    .map_err(|e: std::num::ParseIntError| e.to_string())
            }
        };
        match k.as_str() {
            "--disco" => o.disco = v()?.into(),
            "--mision" => o.mision = num(v()?)?,
            "--nivel" => o.nivel = num(v()?)?,
            "--dificultad" => o.dificultad = num(v()?)?,
            "--semilla" => o.semilla = num(v()?)?,
            "--pasos" => o.pasos = num(v()?)?,
            "--entrada" => o.entrada = Some(v()?.into()),
            "--volcado" => o.volcado = Some(v()?.into()),
            "--registro" => o.registro = Some(v()?.into()),
            "--traza" => o.traza = Some(v()?.into()),
            "--llamadas" => o.llamadas = Some(v()?.into()),
            "--cobertura" => o.cobertura = Some(v()?.into()),
            "--vectores" => o.vectores = Some(v()?.into()),
            "--vectores-max" => o.vectores_max = num(v()?)?,
            "--vectores-dir" => o.vectores_dir = Some(v()?.into()),
            "--ubsan" => o.ubsan = Some(v()?.into()),
            "--bajas" => o.bajas = Some(v()?.into()),
            "--retardo-carga" => {}
            "--sdk-prueba" => {
                let x = v()?;
                let (n, f) = x.split_once(':').ok_or("--sdk-prueba N:ARCHIVO")?;
                o.sdk_prueba = Some((f.into(), num(n.to_string())?));
            }
            "--png" => {
                let x = v()?;
                let (p, d) = x.split_once(':').ok_or("--png PASO:CARPETA")?;
                o.png = Some((num(p.to_string())? as i32, d.into()));
            }
            _ => return Err(format!("opción desconocida: {k}")),
        }
    }
    if o.disco.as_os_str().is_empty() {
        return Err("falta la imagen del disco: --disco <imagen.cue> u OPENPATTERSON_DISC".into());
    }
    if !(1..=8).contains(&o.mision) || !(1..=4).contains(&o.nivel) || o.dificultad > 2 {
        return Err("misión 1-8, nivel 1-4, dificultad 0-2".into());
    }
    Ok(o)
}

#[cfg(sin_decomp)]
fn main() {
    eprintln!("nativo_level se compiló sin OPENPATTERSON_DECOMP: no tiene el C del juego");
    std::process::exit(4);
}

#[cfg(not(sin_decomp))]
fn main() {
    let o = match opciones() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("nativo_level: {e}");
            std::process::exit(1);
        }
    };
    if let Some(r) = &o.registro {
        registro::abrir(r);
    }
    let entrada = match &o.entrada {
        Some(p) => {
            let t = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            entrada::leer(&t).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        }
        None => Vec::new(),
    };
    let volcado = o.volcado.as_ref().map(|p| {
        std::io::BufWriter::new(
            std::fs::File::create(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
        )
    });
    *sistema::CONTROL.lock().unwrap() = Some(sistema::Control {
        pasos: o.pasos,
        max_vsync: o.pasos.saturating_mul(2).saturating_add(20_000),
        entrada,
        volcado,
        ultimo_tick: -1,
        inicio_visto: false,
        lineas: Vec::new(),
    });
    if let Some(t) = &o.traza {
        traza::abrir(
            t,
            &format!(
                "mision={} nivel={} dificultad={} semilla={}",
                o.mision, o.nivel, o.dificultad, o.semilla
            ),
        );
    }
    let vectores = o.vectores.as_ref().map(|p| {
        let t = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let nombres: Vec<String> = t
            .lines()
            .map(|l| l.split('#').next().unwrap().trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let dir = o
            .vectores_dir
            .clone()
            .unwrap_or_else(|| p.with_extension(""));
        (nombres, o.vectores_max, dir)
    });
    llamadas::iniciar(o.llamadas.clone(), o.cobertura.clone(), vectores);
    if let Some(b) = &o.bajas {
        *mem::BAJAS_ARCHIVO.lock().unwrap() = Some(b.clone());
    }
    if let Some(u) = &o.ubsan {
        ubsan::abrir(u.clone());
    }
    if let Some((p, d)) = &o.png {
        visor::pedir(*p, d.clone());
    }
    mem::iniciar();
    gpu::iniciar();
    spu::iniciar();
    let d = disco::Disco::abrir(&o.disco).unwrap_or_else(|e| {
        eprintln!("nativo_level: {e}");
        std::process::exit(1);
    });
    let _ = cd::DISCO.set(d);
    arranque::cargar_slus();
    if std::env::args().any(|a| a == "--retardo-carga") {
        print!("{}", sdk::retardo_carga());
        return;
    }
    if let Some((f, n)) = &o.sdk_prueba {
        sdk::prueba(f, *n, o.semilla);
        return;
    }
    arranque::correr(&o);
}

#[cfg(not(sin_decomp))]
mod arranque {
    use crate::{cd, mem, registro, tabla};

    /// Rangos de datos del SLUS y de LEVEL (config/*.yaml del decomp): ahí se corrigen los punteros a función.
    const DATOS_SLUS: [(u32, u32); 2] = [(0x8002_D4F8, 0x8003_61E0), (0x8003_7D90, 0x8003_9D90)];
    const DATOS_LEVEL: (u32, u32) = (0x8009_0DE4, 0x800C_A2A0);
    const AREA_OVERLAY: u32 = 0x8003_9D90;
    const G_OVERLAYS: u32 = 0x8003_85A8;
    const BSS: (u32, u32) = (0x800C_A2A0, 0x800D_17E8);
    const G_CRT_HEAP: (u32, u32) = (0x8002_F27C, 0x8002_F280);
    const RAMSIZE: u32 = 0x8003_9C38;
    const STACKSIZE: u32 = 0x8003_9C3C;
    const G_PAD_BUFS: u32 = 0x8003_8DF0;
    const SEMILLA_RAND: u32 = 0x800C_A2A4;

    type F = unsafe extern "C" fn(u32, u32, u32, u32) -> u32;

    fn nativa(nombre: &str) -> F {
        let f = tabla::por_nombre(nombre)
            .unwrap_or_else(|| panic!("{nombre} no está en la tabla de funciones"));
        unsafe { std::mem::transmute(f.nat) }
    }

    unsafe extern "C" {
        fn nat_arranque_opciones(mision: i32, nivel: i32, dificultad: i32);
    }

    /// Carga el ejecutable PS-X del disco en su dirección y hace lo del crt0: borra el .bss y deja la base y el
    /// tamaño del heap (de `_ramsize` y `_stacksize`, en el propio SLUS) y la pila.
    pub fn cargar_slus() {
        let disco = cd::DISCO.get().unwrap();
        let cnf = disco.leer("SYSTEM.CNF").expect("SYSTEM.CNF");
        let cnf = String::from_utf8_lossy(&cnf).to_string();
        let boot = cnf
            .lines()
            .find_map(|l| {
                l.trim()
                    .strip_prefix("BOOT")
                    .map(|r| r.trim_start_matches([' ', '=']).trim().to_string())
            })
            .expect("BOOT en SYSTEM.CNF");
        let ruta = boot.trim_start_matches("cdrom:").to_string();
        let exe = disco
            .leer(&ruta)
            .unwrap_or_else(|| panic!("{ruta} no está en el disco"));
        assert_eq!(&exe[..8], b"PS-X EXE", "{ruta} no es un PS-X EXE");
        let le = |o: usize| u32::from_le_bytes([exe[o], exe[o + 1], exe[o + 2], exe[o + 3]]);
        let (t_addr, t_size) = (le(0x18), le(0x1C));
        let ram = mem::ram();
        let o = (t_addr - mem::RAM) as usize;
        ram[o..o + t_size as usize].copy_from_slice(&exe[0x800..0x800 + t_size as usize]);
        registro::apunta(&format!("{ruta}: 0x{t_size:X} bytes en 0x{t_addr:08X}"));
        // crt0.
        ram[(BSS.0 - mem::RAM) as usize..(BSS.1 - mem::RAM) as usize].fill(0);
        let tope = mem::r32(RAMSIZE) - 8;
        let base = BSS.1 & 0x1FFF_FFFF;
        mem::w32(G_CRT_HEAP.1, tope - mem::r32(STACKSIZE) - base);
        mem::w32(G_CRT_HEAP.0, base | mem::RAM);
        crate::sistema::SetSp(tope | mem::RAM);
        corrige_punteros(&DATOS_SLUS);
    }

    /// Cambia en los datos del disco las direcciones de MIPS de funciones por las de sus versiones nativas.
    fn corrige_punteros(rangos: &[(u32, u32)]) {
        let mut n = 0;
        for (a, b) in rangos {
            let mut p = *a;
            while p < *b {
                let v = mem::r32(p);
                if (mem::RAM..mem::RAM + mem::RAM_TAM).contains(&v)
                    && let Some(f) = tabla::nativa(v)
                {
                    mem::w32(p, f.nat as u32);
                    n += 1;
                }
                p += 4;
            }
        }
        registro::apunta(&format!("{n} punteros a función corregidos en {rangos:X?}"));
    }

    /// La vuelta de `main` del SLUS que carga y corre LEVEL, con las opciones de una partida nueva en la misión y el
    /// nivel pedidos (lo que dejaría la shell).
    pub fn correr(o: &crate::Opciones) {
        unsafe {
            nat_arranque_opciones(o.mision as i32 - 1, o.nivel as i32 - 1, o.dificultad as i32);
            mem::w32(SEMILLA_RAND, o.semilla);
            crate::sistema::ResetCallback();
            crate::gpu::ResetGraph(0);
            crate::gpu::SetGraphDebug(0);
            nativa("InitHeap")(mem::r32(G_CRT_HEAP.0), mem::r32(G_CRT_HEAP.1), 0, 0);
            crate::sistema::PadInitDirect(G_PAD_BUFS, G_PAD_BUFS + 0x24);
            crate::sistema::PadStartCom();
            for _ in 0..5 {
                crate::sistema::VSync(0);
            }
            cd::DsInit();
            cd::CdReadCallback(1);
            crate::sistema::VSync(0);
            let archivo = mem::r32(G_OVERLAYS + 12 + 4);
            registro::apunta(&format!("cargando {}", mem::cadena(archivo)));
            let r = nativa("LoadOverlayFile")(archivo, AREA_OVERLAY, 0, 0);
            assert_eq!(r, 0, "LoadOverlayFile falló");
            corrige_punteros(&[DATOS_LEVEL]);
            cd::DsFlush();
            cd::DsReset();
            cd::DsClose();
            crate::sistema::VSync(0);
            nativa("ResetHeap")(0, 0, 0, 0);
            crate::sistema::PadStopCom();
            for _ in 0..4 {
                crate::sistema::VSync(0);
            }
            nativa("level_entry")(0, 0, 0, 0);
        }
        crate::sistema::terminar("level_entry volvió", 2);
    }
}
