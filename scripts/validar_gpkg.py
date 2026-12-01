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

print(f"\n{len(fallos)} fallo(s)")
sys.exit(1 if fallos else 0)
