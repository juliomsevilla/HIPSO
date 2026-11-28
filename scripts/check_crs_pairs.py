#!/usr/bin/env python3
"""Barrido de operaciones de EPSG: cada par origen-destino que tiene una operación publicada se compara con PROJ.

    python3 scripts/check_crs_pairs.py [dir_proj_data] [puntos por par, 4] [tolerancia en m, 0.01] [tipo: horiz|vert]

Toma de `proj.db` las operaciones no obsoletas (rejilla, Helmert, otras y concatenadas), cuyo origen y
destino son sistemas EPSG, y para cada par pasa puntos al azar de su área de uso por PROJ (el de QGIS,
`PROJ_DATA`) y por hipso-crs (`HIPSO_GRID_DIR`), con las mismas rejillas. `horiz` compara pares geográficos 2D
(longitud, latitud); `vert` compara pares con una altura (verticales y compuestos, en 3D).
Necesita `gdaltransform` y `cargo build -p hipso-crs --release --example batch`.
"""
import json, math, os, random, sqlite3, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

PD = sys.argv[1] if len(sys.argv) > 1 else "/Applications/QGIS.app/Contents/Resources/qgis/proj"
N = int(sys.argv[2]) if len(sys.argv) > 2 else 4
TOL = float(sys.argv[3]) if len(sys.argv) > 3 else 0.01
KIND = sys.argv[4] if len(sys.argv) > 4 else "horiz"
GT = os.environ.get("GDALTRANSFORM", "/Applications/QGIS.app/Contents/MacOS/gdaltransform")
random.seed(5)
db = sqlite3.connect(os.path.join(PD, "proj.db"))
geo2 = {r[0] for r in db.execute("select code from geodetic_crs where auth_name='EPSG' and type='geographic 2D'")}
vert = {r[0] for r in db.execute("select code from vertical_crs where auth_name='EPSG'")} | {r[0] for r in db.execute("select code from compound_crs where auth_name='EPSG'")}
pairs = {}
for t in ("grid_transformation", "helmert_transformation", "other_transformation", "concatenated_operation"):
    for code, name, s, d, w, so, e, n in db.execute(f"""select o.code,o.name,o.source_crs_code,o.target_crs_code,a.west_lon,a.south_lat,a.east_lon,a.north_lat
        from {t} o join usage u on u.object_table_name='{t}' and u.object_auth_name='EPSG' and u.object_code=o.code
        join extent a on a.auth_name=u.extent_auth_name and a.code=u.extent_code
        where o.auth_name='EPSG' and o.deprecated=0 and o.source_crs_auth_name='EPSG' and o.target_crs_auth_name='EPSG'"""):
        s, d = int(s), int(d)
        ok = (s in geo2 and d in geo2) if KIND == "horiz" else (s in vert or d in vert)
        if not ok or w is None or (s, d) in pairs:
            continue
        pairs[(s, d)] = (name, w, so, e, n)
def parse(l):
    try:
        v = tuple(float(t) for t in l.split()[:3])
        return v if len(v) >= 2 and all(math.isfinite(t) for t in v) else None
    except ValueError:
        return None
cases = []
for (s, d), (name, w, so, e, n) in pairs.items():
    if w > e:
        e += 360.0
    pts = []
    for _ in range(N):
        lon = (random.uniform(w, e) + 180) % 360 - 180
        lat = random.uniform(max(so, -89.0), min(n, 89.0))
        pts.append((lon, lat, random.uniform(0, 100)) if KIND == "vert" else (lon, lat))
    cases.append((s, d, name, pts))
def ref(c):
    s, d, name, pts = c
    r = subprocess.run([GT, "-s_srs", f"EPSG:{s}", "-t_srs", f"EPSG:{d}"], input="\n".join(" ".join(map(str, p)) for p in pts),
                       capture_output=True, text=True, env=dict(os.environ, PROJ_DATA=PD))
    return [parse(l) for l in r.stdout.splitlines()]
with ThreadPoolExecutor(8) as ex:
    refs = list(ex.map(ref, cases))
use = [(c, r) for c, r in zip(cases, refs) if len(r) == len(c[3])]
path = os.path.join(tempfile.mkdtemp(), "pairs.json")
open(path, "w").write(json.dumps([{"src": f"EPSG:{c[0]}", "dst": f"EPSG:{c[1]}", "pts": [list(p) for p in c[3]]} for c, r in use]))
o = subprocess.run(["target/release/examples/batch", path], capture_output=True, text=True, env=dict(os.environ, HIPSO_GRID_DIR=PD))
if o.returncode != 0:
    sys.exit("batch falló: " + o.stderr[-400:])
res = json.loads(o.stdout)
bad, nofail, nocmp = [], 0, 0
for (c, r), h in zip(use, res):
    worst, nf, cmp_ = 0.0, 0, 0
    for p, a, b in zip(c[3], r, h["res"]):
        if a is None:
            continue
        cmp_ += 1
        if not isinstance(b, list):
            nf += 1
            continue
        dx = min(abs(a[0] - b[0]), 360 - abs(a[0] - b[0])) * 111320.0 * math.cos(math.radians(a[1])) if KIND == "horiz" else abs(a[0] - b[0])
        dy = (a[1] - b[1]) * 111320.0 if KIND == "horiz" else abs(a[1] - b[1])
        dz = abs(a[2] - b[2]) if len(a) > 2 and len(b) > 2 else 0.0
        worst = max(worst, math.hypot(dx, dy, dz))
    if cmp_ == 0:
        nocmp += 1
    elif worst > TOL or nf:
        bad.append((worst, c[0], c[1], c[2], nf))
bad.sort(reverse=True)
print(f"pares comparados {len(use)}  sin puntos de PROJ {nocmp}  fuera de tolerancia {len(bad)} (> {TOL})")
for w, s, d, name, nf in bad[:80]:
    print(f"EPSG:{s}->{d} {name[:55]:<55} peor {w:14.4f}  fallos {nf}")
sys.exit(1 if bad else 0)
