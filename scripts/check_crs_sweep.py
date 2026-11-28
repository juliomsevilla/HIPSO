#!/usr/bin/env python3
"""Barrido de proyecciones: compara hipso-crs con PROJ (pyproj) en todos los sistemas proyectados de EPSG.

    python3 scripts/check_crs_sweep.py [puntos por sistema, 20] [tolerancia en metros, 0.001]

Para cada sistema proyectado no obsoleto de la base de EPSG toma puntos al azar dentro de su área de uso
y compara, en los dos sentidos, la proyección sola (contra el sistema geográfico de su propio datum, sin
desplazamiento de datum). Así mide las fórmulas de las proyecciones, no la elección de la operación de
datum, de lo que se ocupan check_spain_crs.py y check_world_crs.py. Agrupa el resultado por método de
proyección. Salida 1 si algún sistema supera la tolerancia o falla.

Con `--datum` compara en cambio cada sistema con WGS 84 (EPSG:4326): mide la elección de la operación de
datum (con solo las rejillas españolas disponibles, igual en los dos motores); tolerancia por defecto 1 m.

Necesita pyproj y `cargo build -p hipso-crs --release --example batch`.
"""
import json, math, os, random, subprocess, sys, tempfile
from collections import defaultdict
import pyproj
from pyproj import CRS, Transformer
from pyproj.database import query_crs_info

DATUM = "--datum" in sys.argv
args = [a for a in sys.argv[1:] if not a.startswith("--")]
N = int(args[0]) if len(args) > 0 else 20
TOL = float(args[1]) if len(args) > 1 else (1.0 if DATUM else 0.001)
random.seed(7)

infos = [i for i in query_crs_info(auth_name="EPSG", pj_types=pyproj.enums.PJType.PROJECTED_CRS)
         if not i.deprecated and i.area_of_use]
cases, meta = [], []
skipped = defaultdict(int)
for info in infos:
    try:
        crs = CRS.from_epsg(int(info.code))
        geo = crs.geodetic_crs.to_epsg()
        if geo is None:
            skipped["sin EPSG geográfico"] += 1
            continue
        method = crs.coordinate_operation.method_name
        w, s, e, n = info.area_of_use.bounds
        if w > e:  # cruza el antimeridiano
            e += 360.0
        fwd = Transformer.from_crs(f"EPSG:{geo}", f"EPSG:{info.code}", always_xy=True)
        pts, lls = [], []
        for _ in range(N * 3):
            lon = random.uniform(w, e)
            lon = (lon + 180) % 360 - 180
            lat = random.uniform(max(s, -89.9), min(n, 89.9))
            x, y = fwd.transform(lon, lat)
            if math.isfinite(x) and math.isfinite(y) and abs(x) < 1e8 and abs(y) < 1e8:
                pts.append([x, y])
                lls.append([lon, lat])
            if len(pts) == N:
                break
        if len(pts) < 3:
            skipped["sin puntos válidos"] += 1
            continue
        if DATUM:
            cases.append({"src": f"EPSG:{info.code}", "dst": "EPSG:4326", "pts": pts})
            meta.append((info.code, info.name, str(crs.geodetic_crs.name), "a WGS 84", lls))
            continue
        cases.append({"src": f"EPSG:{info.code}", "dst": f"EPSG:{geo}", "pts": pts})
        meta.append((info.code, info.name, method, "directa", lls))
        cases.append({"src": f"EPSG:{geo}", "dst": f"EPSG:{info.code}", "pts": lls})
        meta.append((info.code, info.name, method, "inversa", lls))
    except Exception:
        skipped["error al preparar"] += 1

path = os.path.join(tempfile.mkdtemp(), "sweep.json")
open(path, "w").write(json.dumps(cases))
out = subprocess.run(["target/release/examples/batch", path], capture_output=True, text=True)
if out.returncode != 0:
    sys.exit("batch falló: " + out.stderr[-400:])
res = json.loads(out.stdout)

by_method = defaultdict(lambda: {"n": 0, "worst": 0.0, "fail": 0, "bad": []})
for c, m, r in zip(cases, meta, res):
    code, name, method, way, lls = m
    t = Transformer.from_crs(c["src"], c["dst"], always_xy=True)
    dst_geo = CRS.from_user_input(c["dst"]).is_geographic
    g = by_method[method]
    worst = 0.0
    fails = 0
    for p, q, ll in zip(c["pts"], r["res"], lls):
        if not isinstance(q, list):
            fails += 1
            continue
        ref = t.transform(*p)
        if not all(math.isfinite(v) for v in ref[:2]):
            continue  # PROJ no puede: no se exige
        dx, dy = abs(ref[0] - q[0]), abs(ref[1] - q[1])
        if dst_geo:
            dx = min(dx, 360.0 - dx) * 111320.0 * math.cos(math.radians(ll[1]))
            dy *= 111320.0
        worst = max(worst, math.hypot(dx, dy))
    g["n"] += 1
    g["fail"] += fails
    g["worst"] = max(g["worst"], worst)
    if worst > TOL or fails:
        g["bad"].append((code, name, way, worst, fails))

print(f"{'datum' if DATUM else 'método':<58}{'sist.':>6}{'peor (m)':>13}{'fallos':>8}")
bad_any = False
for method, g in sorted(by_method.items(), key=lambda kv: -kv[1]["worst"]):
    flag = "  <--" if g["bad"] else ""
    bad_any |= bool(g["bad"])
    print(f"{method[:57]:<58}{g['n']:>6}{g['worst']:>13.6f}{g['fail']:>8}{flag}")
print()
for method, g in sorted(by_method.items(), key=lambda kv: -kv[1]["worst"]):
    for code, name, way, worst, fails in sorted(g["bad"], key=lambda b: -b[3])[:6]:
        print(f"EPSG:{code} {name[:40]:<40} {way:<8} {method[:30]:<30} peor {worst:.4f} m, fallos {fails}")
print("\nomitidos:", dict(skipped), "| sistemas comparados:", len(cases) // (1 if DATUM else 2))
sys.exit(1 if bad_any else 0)
