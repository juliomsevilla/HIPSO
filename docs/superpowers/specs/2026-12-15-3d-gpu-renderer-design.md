# Vista 3D en GPU con vuelo por dentro de la nube

Estado: aprobado por el usuario el 2026-12-15; implementado en la rama `gpu3d`. Fecha: 2026-12-15.

## Intención

La vista 3D es el rasgo diferencial del programa. Hoy se dibuja en CPU: un fotograma de una nube
terrestre con 17 M de puntos tarda cerca de 1,7 s, y al mover la cámara se baja a 1 M de puntos.
Eso impide recorrer una nube desde dentro. Se quiere una vista que:

- permita entrar en la nube y moverse por ella con fluidez, reconociendo las formas (troncos,
  bancos, pilares, ramas), tanto en nubes terrestres como aéreas;
- conserve toda la edición en 3D (selección, borrado, reclasificación, consulta de punto, varita);
- se vea al menos tan sólida y limpia como un visor de referencia local, comparado con la misma
  cámara.

## Objetivos

- ≥ 30 fotogramas por segundo en movimiento a resolución de pantalla retina, con ≥ 5 M de puntos.
- El detalle completo llega menos de 0,5 s después de parar.
- Sin cuadrados grandes ni fondo visible entre los puntos en nubes terrestres a 1 m.
- Las nubes aéreas (PNOA) se ven como hoy o mejor.

## No objetivos y antiobjetivos

- No se busca igualar píxel a píxel a otro visor: no es posible ni útil.
- No se sustituye el dibujo en CPU: sigue para `hipso render`, capturas y equipos sin GPU útil.
- No se convierte la nube a gaussianas ni a malla: la edición exige puntos reales.
- Fallo aunque «funcione»: que la selección en 3D deje de coincidir con lo dibujado.

## Restricciones

- Código propio a partir de artículos; sin copiar código de otros proyectos ni dejar rastro de
  ellos en código, comentarios, documentación o commits.
- Funciones nuevas opcionales, lineales y medidas.
- Comentarios solo con el porqué, en español.

## Qué se midió (F0 y F1)

Escena: estación de Kladno (TLS, 250 M de puntos), cámara dentro a 1,5 m de un banco, misma
proyección en los tres dibujos.

- CPU actual, 17 M puntos: calidad estática ya cercana a la del visor de referencia; 1,7 s por imagen.
- Prototipo GPU (cuadriláteros de tamaño por nivel del octree, prueba de profundidad, relieve EDL
  en una segunda pasada), Apple M4, 3120×1600 px, sin optimizar:
  - 3,4 M puntos: 19 ms por fotograma.
  - 8,8 M puntos: 49 ms.
  - 17,1 M puntos: 100 ms.
- A igualdad de cámara, el prototipo da superficies cerradas y formas legibles. Con 3 M puntos y el
  relieve fuerte hay ruido: el relieve necesita un ajuste (radio y fuerza) y el reparto de nodos
  tiene que priorizar lo cercano a la cámara.
- El prototipo usa la misma matemática de cámara que `Orbit::projector`. La proyección coincidió
  con el dibujo en CPU a simple vista; falta un test numérico.

## Enfoques considerados

**A. Mejorar el dibujo en CPU** (relleno por profundidad, mejor reparto de nodos). Barato y sin
riesgo para la edición, pero no pasa de unos fotogramas por segundo con millones de puntos: no
permite volar por dentro. Descartado como solución; algunas ideas se reutilizan.

**B. Dibujo de puntos en GPU con wgpu dentro del panel 3D.** Cuadriláteros por punto con tamaño
según el nivel del octree, prueba de profundidad y relieve en pantalla; carga continua de nodos
COPC. La cámara sigue siendo `Orbit`, así que la edición geométrica (`ViewCut`) no cambia.
Elegida: el prototipo ya muestra la calidad y la velocidad necesarias.

**C. Dibujo por cálculo (compute) con atómicos** para miles de millones de puntos de 1 px
(Schütz, Kerbl y Wimmer, 2021). Rápido en el plano lejano, flojo con puntos grandes cercanos y la
variante de una pasada necesita atómicos de 64 bits que no hay en todas las tarjetas. Queda como
optimización posterior, no como base.

**D. Gaussian Splatting o malla.** Descartados: rompen la edición o no sirven para vegetación.

Decisión: B, tomada por el autor del código en nombre del usuario, que delegó las decisiones.

## Diseño

1. **Dibujo.** Un `egui_wgpu::Callback` en el panel 3D, como el visor de splats. Los puntos van a
   un búfer de almacenamiento por nodo; el vértice proyecta con los mismos doce números que
   `Projector`. Salida: color, profundidad lineal y profundidad de prueba. Segunda pasada: relieve.
2. **Tamaño del punto.** Por el espaciado del nivel del nodo, con mínimo y máximo en píxeles. El
   mínimo evita el fondo visible; el máximo, los cuadrados grandes.
3. **Carga continua.** Selección de nodos COPC por error en pantalla en cada cambio de cámara, con
   presupuesto de puntos y caché; hoy solo se pide al parar (`viewdetail.rs`). Lectura en hilos.
4. **Cámara.** `Orbit` con distancia corta como primera persona; teclas y ratón para avanzar,
   retroceder y girar. Sin modelo de cámara nuevo.
5. **Edición.** Estado por punto (clase, seleccionado, borrado) en búferes que se actualizan por
   nodo cuando cambia. La selección sigue en CPU con `ViewCut`.
6. **Respaldo.** Si no hay adaptador gráfico útil, o con el renderizador glow, se dibuja en CPU como
   ahora.
7. **Oclusión en pantalla** (relleno de huecos y descarte de puntos del fondo que se cuelan): se
   evalúa después de que el movimiento sea fluido.

## Fases y puertas de salida

- F0. Capturas de referencia con la misma cámara (hecho para Kladno; faltan 11684 y una hoja PNOA).
- F1. Prototipo suelto fuera de la GUI (hecho; vive fuera del repositorio).
- **Puerta:** el usuario decide si se sigue tras ver las capturas.
- F2. Integración en el panel 3D con respaldo en CPU.
- F3. Edición: mostrar ediciones, selección, consulta de punto, varita.
- F4. Vuelo libre, oclusión en pantalla, manual y web.

## Riesgos

- Dos motores de dibujo que mantener.
- Windows y Linux no se pueden probar en este equipo; solo compilar en integración continua.
- Memoria: la nube de 414 M de puntos no cabe entera; sin carga continua no sale.
- Si las ediciones no se aplican hoy a los puntos del detalle por vista, hay que arreglarlo antes
  (se comprueba en F2).

## Para el constructor

Ajuste de relieve, forma del punto (cuadrado u redondo según la opción «Cuadrados» actual),
tamaños mínimo y máximo, política de caché de nodos en GPU, test numérico de la proyección contra
`Projector`, y las medidas en Windows y Linux.

## Referencias (comprobadas con Crossref)

- Botsch, Hornung, Zwicker, Kobbelt. High-quality surface splatting on today's GPUs. Symposium on
  Point-Based Graphics, 2005. doi:10.1109/pbg.2005.194059
- Schütz, Wimmer. Progressive real-time rendering of unprocessed point clouds. ACM SIGGRAPH 2018
  Posters. doi:10.1145/3230744.3230816
- Schütz, Ohrhallinger, Wimmer. Fast out-of-core octree generation for massive point clouds.
  Computer Graphics Forum, 2020. doi:10.1111/cgf.14134
- Schütz, Kerbl, Wimmer. Rendering point clouds with compute shaders and vertex order
  optimization. Computer Graphics Forum, 2021. doi:10.1111/cgf.14345

## Resultados de la implementación (2026-12-16)

Apple M4, 3120×1600 px, `scripts/bench_3d_gpu.sh` (ejemplo `crates/gpu3d/examples/bench.rs`):

| Escena | Puntos | Por fotograma |
|---|---|---|
| Kladno, desde dentro | 8,0 M | 34,8 ms (29 fps) |
| 11684 (bosque), desde dentro | 8,0 M | 34,5 ms (29 fps) |
| 11684 (bosque), desde dentro | 6,0 M | 25,5 ms (39 fps) |

- Cuadriláteros en tira de triángulos (4 vértices por punto) en lugar de 6: de 48,6 a 34,8 ms con 8 M.
- El relleno de huecos no añade coste medible (48,6 ms con y sin él, con 6 vértices) y cierra líneas de
  un píxel entre puntos; sigue desactivado por defecto (`HIPSO_GPU3D_FILL`) hasta compararlo a ojo.
- El presupuesto por defecto en GPU es de 6 M puntos: ≥ 30 fps con margen.
- Hallazgo: el dibujo en CPU del detalle por vista no mostraba ediciones ni selección; la GPU sí.
