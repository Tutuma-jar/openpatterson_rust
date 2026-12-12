//! Visor mínimo (`--png paso:carpeta`): dibuja en una copia de la VRAM las primitivas de los `DrawOTag` de un paso y
//! la guarda en PNG (la zona de dibujo y la VRAM entera). Polígonos planos, de Gouraud y con textura (4, 8 y 15 bits,
//! con su CLUT), rectángulos, sprites, líneas y relleno; sin semitransparencia, sin tramado y sin ventana de textura:
//! sirve para ver a ojo que la escena tiene sentido, no para comparar píxeles.

use crate::mem;
use std::path::PathBuf;

pub struct Visor {
    paso: i32,
    dir: PathBuf,
    vram: Option<Vec<u16>>,
    hecho: bool,
    // Estado de dibujo (GP0 E1-E5).
    tpage: u32,
    area: (i32, i32, i32, i32),
    ofs: (i32, i32),
    primitivas: u32,
}

static mut VISOR: Option<Visor> = None;

pub fn pedir(paso: i32, dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    unsafe {
        drop(std::ptr::replace(
            &raw mut VISOR,
            Some(Visor {
                paso,
                dir,
                vram: None,
                hecho: false,
                tpage: 0,
                area: (0, 0, 1023, 511),
                ofs: (0, 0),
                primitivas: 0,
            }),
        ));
    }
}

fn visor() -> Option<&'static mut Visor> {
    unsafe { (&raw mut VISOR).as_mut().and_then(Option::as_mut) }
}

unsafe extern "C" {
    fn nat_tick() -> i32;
}

/// Desde `DrawOTag`, antes de recorrer la lista: `draw` es la zona del último `PutDrawEnv` (x, y, w, h), `ofs` su
/// desplazamiento y `tpage` su página.
pub fn draw_otag(p: u32, vram: &[u16], draw: (i32, i32, i32, i32), ofs: (i32, i32), tpage: u32) {
    let Some(v) = visor() else { return };
    if v.hecho {
        return;
    }
    let t = unsafe { nat_tick() };
    if t < v.paso {
        return;
    }
    if t > v.paso {
        guardar(v);
        return;
    }
    if v.vram.is_none() {
        v.vram = Some(vram.to_vec());
        v.area = (draw.0, draw.1, draw.0 + draw.2 - 1, draw.1 + draw.3 - 1);
        v.ofs = ofs;
        v.tpage = tpage;
    }
    let mut a = p;
    let mut vueltas = 0;
    loop {
        let tag = mem::r32(a);
        let len = tag >> 24;
        if len > 0 {
            let w: Vec<u32> = (0..len).map(|k| mem::r32(a + 4 + 4 * k)).collect();
            dibujar(v, &w);
        }
        let sig = tag & 0x00FF_FFFF;
        if sig == 0x00FF_FFFF || vueltas > 1_000_000 {
            break;
        }
        a = crate::gpu::dir24(sig);
        vueltas += 1;
    }
}

/// Al acabar el programa, si el paso pedido fue el último.
pub fn cerrar() {
    if let Some(v) = visor()
        && !v.hecho
        && v.vram.is_some()
    {
        guardar(v);
    }
}

fn guardar(v: &mut Visor) {
    v.hecho = true;
    let Some(vram) = v.vram.as_ref() else {
        crate::registro::apunta(&format!("visor: el paso {} no tuvo DrawOTag", v.paso));
        return;
    };
    let (x0, y0, x1, y1) = v.area;
    let (w, h) = ((x1 - x0 + 1).clamp(1, 1024), (y1 - y0 + 1).clamp(1, 512));
    let mut px = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            rgb(
                vram[(((y0 + y) & 511) * 1024 + ((x0 + x) & 1023)) as usize],
                &mut px,
            );
        }
    }
    let f = v.dir.join(format!("paso_{}.png", v.paso));
    let _ = std::fs::write(&f, png(w as u32, h as u32, &px));
    let mut todo = Vec::with_capacity(1024 * 512 * 3);
    for &c in vram {
        rgb(c, &mut todo);
    }
    let _ = std::fs::write(
        v.dir.join(format!("paso_{}_vram.png", v.paso)),
        png(1024, 512, &todo),
    );
    crate::registro::apunta(&format!(
        "visor: {} primitivas del paso {} en {}",
        v.primitivas,
        v.paso,
        f.display()
    ));
}

fn rgb(c: u16, out: &mut Vec<u8>) {
    let e = |s: u16| (((c >> s) & 31) as u8) << 3 | (((c >> s) & 31) as u8) >> 2;
    out.extend([e(0), e(5), e(10)]);
}

fn color(w: u32) -> [i32; 3] {
    [
        (w & 0xFF) as i32,
        ((w >> 8) & 0xFF) as i32,
        ((w >> 16) & 0xFF) as i32,
    ]
}

fn xy(v: &Visor, w: u32) -> (i32, i32) {
    let x = ((w & 0x7FF) as i32) << 21 >> 21;
    let y = (((w >> 16) & 0x7FF) as i32) << 21 >> 21;
    (x + v.ofs.0, y + v.ofs.1)
}

#[derive(Clone, Copy)]
struct Vert {
    x: i32,
    y: i32,
    c: [i32; 3],
    u: i32,
    v: i32,
}

fn dibujar(v: &mut Visor, w: &[u32]) {
    let cmd = w[0] >> 24;
    match cmd {
        0xE1 => v.tpage = w[0] & 0x1FF,
        0xE3 => {
            v.area.0 = (w[0] & 0x3FF) as i32;
            v.area.1 = ((w[0] >> 10) & 0x1FF) as i32;
        }
        0xE4 => {
            v.area.2 = (w[0] & 0x3FF) as i32;
            v.area.3 = ((w[0] >> 10) & 0x1FF) as i32;
        }
        0xE5 => {
            v.ofs = (
                ((w[0] & 0x7FF) as i32) << 21 >> 21,
                (((w[0] >> 11) & 0x7FF) as i32) << 21 >> 21,
            )
        }
        0x02 => {
            if w.len() >= 3 {
                let c = color(w[0]);
                let (x, y) = ((w[1] & 0x3F0) as i32, ((w[1] >> 16) & 0x1FF) as i32);
                let (ww, hh) = (
                    (((w[2] & 0x3FF) + 15) & !15) as i32,
                    ((w[2] >> 16) & 0x1FF) as i32,
                );
                for j in 0..hh {
                    for i in 0..ww {
                        poner_crudo(v, x + i, y + j, a15(c));
                    }
                }
                v.primitivas += 1;
            }
        }
        0x20..=0x3F => poligono(v, cmd, w),
        0x40..=0x5F => linea(v, cmd, w),
        0x60..=0x7F => rectangulo(v, cmd, w),
        _ => {}
    }
}

fn a15(c: [i32; 3]) -> u16 {
    let k = |x: i32| (x.clamp(0, 255) >> 3) as u16;
    k(c[0]) | (k(c[1]) << 5) | (k(c[2]) << 10)
}

fn poner_crudo(v: &mut Visor, x: i32, y: i32, c: u16) {
    if let Some(vr) = v.vram.as_mut() {
        vr[((y & 511) * 1024 + (x & 1023)) as usize] = c;
    }
}

fn poner(v: &mut Visor, x: i32, y: i32, c: u16) {
    let (x0, y0, x1, y1) = v.area;
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return;
    }
    poner_crudo(v, x, y, c);
}

/// Texel de la página `tpage` con la CLUT `clut`; `None` si es transparente (0).
fn texel(v: &Visor, tpage: u32, clut: u32, u: i32, t: i32) -> Option<u16> {
    let vr = v.vram.as_ref()?;
    let bx = ((tpage & 0xF) * 64) as i32;
    let by = (((tpage >> 4) & 1) * 256) as i32;
    let prof = (tpage >> 7) & 3;
    let (u, t) = (u & 0xFF, t & 0xFF);
    let leer = |x: i32, y: i32| vr[(((y) & 511) * 1024 + (x & 1023)) as usize];
    let cx = ((clut & 0x3F) * 16) as i32;
    let cy = ((clut >> 6) & 0x1FF) as i32;
    let c = match prof {
        0 => {
            let p = leer(bx + u / 4, by + t);
            let i = (p >> ((u & 3) * 4)) & 0xF;
            leer(cx + i as i32, cy)
        }
        1 => {
            let p = leer(bx + u / 2, by + t);
            let i = (p >> ((u & 1) * 8)) & 0xFF;
            leer(cx + i as i32, cy)
        }
        _ => leer(bx + u, by + t),
    };
    if c == 0 { None } else { Some(c) }
}

fn modular(tex: u16, c: [i32; 3], crudo: bool) -> u16 {
    if crudo {
        return tex;
    }
    let m = |s: u16, k: i32| (((((tex >> s) & 31) as i32) * k) >> 7).min(31) as u16;
    m(0, c[0]) | (m(5, c[1]) << 5) | (m(10, c[2]) << 10) | (tex & 0x8000)
}

fn poligono(v: &mut Visor, cmd: u32, w: &[u32]) {
    let gour = cmd & 0x10 != 0;
    let quad = cmd & 0x08 != 0;
    let tex = cmd & 0x04 != 0;
    let crudo = cmd & 0x01 != 0;
    let n = if quad { 4 } else { 3 };
    let mut vs = Vec::with_capacity(4);
    let mut k = 0;
    let mut c = color(w[0]);
    let (mut clut, mut tpage) = (0, v.tpage);
    for i in 0..n {
        if i > 0 && gour {
            c = color(*w.get(k).unwrap_or(&0));
            k += 1;
        } else if i == 0 {
            k = 1;
        }
        let (x, y) = xy(v, *w.get(k).unwrap_or(&0));
        k += 1;
        let (mut u, mut t) = (0, 0);
        if tex {
            let uv = *w.get(k).unwrap_or(&0);
            k += 1;
            u = (uv & 0xFF) as i32;
            t = ((uv >> 8) & 0xFF) as i32;
            if i == 0 {
                clut = uv >> 16;
            }
            if i == 1 {
                tpage = (uv >> 16) & 0x1FF;
            }
        }
        vs.push(Vert { x, y, c, u, v: t });
    }
    if vs.len() < n {
        return;
    }
    if tex {
        v.tpage = tpage;
    }
    triangulo(v, vs[0], vs[1], vs[2], tex, crudo, clut, tpage);
    if quad {
        triangulo(v, vs[1], vs[2], vs[3], tex, crudo, clut, tpage);
    }
    v.primitivas += 1;
}

#[allow(clippy::too_many_arguments)]
fn triangulo(
    v: &mut Visor,
    a: Vert,
    b: Vert,
    c: Vert,
    tex: bool,
    crudo: bool,
    clut: u32,
    tpage: u32,
) {
    let area = (b.x - a.x) as i64 * (c.y - a.y) as i64 - (b.y - a.y) as i64 * (c.x - a.x) as i64;
    if area == 0 {
        return;
    }
    // Primitivas de más de 1023×511 no se dibujan en la consola.
    let (minx, maxx) = (a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
    let (miny, maxy) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
    if maxx - minx > 1023 || maxy - miny > 511 {
        return;
    }
    let (x0, y0, x1, y1) = v.area;
    for y in miny.max(y0)..=maxy.min(y1) {
        for x in minx.max(x0)..=maxx.min(x1) {
            let w0 = (b.x - x) as i64 * (c.y - y) as i64 - (b.y - y) as i64 * (c.x - x) as i64;
            let w1 = (c.x - x) as i64 * (a.y - y) as i64 - (c.y - y) as i64 * (a.x - x) as i64;
            let w2 = area - w0 - w1;
            let dentro = if area > 0 {
                w0 >= 0 && w1 >= 0 && w2 >= 0
            } else {
                w0 <= 0 && w1 <= 0 && w2 <= 0
            };
            if !dentro {
                continue;
            }
            let mezcla = |p: i32, q: i32, r: i32| {
                ((p as i64 * w0 + q as i64 * w1 + r as i64 * w2) / area) as i32
            };
            let col = [
                mezcla(a.c[0], b.c[0], c.c[0]),
                mezcla(a.c[1], b.c[1], c.c[1]),
                mezcla(a.c[2], b.c[2], c.c[2]),
            ];
            let px = if tex {
                let (u, t) = (mezcla(a.u, b.u, c.u), mezcla(a.v, b.v, c.v));
                match texel(v, tpage, clut, u, t) {
                    Some(tx) => modular(tx, col, crudo),
                    None => continue,
                }
            } else {
                a15(col)
            };
            poner(v, x, y, px);
        }
    }
}

fn linea(v: &mut Visor, cmd: u32, w: &[u32]) {
    let gour = cmd & 0x10 != 0;
    let mut pts = Vec::new();
    let mut k = 1;
    let mut c = color(w[0]);
    loop {
        if !pts.is_empty() && gour {
            match w.get(k) {
                Some(&x) if x & 0xF000_F000 != 0x5000_5000 => c = color(x),
                _ => break,
            }
            k += 1;
        }
        match w.get(k) {
            Some(&x) if !(cmd & 0x08 != 0 && x & 0xF000_F000 == 0x5000_5000) => {
                pts.push((xy(v, x), c))
            }
            _ => break,
        }
        k += 1;
        if cmd & 0x08 == 0 && pts.len() == 2 {
            break;
        }
    }
    for p in pts.windows(2) {
        let ((xa, ya), ca) = p[0];
        let ((xb, yb), _) = p[1];
        let n = (xb - xa).abs().max((yb - ya).abs()).max(1);
        if n > 1023 {
            continue;
        }
        for s in 0..=n {
            poner(v, xa + (xb - xa) * s / n, ya + (yb - ya) * s / n, a15(ca));
        }
    }
    v.primitivas += 1;
}

fn rectangulo(v: &mut Visor, cmd: u32, w: &[u32]) {
    let tex = cmd & 0x04 != 0;
    let crudo = cmd & 0x01 != 0;
    let c = color(w[0]);
    let (x, y) = xy(v, *w.get(1).unwrap_or(&0));
    let mut k = 2;
    let (mut u0, mut v0, mut clut) = (0, 0, 0);
    if tex {
        let uv = *w.get(k).unwrap_or(&0);
        u0 = (uv & 0xFF) as i32;
        v0 = ((uv >> 8) & 0xFF) as i32;
        clut = uv >> 16;
        k += 1;
    }
    let (ww, hh) = match (cmd >> 3) & 3 {
        0 => {
            let s = *w.get(k).unwrap_or(&0);
            ((s & 0x3FF) as i32, ((s >> 16) & 0x1FF) as i32)
        }
        1 => (1, 1),
        2 => (8, 8),
        _ => (16, 16),
    };
    for j in 0..hh {
        for i in 0..ww {
            let px = if tex {
                match texel(v, v.tpage, clut, u0 + i, v0 + j) {
                    Some(t) => modular(t, c, crudo),
                    None => continue,
                }
            } else {
                a15(c)
            };
            poner(v, x + i, y + j, px);
        }
    }
    v.primitivas += 1;
}

// --- PNG sin dependencias: zlib con bloques sin comprimir ---------------------------------------------------------------

fn crc32(datos: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in datos {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn adler32(datos: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in datos {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn trozo(out: &mut Vec<u8>, tipo: &[u8; 4], datos: &[u8]) {
    out.extend((datos.len() as u32).to_be_bytes());
    let mut t = tipo.to_vec();
    t.extend_from_slice(datos);
    out.extend_from_slice(&t);
    out.extend(crc32(&t).to_be_bytes());
}

pub fn png(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    let mut crudo = Vec::with_capacity(((w * 3 + 1) * h) as usize);
    for y in 0..h as usize {
        crudo.push(0);
        crudo.extend_from_slice(&rgb[y * w as usize * 3..(y + 1) * w as usize * 3]);
    }
    let mut z = vec![0x78, 0x01];
    let trozos: Vec<&[u8]> = crudo.chunks(65535).collect();
    for (i, t) in trozos.iter().enumerate() {
        z.push((i + 1 == trozos.len()) as u8);
        z.extend((t.len() as u16).to_le_bytes());
        z.extend((!(t.len() as u16)).to_le_bytes());
        z.extend_from_slice(t);
    }
    z.extend(adler32(&crudo).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    trozo(&mut out, b"IHDR", &ihdr);
    trozo(&mut out, b"IDAT", &z);
    trozo(&mut out, b"IEND", &[]);
    out
}
