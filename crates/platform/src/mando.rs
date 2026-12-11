//! El mando: botones con la disposición del de PlayStation y los dos sticks, leídos una vez por
//! fotograma (`PadRead`), y sus dos motores de vibración.
//!
//! En escritorio va con `gilrs`; en el navegador, con la Gamepad API. Se usa el primer mando
//! conectado.

use std::cell::Cell;

/// Los bits de los botones, los del mando de PlayStation (`PAD_*`).
pub mod boton {
    pub const L2: u16 = 0x1;
    pub const R2: u16 = 0x2;
    pub const L1: u16 = 0x4;
    pub const R1: u16 = 0x8;
    pub const TRIANGULO: u16 = 0x10;
    pub const CIRCULO: u16 = 0x20;
    pub const CRUZ: u16 = 0x40;
    pub const CUADRADO: u16 = 0x80;
    pub const SELECT: u16 = 0x100;
    pub const L3: u16 = 0x200;
    pub const R3: u16 = 0x400;
    pub const START: u16 = 0x800;
    pub const ARRIBA: u16 = 0x1000;
    pub const DERECHA: u16 = 0x2000;
    pub const ABAJO: u16 = 0x4000;
    pub const IZQUIERDA: u16 = 0x8000;
}

/// El estado de un mando en una lectura.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Mando {
    /// Los botones mantenidos ([`boton`]).
    pub botones: u16,
    /// Los sticks, −1…1: izquierdo x e y, derecho x e y; x positiva a la derecha e y hacia abajo,
    /// como los bytes del mando analógico.
    pub ejes: [f32; 4],
}

thread_local! {
    /// Los motores pedidos: el pequeño (encendido o apagado) y la fuerza del grande.
    static MOTORES: Cell<(bool, u8)> = const { Cell::new((false, 0)) };
}

/// Pone los motores del mando: el pequeño encendido o apagado y el grande con fuerza `grande`
/// (0 parado, 255 al máximo), como los dos bytes de la vibración del DualShock. Siguen así hasta
/// que se cambien.
pub fn motores(pequeno: bool, grande: u8) {
    MOTORES.with(|m| m.set((pequeno, grande)));
}

/// La lectura de los mandos y la salida a sus motores.
pub(crate) struct Mandos {
    #[cfg(not(target_arch = "wasm32"))]
    gilrs: Option<gilrs::Gilrs>,
    #[cfg(not(target_arch = "wasm32"))]
    efecto: Option<gilrs::ff::Effect>,
    /// Los motores puestos en el mando.
    puestos: (bool, u8),
}

impl Mandos {
    pub(crate) fn new() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            gilrs: match gilrs::Gilrs::new() {
                Ok(g) => Some(g),
                Err(gilrs::Error::NotImplemented(g)) => {
                    ::log::warn!("mandos: sin soporte en esta plataforma");
                    Some(g)
                }
                Err(e) => {
                    ::log::warn!("mandos: {e}");
                    None
                }
            },
            #[cfg(not(target_arch = "wasm32"))]
            efecto: None,
            puestos: (false, 0),
        }
    }

    /// Lee el primer mando conectado.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn leer(&mut self) -> Option<Mando> {
        use gilrs::{Axis, Button};
        let g = self.gilrs.as_mut()?;
        while let Some(ev) = g.next_event() {
            match ev.event {
                gilrs::EventType::Connected => {
                    ::log::info!("mando conectado: {}", g.gamepad(ev.id).name())
                }
                gilrs::EventType::Disconnected => ::log::info!("mando desconectado"),
                _ => {}
            }
        }
        let (_, p) = g.gamepads().next()?;
        let mut botones = 0;
        for (b, bit) in [
            (Button::LeftTrigger2, boton::L2),
            (Button::RightTrigger2, boton::R2),
            (Button::LeftTrigger, boton::L1),
            (Button::RightTrigger, boton::R1),
            (Button::North, boton::TRIANGULO),
            (Button::East, boton::CIRCULO),
            (Button::South, boton::CRUZ),
            (Button::West, boton::CUADRADO),
            (Button::Select, boton::SELECT),
            (Button::LeftThumb, boton::L3),
            (Button::RightThumb, boton::R3),
            (Button::Start, boton::START),
            (Button::DPadUp, boton::ARRIBA),
            (Button::DPadRight, boton::DERECHA),
            (Button::DPadDown, boton::ABAJO),
            (Button::DPadLeft, boton::IZQUIERDA),
        ] {
            if p.is_pressed(b) {
                botones |= bit;
            }
        }
        // gilrs da la y hacia arriba.
        let ejes = [
            p.value(Axis::LeftStickX),
            -p.value(Axis::LeftStickY),
            p.value(Axis::RightStickX),
            -p.value(Axis::RightStickY),
        ];
        Some(Mando { botones, ejes })
    }

    /// Lee el primer mando conectado con el mapeo estándar.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn leer(&mut self) -> Option<Mando> {
        let p = primer_mando()?;
        let botones_js = js_sys::Array::from(&js_sys::Reflect::get(&p, &"buttons".into()).ok()?);
        let ejes_js = js_sys::Array::from(&js_sys::Reflect::get(&p, &"axes".into()).ok()?);
        // El orden del mapeo estándar de la Gamepad API.
        const ORDEN: [u16; 16] = [
            boton::CRUZ,
            boton::CIRCULO,
            boton::CUADRADO,
            boton::TRIANGULO,
            boton::L1,
            boton::R1,
            boton::L2,
            boton::R2,
            boton::SELECT,
            boton::START,
            boton::L3,
            boton::R3,
            boton::ARRIBA,
            boton::ABAJO,
            boton::IZQUIERDA,
            boton::DERECHA,
        ];
        let mut botones = 0;
        for (k, bit) in ORDEN.iter().enumerate() {
            let b = botones_js.get(k as u32);
            if js_sys::Reflect::get(&b, &"pressed".into())
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                botones |= bit;
            }
        }
        let ejes = std::array::from_fn(|k| ejes_js.get(k as u32).as_f64().unwrap_or(0.0) as f32);
        Some(Mando { botones, ejes })
    }

    /// Lleva al mando los motores pedidos con [`motores`], si cambiaron.
    pub(crate) fn vibrar(&mut self) {
        let pedidos = MOTORES.with(Cell::get);
        if pedidos == self.puestos {
            return;
        }
        self.puestos = pedidos;
        self.poner(pedidos);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn poner(&mut self, (pequeno, grande): (bool, u8)) {
        use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Replay, Ticks};
        // Al soltar el efecto anterior se para.
        self.efecto = None;
        let Some(g) = self.gilrs.as_mut() else {
            return;
        };
        if !pequeno && grande == 0 {
            return;
        }
        let Some(id) = g
            .gamepads()
            .find(|(_, p)| p.is_ff_supported())
            .map(|(id, _)| id)
        else {
            return;
        };
        // Hasta que se cambie: un segundo de sobra, que se renueva al pedir otro.
        let durante = Replay {
            play_for: Ticks::from_ms(1000),
            ..Default::default()
        };
        let mut b = EffectBuilder::new();
        b.add_effect(BaseEffect {
            kind: BaseEffectType::Strong {
                magnitude: u16::from(grande) * 0x101,
            },
            scheduling: durante,
            ..Default::default()
        });
        if pequeno {
            b.add_effect(BaseEffect {
                kind: BaseEffectType::Weak { magnitude: 0xFFFF },
                scheduling: durante,
                ..Default::default()
            });
        }
        match b.gamepads(&[id]).finish(g) {
            Ok(e) => {
                if e.play().is_ok() {
                    self.efecto = Some(e);
                }
            }
            Err(e) => ::log::debug!("vibración: {e}"),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn poner(&mut self, (pequeno, grande): (bool, u8)) {
        use js_sys::{Function, Object, Reflect};
        use wasm_bindgen::JsCast;
        let Some(p) = primer_mando() else {
            return;
        };
        let Ok(act) = Reflect::get(&p, &"vibrationActuator".into()) else {
            return;
        };
        if act.is_undefined() || act.is_null() {
            return;
        }
        let llamar = |nombre: &str, args: &js_sys::Array| {
            if let Ok(f) = Reflect::get(&act, &nombre.into())
                && let Ok(f) = f.dyn_into::<Function>()
            {
                let _ = f.apply(&act, args);
            }
        };
        if !pequeno && grande == 0 {
            llamar("reset", &js_sys::Array::new());
            return;
        }
        let o = Object::new();
        let _ = Reflect::set(&o, &"duration".into(), &1000.into());
        let _ = Reflect::set(
            &o,
            &"strongMagnitude".into(),
            &(f64::from(grande) / 255.0).into(),
        );
        let _ = Reflect::set(
            &o,
            &"weakMagnitude".into(),
            &(if pequeno { 1.0 } else { 0.0 }).into(),
        );
        llamar("playEffect", &js_sys::Array::of2(&"dual-rumble".into(), &o));
    }
}

/// El primer mando conectado de `navigator.getGamepads()`.
#[cfg(target_arch = "wasm32")]
fn primer_mando() -> Option<wasm_bindgen::JsValue> {
    let nav = web_sys::window()?.navigator();
    let lista = nav.get_gamepads().ok()?;
    lista.iter().find(|p| {
        !p.is_null()
            && !p.is_undefined()
            && js_sys::Reflect::get(p, &"connected".into())
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
    })
}
