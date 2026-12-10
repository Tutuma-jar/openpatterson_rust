//! La conexión con el servidor de una partida: un WebSocket de mensajes binarios, igual en escritorio
//! (un hilo con `tungstenite`) y en el navegador (el `WebSocket` de la página). No bloquea: lo que se
//! envía espera en cola hasta que la conexión se abre y lo recibido se recoge en cada paso.

/// En qué está la conexión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Estado {
    Conectando,
    Abierta,
    /// Cerrada, con el motivo.
    Cerrada(String),
}

pub use imp::Conexion;

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::io;
    use std::net::TcpStream;
    use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use tungstenite::stream::MaybeTlsStream;
    use tungstenite::{Message, WebSocket};

    use super::Estado;

    /// Lo que duerme el hilo cuando no hay nada que leer ni enviar.
    const ESPERA: Duration = Duration::from_millis(1);

    pub struct Conexion {
        salida: Option<Sender<Vec<u8>>>,
        entrada: Receiver<Vec<u8>>,
        estado: Arc<Mutex<Estado>>,
    }

    impl Conexion {
        /// Abre la conexión con `url` (`ws://equipo:puerto`) en un hilo aparte.
        pub fn abrir(url: &str) -> Self {
            let (tx_salida, rx_salida) = mpsc::channel::<Vec<u8>>();
            let (tx_entrada, rx_entrada) = mpsc::channel();
            let estado = Arc::new(Mutex::new(Estado::Conectando));
            let (url, est) = (url.to_string(), estado.clone());
            let poner = move |e: Estado| {
                if let Ok(mut g) = est.lock() {
                    *g = e;
                }
            };
            std::thread::Builder::new()
                .name("red".into())
                .spawn(move || {
                    let motivo = match conectar(&url) {
                        Ok(mut ws) => {
                            poner(Estado::Abierta);
                            bucle(&mut ws, &rx_salida, &tx_entrada)
                        }
                        Err(e) => format!("no se pudo conectar con {url}: {e}"),
                    };
                    poner(Estado::Cerrada(motivo));
                })
                .expect("crear el hilo de red");
            Self {
                salida: Some(tx_salida),
                entrada: rx_entrada,
                estado,
            }
        }

        /// Envía un mensaje (en cola hasta que se abra).
        pub fn enviar(&mut self, bytes: Vec<u8>) {
            if let Some(s) = &self.salida {
                let _ = s.send(bytes);
            }
        }

        /// Lo recibido desde la última vez.
        pub fn recibir(&mut self) -> Vec<Vec<u8>> {
            self.entrada.try_iter().collect()
        }

        pub fn estado(&self) -> Estado {
            self.estado
                .lock()
                .map_or(Estado::Cerrada("estado perdido".into()), |e| e.clone())
        }
    }

    impl Drop for Conexion {
        /// Al soltar el canal de salida, el hilo cierra la conexión y termina.
        fn drop(&mut self) {
            self.salida = None;
        }
    }

    fn conectar(url: &str) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String> {
        let (ws, _) = tungstenite::connect(url).map_err(|e| e.to_string())?;
        if let MaybeTlsStream::Plain(s) = ws.get_ref() {
            // Los mensajes son pequeños y cada paso cuenta: sin esperar a juntarlos.
            let _ = s.set_nodelay(true);
            // Sin bloquear, en vez de leer con tiempo límite: en Windows, un `recv` que agota su
            // tiempo deja el socket en un estado indeterminado (`SO_RCVTIMEO`) y la conexión acaba
            // cayendo.
            s.set_nonblocking(true).map_err(|e| e.to_string())?;
        }
        Ok(ws)
    }

    /// Envía lo que haya y lee lo que llegue hasta que se cierre la conexión o se suelte la
    /// [`Conexion`]. Devuelve el motivo del cierre.
    fn bucle(
        ws: &mut WebSocket<MaybeTlsStream<TcpStream>>,
        salida: &Receiver<Vec<u8>>,
        entrada: &Sender<Vec<u8>>,
    ) -> String {
        loop {
            let mut ocupado = false;
            loop {
                match salida.try_recv() {
                    Ok(b) => {
                        ocupado = true;
                        // Lo que no cabe en el socket queda en la cola de tungstenite.
                        if let Err(e) = ws.write(Message::binary(b)) {
                            return format!("al enviar: {e}");
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        // Se despide, esperando como mucho un segundo a que salga.
                        let _ = ws.close(None);
                        let t0 = std::time::Instant::now();
                        while t0.elapsed() < Duration::from_secs(1) {
                            match ws.flush() {
                                Err(tungstenite::Error::Io(e))
                                    if e.kind() == io::ErrorKind::WouldBlock =>
                                {
                                    std::thread::sleep(ESPERA);
                                }
                                _ => break,
                            }
                        }
                        return "cerrada por el cliente".into();
                    }
                }
            }
            match ws.flush() {
                Ok(()) => {}
                Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return format!("al enviar: {e}"),
            }
            match ws.read() {
                Ok(Message::Binary(b)) => {
                    ocupado = true;
                    if entrada.send(b.to_vec()).is_err() {
                        return "cerrada por el cliente".into();
                    }
                }
                Ok(Message::Close(c)) => {
                    return c.map_or("cerrada por el servidor".into(), |c| {
                        format!("cerrada por el servidor: {}", c.reason)
                    });
                }
                Ok(_) => ocupado = true,
                Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(tungstenite::Error::ConnectionClosed) => return "cerrada".into(),
                Err(e) => return e.to_string(),
            }
            if !ocupado {
                std::thread::sleep(ESPERA);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use js_sys::{ArrayBuffer, Uint8Array};
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    use web_sys::{BinaryType, CloseEvent, Event, MessageEvent, WebSocket};

    use super::Estado;

    struct Compartido {
        entrada: VecDeque<Vec<u8>>,
        estado: Estado,
    }

    pub struct Conexion {
        ws: Option<WebSocket>,
        compartido: Rc<RefCell<Compartido>>,
        /// Lo enviado antes de que se abra.
        pendientes: Vec<Vec<u8>>,
        _mensaje: Closure<dyn FnMut(MessageEvent)>,
        _abierta: Closure<dyn FnMut(Event)>,
        _cerrada: Closure<dyn FnMut(CloseEvent)>,
        _error: Closure<dyn FnMut(Event)>,
    }

    impl Conexion {
        /// Abre la conexión con `url` (`ws://equipo:puerto`).
        pub fn abrir(url: &str) -> Self {
            let compartido = Rc::new(RefCell::new(Compartido {
                entrada: VecDeque::new(),
                estado: Estado::Conectando,
            }));
            let c = compartido.clone();
            let mensaje = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
                if let Ok(buf) = e.data().dyn_into::<ArrayBuffer>() {
                    c.borrow_mut()
                        .entrada
                        .push_back(Uint8Array::new(&buf).to_vec());
                }
            });
            let c = compartido.clone();
            let abierta = Closure::<dyn FnMut(Event)>::new(move |_| {
                c.borrow_mut().estado = Estado::Abierta;
            });
            let c = compartido.clone();
            let cerrada = Closure::<dyn FnMut(CloseEvent)>::new(move |e: CloseEvent| {
                let mut c = c.borrow_mut();
                if !matches!(c.estado, Estado::Cerrada(_)) {
                    c.estado = Estado::Cerrada(format!("cerrada ({}) {}", e.code(), e.reason()));
                }
            });
            let c = compartido.clone();
            let u = url.to_string();
            let error = Closure::<dyn FnMut(Event)>::new(move |_| {
                c.borrow_mut().estado = Estado::Cerrada(format!("error de la conexión con {u}"));
            });
            let ws = match WebSocket::new(url) {
                Ok(ws) => {
                    ws.set_binary_type(BinaryType::Arraybuffer);
                    ws.set_onmessage(Some(mensaje.as_ref().unchecked_ref()));
                    ws.set_onopen(Some(abierta.as_ref().unchecked_ref()));
                    ws.set_onclose(Some(cerrada.as_ref().unchecked_ref()));
                    ws.set_onerror(Some(error.as_ref().unchecked_ref()));
                    Some(ws)
                }
                Err(e) => {
                    compartido.borrow_mut().estado =
                        Estado::Cerrada(format!("no se pudo conectar con {url}: {e:?}"));
                    None
                }
            };
            Self {
                ws,
                compartido,
                pendientes: Vec::new(),
                _mensaje: mensaje,
                _abierta: abierta,
                _cerrada: cerrada,
                _error: error,
            }
        }

        /// Envía un mensaje (en cola hasta que se abra).
        pub fn enviar(&mut self, bytes: Vec<u8>) {
            self.pendientes.push(bytes);
            self.vaciar();
        }

        /// Envía lo pendiente si ya está abierta.
        fn vaciar(&mut self) {
            if self.pendientes.is_empty() || self.estado() != Estado::Abierta {
                return;
            }
            if let Some(ws) = &self.ws {
                for b in self.pendientes.drain(..) {
                    if let Err(e) = ws.send_with_u8_array(&b) {
                        self.compartido.borrow_mut().estado =
                            Estado::Cerrada(format!("al enviar: {e:?}"));
                        break;
                    }
                }
            }
        }

        /// Lo recibido desde la última vez.
        pub fn recibir(&mut self) -> Vec<Vec<u8>> {
            self.vaciar();
            self.compartido.borrow_mut().entrada.drain(..).collect()
        }

        pub fn estado(&self) -> Estado {
            self.compartido.borrow().estado.clone()
        }
    }

    impl Drop for Conexion {
        fn drop(&mut self) {
            if let Some(ws) = self.ws.take() {
                ws.set_onmessage(None);
                ws.set_onopen(None);
                ws.set_onclose(None);
                ws.set_onerror(None);
                let _ = ws.close();
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    /// Espera hasta que `f` dé algo, como mucho 5 s.
    fn esperar<T>(mut f: impl FnMut() -> Option<T>) -> T {
        let t0 = Instant::now();
        loop {
            if let Some(v) = f() {
                return v;
            }
            assert!(t0.elapsed() < Duration::from_secs(5), "tiempo agotado");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn eco_por_websocket() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let puerto = l.local_addr().unwrap().port();
        let servidor = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut ws = tungstenite::accept(s).unwrap();
            // Devuelve cada mensaje al revés hasta que se cierre.
            while let Ok(m) = ws.read() {
                if let tungstenite::Message::Binary(b) = m {
                    let mut v = b.to_vec();
                    v.reverse();
                    ws.send(tungstenite::Message::binary(v)).unwrap();
                }
            }
        });
        let mut c = Conexion::abrir(&format!("ws://127.0.0.1:{puerto}"));
        // Lo enviado antes de abrirse espera.
        c.enviar(vec![1, 2, 3]);
        c.enviar(vec![4]);
        let mut recibido = Vec::new();
        esperar(|| {
            recibido.extend(c.recibir());
            (recibido.len() == 2).then_some(())
        });
        assert_eq!(recibido, [vec![3, 2, 1], vec![4]]);
        assert_eq!(c.estado(), Estado::Abierta);
        drop(c);
        servidor.join().unwrap();

        // Sin servidor, se cierra con el motivo.
        let c = Conexion::abrir(&format!("ws://127.0.0.1:{puerto}"));
        esperar(|| matches!(c.estado(), Estado::Cerrada(_)).then_some(()));
    }
}
