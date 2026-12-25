"""TPC-H in PostgreSQL, at the scale factor SF. The database says in its comment what it has: the same SF is not loaded
again, and another one replaces it."""
import os
import tempfile
import time

import duckdb
import psycopg
from psycopg import sql

SF = os.environ.get('SF', '0.1')
MARK = f'TPC-H sf={SF}'
TABLES = ['region', 'nation', 'part', 'supplier', 'partsupp', 'customer', 'orders', 'lineitem']


def log(message):
    print(f'{time.strftime("%H:%M:%S")} {message}', flush=True)


def script(name):
    with open(name, encoding='utf-8') as file:
        return file.read()


with psycopg.connect(autocommit=True) as pg, tempfile.TemporaryDirectory() as folder:
    found = pg.execute("select shobj_description(oid, 'pg_database') from pg_database where datname = current_database()").fetchone()[0]
    if found == MARK:
        log(f'{MARK}: already loaded')
        raise SystemExit
    log(f'{MARK}: generating')
    duck = duckdb.connect(f'{folder}/tpch.duckdb', config={'extension_directory': '/opt/duckdb'})
    duck.execute('load tpch')
    duck.execute(f'call dbgen(sf={float(SF)})')
    # all or nothing: a load that is interrupted leaves what there was
    with pg.transaction():
        for table in reversed(TABLES):
            pg.execute(sql.SQL('drop table if exists {} cascade').format(sql.Identifier(table)))
        pg.execute(script('schema.sql'))
        for table in TABLES:
            path = f'{folder}/{table}.csv'
            duck.execute(f"copy {table} to '{path}' (format csv, header false)")
            with open(path, 'rb') as file, pg.cursor() as cursor:
                with cursor.copy(sql.SQL('copy {} from stdin (format csv)').format(sql.Identifier(table))) as copy:
                    while chunk := file.read(1 << 20):
                        copy.write(chunk)
                log(f'{table}: {cursor.rowcount} rows')
            os.remove(path)
        log('keys and indexes')
        pg.execute(script('indexes.sql'))
        pg.execute(sql.SQL('comment on database {} is {}').format(sql.Identifier(pg.info.dbname), sql.Literal(MARK)))
    pg.execute('vacuum analyze')
    log(f'{MARK}: loaded')
