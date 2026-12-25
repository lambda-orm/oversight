# Laboratorio: TPC-H con el Data Gateway, supervisado por oversight

Un entorno completo en Docker Compose para probar λORM y mirar qué pasa por dentro: PostgreSQL con los datos de TPC-H, el
Data Gateway y su IDE, y oversight y su IDE sobre Grafana, Loki, Tempo y Prometheus. Trae 14 casos listos, de una consulta
simple a miles en paralelo, que ejecuta [`dgw`](https://github.com/lambda-orm/data-gateway), el cliente de terminal.

## Lanzarlo

Hace falta Linux con Docker y Compose 2.24 o posterior; nada más (`dgw` va en un contenedor). Desde esta carpeta:

```bash
./start          # construye, carga TPC-H y espera a que todo responda
./run            # la lista de casos
./run 1          # ejecuta el caso 1
./stop           # lo baja; los datos quedan
```

La primera vez tarda unos minutos: descarga las imágenes y compila oversight. Las siguientes, segundos.

| Qué | Dónde |
| --- | --- |
| IDE del Data Gateway | http://localhost:28098, con la conexión `TPC-H` ya hecha |
| IDE de oversight | http://localhost:28099, con la conexión `lab` ya hecha |
| Grafana | http://localhost:28030, abre en el tablero `TPC-H lab` |
| Prometheus | http://localhost:28090 |
| Data Gateway | REST `http://localhost:28091/tpch`, administración `:28092`, WebSocket `ws://localhost:28093/tpch` |
| PostgreSQL | `localhost:28054`, base `tpch` |

**Usuario y contraseña de todo: `administrator` / `administrator`.** Es también la API key del gateway (`X-Api-Key`) y el
token de oversight. Son públicos: por eso todo se publica solo en 127.0.0.1. No lo expongas a una red.

### Opciones

| Comando | Qué hace |
| --- | --- |
| `./start --sf 1` | Otro tamaño de TPC-H: `0.01`, `0.1` (por defecto, 600 000 líneas de pedido), `1` (6 millones) o `10` (60 millones: varios GB). Reemplaza los datos y queda para los próximos `./start` |
| `./run 1 4 11` | Varios casos, uno tras otro |
| `./run all` | Todos; termina con error si alguno falla |
| `LINES_MAX=500 ./run 4` | Más líneas de cada resultado (por defecto, 40) |
| `CALLS=20000 PARALLEL=64 ./run 11` | Cuántas consultas y cuántas a la vez, en los casos 11 y 12 |
| `./stop --clean` | Baja todo **y borra los datos**: TPC-H, métricas, logs, trazas y lo hecho en Grafana |

¿Un puerto ocupado? Ponelo en `lab/.env`, por ejemplo `GRAFANA_PORT=3000`, y volvé a lanzar `./start`. Las variables:
`GATEWAY_PORT`, `MANAGEMENT_PORT`, `WEBSOCKET_PORT`, `GATEWAY_IDE_PORT`, `OVERSIGHT_IDE_PORT`, `GRAFANA_PORT`,
`PROMETHEUS_PORT` y `POSTGRES_PORT`.

## Los casos

| # | Caso | Qué muestra |
| --- | --- | --- |
| 1 | Consulta simple | Filtro, columnas, orden y página |
| 2 | Relaciones | Filtrar y traer columnas de otras entidades: λORM escribe los joins |
| 3 | Un include | Un pedido con su cliente y sus líneas |
| 4 | Varios includes anidados | Clientes → nación → región, y pedidos → líneas → pieza y proveedor → nación |
| 5 | Includes con filtro propio | Cada nivel con su filtro, sus columnas y su orden |
| 6 | TPC-H Q1 | Totales sobre casi todas las líneas |
| 7 | TPC-H Q3 | Los diez pedidos sin enviar de más ingresos |
| 8 | TPC-H Q5 | Ingresos por nación, cruzando seis tablas |
| 9 | El plan | El SQL que λORM ejecutaría, sin ejecutarlo |
| 10 | Streaming | 50 000 filas a medida que se leen |
| 11 | Concurrencia | 5000 consultas cortas, 32 a la vez |
| 12 | Concurrencia con includes | 1000 árboles de clientes, 16 a la vez |
| 13 | Escrituras | Inserta un pedido con sus líneas, lo cambia, lo lee y lo borra |
| 14 | Un error a propósito | Una propiedad que no existe: un 400, y su traza |

Cada uno muestra la consulta, sus datos, el resultado y lo que tardó. Los de concurrencia, en cambio, dan las respuestas y
los fallos, las consultas por segundo y los percentiles.

> **No son un benchmark.** Cada consulta es un proceso `dgw` nuevo con su conexión, y los tiempos incluyen su arranque: con
> muchas a la vez, el límite suele ser lanzar procesos y no el gateway. Lo que tarda el gateway está en Grafana.

### Agregar uno

Un archivo `cases/15-lo-que-sea.sh`: su primera línea, `# …`, es el título, y `q` ejecuta y muestra una consulta. No hay
que reiniciar nada.

```bash
# Las piezas más caras
q -o table 'Parts.map(p => [p.name, p.retailPrice]).sort(p => desc(p.retailPrice)).page(1, 5)'
```

### Con `dgw` directamente

```bash
docker compose exec dgw dgw health
docker compose exec dgw dgw execute 'Regions' -o table

# o con un dgw instalado en tu máquina
export DATA_GATEWAY_URL=http://localhost:28091/tpch DATA_GATEWAY_API_KEY=administrator
dgw execute 'Nations.include(p => p.region)'
```

## Un recorrido

1. `./run 4`, y la misma consulta en el IDE del Data Gateway: el esquema `tpch`, *Query 1*, con sus datos en *data*. *plan*
   muestra el SQL de cada include.
2. `./run 11 12`, con Grafana abierto: suben las peticiones, y se ven la latencia, las consultas por entidad, el pool y la
   CPU de cada contenedor. Las métricas llegan cada 10 segundos.
3. En el mismo tablero, abajo, las trazas de las peticiones lentas: una lleva de la petición HTTP a cada sentencia SQL.
4. `./run 14`: su traza aparece en la tabla de las rechazadas.
5. En el IDE de oversight: el estado de cada servicio, el diagrama de cómo se relacionan y, en `data-gateway`, sus métricas,
   logs y trazas. Desde ahí también se para: hacelo con `data-gateway`, lanzá `./run 1` para verlo fallar, y arrancalo.

## Cómo está armado

```text
 dgw ───────────────┐
                    ├─► data-gateway ─► postgres (TPC-H)
 data-gateway-ide ──┘        │ OTLP        │
                             ▼             ▼
   docker, la máquina ─► otel-collector ─┬─► prometheus ─┐
                                         ├─► loki ───────┼─► grafana
                                         └─► tempo ──────┤
                                                         └─► oversight-ops ─┐
 docker (estado y control) ◄── oversight ───────────────────────────────────┴─► oversight-ide
```

- **`tpch`** genera los datos con DuckDB, los carga y termina. Que figure `Exited (0)` es lo normal.
- **`otel-collector`** recibe las trazas, métricas y logs del gateway, y lee por su cuenta el uso de los contenedores, de la
  máquina y de PostgreSQL.
- **`oversight`** ve y controla los contenedores por el socket de Docker. **`oversight-ops`**, que no tiene el socket, lee la
  telemetría con λORM. Los dos se compilan de [`packages/oversight`](../packages/oversight), el código de este repositorio.
- **Los IDE** guardan sus conexiones solo en el navegador: `tools/ide` les agrega un script que escribe la del lab.

| Carpeta | Qué tiene |
| --- | --- |
| `compose.yaml` | Los servicios, sus versiones y sus puertos |
| `cases/` | Los casos |
| `gateway/` | La configuración del gateway y el modelo de TPC-H (`workspace/tpch/lambdaORM.yaml`) |
| `oversight/` | El escenario y el catálogo de servicios |
| `observability/` | El Collector, Prometheus, Loki, Tempo y el tablero de Grafana |
| `tools/` | Las imágenes propias: el cargador de TPC-H, `dgw` y los IDE con su conexión |

Lo que guardes desde el IDE del gateway se escribe en `gateway/workspace`: aparece como un cambio en git.

## Si algo falla

- **Un servicio no arranca:** `docker compose ps -a` y `docker compose logs <servicio>`. Tras cambiar un archivo de
  configuración, `docker compose restart <servicio>`.
- **Un IDE no tiene su conexión, o la cambiaste:** borrá los datos de `localhost:28098` (o `28099`) en el navegador y recargá.
- **Los gráficos de CPU y memoria del proceso salen vacíos en oversight:** el gateway no publica esas métricas; mirá las del
  contenedor.
- **Faltan trazas tras una carga grande:** el gateway descarta las que no alcanza a exportar, para no frenar las consultas.
- **Empezar de cero:** `./stop --clean && ./start`.
