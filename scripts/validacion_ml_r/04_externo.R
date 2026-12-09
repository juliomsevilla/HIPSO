suppressMessages({library(terra); library(randomForest); library(ranger); library(xgboost); library(cluster)})
set.seed(1)
M <- "/Volumes/Lexar/HIPSO_data/Raster/ML/"
s2 <- rast(paste0(M, "S2_STACK12_2026_SUMMER-0000000000-0000000000_mosaico_media.tif"))
bio <- rast(paste0(M, "bioclim.tif")); soil <- rast(paste0(M, "soilgrids.tif"))
pts <- vect(paste0(M, "SAMPLES.shp")); cat("muestras:", nrow(pts), " campo CODE:", paste(names(table(pts$CODE)), table(pts$CODE), collapse = " "), "\n")
pol <- buffer(pts, 30, quadsegs = 16)

feat_xy <- function(xy_ll) {  # xy en EPSG:4326
  v <- vect(xy_ll, crs = "EPSG:4326"); v25830 <- project(v, "EPSG:25830")
  cbind(extract(soil, v25830, method = "bilinear")[, -1], extract(bio, v25830, method = "bilinear")[, -1], extract(s2, v, method = "simple")[, -1])
}
# puntos
pll <- project(pts, "EPSG:4326")
Xp <- feat_xy(crds(pll)); yp <- pts$CODE
ok <- complete.cases(Xp); cat("puntos con las 59 variables:", sum(ok), "de", length(ok), "\n")
Xp <- as.matrix(Xp[ok, ]); yp <- yp[ok]
# polígonos: píxeles de S2 cuyo centro cae a menos de 30 m del punto
t0 <- Sys.time(); lg <- function(m) cat(sprintf("[%4.0f s] %s\n", as.numeric(difftime(Sys.time(), t0, units = "secs")), m)); lg("puntos listos")
ll <- crds(pll); rs <- res(s2)
mx <- 111320 * cos(ll[, 2] * pi / 180); my <- 110574
cx <- cellFromXY(s2, ll); cxy <- xyFromCell(s2, cx)
off <- expand.grid(i = -6:6, j = -6:6)
all <- do.call(rbind, lapply(seq_len(nrow(ll)), function(k) {
  x <- cxy[k, 1] + off$i * rs[1]; y <- cxy[k, 2] + off$j * rs[2]
  d <- sqrt(((x - ll[k, 1]) * mx[k])^2 + ((y - ll[k, 2]) * my)^2)
  data.frame(id = k, x = x[d <= 30], y = y[d <= 30])
}))
lg(paste("píxeles candidatos:", nrow(all)))
S2v <- extract(s2, as.matrix(all[, c("x", "y")]), method = "simple")
lg("S2 extraído")
Xs <- feat_xy(all[, c("x", "y")]); lg("variables extraídas")
Xs <- as.matrix(Xs); keep <- complete.cases(Xs)
ys <- pts$CODE[all$id[keep]]; gs <- all$id[keep]; Xs <- Xs[keep, ]
cat("píxeles en polígonos:", nrow(Xs), "\n")
saveRDS(list(Xp = Xp, yp = yp, Xs = Xs, ys = ys, gs = gs), "muestras_R.rds")

kappa <- function(obs, pred) { l <- sort(unique(c(obs, pred))); t <- table(factor(obs, l), factor(pred, l)); n <- sum(t); po <- sum(diag(t)) / n; pe <- sum(rowSums(t) * colSums(t)) / n^2; (po - pe) / (1 - pe) }
evalm <- function(obs, pred) c(acc = mean(obs == pred), kappa = kappa(obs, pred))
run <- function(X, y, g, rep) {
  out <- NULL
  for (r in seq_len(rep)) {
    set.seed(100 + r); ug <- unique(g); te_g <- sample(ug, round(0.3 * length(ug))); te <- g %in% te_g
    Xtr <- X[!te, ]; ytr <- y[!te]; Xte <- X[te, ]; yte <- y[te]
    colnames(Xtr) <- colnames(Xte) <- paste0("v", seq_len(ncol(X)))
    rf <- randomForest(Xtr, factor(ytr), ntree = 200)
    out <- rbind(out, c(metodo = "randomForest", evalm(yte, as.integer(as.character(predict(rf, Xte))))))
    rg <- ranger(x = Xtr, y = factor(ytr), num.trees = 200)
    out <- rbind(out, c(metodo = "ranger", evalm(yte, as.integer(as.character(predict(rg, Xte)$predictions)))))
    cl <- sort(unique(ytr)); yi <- match(ytr, cl) - 1
    xb <- xgboost(x = Xtr, y = factor(ytr, cl), nrounds = 100, learning_rate = 0.3, max_depth = 6, objective = "multi:softprob", verbosity = 0)
    pr <- predict(xb, Xte); out <- rbind(out, c(metodo = "xgboost", evalm(yte, cl[max.col(matrix(pr, ncol = length(cl), byrow = FALSE))])))
  }
  d <- as.data.frame(out); d$acc <- as.numeric(d$acc); d$kappa <- as.numeric(d$kappa)
  aggregate(cbind(acc, kappa) ~ metodo, d, function(v) sprintf("%.3f ± %.3f", mean(v), sd(v)))
}
cat("\n== PUNTOS (5 repeticiones, 70/30 al azar)\n"); print(run(Xp, yp, seq_along(yp), 5))
cat("\n== POLÍGONOS de 30 m (5 repeticiones, 70/30 por polígono)\n"); print(run(Xs, ys, gs, 5))
