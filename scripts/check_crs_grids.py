#!/usr/bin/env python3
"""Barrido con todas las rejillas: compara hipso-crs con PROJ (el de QGIS) en todos los sistemas de EPSG.

    python3 scripts/check_crs_grids.py [dir_proj_data] [puntos por sistema, 4] [tolerancia en m, 1.0] [tipo: geo|proj|comp|todos]

Las dos partes usan el mismo directorio de datos (`proj.db` y rejillas de PROJ-data, por ejemplo el de
QGIS): HIPSO lo lee por `HIPSO_GRID_DIR` y PROJ por `PROJ_DATA`. Cada sistema no obsoleto se lleva a
WGS 84 (EPSG:4326) en puntos al azar de su área de uso. Mide, pues, la elección de la operación de datum
con todas las rejillas disponibles. Escribe las diferencias mayores que la tolerancia, agrupadas por
causa probable, y sale con 1 si las hay.

Con `SOLO=3074,2803 python3 scripts/check_crs_grids.py ...` se comprueban solo esos códigos EPSG.

Necesita `gdaltransform` (QGIS o GDAL) y `cargo build -p hipso-crs --release --example batch`.
"""
import json, math, os, random, sqlite3, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

PD = sys.argv[1] if len(sys.argv) > 1 else "/Applications/QGIS.app/Contents/Resources/qgis/proj"
N = int(sys.argv[2]) if len(sys.argv) > 2 else 4
TOL = float(sys.argv[3]) if len(sys.argv) > 3 else 1.0
KIND = sys.argv[4] if len(sys.argv) > 4 else "geo"
GT = os.environ.get("GDALTRANSFORM", "/Applications/QGIS.app/Contents/MacOS/gdaltransform")
random.seed(11)
db = sqlite3.connect(os.path.join(PD, "proj.db"))
q = """select c.code,c.name,a.west_lon,a.south_lat,a.east_lon,a.north_lat from {t} c
 join usage u on u.object_table_name='{t}' and u.object_auth_name='EPSG' and u.object_code=c.code
 join extent a on a.auth_name=u.extent_auth_name and a.code=u.extent_code
 where c.auth_name='EPSG' and c.deprecated=0 {w} group by c.code"""
rows = []
if KIND in ("geo", "todos"):
    rows += db.execute(q.format(t="geodetic_crs", w="and c.type='geographic 2D' and c.code!=4326")).fetchall()
if KIND == "comp":
    rows += db.execute(q.format(t="compound_crs", w="")).fetchall()
if KIND in ("proj", "todos"):
    rows += db.execute(q.format(t="projected_crs", w="")).fetchall()
SOLO = {int(c) for c in os.environ.get("SOLO", "").split(",") if c.strip()}  # SOLO=3074,2803: solo esos códigos
if SOLO:
    rows = [r for r in rows if r[0] in SOLO]
geo = KIND in ("geo", "comp")
D3 = KIND == "comp"
DST = "EPSG:4979" if D3 else "EPSG:4326"  # compuestos: se llevan a EPSG:4979 con una altura
cases, ref_in = [], []
for code, name, w, s, e, n in rows:
    if w is None:
        continue
    if w > e:
        e += 360.0
    pts = []
    for _ in range(N):
        lon = (random.uniform(w, e) + 180) % 360 - 180
        lat = random.uniform(max(s, -89.0), min(n, 89.0))
        pts.append((lon, lat, random.uniform(0, 300)) if D3 else (lon, lat))
    cases.append((code, name, pts))

def parse(l):
    try:
        v = tuple(float(t) for t in l.split()[:3 if D3 else 2])
        return v if len(v) == (3 if D3 else 2) and all(math.isfinite(t) for t in v) else None
    except ValueError:
        return None

def proj_side(c):
    code, name, pts = c
    inp = pts
    if not geo:  # proyectado: de EPSG:4326 al sistema (referencia) y se vuelve
        r = subprocess.run([GT, "-s_srs", "EPSG:4326", "-t_srs", f"EPSG:{code}"], input="\n".join(" ".join(map(str, p)) for p in pts),
                           capture_output=True, text=True, env=dict(os.environ, PROJ_DATA=PD))
        inp = [parse(l) for l in r.stdout.splitlines()]
        if len(inp) != len(pts) or None in inp:
            return None
    r = subprocess.run([GT, "-s_srs", f"EPSG:{code}", "-t_srs", DST], input="\n".join(" ".join(map(str, p)) for p in inp),
                       capture_output=True, text=True, env=dict(os.environ, PROJ_DATA=PD))
    out = [parse(l) for l in r.stdout.splitlines()]
    return inp, out if len(out) == len(inp) else None

with ThreadPoolExecutor(8) as ex:
    refs = list(ex.map(proj_side, cases))
batch = [{"src": f"EPSG:{c[0]}", "dst": DST, "pts": [list(p) for p in r[0]]} for c, r in zip(cases, refs) if r and r[1]]
path = os.path.join(tempfile.mkdtemp(), "grids.json")
open(path, "w").write(json.dumps(batch))
o = subprocess.run(["target/release/examples/batch", path], capture_output=True, text=True, env=dict(os.environ, HIPSO_GRID_DIR=PD))
if o.returncode != 0:
    sys.exit("batch falló: " + o.stderr[-400:])
res = json.loads(o.stdout)
names = {c[0]: c[1] for c in cases}
rows_out, fails, nocmp = [], [], 0
i = 0
for c, r in zip(cases, refs):
    if not (r and r[1]):
        nocmp += 1
        continue
    h = res[i]["res"]; i += 1
    worst, nf = 0.0, 0
    for _p, ref, q_ in zip(r[0], r[1], h):
        if ref is None:
            continue
        if not isinstance(q_, list):
            nf += 1
            continue
        dx = min(abs(ref[0] - q_[0]), 360 - abs(ref[0] - q_[0])) * 111320.0 * math.cos(math.radians(ref[1]))
        worst = max(worst, math.hypot(dx, (ref[1] - q_[1]) * 111320.0, (ref[2] - q_[2]) if D3 else 0.0))
    if worst > TOL or nf:
        rows_out.append((worst, c[0], c[1], nf))
rows_out.sort(reverse=True)
print(f"sistemas comparados {len(batch)}  sin referencia de PROJ {nocmp}  fuera de tolerancia {len(rows_out)} (> {TOL} m)")
for w, code, name, nf in rows_out[:60]:
    print(f"EPSG:{code:<6} {name[:50]:<50} peor {w:12.3f} m  fallos {nf}")
json.dump([{"code": r[1], "name": r[2], "worst": r[0], "fails": r[3]} for r in rows_out], open(os.path.join(os.path.dirname(path), "malos.json"), "w"))
print("detalle:", os.path.join(os.path.dirname(path), "malos.json"))
sys.exit(1 if rows_out else 0)
