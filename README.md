<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/hipso-logo-completo-blanco.svg">
    <img src="assets/brand/hipso-logo-completo.svg" alt="HIPSO: procesamiento y edición de nubes de puntos" width="560">
  </picture>
</p>

<p align="center">
  Rápido con nubes de cientos de millones de puntos, cómodo de editar y gratuito. Windows, macOS y Linux.
</p>

<p align="center">
  <a href="https://github.com/juliomsevilla/HIPSO/releases/latest"><img alt="Descargar" src="https://img.shields.io/badge/descargar-v0.8.9-ff8a1f?style=for-the-badge"></a>
  <img alt="Plataformas" src="https://img.shields.io/badge/Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-555?style=for-the-badge">
  <img alt="Gratuito" src="https://img.shields.io/badge/uso-gratuito-2e7d32?style=for-the-badge">
</p>

---

HIPSO es un programa gratuito que reúne en un solo software lo que otros hacen de forma separada: **nubes de puntos LiDAR, rásteres y capas vectoriales**. 

Tres cosas se han cuidado por encima de las demás, y en este orden.

- La **rapidez**. Cada implementación nueva se mide frente a otros programas libres antes de darla por buena. Las tablas de rendimiento de más abajo recogen esas mediciones.
- El manejo de **nubes enormes**. Los procesos leen la nube como un flujo y trabajan por teselas en paralelo, de modo que la memoria depende del área y de la celda, no del número de puntos.
- La **edición**, especialmente la de nubes LiDAR. Seleccionar, reclasificar y borrar exige pocos clics, se deshace y se rehace, y el resultado se ve al instante en planta, en perfil y en 3D. Son funciones que muchos programas reservan para licencias caras e incluso algunas son novedosas, como la varita mágica.

Y, por supuesto,  un programa que reúna las tres cosas debe estar al alcance de cualquier persona  **sin licencias desorbitadas**.

<table>
  <tr>
    <td width="50%"><img src="assets/social/01-dales-planta-perfil-3d.jpg" alt="Nube urbana clasificada en planta, perfil y 3D"></td>
    <td width="50%"><img src="assets/social/04-linea-electrica-clasificada.jpg" alt="Línea eléctrica clasificada con cables y torres"></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/social/06-pnoa-mdt-perfil-3d.jpg" alt="Hoja del PNOA con su modelo del terreno sobre el perfil y en 3D"></td>
    <td width="50%"><img src="assets/social/07-tls-troncos-y-ramas.jpg" alt="Escáner terrestre con troncos y ramas clasificados"></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/social/08-edicion-histograma.jpg" alt="Edición de puntos con histograma de atributos"></td>
    <td width="50%"><img src="assets/social/09-constructor-de-flujos.jpg" alt="Constructor de flujos"></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/social/10-edicion-vectorial.jpg" alt="Edición vectorial de rodales sobre la nube"></td>
    <td width="50%"><img src="assets/social/11-modelos-lineales.jpg" alt="Modelos de transición con diagnóstico de residuos"></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/social/02-estadio-3d.jpg" alt="Un estadio y su entorno en 3D"></td>
    <td width="50%"><img src="assets/social/12-asistente-ia.jpg" alt="Asistente de IA junto a una nube clasificada"></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/social/13-estadisticas-de-zona.jpg" alt="Estadísticas de zona de un ráster de varias bandas"></td>
    <td width="50%"><img src="assets/social/14-aprendizaje-automatico.jpg" alt="Clasificación con bosque aleatorio sobre una pila de rásteres, con el registro del entrenamiento"></td>
  </tr>
</table>

<sub>Datos del PNOA LiDAR (© Instituto Geográfico Nacional, CC BY 4.0), DALES, OpenGF, el estadio de Autzen y datos propios de campo y de escáner terrestre.</sub>

---

## Descargar

En la página de **[Releases](https://github.com/juliomsevilla/HIPSO/releases/latest)** se descarga el paquete del sistema (Windows, macOS Apple Silicon o Intel, Linux), se descomprime y se ejecuta `hipso-gui` (en macOS, `HIPSO.app`). No necesita instalador ni permisos de administrador.

**La primera vez que se abre**

- **Windows:** si aparece el aviso azul de SmartScreen, se elige *Más información → Ejecutar de todas formas*.
- **macOS:** `HIPSO.app` se abre sin ventana de Terminal. El programa no está firmado por un desarrollador que Apple conozca, de modo que la primera vez macOS lo bloquea: se abre una vez, se va a *Ajustes del Sistema → Privacidad y seguridad* y se pulsa *Abrir igualmente*. Si el paquete se descarga con el navegador, macOS marca también `hipso` y `hipso-gui` y los cierra al ejecutarlos desde la consola; se desbloquean con `xattr -dr com.apple.quarantine HIPSO-macos-arm64` (o `-x64`) sobre la carpeta descomprimida, y si aun así no arrancan, con `chmod +x hipso-gui hipso`.
- **Linux:** si el archivo perdió el permiso, se recupera con `chmod +x hipso-gui hipso`. Hacen falta GTK 3 para los diálogos de archivo y OpenGL 2 o superior (Mesa sirve).

---

## Qué se puede hacer

HIPSO tiene 132 herramientas, y cada una tiene su ventana con sus opciones y su orden en la línea de comandos. La cinta tiene tres pestañas, *Mapa* (archivos, navegación, información y paneles), *Ver* (cómo se muestran los datos) y *Flujos* (para encadenar las herramientas y crear productos finales sin saltar entre ellas), y las herramientas están en el panel de *Geoprocesamiento*, agrupadas por la tipología del producto sobre el que aplican: LiDAR, Vectorial y Ráster.

**Ver y editar nubes.** Las vistas 2D, perfil y 3D se combinan en la misma ventana. Los puntos se seleccionan con rectángulo, círculo, polígono, lazo o varita mágica, en planta, en perfil o en 3D, y se reclasifican o se borran con deshacer y rehacer. Se colorean por elevación, clase, intensidad, retorno, pasada o árbol, y los rásteres también se ven como superficie en 3D o superpuestos en en la vista de perfil. Para las nubes más densas, la vista lee de una copia COPC solo el detalle que enfoca la cámara. Estas nubes más densas pueden ser visualizadas tambien con un visualizador intergrado con Gaussian Splatting

**Clasificar.** La clasificación es una cadena de pasos que se activan por separado: solape entre pasadas, ruido, suelo (seis métodos), edificios, vegetación por estratos, cables, postes y torres, carreteras, agua y reglas propias. Se ejecuta por teselas en paralelo y se guarda como una **receta** de texto, que se aplica igual a una hoja que a un bloque entero (hay dos de ejemplo en [`docs/recetas`](docs/recetas)). El suelo se ha medido con las pruebas de ISPRS y OpenGF, y los edificios, los cables y los postes con las nubes de DALES; los límites están descritos en la [referencia técnica](https://juliomsevilla.github.io/HIPSO/referencia.html).

**Modelos y vegetación.** Modelos digitales del terreno y de superficie (MDT y MDS), modelo de altura de copas (CHM), métricas por celda, segmentación de árboles con el CHM o directamente sobre los puntos, métricas por árbol, modelos de transición de variables de campo con validación cruzada (lineales, o con bosque aleatorio y boosting de árboles como alternativa), con escáner terrestre o móvil, clasificación del suelo y la madera, separación de cada árbol (también las cepas y los troncos bifurcados) y cubicación del tronco y las ramas y corredores eléctricos con informe por vano.

**Aprendizaje automático.** La familia *Ráster* del panel de herramientas tiene un grupo propio que comprueba las muestras (celdas vacías, equilibrio entre clases, normalidad, colinealidad), agrupa los píxeles sin muestras con k-medias o ISODATA, y entrena y aplica bosques aleatorios y boosting de árboles, con puntos o polígonos de entrenamiento, para clases o para valores continuos, con la importancia de las variables, la validación y un mapa de confianza. Los algoritmos son de implementación propia y se han contrastado con ranger, xgboost y `kmeans` de R, con exactitudes y sumas de cuadrados prácticamente iguales. Los *Modelos de transición* usan esos mismos algoritmos como alternativa al ajuste lineal, y comparan los tres con las mismas muestras y la misma validación.



**Terreno y ráster.** Pendiente, orientación, sombreado, curvaturas, posición topográfica, hidrología (acumulación de flujo, cuencas, zonas encharcadas, inundación), cuenca visual, rutas de menor coste, volúmenes de desmonte, terraplén y pilas, radiación solar con las sombras del relieve (también el potencial de cada tejado de una nube) y exposición al viento. Con *Estadísticas de zona* se arrastra un rectángulo sobre el mapa y salen, por capa y por banda, las estadísticas de sus celdas, con el gráfico espectral de las capas de varias bandas. Mosaicos, reproyección, calculadora ráster (también sobre pilas de rásteres) e índices espectrales, con salida en Cloud Optimized GeoTIFF. Los rásteres grandes se trabajan por franjas, así que la memoria no depende de su tamaño.

**Capas vectoriales y consultas.** Edición de capas con tabla de atributos, geoprocesos (búfer, disolver, unión, diferencia, unir y extraer por localización, casco cóncavo y más), topología, estadística zonal, consultas SQL sobre las capas abiertas y servicios web (WMS, WMTS y WFS).

**Coordenadas.** Las transformaciones coinciden con las de PROJ. Las mallas oficiales de España van incluidas, se usan las que ya haya en el equipo con otros programas, y la vista puede pasar a otro sistema en cualquier momento. Las alturas elipsoidales y ortométricas se convierten con el geoide, y una transformación que no puede hacerse con precisión se rechaza en lugar de entregar un valor aproximado en silencio.

**Automatizar.** El **constructor de flujos** dibuja un trabajo como un grafo de herramientas, se guarda como archivo y se ejecuta sin interfaz con `hipso run` sobre otra zona, por teselas y con reanudación. Cada herramienta es también una orden de la línea de comandos, y `hipso mcp` las ofrece a cualquier cliente MCP. Un **asistente de IA** opcional, con la clave del propio usuario, explica el programa y propone flujos validados; nunca ejecuta nada por su cuenta.

**Formatos.** LAS, LAZ, COPC, PLY y E57; GeoTIFF, JPEG 2000 (bandas de Sentinel-2), ENVI, SRTM (HGT), rejilla ASCII de Esri y mosaicos virtuales VRT (que además se crean sin copiar los píxeles); GeoPackage, shapefile, GeoJSON, KML y KMZ, GML, GPX, FlatGeobuf, GeoParquet (con o sin compresión) y DXF con lectura y escritura; tablas CSV, TXT y Excel (XLSX y XLS), que se convierten en puntos o se unen a una capa. Las capas de resultados salen en GeoPackage, y al guardar una capa editada solo se escriben las filas que cambian. También se muestran escenas de Gaussian Splatting.

El manual completo explica cada una de las herramientas, y está en [la web del programa](https://juliomsevilla.github.io/HIPSO/) y dentro del software (**Proyecto → Manual** o la tecla **F1**).

---

## Rendimiento

Banco de pruebas: **598 teselas del PNOA** (6.865 millones de puntos, 41 GB de LAZ) en dos husos UTM, solapadas entre sí, en un Mac con M4 de 10 núcleos, 16 GB de memoria y disco duro SSD.

| Tarea | Tiempo | Memoria máxima |
|---|---|---|
| MDT de 1 m de las 598 teselas y mosaico (622 millones de celdas) | 23 min | 2,7 GB |
| CHM de 1 m y mosaico | 22 min | 0,9 GB |
| Métricas por celda de 15 m | 16 min | 0,95 GB |

La memoria no crece con el número de teselas: cada una se procesa por separado, y si alguna está dañada se salta, se nombra y el resto sigue.

Sobre ese mosaico de 622 millones de celdas, frente a terra (R 1.9.11, mismo equipo y mismo disco):

| Operación | terra | HIPSO | Memoria de HIPSO |
|---|---|---|---|
| Pendiente | 26,6 s | **13,9 s** | 1,3 GB |
| Sombreado | 86,2 s | **11,5 s** | 1,3 GB |
| Reproyección entre husos | 137,7 s | **40,1 s** | 2,0 GB |

Reproyectar un ráster de 114 millones de celdas se ha comparado también con GDAL 3.9, con valores que coinciden (diferencia máxima de 0,05 m sobre un relieve de 70 m). Con un modelo de elevaciones HIPSO tarda 2,0 s frente a 4,9 s, pero con una ortofoto de tres bandas de 8 bits la ventaja desaparece y GDAL termina antes (2,1 s frente a 2,5 s). HIPSO trabaja por franjas y su memoria no depende del tamaño del ráster. El detalle está en la [referencia técnica](https://juliomsevilla.github.io/HIPSO/referencia.html).

## Línea de comandos

`hipso` hace lo mismo que la interfaz, por lotes, con todas las herramientas como órdenes:

```sh
hipso info nube.laz
hipso classify nube.laz --ground csf --noise isolated --buildings --vegetation
hipso dtm nube.laz --cell 1
hipso chm nube.laz --cell 0.5 --method pitfree
hipso zonal chm.tif --regions rodales.gpkg --prefix chm_
hipso reproject nube_ed50.laz -o nube_etrs89.laz --to 25830
hipso calc "nanmedian(A, B, C)" A=mdt_2019.tif B=mdt_2021.tif C=mdt_2023.tif -o mediana.tif
hipso run flujo.model.json
```

`hipso <orden> --help` lista todos los parámetros, y la [referencia de herramientas](https://juliomsevilla.github.io/HIPSO/ordenes.html) los explica uno a uno.

## Limitaciones conocidas


- **Coordenadas.** Las nubes se dibujan en sus propias coordenadas: para ver todo en otro sistema, la vista reproyecta las nubes a copias nuevas, con aviso previo, y solo a sistemas proyectados (no a grados). Fuera de España, las mallas de datum y los geoides se buscan en las carpetas de PROJ o se descargan si se permite la red (`HIPSO_NETWORK=ON`).
- **Formatos.** ECW y MrSID no se leen (ECW es propietario) y deben ser convertidos antes con otro programa.

## Licencia

HIPSO es un programa gratuito de licencia propietaria: de **uso gratuito**, también para trabajo profesional y comercial. No se puede modificar, desmontar, descompilar ni someter a ingeniería inversa, ni vender ni redistribuir salvo en su paquete original y gratis. Las condiciones están en [`LICENSE`](LICENSE). Los componentes de terceros conservan sus licencias ([`NOTICE`](NOTICE), [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md), [`licenses/`](licenses)).

## Autoría y contacto

Se agradecen las sugerencias y los fallos comunicados en [Issues](https://github.com/juliomsevilla/HIPSO/issues). La licencia no permite modificar ni redistribuir el programa. Los errores se irán corrigiendo en la medida de lo posible.

## Aviso

HIPSO está construido en algunas partes con [Claude](https://www.anthropic.com/claude), un modelo de IA de Anthropic, bajo dirección y revisión humanas. Sus resultados se contrastan con otros programas libres, entre ellos FUSION, lidR, GeoLibre y QGIS, que se usa como herramienta de validación, pero conviene comprobarlos antes de usarlos y avisar de cualquier cosa que parezca incorrecta.
