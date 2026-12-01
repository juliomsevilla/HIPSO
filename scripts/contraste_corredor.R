# Contrasta los cables, los apoyos y la vegetación en riesgo de HIPSO con una nube de una línea
# eléctrica ya clasificada, que hace de referencia.
#
#   Rscript scripts/contraste_corredor.R referencia.laz carpeta [clase_cable clase_apoyo hipso receta]
#
# 1. Borra las clases de la referencia y clasifica la nube con HIPSO y la receta.
# 2. Ejecuta `corridor` dos veces: sobre las clases de HIPSO y sobre las de la referencia.
# 3. Compara punto a punto, apoyo a apoyo, el trazado de los conductores y los puntos de riesgo.
suppressMessages({
  library(lidR)
  library(data.table)
  library(sf)
})

a <- commandArgs(TRUE)
if (length(a) < 2) stop("uso: contraste_corredor.R referencia.laz carpeta [clase_cable clase_apoyo hipso receta]")
arg <- function(k, defecto) if (length(a) >= k) a[k] else defecto
referencia <- normalizePath(a[1])
cable <- as.integer(arg(3, 14))
apoyo <- as.integer(arg(4, 15))
hipso <- normalizePath(arg(5, "target/release/hipso"))
receta <- normalizePath(arg(6, "docs/recetas/clasificacion_lineas_electricas.txt"))
dir.create(a[2], showWarnings = FALSE, recursive = TRUE)
setwd(a[2])
orden <- function(...) if (system2(hipso, c(...)) != 0) stop("falló hipso ", paste(c(...), collapse = " "))

# ---- la nube sin clases, su clasificación y los corredores
las <- readLAS(referencia)
r <- as.data.table(las@data[, c("X", "Y", "Z", "Classification")])
las@data[, Classification := 1L]
writeLAS(las, "ciego.laz")
rm(las)
orden("classify", "ciego.laz", "--recipe", shQuote(receta), "-o", "hipso.laz", "--force")
orden("dtm", "hipso.laz", "--ground", "classes", "-o", "mdt_hipso.tif", "--force")
orden("corridor", "hipso.laz", "--dtm", "mdt_hipso.tif", "-o", "hip.shp", "--format", "both", "--force")
orden("dtm", shQuote(referencia), "--ground", "classes", "-o", "mdt_ref.tif", "--force")
orden("corridor", shQuote(referencia), "--wire-class", cable, "--pole-class", apoyo,
      "--dtm", "mdt_ref.tif", "-o", "ref.shp", "--format", "both", "--force")

# ---- punto a punto (el orden de salida puede cambiar: se empareja por coordenadas)
h <- as.data.table(readLAS("hipso.laz", select = "xyzc")@data)
setorder(r, X, Y, Z)
setorder(h, X, Y, Z)
stopifnot(nrow(r) == nrow(h), isTRUE(all.equal(r$X, h$X)), isTRUE(all.equal(r$Z, h$Z)))
m <- data.table(X = r$X, Y = r$Y, Z = r$Z, ref = r$Classification, hip = h$Classification)
cat("\n== Puntos\n")
for (c in list(list("cables", cable, 14L), list("apoyos", apoyo, 15L))) {
  tp <- m[ref == c[[2]] & hip == c[[3]], .N]
  cat(sprintf("%s: referencia %d, HIPSO %d, comunes %d; precisión %.3f, exhaustividad %.3f\n", c[[1]],
              m[ref == c[[2]], .N], m[hip == c[[3]], .N], tp, tp / m[hip == c[[3]], .N], tp / m[ref == c[[2]], .N]))
}

# ---- apoyos como objetos: grupos de puntos de la referencia a menos de 2,5 m en planta, de al
# menos 20 puntos y 6 m sobre el suelo, y a 8 m o menos de un cable (el alcance de `corridor`)
p <- m[ref == apoyo]
p[, `:=`(i = floor(X / 1.25), j = floor(Y / 1.25))]
celdas <- unique(p[, .(i, j)])
celdas[, g := cutree(hclust(dist(cbind(i, j) * 1.25), method = "single"), h = 2.5)]
p <- merge(p, celdas, by = c("i", "j"))
suelo <- m[ref == 2, .(suelo = min(Z)), by = .(a = floor(X / 5), b = floor(Y / 5))]
p[, `:=`(a = floor(X / 5), b = floor(Y / 5))]
p <- merge(p, suelo, by = c("a", "b"), all.x = TRUE)
o <- p[, .(n = .N, x = mean(X), y = mean(Y), alto = max(Z - suelo, na.rm = TRUE)), by = g]
w <- as.matrix(m[ref == cable, .(X, Y)])
o[, al_cable := mapply(function(x, y) sqrt(min((w[, 1] - x)^2 + (w[, 2] - y)^2)), x, y)]
validos <- o[n >= 20 & alto >= 6 & al_cable <= 8]
cat(sprintf("\n== Apoyos: %d en la referencia\n", nrow(validos)))
for (f in c("hip", "ref")) {
  xy <- st_coordinates(st_read(paste0(f, "_postes.shp"), quiet = TRUE))[, 1:2, drop = FALSE]
  hallados <- sum(mapply(function(x, y) any((xy[, 1] - x)^2 + (xy[, 2] - y)^2 < 25), validos$x, validos$y))
  ciertos <- sum(apply(xy, 1, function(q) any((o$x - q[1])^2 + (o$y - q[2])^2 < 25)))
  cat(sprintf("clases %s: %d de %d encontrados a menos de 5 m; %d detectados, %d sobre uno de la referencia\n",
              f, hallados, nrow(validos), nrow(xy), ciertos))
}

# ---- el trazado de los conductores frente a los puntos de cable de la referencia (a 1 m en planta)
cerca <- function(a, b, tol) {
  b <- data.table(bx = b[, 1], by = b[, 2])[, `:=`(i = floor(bx / tol), j = floor(by / tol))]
  a <- data.table(id = seq_len(nrow(a)), ax = a[, 1], ay = a[, 2])
  si <- logical(nrow(a))
  for (di in -1:1) for (dj in -1:1) {
    q <- a[, .(id, ax, ay, i = floor(ax / tol) + di, j = floor(ay / tol) + dj)]
    z <- merge(q, b, by = c("i", "j"), allow.cartesian = TRUE)
    si[z[(ax - bx)^2 + (ay - by)^2 <= tol^2, id]] <- TRUE
  }
  si
}
set.seed(1)
muestra <- w[sample(nrow(w), min(nrow(w), 20000)), ]
cat("\n== Conductores\n")
for (f in c("hip", "ref")) {
  s <- st_read(paste0(f, "_conductores.shp"), quiet = TRUE)
  st_crs(s) <- NA
  xy <- st_coordinates(st_cast(st_segmentize(st_geometry(s), 0.5), "MULTILINESTRING"))[, 1:2]
  cat(sprintf("clases %s: %d líneas, %.0f m; cable de referencia cubierto %.3f; trazado sobre la referencia %.3f\n",
              f, nrow(s), sum(as.numeric(st_length(s))), mean(cerca(muestra, xy, 1)), mean(cerca(xy, w, 1))))
}

# ---- los puntos de riesgo, con la clase que la referencia da a cada uno
clave <- function(x, y, z) sprintf("%.2f %.2f %.2f", x, y, z)
u <- unique(m[, .(k = clave(X, Y, Z), clase = ref)], by = "k")
cat("\n== Puntos de riesgo, por la clase de la referencia\n")
q <- list()
for (f in c("hip", "ref")) {
  q[[f]] <- fread(paste0(f, "_riesgo.csv"))
  j <- merge(q[[f]][, .(riesgo, k = clave(x, y, z))], u, by = "k")
  cat("clases", f, "\n")
  print(table(j$riesgo, j$clase))
}
con_vecino <- function(a, b) mean(mapply(function(x, y) any((b$x - x)^2 + (b$y - y)^2 <= 9), a$x, a$y))
cat(sprintf("de HIPSO con uno de referencia a menos de 3 m: %.3f; de referencia con uno de HIPSO: %.3f\n",
            con_vecino(q$hip, q$ref), con_vecino(q$ref, q$hip)))
