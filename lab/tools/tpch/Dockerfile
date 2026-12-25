# Loads TPC-H into PostgreSQL: DuckDB generates it (its extension tpch, installed here: a run needs no network)
FROM python:3.12-slim
RUN pip install --no-cache-dir --root-user-action=ignore duckdb==2.0.1 "psycopg[binary]==3.*"
RUN python -c "import duckdb; duckdb.connect(config={'extension_directory': '/opt/duckdb'}).execute('install tpch')"
ENV PYTHONUNBUFFERED=1
WORKDIR /tpch
COPY load.py schema.sql indexes.sql ./
CMD ["python", "load.py"]
