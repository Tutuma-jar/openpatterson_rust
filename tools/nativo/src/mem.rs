//! Memoria de la consola en el proceso de 32 bits: la RAM (2 MB) en 0x80000000 y el scratchpad (1 KB) en
//! 0x1F800000, las mismas direcciones que en la PS1, para que los punteros del juego valgan tal cual (el ejecutable se
//! enlaza con /LARGEADDRESSAWARE para poder usar la mitad alta).
//!
//! Un manejador de excepciones vectorizado (VEH) atiende dos casos y apunta cada uno en el registro:
//! - accesos por debajo de 0x10000 (punteros nulos o casi): en la consola van a la RAM del núcleo (KUSEG
//!   0x00000000 es 0x80000000). Aquí también: se emula la instrucción (las formas que genera clang para leer, escribir
//!   o comparar un campo) contra esa RAM, que empieza a cero porque no hay BIOS, y se salta. Cada acceso se apunta.
//! - un salto a una dirección de la RAM (un puntero a función de MIPS que no se corrigió): se manda a su versión
//!   nativa si la hay, o al intérprete de MIPS (`mips.rs`) si es código del SDK.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

pub const RAM: u32 = 0x8000_0000;
pub const RAM_TAM: u32 = 0x0020_0000;
pub const SCRATCH: u32 = 0x1F80_0000;

unsafe extern "system" {
    fn VirtualAlloc(dir: *mut c_void, tam: usize, tipo: u32, prot: u32) -> *mut c_void;
    fn AddVectoredExceptionHandler(
        primero: u32,
        f: unsafe extern "system" fn(*mut Punteros) -> i32,
    ) -> *mut c_void;
}

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const PAGE_READWRITE: u32 = 0x04;

#[repr(C)]
pub struct Punteros {
    registro: *mut Registro,
    contexto: *mut u8,
}

#[repr(C)]
struct Registro {
    codigo: u32,
    banderas: u32,
    siguiente: *mut Registro,
    direccion: u32,
    num: u32,
    info: [u32; 15],
}

/// Lecturas bajas atendidas (para el informe y las pruebas).
pub static LECTURAS_BAJAS: AtomicU32 = AtomicU32::new(0);

/// Accesos bajos de una instrucción: (lecturas, escrituras, dirección más baja, más alta).
type Cuenta = (u64, u64, u32, u32);

/// Accesos bajos por instrucción (EIP). Para `--bajas`.
static BAJAS: std::sync::Mutex<std::collections::BTreeMap<u32, Cuenta>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Archivo de `--bajas`.
pub static BAJAS_ARCHIVO: std::sync::Mutex<Option<std::path::PathBuf>> =
    std::sync::Mutex::new(None);

/// Escribe `--bajas`, si se pidió.
pub fn cerrar_bajas() {
    if let Some(f) = BAJAS_ARCHIVO.lock().unwrap().take() {
        let _ = std::fs::write(&f, resumen_bajas());
    }
}

/// `--bajas`: los accesos a la memoria baja agrupados por función del juego (la que contiene cada EIP, por la tabla
/// de funciones del generador) y, dentro, por instrucción.
pub fn resumen_bajas() -> String {
    use std::fmt::Write as _;
    let b = BAJAS.lock().unwrap();
    let cat = crate::tablas::cat();
    let mut inicios: Vec<(u32, &str)> = cat
        .funciones
        .iter()
        .map(|f| (f.dir, f.nombre.as_str()))
        .collect();
    inicios.sort();
    let mut por_fn: std::collections::BTreeMap<String, Vec<(u32, Cuenta)>> = Default::default();
    for (&eip, &v) in b.iter() {
        let i = inicios.partition_point(|x| x.0 <= eip);
        let n = match i.checked_sub(1).map(|i| inicios[i]) {
            Some((d, n)) if eip - d < 0x10000 => n.to_string(),
            _ => format!("x86:{eip:08X}"),
        };
        por_fn.entry(n).or_default().push((eip, v));
    }
    let mut s = String::from(
        "función	lecturas	escrituras	direcciones
",
    );
    for (f, v) in &por_fn {
        let (l, e) = v.iter().fold((0, 0), |a, x| (a.0 + x.1.0, a.1 + x.1.1));
        let (lo, hi) = v
            .iter()
            .fold((u32::MAX, 0), |a, x| (a.0.min(x.1.2), a.1.max(x.1.3)));
        let _ = writeln!(s, "{f}	{l}	{e}	0x{lo:04X}-0x{hi:04X}");
        for (eip, (l, e, lo, hi)) in v {
            let _ = writeln!(s, "    eip 0x{eip:08X}	{l}	{e}	0x{lo:04X}-0x{hi:04X}");
        }
    }
    s
}

/// Reserva la RAM y el scratchpad e instala el VEH. Aborta si las direcciones no están libres.
pub fn iniciar() {
    unsafe {
        let r = VirtualAlloc(
            RAM as usize as *mut c_void,
            RAM_TAM as usize,
            MEM_RESERVE | MEM_COMMIT,
            PAGE_READWRITE,
        );
        assert_eq!(
            r as u32, RAM,
            "no se pudo reservar la RAM en 0x80000000 (¿falta /LARGEADDRESSAWARE?)"
        );
        let s = VirtualAlloc(
            SCRATCH as usize as *mut c_void,
            0x10000,
            MEM_RESERVE | MEM_COMMIT,
            PAGE_READWRITE,
        );
        assert_eq!(
            s as u32, SCRATCH,
            "no se pudo reservar el scratchpad en 0x1F800000"
        );
        AddVectoredExceptionHandler(1, manejador);
    }
}

pub fn ram() -> &'static mut [u8] {
    unsafe { std::slice::from_raw_parts_mut(RAM as usize as *mut u8, RAM_TAM as usize) }
}

pub fn r32(a: u32) -> u32 {
    unsafe { std::ptr::read_unaligned(a as usize as *const u32) }
}

pub fn w32(a: u32, v: u32) {
    unsafe { std::ptr::write_unaligned(a as usize as *mut u32, v) }
}

pub fn r16(a: u32) -> u16 {
    unsafe { std::ptr::read_unaligned(a as usize as *const u16) }
}

pub fn r8(a: u32) -> u8 {
    unsafe { std::ptr::read(a as usize as *const u8) }
}

/// Cadena de C en la dirección `a`.
pub fn cadena(a: u32) -> String {
    let mut v = Vec::new();
    let mut p = a;
    while p != 0 && v.len() < 4096 {
        let c = r8(p);
        if c == 0 {
            break;
        }
        v.push(c);
        p += 1;
    }
    String::from_utf8_lossy(&v).into_owned()
}

// --- Contexto del x86 (CONTEXT de 32 bits) ------------------------------------------------------------------------

const C_EIP: usize = 0xB8;
const C_ESP: usize = 0xC4;
/// Desplazamiento de cada registro de 32 bits en el CONTEXT, por su número en ModRM.
const C_REG: [usize; 8] = [0xB0, 0xAC, 0xA8, 0xA4, 0xC4, 0xB4, 0xA0, 0x9C];

unsafe fn ctx32(c: *mut u8, off: usize) -> u32 {
    unsafe { std::ptr::read_unaligned(c.add(off) as *const u32) }
}

unsafe fn set_ctx32(c: *mut u8, off: usize, v: u32) {
    unsafe { std::ptr::write_unaligned(c.add(off) as *mut u32, v) }
}

/// Dirección pendiente de interpretar (la del puntero a función de MIPS que saltó al VEH).
static PENDIENTE: AtomicU32 = AtomicU32::new(0);

/// Trampolín al que el VEH manda los saltos a código de MIPS del SDK sin versión nativa.
extern "C" fn trampolin(
    a0: u32,
    a1: u32,
    a2: u32,
    a3: u32,
    a4: u32,
    a5: u32,
    a6: u32,
    a7: u32,
) -> u32 {
    let d = PENDIENTE.load(Ordering::SeqCst);
    crate::mips::llamar(d, &[a0, a1, a2, a3, a4, a5, a6, a7])
}

unsafe extern "system" fn manejador(p: *mut Punteros) -> i32 {
    const SEGUIR: i32 = -1; // EXCEPTION_CONTINUE_EXECUTION
    const BUSCAR: i32 = 0; // EXCEPTION_CONTINUE_SEARCH
    unsafe {
        let reg = &*(*p).registro;
        let c = (*p).contexto;
        if reg.codigo != 0xC000_0005 || reg.num < 2 {
            if reg.codigo >= 0xC000_0000 {
                informa_fallo(reg, c);
            }
            return BUSCAR;
        }
        let tipo = reg.info[0];
        let dir = reg.info[1];
        // Ejecución en la RAM: un puntero a función de MIPS.
        if tipo == 8 && (RAM..RAM + RAM_TAM).contains(&dir) {
            crate::registro::apunta(&format!("salto a código de MIPS 0x{dir:08X}"));
            if let Some(f) = crate::tabla::nativa(dir) {
                set_ctx32(c, C_EIP, f.nat as u32);
            } else {
                PENDIENTE.store(dir, Ordering::SeqCst);
                set_ctx32(c, C_EIP, trampolin as *const () as usize as u32);
            }
            return SEGUIR;
        }
        if dir >= 0x10000 || tipo == 8 {
            informa_fallo(reg, c);
            return BUSCAR;
        }
        let eip = ctx32(c, C_EIP);
        match emula(eip, dir, c) {
            Some(len) => {
                set_ctx32(c, C_EIP, eip + len);
                let n = LECTURAS_BAJAS.fetch_add(1, Ordering::SeqCst);
                {
                    let mut b = BAJAS.lock().unwrap();
                    let e = b.entry(eip).or_insert((0, 0, u32::MAX, 0));
                    if tipo == 1 {
                        e.1 += 1;
                    } else {
                        e.0 += 1;
                    }
                    e.2 = e.2.min(dir);
                    e.3 = e.3.max(dir);
                }
                if n < 64 {
                    let que = if tipo == 1 { "escritura" } else { "lectura" };
                    crate::registro::apunta(&format!(
                        "{que} baja en 0x{dir:08X} (eip 0x{eip:08X})"
                    ));
                }
                SEGUIR
            }
            None => {
                crate::registro::apunta(&format!(
                    "acceso bajo en 0x{dir:08X} con una instrucción no emulada"
                ));
                informa_fallo(reg, c);
                BUSCAR
            }
        }
    }
}

/// Apunta una excepción que el programa no atiende: código, dirección, EIP y la pila (para el .map del enlazador).
unsafe fn informa_fallo(reg: &Registro, c: *mut u8) {
    unsafe {
        let esp = ctx32(c, C_ESP);
        let mut pila = String::new();
        for k in 0..48 {
            pila.push_str(&format!(" {:08X}", r32(esp + 4 * k)));
        }
        crate::registro::apunta(&format!(
            "EXCEPCIÓN {:08X} en 0x{:08X} (acceso {} 0x{:08X}) eip 0x{:08X} ebp 0x{:08X} esp 0x{esp:08X} eax 0x{:08X} ebx 0x{:08X}              ecx 0x{:08X} edx 0x{:08X} esi 0x{:08X} edi 0x{:08X} pila:{pila}",
            reg.codigo,
            reg.direccion,
            reg.info[0],
            reg.info[1],
            ctx32(c, C_EIP),
            ctx32(c, 0xB4),
            ctx32(c, C_REG[0]),
            ctx32(c, C_REG[3]),
            ctx32(c, C_REG[1]),
            ctx32(c, C_REG[2]),
            ctx32(c, C_REG[6]),
            ctx32(c, C_REG[7]),
        ));
        if let Some((e, pc)) = crate::mips::donde() {
            crate::registro::apunta(&format!(
                "en el intérprete: función 0x{e:08X}, instrucción 0x{pc:08X}"
            ));
        }
        crate::registro::vaciar();
        // Lo que se pueda guardar de las salidas antes de que el proceso caiga.
        crate::traza::cerrar();
        crate::presentacion::cerrar();
        cerrar_bajas();
    }
}

/// Registro de 8 bits `r` (0-3 al, cl, dl, bl; 4-7 ah, ch, dh, bh): su desplazamiento en el CONTEXT.
fn reg8(r: usize) -> usize {
    C_REG[r & 3] + if r >= 4 { 1 } else { 0 }
}

unsafe fn lee_reg(c: *mut u8, r: usize, ancho: u32) -> u32 {
    unsafe {
        match ancho {
            1 => *c.add(reg8(r)) as u32,
            2 => std::ptr::read_unaligned(c.add(C_REG[r]) as *const u16) as u32,
            _ => ctx32(c, C_REG[r]),
        }
    }
}

unsafe fn pon_reg(c: *mut u8, r: usize, ancho: u32, v: u32) {
    unsafe {
        match ancho {
            1 => *c.add(reg8(r)) = v as u8,
            2 => std::ptr::write_unaligned(c.add(C_REG[r]) as *mut u16, v as u16),
            _ => set_ctx32(c, C_REG[r], v),
        }
    }
}

/// La memoria baja es la RAM del núcleo, como en la consola (KUSEG 0x00000000 = 0x80000000): empieza a cero (no
/// hay BIOS) y guarda lo que el juego escriba en ella.
fn lee_baja(dir: u32, ancho: u32) -> u32 {
    let a = RAM | dir;
    match ancho {
        1 => r8(a) as u32,
        2 => r16(a) as u32,
        _ => r32(a),
    }
}

fn escribe_baja(dir: u32, ancho: u32, v: u32) {
    let a = (RAM | dir) as usize;
    unsafe {
        match ancho {
            1 => *(a as *mut u8) = v as u8,
            2 => std::ptr::write_unaligned(a as *mut u16, v as u16),
            _ => std::ptr::write_unaligned(a as *mut u32, v),
        }
    }
}

const C_EFLAGS: usize = 0xC0;
/// XMM0 en el CONTEXT: área FXSAVE de ExtendedRegisters (0xCC) más 0xA0.
const C_XMM: usize = 0xCC + 0xA0;

/// Banderas de una operación lógica (CF = OF = 0).
unsafe fn banderas_logicas(c: *mut u8, r: u32, ancho: u32) {
    unsafe { banderas(c, r, ancho, false, false, false) }
}

unsafe fn banderas(c: *mut u8, r: u32, ancho: u32, cf: bool, of: bool, af: bool) {
    let bits = ancho * 8;
    let m = if bits == 32 {
        u32::MAX
    } else {
        (1 << bits) - 1
    };
    let r = r & m;
    let mut f = unsafe { ctx32(c, C_EFLAGS) } & !(0x8D5);
    if cf {
        f |= 1;
    }
    if (r as u8).count_ones().is_multiple_of(2) {
        f |= 4;
    }
    if af {
        f |= 0x10;
    }
    if r == 0 {
        f |= 0x40;
    }
    if r >> (bits - 1) & 1 == 1 {
        f |= 0x80;
    }
    if of {
        f |= 0x800;
    }
    unsafe { set_ctx32(c, C_EFLAGS, f) };
}

/// `a - b` con sus banderas (cmp, sub).
unsafe fn resta(c: *mut u8, a: u32, b: u32, ancho: u32) -> u32 {
    let bits = ancho * 8;
    let m = if bits == 32 {
        u32::MAX
    } else {
        (1 << bits) - 1
    };
    let (a, b) = (a & m, b & m);
    let r = a.wrapping_sub(b) & m;
    let s = |v: u32| (v >> (bits - 1)) & 1;
    let of = s(a) != s(b) && s(r) != s(a);
    unsafe { banderas(c, r, ancho, a < b, of, (a ^ b ^ r) & 0x10 != 0) };
    r
}

unsafe fn suma(c: *mut u8, a: u32, b: u32, ancho: u32) -> u32 {
    let bits = ancho * 8;
    let m = if bits == 32 {
        u32::MAX
    } else {
        (1 << bits) - 1
    };
    let (a, b) = (a & m, b & m);
    let r = a.wrapping_add(b) & m;
    let s = |v: u32| (v >> (bits - 1)) & 1;
    let of = s(a) == s(b) && s(r) != s(a);
    unsafe {
        banderas(
            c,
            r,
            ancho,
            (a as u64 + b as u64) > m as u64,
            of,
            (a ^ b ^ r) & 0x10 != 0,
        )
    };
    r
}

/// Emula la instrucción de `eip`, que accede a la memoria baja en `dir`. Devuelve su longitud, o None si no es una
/// de las formas que genera clang para leer o escribir un campo (mov, movzx/movsx, test, cmp, las ALU de carga y las de
/// un inmediato sobre el campo).
unsafe fn emula(eip: u32, dir: u32, c: *mut u8) -> Option<u32> {
    let b = |i: u32| r8(eip + i);
    let mut i = 0u32;
    let mut op16 = false;
    let mut rep = 0u8;
    loop {
        match b(i) {
            0x66 => op16 = true,
            0xF2 | 0xF3 => rep = b(i),
            0x26 | 0x2E | 0x36 | 0x3E | 0x64 | 0x65 => {}
            _ => break,
        }
        i += 1;
    }
    let op = b(i);
    i += 1;
    let dos = op == 0x0F;
    let op = if dos {
        i += 1;
        b(i - 1)
    } else {
        op
    };
    let modrm = b(i);
    let reg = ((modrm >> 3) & 7) as usize;
    i += largo_modrm(eip + i)?;
    let w = if op16 { 2 } else { 4 };
    unsafe {
        match (dos, op) {
            (true, 0xB6) => pon_reg(c, reg, w, lee_baja(dir, 1)),
            (true, 0xB7) => pon_reg(c, reg, w, lee_baja(dir, 2)),
            (true, 0xBE) => pon_reg(c, reg, w, lee_baja(dir, 1) as u8 as i8 as i32 as u32),
            (true, 0xBF) => pon_reg(c, reg, w, lee_baja(dir, 2) as u16 as i16 as i32 as u32),
            // Copias de 4 u 8 bytes por un registro XMM (movss, movsd, movq): las genera clang para copiar
            // estructuras pequeñas, como el SVECTOR que Flash_Init lee de un puntero nulo.
            (true, 0x10 | 0x7E) if rep != 0 && !(op == 0x7E && rep != 0xF3) => {
                let n = if rep == 0xF3 && op == 0x10 { 4 } else { 8 };
                let x = c.add(C_XMM + 16 * reg);
                std::ptr::write_bytes(x, 0, 16);
                for k in 0..n {
                    *x.add(k as usize) = lee_baja(dir + k, 1) as u8;
                }
            }
            (true, 0x11) if rep != 0 => {
                let n = if rep == 0xF3 { 4 } else { 8 };
                let x = c.add(C_XMM + 16 * reg);
                for k in 0..n {
                    escribe_baja(dir + k, 1, *x.add(k as usize) as u32);
                }
            }
            (true, 0xD6) if op16 => {
                let x = c.add(C_XMM + 16 * reg);
                for k in 0..8 {
                    escribe_baja(dir + k, 1, *x.add(k as usize) as u32);
                }
            }
            (true, _) => return None,
            (false, 0x8A) => pon_reg(c, reg, 1, lee_baja(dir, 1)),
            (false, 0x8B) => pon_reg(c, reg, w, lee_baja(dir, w)),
            (false, 0x88) => escribe_baja(dir, 1, lee_reg(c, reg, 1)),
            (false, 0x89) => escribe_baja(dir, w, lee_reg(c, reg, w)),
            (false, 0xC6) => {
                escribe_baja(dir, 1, b(i) as u32);
                i += 1;
            }
            (false, 0xC7) => {
                let v = if op16 {
                    r16(eip + i) as u32
                } else {
                    r32(eip + i)
                };
                escribe_baja(dir, w, v);
                i += w;
            }
            (false, 0x84) => banderas_logicas(c, lee_baja(dir, 1) & lee_reg(c, reg, 1), 1),
            (false, 0x85) => banderas_logicas(c, lee_baja(dir, w) & lee_reg(c, reg, w), w),
            (false, 0xF6) if reg == 0 => {
                banderas_logicas(c, lee_baja(dir, 1) & b(i) as u32, 1);
                i += 1;
            }
            (false, 0xF7) if reg == 0 => {
                let v = if op16 {
                    r16(eip + i) as u32
                } else {
                    r32(eip + i)
                };
                banderas_logicas(c, lee_baja(dir, w) & v, w);
                i += w;
            }
            // push de un campo (argumento leído de la memoria baja).
            (false, 0xFF) if reg == 6 => {
                let esp = ctx32(c, C_ESP).wrapping_sub(4);
                set_ctx32(c, C_ESP, esp);
                w32(esp, lee_baja(dir, 4));
            }
            (false, 0x38) => {
                resta(c, lee_baja(dir, 1), lee_reg(c, reg, 1), 1);
            }
            (false, 0x39) => {
                resta(c, lee_baja(dir, w), lee_reg(c, reg, w), w);
            }
            (false, 0x3A) => {
                resta(c, lee_reg(c, reg, 1), lee_baja(dir, 1), 1);
            }
            (false, 0x3B) => {
                resta(c, lee_reg(c, reg, w), lee_baja(dir, w), w);
            }
            (false, 0x80 | 0x81 | 0x83) if reg == 7 => {
                let ancho = if op == 0x80 { 1 } else { w };
                let imm = match op {
                    0x81 if op16 => r16(eip + i) as u32,
                    0x81 => r32(eip + i),
                    _ => b(i) as i8 as i32 as u32,
                };
                i += if op == 0x81 { w } else { 1 };
                resta(c, lee_baja(dir, ancho), imm, ancho);
            }
            // Operaciones sobre el campo con un inmediato (add, or, and, sub, xor): las de los punteros nulos que
            // escriben, como `inl_ObjFromHandle(0)->flags2 |= OBJ2_BLOCKS_SIGHT` de `FixedGun_Update` cuando el
            // jugador muere subido al arma.
            (false, 0x80 | 0x81 | 0x83) if matches!(reg, 0 | 1 | 4 | 5 | 6) => {
                let ancho = if op == 0x80 { 1 } else { w };
                let imm = match op {
                    0x81 if op16 => r16(eip + i) as u32,
                    0x81 => r32(eip + i),
                    _ => b(i) as i8 as i32 as u32,
                };
                i += if op == 0x81 { w } else { 1 };
                let m = lee_baja(dir, ancho);
                let r = match reg {
                    0 => suma(c, m, imm, ancho),
                    5 => resta(c, m, imm, ancho),
                    _ => {
                        let r = match reg {
                            1 => m | imm,
                            4 => m & imm,
                            _ => m ^ imm,
                        };
                        banderas_logicas(c, r, ancho);
                        r
                    }
                };
                escribe_baja(dir, ancho, r);
            }
            (false, 0x03) => {
                let r = suma(c, lee_reg(c, reg, w), lee_baja(dir, w), w);
                pon_reg(c, reg, w, r);
            }
            (false, 0x2B) => {
                let r = resta(c, lee_reg(c, reg, w), lee_baja(dir, w), w);
                pon_reg(c, reg, w, r);
            }
            (false, 0x0B | 0x23 | 0x33) => {
                let (a, m) = (lee_reg(c, reg, w), lee_baja(dir, w));
                let r = match op {
                    0x0B => a | m,
                    0x23 => a & m,
                    _ => a ^ m,
                };
                banderas_logicas(c, r, w);
                pon_reg(c, reg, w, r);
            }
            _ => return None,
        }
    }
    Some(i)
}

/// Longitud de ModRM, SIB y desplazamiento a partir de `a`.
fn largo_modrm(a: u32) -> Option<u32> {
    let m = r8(a);
    let md = m >> 6;
    let rm = m & 7;
    let mut n = 1;
    if md == 3 {
        return Some(1);
    }
    if rm == 4 {
        let sib = r8(a + 1);
        n += 1;
        if md == 0 && (sib & 7) == 5 {
            n += 4;
        }
    } else if md == 0 && rm == 5 {
        n += 4;
    }
    n += match md {
        1 => 1,
        2 => 4,
        _ => 0,
    };
    Some(n)
}
