//! Intérprete de MIPS R3000 para las rutinas hoja del SDK que se ejecutan tal cual están en el disco (libgte, los
//! `Set*`/`Get*` de libgpu, libc). La memoria es la del proceso con la identidad de direcciones: la RAM de la consola
//! está en 0x80000000 y el scratchpad en 0x1F800000 (`mem.rs`), y los punteros del x86 (pila, datos del C) valen tal
//! cual. Sin retardo de carga (el código compilado del SDK no lo usa) ni excepciones de desbordamiento.
//!
//! Los saltos a una función que tiene versión nativa (una del juego compilada o una del arnés) la llaman con la
//! convención cdecl, con los cuatro primeros argumentos de a0-a3 y el resto de la pila de MIPS (sp+16...).

use crate::gte;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Dirección de vuelta que termina la interpretación.
const FIN: u32 = 0xFFFF_FFF0;

/// Pila propia del intérprete (las rutinas del SDK casi no la usan).
static mut PILA: [u32; 16384] = [0; 16384];

thread_local! {
    static SP: Cell<u32> = const { Cell::new(0) };
    /// Las entradas de las llamadas al intérprete anidadas (para el informe si se agota la pila).
    static CADENA: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// La entrada y la instrucción que se interpretan ahora (0 fuera del intérprete), para el informe de una excepción.
static ENTRADA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PC: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// (entrada, pc) de lo que se interpreta ahora, o `None` fuera del intérprete.
pub fn donde() -> Option<(u32, u32)> {
    use std::sync::atomic::Ordering::Relaxed;
    let e = ENTRADA.load(Relaxed);
    (e != 0).then(|| (e, PC.load(Relaxed)))
}

type Nativa = unsafe extern "C" fn(u32, u32, u32, u32, u32, u32, u32, u32) -> u32;

/// Funciones nativas por dirección de MIPS (la tabla del build, menos las que se interpretan).
fn nativas() -> &'static HashMap<u32, usize> {
    static T: OnceLock<HashMap<u32, usize>> = OnceLock::new();
    T.get_or_init(|| {
        let mut m = HashMap::new();
        for f in crate::tabla::funciones() {
            if !crate::sdk::se_interpreta(f.mips) {
                m.insert(f.mips, f.nat as usize);
            }
        }
        m
    })
}

/// Dirección real de un acceso: KSEG1 (0xA0000000) es la misma RAM, y por debajo de 0x10000 está la RAM del núcleo
/// (KUSEG, como en `mem.rs`). Los registros del hardware (0x1F801000) no existen: se leen como 0 y no se escriben,
/// y se apunta.
#[inline]
fn dir(a: u32) -> Option<usize> {
    if a < 0x10000 {
        crate::registro::apunta(&format!("intérprete: acceso bajo a 0x{a:08X}"));
        return Some((crate::mem::RAM | a) as usize);
    }
    if (0x1F80_1000..0x1F81_0000).contains(&a) {
        crate::registro::apunta(&format!(
            "intérprete: acceso al hardware 0x{a:08X} ignorado"
        ));
        return None;
    }
    if (0xA000_0000..0xA020_0000).contains(&a) {
        return Some((a - 0x2000_0000) as usize);
    }
    Some(a as usize)
}

#[inline]
fn lw(a: u32) -> u32 {
    dir(a).map_or(0, |p| unsafe { std::ptr::read_unaligned(p as *const u32) })
}
#[inline]
fn lh(a: u32) -> u16 {
    dir(a).map_or(0, |p| unsafe { std::ptr::read_unaligned(p as *const u16) })
}
#[inline]
fn lb(a: u32) -> u8 {
    dir(a).map_or(0, |p| unsafe { std::ptr::read(p as *const u8) })
}
#[inline]
fn sw(a: u32, v: u32) {
    if let Some(p) = dir(a) {
        unsafe { std::ptr::write_unaligned(p as *mut u32, v) }
    }
}
#[inline]
fn sh(a: u32, v: u16) {
    if let Some(p) = dir(a) {
        unsafe { std::ptr::write_unaligned(p as *mut u16, v) }
    }
}
#[inline]
fn sb(a: u32, v: u8) {
    if let Some(p) = dir(a) {
        unsafe { std::ptr::write(p as *mut u8, v) }
    }
}

/// Llama a la función de MIPS de `dir` con los argumentos `args` (los que pasen de cuatro van a la pila).
pub fn llamar(dir: u32, args: &[u32]) -> u32 {
    let mut r = [0u32; 32];
    let sp0 = SP.with(|s| s.get());
    let sp0 = if sp0 == 0 {
        #[allow(static_mut_refs)]
        let base = unsafe { PILA.as_ptr() as u32 };
        base + (16384 * 4) - 64
    } else {
        sp0
    };
    let sp = (sp0 - 0x100) & !7;
    #[allow(static_mut_refs)]
    let base = unsafe { PILA.as_ptr() as u32 };
    if sp < base + 0x400 {
        CADENA.with(|c| {
            let c = c.borrow();
            let v: Vec<String> = c.iter().rev().take(12).map(|x| format!("{x:08X}")).collect();
            crate::sistema::terminar(
                &format!(
                    "pila del intérprete agotada llamando a 0x{dir:08X} ({} llamadas anidadas; las últimas: {})",
                    c.len(),
                    v.join(" ")
                ),
                3,
            )
        });
    }
    CADENA.with(|c| c.borrow_mut().push(dir));
    for (i, a) in args.iter().enumerate() {
        if i < 4 {
            r[4 + i] = *a;
        }
        sw(sp + 4 * i as u32, *a);
    }
    r[29] = sp;
    r[31] = FIN;
    let anterior = SP.with(|s| s.replace(sp));
    let entrada = ENTRADA.swap(dir, std::sync::atomic::Ordering::Relaxed);
    let v = ejecutar(&mut r, dir);
    ENTRADA.store(entrada, std::sync::atomic::Ordering::Relaxed);
    CADENA.with(|c| c.borrow_mut().pop());
    SP.with(|s| s.set(anterior));
    v
}

fn llamar_nativa(f: usize, r: &mut [u32; 32]) -> u32 {
    let sp = r[29];
    let anterior = SP.with(|s| s.replace(sp));
    let f: Nativa = unsafe { std::mem::transmute(f) };
    let v = unsafe {
        f(
            r[4],
            r[5],
            r[6],
            r[7],
            lw(sp + 16),
            lw(sp + 20),
            lw(sp + 24),
            lw(sp + 28),
        )
    };
    SP.with(|s| s.set(anterior));
    v
}

fn ejecutar(r: &mut [u32; 32], inicio: u32) -> u32 {
    let mut pc = inicio;
    let (mut hi, mut lo) = (0u32, 0u32);
    let nat = nativas();
    loop {
        if pc == FIN {
            return r[2];
        }
        // Salto a una función nativa (puntero del x86 o función con versión nativa): se llama y se vuelve a $ra.
        if pc < 0x1F00_0000 || (pc >= 0x8000_0000 && nat.contains_key(&pc)) {
            let f = if pc < 0x1F00_0000 {
                pc as usize
            } else {
                nat[&pc]
            };
            r[2] = llamar_nativa(f, r);
            pc = r[31];
            continue;
        }
        PC.store(pc, std::sync::atomic::Ordering::Relaxed);
        match paso(r, pc, &mut hi, &mut lo) {
            None => pc = pc.wrapping_add(4),
            Some(d) => {
                // Hueco de retardo.
                let s = pc.wrapping_add(4);
                assert!(
                    paso(r, s, &mut hi, &mut lo).is_none(),
                    "salto en el hueco de retardo en 0x{s:08X}"
                );
                pc = d;
            }
        }
    }
}

fn mult(hi: &mut u32, lo: &mut u32, p: u64) {
    *lo = p as u32;
    *hi = (p >> 32) as u32;
}

/// Ejecuta la instrucción de `pc`; si es un salto tomado, devuelve el destino.
fn paso(r: &mut [u32; 32], pc: u32, hi: &mut u32, lo: &mut u32) -> Option<u32> {
    let i = lw(pc);
    let op = i >> 26;
    let rs = ((i >> 21) & 31) as usize;
    let rt = ((i >> 16) & 31) as usize;
    let rd = ((i >> 11) & 31) as usize;
    let sa = (i >> 6) & 31;
    let imm = i & 0xFFFF;
    let simm = imm as u16 as i16 as i32 as u32;
    let (vs, vt) = (r[rs], r[rt]);
    let rel = pc.wrapping_add(4).wrapping_add(simm << 2);
    let mut destino = None;
    let mut w = |n: usize, v: u32| {
        if n != 0 {
            r[n] = v;
        }
    };
    match op {
        0 => match i & 63 {
            0 => w(rd, vt << sa),
            2 => w(rd, vt >> sa),
            3 => w(rd, ((vt as i32) >> sa) as u32),
            4 => w(rd, vt << (vs & 31)),
            6 => w(rd, vt >> (vs & 31)),
            7 => w(rd, ((vt as i32) >> (vs & 31)) as u32),
            8 => destino = Some(vs),
            9 => {
                w(rd, pc.wrapping_add(8));
                destino = Some(vs);
            }
            12 | 13 => panic!("syscall/break en 0x{pc:08X} (intérprete del SDK)"),
            16 => w(rd, *hi),
            17 => *hi = vs,
            18 => w(rd, *lo),
            19 => *lo = vs,
            24 => mult(hi, lo, ((vs as i32 as i64) * (vt as i32 as i64)) as u64),
            25 => mult(hi, lo, (vs as u64) * (vt as u64)),
            26 => {
                let (n, d) = (vs as i32, vt as i32);
                if d == 0 {
                    *hi = n as u32;
                    *lo = if n >= 0 { 0xFFFF_FFFF } else { 1 };
                } else if n == i32::MIN && d == -1 {
                    *hi = 0;
                    *lo = 0x8000_0000;
                } else {
                    *lo = (n / d) as u32;
                    *hi = (n % d) as u32;
                }
            }
            27 => match (vs.checked_div(vt), vs.checked_rem(vt)) {
                (Some(q), Some(r)) => {
                    *lo = q;
                    *hi = r;
                }
                _ => {
                    *hi = vs;
                    *lo = 0xFFFF_FFFF;
                }
            },
            32 | 33 => w(rd, vs.wrapping_add(vt)),
            34 | 35 => w(rd, vs.wrapping_sub(vt)),
            36 => w(rd, vs & vt),
            37 => w(rd, vs | vt),
            38 => w(rd, vs ^ vt),
            39 => w(rd, !(vs | vt)),
            42 => w(rd, ((vs as i32) < (vt as i32)) as u32),
            43 => w(rd, (vs < vt) as u32),
            f => panic!("función especial {f} en 0x{pc:08X}"),
        },
        1 => {
            let tomar = if rt & 1 == 1 {
                (vs as i32) >= 0
            } else {
                (vs as i32) < 0
            };
            if rt & 0x10 != 0 {
                w(31, pc.wrapping_add(8));
            }
            if tomar {
                destino = Some(rel);
            }
        }
        2 => destino = Some((pc & 0xF000_0000) | ((i & 0x03FF_FFFF) << 2)),
        3 => {
            w(31, pc.wrapping_add(8));
            destino = Some((pc & 0xF000_0000) | ((i & 0x03FF_FFFF) << 2));
        }
        4 if vs == vt => destino = Some(rel),
        5 if vs != vt => destino = Some(rel),
        6 if (vs as i32) <= 0 => destino = Some(rel),
        7 if (vs as i32) > 0 => destino = Some(rel),
        4..=7 => {}
        8 | 9 => w(rt, vs.wrapping_add(simm)),
        10 => w(rt, ((vs as i32) < (simm as i32)) as u32),
        11 => w(rt, (vs < simm) as u32),
        12 => w(rt, vs & imm),
        13 => w(rt, vs | imm),
        14 => w(rt, vs ^ imm),
        15 => w(rt, imm << 16),
        // cop0: mfc0 devuelve 0 (estado de interrupciones); el resto no hace nada.
        16 => {
            if rs == 0 {
                w(rt, 0);
            }
        }
        18 => {
            if i & (1 << 25) != 0 {
                gte::con(|g| g.cop2(i & 0x01FF_FFFF));
            } else {
                match rs {
                    0 => w(rt, gte::con(|g| g.mfc2(rd as u32))),
                    2 => w(rt, gte::con(|g| g.cfc2(rd as u32))),
                    4 => gte::con(|g| g.mtc2(rd as u32, vt)),
                    6 => gte::con(|g| g.ctc2(rd as u32, vt)),
                    _ => panic!("cop2 {i:08X} en 0x{pc:08X}"),
                }
            }
        }
        32 => w(rt, lb(vs.wrapping_add(simm)) as i8 as i32 as u32),
        33 => w(rt, lh(vs.wrapping_add(simm)) as i16 as i32 as u32),
        34 => {
            let a = vs.wrapping_add(simm);
            let m = lw(a & !3);
            w(
                rt,
                match a & 3 {
                    0 => (vt & 0x00FF_FFFF) | (m << 24),
                    1 => (vt & 0x0000_FFFF) | (m << 16),
                    2 => (vt & 0x0000_00FF) | (m << 8),
                    _ => m,
                },
            );
        }
        35 => w(rt, lw(vs.wrapping_add(simm))),
        36 => w(rt, lb(vs.wrapping_add(simm)) as u32),
        37 => w(rt, lh(vs.wrapping_add(simm)) as u32),
        38 => {
            let a = vs.wrapping_add(simm);
            let m = lw(a & !3);
            w(
                rt,
                match a & 3 {
                    0 => m,
                    1 => (vt & 0xFF00_0000) | (m >> 8),
                    2 => (vt & 0xFFFF_0000) | (m >> 16),
                    _ => (vt & 0xFFFF_FF00) | (m >> 24),
                },
            );
        }
        40 => sb(vs.wrapping_add(simm), vt as u8),
        41 => sh(vs.wrapping_add(simm), vt as u16),
        42 => {
            let a = vs.wrapping_add(simm);
            let m = lw(a & !3);
            let v = match a & 3 {
                0 => (m & 0xFFFF_FF00) | (vt >> 24),
                1 => (m & 0xFFFF_0000) | (vt >> 16),
                2 => (m & 0xFF00_0000) | (vt >> 8),
                _ => vt,
            };
            sw(a & !3, v);
        }
        43 => sw(vs.wrapping_add(simm), vt),
        46 => {
            let a = vs.wrapping_add(simm);
            let m = lw(a & !3);
            let v = match a & 3 {
                0 => vt,
                1 => (m & 0x0000_00FF) | (vt << 8),
                2 => (m & 0x0000_FFFF) | (vt << 16),
                _ => (m & 0x00FF_FFFF) | (vt << 24),
            };
            sw(a & !3, v);
        }
        50 => {
            let v = lw(vs.wrapping_add(simm));
            gte::con(|g| g.mtc2(rt as u32, v));
        }
        58 => {
            let v = gte::con(|g| g.mfc2(rt as u32));
            sw(vs.wrapping_add(simm), v);
        }
        _ => panic!("instrucción {i:08X} desconocida en 0x{pc:08X}"),
    }
    destino
}
