//! El nivel del port (`M_L`: la carpeta `DATA\MSN<M>\LVL<L>` del disco) como `--mision` y `--nivel`
//! del nativo.
//!
//! El nativo pone `g_GameOpts.mission` como `Game_SetLaunch`: la ranura de la misión `m` (desde 0)
//! es `m` en las cinco primeras y `m + 1` en las demás (`tools/nativo/c/arranque.c`), y LEVEL carga la
//! carpeta `MSN<ranura + 1>`. Así `--mision 6` es `MSN7` y `--mision 8` es `MSN9`; `MSN6` no tiene
//! misión de un jugador.

/// `--mision` y `--nivel` del nativo para el nivel `id` del port, si es de un jugador.
pub fn nativo(id: &str) -> Option<(u32, u32)> {
    let (m, l) = id.split_once('_')?;
    let (m, l): (u32, u32) = (m.parse().ok()?, l.parse().ok()?);
    let mision = match m {
        1..=5 => m,
        7..=9 => m - 1,
        _ => return None,
    };
    (1..=4).contains(&l).then_some((mision, l))
}

#[cfg(test)]
mod tests {
    #[test]
    fn carpetas() {
        assert_eq!(super::nativo("1_1"), Some((1, 1)));
        assert_eq!(super::nativo("5_4"), Some((5, 4)));
        assert_eq!(super::nativo("7_2"), Some((6, 2)));
        assert_eq!(super::nativo("9_4"), Some((8, 4)));
        assert_eq!(super::nativo("6_1"), None);
        assert_eq!(super::nativo("12_1"), None);
    }
}
