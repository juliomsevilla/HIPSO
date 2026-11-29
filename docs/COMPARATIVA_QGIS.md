# HIPSO frente a QGIS: qué algoritmos hay y cuáles no

Este documento indica, para cada función de QGIS 3.44 que trae de serie, si HIPSO ofrece una función equivalente. Se cubren los 330 algoritmos de sus proveedores nativo y `qgis`; quedan fuera los de GDAL, GRASS y PDAL, que son envoltorios de otros programas, y los de modelos y scripts de cada usuario. El nombre de cada función de QGIS aparece solo para localizarla, y las funciones de HIPSO se describen a partir de sus propios métodos y de la bibliografía publicada.

El resultado: **90 están, 52 están en parte, 154 no están y 34 no tienen sentido en HIPSO** (metadatos, mallas, teselas 3D, bases de datos, GPS).

## Cómo se ha comprobado

- Cada orden que se cita existe en `hipso --help`; un guion la comprueba al generar la lista.
- Lo que se dice de la interfaz se ha leído en el código de la cinta y de las ventanas, no se ha supuesto por el nombre de la función.
- Los resultados de las órdenes vectoriales se han comparado con los de QGIS (véase [REFERENCIA.md](REFERENCIA.md)): diferencia, diferencia simétrica, centroides, unión y extracción por localización, calculadora de campos, selección por expresión, separar partes, traslación, puntos regulares y aleatorios coinciden o, donde difieren, se dice cómo.
- Una entrada «No» quiere decir que HIPSO no tiene una orden ni un botón que haga eso. Algunas se pueden conseguir con `query`, `field-calc` o `calc`, y entonces se dice.

HIPSO tiene además lo que QGIS no trae de serie: toda la parte LiDAR (clasificación, MDT, árboles, métricas), el análisis de terreno de rásteres grandes por franjas y los flujos que encadenan todo.

## Lo que está (90)

| Algoritmo de QGIS | En HIPSO |
|---|---|
| Add autoincremental field | `field-calc` con `$id` |
| Add field to attributes table | `field-calc` o la interfaz |
| Add geometry attributes | `field-calc` con $x, $y, $area, $length, perimeter… |
| Add X/Y fields to layer | `field-calc` con $x, $y, $area, $length, perimeter… |
| Aggregate | `dissolve` o `query` con GROUP BY |
| Aspect | `terrain --product aspect` |
| Basic statistics for fields | `summary` |
| Boundary | `polygons-to-lines` |
| Bounding boxes | `bounding` (convexa, rectángulo girado, círculo o caja) |
| Buffer | `buffer` |
| Cell statistics | `calc` con `sum`, `mean`, `median`, `range`, `std`, `percentile` y `count` (y las versiones `nan…` que omiten las vacías) |
| Centroids | `centroids` |
| Check validity | `is-valid` |
| Clip | `clip-vector` |
| Concave hull (by layer) | `concave-hull`: la misma razón de longitud y el mismo casco que QGIS (sin huecos) |
| Convert map to raster | `rasterize` |
| Convex hull | `bounding` (convexa, rectángulo girado, círculo o caja) |
| Count points in polygon | `field-calc` con `overlay_count` |
| Create layer from extent | `bounding --shape envelope` |
| Create points layer from table | `table-to-points` |
| Delaunay triangulation | `voronoi --delaunay` |
| Delete holes | `remove-holes` |
| Difference | `difference` |
| Dissolve | `dissolve` |
| Drape (set Z value from raster) | `drape` (con `--nearest`, el mismo valor que QGIS) |
| Drop field(s) | `fields` |
| Drop geometries | `query` sin la geometría escribe un CSV |
| Execute SQL | `query` |
| Extract by attribute | `select-expression` o `query` con WHERE |
| Extract by expression | `select-expression` |
| Extract by location | `select-by-location` |
| Extract layer extent | `bounding` (convexa, rectángulo girado, círculo o caja) |
| Extract selected features | Cualquier orden escribe su capa; la selección, con `select-expression` |
| Extract vertices | `vertices` |
| Extract within distance | `select-expression` con `distance_to` |
| Field calculator | `field-calc` |
| Fill NoData cells | `fill-nodata` |
| Fix geometries | `make-valid` |
| Flatten relationship | `query` con JOIN |
| Hillshade | `terrain --product hillshade` |
| Hypsometric curves | `hypsometry` |
| Intersection | `intersect` |
| Join attributes by field value | `join-table` |
| Join attributes by location | `spatial-join` |
| Lines to polygons | `lines-to-polygons` |
| List unique values | `group-stats` |
| Merge vector layers | `merge` |
| Minimum bounding geometry | `bounding` |
| Minimum enclosing circles | `bounding` (convexa, rectángulo girado, círculo o caja) |
| Multipart to singleparts | `explode` |
| Offset lines | `parallel` |
| Order by expression | `query` con ORDER BY |
| Oriented minimum bounding box | `bounding` (convexa, rectángulo girado, círculo o caja) |
| Point on surface | `surface-points` |
| Points along geometry | `regular-points` sobre líneas |
| Polygonize | `lines-to-polygons` |
| Polygons to lines | `polygons-to-lines` |
| Random points along line | `random-points` |
| Random points in extent | `random-points` |
| Random points in layer bounds | `random-points` |
| Random points in polygons | `random-points` |
| Random points inside polygons | `random-points` |
| Random points on lines | `random-points` |
| Raster boolean AND | `calc` (álgebra de mapas) |
| Raster boolean OR | `calc` (álgebra de mapas) |
| Raster layer properties | `info` |
| Raster layer statistics | `rstats` |
| Raster minimum/maximum | `calc` (álgebra de mapas) |
| Raster pixels to points | `cells-to-points` |
| Raster pixels to polygons | `cells-to-polygons` |
| Reclassify by table | `reclass` |
| Regular points | `regular-points` (la cuadrícula parte de la esquina inferior izquierda; la de QGIS, de la superior) |
| Rename field | `fields` |
| Reproject layer | `reproject` |
| Rescale raster | `calc` (álgebra de mapas) |
| Retain fields | `fields` |
| Round raster | `calc` (álgebra de mapas) |
| Sample raster values | `extract` |
| Save vector features to file | Cualquier orden escribe su capa; la selección, con `select-expression` |
| Simplify | `simplify` |
| Slope | `terrain --product slope` |
| Smooth | `smooth` |
| Split vector layer | `split` |
| Statistics by categories | `group-stats` |
| Sum line lengths | `field-calc` con `length_inside` |
| Symmetrical difference | `sym-difference` |
| Translate | `transform-features --dx --dy` |
| Union | `union` |
| Voronoi polygons | `voronoi` |
| Zonal statistics | `zonal` |

## Lo que está en parte (52)

| Algoritmo de QGIS | Qué hay y qué falta |
|---|---|
| Add unique value index field | `query` con DENSE_RANK no existe; se hace con `group-stats` |
| Affine transform | `transform-features` mueve, gira y escala (semejanza); no una transformación afín general |
| Array of offset (parallel) lines | `parallel` da una paralela; no la serie |
| Assign projection | `crs` asigna sistema a nubes; la interfaz lo pide para capas |
| Bar plot | *EDA*: histograma, dispersión y cajas |
| Box plot | *EDA* |
| Collect geometries | Solo en la interfaz: *Agrupar en multiparte* |
| Concave hull (by feature) | `concave-hull --by` hace un casco por cada valor de un campo, no uno por elemento |
| Convert geometry type | `polygons-to-lines`, `lines-to-polygons`, `vertices`, `centroids` |
| Create constant raster layer | `calc` con una constante sobre un ráster de referencia |
| Create grid | `grid`: rectángulos y hexágonos (no rombos ni líneas ni puntos) |
| Dangle-end lines | `topology` detecta cabos sueltos en líneas |
| Define projection | `crs` asigna sistema a nubes; la interfaz lo pide para capas |
| Delete duplicates by attribute | `query` con GROUP BY da los valores únicos; no conserva la geometría |
| Delete overlaps | `fix-topology` |
| Difference (multiple) | `union`, `difference`, `intersect` de dos en dos; se encadenan en un flujo |
| DTM filter (slope-based) | `classify` filtra el suelo por pendiente (PMF, SMRF, CSF); sobre una nube, no sobre un ráster |
| Equal to frequency | `calc` con `min`, `max`, `if`; sin estadísticos de pila (mediana, percentil, rango) |
| Extract specific vertices | `vertices --ends-only` da solo el primero y el último de cada línea |
| Extract/clip by extent | `clip-vector` con un polígono de recorte; sin recorte por coordenadas |
| Fill gaps | `fix-topology` |
| Fill sinks (Wang & Liu) | `terrain --product breached` (desbaste y relleno); no es Wang y Liu |
| Find projection | Con nubes sin sistema, HIPSO prueba las zonas UTM (adivinanza), no busca entre todos |
| Generate elevation profile image | El perfil de una nube se ve en la interfaz; no hay el de un MDT sobre una línea como orden |
| Greater than frequency | `calc` con `min`, `max`, `if`; sin estadísticos de pila (mediana, percentil, rango) |
| Highest position in raster stack | `calc` con `min`, `max`, `if`; sin estadísticos de pila (mediana, percentil, rango) |
| Intersection (multiple) | `union`, `difference`, `intersect` de dos en dos; se encadenan en un flujo |
| Join attributes by location (summary) | `spatial-join --mode summary`: suma y media de los campos numéricos (no mín., máx. ni mediana) |
| Join attributes by nearest | `near` da el más cercano y sus campos; no la línea que los une |
| Less than frequency | `calc` con `min`, `max`, `if`; sin estadísticos de pila (mediana, percentil, rango) |
| Lowest position in raster stack | `calc` con `min`, `max`, `if`; sin estadísticos de pila (mediana, percentil, rango) |
| Overlaps | `topology` detecta solapes; `fix-topology` los repara |
| Promote to multipart | Solo en la interfaz: *Agrupar en multiparte* sobre la selección |
| Raster layer histogram | *EDA* |
| Raster layer unique values report | `tabulate` (áreas por clase y zona), `zonal` |
| Raster layer zonal statistics | `tabulate` (áreas por clase y zona), `zonal` |
| Raster rank | `calc` con `min`, `max`, `if`; sin estadísticos de pila (mediana, percentil, rango) |
| Raster surface volume | `cutfill`, `piles` y `stem-volume` miden volúmenes; no hay la herramienta general |
| Refactor fields | `fields` quita y renombra; no cambia el tipo |
| Rotate | `transform-features --angle` gira alrededor del centro del conjunto, no de cada elemento |
| Ruggedness index | `terrain --product tri` es el índice de Wilson (media de diferencias), no el de Riley |
| Self-intersections | `topology` y `make-valid` |
| Shortest line between features | `near` da el más cercano y sus campos; no la línea que los une |
| Small gaps | `topology` detecta huecos; `fix-topology` los rellena |
| Split self-intersecting geometries | `fix-topology` |
| Split with lines | `split-polygons` divide polígonos con líneas; no divide líneas |
| Text to float | `field-calc` con una expresión numérica |
| Union (multiple) | `union`, `difference`, `intersect` de dos en dos; se encadenan en un flujo |
| Vector layer histogram | *EDA* |
| Vector layer scatterplot | *EDA* |
| Zonal histogram | `tabulate` (áreas por clase y zona), `zonal` |
| Zonal minimum/maximum point | `zonal --positions` da las coordenadas de la celda más baja y de la más alta como campos del polígono, no como capa de puntos |

## Lo que no está (154)

| Algoritmo de QGIS | Nota |
|---|---|
| Add missing vertices along borders |  |
| Align points to features |  |
| Array of translated features |  |
| Batch Nominatim geocoder |  |
| Cell stack percent rank from value |  |
| Cell stack percentile |  |
| Cell stack percentrank from raster layer |  |
| Climb along line |  |
| Convert GPS data |  |
| Convert GPX feature type |  |
| Convert layer to spatial bookmarks |  |
| Convert spatial bookmarks to layer |  |
| Convert to curved geometries |  |
| Convert to strictly multipart |  |
| Create layer from point |  |
| Create random raster layer (binomial distribution) |  |
| Create random raster layer (exponential distribution) |  |
| Create random raster layer (gamma distribution) |  |
| Create random raster layer (geometric distribution) |  |
| Create random raster layer (negative binomial distribution) |  |
| Create random raster layer (normal distribution) |  |
| Create random raster layer (poisson distribution) |  |
| Create random raster layer (uniform distribution) |  |
| Create wedge buffers | `buffer` hace el búfer redondo de distancia constante |
| DBSCAN clustering |  |
| Degenerate polygons |  |
| Delete duplicate geometries |  |
| Delete duplicated vertices |  |
| Delete features |  |
| Delete small angles |  |
| Densify by count |  |
| Densify by interval |  |
| Detect dataset changes |  |
| Dissolve coverage | `simplify` conserva la topología de las lindes compartidas (opción por defecto); no hay validar ni unir cobertura |
| Distance matrix |  |
| Distance to nearest hub (line to hub) |  |
| Distance to nearest hub (points) |  |
| Download GPS data from device |  |
| Download vector tiles |  |
| Drop M/Z values |  |
| Duplicated geometries |  |
| Duplicated vertices |  |
| Explode lines |  |
| Export atlas layout as image | Solo se guarda la vista como PNG |
| Export atlas layout as PDF (multiple files) | Solo se guarda la vista como PNG |
| Export atlas layout as PDF (single file) | Solo se guarda la vista como PNG |
| Export layers to DXF |  |
| Export print layout as image | Solo se guarda la vista como PNG |
| Export print layout as PDF | Solo se guarda la vista como PNG |
| Export to PostgreSQL | `query` ejecuta SQL sobre archivos, no sobre bases de datos |
| Export to SpatiaLite |  |
| Export to spreadsheet |  |
| Extend lines |  |
| Extract labels |  |
| Extract M values |  |
| Extract Z values |  |
| Features inside polygon |  |
| Fill holes |  |
| Filter by geometry type |  |
| Filter vertices by M value |  |
| Filter vertices by Z value |  |
| Fix small polygons |  |
| Force right-hand-rule |  |
| Fuzzify raster (gaussian membership) |  |
| Fuzzify raster (large membership) |  |
| Fuzzify raster (linear membership) |  |
| Fuzzify raster (near membership) |  |
| Fuzzify raster (power membership) |  |
| Fuzzify raster (small membership) |  |
| Generate points (pixel centroids) along line |  |
| Generate points (pixel centroids) inside polygons | `cells-to-points` da todas las celdas, no solo las de unos polígonos |
| Generate XYZ tiles (Directory) |  |
| Generate XYZ tiles (MBTiles) |  |
| Geodesic line split at antimeridian |  |
| Geometry by expression |  |
| Heatmap (Kernel Density Estimation) |  |
| Holes |  |
| IDW interpolation | El IDW de HIPSO interpola nubes de puntos para el MDT, no una capa de puntos con atributo |
| Import geotagged photos |  |
| Interpolate point on line |  |
| Join by lines (hub lines) |  |
| K-means clustering |  |
| Keep N biggest parts |  |
| Line density |  |
| Line intersections |  |
| Line substring |  |
| Lines intersecting each other |  |
| Lines intersecting other layer |  |
| Mean and standard deviation plot |  |
| Mean coordinate(s) |  |
| Merge lines |  |
| Missing vertices along borders |  |
| Multi-ring buffer (constant distance) | `buffer` hace el búfer redondo de distancia constante |
| Nearest neighbour analysis |  |
| Orthogonalize |  |
| Overlap analysis |  |
| Points displacement |  |
| Points outside lines |  |
| Points outside polygons |  |
| Points to path |  |
| Polar plot |  |
| Pole of inaccessibility |  |
| Polygons exceeding boundaries |  |
| PostgreSQL execute SQL | `query` ejecuta SQL sobre archivos, no sobre bases de datos |
| Print layout map extent to layer | Solo se guarda la vista como PNG |
| Project points (Cartesian) |  |
| Random extract |  |
| Random extract within subsets |  |
| Reclassify by layer |  |
| Rectangles, ovals, diamonds |  |
| Relief |  |
| Remove duplicate vertices |  |
| Remove null geometries |  |
| Reverse line direction |  |
| Roundness |  |
| Segmentize by maximum angle |  |
| Segmentize by maximum distance |  |
| Self-contacts |  |
| Service area (from layer) | `leastcost` calcula rutas de menor coste sobre un ráster, no sobre una red de líneas |
| Service area (from point) | `leastcost` calcula rutas de menor coste sobre un ráster, no sobre una red de líneas |
| Set M value |  |
| Set M value from raster |  |
| Set Z value |  |
| Shortest path (layer to point) | `leastcost` calcula rutas de menor coste sobre un ráster, no sobre una red de líneas |
| Shortest path (point to layer) | `leastcost` calcula rutas de menor coste sobre un ráster, no sobre una red de líneas |
| Shortest path (point to point) | `leastcost` calcula rutas de menor coste sobre un ráster, no sobre una red de líneas |
| Simplify coverage | `simplify` conserva la topología de las lindes compartidas (opción por defecto); no hay validar ni unir cobertura |
| Single sided buffer | `buffer` hace el búfer redondo de distancia constante |
| Sliver polygons |  |
| Small angles |  |
| Small polygons |  |
| Small segments |  |
| Snap geometries to layer |  |
| Snap points to grid |  |
| SpatiaLite execute SQL | `query` ejecuta SQL sobre archivos, no sobre bases de datos |
| SpatiaLite execute SQL (registered DB) | `query` ejecuta SQL sobre archivos, no sobre bases de datos |
| Split features by character |  |
| Split lines by maximum length |  |
| ST-DBSCAN clustering |  |
| Strictly multipart |  |
| Subdivide |  |
| Surface to polygon |  |
| Swap X and Y coordinates |  |
| Tapered buffers | `buffer` hace el búfer redondo de distancia constante |
| TIN interpolation |  |
| Topological coloring |  |
| Transect |  |
| Transfer annotations from main layer |  |
| Upload GPS data to device |  |
| Validate coverage | `simplify` conserva la topología de las lindes compartidas (opción por defecto); no hay validar ni unir cobertura |
| Variable width buffer (by M value) | `buffer` hace el búfer redondo de distancia constante |
| Vector layer scatterplot 3D |  |
| Write Vector Tiles (MBTiles) |  |
| Write Vector Tiles (XYZ) |  |

## Lo que no tiene sentido en HIPSO (34)

| Algoritmo de QGIS | Por qué |
|---|---|
| Add history metadata |  |
| Advanced Python field calculator | HIPSO no ejecuta Python |
| Combine style databases |  |
| Convert B3DM to GLTF |  |
| Convert GLTF to vector features |  |
| Copy layer metadata |  |
| Create attribute index | Las capas no están en una base de datos |
| Create spatial index | Las capas no están en una base de datos |
| Create style database from project |  |
| Download file via HTTP(S) | `web-layers` y `wfs-download` leen servicios OGC |
| Explode HStore Field |  |
| Export contours |  |
| Export cross section dataset values on lines from mesh |  |
| Export layer metadata |  |
| Export layer(s) information |  |
| Export mesh edges |  |
| Export mesh faces |  |
| Export mesh on grid |  |
| Export mesh vertices |  |
| Export time series values from points of a mesh dataset |  |
| Extract binary field |  |
| Extract Shapefile encoding |  |
| HTTP(S) POST/GET request | `web-layers` y `wfs-download` leen servicios OGC |
| Open file or URL | `web-layers` y `wfs-download` leen servicios OGC |
| Package layers |  |
| Rasterize mesh dataset |  |
| Repair Shapefile |  |
| Set layer encoding |  |
| Set layer metadata |  |
| Set layer style |  |
| Set metadata fields |  |
| TIN Mesh Creation |  |
| Truncate table | Las capas no están en una base de datos |
| Update layer metadata |  |

## Qué se ha añadido y qué queda

Casi todo lo que QGIS trae y HIPSO no tiene es de cartografía general (composiciones, redes de rutas, geocodificación, bases de datos) y se queda fuera: HIPSO se centra en el LiDAR, el terreno y lo forestal, y para el resto se recomienda QGIS. Tras esta comparación se han añadido las piezas que sí encajan:

- **Estadísticos de pila de ráster** (`sum`, `mean`, `median`, `range`, `std`, `percentile`, `count` y sus versiones `nan…`) en `calc`: igual que *Cell statistics* de QGIS (mediana, media, rango, desviación y suma, celda a celda).
- **Poner altura a una capa** (`drape`): como *Set Z value from raster*, con interpolación bilineal o, con `--nearest`, la celda que contiene el vértice, igual que QGIS.
- **Posición del mínimo y del máximo por polígono** (`zonal --positions`).
- **Celdas de un ráster a puntos o a polígonos** (`cells-to-points`, `cells-to-polygons`): mismas posiciones y valores que *Raster pixels to points/polygons*.
- **Casco cóncavo** (`concave-hull`): mismas áreas que QGIS con la misma razón de longitud y sin huecos.

Lo que queda y encaja con HIPSO, de más a menos: agrupamiento de puntos (DBSCAN, K-medias) si `trees3d` y `obia` se quedaran cortos; el rango percentil de una celda (*Cell stack percent rank*); y la interpolación de una capa de puntos con atributo. El resto de la lista de «no están» se deja a QGIS.
