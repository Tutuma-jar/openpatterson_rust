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
//! - Tarjeta de memoria (desde F13): una puesta en el puerto 0, con formato y vacía al empezar, en la memoria del
//!   arnés; en el 0x10, ninguna. Cada orden acaba al momento: el `MemCardSync` siguiente ya da su resultado. No se da
//!   el `McErrNewCard` de la primera vez ni ningún fallo que no se pida: `--tarjeta-falla N,M…` hace fallar con
//!   `McErrCardInvalid` esas transferencias enteras (desde 1, contando juntas las lecturas y las escrituras de un
//!   bloque; las cabeceras no cuentan).

#![allow(clippy::too_many_arguments)]

use std::sync::Mutex;

/// Un archivo de la tarjeta: su nombre (0x14 bytes, con el cero) y sus datos.
struct Archivo {
    nombre: Vec<u8>,
    datos: Vec<u8>,
}

/// La tarjeta del puerto 0.
struct Tarjeta {
    /// La orden en curso (`McFunc*`) y su resultado (`McErr*`), que da `MemCardSync`.
    orden: Option<(u32, u32)>,
    /// Los archivos, cada uno en su primer bloque.
    bloques: [Option<Archivo>; 15],
    /// Las transferencias enteras que van y las que fallan.
    transferencias: u32,
    fallan: Vec<u32>,
}

static TARJETA: Mutex<Tarjeta> = Mutex::new(Tarjeta {
    orden: None,
    bloques: [const { None }; 15],
    transferencias: 0,
    fallan: Vec::new(),
});

/// `--tarjeta-falla`: las transferencias enteras que fallan.
pub fn tarjeta_falla(v: Vec<u32>) {
    TARJETA.lock().unwrap().fallan = v;
}
/// VAB abiertos (bit por número).
static VABS: Mutex<u32> = Mutex::new(0);
/// De cada VAB abierto, su cabecera (`SsVabOpenHead`) y dónde está su cuerpo en la RAM de sonido y cuánto ocupa.
static CUERPOS: Mutex<[(u32, u32, u32); 16]> = Mutex::new([(0, 0, 0); 16]);

const MC_FUNC_ACCEPT: u32 = 2;
const MC_FUNC_READ_FILE: u32 = 3;
const MC_FUNC_WRITE_FILE: u32 = 4;
// `McErr*` (shell.h).
const MC_ERR_NONE: u32 = 0;
const MC_ERR_CARD_NOT_EXIST: u32 = 1;
const MC_ERR_CARD_INVALID: u32 = 2;
const MC_ERR_FILE_NOT_EXIST: u32 = 5;
const MC_ERR_ALREADY_EXIST: u32 = 6;
const MC_ERR_BLOCK_FULL: u32 = 7;
/// Los bytes de un bloque.
const BLOQUE: u32 = 0x2000;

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

/// Deja la orden `f` acabada con `r`; 1, «arrancada».
fn acaba(t: &mut Tarjeta, f: u32, r: u32) -> u32 {
    t.orden = Some((f, r));
    1
}

/// El nombre de archivo que hay en `n` (hasta 0x14 bytes con el cero).
fn nombre_de(n: u32) -> Vec<u8> {
    (0..0x14)
        .map(|i| unsafe { *((n + i) as usize as *const u8) })
        .take_while(|&c| c != 0)
        .collect()
}

impl Tarjeta {
    fn archivo(&mut self, n: u32) -> Option<&mut Archivo> {
        let n = nombre_de(n);
        self.bloques.iter_mut().flatten().find(|a| a.nombre == n)
    }

    /// Si falla la transferencia de `tam` bytes que empieza.
    fn falla(&mut self, tam: u32) -> bool {
        if tam < BLOQUE {
            return false;
        }
        self.transferencias += 1;
        self.fallan.contains(&self.transferencias)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn MemCardAccept(canal: u32) -> u32 {
    let r = if canal == 0 { MC_ERR_NONE } else { MC_ERR_CARD_NOT_EXIST };
    acaba(&mut TARJETA.lock().unwrap(), MC_FUNC_ACCEPT, r)
}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardReadFile(_c: u32, n: u32, b: u32, o: u32, tam: u32) -> u32 {
    let mut t = TARJETA.lock().unwrap();
    let r = if t.falla(tam) {
        MC_ERR_CARD_INVALID
    } else {
        match t.archivo(n) {
            Some(a) => {
                let d = &a.datos[o as usize..(o + tam) as usize];
                unsafe { std::ptr::copy_nonoverlapping(d.as_ptr(), b as usize as *mut u8, d.len()) };
                MC_ERR_NONE
            }
            None => MC_ERR_FILE_NOT_EXIST,
        }
    };
    acaba(&mut t, MC_FUNC_READ_FILE, r)
}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardWriteFile(_c: u32, n: u32, b: u32, o: u32, tam: u32) -> u32 {
    let mut t = TARJETA.lock().unwrap();
    let r = if t.falla(tam) {
        MC_ERR_CARD_INVALID
    } else {
        match t.archivo(n) {
            Some(a) => {
                let d = &mut a.datos[o as usize..(o + tam) as usize];
                unsafe { std::ptr::copy_nonoverlapping(b as usize as *const u8, d.as_mut_ptr(), d.len()) };
                MC_ERR_NONE
            }
            None => MC_ERR_FILE_NOT_EXIST,
        }
    };
    acaba(&mut t, MC_FUNC_WRITE_FILE, r)
}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardFormat(_c: u32) -> u32 {
    TARJETA.lock().unwrap().bloques = [const { None }; 15];
    MC_ERR_NONE
}
/// `MemCardCreateFile(canal, nombre, bloques)`: en el primer bloque libre (el juego los pide de uno en uno).
#[unsafe(no_mangle)]
pub extern "C" fn MemCardCreateFile(_c: u32, n: u32, bloques: u32) -> u32 {
    assert_eq!(bloques, 1, "MemCardCreateFile de {bloques} bloques");
    let mut t = TARJETA.lock().unwrap();
    if t.archivo(n).is_some() {
        return MC_ERR_ALREADY_EXIST;
    }
    match t.bloques.iter_mut().find(|b| b.is_none()) {
        Some(b) => {
            *b = Some(Archivo {
                nombre: nombre_de(n),
                datos: vec![0; BLOQUE as usize],
            });
            MC_ERR_NONE
        }
        None => MC_ERR_BLOCK_FULL,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn MemCardDeleteFile(_c: u32, n: u32) -> u32 {
    let mut t = TARJETA.lock().unwrap();
    let n = nombre_de(n);
    match t.bloques.iter_mut().find(|b| b.as_ref().is_some_and(|a| a.nombre == n)) {
        Some(b) => {
            *b = None;
            MC_ERR_NONE
        }
        None => MC_ERR_FILE_NOT_EXIST,
    }
}
/// `MemCardGetDirentry(canal, patrón, DIRENTRY[], *cuenta, desde, máximo)`: los archivos por el orden de sus bloques
/// (el juego los pide todos). `DIRENTRY`: el nombre (0x14 bytes), `attr`, `size` y doce bytes más (0x28).
#[unsafe(no_mangle)]
pub extern "C" fn MemCardGetDirentry(_c: u32, _e: u32, d: u32, cuenta: u32, o: u32, max: u32) -> u32 {
    let t = TARJETA.lock().unwrap();
    let mut n = 0;
    for a in t.bloques.iter().flatten().skip(o as usize).take(max as usize) {
        let mut e = [0u8; 0x28];
        e[..a.nombre.len()].copy_from_slice(&a.nombre);
        e[0x14..0x18].copy_from_slice(&0x50u32.to_le_bytes());
        e[0x18..0x1C].copy_from_slice(&(a.datos.len() as u32).to_le_bytes());
        unsafe { std::ptr::copy_nonoverlapping(e.as_ptr(), (d + n * 0x28) as usize as *mut u8, 0x28) };
        n += 1;
    }
    unsafe { *(cuenta as usize as *mut u32) = n };
    MC_ERR_NONE
}

/// `MemCardSync(modo, *cmd, *result)`: 1 y el resultado si había una orden; -1 si no había ninguna.
#[unsafe(no_mangle)]
pub extern "C" fn MemCardSync(_modo: u32, cmd: u32, res: u32) -> u32 {
    match TARJETA.lock().unwrap().orden.take() {
        Some((f, r)) => {
            unsafe {
                if cmd != 0 {
                    *(cmd as usize as *mut u32) = f;
                }
                if res != 0 {
                    *(res as usize as *mut u32) = r;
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
