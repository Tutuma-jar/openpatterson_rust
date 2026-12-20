//! Lo del SDK que solo pide la shell (SHELL.BIN): libsnd (los `Ss*`), lo que le falta de libspu, el streaming de
//! libcd y libds (los `St*`, `DsControl`, `DsRead2`, `DsMix`), el MDEC de libpress (los `DecDCT*`) y libmcrd (los
//! `MemCard*`). Son hardware, así que no se interpretan: el arnés da un modelo declarado, el mismo en cada corrida.
//!
//! Modelo (declarado, FORMATO.md «La shell»):
//! - Sonido: libsnd no suena. Las órdenes que tocan voces van al modelo de `spu.rs` (`SpuSetKeyOnWithAttr` enciende
//!   la voz con su dirección, tono y volumen); `SsVabOpenHead` da los números de VAB del 0 al 15 en orden, y
//!   `SsVabTransBody` copia el cuerpo (las ondas) a la RAM de sonido al momento, tras el último VAB abierto, desde
//!   0x1010: así cada voz acaba cuando su onda llega al final, como en la consola.
//! - Vídeo: el nativo no decodifica STR. La lectura arranca (`DsControl` y `DsRead2` aceptan) y el anillo da un solo
//!   fotograma, con cabecera a cero: su `frameCount` (0) es menor que el que espera `Movie_NextFrame` (1), así que el
//!   vídeo acaba ahí por su camino normal (`g_Movie.done`, `Movie_Play` devuelve 1), como al llegar al último
//!   fotograma. `DecDCTvlc` no decodifica nada. (Primero se probó que la lectura no arrancase, `Movie_Play` = 3: ese
//!   camino, que en la consola no se da con el disco bien, deja la shell con imágenes rotas tras el vídeo de demo.)
//! - Tarjeta de memoria: no hay tarjeta en ningún puerto. Toda orden acaba con `McErrCardNotExist`.

#![allow(clippy::too_many_arguments)]

use std::sync::Mutex;

/// La orden de libmcrd en curso (`McFunc*`), que da `MemCardSync` al acabar.
static TARJETA: Mutex<Option<u32>> = Mutex::new(None);
/// VAB abiertos (bit por número).
static VABS: Mutex<u32> = Mutex::new(0);
/// De cada VAB abierto, su cabecera (`SsVabOpenHead`) y dónde está su cuerpo en la RAM de sonido y cuánto ocupa.
static CUERPOS: Mutex<[(u32, u32, u32); 16]> = Mutex::new([(0, 0, 0); 16]);

const MC_FUNC_ACCEPT: u32 = 2;
const MC_FUNC_READ_FILE: u32 = 3;
const MC_FUNC_WRITE_FILE: u32 = 4;
const MC_ERR_CARD_NOT_EXIST: u32 = 1;

/// El único fotograma del anillo: StHEADER (32 bytes) a cero y sitio para los datos.
static mut FOTOGRAMA: [u32; 64] = [0; 64];

fn orden(nombre: &str, args: &[u32]) {
    crate::spu::orden_externa(nombre, args);
}

// libmcrd.

#[unsafe(no_mangle)]
pub extern "C" fn MemCardInit(_v: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardEnd() {}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardStart() {}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardStop() {}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardClose() {}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardCallback(_f: u32) -> u32 {
    0
}

fn empieza(f: u32) -> u32 {
    *TARJETA.lock().unwrap() = Some(f);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn MemCardAccept(_canal: u32) -> u32 {
    empieza(MC_FUNC_ACCEPT)
}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardReadFile(_c: u32, _n: u32, _b: u32, _o: u32, _t: u32) -> u32 {
    empieza(MC_FUNC_READ_FILE)
}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardWriteFile(_c: u32, _n: u32, _b: u32, _o: u32, _t: u32) -> u32 {
    empieza(MC_FUNC_WRITE_FILE)
}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardFormat(_c: u32) -> u32 {
    MC_ERR_CARD_NOT_EXIST
}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardCreateFile(_c: u32, _n: u32, _b: u32) -> u32 {
    MC_ERR_CARD_NOT_EXIST
}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardDeleteFile(_c: u32, _n: u32) -> u32 {
    MC_ERR_CARD_NOT_EXIST
}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardGetDirentry(_c: u32, _e: u32, _d: u32, cuenta: u32, _o: u32, _m: u32) -> u32 {
    if cuenta != 0 {
        unsafe { *(cuenta as usize as *mut u32) = 0 };
    }
    MC_ERR_CARD_NOT_EXIST
}

/// `MemCardSync(modo, *cmd, *result)`: 1 y el resultado si había una orden; -1 si no había ninguna.
#[unsafe(no_mangle)]
pub extern "C" fn MemCardSync(_modo: u32, cmd: u32, res: u32) -> u32 {
    match TARJETA.lock().unwrap().take() {
        Some(f) => {
            unsafe {
                if cmd != 0 {
                    *(cmd as usize as *mut u32) = f;
                }
                if res != 0 {
                    *(res as usize as *mut u32) = MC_ERR_CARD_NOT_EXIST;
                }
            }
            1
        }
        None => u32::MAX,
    }
}

// libcd/libds: streaming.

#[unsafe(no_mangle)]
pub extern "C" fn DsControl(_com: u32, _p: u32, _r: u32) -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn DsControlB(_com: u32, _p: u32, _r: u32) -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn DsRead2(_p: u32, _m: u32) -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn DsMix(v: u32) -> u32 {
    let b = if v != 0 {
        unsafe { *(v as usize as *const u32) }
    } else {
        0
    };
    orden("DsMix", &[b]);
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn StSetRing(_b: u32, _n: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn StUnSetRing() {}
#[unsafe(no_mangle)]
pub extern "C" fn StSetStream(_m: u32, _a: u32, _b: u32, _f: u32, _g: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn StFreeRing(_p: u32) -> u32 {
    0
}
/// `StGetNext(&datos, &cabecera)`: siempre el mismo fotograma, con la cabecera a cero (ver arriba).
#[unsafe(no_mangle)]
pub extern "C" fn StGetNext(a: u32, h: u32) -> u32 {
    #[allow(static_mut_refs)]
    let f = unsafe { FOTOGRAMA.as_mut_ptr() as u32 };
    unsafe {
        std::ptr::write_bytes(f as usize as *mut u8, 0, 256);
        if a != 0 {
            *(a as usize as *mut u32) = f + 32;
        }
        if h != 0 {
            *(h as usize as *mut u32) = f;
        }
    }
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn StCdInterrupt() {}

// libpress: MDEC.

#[unsafe(no_mangle)]
pub extern "C" fn DecDCTReset(_m: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn DecDCTin(_b: u32, _m: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn DecDCTout(_b: u32, _n: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn DecDCToutCallback(_f: u32) -> u32 {
    0
}
/// No decodifica (no hay datos de vídeo): 0, «acabado».
#[unsafe(no_mangle)]
pub extern "C" fn DecDCTvlc(_b: u32, _s: u32) -> u32 {
    0
}

// libspu.

#[unsafe(no_mangle)]
pub extern "C" fn SpuInit() {
    crate::spu::SpuInitHot();
}

/// SpuWrite0: borra `tam` bytes de la RAM de sonido desde la dirección de transferencia.
#[unsafe(no_mangle)]
pub extern "C" fn SpuWrite0(tam: u32) -> u32 {
    let ceros = vec![0u8; tam as usize];
    crate::spu::escribe_ram(&ceros);
    tam
}

fn attr(p: u32, off: usize) -> u32 {
    unsafe { *((p as usize + off) as *const u32) }
}
fn attr16(p: u32, off: usize) -> u16 {
    unsafe { *((p as usize + off) as *const u16) }
}

/// SpuSetKeyOnWithAttr (SpuVoiceAttr de PSY-Q: voice +0, volume +8, pitch +20, addr +28, loop_addr +32): cada voz
/// de `voice` toma dirección, tono y volumen y se enciende.
#[unsafe(no_mangle)]
pub extern "C" fn SpuSetKeyOnWithAttr(p: u32) {
    let voces = attr(p, 0);
    for v in 0..24 {
        if voces & (1 << v) != 0 {
            crate::spu::SpuSetVoiceStartAddr(v, attr(p, 28));
            crate::spu::SpuSetVoicePitch(v, attr16(p, 20) as u32);
            crate::spu::SpuSetVoiceVolume(v, attr16(p, 8) as u32, attr16(p, 10) as u32);
        }
    }
    crate::spu::SpuSetKey(1, voces);
}

/// SpuGetVoiceAttr: tono, dirección y volumen de la primera voz de `voice` (el resto a cero).
#[unsafe(no_mangle)]
pub extern "C" fn SpuGetVoiceAttr(p: u32) {
    let voces = attr(p, 0);
    let v = voces.trailing_zeros().min(23);
    let (tono, dir, vol) = crate::spu::voz(v);
    unsafe {
        let b = p as usize as *mut u8;
        std::ptr::write_bytes(b.add(4), 0, 60);
        *(b.add(8) as *mut i16) = vol.0;
        *(b.add(10) as *mut i16) = vol.1;
        *(b.add(20) as *mut u16) = tono as u16;
        *(b.add(28) as *mut u32) = dir;
    }
}

// libsnd.

#[unsafe(no_mangle)]
pub extern "C" fn SsEnd() {}
#[unsafe(no_mangle)]
pub extern "C" fn SsStart2() {}
#[unsafe(no_mangle)]
pub extern "C" fn SsSetTickMode(_m: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn SsSetMono() {
    orden("SsSetMono", &[]);
}
#[unsafe(no_mangle)]
pub extern "C" fn SsSetStereo() {
    orden("SsSetStereo", &[]);
}
#[unsafe(no_mangle)]
pub extern "C" fn SsSetMVol(l: u32, r: u32) {
    orden("SsSetMVol", &[l & 0xFFFF, r & 0xFFFF]);
}
#[unsafe(no_mangle)]
pub extern "C" fn SsSetMute(m: u32) {
    orden("SsSetMute", &[m]);
}
#[unsafe(no_mangle)]
pub extern "C" fn SsSetSerialAttr(s: u32, a: u32, m: u32) {
    orden("SsSetSerialAttr", &[s & 0xFF, a & 0xFF, m & 0xFF]);
}
#[unsafe(no_mangle)]
pub extern "C" fn SsSetSerialVol(s: u32, l: u32, r: u32) {
    orden("SsSetSerialVol", &[s & 0xFF, l & 0xFFFF, r & 0xFFFF]);
}
/// SsGetSerialVol: el volumen del CD por defecto de libsnd (0x7F, 0x7F) si nadie lo cambió.
#[unsafe(no_mangle)]
pub extern "C" fn SsGetSerialVol(_s: u32, p: u32) {
    if p != 0 {
        unsafe {
            *(p as usize as *mut i16) = 0x7F;
            *((p as usize + 2) as *mut i16) = 0x7F;
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn SsUtReverbOn() {
    orden("SsUtReverbOn", &[]);
}
#[unsafe(no_mangle)]
pub extern "C" fn SsUtReverbOff() {
    orden("SsUtReverbOff", &[]);
}
#[unsafe(no_mangle)]
pub extern "C" fn SsUtSetReverbType(t: u32) -> u32 {
    orden("SsUtSetReverbType", &[t & 0xFFFF]);
    t
}
#[unsafe(no_mangle)]
pub extern "C" fn SsUtSetReverbDepth(l: u32, r: u32) {
    orden("SsUtSetReverbDepth", &[l & 0xFFFF, r & 0xFFFF]);
}
#[unsafe(no_mangle)]
pub extern "C" fn SsUtSetVVol(v: u32, l: u32, r: u32) -> u32 {
    let v = v & 0xFFFF;
    if v < 24 {
        crate::spu::SpuSetVoiceVolume(v, l & 0xFFFF, r & 0xFFFF);
    }
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn SsVabOpenHead(h: u32, pedido: u32) -> u32 {
    let mut g = VABS.lock().unwrap();
    let pedido = pedido as i16;
    let n = if (0..16).contains(&pedido) && *g & (1 << pedido) == 0 {
        pedido as u32
    } else {
        match (0..16).find(|i| *g & (1 << i) == 0) {
            Some(i) => i,
            None => return u32::MAX,
        }
    };
    *g |= 1 << n;
    // El cuerpo va tras el último de los VAB abiertos; su tamaño, la suma de la tabla de ondas de la cabecera
    // (`vs` ondas en unidades de 8 bytes, tras los 128 programas y los `ps` × 16 tonos).
    let mut c = CUERPOS.lock().unwrap();
    let dir = (0..16)
        .filter(|&i| i != n as usize && *g & (1 << i) != 0)
        .map(|i| c[i].1 + c[i].2)
        .max()
        .unwrap_or(0x1010);
    let ps = crate::mem::r16(h + 0x12) as u32;
    let vs = crate::mem::r16(h + 0x16) as u32;
    let tabla = h + 0x820 + ps * 0x200;
    let tam: u32 = (1..=vs.min(255))
        .map(|i| crate::mem::r16(tabla + 2 * i) as u32 * 8)
        .sum();
    c[n as usize] = (h, (dir + 15) & !15, tam);
    orden("SsVabOpenHead", &[n]);
    n
}
/// Copia el cuerpo del VAB `vab` a la RAM de sonido, en su sitio (`SsUtGetVBaddrInSB`).
#[unsafe(no_mangle)]
pub extern "C" fn SsVabTransBody(b: u32, vab: u32) -> u32 {
    let (_, dir, tam) = CUERPOS.lock().unwrap()[(vab & 0xF) as usize];
    crate::spu::escribe_cuerpo(dir, b, tam);
    vab & 0xFFFF
}
#[unsafe(no_mangle)]
pub extern "C" fn SsVabTransCompleted(_m: u32) -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn SsVabClose(vab: u32) {
    let v = vab & 0xF;
    *VABS.lock().unwrap() &= !(1 << v);
    orden("SsVabClose", &[v]);
}
/// Dirección en la RAM de sonido del cuerpo de un VAB (`SsVabOpenHead`).
#[unsafe(no_mangle)]
pub extern "C" fn SsUtGetVBaddrInSB(vab: u32) -> u32 {
    CUERPOS.lock().unwrap()[(vab & 0xF) as usize].1
}
