//! Funciones del SDK que pide el C del juego y que se ejecutan tal cual están en el SLUS del disco, con el
//! intérprete de MIPS (`mips.rs`) y el GTE propio (`gte.rs`): las matemáticas de libgte (con sus tablas de senos,
//! arcotangentes y raíces del propio SLUS), los `Set*`/`Get*` de primitivas y entornos de libgpu, y la libc de PSY-Q
//! (memoria, cadenas, `rand`, `sprintf`, `new`/`delete`). Son funciones hoja sin hardware: su resultado es el del
//! original por construcción. Las direcciones son las del SLUS_009.74 (config/symbols.txt del decomp).

#![allow(clippy::too_many_arguments)]

use crate::mips;

macro_rules! interpretadas {
    ($($nombre:ident = $dir:expr;)*) => {
        $(
            #[unsafe(no_mangle)]
            pub extern "C" fn $nombre(a0: u32, a1: u32, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32, a7: u32) -> u32 {
                mips::llamar($dir, &[a0, a1, a2, a3, a4, a5, a6, a7])
            }
        )*
        /// Direcciones de las funciones que se interpretan.
        pub const INTERPRETADAS: &[(u32, &str)] = &[$(($dir, stringify!($nombre))),*];
    };
}

interpretadas! {
    // libgte: matrices y vectores.
    ApplyMatrixLV = 0x8001_63E8;
    ApplyMatrixSV = 0x8001_DAE0;
    ApplyRotMatrix = 0x8001_556C;
    MulMatrix2 = 0x8001_BD08;
    OuterProduct12 = 0x8001_6578;
    RotMatrix = 0x8001_676C;
    RotMatrixX = 0x8001_5FC8;
    RotMatrixY = 0x8001_6248;
    RotMatrixYXZ = 0x8001_AF98;
    RotMatrixZ = 0x8001_C768;
    RotTrans = 0x8001_6548;
    RotTransSV = 0x8001_6B30;
    ScaleMatrix = 0x8001_65D8;
    TransMatrix = 0x8001_6218;
    TransposeMatrix = 0x8001_BC28;
    // libgte: raíces, ángulos (tablas del SLUS) y registros de control.
    SquareRoot0 = 0x8001_6188;
    SquareRoot12 = 0x8001_BC68;
    ratan2 = 0x8001_536C;
    rcos = 0x8001_C908;
    rsin = 0x8001_C9A8;
    SetGeomOffset = 0x8001_BA78;
    SetGeomScreen = 0x8001_BA68;
    SetFogNear = 0x8001_C6D8;
    // libgpu: primitivas, entornos y TIM.
    SetLineF2 = 0x8001_DB40;
    SetLineG2 = 0x8001_6168;
    SetPolyF4 = 0x8001_B9A8;
    SetPolyFT4 = 0x8001_B9F8;
    SetSprt = 0x8001_C748;
    SetSemiTrans = 0x8001_BA38;
    SetDrawTPage = 0x8001_B9C8;
    SetDrawMode = 0x8001_B8C8;
    GetTPage = 0x8001_B968;
    GetClut = 0x8001_BA18;
    SetDefDrawEnv = 0x8001_BB28;
    SetDefDispEnv = 0x8001_BBE8;
    AddPrim = 0x8001_DD10;
    OpenTIM = 0x8001_DB80;
    ReadTIM = 0x8001_DB90;
    // libc2 de PSY-Q (el C del juego las ve con el prefijo psx_, include/nativo.h).
    psx_memcpy = 0x8001_54EC;
    psx_memset = 0x8001_58AC;
    psx_strcpy = 0x8001_AD48;
    psx_strlen = 0x8001_AC88;
    psx_strcmp = 0x8001_ACC8;
    psx_strcat = 0x8001_ABC8;
    psx_abs = 0x8001_573C;
    libc_abs = 0x8001_573C;
    psx_labs = 0x8001_DB60;
    libc_labs = 0x8001_DB60;
    psx_rand = 0x8001_552C;
    psx_srand = 0x8001_555C;
    psx_sprintf = 0x8001_BE18;
    // libsn: operator new/delete (llaman al malloc/free del juego, que es C compilado).
    psx_builtin_new = 0x8001_6718;
    psx_builtin_delete = 0x8001_DFB0;
}

/// InitGeom sin `_patch_gte` (que parchea el núcleo con llamadas a la BIOS) ni el bit CU2 de cop0: desde la
/// instrucción que sigue, carga los registros de control del GTE como el original.
#[unsafe(no_mangle)]
pub extern "C" fn InitGeom() -> u32 {
    mips::llamar(0x8001_BABC, &[])
}

/// ¿Se interpreta la función de esta dirección? (Entonces el intérprete entra en ella en vez de llamar a la nativa.)
pub fn se_interpreta(dir: u32) -> bool {
    dir == 0x8001_BAA0 || INTERPRETADAS.iter().any(|(d, _)| *d == dir)
}

/// Semilla de `rand` de PSY-Q (la palabra del .bss del SLUS que leen `rand` y `srand`, 0x800CA2A4).
#[unsafe(no_mangle)]
pub extern "C" fn nat_semilla_rand() -> u32 {
    crate::mem::r32(0x800C_A2A4)
}

/// `printf` de PSY-Q: el texto lo da su `sprintf` (interpretado) y va al registro. La consola lo manda a la TTY.
#[unsafe(no_mangle)]
pub extern "C" fn psx_printf(
    fmt: u32,
    a1: u32,
    a2: u32,
    a3: u32,
    a4: u32,
    a5: u32,
    a6: u32,
    a7: u32,
) -> u32 {
    let mut buf = vec![0u8; 4096];
    let p = buf.as_mut_ptr() as u32;
    let n = mips::llamar(0x8001_BE18, &[p, fmt, a1, a2, a3, a4, a5, a6, a7]);
    let n = (n as usize).min(4095);
    crate::registro::apunta(&format!("printf: {}", String::from_utf8_lossy(&buf[..n])));
    n as u32
}

/// `break` de MIPS en el C del juego (ASSERT_FAIL, FATAL_STOP): en la consola para el programa.
#[unsafe(no_mangle)]
pub extern "C" fn nat_break(code: u32) {
    crate::registro::apunta(&format!("break {code}: el juego se detiene"));
    crate::sistema::terminar(&format!("break {code}"), 3);
}
