#!/usr/bin/env python3
"""Contrasta el motor GeoPackage de HIPSO con GDAL, usado como oráculo.

GDAL (el de QGIS o el del sistema) crea un archivo con líneas en 3D, áreas con huecos y
multipartes, puntos, estilos y una tabla sin geometría. HIPSO edita una capa tras otra y añade una
tabla. Después se comprueba que GDAL lo lee sin avisos, que las filas y las tablas no tocadas son
idénticas, que las alturas se conservan y que la base de datos y sus índices están sanos.

    python3 scripts/validar_gpkg.py [carpeta_con_ogr2ogr]
"""
import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
GDAL = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("/Applications/QGIS.app/Contents/MacOS")
fallos = []


def comprobar(ok, que):
    print(("  bien  " if ok else "  MAL   ") + que)
    if not ok:
        fallos.append(que)


def herramienta(nombre):
    ruta = GDAL / nombre
    return str(ruta) if ruta.exists() else shutil.which(nombre) or sys.exit(f"no encuentro {nombre}")


def gdal(nombre, *args):
    entorno = dict(os.environ)
    proj = GDAL.parent / "Resources" / "proj"
    if proj.is_dir():
        entorno["PROJ_LIB"] = entorno["PROJ_DATA"] = str(proj)
    r = subprocess.run([herramienta(nombre), *args], capture_output=True, text=True, env=entorno)
    if r.returncode != 0:
        sys.exit(f"{nombre} falló: {r.stderr}")
    return r


def elementos(archivo, capa):
    """fid -> (atributos y geometría tal como los escribe ogrinfo)."""
    salida = gdal("ogrinfo", "-q", "-al", str(archivo), capa).stdout
    trozos = re.split(r"^OGRFeature\([^)]*\):(\d+)\n", salida, flags=re.M)
    return {int(trozos[k]): trozos[k + 1].strip() for k in range(1, len(trozos), 2)}


def coleccion(geometrias):
    return {
        "type": "FeatureCollection",
        "crs": {"type": "name", "properties": {"name": "urn:ogc:def:crs:EPSG::25830"}},
        "features": [
            {"type": "Feature", "properties": {"nombre": f"e{i}", "valor": i * 1.5, "n": i}, "geometry": g}
            for i, g in enumerate(geometrias, 1)
        ],
    }


def cuadrado(x, y, l):
    return [[x, y], [x + l, y], [x + l, y + l], [x, y + l], [x, y]]


with tempfile.TemporaryDirectory() as tmp:
    tmp = Path(tmp)
    capas = {
        "ejes": [{"type": "LineString", "coordinates": [[500000 + 10 * i, 4500000, 100 + i], [500005 + 10 * i, 4500005, 200 + i]]} for i in range(6)],
        "rodales": [{"type": "Polygon", "coordinates": [cuadrado(500000 + 100 * i, 4500000, 50), list(reversed(cuadrado(500010 + 100 * i, 4500010, 5)))]} for i in range(4)]
        + [{"type": "MultiPolygon", "coordinates": [[cuadrado(501000, 4500000, 10)], [cuadrado(501100, 4500000, 10)]]}],
        "puntos": [{"type": "Point", "coordinates": [500000 + i, 4500000 + i]} for i in range(8)],
    }
    archivo = tmp / "ajeno.gpkg"
    for k, (nombre, geometrias) in enumerate(capas.items()):
        fuente = tmp / f"{nombre}.geojson"
        fuente.write_text(json.dumps(coleccion(geometrias)))
        gdal("ogr2ogr", "-f", "GPKG", *(["-update"] if k else []), str(archivo), str(fuente), "-nln", nombre)
    with sqlite3.connect(archivo) as con:
        con.executescript(
            "CREATE TABLE layer_styles (id INTEGER PRIMARY KEY, f_table_name TEXT, styleQML TEXT);"
            "INSERT INTO layer_styles VALUES (1, 'rodales', '<qgis/>');"
            "CREATE TABLE apuntes (id INTEGER PRIMARY KEY, texto TEXT);"
            "INSERT INTO apuntes VALUES (1, 'no me toques');"
        )
    antes = {c: elementos(archivo, c) for c in capas}

    for capa in capas:
        print(f"Edición de «{capa}»")
        copia = tmp / f"{capa}.gpkg"
        shutil.copy(archivo, copia)
        r = subprocess.run(
            ["cargo", "test", "-q", "-p", "hipso-core", "--lib", "edit_the_file_named", "--", "--ignored", "--nocapture"],
            cwd=RAIZ, capture_output=True, text=True, env={**os.environ, "HIPSO_GPKG": str(copia), "HIPSO_GPKG_CAPA": capa},
        )
        comprobar(r.returncode == 0, "HIPSO guarda la capa y añade una tabla")
        if r.returncode:
            print(r.stdout[-3000:])
            continue
        info = gdal("ogrinfo", "-q", "-al", "-so", str(copia))
        comprobar("Warning" not in info.stderr and "ERROR" not in info.stderr, f"GDAL lo abre sin avisos {info.stderr.strip()}")
        ahora = elementos(copia, capa)
        viejo = antes[capa]
        ids = sorted(viejo)
        borrado = ids[2]
        comprobar(borrado not in ahora, "la fila borrada ya no está")
        comprobar(all(ahora[i] == viejo[i] for i in ids[3:]), "las filas sin cambios son idénticas")
        comprobar("cambiado" in ahora[ids[0]] and ahora[ids[0]].split("\n")[-1] == viejo[ids[0]].split("\n")[-1], "el atributo cambia y la geometría no")
        comprobar(len(ahora) == len(viejo) and any("añadido" in v for v in ahora.values()), "la fila nueva está")
        if capa == "ejes":
            movida = ahora[ids[1]]
            geometria = movida.split("\n")[-1].strip()
            comprobar("500011 4500000 101" in geometria and "500016 4500005 201" in geometria, f"la línea movida conserva sus alturas: {geometria}")
        for otra in capas:
            if otra != capa:
                comprobar(elementos(copia, otra) == antes[otra], f"«{otra}» no ha cambiado")
        with sqlite3.connect(copia) as con:
            comprobar(con.execute("PRAGMA integrity_check").fetchone()[0] == "ok", "la base de datos está sana")
            comprobar(con.execute("SELECT styleQML FROM layer_styles").fetchone()[0] == "<qgis/>", "los estilos siguen")
            comprobar(con.execute("SELECT texto FROM apuntes").fetchone()[0] == "no me toques", "la tabla sin geometría sigue")
            for tabla in (capa, "hipso_copia"):
                filas = con.execute(f'SELECT count(*) FROM "{tabla}"').fetchone()[0]
                for (arbol,) in con.execute("SELECT name FROM sqlite_master WHERE name LIKE ? AND sql LIKE 'CREATE VIRTUAL%'", (f"rtree_{tabla}_%",)).fetchall():
                    n = con.execute(f'SELECT count(*) FROM "{arbol}_rowid"').fetchone()[0]
                    comprobar(n == filas, f"el índice de «{tabla}» tiene {n} de {filas} filas")
            cuenta = con.execute("SELECT feature_count FROM gpkg_ogr_contents WHERE table_name = ?", (capa,)).fetchone()
            comprobar(cuenta is None or cuenta[0] == len(ahora), "el recuento de GDAL está al día")
        comprobar(len(elementos(copia, "hipso_copia")) == len(ahora), "GDAL lee entera la tabla nueva de HIPSO")

    # ---- a la vez que otro programa (el motor GDAL, con su Python)
    recursos = GDAL.parent / "Resources"
    python_gdal = next(GDAL.glob("python3.[0-9]*"), None)
    if python_gdal is None:
        print("Uso simultáneo: sin el Python de GDAL, no se comprueba")
    else:
        print("Uso simultáneo con GDAL")
        version = python_gdal.name.removeprefix("python")
        libs = recursos / f"python{version}"
        entorno = {
            **os.environ,
            "PYTHONHOME": str(recursos),
            "PYTHONPATH": os.pathsep.join(str(p) for p in (libs, libs / "lib-dynload", libs / "site-packages")),
            "PROJ_LIB": str(recursos / "proj"),
        }
        otro = (
            "import sys\n"
            "from osgeo import ogr\n"
            "ogr.UseExceptions()\n"
            "ds = ogr.Open(sys.argv[1], 1)\n"
            "capa = ds.GetLayerByName('ejes')\n"
            "ds.StartTransaction()\n"
            "f = capa.GetFeature(5); f.SetField('nombre', 'de GDAL'); capa.SetFeature(f)\n"
            "n = ogr.Feature(capa.GetLayerDefn()); n.SetField('nombre', 'nueva de GDAL')\n"
            "n.SetGeometry(ogr.CreateGeometryFromWkt('LINESTRING Z (1 1 1,2 2 2)')); capa.CreateFeature(n)\n"
            "print('listo', flush=True)\n"
            "sys.stdin.readline()\n"
            "ds.CommitTransaction(); ds = None\n"
            "print('hecho', flush=True)\n"
        )

        def editar(archivo):
            return subprocess.run(
                ["cargo", "test", "-q", "-p", "hipso-core", "--lib", "edit_the_file_named", "--", "--ignored", "--nocapture"],
                cwd=RAIZ, capture_output=True, text=True, env={**os.environ, "HIPSO_GPKG": str(archivo), "HIPSO_GPKG_CAPA": "ejes"},
            )

        copia = tmp / "a_la_vez.gpkg"
        shutil.copy(archivo, copia)
        hijo = subprocess.Popen([str(python_gdal), "-c", otro, str(copia)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=entorno)
        listo = hijo.stdout.readline().strip() == "listo"
        comprobar(listo, "GDAL abre una transacción de edición")
        if listo:
            r = editar(copia)
            comprobar(r.returncode != 0 and "bloqueado" in r.stdout + r.stderr, "mientras GDAL edita, HIPSO avisa de que está bloqueado")
            hijo.stdin.write("sigue\n")
            hijo.stdin.flush()
            comprobar(hijo.stdout.readline().strip() == "hecho", "GDAL confirma sus cambios")
        hijo.wait()
        ahora = elementos(copia, "ejes")
        comprobar(len(ahora) == 7 and "de GDAL" in ahora[5], "quedan los cambios de GDAL y ninguno de HIPSO")
        r = editar(copia)
        despues = elementos(copia, "ejes")
        comprobar(r.returncode == 0 and "de GDAL" in despues[5] and any("nueva de GDAL" in v for v in despues.values()), "después, HIPSO guarda sin deshacer lo de GDAL")
        # un archivo con diario WAL, como los que deja a veces QGIS
        wal = tmp / "wal.gpkg"
        shutil.copy(archivo, wal)
        con = sqlite3.connect(wal)
        con.execute("PRAGMA journal_mode = WAL")
        r = editar(wal)
        comprobar(r.returncode == 0, "con otra conexión abierta en modo WAL, HIPSO guarda")
        con.close()
        comprobar(any("añadido" in v for v in elementos(wal, "ejes").values()), "GDAL ve lo guardado en modo WAL")

print(f"\n{len(fallos)} fallo(s)")
sys.exit(1 if fallos else 0)
