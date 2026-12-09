#!/usr/bin/env python3
"""Comprueba que `--results-dir` manda los productos a la carpeta elegida y no deja nada junto
a las entradas. Uso: scripts/comprobar_carpeta_salida.py [ruta/a/hipso]; los datos salen de
/Volumes/Lexar/HIPSO_data. Termina con error si alguna herramienta escribe fuera de su carpeta."""
import json
import os
import shutil
import subprocess
import sys
import tempfile

EXE = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "../target/release/hipso")
DATA = "/Volumes/Lexar/HIPSO_data"
root = tempfile.mkdtemp(prefix="hipso_salida_")
inp, res = os.path.join(root, "in"), os.path.join(root, "res")
os.makedirs(inp)
os.makedirs(res)


def run(args):
    return subprocess.run([EXE] + args, capture_output=True, text=True, timeout=600, stdin=subprocess.DEVNULL)


def copy(src, name):
    dst = os.path.join(inp, name)
    shutil.copy(src, dst)
    return dst


def files(folder):
    return {os.path.join(r, f) for r, _, fs in os.walk(folder) for f in fs}


clas = copy(DATA + "/LiDAR/sinteticos/S02_clasif.laz", "clasif.laz")
clas2 = copy(DATA + "/LiDAR/sinteticos/S02_clasif_2.laz", "clasif2.laz")
nube = copy(DATA + "/LiDAR/sinteticos/S02.laz", "nube.laz")
vec = copy(DATA + "/Vectorial/FINCA.geojson", "finca.geojson")
dtm, dsm, chm = (os.path.join(inp, n) for n in ("mdt.tif", "mds.tif", "chm.tif"))
pts, lin, csv = (os.path.join(inp, n) for n in ("pts.geojson", "lin.geojson", "tabla.csv"))
for prep in (["dtm", clas, "-o", dtm], ["dsm", clas, "-o", dsm], ["chm", clas, "--dtm", dtm, "-o", chm],
             ["random-points", vec, "--count", "20", "-o", pts], ["polygons-to-lines", vec, "-o", lin]):
    assert run(prep).returncode == 0, prep
open(csv, "w").write("x,y,v\n1,1,3\n2,2,4\n3,3,5\n")

casos = {
    "chm": [clas, "--dtm", dtm], "intensity": [nube, "--altitude", "1000"], "table-to-points": [csv, "--x", "x", "--y", "y"],
    "calc": ["A*2", dtm], "lines-to-polygons": [lin], "voronoi": [pts], "rasterize": [vec, "--cell", "5"],
    "metrics": [clas, "--dtm", dtm], "merge-clouds": [clas, clas2], "buffer": [vec, "--distance", "5"],
    "random-points": [vec, "--count", "10"], "regular-points": [vec, "--spacing", "20"], "simplify": [vec, "--tolerance", "1"],
    "zonal": [dtm, "--regions", vec], "clip-vector": [vec, "--mask", vec], "extract": [pts, "--raster", dtm],
    "drape": [vec, "--raster", dtm], "near": [pts, "--to", pts], "hypsometry": [dtm, "--zones", vec],
    "cutfill": [dtm, "--design", dtm], "tabulate": [dtm, "--values", dtm], "terrain": [dtm, "--product", "slope"],
    "select-expression": [vec, "--expression", "1=1"], "field-calc": [vec, "--field", "k", "--expression", "1"],
    "dtm": [clas], "dsm": [clas], "hillshade": [dtm], "contour": [dtm], "ml-cluster": [dtm, dsm, chm, "-k", "3"],
}
mal = []
for nombre, args in casos.items():
    carpeta = os.path.join(res, nombre)
    os.makedirs(carpeta)
    antes = files(inp)
    r = run(["--results-dir", carpeta, nombre] + args)
    fuera = files(inp) - antes
    for f in fuera:
        os.remove(f)
    if r.returncode != 0:
        mal.append((nombre, "falla", (r.stderr.strip().splitlines() or [""])[-1]))
    elif fuera:
        mal.append((nombre, "escribe junto a la entrada", sorted(os.path.basename(f) for f in fuera)))
    elif not files(carpeta):
        mal.append((nombre, "no escribe nada en la carpeta elegida", ""))
shutil.rmtree(root, ignore_errors=True)
print(f"{len(casos) - len(mal)} de {len(casos)} herramientas dejan todo en su carpeta")
for m in mal:
    print(m)
sys.exit(1 if mal else 0)
