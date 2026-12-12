//! La tabla de funciones que genera el build (`tabla_funciones.c`): dirección de MIPS de cada función -> su versión
//! nativa (del C del juego o del arnés).

use std::ffi::CStr;

#[repr(C)]
pub struct NatFn {
    pub mips: u32,
    pub nat: *const u8,
    nombre: *const std::ffi::c_char,
}

unsafe extern "C" {
    static nat_tabla_funciones: [NatFn; 0];
    static nat_num_funciones: i32;
}

/// Todas las entradas.
pub fn funciones() -> &'static [NatFn] {
    unsafe { std::slice::from_raw_parts(nat_tabla_funciones.as_ptr(), nat_num_funciones as usize) }
}

impl NatFn {
    pub fn nombre(&self) -> &str {
        unsafe { CStr::from_ptr(self.nombre) }
            .to_str()
            .unwrap_or("?")
    }
}

/// La función nativa de una dirección de MIPS.
pub fn nativa(mips: u32) -> Option<&'static NatFn> {
    let t = funciones();
    t.binary_search_by_key(&mips, |f| f.mips)
        .ok()
        .map(|i| &t[i])
}

/// La función nativa de nombre `n`.
pub fn por_nombre(n: &str) -> Option<&'static NatFn> {
    funciones().iter().find(|f| f.nombre() == n)
}

/// Un puntero a función que viene del juego: si es una dirección de MIPS con versión nativa, esa; si no, tal cual.
pub fn a_nativo(f: u32) -> u32 {
    if (crate::mem::RAM..crate::mem::RAM + crate::mem::RAM_TAM).contains(&f)
        && let Some(n) = nativa(f)
    {
        return n.nat as u32;
    }
    f
}
