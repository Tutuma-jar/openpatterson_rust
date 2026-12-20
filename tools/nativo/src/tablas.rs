//! Las tablas que genera el build desde clang (`build/generador.rs`, `include/gen.h`): estructuras con sus campos, globales
//! y funciones de cada unidad con su firma. Con ellas se leen y se nombran los datos del juego sin un solo
//! desplazamiento escrito a mano: el volcado (`traza.rs`), los vectores (`llamadas.rs`) y el arnés cuando necesita un
//! campo (`Catalogo::campo`).

use crate::mem;
use std::collections::HashMap;
use std::ffi::{CStr, c_char};
use std::sync::OnceLock;

pub const VOID: i32 = 0;
pub const S8: i32 = 1;
pub const U8: i32 = 2;
pub const S16: i32 = 3;
pub const U16: i32 = 4;
pub const S32: i32 = 5;
pub const U32: i32 = 6;
pub const S64: i32 = 7;
pub const U64: i32 = 8;
pub const F32: i32 = 9;
pub const F64: i32 = 10;
pub const PTR: i32 = 11;
pub const FNPTR: i32 = 12;
pub const REG: i32 = 13;

#[repr(C)]
struct CCampo {
    ruta: *const c_char,
    off: i32,
    bit: i32,
    bits: i32,
    base: i32,
    sub: i32,
    apunta: i32,
    d1: i32,
    d2: i32,
    tam: i32,
    alias: i32,
}

#[repr(C)]
struct CTipo {
    nombre: *const c_char,
    tam: i32,
    campos: *const CCampo,
    num: i32,
    es_union: i32,
}

#[repr(C)]
struct CGlobal {
    nombre: *const c_char,
    dir: *const u8,
    base: i32,
    sub: i32,
    apunta: i32,
    cuenta: i32,
    d2: i32,
    tam: i32,
}

#[repr(C)]
struct CFn {
    nombre: *const c_char,
    f: *const u8,
    donde: *const c_char,
    firma: *const c_char,
}

#[repr(C)]
struct CUnidad {
    fns: *const CFn,
    unidad: *const c_char,
}

unsafe extern "C" {
    static nat_tipos: [CTipo; 0];
    static nat_num_tipos: i32;
    static nat_globales: [CGlobal; 0];
    static nat_num_globales: i32;
    static nat_unidades: [CUnidad; 0];
    static nat_num_unidades: i32;
    static nat_clases_ctl: [*const c_char; 0];
    static nat_simbolos: [CSimbolo; 0];
    static nat_num_simbolos: i32;
}

#[repr(C)]
struct CSimbolo {
    nombre: *const c_char,
    dir: u32,
}

fn cad(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// Un campo hoja (ya aplanado: `pos.x`). Las tablas (`d1`, `d2`) y las estructuras (`REG`) se recorren aparte.
#[derive(Clone, Debug)]
pub struct Campo {
    pub ruta: String,
    pub off: u32,
    pub bit: u32,
    pub bits: u32,
    pub base: i32,
    pub sub: i32,
    pub d1: u32,
    pub d2: u32,
    pub tam: u32,
    pub alias: bool,
}

impl Campo {
    /// Elementos de la tabla (1 si no lo es).
    pub fn cuenta(&self) -> u32 {
        self.d1.max(1) * self.d2.max(1)
    }

    /// El nombre del elemento `i`: `vars[3]`, `m[1][2]`.
    pub fn nombre(&self, i: u32) -> String {
        match (self.d1, self.d2) {
            (0, _) => self.ruta.clone(),
            (_, 0) => format!("{}[{i}]", self.ruta),
            (_, d2) => format!("{}[{}][{}]", self.ruta, i / d2, i % d2),
        }
    }
}

pub struct Tipo {
    pub nombre: String,
    pub tam: u32,
    pub campos: Vec<Campo>,
}

pub struct Global {
    pub nombre: String,
    pub dir: u32,
    pub campo: Campo,
}

pub struct Funcion {
    pub nombre: String,
    pub dir: u32,
    pub donde: String,
    pub firma: String,
}

pub struct Catalogo {
    pub tipos: Vec<Tipo>,
    pub por_nombre: HashMap<String, usize>,
    pub globales: Vec<Global>,
    pub funciones: Vec<Funcion>,
    /// Dirección x86 de cada función -> índice en `funciones` (todas sus copias: las `static inline` de las cabeceras
    /// tienen una por unidad).
    pub por_dir: HashMap<u32, usize>,
    /// Prefijo de la creadora -> estructura de su `ctl` (`Player` -> `PlayerCtl`).
    pub clases_ctl: HashMap<String, usize>,
    /// Los datos con nombre del decomp (dirección, nombre), ordenados.
    pub simbolos: Vec<(u32, String)>,
}

static CAT: OnceLock<Catalogo> = OnceLock::new();

pub fn cat() -> &'static Catalogo {
    CAT.get_or_init(leer)
}

fn leer() -> Catalogo {
    let mut tipos = Vec::new();
    unsafe {
        let ts = std::slice::from_raw_parts(nat_tipos.as_ptr(), nat_num_tipos as usize);
        for t in ts {
            let cs = std::slice::from_raw_parts(t.campos, t.num as usize);
            tipos.push(Tipo {
                nombre: cad(t.nombre),
                tam: t.tam as u32,
                campos: cs
                    .iter()
                    .map(|c| Campo {
                        ruta: cad(c.ruta),
                        off: c.off as u32,
                        bit: c.bit as u32,
                        bits: c.bits as u32,
                        base: c.base,
                        sub: c.sub,
                        d1: c.d1 as u32,
                        d2: c.d2 as u32,
                        tam: c.tam as u32,
                        alias: c.alias != 0,
                    })
                    .collect(),
            });
        }
    }
    let por_nombre: HashMap<String, usize> = tipos
        .iter()
        .enumerate()
        .map(|(i, t)| (t.nombre.clone(), i))
        .collect();
    let mut globales = Vec::new();
    unsafe {
        let gs = std::slice::from_raw_parts(nat_globales.as_ptr(), nat_num_globales as usize);
        for g in gs {
            let nombre = cad(g.nombre);
            globales.push(Global {
                dir: g.dir as u32,
                campo: Campo {
                    ruta: nombre.clone(),
                    off: 0,
                    bit: 0,
                    bits: 0,
                    base: g.base,
                    sub: g.sub,
                    d1: if g.cuenta > 1 || g.d2 > 0 {
                        g.cuenta as u32
                    } else {
                        0
                    },
                    d2: g.d2 as u32,
                    tam: g.tam as u32,
                    alias: false,
                },
                nombre,
            });
        }
    }
    let mut funciones = Vec::new();
    let mut por_dir = HashMap::new();
    unsafe {
        let us = std::slice::from_raw_parts(nat_unidades.as_ptr(), nat_num_unidades as usize);
        for u in us {
            let mut p = u.fns;
            while !(*p).nombre.is_null() {
                let f = &*p;
                por_dir.insert(f.f as u32, funciones.len());
                funciones.push(Funcion {
                    nombre: cad(f.nombre),
                    dir: f.f as u32,
                    donde: cad(f.donde),
                    firma: cad(f.firma),
                });
                p = p.add(1);
            }
        }
    }
    // Las del SDK que da el arnés (o interpreta), por la tabla de direcciones de MIPS.
    for f in crate::tabla::funciones() {
        let d = f.nat as u32;
        if let std::collections::hash_map::Entry::Vacant(e) = por_dir.entry(d) {
            e.insert(funciones.len());
            funciones.push(Funcion {
                nombre: f.nombre().to_string(),
                dir: d,
                donde: format!("SDK 0x{:08X}", f.mips),
                firma: String::new(),
            });
        }
    }
    let mut clases_ctl = HashMap::new();
    unsafe {
        let mut p = nat_clases_ctl.as_ptr();
        while !(*p).is_null() {
            let (pre, n) = (cad(*p), cad(*p.add(1)));
            if let Some(&i) = por_nombre.get(&n) {
                clases_ctl.insert(pre, i);
            }
            p = p.add(2);
        }
    }
    let simbolos = unsafe {
        std::slice::from_raw_parts(nat_simbolos.as_ptr(), nat_num_simbolos as usize)
            .iter()
            .map(|s| (s.dir, cad(s.nombre)))
            .collect()
    };
    Catalogo {
        simbolos,
        tipos,
        por_nombre,
        globales,
        funciones,
        por_dir,
        clases_ctl,
    }
}

impl Catalogo {
    pub fn tipo(&self, nombre: &str) -> usize {
        *self
            .por_nombre
            .get(nombre)
            .unwrap_or_else(|| panic!("la estructura {nombre} no está en las tablas generadas"))
    }

    /// La estructura, si el programa la tiene (la shell no tiene `ObjDef` ni `RenderObj`).
    pub fn tipo_si(&self, nombre: &str) -> Option<usize> {
        self.por_nombre.get(nombre).copied()
    }

    /// Desplazamiento de un campo por su nombre (`Obj`, `pos.x`).
    pub fn campo(&self, tipo: &str, ruta: &str) -> u32 {
        let t = &self.tipos[self.tipo(tipo)];
        t.campos
            .iter()
            .find(|c| c.ruta == ruta)
            .unwrap_or_else(|| panic!("{tipo}.{ruta} no está en las tablas generadas"))
            .off
    }

    /// Si el programa tiene objetos (`Obj` y `g_pObjectList`, en LEVEL y LEVEL2P; la shell no los tiene).
    pub fn tiene_obj(&self) -> bool {
        self.por_nombre.contains_key("Obj") && self.global("g_pObjectList").is_some()
    }

    pub fn global(&self, nombre: &str) -> Option<&Global> {
        self.globales.iter().find(|g| g.nombre == nombre)
    }

    /// El dato con nombre del decomp que contiene `dir` (hasta 64 KB detrás de su principio): `nombre+0xOFF`.
    pub fn simbolo(&self, dir: u32) -> Option<String> {
        let i = self.simbolos.partition_point(|s| s.0 <= dir);
        let (d, n) = self.simbolos.get(i.checked_sub(1)?)?;
        let off = dir - d;
        (off < 0x10000).then(|| {
            if off == 0 {
                n.clone()
            } else {
                format!("{n}+0x{off:X}")
            }
        })
    }

    /// Fin de los datos del juego cargados (el .bss de LEVEL): de ahí para arriba es el montón.
    pub fn fin_datos(&self) -> u32 {
        0x800D_17E8
    }

    /// El nombre de la función de una dirección x86.
    pub fn funcion(&self, dir: u32) -> Option<&Funcion> {
        self.por_dir.get(&dir).map(|&i| &self.funciones[i])
    }

    /// El campo hoja que cubre el byte `off` de la estructura `t`, con su nombre completo (`chan[1].frame`).
    pub fn nombrar(&self, t: usize, off: u32) -> Option<(String, &Campo, u32)> {
        let tipo = &self.tipos[t];
        for c in &tipo.campos {
            if c.alias {
                continue;
            }
            let total = c.tam * c.cuenta();
            if off >= c.off && off < c.off + total.max(1) {
                let i = (off - c.off).checked_div(c.tam).unwrap_or(0);
                let nombre = c.nombre(i);
                if c.base == REG && c.sub >= 0 {
                    let dentro = off - c.off - i * c.tam;
                    return match self.nombrar(c.sub as usize, dentro) {
                        Some((n, cc, o)) => {
                            Some((format!("{nombre}.{n}"), cc, c.off + i * c.tam + o))
                        }
                        None => Some((nombre, c, c.off + i * c.tam)),
                    };
                }
                return Some((nombre, c, c.off + i * c.tam));
            }
        }
        None
    }
}

/// Lee el valor de un campo escalar en `dir` (dirección del elemento) como entero de 64 bits.
pub fn leer_entero(base: i32, dir: u32, bit: u32, bits: u32) -> i64 {
    let n = if bits > 0 {
        (bit + bits).div_ceil(8)
    } else {
        tam_base(base)
    };
    let mut b = [0u8; 8];
    for (k, x) in b.iter_mut().enumerate().take(n as usize) {
        *x = mem::r8(dir + k as u32);
    }
    decodificar(base, b, bit, bits)
}

fn tam_base(base: i32) -> u32 {
    match base {
        S8 | U8 => 1,
        S16 | U16 => 2,
        S64 | U64 | F64 => 8,
        _ => 4,
    }
}

/// El valor de un campo escalar a partir de sus bytes (little endian).
pub fn decodificar(base: i32, b: [u8; 8], bit: u32, bits: u32) -> i64 {
    let crudo = u64::from_le_bytes(b);
    if bits > 0 {
        let x = (crudo >> bit) & ((1u64 << bits) - 1);
        return match base {
            S8 | S16 | S32 | S64 if (x >> (bits - 1)) & 1 == 1 => {
                (x | !((1u64 << bits) - 1)) as i64
            }
            _ => x as i64,
        };
    }
    match base {
        S8 => crudo as u8 as i8 as i64,
        U8 => crudo as u8 as i64,
        S16 => crudo as u16 as i16 as i64,
        U16 => crudo as u16 as i64,
        S32 => crudo as u32 as i32 as i64,
        U32 | PTR | FNPTR | F32 => crudo as u32 as i64,
        S64 | U64 | F64 => crudo as i64,
        _ => 0,
    }
}

fn formatear(base: i32, v: i64, fmt_ptr: &dyn Fn(u32) -> String) -> String {
    match base {
        PTR | FNPTR => fmt_ptr(v as u32),
        F32 => format!("{}", f32::from_bits(v as u32)),
        F64 => format!("{}", f64::from_bits(v as u64)),
        U64 => format!("{}", v as u64),
        _ => format!("{v}"),
    }
}

/// El texto de un valor: enteros en decimal, coma flotante como número, punteros con `fmt_ptr`.
pub fn texto(base: i32, dir: u32, bit: u32, bits: u32, fmt_ptr: &dyn Fn(u32) -> String) -> String {
    formatear(base, leer_entero(base, dir, bit, bits), fmt_ptr)
}

/// Lo mismo desde los bytes guardados (la foto de antes de una llamada).
pub fn texto_de_bytes(
    base: i32,
    b: [u8; 8],
    bit: u32,
    bits: u32,
    fmt_ptr: &dyn Fn(u32) -> String,
) -> String {
    formatear(base, decodificar(base, b, bit, bits), fmt_ptr)
}

/// Bytes que ocupa un campo escalar (lo que se compara para ver si cambió).
pub fn bytes_de(c: &Campo) -> u32 {
    if c.bits > 0 {
        (c.bit + c.bits).div_ceil(8)
    } else {
        c.tam
    }
}
