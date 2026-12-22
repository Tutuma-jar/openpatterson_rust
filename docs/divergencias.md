# Divergencias conscientes respecto al original

Lo que se hace distinto a propósito: qué cambia, por qué y, si aplica, cómo volver a lo del original.
Las funciones y direcciones son las del decomp (`moh99_decomp`).

## Imagen

- **Profundidad por píxel en vez de tablas de ordenación.** El original ordena los polígonos con
  tablas de ordenación (OT) por la profundidad media de cada uno, y los modelos con su propia tabla
  desde `zMin` (`RenderObj_DrawSkinMesh`). Aquí hay un búfer de profundidad (`Depth32Float`, Z
  invertida), así que no se ven los cruces mal ordenados del original. Lo semitransparente se dibuja
  después de lo opaco y sin escribir profundidad.
- **Texturas con la perspectiva corregida y vértices con subpíxel.** La GPU de la PS1 interpola las
  UV en pantalla (afín) y redondea los vértices a píxeles enteros: las texturas se deforman y la
  geometría tiembla. Aquí la interpolación es la de la GPU moderna. El téxel sí se elige como en la
  PS1: UV enteras, limitadas a la caja de la cara y decodificadas de la VRAM con su página y su
  paleta.
- **Sin tramado (dithering).** El color sale con los 5 bits por canal de la PS1, sin la trama que la
  GPU aplica a las caras con Gouraud.
- **Recorte por el plano cercano.** El original descarta el triángulo entero si un vértice queda
  detrás de la cámara (en los modelos, `vz < 0`); aquí se recorta en el plano cercano.
- **Pantalla ancha.** El campo de visión vertical es el del original (240 líneas con la proyección
  0x190); a más de 4:3 se ve más a los lados.
- **El HUD, en el 4:3 central.** El HUD del original es una pantalla de 512 × 240
  (`Panel_Create(0, 0, 0x200, 0xF0, …)`) que la tele muestra a 4:3. Aquí ese 4:3 se ajusta a la
  ventana (todo el alto; todo el ancho si es más estrecha) y se centra (`render::HudViewport`): en
  pantalla ancha el mundo llega a los bordes pero las esquinas del HUD se quedan donde caerían en una
  tele 4:3, con la mira en el centro y sin estirar nada. Llevarlas a los bordes sería cambiar el
  origen de las primitivas de cada esquina, no el pase 2D.

- **El arma en primera persona** se dibuja en una pasada propia después del mundo, con la profundidad
  limpia (en el original, su OT empalmada en la casilla 1), y con x e y escaladas en el espacio de la
  vista a la proyección de las manos (0x85 en vez de 0x190, lo mismo que proyectarla aparte). De
  `Player_UpdateAim` solo se toma lo que el retroceso la sube: el arma no gira hacia el blanco trazado
  contra el escenario y los objetos, no se retrasa al girar y no se suelta con `PL_ANIM_NO_AIM`.
  Durante la cámara de la muerte se dibuja delante de ella con su animación de muerte hasta que acaba
  (`PL_DEATH_FADE_OUT`); en el original su matriz (`Gte_SetPlayerMatrix` en `CAM_ANIM`) usa una
  traslación sin iniciar y no se sabe dónde cae en pantalla.
- **La niebla** es la del original en el vértice: la de los compartimentos lineal desde `fogDist`
  (`Compartment_DrawPolys`, sin niebla en los triángulos que se parten o que no pasan de `fogDist`) y
  la de los modelos con DPCT desde el punto de cada cara que toma el original (el tercer vértice, o el
  último vértice proyectado de la malla de un personaje) y con la proyección en curso (el zum, o 0x85
  en las manos). La GPU interpola el color entre los vértices, no cada píxel como la PS1.
- **Los colores sin textura** salen con 8 bits por canal; en la PS1 el búfer es de 15 bits. Solo el
  cielo (el degradado y las estrellas) se trunca a 5 bits como allí.
- **Las marcas de bala** se adelantan 1,5 unidades por su normal para quedar por delante de la
  pared; el original las adelanta 0x23 en la tabla de ordenación (`Decals_Draw`). Se ven igual de
  pegadas, pero se cruzan de otra forma con los polígonos cercanos.
- **La aguja del HUD** se coloca suponiendo el centro de la pantalla en (256, 120), el desplazamiento
  del GTE que no se ve en `HitIndicator_SetQuad`.
- **La luz dinámica no quema.** La de las explosiones, los cohetes y el V2 se suma a los colores de los
  compartimentos como en `CompTri_Shade` (1 − d² / radio², hasta 255, antes de la niebla), pero en el
  vértice y en la GPU, no por triángulo. En el fotograma en que nace una explosión (`g_DynLightOn`) el
  original además oscurece para siempre los colores de los vértices a su alcance (hasta 1/8 en el
  centro, una vez por cada triángulo que comparte el vértice); aquí las paredes no se quedan
  quemadas.
- **Las chispas y las estelas** se abren en píxeles de la pantalla del original (240 líneas, la x a
  1,6), con el ancho llevado al mundo a la profundidad de cada extremo, y se cortan por la
  profundidad de su punta (`Sparks_Draw`, `Burst_Draw`); la GPU no redondea sus esquinas a píxeles.

## Mundo

- **Se dibuja el nivel entero.** El original carga y dibuja los compartimentos (TSP) según dónde está
  el jugador y recorta con las máscaras de cada nodo (`mask0`/`mask1`). Aquí se cargan todos los
  compartimentos del nivel y se dibujan todos: hoy sobra potencia y así se recorre el nivel con la
  cámara libre sin huecos. Los choques también miran todas las zonas, y no solo las activas
  (`Floor_ListZones`, `Walls_ListZones`, `Zones_Collect`). El escenario tampoco se recorta por distancia: la niebla lleva al color del
  fondo como en el original, pero lo que queda más allá se sigue dibujando. Los modelos sí se dejan de
  dibujar más allá de `viewDist` (`Obj_BoundsInView`); los bordes de la pantalla y el plano cercano los
  recorta la GPU, y la malla de un personaje no se descarta entera a 0x8000 de profundidad ni con un
  vértice fuera del alcance de la pantalla de la GTE.
  Lo mismo vale para el choque: el suelo, los rayos y las paredes miran todas las zonas del nivel, en
  el orden del fichero, y no solo las de los compartimentos cargados en el orden en que se cargaron
  (`Zones_Collect`, `Walls_ListZones`). Lejos del jugador un soldado choca con paredes y pisa suelos
  que el original no tendría cargados, y en un empate entre zonas puede ganar otra.
- **Los vértices animados de un modelo** (`vertFile`) se leen aparte: su número, su extensión y su caja
  no pasan a la definición del modelo ni se escalan, como hace `ObjDef_RelocVerts`. Ningún modelo del
  disco los trae.

## Cielo

- **Color de las estrellas.** `Stars_Init` lo lee de más allá del final de su tabla (casi siempre son
  las propias coordenadas de las estrellas); aquí es un blanco azulado de brillo al azar.
- **Degradado sin bandas por debajo.** Con el cabeceo al máximo quedan 7 bandas y la de arriba del
  todo no se calcula: el original repite la del fotograma anterior; aquí, el último color.
- **Las estrellas** son un píxel de la pantalla de 512 × 240 puesto en el mundo a su distancia: al
  cabecear o girar mucho se deforman algo, como no hace un `TILE_1`.
- **Los relámpagos de la misión 2, nivel 3** (`Sky_FillGradientAlt`) usan un generador aparte: en el
  original gastan el `rand` de la partida en cada fotograma. Su trueno suena para el jugador, pero los
  soldados no lo oyen.

## Poses

- **Articulaciones fuera de la pose.** `Skin_TransformBones` deja pasar la articulación igual al
  número de articulaciones (lee un cuaternión de más) y el grupo de vértices igual al número de
  grupos. Aquí las dos cortan ese hueso como las mayores. Los grupos de vértices de los huesos que no
  se recorren (`DrawSkinMesh`) toman en el original lo que dejó el anterior en su puntero; aquí se
  saltan. Ningún modelo del disco llega a ninguno de estos casos.
- **Las piezas sin niebla ni colores animados** (`DrawPartTris`) toman en el original el color y el
  código de lo que hubiera en el búfer de primitivas; aquí, los del modelo. Tampoco se oscurece ni se
  vuelve translúcida una pieza por su `alpha` (`RenderObj.alpha` distinto de 0x80): nada la cambia en
  los accesorios del disco.
- **Entre dos pasos se interpola la pose.** El original dibuja una pose por paso de lógica, a 30 por
  segundo. Aquí el dibujo va a la frecuencia de la pantalla. Igual que la cámara y los cuerpos, los
  soldados, los perros y el arma en primera persona se dibujan a medio camino entre la pose del paso
  anterior y la del actual: cada cuaternión va en línea recta por el camino corto, con su longitud, y
  la raíz también en línea recta. En cada paso la pose es la del original, con su mezcla de 4
  fotogramas al cambiar de animación.
- **Entre dos pasos se interpolan también** los objetos del escenario (las puertas que se mueven, el
  objeto que gira, la ametralladora fija con su retroceso), en posición y en cada ángulo por el camino
  corto, y las granadas y los cohetes en vuelo, en línea recta desde donde estaban al empezar el paso
  (la granada gira con la vida que le quedaba). Sin un paso nuevo (en la pausa, o en red mientras no
  llegan) no hay nada entre lo que interpolar: se dibuja el estado del último paso.
- **La pose de los soldados y perros se calcula en cada paso**, se vean o no. En el original
  `Obj_PoseSkeleton` solo corre al dibujar, así que una mezcla que arranca fuera de la vista parte de
  la última pose dibujada, que puede ser de hace muchos pasos; aquí parte de la del paso anterior. El
  arma en primera persona sí la calcula solo cuando se dibuja. Fuera de las mezclas, la raíz es la del
  fotograma; en el original es la que dejó `Obj_ApplyAnimMotion` al avanzar el fotograma, la misma
  salvo justo tras una mezcla.

## Simulación

- **Dos generadores aleatorios.** El original tiene uno solo, el `rand` de PSY-Q, y lo usan a la vez
  la lógica, el dibujo (`Sky_DrawStars`, `Stars_Init`) y el sonido, así que lo que se dibuja cambia la
  partida. Aquí la simulación lleva el suyo en el estado y lo cosmético usa otro, con la misma
  fórmula. `Stars_Init` sí gasta el de la partida al cargar (sus 511 números, `sim::cielo`), pero las
  estrellas que se ven salen del cosmético. Siguen sin gastar el de la partida el tono y el volumen al
  azar de los sonidos (`Sound_StartVoice`, `Sound_Play`: también el tono del sonido de sacar el arma al
  volver a la vida, `Player_SelectWeapon`, el del grito al morir y el de los golpes del cuerpo al caer)
  y el parpadeo de `Sky_DrawStars`, que en el
  original toma un número por estrella visible en cada fotograma. También son cosméticos el sitio de
  las chispas (`Sparks_Create`) y el giro de las nubes de polvo de los impactos (`DustPuff_Add`), que en el original salen del `rand` común. El humo, el
  estallido y la luz del V2, en cambio, corren en la simulación con el de la partida, como en el
  original.
- **El jugador se mueve antes que los soldados.** En `Obj_UpdateAll` hay una sola lista: la cámara,
  los objetos del más nuevo al más viejo (todos entran tras la cámara, `ObjList_InsertAfterCamera`),
  la escena, el jugador y los proyectiles. Aquí se va por clases: primero los jugadores (su arma
  incluida), luego los soldados y los perros y luego los objetos del escenario, estos dos del más
  nuevo al más viejo como en la lista, pero sin mezclarse entre ellos. Los soldados y los perros ven a
  los jugadores como estaban al empezar el paso, que es como los ven en el original, donde el jugador
  se mueve después. Los proyectiles de los jugadores (`Player_UseWeapon`) sí se crean después de los
  soldados, así que los números al azar del disparo salen en el mismo orden que en el original; cambia
  el de los que gastan la animación del arma y la cámara de la muerte, y el de un soldado frente a un
  objeto del escenario más nuevo que él. Con la ametralladora fija, que en el original se mueve antes
  que el jugador, el jugador subido se coloca con el giro y el cabeceo que tenía el arma al empezar el
  paso (su posición y su `ctl.yaw` van un paso por detrás), y el arma se sabe llevada (`GVAR_MANNED`)
  un paso antes.
- **Borrado inmediato y huecos de la tabla.** El original marca el objeto borrado y vacía su hueco
  en el tiempo libre del fotograma (`Handle_MarkForDelete`, `Handle_DeleteMarked`); hasta entonces su
  handle aún da el objeto. Los huecos nuevos van al final hasta 0x100 y luego al primero libre, con
  una generación global. Aquí se borra en el acto, cada alta va al primer hueco libre y la generación
  es de cada hueco. Con huecos reutilizados, lo que recorre la tabla en orden (el avance de las
  animaciones sueltas, lo que sueltan los muertos) va en otro orden que el de creación; el original
  se quedaba sin handles válidos a partir del objeto 65 536 creado en un nivel, y aquí no. Además
  `ObjFromHandle` e `inl_ObjFromHandle` no miran la generación: un handle caducado cuyo hueco ya tiene
  otro objeto da ese objeto, y aquí ninguno (`Tabla::get`). En los 22 escenarios del oráculo no pasa
  nunca (`tools/nativo/parches/t1_handles.txt`).
- **Sin el montón de la consola.** La memoria es la de Rust: no hay `InitHeap`, `HeapAlloc` ni `free`, ni
  la memoria libre (`g_HeapFree`) que el original lee con el truco de fuego rápido para la espera entre
  disparos (`player.c:1787`). Aquí esa memoria es fija, 49 KB (`armas::MEMORIA_LIBRE_KB`): en el nativo,
  los primeros 600 pasos de los 24 niveles van de 49 KB (2_2) a 149 KB (2_1), siempre 35 o más, así que
  la espera queda en su cuarta parte como en el original. Con menos, el original la dejaba en la mitad
  de 30 a 34 KB, igual de 20 a 29 y en el cuádruple con menos de 20 (de 20 en adelante, nunca por debajo
  de ±1); aquí nunca.
- **Semilla de la grabación.** El original siembra una vez con `srand(g_TitleCount)` en `Shell_Init`,
  un número que depende de lo pulsado en los menús, y el estado sigue corriendo entre niveles. Aquí
  cada partida empieza con la semilla de su arranque (`--semilla`, 1 por defecto) y la grabación la
  guarda; desde ahí, como en el original, el estado sigue corriendo en la vida nueva y al pasar de
  nivel.
- **Nada depende del tiempo de CPU.** El original hace en el tiempo libre de cada fotograma
  (`Frame_IdleWork`) el trabajo que le da tiempo: mensajes, cola de entidades, carga de
  compartimentos; y `MSG_TICK` de los guiones cuenta interrupciones de VSync (`g_VSyncTicks`). Aquí
  todo eso irá por paso de lógica y en cantidad fija.
- **Comandos de acción, no de botón.** Cada jugador manda acciones (`CTL_*`), ejes y giros por paso,
  no el estado del mando; la traducción del mando o del teclado (`CtlLoadScheme`) queda fuera de la
  simulación. Las opciones de control de cada jugador (el esquema 0 a 5, la vista del revés, FAST AIM,
  ZOOM AIM y la ayuda al apuntar: lo que `PlayerApplyOptions` lleva al nivel) van en el arranque
  (`OpcionesPartida.mandos`); sin ellas, las de serie del original (`Opts_SetDefaults`: el esquema 1, sin
  invertir, sin FAST AIM ni ZOOM AIM, con la ayuda). La aplicación manda las del jugador 1 de la partida de la
  shell (y el 5 con `mando=digital`, que no se puede cambiar a media partida: el original vuelve a aplicar las
  opciones al cambiar de mando, `optionsWait`); el teclado y el ratón no siguen el esquema ni la vista del
  revés. El ratón gira por ángulos, sin la curva ni la zona muerta de un stick; gira siempre la vista, sin
  mover la mira ni frenarse con un enemigo debajo. Los disparadores de botones de
  los programas de animación (`Obj_CheckAnimTriggers`) miran los botones que darían en su esquema
  las acciones del jugador 0 en este paso y en el anterior. Los de los objetos también: el original
  mira el mando del jugador que maneja el objeto.

## Jugador y colisiones

- **El suelo con varias zonas** (research BY1). `World_FloorAt` compara la `y` del punto en 16.16 con
  alturas enteras, así que donde se solapan zonas gana el suelo más alto por encima del origen, o la
  última zona. Aquí se compara en unidades, que es lo que buscaba: el suelo más cercano por debajo.
  El suelo del módulo de colisión (`Coll_WorldFloorAt`: lo que sueltan los soldados y el borde que
  vigilan al moverse) sigue su propia regla, como el original: el más bajo de las zonas.
- **Las paredes de los soldados con dos zonas.** Los que bordean paredes (`AI_WALLS`) recogen los
  planos cercanos de cada zona activa y luego prueban cada plano `i` con el triángulo
  `g_WallHits[i]` (`Obj_SlideOnWalls`). `Walls_CollectTris` llena `g_WallHits` con el índice dentro de
  la zona que recoge, así que con dos zonas cerca el plano `i` se prueba con el triángulo de otra zona,
  o con uno que quedó de una recogida anterior. Aquí cada plano se prueba con su triángulo.
- **El rebote de la granada en una pendiente.** El original rebota el rumbo en planta: refleja el eje
  z del objeto, sin altura, en la normal del choque (`sa − 2(sa·n)n` en x y z, `Projectile_OnCollide`)
  y sigue con su rapidez. Aquí se refleja la velocidad entera y el rumbo sale de ella. En una pared
  vertical y en el suelo plano da el mismo rumbo; en una pendiente, la altura de la velocidad también
  cuenta.
- **La mira y el orden de los objetos.** La mira del jugador (`Player_UpdateAim`) recorre
  `g_pObjectList`, donde el último objeto creado va el primero (`ObjList_InsertAfterCamera`) y los
  jugadores al final. El soldado o el perro que es el más cercano hasta entonces marca la mira de
  enemigo, así que con un soldado detrás de una caja la marca sale solo si el soldado va antes en la
  lista. Aquí no hay una lista única: los soldados y los perros, los objetos del escenario y los
  jugadores viven en tablas aparte y no se guarda en qué orden se crearon unos respecto a los otros. La
  mira los mira en ese orden (soldados y perros, objetos, jugadores), que da lo mismo que el original
  cuando el soldado se creó después que la caja, lo normal con los que salen por guion. El blanco al que
  van las balas no depende del orden: es el del objeto más cercano. En dos jugadores la marca la pone
  el otro jugador, que va al final en el original y aquí, así que ahí el orden es el mismo. Entre los
  jugadores se sigue también el momento: en el original cada jugador entra delante de los anteriores
  (el 1 delante del 0) y mira antes de moverse y de correr el programa de su arma, así que ve a los de
  número menor como al empezar el paso y a los de número mayor ya actualizados; aquí igual
  (`Mundo::candidatos_mira`).
- **Las balas contra soldados y jugadores.** El original toca primero los objetos cuya esfera de
  límites corta la recta del tramo de la bala (`Obj_TraceFromPrev`), del más cercano al más lejano
  por la distancia aproximada al centro de esa esfera (`OBJ2_FIRST_HIT`), y en cada uno busca la
  pieza (`Obj_RayPartsFromPrev`). Aquí no se mira la esfera: se busca la pieza en todos y gana la
  pieza más cercana. Solo cambia algo con dos blancos en el mismo tramo o con una pieza que sale de
  la esfera.
- **Cámara sin retraso.** En el original la cámara sigue al jugador con un paso de lógica de retraso;
  aquí va en su ojo en el mismo paso y se interpola entre pasos para que vaya suave a más de 30
  fotogramas por segundo.
- **Ejes analógicos lineales.** Un stick a medias da una velocidad proporcional, sin la curva del
  mando del original y con una zona muerta fija del 20 % en vez de su calibración de serie (la de
  la shell no llega al nivel tampoco en el original; eso es de la
  traducción del mando, fuera de la simulación). Al tope da lo mismo que el original con su
  calibración de serie, 255/256 de la escala (el final de la curva), y sin rampa. La rampa de
  `CtlDigitalUpdate` es la de los botones (la cruceta, L1 y R1), como en el original: en el comando,
  ±127 es un botón y el stick llega a ±126 (`mando::STICK_MAX`).
- **Los trucos de salto y de daño se ponen en cualquier momento.** `PlayerApplyOptions` mira la
  combinación (L1, L2, R1, R2 y triángulo con arriba, o equis con abajo) solo cuando aplica las
  opciones: al crear al jugador o al cambiar el mando de digital a analógico. Aquí llega como dos
  acciones y basta mantenerla en cualquier paso; como en el original, dura hasta acabar el nivel.
- **La vibración del mando** se pide en la simulación (`PadSetVibration`) y la cuenta la aplicación
  (`PadRead`) una vez por paso de lógica; las explosiones hacen vibrar el mando de cada jugador
  cercano, no solo el del primero.
- **El cuerpo del jugador no gira hacia la mira.** En el original, en los modos en que corre
  `Player_UpdateAim` (los de tiro a tiro y automática, apuntando o no: 0, 1, 7 y 8), el cuerpo y el
  arma (`obj->rot`) giran hacia el punto de la mira con `obj->spin` y los desvíos `yawOff` y `pitchOff`,
  y el jugador anda según ese giro del cuerpo (en LEVEL2P se ve en la corrida `dig_12_5` de T9, paso
  893); la vista (`PlayerCtl.yaw` y `pitch`) es la que mueve el mando, y en los demás modos el cuerpo la
  copia. Aquí el jugador solo tiene la vista: su `rot.y` es la guiñada de la vista, anda según ella y la
  boca del arma de la que salen las balas se saca con ella. El
  oráculo compara la vista (`PlayerCtl.yaw` módulo una vuelta: el original la acumula sin dar la
  vuelta) y no el `rot.y` del cuerpo. Lo que los soldados leen de la matriz del jugador (hacia dónde
  saltan los cascos, `Ai_InSightsOf`, el lado del golpe) sale también de la vista. Muerto, el original
  copia en el cuerpo el giro entero de la cámara de la muerte (`Player_UpdateDead`, `obj->rot =
  cameraObj->rot`); aquí el cuerpo sigue su posición y su guiñada, y los soldados ven el cabeceo de la
  última vista: solo cambia hacia dónde salta un casco al que le da una bala del jugador ya muerto.
- **La mira ve a los soldados de antes de su paso.** En el original el jugador va el último en la lista
  de objetos y `Player_UpdateAim` corre al final de su `Player_Control`, cuando los soldados y los perros
  ya se han movido en ese paso. Aquí la mira (lo que frena el giro en el paso siguiente) se mira antes
  de mover a los soldados. Ponerla detrás no cambia ninguna de las primeras diferencias de las 23
  grabaciones del oráculo (T3).
- **El vaivén del ojo agachado** mira si la vista giró en el paso anterior, en los modos en que corre
  `Player_UpdateAim` (0, 1, 7 y 8; en los demás `Player_Control` deja `spin.y` a 0), en vez de
  `spin.y`, que aquí no existe (ver el anterior). En el original `spin.y` es lo que el arma gira ese paso
  hacia la mira: una unidad de vez en cuando, gire o no la vista. El port acierta cuando los dos
  coinciden: en las corridas de T9 `ojo_12_1` sí en los pasos 125 (modo 0) y 385 (modo 7), pero no en
  el 645 (modo 1: el original no gira el arma ese paso aunque la vista gira), ni en el 605 de
  `ojo_12_2` (modo 0). Es un paso del ojo de 10 unidades.
- **Escaleras de mano sin el sistema de volúmenes.** El original crea el objeto de la escalera cuando
  el jugador entra en la celda de su entidad (`Entity_OnPlayerEnter`) y lo borra al entrar en otra
  (`PendingEntity_Set`). Aquí la escalera se elige al entrar en su cilindro, con las mismas medidas.
- **Los objetos fijos están siempre.** El original crea los objetos al verlos y los borra al cabo de
  unos fotogramas fuera de la vista (`OBJ_DELETE_OFFSCREEN`); aquí sus cajas de choque existen desde
  el principio. Un `TYPE_PROP` a menos de 55 del suelo se pone en él desde el principio, como en el
  original, que lo escribe en la entidad (`Prop_Create`) y lo coloca después donde dice ella
  (`Obj_PlaceAtEntity`).
- **Entre jugadores se apartan como en la pantalla partida.** LEVEL no tiene más que un jugador; aquí
  se usa el `Player_OnTouch` de LEVEL2P: cuando sus esferas de límites se tocan, a menos de 300 en
  planta (la distancia aproximada de `inl_ApproxLen2`) los dos se separan por igual, más cuanto más
  cerca, hasta 50 por eje, sin frenarse. Lo resuelve el primero de cada pareja, como allí el jugador 1.
  Con los dos a menos de 1 en planta el original divide por 0; aquí la distancia cuenta como 1.
- **Las plataformas solo llevan al jugador.** `Obj_Collide` solo da si el objeto queda sobre algo o en
  el suelo, sin `ST_HIT_WALL`. El jugador que en la pasada de choques queda encima de la caja de un
  objeto va con él (`RIDE_ON`, `hParent`): cuando el objeto se mueve o gira, el jugador se mueve lo
  mismo y lo que lo lleva el giro alrededor de donde estaba el objeto (`RotMatrix`); su guiñada no
  gira, porque su mando la rehace. Como el jugador se mueve antes que los objetos, el arrastre se suma
  a su posición después de moverse, sin los choques con el escenario de `Obj_Move`: los arregla la
  pasada de choques. Los soldados y los perros no van encima de nada.
- **Modo vuelo.** Un modo de desarrollo que no está en el original (V): sin gravedad ni choques, a 24
  unidades por paso (×4 con Mayús).
- **Herramientas de desarrollo.** Además del vuelo, Retroceso devuelve al jugador a su punto de inicio,
  M pasa los objetos con esqueleto de un nivel sin guiones a su siguiente animación, F quita la niebla
  y N y B cambian al nivel siguiente o al anterior de todos los del disco. El original no tiene nada de
  esto (el mando solo da las acciones de `CtlLoadScheme`). Valen sin la shell (con `nivel`,
  `reproducir`, `video` o en red); en la partida que lanza la shell solo con `--desarrollo`, y N y B
  nunca, porque la campaña la lleva la shell.
- **Sin escala de objetos.** El original da a cada objeto la escala de su `ObjDef` (`obj->scale`,
  `objects.c:540`), que la orden de animación `QRY_SCALE` también cambia (`anim_cmd.c:684`), y
  `Obj_UpdateMatrix` la mete en su matriz con `ScaleMatrix` (`objects.c:270-271`). Esa matriz es la
  que usa `Obj_Collide` para girar la velocidad de lo que choca con un objeto que no es el jugador
  (`obj_collide.c:467-468`). Aquí la simulación no guarda escala: la matriz de los objetos es la de
  escala 1 (el giro y la posición), y solo el dibujo de la aplicación aplica la escala de la `ObjDef`.
  Se nota en el choque con el cohete (`ObjDef` 0x9EED43D5, escala 1,8 en diez niveles de la campaña)
  y en lo que cambie de escala con `QRY_SCALE`, que tampoco se dibuja.

## Combate

- **El punto de mira de las balas.** Como en `Player_UpdateAim`, la bala sale de la boca del arma
  (con la pose del arma de la simulación en ese paso) cuando la mira queda lejos y del ojo cuando queda
  cerca. El punto de mira se traza contra el escenario y lo acerca el objeto más cercano cuya esfera
  corta la recta (los objetos del escenario que se apuntan, los soldados, los perros y, en la partida, el
  otro jugador, que también marca la mira y frena el giro). El recorrido hasta la mira no choca con el
  escenario (`noCollide`), pero sí con los objetos, como en el original. La recta por la mira se saca
  con un ángulo por eje (la guiñada de la vista y el desvío de la mira), no con la vista invertida de la
  cámara (`Camera_BuildMatrix`, con los puntos de mira y de lado en unidades enteras), que el port no
  tiene exacta: en un giro difieren unas 4 unidades de guiñada (T9: `dig_12_2` 1162, `nivel_7_1` 134).
- **Los disparos van después de los choques.** En el original los proyectiles se mueven en
  `Obj_UpdateAll`, antes de `Obj_CollideAll`; aquí el paso del mundo hace los choques antes que los
  disparos y los proyectiles (`Mundo::paso`). Ninguna corrida del nativo lo distingue: en las de T9
  todos los golpes llegan después de que el port y el nativo se separen por otra causa.
- **La granada**, con física simplificada: cae con la gravedad del original (la suya, 3 por paso² y 10
  tras rebotar, más los 2 de `Obj_Move`, hasta 75 por paso), rebota en el triángulo que toca perdiendo
  un tercio y rueda (al menos a 30 por paso al empezar, a la mitad si choca rodando) frenando por el
  suelo, pero en línea recta con su velocidad, sin el rumbo y el reparto de `Obj_Move` entre paredes y
  suelo. Estalla a los 90 pasos (`Player_ThrowGrenade`) o si toca a alguien. La del jugador sale de
  la mano como en el original (`throwPoint` del modelo, unas 336 por delante del ojo, traída hacia el
  cuerpo si hay pared en medio), pero con la pose del arma de la simulación en ese paso, no con la
  del último dibujo.
- **Los soldados y las granadas.** Cada granada tiene una entidad que ven los programas de los
  personajes (tipo 0x13F3) y a la que mandan sus peticiones (orden 63); avisa una vez a los soldados
  y perros a menos de 1200 y pide al más cercano cogerla o tirarse al suelo, y entonces ya no estalla
  al tocar a nadie, como en el original (`Projectile_OnCollide`, `Grenade_HandleRequests`). El aviso
  llega con el choque con el que empieza a rodar o con el primero contra una pared ya rodando: aquí la
  granada que rueda sigue el suelo sin chocar con él. Al despedirla o devolverla sale con el giro del
  personaje y su rapidez en línea recta, sin el reparto de `Obj_Move`. Las búsquedas por tipo de los programas (`Obj_FindNearestOfType`, órdenes
  46 y 50) ven a los jugadores, los soldados, los perros, las ametralladoras fijas y las granadas, no a
  los demás objetos.
- **El giro con que se dibuja la granada** (`spin`, `spinVel`) va en la simulación y se sortea con el
  `rand` de la partida al lanzarla, despedirla o devolverla, como en el original. Al rebotar, el rumbo
  nuevo con el que se compara (`rot`) es el de la velocidad reflejada en planta, no el eje de su
  matriz reflejado a medias (`Projectile_OnCollide`), y la granada que rueda solo rebota contra las
  paredes (ver **Los soldados y las granadas**); se para cuando su rapidez no pasa del freno de ese
  paso, no cuando la deja por debajo de 0.
- **La explosión** hace daño 9 pasos, como en el original (el paso en que nace y sus 8 primeras
  actualizaciones: lo que tardan en crecer y mantenerse sus imágenes de fuego, que no depende del
  azar), y se ve 90; en el original se borra al apagarse su humo, que sí depende del azar (unos 86
  pasos). En dos jugadores, como en el original, la explosión da 100 de daño, que baja cada
  actualización hasta 0,5, partido por dos cada 128 de distancia en planta, y deja de hacer daño al
  acabar el fuego; el original lo acaba a las 25 o 31 actualizaciones según el azar de sus imágenes
  (que aquí no gasta la simulación) y aquí siempre a las 31.
- **Un golpe por blanco**: la bala da al blanco más cercano en su recorrido y a la primera pieza que
  toca; la explosión, a la primera pieza de cada blanco por paso.
- **El cohete que da en un soldado estalla una vez.** Tras `Projectile_OnTouch`, `Obj_CollideAll`
  llama también a `Projectile_OnDamage`, que con un proyectil que estalla crea otra explosión con su
  sonido; falta comprobar con el emulador si llega a pasar con el cohete. Con las balas sí se sigue:
  suenan dos veces a carne en un soldado.
- **Las piezas tocadas** (`touched`) se miran por pareja: el original las acumula de todos los
  choques del paso, y `Player_OnDamage` toma la primera pieza de golpe tocada del soldado aunque la
  tocara otro. Con una sola pieza de golpe, que es lo que llevan, da lo mismo.
- **La última marca de bala** (`g_LastDecalPos`, a menos de 16 de la cual no se pone otra) se
  conserva entre vidas como en el original; al empezar una partida no hay ninguna (en el original,
  lo que tenga esa memoria, sin comprobar).
- **`ratan2` sin disco.** La tabla de arcotangentes de libgte se lee del SLUS al cargar el nivel
  (`game::nivel::instalar_libgte`); `rsin`, `rcos`, `SquareRoot0`, `SquareRoot12`, `RotMatrix` y
  `RotMatrixYXZ` dan lo mismo que las del SLUS en todo el rango, también con negativos. Solo las
  pruebas que no abren el disco usan una arcotangente buscada en la tabla del seno, que puede diferir
  en una unidad.
- **Lo que sueltan los enemigos** no se borra al quedar fuera de la vista (`OBJ_DELETE_OFFSCREEN`,
  150 pasos).
- **Los centros de las piezas de golpe** de los enemigos se calculan al cargar, con las poses del disco,
  para cada fotograma de cada animación; el desplazamiento de la pieza se gira con `Quat_ToMatrix`.

## Enemigos y guiones

- **«El jugador» es el más cercano.** El original tiene un solo jugador (`g_pPlayerObj`), al que miran
  todas las consultas de los soldados, su fuego y sus granadas. Aquí cada soldado atiende al jugador
  vivo más cercano, y el jugador que guarda su programa (la variable 0x1F de su primera animación)
  pasa a ser ese mismo. Con un jugador es lo mismo que el original. El `NearestPlayer` de LEVEL2P
  mira la distancia exacta en planta, también a los muertos, y con empate se queda con el primero;
  allí no hay enemigos, así que nunca se usa. Aquí, la distancia aproximada en 3D y solo los vivos.
- **Se dan por dibujados.** `SYS_DRAWN` dice si la cámara dibujó al soldado en el fotograma anterior;
  la simulación no tiene cámara (y con varios jugadores no habría una), así que vale siempre 1. Por
  lo mismo, lo que les queda fuera de la vista antes de borrarse (`QRY_OFFSCREEN`) vale 0.
- **Los objetos que tapan la vista** (`OBJ2_BLOCKS_SIGHT`) no se miran al ver: solo el escenario.
- **Sin límite de soldados vivos.** El original deja vivos 5 como mucho (`g_MaxEnemies`, con colas de 4)
  y borra los que quedan fuera de la vista (`OBJ_DELETE_OFFSCREEN`); un guion que pide uno más lo pone en
  cola. Aquí se crean todos los que piden los guiones, en el momento, y no se borran por no verse.
- **La simulación coloca con la pose sin mezclar** el ojo de los soldados (lo que ven), la salida de
  sus disparos y sus granadas, y los acoples que sueltan (arma en la mano, casco, granada). Usa la
  pose del fotograma, sin la mezcla al cambiar de animación, porque esa mezcla se calcula al dibujar
  (`RenderObj_JointToWorld` y `Obj_JointPos` usan la del último dibujo). Los acoples que lleva puesto
  un soldado vivo sí se dibujan con la pose que se ve. Un soldado que aún no se ha dibujado nunca tiene
  en el original todas las articulaciones a 0, así que ve desde el origen de su matriz: sus pies o, en el
  paso justo después de nacer, el origen del mundo (`Entity_SpawnPosed` le hizo la matriz antes de
  colocarlo, con la traslación a 0); aquí ve desde la cabeza. En los vectores del nativo de T4 (`Ai_CanSee`, 1260 llamadas de 21 niveles) esto
  cambia lo que ve el soldado en 10: 5 con la pose mezclada y 5 sin dibujar (prueba `ai_can_see` de
  `tools/oraculo/tests/t4_m04.rs`).
  Lo mismo la cámara de la muerte: `Camera_FromAnim` toma las metas de su articulación de cámara en la
  pose del último dibujo (`Camera_PoseModel`); aquí, en la del fotograma que posó entonces, sin la mezcla.
  Antes de haberse posado nunca (el primer paso de la primera muerte), el original lee la pose a 0 y aquí
  se quedan los desplazamientos de la primera persona. En las 17 muertes de las grabaciones del nativo
  de T8 (2047 pasos) son los 13 primeros pasos de la primera muerte de cada una, sin posar (prueba
  `camera_update_muerte` de `tools/oraculo/tests/t8_m07.rs`); con la pose mezclada hay 8, en la segunda muerte de una
  grabación más larga del nativo (la de `agachado_5_3` entera, con la misma prueba).
- **Los mensajes, la alarma y las peticiones de un programa** (órdenes 63, 64, 72 y 73:
  `AnimCmd_RequestTo`, `AnimCmd_StateTo`, `Msg_SendMessageDirectly` de `AnimCmd_SendMsg`,
  `AnimCmd_Alarm`) se atienden al acabar el paso del soldado o el perro que los manda, no a media
  orden. Los que se mueven después ya los ven, pero el resto del programa del que los manda, en ese
  paso, todavía no. Las peticiones y los estados llegan a soldados, perros, jugadores, ametralladoras
  fijas y granadas; a los demás objetos no, porque los programas no los ven.
- **Lo que comparten los de un mismo modelo.** La tabla de disparadores del modelo
  (`Anim_SetTrigger`, `def->triggers`) y la probabilidad de cada programa (`AnimCmd_SetAnimChance`,
  `AnimDef.chance`) son en el original una sola para todos los objetos del modelo; aquí cada uno lleva
  la suya. Con los datos da lo mismo: todos escriben los mismos valores.
- **Más de 32 volúmenes en una celda.** `Obj_FindTriggers` marca cada volumen de la celda con
  `1 << n`, que en la consola es `n & 31`: del 32 en adelante pisan a los primeros. Aquí cuentan los 32
  primeros y el resto no. Solo pasa en la celda 124 de 5_4, hacia (−18100, 2900), con 34: en el
  original saltan de más las entradas y salidas de las entidades 132, 133 y 134 y la acción de la 98
  no responde; aquí funcionan.
- **Dos rarezas del intérprete que no se reproducen** (`Script_Run`), porque ningún guion del disco
  las usa: un operando con índice de 16 bits (órdenes 2 y 3) se lee bien, cuando el original lo
  lee de la dirección equivocada y se queda sin ámbito; y `==` entre dos cadenas compara su
  posición en el código, no su contenido (`strcmp`).
- **Órdenes y variables que no usa ningún programa.** Ningún programa de los 24 niveles usa estas, que
  se saltan o dan 0:
  - `Spawn`, `PadClearPrevious`, y `SetOnObj` sobre otro objeto o con `QRY_SCALE` (de sí mismo sí
    escribe la salud, los contadores de toques e invulnerabilidad y el radio de límites);
  - las órdenes de mundo en los objetos (3, 5, 6, 10, 18 y 31) y en la cámara de la muerte (34–37);
  - de las variables de sistema, en el arma la 0, 1, 4, 8, 9, 11, 13, 17 y 20, y misión, nivel y
    modelo; en los objetos la 3, 5, 7, 9, 13, 15, 17 y 20, y la 6 da 0 y no −1.

  De las banderas que el programa del arma pone al jugador cuentan `OBJ_BROKEN` (al morir),
  `OBJ2_CROUCHED` y `OBJ2_SEMITRANS`. La gravedad y el choque (`OBJ_GRAVITY`, `OBJ_COLLIDES`) los
  lleva el jugador por su cuenta.
- **La vida nueva no manda `MSG_REMOVED`** a los guiones de los objetos que borra. En el original,
  `InitNewLife` borra los objetos (`Obj_Delete`) con los mensajes aún en marcha, y sus guiones corren
  `MSG_REMOVED`; pero todo lo que hacen esos manejadores en los 24 niveles es mandar mensajes a la
  cola, borrar registros o preguntar (órdenes 1, 2, 7 y 12), y `MsgSys_Shutdown` lo vacía justo
  después. Aquí el mundo de la vida nueva se crea sin ellos: no cambia nada.
- **Los objetos rotos cuentan como muertos** (`ENT_DEAD`) para la alarma y los puntos de cobertura
  desde que se rompen: en el original cuentan al borrarse, y aquí sus programas no los borran.
- **Las explosiones de los guiones** (`Entity_SpawnEffect`) dañan como en el original, con el daño y
  el radio de pieza de cada efecto, y la grande (efecto 4) no alcanza a los jugadores. Como las de los
  proyectiles, tocan lo que está en su máscara sin mirar el orden de la lista de objetos (en el
  original, de una pareja manda la máscara del que va antes), y a los blancos (`TYPE_TARGET`) sin su
  esfera de límites.
- **Las fuentes de humo de los guiones** (efecto 2, `SmokeSource_Create`) echan humo como en el
  original, con el azar de la partida, pero todas antes que los objetos del escenario en cada paso (en
  el original se mezclan con ellos por orden de creación). Sus bocanadas cambian de imagen cada 5
  pasos de su vida, no cada 5 dibujos.
- **Los recogibles de mensaje** (clases 15–19) mandan su mensaje con su entidad como emisor: el objeto
  del recogible, que es el emisor en el original, aquí no existe.
- **Los objetos del escenario** (`PROP`, `ANIM_PROP`, `SOLID_PROP`, `V2`, `FIXED_GUN`…) los crean los
  guiones, como en el original, salvo en un nivel sin guiones, donde se crean todos al cargar. De sus
  programas de animación solo corren los sonidos, los mensajes (`SendMsgSelf`) y la clase de sus
  piezas (orden 12). El objeto que gira (tipo 0x1771) corre su programa en el modo del `var5` de su
  entidad, gira con sus variables 3 a 5 y se borra cuando la 6 baja de la 2, como en el original. Las balas que dan en un objeto se paran en la caja más cercana del tramo del paso, cortada por
  losas (`Caja::corte_cara`); el original, en `Projectile_OnTouch`, corta ese tramo con los planos de
  la caja (`Obj_TraceMove`, `Obj_TraceLine`) del primer objeto de la lista cuya esfera toca la de la
  bala, y deja la bala en el punto de corte con la normal del plano, salvo en las cajas invisibles (`TYPE_BOX`), que dañan y atraviesan.
  Las explosiones lo dañan, como en el original, si su esfera toca la de límites del objeto
  (`Obj_BoundsTouch`).
- **Los objetos que se borran** (`Obj_Delete`) salen de la lista en el momento; en el original se
  marcan y siguen hasta el final del fotograma. Lo que el guion hace después con ellos en el mismo
  paso va igual: su efecto sale en el sitio donde estaban (el guion 133 de las cajas de 2_2 se borra y
  luego pide su explosión), los mensajes que mandan pasan los filtros con su entidad (el guion 32 de
  2_3 se borra y luego avisa a la puerta con su etiqueta) y, si los borra su `MSG_HURT`, cuentan como
  rotos y sueltan lo suyo. Un mensaje directo a uno ya borrado no corre su guion.
- **La ametralladora fija** (`FIXED_GUN`) se monta, gira, cabecea y dispara como en el original
  (`Player_OnDamage`, `Player_UpdateMounted`, `FixedGun_Update`), con estas diferencias:
  - los soldados la encuentran (consulta 8 del tipo 0x1772) y le piden que pase a sus programas 2 y
    3 y que dispare o pare (orden 63, `AnimCmd_RequestTo`), y entonces dispara sola al jugador 0 como
    en el original; pero sus programas no corren la orden de conducta (`AnimCmd_SetBehaviour`, 47), y
    las peticiones le llegan siempre en el mismo paso, porque los soldados se mueven antes que los
    objetos del escenario (en el original depende de su orden en la lista de objetos); su instancia es
    su número entre las armas que existen, no el contador `g_FixedGunInstances`, que no baja al
    borrarse una (ningún programa del disco la busca por instancia, solo por cercanía);
    ninguna grabación llega a eso: en ninguna hay un arma creada mientras se mueven los soldados;
  - lleva una sola pieza de golpe, la primera del modelo, con una sola clase (que cambia su orden 12
    y vuelve a la de partida al arrancar otra animación);
  - no va encima de otro objeto (`RIDE_ON`): ni se borra cuando se va lo de debajo (`ST_GOT_OFF`) ni
    le quita y le devuelve `OBJ2_BLOCKS_SIGHT`, que la vista no mira;
  - si la lleva y no encuentra a nadie subido (el jugador murió subido), no dispara y la petición de
    soltarla sobrevive al borrado de tras su paso: su programa la ve en el siguiente y la suelta. En el
    original esa petición se pierde al acabar `onUpdate`, el arma se queda tomada para siempre y el
    disparo leería un jinete nulo;
  - la cámara montada se pone de golpe en la altura del ojo y del punto al que mira, sin el
    acercamiento de `Camera_StepOffsets`; el cabeceo del ratón sube ese punto lo que sube el ángulo a
    200 en planta.
- **El V2 vuela sin chocar con el escenario.** Cae como en el original (`V2_StartDive`, `V2_Update`):
  desde el punto 15000 por encima al otro lado de su meta, con el morro hacia ella, a 300 por paso en
  sus ejes, bamboleándose y con la guiñada girando 0xC8 por paso, así que baja en espiral y no en línea
  recta. Pero `Obj_Move` no lo choca con el suelo ni las paredes (lleva `OBJ_COLLIDES` y `OBJ_SCENE`
  en su máscara, v2.c:568-569); su programa lo hace estallar al marcar `ST_BUMPED` a 0x226 del suelo.
  Solo hay un V2, en 9_4, y su picado no sale en ninguna grabación ni en el nativo sin entrada (en
  3000 pasos no llega a `V2_StartDive`).
- **La consulta 46 no corre en los programas de los objetos.** En el disco solo la usa la
  ametralladora fija, para guardar al jugador y a sí misma (consultas 8 y 13); ningún objeto pregunta
  si ve a alguien (`Ai_HasLineOfSight`).
- **Al pasar de nivel y en la vida nueva** el paso sigue contando desde el anterior (el original empieza
  de nuevo): así una grabación sigue siendo una sola secuencia de pasos. Dentro de una misión cada arma
  empieza el nivel con la munición que le quedaba (`Progress_SaveWeapons`) y la salud vuelve a 128, como
  en el original sin código de medallas (con él, la shell lanza el nivel con la salud guardada,
  `OpcionesPartida::salud`).
- **La vida nueva** (`InitNewLife`) llega, como en el original, cuando se borra el fundido de la muerte
  (68 pasos después de que acabe la cámara de la muerte; sin ella, 0x78 más de negro), pero solo con
  un jugador: con varios, cada uno reaparece por su cuenta (ver **Red**). Los efectos que quedaban
  (explosiones, restos, chispas, la luz) se borran con ella, como los objetos en el original.
- **Las estadísticas del nivel** son del nivel entero, como en el original (`g_Level*`), aunque haya
  varios jugadores. Como allí, cuenta un acierto por proyectil del jugador que quita salud a un
  soldado o que hiere a un perro, un objeto o un blanco, y las explosiones heredan el arma de lo que
  estalla (aciertos y bajas con su arma).

## Pantallas

- **La pantalla de fin de nivel** (`Level_ShowEndScreen`) se ve 90 pasos (o hasta pulsar Intro, espacio
  o Esc) y su barra de carga crece en ese tiempo; en el original dura lo que tarda en cargarse el nivel
  siguiente. En red no sale: el nivel cambia en el mismo paso en todos los equipos.
- **Las imágenes fijas de carga de la shell** (`Shell_ShowStill`): el aviso legal al encender y la de
  misión nueva o fase siguiente al dejar la shell se quedan 90 pasos (o hasta pulsar Intro, espacio o
  Esc) entre sus fundidos; en el original duran lo que tarda en cargarse la shell o el nivel. La barra
  de la de misión crece en ese tiempo de 0x18 a 0xF1 en el color de `Shell_Exit`; allí crece a saltos
  (`Shell_Exit`, `LoadScene`, `Level_Run`). Al volver de un nivel, la de fin se apaga en 7 pasos con
  lo que acumula cada búfer, como si los cuadros de `Still_DrawFrame` (con la página y la CLUT 0 de un
  `g_Still` recién creado) no dibujaran nada, y antes no hay los pasos de barra de `Shell_StepBar`.
  Con `--pantalla` no sale el aviso legal.
- **La voz de la película de la misión** (opción 3 del título): el fundido empieza cuando calla o en
  la 42.ª vuelta, como en el original, pero «calla» es que el mezclador acabó la muestra. Sin salida de
  audio (o sin voz libre) cuenta como callada y el fundido empieza al paso siguiente.
- **La pausa al perder el foco.** Sin red, al cambiar de ventana, minimizarla u ocultar la pestaña se
  abre la pausa, como con START, en cuanto se pueda (no durante un fundido). En la consola no se puede
  perder el foco y la partida solo se para con START. Si la ventana deja de dibujarse sin perder el foco
  (tapada por otra), la lógica sigue sin dibujar (ver **Red**).
- **Un enlace roto** de una pantalla de la shell lleva al título; en el original deja la pantalla nula.
  Con los guiones del disco no pasa.
- **El azar de la shell** (los sonidos de ambiente del título y sus esperas, las frases de las
  evaluaciones y la foto de la zona más acertada, `Eval_ShowGunEval`) sale de un generador propio de la
  shell con semilla fija, no del `rand()` común de la libc, que el original siembra con `g_TitleCount`
  en `Shell_Init` y que sigue corriendo en los niveles; solo cambia qué sonido, espera, frase o foto
  toca.
- **Los vídeos** se leen sector a sector al ritmo que marca su audio XA (los sectores de audio por
  segundo por cada cuántos viene uno), no con la velocidad del lector de `MenuMovie.doubleSpeed`, que
  solo vale para los vídeos sin audio; el resultado es el mismo. Se muestra el último fotograma completo
  de cada paso y el audio se remuestrea a la salida. Con una imagen `.iso`, sin los sectores en bruto,
  los vídeos se saltan.
- **Los actores del título** (el empleado y el oficial) se proyectan e iluminan como en el original (el GTE en
  enteros), y sus triángulos salen iguales que los del nativo paso a paso, pero los pinta la GPU del port, no la
  de la consola: el relleno, la interpolación del color y de la textura entre vértices y el borde de cada
  triángulo pueden diferir en algún píxel. Del motor de modelos de la shell solo está lo que usan los datos del
  disco (las mallas GT3 de los dos títulos); los otros tipos de malla, el mapa de entorno y los modelos sueltos de
  las pantallas (`MenuModel`) no, porque ningún guion los usa (informe F8). La mezcla de luces tampoco, porque en el
  original es código muerto: `Model_Draw` llama a `Model_StepLightBlend`, pero nadie prepara `lightBlend` y sale
  siempre con -8 (model.c:526-538).
- **Los mandos en la shell**: el jugador 1 tiene el teclado y, si lo hay, su mando, así que el mando 1 está
  siempre conectado. Con dos mandos cada uno es el de su puerto; con uno solo, en el original es el del puerto en
  que esté, y aquí es del 1 salvo en las pantallas de dos jugadores (`m_play`, `m_uniform`, `m_multopt`) y, con el
  jugador 2 elegido, en las del mando (`m_ctrl`, `m_config`, `m_calib`), donde es del 2. Por eso en `m_play` el aviso
  de que falta un mando y la negativa al empezar (`PlayMenu_OnInput`, `g_PadType`) salen solo si no hay ninguno, y
  no si falta el del 1. En esas pantallas, si a alguien se le desenchufa el suyo, los que queden se reparten de
  nuevo. El tipo de los dos (`Pad_CheckMode`) lo dice el parámetro `mando`: sin él, un DualShock (la pantalla
  de control enseña la vibración y no calibrar), `analogico` el analógico sin modo DualShock (el único
  que se calibra) y `digital` el digital (ni una ni otra). El tabulador es SELECT (repetir en la
  calibración). Lo puesto en las pantallas del mando vale para el mando (esquema, invertir, ayuda,
  zoom, mira rápida y vibración de cada jugador); el ratón sigue como siempre. La calibración se guarda
  pero, como en el original, no llega al nivel (`PlayerApplyOptions` usa la de serie). El arnés del
  nativo no tiene DualShock (su `PadInfoMode` da 0): ese tipo solo se prueba en el port.
- **La galería con la serie de una medalla que ya no se tiene**: si al entrar en la galería la serie
  elegida es la de la medalla Medal of Honor (8) sin esa medalla, o la de DWI (9) sin la suya (se eligió
  antes en esta visita a la shell y luego se cargó otra partida o se empezó una nueva),
  `Gallery_IsSetLocked` mira `g_GameOpts.mis[g_Missions[set].slot].done` con `set` 8 o 9, fuera de las 8
  entradas de `g_Missions` (gallery_menu.c:61, `globals.h:6`): lee como `slot` los búferes del mando que la
  siguen (`g_PadBufs`, 0x80038DF0) y de ahí un registro de misión fuera de `g_GameOpts`. El port la da por
  cerrada y elige la primera abierta, como con cualquier serie cerrada.
- **El dibujo en alambre** (`CHEAT_WIREFRAME`, `g_TspDebugDraw` 1) pinta el borde de las caras de los
  compartimentos con el color de su plaza, como `Compartment_DrawWire` (free_later.c:82: rojo, verde,
  azul, amarillo y negro las demás), pero de todas las caras de los compartimentos visibles, sin la
  lista de nodos visibles (`g_VisNodes`) ni su recorte; los objetos y el cielo van como siempre.
- **Partidas guardadas**: una sola ranura con el progreso (`GameOpts`, con las opciones del mando de los dos jugadores salvo
  `pNDualShock`, que el original solo imprime) en
  postcard con firma y versión propias, en vez de los bloques de 8 KB de la tarjeta de memoria; no se
  leen partidas de tarjeta reales. `m_save` y `m_load` guardan o cargan al aceptar, sin la lista de
  bloques de la tarjeta. El nombre del jugador (`GameOpts.name`, de la pantalla del nombre) va en la partida, pero
  no da nombre ni título al archivo (el original usa sus seis primeras letras y un número en el nombre del archivo
  de la tarjeta y el nombre con el porcentaje en su título: `Save_MakeTitle`, save_menu.c:547-632). Las partidas de la versión 1
  del formato (anteriores a la pantalla del nombre) se siguen leyendo, con «noname»; las de la 1 y la 2, con las opciones
  del mando de serie. Si no se puede escribir o leer, suena atrás y todo sigue igual (la partida,
  sin guardar), como en el original, pero sin el aviso de la tarjeta ni la espera de 0x3C pasos.
- **Opciones de sonido**: se guardan y en la shell se aplican: el volumen de efectos, el silencio de
  `sfxStatus` 2 (también a lo que ya suena, `Snd_ApplyOptions`) y la mezcla en mono del audio de los
  vídeos con `sfxStatus` 1 (`Snd_SetCdMix`). Los efectos de la shell van al centro, así que en mono
  suenan igual; el silencio no calla los vídeos (el `SsSetMute` de la SPU no toca la entrada del CD).
  Como en el original, en la pantalla de sonido solo los volúmenes se aplican en el acto: el estéreo y
  el silencio esperan a la siguiente vez (otro volumen, cargar una partida o volver de un nivel).
  Al lanzar un nivel desde la shell, el nivel toma el volumen de efectos, el de la música y el estéreo
  (`Level_ReadOptions`; ver **Sonido**). El silencio de `sfxStatus` 2 no llega al nivel: el nivel solo
  mira `sfxStatus == 0` para el estéreo (cd.c:739), así que suena en mono; si el `SsSetMute(1)` de la
  shell sigue después de `SpuInitHot` depende de libsnd y libspu, sin decompilar.
- **La salud entre niveles** no pasa: cada nivel empieza con 128 (el original lleva la que quedaba,
  `Progress_SaveWeapons`); la munición sí.
- **El tono de los efectos de la shell** sale de la tabla de notas de LEVEL (`k_VabPitch`, 0x80090FD0)
  en vez de la de SHELL (`g_ToneRateTbl`, 0x8007C110): comprobado en el disco, sus 140 valores son los
  mismos.
- **Las imágenes a pantalla completa** (pantallas fijas y vídeos) se dibujan como una textura RGBA
  ajustada al área 4:3, con filtro bilineal, en vez de copiarse al búfer de pantalla. El marco de los
  vídeos de informe y de medalla (`Movie_DrawBorder`) se pinta en esa textura, sobre cada fotograma,
  con los mismos cuatro trozos.

## Sonido

- **Siempre hay voz.** El original tiene 23 voces para los efectos y, sin ninguna libre, el sonido no
  suena, ni lo oyen los soldados. La simulación apunta todos los sonidos y lo que oyen los soldados
  (`QRY_HEARS`, `SYS_TALKING`) no depende de las voces; solo la mezcla de la aplicación se queda sin
  sonar cuando las 23 están ocupadas.
- **El azar del tono y del volumen es cosmético**: lo pone la aplicación con su generador, no el de la
  partida (ver **Simulación**).
- **El volumen se recalcula cada paso** y se suaviza dentro de él; el original lo hace cada cuatro
  fotogramas. El de los efectos, el de la música y el estéreo son los de las opciones de la shell
  (`Level_ReadOptions`); un nivel que no se lanza desde la shell (`nivel`, `reproducir`) usa
  los de por defecto (4 de 6, estéreo).
- **La música empieza de una vez**: se decodifica la pista entera al pedirla el guion, sin el flujo del
  CD por medios búferes; en la vida nueva vuelve a empezar desde la copia ya decodificada.
- **En la pausa** todo calla y se queda donde estaba, salvo los sonidos de mover y aceptar del menú,
  que suenan desde el jugador; las voces siguen envejeciendo (las que no son de bucle se cortan a los
  351 pasos) y las que se estaban apagando acaban, como con `Sound_Update` corriendo en la pausa. Si un
  sonido del menú sigue sonando al volver, sigue igual; el original le pone a su voz el volumen y el
  tono que tenía al abrir la pausa (`g_PauseVoiceVol`), que dependen de lo que sonó antes en ella.
- **El apagado de las voces al cambiar de arma** (`Sound_FadeOutObj`) baja una vez por paso; el
  original, una vez por fotograma dibujado (`Sound_Update`), que con el juego a su ritmo es lo mismo.
- **Los sonidos en bucle** se cortan cuando desaparece quien los emite; en el original siguen hasta que
  alguien para su voz.
- **La interpolación de las muestras** es lineal entre dos muestras; la SPU usa un filtro gaussiano de
  cuatro (del hardware, no está en el decomp). Cambia algo los agudos de las muestras que suenan a
  tono bajo.
- **El oyente es la cámara con que se dibuja.** `Sound_ToListener` mide la voz en los ejes de la vista
  (`cam->xform.m`: la derecha y la mirada al doble, abajo a 1,25), que el original saca en entero del
  ojo, la mirada y el punto de al lado (`Camera_BuildMatrix`); aquí salen de la cámara en `f32`
  redondeados a 4.12. Como en el original, la derecha y la vertical no se normalizan: en la cámara de la
  muerte encogen según dónde quede el punto de al lado (`Camera::escala`, de
  `sim::camara::matriz_vista`; en las grabaciones del oráculo, hasta el 39 %), y en primera persona
  quedan unitarias. Con dos jugadores en red cada equipo oye al suyo, como con uno solo; en la pantalla
  partida, como en el original, cada canal es de un jugador (`Sound_CalcVolume` de LEVEL2P).
- **El volumen de cada lado** se recorta a 0x3FFF. En el original `Sound_CalcVolume` lo deja pasar
  (hasta 0x5380 con una fuente cercana a un lado y el volumen al máximo) y lo que hace la SPU con eso
  depende de `SpuSetVoiceVolume`, de libspu, sin decompilar.

## Pantalla partida

Dos jugadores en el mismo equipo (`--jugadores 2` en un mapa `12_n`), como LEVEL2P. Lo que cambia:

- **El teclado y el ratón son del jugador 1.** En la consola cada uno lleva un mando. Aquí el 1 tiene
  además el teclado y el ratón, y el mando que le toca (`app::reparto`): si los dos están al empezar, el
  primero es del 1 y el segundo del 2; si solo hay uno, es del 2, y el que llegue después, del 1. Cada uno
  conserva el suyo hasta el final.
- **Se puede jugar sin los dos mandos.** El original se para en la pausa mientras falte alguno. Aquí solo
  cuenta como desconexión (`g_PadModeReset`) la de un mando que ya se tuvo. El del 2 para la partida
  mientras falte, como en el original; el del 1, una vez, y puede seguir con el teclado. La pausa la
  maneja quien la abrió, y el teclado vale si es el 1 o si a ese jugador le falta su mando.
- **Las dos mitades llenan la ventana.** Cada vista es de 512 × 120 en el original y la tele las enseña a
  4:3; aquí cada mitad ocupa todo el ancho de la ventana y, a más de 4:3, se ve más a los lados, como con
  uno. El HUD, el panel de la pausa, los fundidos y la línea de separación se quedan en el 4:3 central (ver
  «El HUD, en el 4:3 central»).
- **La distancia en que se parten los triángulos es de cada jugador.** `g_TspNearZ` es una sola variable
  que escriben los dos (agacharse, el zum) y que las dos vistas usan con lo que dejó el último.
- **La vista de los dos en el mismo instante.** El original manda la mitad de abajo a la GPU cuando acaba la
  de arriba (`Frame_DrawView2`); aquí van en el mismo fotograma, y la distancia de visión de las dos es la
  de la escena.

## Red

El original no tiene juego en red: dos jugadores en pantalla partida en la misma consola (ver **Pantalla
partida**). Todo esto es nuevo y es un prototipo (fase 5); el multijugador completo es de la fase 9.

- **Lockstep con un servidor que ordena los comandos.** Cada equipo simula la partida entera con los
  comandos que reparte el servidor, que no simula. La propia entrada se ve con el retraso de un viaje
  de ida y vuelta más un paso de colchón (unos 70 ms en una red local), salvo los giros del ratón: la
  cámara se adelanta con los que aún no han entrado en el mundo. No hay predicción del movimiento ni
  rollback.
- **Si un jugador no manda su comando a tiempo**, el servidor repite lo que mantenía, sin los giros del
  ratón; si manda de más, se juntan (más de 4 en cola). Una pulsación corta no se pierde, y una acción
  que se suelta y se vuelve a pulsar no se junta: va en su paso (y, si hace falta, con uno antes con la
  acción suelta), aunque la cola pase de 4.
- **Fuera de los mapas de partida, los demás jugadores se ven con el modelo del primer enemigo del
  nivel**, en su primera pose y sin animar: los niveles de LEVEL no traen el modelo del protagonista,
  que nunca se ve. En los mapas de partida (`12_n`), con red o sin ella, llevan los dos modelos de
  LEVEL2P (el jugador par y el impar) con su animación y su arma en la mano (`app::cuerpos`). No los
  lleva la simulación, sino la aplicación, y solo para verse: elige la animación por lo que cambia cada
  jugador de un paso a otro (herido, si ha perdido salud) y no por las marcas de `PlayerCtl`, así que
  puede ir un paso antes o después que la de `PlayerBody_Update`; el cuerpo va donde los pies, a medio
  camino entre dos pasos, y no donde estaban en su último cambio de fotograma (`bodyMarkPos`); sin las
  burlas (`PL_TAUNT_MASK`), que el port no tiene. El tronco, los brazos y el arma siguen la mirada como en
  `Player_PoseBody`; su mezcla por cuartos es la de `assets::bsd::pose::slerp`, la de `Pose_SlerpQuarter` salvo en la rama
  lineal con el coseno negativo, en la que `Pose_SlerpQuarter` hace `((b+a+2)>>2) − a` (pose.c:526-530) y no `a + ((−b−a+2)>>2)`
  (`inl_SlerpQuarter`, pose.c:176-180): da el cuaternión opuesto (la misma rotación) con ±1 de redondeo
  (prueba `t9_jugador::pose_slerp_quarter`).
- **Fuego y golpes entre jugadores con los valores de un jugador.** Solo LEVEL2P (pantalla partida)
  deja que los jugadores se disparen y se golpeen; fuera de los mapas de partida aquí se usa la vida,
  las armas y el daño de LEVEL (salud 128, el culatazo quita 0x50000; en los mapas de partida, como en
  LEVEL2P, salud 32 y culatazo 0x80000), las piezas de golpe del modelo del arma que llevan (ver «Las
  balas dan en las piezas del arma») y la regla de que los propios proyectiles no dañan a quien los
  dispara (sus explosiones, sí). El golpe cuerpo a cuerpo es el de `Player_OnDamage` de LEVEL2P: gasta
  las piezas que golpean de quien lo da y, si quita salud, la que dio vuelve a ser normal y suena el
  culatazo; los quejidos son los de LEVEL.
- **Las balas dan en las piezas del arma.** En LEVEL2P las balas chocan con las piezas del modelo del
  cuerpo del jugador (`body.def->parts`, colocadas con `bodyMtx` y la pose del cuerpo en
  `Obj_UpdateBounds`: obj_collide.c:826-835 y 1306-1315), y el daño se escala con esa pieza
  (obj_collide.c:649-651). Aquí, como en LEVEL, chocan con las piezas del modelo del arma que lleva,
  porque la simulación no lleva la pose del cuerpo vivo (la que se ve es de la aplicación). Cambia si la bala da, en qué pieza y cuánto quita:
  en las corridas `mata2_12_3` (paso 329, el nativo da y el port no) y `mata2_12_5` (paso 584, 6 de
  salud frente a 1,5) de T9.
- **En red, cada jugador ve su vista a pantalla entera, con la mira de LEVEL2P.** La simulación lleva la mira
  de la media pantalla de LEVEL2P (centro 0x47, 60 líneas por el máximo del eje, la vista centrada en
  la línea 0x3C) y la aplicación la pinta a la misma altura respecto al centro de la pantalla entera.
  Lo demás que se ve en los mapas de partida es, en red, lo de la pantalla partida: los cuerpos de los
  otros, el marcador, que se reescribe mientras se ve, y SELECT, que muerto no hace nada.
  Como en LEVEL2P, con varios jugadores no se cuentan las estadísticas del nivel (`g_LevelShots`,
  `g_LevelMelee`, `g_LevelKills`…): solo las bajas de cada uno.
- **La muerte en red es la de LEVEL.** Con más de un jugador, quien muere pasa por la cámara de la
  muerte del nivel (`MODEL_CAMERA`), no por la que mira a su propio cuerpo (`CAM_BODY`), y reaparece a
  los 300 pasos en su punto de inicio, con la salud y las armas con las que empezó el nivel; con uno
  solo, el nivel vuelve a empezar (`InitNewLife`), como sin red. Fuera de los mapas de partida puede
  volver antes manteniendo un botón que no sea de los hombros, cuando acaban los pasos del fundido; la
  cruceta y los sticks, que aquí son ejes, no cuentan (en los mapas de partida, como en LEVEL2P: ver el
  punto siguiente). Al volver, su vista se funde a negro y vuelve como en LEVEL2P (5 pasos
  y 0x19); el fundido de la muerte de LEVEL no se ve con varios.
- **Fuera de los mapas de partida, los demás muertos se ven tumbados** donde cayeron, girados un cuarto
  de vuelta sobre los pies, hasta que reaparecen, sin la animación de muerte. En los mapas de partida el cuerpo del muerto sigue
  `PlayerBody_StartDeath` y `PlayerBody_UpdateDead` de LEVEL2P en la simulación: de pie, una de tres
  caídas al azar; tras un golpe fuerte, derribado o lanzado según de dónde vino, contra la pared y al
  suelo, con el golpe de la caída (su muestra al azar de la simulación; el tono, de la aplicación) y
  el movimiento de la raíz de cada fotograma. Puede volver antes, cuando acaba la animación del cuerpo,
  con los botones de `g_PadButtons & 0xF0FF`: todos menos SELECT, START, L3 y R3. El port los mira en
  el comando (antes de los mandos cambiados): los de las acciones de su esquema y los ejes a ±127; no
  ve el botón que habilita un control digital si no es de una acción (el círculo del esquema 2). El
  cuerpo lanzado sale girado con la vista y no con el cuerpo
  («El cuerpo del jugador no gira hacia la mira»), y puede ir hacia otro sitio cuando las dos no
  coinciden. La aplicación lo dibuja con esa animación.
- **Dos jugadores pueden subirse a la misma ametralladora fija.** `montar` no mira si ya hay alguien,
  como el original, donde no puede pasar: en LEVEL hay un solo jugador y en LEVEL2P no hay armas
  fijas. Se quedan los dos en el mismo sitio detrás del arma.
- **La partida entre jugadores (LEVEL2P) con N jugadores.** En los mapas de partida (`12_n`) cuentan
  las bajas, los potenciadores, los recogibles que caducan y reaparecen, lo que se suelta al morir, los
  puntos de salida, el radar, el marcador y el locutor. Donde el original dice «el otro jugador», aquí
  es el rival: el otro más cercano en planta (con empate, el primero; con dos, el otro). Así, los
  potenciadores malos van al rival del dueño del recogible, se pausan mientras el rival está muerto y
  el truco de soltar alterna el dueño entre todos. Las voces de los personajes son dos, en los bancos
  4 y 5: cada jugador lleva la del personaje de su paridad, el grito al morir es solo de los dos
  primeros y el anuncio del líder compara las bajas de los dos primeros. El marcador lista las bajas de
  todos y el radar pone una cruz por cada otro jugador.
- **El talón de Aquiles no tiene talón.** Con ese potenciador cada golpe quita 1, salvo en las piezas
  de la zona 0x200 con lo que no es una explosión, que quitan el doble. Las piezas del jugador son las
  del modelo de su arma (no las de su cuerpo: «Las balas dan en las piezas del arma»), y ninguna tiene
  esa zona: siempre 1.
- **Los mandos cambiados salen del comando.** `CtlLoadSchemeAltered` da a cada control (andar, de lado,
  el cabeceo y el giro) un stick y un par de botones, del revés o no; aquí igual, sobre el mando del
  esquema 1 que da el comando (el de `sim::mando::pad`, el que recibe el nativo del oráculo), también
  si el jugador tiene otro esquema: los botones que habilitan cada control son los del esquema 1
  (triángulo). Con la vista invertida, el cabeceo del comando se pone primero al derecho, y al revés
  queda al contrario de como lo tenga el jugador, como en el original (`flip = !flip`). El
  comando no lleva el stick de un eje mientras se pulsa su botón (la cruceta o L1 y R1 mandan), así que
  al azar un stick que pasa a otro control no cuenta mientras se pulsa el botón de su eje de antes. Sin
  cabeceo, el original lee el stick de andar con la configuración del cabeceo
  (`CtlAxisValueWith(pad, 0, 2, 1)`: con su inversión, `flip`, y aunque andar vaya por botones); aquí
  se lee de andar ya cambiado: con la inversión de andar (`inv`), que al azar puede ser otra, y nada si
  andar va por botones. El ratón, que el original no tiene, gira y cabecea del revés si su eje lo
  está. La burla mira la cruceta en los ejes de andar y de lado del comando sin cambiar.
- **El empujón solo mueve a los jugadores** que lo tienen, en la dirección que salió al darlo; lo
  demás del mundo no se entera (en el original tampoco: solo lo lee `Player_Update`).
- **Sin límite, la partida no acaba.** La opción de límites de la shell (`g_MultLimit`) se elige con
  `--limite` (0 a 7); sin ella no hay límite de bajas ni de tiempo. SELECT es la T en el teclado. El
  marcador se escribe al enseñarlo (al morir o con SELECT, que solo cuenta vivo) y, enseñado, al morir otro
  (con más de dos jugadores, cualquiera) o, con límite de tiempo, cada 256 pasos (cada 32 muerto), como en
  el original, con red o sin ella; cada jugador ve el suyo y sus resultados.
- **Nada se borra fuera de la vista.** El original borra los objetos con `OBJ_DELETE_OFFSCREEN` tras
  unos fotogramas sin que los vea ninguna de las dos cámaras (`Obj_TickOffscreen`); aquí no se borra
  nada por no verse (ver **Combate**). Si se hace, con varios jugadores tiene que mirar las vistas de
  todos.
- **La pausa no para la partida en red**: el panel se superpone y el jugador se queda quieto mientras
  los demás siguen. Salir desde ella deja la partida en red y se sigue en local.
- **Quien se va deja su cuerpo quieto** donde estaba; quien entra después ocupa la primera plaza libre
  y su cuerpo vuelve al inicio. Las plazas nuevas aparecen en el punto de inicio de su número, o en el
  del jugador 0 si el nivel no lo tiene.
- **La lógica sigue sin dibujar** si dejan de llegar fotogramas (ventana tapada o minimizada, pestaña
  oculta), para que la partida no espere a nadie. También sin red, donde además perder el foco abre la
  pausa (ver **Pantallas**). Los navegadores frenan los temporizadores de las pestañas ocultas
  (a 1 por segundo o menos), así que el cliente se retrasa y, al volver, se pone al día de golpe.

## Provisional

Lo que falta mientras no lleguen las fases que lo hacen:

- La cámara de la muerte (`MODEL_CAMERA`) se crea en el primer paso del nivel, no al cargarlo antes de
  los guiones: el paso de su animación que da `Camera_Create` saca sus números al azar entonces. Como en
  el original, sigue de una vida a otra con su animación y su giro. Con varios jugadores, cada uno tiene
  la suya.
- Salir desde la pausa sin la shell (con `nivel`, `reproducir` o `video`) vuelve a empezar el nivel de
  la sesión; con la shell se vuelve al título, como en el original.
- Sin la shell (con `nivel`, `reproducir` o en red), al ganar un nivel se pasa directamente al
  siguiente de la campaña, también al acabar una misión: sin informe, vídeo de la misión ni
  evaluación. Con la shell, tras la pantalla de fin se vuelve a ella, como en el original.
- Los efectos de los disparos: hay trazadoras, fogonazos, chispas, el polvo de los impactos en los
  soldados, el fuego y el humo de las explosiones (con un generador aparte del de la simulación), las
  marcas de bala con su imagen, encajadas en el triángulo como en `Decal_SetQuad`, y la luz dinámica
  de las explosiones, del cohete y del V2; pero el polvo de un personaje vivo se
  pinta si tiene el centro delante de la cámara (el original, si se dibujó). La estela de humo del
  cohete corre en la simulación (gasta el azar de la partida y borra el cohete al acabarse), pero sus
  bocanadas se dibujan como cuadros grises sin su imagen (`Projectile_DrawSmoke`: en (0x278, 0x1EC),
  que no está en la VRAM que cargan los niveles). Las estelas del estallido (`Burst_Spawn`) salen de
  la normal del choque o de la del giro de lo que estalla; la granada no lleva su giro
  (`rot.y`), así que la suya sale de la dirección de su velocidad al estallar, media vuelta, y solo
  cambia el reparto. Los restos (`Debris_Create`) salen de las
  explosiones, de los efectos de los guiones y de los impactos de las balas en el escenario y en los
  objetos que tapan la vista, sin gastar números de la partida.
- De los programas de animación de los objetos del escenario corren los sonidos, los mensajes, el giro
  y la velocidad (órdenes 4 y 34–37, que mueven las puertas y su caja); los que tienen poses de
  vértices se dibujan en su pose inicial, y los que tienen esqueleto (ninguno en los 24 niveles de la
  campaña), con la pose de su programa pero girados solo en la guiñada. Las órdenes de luces se saltan
  por su longitud, sin efecto. En un nivel sin guiones, que solo abre el visor, todo se crea al
  empezar, y los objetos con esqueleto sin programa (y los enemigos sin programa) repiten una animación
  (la tecla M y `--animacion` la cambian).
- Las animaciones de textura de los compartimentos (`TexAnim_Step`, `TexAnim_SetFrame`; los cristales
  rotos) avanzan en todos los compartimentos a la vez: el original solo mueve las de los cuatro
  cargados, y al recargar uno recupera el fotograma guardado de las de id menor que 99 y vuelve al 0
  las demás.
