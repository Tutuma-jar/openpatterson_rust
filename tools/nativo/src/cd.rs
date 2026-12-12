//! libds sobre el lector propio del disco (`disco.rs`).
//!
//! DsRead copia los sectores al momento y deja su fin pendiente; el callback de lectura (el que esté puesto cuando
//! llega, como la interrupción de verdad) se llama con DslComplete (2) en el primer punto en que el programa mira si
//! la lectura acabó (`nat_cd_sondea`, parches/cd_espera.txt), en DsReadSync o en el VSync siguiente. Los flujos de
//! XA y de vídeo no se usan en LEVEL salvo la música, que va por DsRead.

#![allow(clippy::too_many_arguments)]

use crate::disco::Disco;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub static DISCO: OnceLock<Disco> = OnceLock::new();

static CB_LECTURA: AtomicU32 = AtomicU32::new(0);
static CB_DATOS: AtomicU32 = AtomicU32::new(0);
static CB_LISTO: AtomicU32 = AtomicU32::new(0);
static CB_SYNC: AtomicU32 = AtomicU32::new(0);
static PENDIENTES: AtomicU32 = AtomicU32::new(0);
static ENTREGANDO: AtomicBool = AtomicBool::new(false);
static RESULTADO: Mutex<[u8; 8]> = Mutex::new([0; 8]);
pub static LECTURAS: AtomicU32 = AtomicU32::new(0);
pub static SECTORES: AtomicU32 = AtomicU32::new(0);

type Callback = unsafe extern "C" fn(u32, u32);

/// Llama a los callbacks de lectura pendientes (la interrupción del CD), uno por lectura.
pub fn entregar() {
    if ENTREGANDO.swap(true, Ordering::SeqCst) {
        return;
    }
    // Solo las lecturas ya lanzadas: las que pidan los callbacks esperan a la próxima vez.
    let n = PENDIENTES.swap(0, Ordering::SeqCst);
    for _ in 0..n {
        let cb = crate::tabla::a_nativo(CB_LECTURA.load(Ordering::SeqCst));
        if cb != 0 {
            let p = RESULTADO.lock().unwrap().as_mut_ptr() as u32;
            let f: Callback = unsafe { std::mem::transmute(cb as usize) };
            unsafe { f(2, p) };
        }
    }
    ENTREGANDO.store(false, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
pub extern "C" fn nat_cd_sondea(p: u32) -> u32 {
    entregar();
    p
}

#[unsafe(no_mangle)]
pub extern "C" fn DsInit() -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn DsClose() {}

#[unsafe(no_mangle)]
pub extern "C" fn DsReset() -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn DsFlush() {}

#[unsafe(no_mangle)]
pub extern "C" fn CdReadCallback(_f: u32) -> u32 {
    0
}

/// DsIntToPos: sector lógico a posición MSF en BCD.
#[unsafe(no_mangle)]
pub extern "C" fn DsIntToPos(i: u32, p: u32) -> u32 {
    let m = crate::disco::a_msf(i);
    unsafe {
        let q = p as usize as *mut u8;
        for (k, v) in m.iter().enumerate() {
            *q.add(k) = *v;
        }
        *q.add(3) = 0;
    }
    p
}

#[unsafe(no_mangle)]
pub extern "C" fn DsPosToInt(p: u32) -> u32 {
    let q = p as usize as *const u8;
    unsafe { crate::disco::de_msf([*q, *q.add(1), *q.add(2)]) }
}

/// DsRead(pos, sectores, búfer, modo): lee los sectores de datos (2048 bytes) y deja pendiente su fin.
#[unsafe(no_mangle)]
pub extern "C" fn DsRead(pos: u32, n: u32, buf: u32, _modo: u32) -> u32 {
    let lba = DsPosToInt(pos);
    let disco = DISCO.get().expect("disco sin abrir");
    let mut s = [0u8; 2048];
    for k in 0..n {
        disco.sector(lba + k, &mut s);
        unsafe {
            std::ptr::copy_nonoverlapping(s.as_ptr(), (buf + k * 2048) as usize as *mut u8, 2048)
        };
    }
    LECTURAS.fetch_add(1, Ordering::SeqCst);
    SECTORES.fetch_add(n, Ordering::SeqCst);
    PENDIENTES.fetch_add(1, Ordering::SeqCst);
    1
}

/// DsReadSync: entrega lo pendiente y dice que no queda nada (0, DslComplete por `result`).
#[unsafe(no_mangle)]
pub extern "C" fn DsReadSync(result: u32) -> u32 {
    entregar();
    if result != 0 {
        unsafe { *(result as usize as *mut u8) = 2 };
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn DsReadCallback(f: u32) -> u32 {
    CB_LECTURA.swap(f, Ordering::SeqCst)
}

#[unsafe(no_mangle)]
pub extern "C" fn DsDataCallback(f: u32) -> u32 {
    CB_DATOS.swap(f, Ordering::SeqCst)
}

#[unsafe(no_mangle)]
pub extern "C" fn DsReadyCallback(f: u32) -> u32 {
    CB_LISTO.swap(f, Ordering::SeqCst)
}

#[unsafe(no_mangle)]
pub extern "C" fn DsSyncCallback(f: u32) -> u32 {
    CB_SYNC.swap(f, Ordering::SeqCst)
}
