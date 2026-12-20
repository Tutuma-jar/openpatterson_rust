//! libspu/libsnd sin sonido: las órdenes se registran y se lleva el estado de las 24 voces.
//!
//! Modelo de duración (declarado): la RAM de sonido (512 KB) guarda lo que sube SpuWrite. Una voz encendida avanza
//! por sus bloques ADPCM (16 bytes, 28 muestras) a `tono / 0x1000 × 44100` muestras por segundo, con 59,94 VSync por
//! segundo; en cada bloque mira sus banderas: «inicio de bucle» guarda la dirección de vuelta, «fin» con «repetir»
//! vuelve a ella y «fin» sin «repetir» apaga la envolvente (SpuGetAllKeysStatus da «encendida sin envolvente»). El
//! apagado (key off) calla la voz al momento: no se modela la caída del ADSR. La IRQ salta cuando una voz lee el
//! bloque de su dirección, y el callback de fin de transferencia (modo DMA) llega en el VSync siguiente a SpuWrite.
//! Ambos callbacks se llaman al final del VSync.

#![allow(clippy::too_many_arguments)]

use crate::mem;
use std::sync::Mutex;

#[derive(Clone, Copy, Default)]
struct Voz {
    inicio: u32,
    bucle: u32,
    actual: u32,
    tono: u32,
    vol: (i16, i16),
    adsr: [u32; 8],
    llave: bool,
    envolvente: bool,
    acumulado: u64,
}

struct Spu {
    ram: Vec<u8>,
    voces: [Voz; 24],
    dir_transferencia: u32,
    modo_transferencia: u32,
    cb_transferencia: u32,
    transferencia_pendiente: bool,
    irq: bool,
    dir_irq: u32,
    cb_irq: u32,
    pub ordenes: u64,
    pub encendidos: u64,
    /// Órdenes del fotograma en curso, en texto (el volcado P, `ot.rs`, las saca al final del fotograma).
    pub bitacora: Vec<String>,
}

static SPU: Mutex<Option<Spu>> = Mutex::new(None);

pub fn iniciar() {
    *SPU.lock().unwrap() = Some(Spu {
        ram: vec![0; 512 * 1024],
        voces: [Voz::default(); 24],
        dir_transferencia: 0,
        modo_transferencia: 0,
        cb_transferencia: 0,
        transferencia_pendiente: false,
        irq: false,
        dir_irq: 0,
        cb_irq: 0,
        ordenes: 0,
        encendidos: 0,
        bitacora: Vec::new(),
    });
}

fn con<R>(f: impl FnOnce(&mut Spu) -> R) -> R {
    let mut g = SPU.lock().unwrap();
    let s = g.as_mut().expect("SPU sin iniciar");
    s.ordenes += 1;
    f(s)
}

const MUESTRAS_BLOQUE: u64 = 28;
/// Unidades del acumulador por bloque: 28 muestras × 0x1000 (tono 1.0) × 60000 (VSync de 1001/60000 s).
const POR_BLOQUE: u64 = MUESTRAS_BLOQUE * 0x1000 * 60000;

/// Un VSync: avanzan las voces; después se llaman los callbacks que tocan (IRQ y fin de transferencia).
pub fn vsync() {
    let (irq, transferencia) = {
        let mut g = SPU.lock().unwrap();
        let Some(s) = g.as_mut() else { return };
        let mut irq = false;
        for v in s.voces.iter_mut() {
            if !v.llave || !v.envolvente {
                continue;
            }
            v.acumulado += v.tono as u64 * 44100 * 1001;
            while v.acumulado >= POR_BLOQUE && v.envolvente {
                v.acumulado -= POR_BLOQUE;
                let a = (v.actual & 0x7FFF0) as usize;
                if s.irq && (s.dir_irq & !15) == a as u32 {
                    irq = true;
                }
                let banderas = s.ram[a + 1];
                if banderas & 4 != 0 {
                    v.bucle = a as u32;
                }
                if banderas & 1 != 0 {
                    if banderas & 2 != 0 {
                        v.actual = v.bucle;
                    } else {
                        v.envolvente = false;
                    }
                } else {
                    v.actual = (a as u32 + 16) & 0x7FFF0;
                }
            }
        }
        let irq = if irq && s.cb_irq != 0 { s.cb_irq } else { 0 };
        let t = if s.transferencia_pendiente && s.cb_transferencia != 0 {
            s.cb_transferencia
        } else {
            0
        };
        s.transferencia_pendiente = false;
        (irq, t)
    };
    for cb in [irq, transferencia] {
        if cb != 0 {
            let f: unsafe extern "C" fn() =
                unsafe { std::mem::transmute(crate::tabla::a_nativo(cb) as usize) };
            unsafe { f() };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn SsInit() {}

#[unsafe(no_mangle)]
pub extern "C" fn SsQuit() {}

#[unsafe(no_mangle)]
pub extern "C" fn SpuInitHot() {
    con(|_| ());
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetCommonCDMix(_m: u32) -> u32 {
    con(|_| 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetCommonCDVolume(_l: u32, _r: u32) {
    con(|_| ());
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetCommonMasterVolume(_l: u32, _r: u32) {
    con(|_| ());
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetKey(encender: u32, voces: u32) {
    let mut n = Vec::new();
    let mut p = Vec::new();
    con(|s| {
        for i in 0..24 {
            if voces & (1 << i) == 0 {
                continue;
            }
            let v = &mut s.voces[i];
            if encender != 0 {
                v.llave = true;
                v.envolvente = true;
                v.actual = v.inicio;
                v.acumulado = 0;
                s.encendidos += 1;
                n.push(format!(
                    "voz {i} on 0x{:05X} tono 0x{:04X}",
                    v.inicio, v.tono
                ));
                p.push((i, v.inicio, v.tono, v.vol));
            } else {
                v.llave = false;
                v.envolvente = false;
            }
        }
    });
    for l in n {
        crate::registro::apunta(&format!("spu: {l}"));
    }
    for (i, d, t, v) in p {
        crate::presentacion::spu(i, d, t, v);
    }
}

/// Estado de las voces (libspu): 0 apagada, 1 encendida, 3 encendida sin envolvente (acabó sin repetir).
#[unsafe(no_mangle)]
pub extern "C" fn SpuGetAllKeysStatus(estado: u32) {
    con(|s| {
        for (i, v) in s.voces.iter().enumerate() {
            let e = match (v.llave, v.envolvente) {
                (true, true) => 1,
                (true, false) => 3,
                (false, _) => 0,
            };
            unsafe { *((estado as usize + i) as *mut u8) = e };
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetVoicePitch(voz: u32, tono: u32) {
    con(|s| s.voces[(voz % 24) as usize].tono = tono & 0x3FFF);
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuGetVoicePitch(voz: u32, p: u32) {
    let t = con(|s| s.voces[(voz % 24) as usize].tono);
    unsafe { *(p as usize as *mut u16) = t as u16 };
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetVoiceVolume(voz: u32, l: u32, r: u32) {
    con(|s| s.voces[(voz % 24) as usize].vol = (l as i16, r as i16));
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuGetVoiceVolume(voz: u32, l: u32, r: u32) {
    let (vl, vr) = con(|s| s.voces[(voz % 24) as usize].vol);
    unsafe {
        *(l as usize as *mut i16) = vl;
        *(r as usize as *mut i16) = vr;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetVoiceStartAddr(voz: u32, dir: u32) -> u32 {
    con(|s| s.voces[(voz % 24) as usize].inicio = dir & 0x7FFF0);
    dir
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetVoiceLoopStartAddr(voz: u32, dir: u32) -> u32 {
    con(|s| s.voces[(voz % 24) as usize].bucle = dir & 0x7FFF0);
    dir
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetVoiceADSRAttr(
    voz: u32,
    ar: u32,
    dr: u32,
    sr: u32,
    rr: u32,
    sl: u32,
    arm: u32,
    srm: u32,
    rrm: u32,
) {
    con(|s| s.voces[(voz % 24) as usize].adsr = [ar, dr, sr, rr, sl, arm, srm, rrm]);
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetIRQ(on: u32) -> u32 {
    con(|s| s.irq = on != 0);
    on
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetIRQAddr(dir: u32) -> u32 {
    con(|s| s.dir_irq = dir & 0x7FFF8);
    dir
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetIRQCallback(f: u32) -> u32 {
    con(|s| std::mem::replace(&mut s.cb_irq, f))
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetTransferCallback(f: u32) -> u32 {
    con(|s| std::mem::replace(&mut s.cb_transferencia, f))
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetTransferMode(m: u32) -> u32 {
    con(|s| s.modo_transferencia = m);
    m
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuSetTransferStartAddr(dir: u32) -> u32 {
    con(|s| s.dir_transferencia = dir & 0x7FFF8);
    dir
}

/// SpuWrite: copia a la RAM de sonido desde la dirección de transferencia; en modo DMA (0) su fin llega en el VSync
/// siguiente.
#[unsafe(no_mangle)]
pub extern "C" fn SpuWrite(buf: u32, tam: u32) -> u32 {
    con(|s| {
        let d = s.dir_transferencia as usize;
        let n = (tam as usize).min(s.ram.len().saturating_sub(d));
        for k in 0..n {
            s.ram[d + k] = mem::r8(buf + k as u32);
        }
        if s.modo_transferencia == 0 {
            s.transferencia_pendiente = true;
        }
    });
    tam
}

#[unsafe(no_mangle)]
pub extern "C" fn SpuIsTransferCompleted(_esperar: u32) -> u32 {
    con(|_| 1)
}

/// Órdenes recibidas y voces encendidas (para el registro final).
pub fn cuentas() -> (u64, u64) {
    let g = SPU.lock().unwrap();
    g.as_ref().map_or((0, 0), |s| (s.ordenes, s.encendidos))
}

/// Una orden de sonido de fuera de libspu (libsnd, libds), para la bitácora.
pub fn orden_externa(nombre: &str, args: &[u32]) {
    con(|s| {
        let a: Vec<String> = args.iter().map(|x| format!("{x:X}")).collect();
        s.bitacora.push(format!("{nombre} {}", a.join(" ")).trim_end().to_string());
    });
}

/// Saca las órdenes apuntadas desde la última vez.
#[allow(dead_code)]
pub fn tomar_bitacora() -> Vec<String> {
    let mut g = SPU.lock().unwrap();
    g.as_mut().map_or(Vec::new(), |s| std::mem::take(&mut s.bitacora))
}

/// Escribe en la RAM de sonido desde la dirección de transferencia (SpuWrite0 de la shell).
pub fn escribe_ram(datos: &[u8]) {
    con(|s| {
        let d = s.dir_transferencia as usize;
        let n = datos.len().min(s.ram.len().saturating_sub(d));
        s.ram[d..d + n].copy_from_slice(&datos[..n]);
        s.bitacora.push(format!("SpuWrite0 {d:X} {:X}", datos.len()));
    });
}

/// Copia `tam` bytes de la memoria del juego en `buf` a la RAM de sonido en `dir` (`SsVabTransBody` de la shell).
pub fn escribe_cuerpo(dir: u32, buf: u32, tam: u32) {
    con(|s| {
        let d = (dir & 0x7FFF0) as usize;
        let n = (tam as usize).min(s.ram.len().saturating_sub(d));
        for k in 0..n {
            s.ram[d + k] = mem::r8(buf + k as u32);
        }
        s.bitacora.push(format!("SsVabTransBody {d:X} {tam:X}"));
    });
}

/// Tono, dirección de inicio y volumen de una voz.
pub fn voz(v: u32) -> (u32, u32, (i16, i16)) {
    con(|s| {
        let x = &s.voces[(v % 24) as usize];
        (x.tono, x.inicio, x.vol)
    })
}
