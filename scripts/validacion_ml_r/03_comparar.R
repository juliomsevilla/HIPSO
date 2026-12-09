suppressMessages({library(terra); library(jsonlite)})
fl <- function(x) readBin(writeBin(as.numeric(x), raw(), size = 4), "numeric", size = 4, n = length(x))
P <- "/Volumes/Lexar/temp/prueba_ml/"
casos <- list(
  rf_puntos     = c("03_rf_puntos/SAMPLES_modelo.json", TRUE),
  xgb_puntos    = c("04_xgb_puntos/SAMPLES_modelo.json", TRUE),
  rf_poligonos  = c("05_rf_poligonos/SAMPLES_poligonos30m_modelo.json", TRUE),
  xgb_poligonos = c("06_xgb_poligonos/SAMPLES_poligonos30m_modelo.json", TRUE),
  kmeans        = c("01_kmeans/soilgrids_grupos.json", FALSE),
  isodata       = c("02_isodata/soilgrids_grupos.json", FALSE))
sel <- if (length(commandArgs(TRUE))) commandArgs(TRUE) else names(casos)
pila <- rast("pila59.tif"); readStart(pila)
R0 <- 501; NR <- 1000; C0 <- 501; NC <- 1000
X <- matrix(readValues(pila, row = R0, nrows = NR, col = C0, ncols = NC, mat = TRUE), ncol = nlyr(pila))
n <- nrow(X); cat("píxeles comparados:", n, "variables:", ncol(X), "\n")

# --- bosque: replica leaf_of, relleno de vacíos y suma f32 por árbol ---
pred_forest <- function(m, X) {
  k <- length(m$classes); fill <- fl(m$model$fill)
  Xf <- X
  for (j in seq_len(ncol(Xf))) { na <- is.na(Xf[, j]); if (any(na)) Xf[na, j] <- fill[j] }
  acc <- matrix(0, n, k)
  for (t in m$model$trees) {
    feat <- t$feature; thr <- fl(t$threshold); L <- t$left; Rr <- t$right; leaves <- fl(t$leaves)
    at <- rep(0L, n); idx <- seq_len(n)
    repeat {
      f <- feat[at[idx] + 1L]
      act <- f >= 0
      if (!any(act)) break
      idx <- idx[act]; f <- f[act]
      v <- Xf[cbind(idx, f + 1L)]
      nd <- at[idx] + 1L
      at[idx] <- ifelse(v <= thr[nd], L[nd], Rr[nd])
    }
    leaf <- L[at + 1L]
    for (c in seq_len(k)) acc[, c] <- fl(acc[, c] + leaves[leaf + c])
  }
  matrix(fl(acc / length(m$model$trees)), nrow = n)
}
# --- boosting (softmax): suma f32 de las hojas y softmax ---
pred_boost <- function(m, X) {
  k <- length(m$model$base); acc <- matrix(rep(fl(m$model$base), each = n), n, k)
  for (i in seq_along(m$model$trees)) {
    t <- m$model$trees[[i]]; c <- (i - 1) %% k + 1
    feat <- t$feature; thr <- fl(t$threshold); L <- t$left; Rr <- t$right; dl <- t$default_left; val <- fl(t$value)
    at <- rep(0L, n); idx <- seq_len(n)
    repeat {
      f <- feat[at[idx] + 1L]; act <- f >= 0
      if (!any(act)) break
      idx <- idx[act]; f <- f[act]
      v <- X[cbind(idx, f + 1L)]; nd <- at[idx] + 1L
      left <- ifelse(is.na(v), dl[nd] == 1, v <= thr[nd])
      at[idx] <- ifelse(left, L[nd], Rr[nd])
    }
    acc[, c] <- fl(acc[, c] + val[at + 1L])
  }
  top <- apply(acc, 1, max); e <- matrix(fl(exp(acc - top)), nrow = n); s <- rowSums(e)
  matrix(fl(e / s), nrow = n)
}
enough <- function(X) rowSums(!is.na(X)) * 2 >= ncol(X)

res <- list()
for (nm in sel) {
  f <- casos[[nm]]; m <- fromJSON(paste0(P, f[1]), simplifyVector = TRUE, simplifyDataFrame = FALSE, simplifyMatrix = FALSE)
  # fromJSON con simplifyVector convierte listas numéricas a vectores; los árboles quedan como listas de vectores
  t0 <- Sys.time()
  h <- rast(sprintf("hipso/%s/pila59_modelo.tif", nm)); readStart(h)
  hv <- as.vector(readValues(h, row = R0, nrows = NR, col = C0, ncols = NC, mat = FALSE))
  if (m$engine == "clusters") {
    mean <- fl(m$model$scaler$mean); sd <- fl(m$model$scaler$std)
    cen <- matrix(fl(m$model$clusters$centroids), ncol = m$model$clusters$p, byrow = TRUE)
    ok <- complete.cases(X); cls <- rep(NA_real_, n)
    no <- sum(ok)
    Z <- matrix(fl(X[ok, , drop = FALSE] - rep(mean, each = no)), nrow = no)
    Z <- matrix(fl(Z / rep(sd, each = no)), nrow = no)
    d <- sapply(seq_len(nrow(cen)), function(c) { s <- 0; for (j in seq_len(ncol(Z))) s <- fl(s + fl(fl(Z[, j] - cen[c, j])^2)); s })
    cls[ok] <- max.col(-d, ties.method = "first")
    dif <- sum(is.na(cls) != is.na(hv) | (!is.na(cls) & !is.na(hv) & cls != hv))
    res[[nm]] <- data.frame(caso = nm, pixeles = n, validos_R = sum(!is.na(cls)), validos_HIPSO = sum(!is.na(hv)), clase_distinta = dif, conf_max_dif = NA)
  } else {
    p <- if (m$engine == "forest") pred_forest(m, X) else pred_boost(m, X)
    ok <- enough(X); cls <- rep(NA_real_, n); cf <- rep(NA_real_, n)
    cls[ok] <- max.col(p[ok, , drop = FALSE], ties.method = "first")
    cf[ok] <- p[cbind(which(ok), cls[ok])]
    hcr <- rast(sprintf("hipso/%s/pila59_modelo_confianza.tif", nm)); readStart(hcr)
    hc <- as.vector(readValues(hcr, row = R0, nrows = NR, col = C0, ncols = NC, mat = FALSE))
    dif <- sum(is.na(cls) != is.na(hv) | (!is.na(cls) & !is.na(hv) & cls != hv))
    both <- !is.na(cf) & !is.na(hc)
    res[[nm]] <- data.frame(caso = nm, pixeles = n, validos_R = sum(!is.na(cls)), validos_HIPSO = sum(!is.na(hv)), clase_distinta = dif,
      conf_max_dif = max(abs(cf[both] - hc[both])), conf_distinta = sum(cf[both] != hc[both]))
  }
  cat(sprintf("%s: %.0f s\n", nm, as.numeric(difftime(Sys.time(), t0, units = "secs")))); print(res[[nm]])
}
saveRDS(res, "resultado_apply.rds")
