suppressMessages({library(terra); library(jsonlite)})
pila <- rast("pila59.tif"); readStart(pila)
X <- readValues(pila, row = 1, nrows = 2004, col = 1, ncols = 2004, mat = TRUE); X <- X[complete.cases(X), ]
m <- fromJSON("km_local/pila59_grupos.json", simplifyVector = TRUE, simplifyMatrix = FALSE)
cen <- matrix(m$model$clusters$centroids, ncol = m$model$clusters$p, byrow = TRUE)
Z <- sweep(sweep(X, 2, m$model$scaler$mean), 2, m$model$scaler$std, "/")
ss <- function(Z, cen) { d <- sapply(seq_len(nrow(cen)), function(c) rowSums(sweep(Z, 2, cen[c, ])^2)); sum(apply(d, 1, min)) }
set.seed(7); idx <- sample(nrow(Z), 400000)
hip <- ss(Z[idx, ], cen)
# punto fijo: una iteración de Lloyd de R desde los centros de HIPSO no los mueve
d1 <- sapply(seq_len(nrow(cen)), function(c) rowSums(sweep(Z[idx, ], 2, cen[c, ])^2)); a <- max.col(-d1)
new <- t(sapply(seq_len(nrow(cen)), function(c) colMeans(Z[idx, ][a == c, , drop = FALSE]))); mov <- max(abs(new - cen), na.rm = TRUE)
# k-medias de R desde cero, mejor de 10 arranques
r <- kmeans(Z[idx, ], centers = 5, nstart = 10, iter.max = 100)
cat(sprintf("suma de cuadrados de HIPSO (sus centros): %.1f\nsuma de cuadrados de R (10 arranques):   %.1f\ndiferencia relativa: %+.2f %%\nmayor movimiento de un centro tras una iteración de R: %.4f (en desviaciones)\n", hip, r$tot.withinss, 100 * (hip / r$tot.withinss - 1), mov))
