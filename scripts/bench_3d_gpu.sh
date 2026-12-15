#!/bin/bash
# Mide la vista 3D en GPU con tres nubes (TLS de interior, bosque TLS y hoja PNOA) y guarda las
# imágenes. Hace falta la copia COPC en la caché del programa: abre antes cada nube en la interfaz.
# Uso: scripts/bench_3d_gpu.sh carpeta_salida [millones_de_puntos]
set -euo pipefail
out=${1:?carpeta de salida}
mp=${2:-8}
mkdir -p "$out"
cache="$HOME/Library/Caches/HIPSO/copc"
cargo build --release -p hipso-gpu3d --example bench
bin=target/release/examples/bench
run() { # nombre archivo cx cy cz yaw pitch dist
    local f
    f=$(ls "$cache"/"$2"*.copc.laz 2>/dev/null | head -1) || true
    [ -n "$f" ] || { echo "$1: sin copia COPC en $cache"; return; }
    for fill in 0 1; do
        printf '%s fill=%s: ' "$1" "$fill"
        "$bin" "$f" "${@:3:6}" "$out/$1_fill$fill.png" "$mp" "$fill"
    done
}
run kladno "Kladno" -763974.09 -1035485.81 410.32 90 0 1
run bosque_11684 "11684" 447329 6934750 168 0 5 1
