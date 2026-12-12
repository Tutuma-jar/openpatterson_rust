//! Comprobación cruzada del GTE propio del nativo con el del port (fase N2). Es el único uso permitido del GTE del
//! port (`crates/sim/src/gte.rs` y `crates/libgte`): se incluyen aquí con `#[path]`, solo en esta prueba, sin
//! enlazarlos al nativo.
//!
//! 1. Las órdenes del GTE que el port tiene en software (`gte.rs`: `nclip`, `punto` y `girar`), contra
//!    `tools/nativo/src/gte.rs` con millones de entradas al azar: NCLIP y MVMVA (RT · V0, sin traslación, con
//!    sf = 0 y sf = 1, lm = 0 y lm = 1). Aquí no se admite ninguna diferencia.
//! 2. Las funciones de libgte que el port reescribe (`rsin`, `rcos`, `ratan2`, `raiz0`, `raiz12`, `rot_xyz`,
//!    `rot_yxz`), contra las del SLUS del disco corridas por el intérprete del nativo (`nativo_level --sdk-prueba`).
//!    Antes se instala en el libgte del port la tabla de `ratan2` del SLUS (lo que hace el port al cargar un
//!    nivel). Desde la tanda T1 tienen que dar **0 diferencias**; si no, se escriben con ejemplos en
//!    `CARGO_TARGET_TMPDIR/gte_cruzado.txt` y la prueba falla.

#[allow(dead_code)]
#[path = "../src/gte.rs"]
mod gte;

#[allow(dead_code)]
#[path = "../../../crates/libgte/src/lib.rs"]
mod libgte;

/// Lo que `crates/sim/src/gte.rs` espera en `crate::trig`.
mod trig {
    pub use super::libgte::{rcos, rsin};
}

/// El lector del disco del nativo (no el del port), para sacar la tabla de `ratan2` del SLUS.
#[allow(dead_code)]
#[path = "../src/disco.rs"]
mod disco;
#[allow(dead_code)]
#[path = "../../../crates/sim/src/gte.rs"]
mod gte_port;

use std::collections::BTreeMap;
use std::fmt::Write as _;

struct Azar(u64);

impl Azar {
    fn sig(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 as u32
    }
}

const NCLIP: u32 = 0x0140_0006;

fn mvmva(sf: bool, lm: bool) -> u32 {
    // mx = 0 (RT), v = 0 (V0), cv = 3 (sin traslación).
    0x12 | ((sf as u32) << 19) | (3 << 13) | ((lm as u32) << 10)
}

fn par(a: i32, b: i32) -> u32 {
    (a as u16 as u32) | ((b as u16 as u32) << 16)
}

#[test]
fn ordenes_del_gte_iguales_que_las_del_port() {
    let mut az = Azar(0x1234_5678_9ABC_DEF1);
    let mut g = gte::Gte::new();
    const N: usize = 2_000_000;
    // NCLIP con coordenadas de 32 bits (el port y el GTE se quedan con los 16 bajos al cargar SXY).
    for _ in 0..N {
        let p: Vec<[i32; 2]> = (0..3).map(|_| [az.sig() as i32, az.sig() as i32]).collect();
        for (k, q) in p.iter().enumerate() {
            g.mtc2(12 + k as u32, par(q[0], q[1]));
        }
        g.cop2(NCLIP);
        let nat = g.mfc2(24) as i32;
        let port = gte_port::nclip(p[0], p[1], p[2]);
        assert_eq!(nat, port, "NCLIP {p:?}");
    }
    // MVMVA RT · V0: `punto` (fila 0, sf = 0, MAC1) y `girar` (sf = 1, MAC1-3), con lm = 0 y 1 (lm solo satura IR).
    for i in 0..N {
        let m: [[i32; 3]; 3] =
            std::array::from_fn(|_| std::array::from_fn(|_| az.sig() as i16 as i32));
        let v: [i16; 3] = std::array::from_fn(|_| az.sig() as i16);
        g.ctc2(0, par(m[0][0], m[0][1]));
        g.ctc2(1, par(m[0][2], m[1][0]));
        g.ctc2(2, par(m[1][1], m[1][2]));
        g.ctc2(3, par(m[2][0], m[2][1]));
        g.ctc2(4, m[2][2] as u16 as u32);
        g.mtc2(0, par(v[0] as i32, v[1] as i32));
        g.mtc2(1, v[2] as u16 as u32);
        let lm = i % 2 == 1;
        g.cop2(mvmva(false, lm));
        assert_eq!(
            g.mfc2(25) as i32,
            gte_port::punto(m[0], v),
            "MVMVA sf=0 {m:?} {v:?}"
        );
        g.cop2(mvmva(true, lm));
        let nat = [g.mfc2(25) as i32, g.mfc2(26) as i32, g.mfc2(27) as i32];
        assert_eq!(nat, gte_port::girar(&m, v), "MVMVA sf=1 {m:?} {v:?}");
    }
}

/// Diferencias por función: (número, ejemplos).
type Diferencias = BTreeMap<&'static str, (u64, u64, Vec<String>)>;

fn apunta(d: &mut Diferencias, f: &'static str, igual: bool, ejemplo: impl FnOnce() -> String) {
    let e = d.entry(f).or_default();
    e.1 += 1;
    if !igual {
        e.0 += 1;
        if e.2.len() < 12 {
            e.2.push(ejemplo());
        }
    }
}

/// Las comprobaciones de `--sdk-prueba 100000` con semilla 7: la mitad con entradas del rango del juego y la otra
/// mitad («extremo») con todo el rango. Ninguna puede diferir.
const ESPERADO: &[(&str, u64)] = &[
    ("ApplyMatrixLV", 0),
    ("ApplyMatrixLV extremo", 0),
    ("ApplyRotMatrix", 0),
    ("ApplyRotMatrix extremo", 0),
    ("Granada", 0),
    ("Granada extremo", 0),
    ("MulMatrix2", 0),
    ("MulMatrix2 extremo", 0),
    ("RotMatrix", 0),
    ("RotMatrix extremo", 0),
    ("RotMatrixX", 0),
    ("RotMatrixX extremo", 0),
    ("RotMatrixYXZ", 0),
    ("RotMatrixYXZ extremo", 0),
    ("SquareRoot0", 0),
    ("SquareRoot0 extremo", 0),
    ("SquareRoot12", 0),
    ("SquareRoot12 extremo", 0),
    ("TransposeMatrix", 0),
    ("TransposeMatrix extremo", 0),
    ("VectorNormal", 0),
    ("VectorNormal extremo", 0),
    ("VectorNormalSS", 0),
    ("VectorNormalSS extremo", 0),
    ("ratan2", 0),
    ("ratan2 extremo", 0),
    ("rcos", 0),
    ("rcos extremo", 0),
    ("rsin", 0),
    ("rsin extremo", 0),
];

/// Una matriz 3×3 de nueve números por filas.
fn mat(n: &[i32]) -> gte_port::Matriz {
    std::array::from_fn(|r| std::array::from_fn(|c| n[3 * r + c]))
}

/// Instala en el libgte del port la tabla de `ratan2` del SLUS, leída con el lector del nativo.
fn instala_tabla_atan(disco: &std::path::Path) {
    let d = disco::Disco::abrir(disco).expect("abrir el disco");
    let cnf = String::from_utf8_lossy(&d.leer("SYSTEM.CNF").expect("SYSTEM.CNF")).to_string();
    let boot = cnf
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("BOOT")
                .map(|r| r.trim_start_matches([' ', '=']).trim().to_string())
        })
        .expect("BOOT en SYSTEM.CNF");
    let exe = d.leer(boot.trim_start_matches("cdrom:")).expect("el SLUS");
    let t_addr = u32::from_le_bytes(exe[0x18..0x1C].try_into().unwrap());
    let o = 0x800 + (libgte::TABLA_ATAN_SLUS - t_addr) as usize;
    let t = std::array::from_fn(|i| i16::from_le_bytes([exe[o + 2 * i], exe[o + 2 * i + 1]]));
    libgte::instalar_tabla_atan(t).unwrap();
}

#[test]
fn libgte_del_port_frente_al_slus_del_disco() {
    if std::env::var_os("OPENPATTERSON_DECOMP").is_none() {
        eprintln!(
            "aviso: sin OPENPATTERSON_DECOMP el nativo no tiene el C del juego; prueba saltada"
        );
        return;
    }
    let Some(disco) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("aviso: sin OPENPATTERSON_DISC no hay disco; prueba saltada");
        return;
    };
    instala_tabla_atan(std::path::Path::new(&disco));
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let archivo = dir.join("sdk_prueba.txt");
    let r = std::process::Command::new(env!("CARGO_BIN_EXE_nativo_level"))
        .arg("--disco")
        .arg(&disco)
        .args(["--semilla", "7", "--sdk-prueba"])
        .arg(format!("100000:{}", archivo.display()))
        .output()
        .expect("nativo_level");
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let texto = std::fs::read_to_string(&archivo).unwrap();
    let mut d = Diferencias::new();
    let mut vez: BTreeMap<String, u64> = BTreeMap::new();
    for l in texto.lines() {
        let p: Vec<&str> = l.split_whitespace().collect();
        let n: Vec<i32> = p[1..].iter().map(|x| x.parse().unwrap()).collect();
        // `--sdk-prueba` alterna entradas del rango del juego y de todo el rango: se cuentan aparte.
        let k = vez.entry(p[0].to_string()).or_default();
        let extremo = *k % 2 == 1;
        *k += 1;
        let nombre: &'static str = if extremo {
            Box::leak(format!("{} extremo", p[0]).into_boxed_str())
        } else {
            Box::leak(p[0].to_string().into_boxed_str())
        };
        match p[0] {
            "rsin" => apunta(&mut d, nombre, libgte::rsin(n[0]) == n[1], || {
                format!(
                    "rsin({}) = {} (disco) / {} (port)",
                    n[0],
                    n[1],
                    libgte::rsin(n[0])
                )
            }),
            "rcos" => apunta(&mut d, nombre, libgte::rcos(n[0]) == n[1], || {
                format!(
                    "rcos({}) = {} (disco) / {} (port)",
                    n[0],
                    n[1],
                    libgte::rcos(n[0])
                )
            }),
            "ratan2" => {
                let port = libgte::ratan2(n[0], n[1]);
                apunta(&mut d, nombre, port == n[2], || {
                    format!(
                        "ratan2({}, {}) = {} (disco) / {port} (port)",
                        n[0], n[1], n[2]
                    )
                })
            }
            "SquareRoot0" => {
                let port = libgte::raiz0(n[0]);
                apunta(&mut d, nombre, port == n[1], || {
                    format!(
                        "SquareRoot0({}) = {} (disco) / {port} (port raiz0)",
                        n[0], n[1]
                    )
                })
            }
            "SquareRoot12" => {
                let port = libgte::raiz12(n[0]);
                apunta(&mut d, nombre, port == n[1], || {
                    format!(
                        "SquareRoot12({}) = {} (disco) / {port} (port raiz12)",
                        n[0], n[1]
                    )
                })
            }
            "RotMatrix" | "RotMatrixYXZ" => {
                let r = [n[0], n[1], n[2]];
                let m = if p[0] == "RotMatrix" {
                    gte_port::rot_xyz(r)
                } else {
                    gte_port::rot_yxz(r)
                };
                // La matriz de la GTE es de 16 bits: el port la guarda en i32.
                let port: Vec<i32> = m.iter().flatten().map(|&x| x as i16 as i32).collect();
                apunta(&mut d, nombre, port == n[3..12], || {
                    format!(
                        "{}({r:?}) = {:?} (disco) / {port:?} (port)",
                        p[0],
                        &n[3..12]
                    )
                })
            }
            // Fase T1: las de matrices y vectores (`sdk::matrices` del nativo).
            "ApplyRotMatrix" => {
                let port =
                    gte_port::aplicar_giro(&mat(&n[0..9]), [n[9], n[10], n[11]].map(|x| x as i16));
                apunta(&mut d, nombre, port[..] == n[12..15], || {
                    format!(
                        "ApplyRotMatrix{:?} = {:?} (disco) / {port:?} (port)",
                        &n[0..12],
                        &n[12..15]
                    )
                })
            }
            "ApplyMatrixLV" => {
                let port = gte_port::aplicar_lv(&mat(&n[0..9]), [n[9], n[10], n[11]]);
                apunta(&mut d, nombre, port[..] == n[12..15], || {
                    format!(
                        "ApplyMatrixLV{:?} = {:?} (disco) / {port:?} (port)",
                        &n[0..12],
                        &n[12..15]
                    )
                })
            }
            "MulMatrix2" => {
                let port: Vec<i32> = gte_port::mul_matrix2(&mat(&n[0..9]), &mat(&n[9..18]))
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                apunta(&mut d, nombre, port == n[18..27], || {
                    format!(
                        "MulMatrix2{:?} = {:?} (disco) / {port:?} (port)",
                        &n[0..18],
                        &n[18..27]
                    )
                })
            }
            "TransposeMatrix" => {
                let port: Vec<i32> = gte_port::traspuesta(&mat(&n[0..9]))
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                apunta(&mut d, nombre, port == n[9..18], || {
                    format!(
                        "TransposeMatrix{:?} = {:?} (disco) / {port:?} (port)",
                        &n[0..9],
                        &n[9..18]
                    )
                })
            }
            "RotMatrixX" => {
                let port: Vec<i32> = gte_port::rot_x(n[0], &mat(&n[1..10]))
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                apunta(&mut d, nombre, port == n[10..19], || {
                    format!(
                        "RotMatrixX{:?} = {:?} (disco) / {port:?} (port)",
                        &n[0..10],
                        &n[10..19]
                    )
                })
            }
            "Granada" => {
                let port = gte_port::lanzamiento(n[0], n[1]);
                apunta(&mut d, nombre, [port.0, port.1] == n[2..4], || {
                    format!(
                        "Granada({}, {}) = {:?} (disco) / {port:?} (port)",
                        n[0],
                        n[1],
                        &n[2..4]
                    )
                })
            }
            "VectorNormal" => {
                let (v, suma) = libgte::vector_normal([n[0], n[1], n[2]]);
                apunta(&mut d, nombre, v[..] == n[3..6] && suma == n[6], || {
                    format!(
                        "VectorNormal{:?} = {:?} (disco) / {v:?} {suma} (port)",
                        &n[0..3],
                        &n[3..7]
                    )
                })
            }
            "VectorNormalSS" => {
                let (v, _) = libgte::vector_normal([n[0], n[1], n[2]]);
                apunta(&mut d, nombre, v[..] == n[3..6], || {
                    format!(
                        "VectorNormalSS{:?} = {:?} (disco) / {v:?} (port)",
                        &n[0..3],
                        &n[3..6]
                    )
                })
            }
            _ => {}
        }
    }
    let mut inf = String::from("función\tdiferencias\tllamadas\n");
    for (f, (dif, total, ej)) in &d {
        let _ = writeln!(inf, "{f}\t{dif}\t{total}");
        for e in ej {
            let _ = writeln!(inf, "    {e}");
        }
    }
    std::fs::write(dir.join("gte_cruzado.txt"), &inf).unwrap();
    println!("{inf}");
    let visto: Vec<(&str, u64)> = d.iter().map(|(f, x)| (*f, x.0)).collect();
    assert_eq!(
        visto,
        ESPERADO,
        "el libgte del port difiere del SLUS (ver {})",
        dir.join("gte_cruzado.txt").display()
    );
}
