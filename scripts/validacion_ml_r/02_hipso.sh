#!/bin/bash
cd /Volumes/Lexar/temp/comparacion_r
E=/Users/julio/HIPSO/target/release/hipso
P=/Volumes/Lexar/temp/prueba_ml
run() { name=$1; model=$2; conf=$3; mkdir -p hipso/$name; $E --results-dir hipso/$name ml-apply --model $model $conf pila59.tif > hipso/$name/registro.txt 2>&1; echo "$name: código $? — $(tail -1 hipso/$name/registro.txt)"; }
run rf_puntos $P/03_rf_puntos/SAMPLES_modelo.json --confidence
run xgb_puntos $P/04_xgb_puntos/SAMPLES_modelo.json --confidence
run rf_poligonos $P/05_rf_poligonos/SAMPLES_poligonos30m_modelo.json --confidence
run xgb_poligonos $P/06_xgb_poligonos/SAMPLES_poligonos30m_modelo.json --confidence
run kmeans $P/01_kmeans/soilgrids_grupos.json ""
run isodata $P/02_isodata/soilgrids_grupos.json ""
