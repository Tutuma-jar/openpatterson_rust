//! libgpu sin pantalla: una VRAM de 1024×512 (LoadImage, MoveImage, ClearImage escriben en ella) y la tabla de
//! ordenación de cada DrawOTag recorrida y guardada (código y longitud de cada primitiva, y un resumen del fotograma).
//! Nada se rasteriza: el nativo compara lógica, no imagen.
//!
//! Las direcciones de la tabla de ordenación son de 24 bits (como en la consola): una que cabe en los 2 MB de RAM
//! es de la RAM (0x80000000 | dirección); si no, es memoria del x86 (los datos del C compilado, por debajo de 16 MB).

#![allow(clippy::too_many_arguments)]

use crate::mem;
use std::sync::Mutex;

pub struct Gpu {
    pub vram: Vec<u16>,
    /// Primitivas (código de la orden, palabras) del último DrawOTag.
    pub ultimo: Vec<(u8, u8)>,
    pub draw_otags: u64,
    pub primitivas: u64,
    pub sync_cb: u32,
    pub disp: [i16; 4],
    pub draw: [i16; 4],
    /// Desplazamiento y página del último PutDrawEnv (para el visor).
    pub ofs: (i32, i32),
    pub tpage: u32,
}

pub static GPU: Mutex<Option<Gpu>> = Mutex::new(None);

pub fn iniciar() {
    *GPU.lock().unwrap() = Some(Gpu {
        vram: vec![0; 1024 * 512],
        ultimo: Vec::new(),
        draw_otags: 0,
        primitivas: 0,
        sync_cb: 0,
        disp: [0; 4],
        draw: [0; 4],
        ofs: (0, 0),
        tpage: 0,
    });
}

fn con<R>(f: impl FnOnce(&mut Gpu) -> R) -> R {
    f(GPU.lock().unwrap().as_mut().expect("GPU sin iniciar"))
}

fn rect(p: u32) -> (i32, i32, i32, i32) {
    let h = |o| mem::r16(p + o) as i16 as i32;
    (h(0), h(2), h(4), h(6))
}

unsafe extern "system" {
    fn GetCurrentThreadStackLimits(bajo: *mut usize, alto: *mut usize);
}

/// Dirección de 24 bits de la tabla de ordenación a dirección del proceso. Lo que no cae en la RAM de la consola es
/// una primitiva en la pila: las locales de las funciones del juego (como los sprites de `Screen_ShowImage`, la pantalla
/// de fin de nivel), que en la consola están en la RAM y en el x86 en la pila del hilo, por encima de los 16 MB. La pila
/// (`/STACK` de 16 MB, `build/main.rs`) ocupa una sola ventana de 16 MB, y el byte alto sale de ella.
pub fn dir24(v: u32) -> u32 {
    let v = v & 0x00FF_FFFF;
    if v < mem::RAM_TAM {
        return mem::RAM | v;
    }
    let (mut bajo, mut alto) = (0usize, 0usize);
    // SAFETY: solo escribe los dos límites de la pila del hilo actual.
    unsafe { GetCurrentThreadStackLimits(&mut bajo, &mut alto) };
    let alto = alto as u32;
    let mut c = (alto & 0xFF00_0000) | v;
    if c >= alto {
        c = c.wrapping_sub(0x0100_0000);
    }
    if (c as usize) < bajo { v } else { c }
}

#[unsafe(no_mangle)]
pub extern "C" fn ResetGraph(_modo: u32) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn SetGraphDebug(_nivel: u32) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn SetDispMask(_m: u32) {}

#[unsafe(no_mangle)]
pub extern "C" fn DrawSync(_modo: u32) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn DrawSyncCallback(f: u32) -> u32 {
    con(|g| std::mem::replace(&mut g.sync_cb, f))
}

/// ClearOTag: cada entrada apunta a la siguiente y la última es el final (0xFFFFFF).
#[unsafe(no_mangle)]
pub extern "C" fn ClearOTag(ot: u32, n: u32) -> u32 {
    for i in 0..n {
        let v = if i + 1 == n {
            0x00FF_FFFF
        } else {
            (ot + 4 * (i + 1)) & 0x00FF_FFFF
        };
        mem::w32(ot + 4 * i, v);
    }
    ot
}

/// ClearOTagR: al revés (la DMA 6 la llena de la última a la primera); la primera es el final.
#[unsafe(no_mangle)]
pub extern "C" fn ClearOTagR(ot: u32, n: u32) -> u32 {
    for i in 0..n {
        let v = if i == 0 {
            0x00FF_FFFF
        } else {
            (ot + 4 * (i - 1)) & 0x00FF_FFFF
        };
        mem::w32(ot + 4 * i, v);
    }
    ot
}

/// DrawOTag: recorre la lista desde `p` y guarda cada primitiva (las etiquetas vacías no cuentan).
#[unsafe(no_mangle)]
pub extern "C" fn DrawOTag(p: u32) {
    con(|g| {
        let d = g.draw;
        crate::visor::draw_otag(
            p,
            &g.vram,
            (d[0] as i32, d[1] as i32, d[2] as i32, d[3] as i32),
            g.ofs,
            g.tpage,
        )
    });
    let mut lista = Vec::new();
    let mut prims = Vec::new();
    let presentar = crate::presentacion::activa();
    let mut a = p;
    let mut vueltas = 0u32;
    loop {
        let tag = mem::r32(a);
        let len = (tag >> 24) as u8;
        if len > 0 {
            let codigo = (mem::r32(a + 4) >> 24) as u8;
            lista.push((codigo, len));
            if presentar {
                prims.push((a, codigo, len));
            }
        }
        let sig = tag & 0x00FF_FFFF;
        if sig == 0x00FF_FFFF {
            break;
        }
        a = dir24(sig);
        vueltas += 1;
        if vueltas > 1_000_000 {
            crate::registro::apunta("DrawOTag: lista sin final (más de un millón de etiquetas)");
            break;
        }
    }
    if presentar {
        crate::presentacion::ot(&prims);
    }
    con(|g| {
        g.draw_otags += 1;
        g.primitivas += lista.len() as u64;
        g.ultimo = lista;
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn LoadImage(r: u32, p: u32) -> u32 {
    let (x, y, w, h) = rect(r);
    con(|g| {
        let mut k = 0;
        for j in 0..h {
            for i in 0..w {
                let px = mem::r16(p + 2 * k);
                k += 1;
                let (xx, yy) = ((x + i) & 1023, (y + j) & 511);
                g.vram[(yy * 1024 + xx) as usize] = px;
            }
        }
    });
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn MoveImage(r: u32, dx: u32, dy: u32) -> u32 {
    let (x, y, w, h) = rect(r);
    let (dx, dy) = (dx as i32, dy as i32);
    con(|g| {
        let mut tmp = Vec::with_capacity((w * h).max(0) as usize);
        for j in 0..h {
            for i in 0..w {
                tmp.push(g.vram[(((y + j) & 511) * 1024 + ((x + i) & 1023)) as usize]);
            }
        }
        let mut k = 0;
        for j in 0..h {
            for i in 0..w {
                g.vram[(((dy + j) & 511) * 1024 + ((dx + i) & 1023)) as usize] = tmp[k];
                k += 1;
            }
        }
    });
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn ClearImage(r: u32, rr: u32, gg: u32, bb: u32) -> u32 {
    let (x, y, w, h) = rect(r);
    let c = (((rr & 0xFF) >> 3) | (((gg & 0xFF) >> 3) << 5) | (((bb & 0xFF) >> 3) << 10)) as u16;
    con(|g| {
        for j in 0..h {
            for i in 0..w {
                g.vram[(((y + j) & 511) * 1024 + ((x + i) & 1023)) as usize] = c;
            }
        }
    });
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn PutDispEnv(env: u32) -> u32 {
    let r = rect(env);
    con(|g| g.disp = [r.0 as i16, r.1 as i16, r.2 as i16, r.3 as i16]);
    env
}

#[unsafe(no_mangle)]
pub extern "C" fn PutDrawEnv(env: u32) -> u32 {
    let r = rect(env);
    // DRAWENV de libgpu: RECT clip (+0), short ofs[2] (+8), RECT tw (+0xC), u16 tpage (+0x14). Es el ABI del SDK, el
    // mismo en los tres programas (la shell no lo tiene en sus tablas generadas).
    let ox = mem::r16(env + 8) as i16 as i32;
    let oy = mem::r16(env + 10) as i16 as i32;
    let tp = mem::r16(env + 0x14) as u32;
    con(|g| {
        g.draw = [r.0 as i16, r.1 as i16, r.2 as i16, r.3 as i16];
        g.ofs = (ox, oy);
        g.tpage = tp;
    });
    env
}
