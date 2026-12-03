#!/bin/sh
# Batería de botones de la interfaz: la aplicación se dibuja sin ventana, cada botón se pulsa y se
# comprueba su efecto. El informe queda en target/botones/informe.md.
#
#   scripts/prueba_botones.sh            todo
#   HIPSO_SOLO=Pendiente scripts/prueba_botones.sh   solo los casos cuyo nombre lo contiene
set -eu
raiz=$(cd "$(dirname "$0")/.." && pwd)
cd "$raiz"
salida="$raiz/target/botones"
rm -rf "$salida"
mkdir -p "$salida/casa"

# en depuración, pulsar uno a uno los controles de todas las ventanas lleva horas
cargo build -q --release -p hipso-cli
# se compila con la carpeta personal real (cargo vive en ella) y se ejecuta con una desechable, para
# que ningún botón borre cachés ni ajustes del usuario
binario=$(cargo test --release -p hipso-gui --no-run 2>&1 | sed -n 's/.*(\(target\/release\/deps\/hipso_gui-[^)]*\)).*/\1/p' | head -1)
[ -x "$binario" ] || { echo "no se encuentra el ejecutable de pruebas" >&2; exit 1; }

estado=0
# ningún botón debe salir a internet: las peticiones van a un puerto donde no escucha nadie
unset HIPSO_AI_KEY
HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9 ALL_PROXY=http://127.0.0.1:9 \
HOME="$salida/casa" XDG_CACHE_HOME="$salida/casa/cache" HIPSO_INFORME="$salida" \
    "$raiz/$binario" ui_buttons --ignored --test-threads=1 --nocapture >"$salida/registro.txt" 2>&1 || estado=$?

cat "$salida"/*_*.md >"$salida/informe.md" 2>/dev/null || true
cat "$salida/informe.md"
grep '^test result' "$salida/registro.txt" || tail -20 "$salida/registro.txt"
echo "informe: $salida/informe.md   registro: $salida/registro.txt"
exit $estado
