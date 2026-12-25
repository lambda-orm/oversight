# Laboratorios: TPC-H con el Data Gateway, supervisado por oversight

Un entorno completo en Docker Compose para probar λORM y mirar qué pasa por dentro: PostgreSQL con los datos de TPC-H, el
Data Gateway y su IDE, y oversight y su IDE. Son dos laboratorios, que se distinguen en dónde queda la telemetría:

| Laboratorio | Métricas | Logs | Trazas |
| --- | --- | --- | --- |
| **`lgtm`** | Prometheus | Loki | Tempo |
| **`victoria`** | VictoriaMetrics | VictoriaLogs | VictoriaTraces |

Todo lo demás es igual en los dos, también el tablero de Grafana. Traen 22 casos listos, de una consulta
simple a miles en paralelo, que ejecuta [`dgw`](https://github.com/lambda-orm/data-gateway), el cliente de terminal; tres
vistas de los datos con siete roles; y, en el IDE, consultas, diagramas y un panel guardados por caso de uso.

## Lanzarlo

Hace falta Linux con Docker y Compose 2.24 o posterior; nada más (`dgw` va en un contenedor). Desde esta carpeta:

```bash
./start          # construye, carga TPC-H y espera a que todo responda: el laboratorio lgtm
./start victoria # o el otro
./run            # la lista de casos
./run 1          # ejecuta el caso 1
./stop           # lo baja; los datos quedan
```

La primera vez tarda unos minutos: descarga las imágenes y compila oversight. Las siguientes, segundos.

Corre **uno a la vez**, en las mismas direcciones: `./start victoria` con `lgtm` en marcha lo reemplaza, sin volver a cargar
TPC-H, y al revés. La telemetría de cada uno queda en sus volúmenes para cuando vuelvas. `./start` sin nombre lanza el último
que se usó. Grafana, en `victoria`, descarga de grafana.com el plugin de VictoriaLogs la primera vez.

| Qué | Dónde |
| --- | --- |
| IDE del Data Gateway | http://localhost:28098, con la conexión `TPC-H` ya hecha |
| IDE de oversight | http://localhost:28099, con la conexión `lab` ya hecha |
| Grafana | http://localhost:28030, abre en el tablero `TPC-H lab` |
| Prometheus (`lgtm`) | http://localhost:28090 |
| VictoriaMetrics, VictoriaLogs y VictoriaTraces (`victoria`) | http://localhost:28090/vmui, http://localhost:28094/select/vmui y http://localhost:28095/select/vmui |
| Data Gateway | REST `http://localhost:28091/tpch`, administración `:28092`, WebSocket `ws://localhost:28093/tpch` |
| PostgreSQL | `localhost:28054`, base `tpch` |

**Usuario y contraseña de todo: `administrator` / `administrator`** (el gateway tiene además [uno por rol](#vistas-y-roles)). Es también la API key del gateway (`X-Api-Key`) y el
token de oversight. Son públicos: por eso todo se publica solo en 127.0.0.1. No lo expongas a una red.

### Opciones

| Comando | Qué hace |
| --- | --- |
| `./start victoria`, `./start lgtm` | Cambia de laboratorio, y queda para los próximos `./start` |
| `./start --sf 1` | Otro tamaño de TPC-H: `0.01`, `0.1` (por defecto, 600 000 líneas de pedido), `1` (6 millones) o `10` (60 millones: varios GB). Reemplaza los datos y queda para los próximos `./start` |
| `./run 1 4 11` | Varios casos, uno tras otro |
| `./run all` | Todos; termina con error si alguno falla |
| `LINES_MAX=500 ./run 4` | Más líneas de cada resultado (por defecto, 40) |
| `CALLS=20000 PARALLEL=64 ./run 11` | Cuántas consultas y cuántas a la vez, en los casos 11 y 12 |
| `./stop --clean` | Baja todo **y borra los datos de los dos**: TPC-H, métricas, logs, trazas y lo hecho en Grafana |

¿Un puerto ocupado? Ponelo en `lab/.env`, por ejemplo `GRAFANA_PORT=3000`, y volvé a lanzar `./start`. Las variables:
`GATEWAY_PORT`, `MANAGEMENT_PORT`, `WEBSOCKET_PORT`, `GATEWAY_IDE_PORT`, `OVERSIGHT_IDE_PORT`, `GRAFANA_PORT`,
`PROMETHEUS_PORT`, `VICTORIAMETRICS_PORT`, `VICTORIALOGS_PORT`, `VICTORIATRACES_PORT` y `POSTGRES_PORT`.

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
| 15 | Roles | La misma consulta con varios usuarios: otras filas y otras columnas |
| 16 | Roles, lo que no pueden | Lecturas y escrituras rechazadas con un 403 |
| 17 | Muchísimas filas | Hasta un millón de líneas, con todas sus columnas, por streaming |
| 18 | Lo mismo con cinco columnas | Cuánto cuesta traer columnas de más |
| 19 | Muchas filas con joins | Cada línea con su pedido, cliente, nación, pieza y proveedor |
| 20 | Muchas filas con includes | 15 000 clientes con todos sus pedidos y todas sus líneas |
| 21 | Streaming o una sola respuesta | Las mismas 500 000 líneas de las dos formas |
| 22 | Varias lecturas grandes a la vez | 8 lectores de 250 000 líneas cada uno |

Las mismas consultas están en el IDE, en la carpeta `0 Cases of run` [del workbench](#el-workbench), menos las de
concurrencia (11, 12 y 22): lanzar muchas a la vez solo se puede con `./run`. El 9 se ve con *plan*, y el 13 son cinco consultas, para
ejecutar en orden.

Cada caso muestra la consulta, sus datos, el resultado y lo que tardó. Los de concurrencia, en cambio, dan las respuestas y
los fallos, las consultas por segundo y los percentiles.

> **No son un benchmark.** Cada consulta es un proceso `dgw` nuevo con su conexión, y los tiempos incluyen su arranque: con
> muchas a la vez, el límite suele ser lanzar procesos y no el gateway. Lo que tarda el gateway está en Grafana.

### Traer muchísimas filas

Los casos 17 a 22 leen cada fila solo para contarla, y dan las filas, los MB, cuándo llegó la primera y las filas por
segundo. Con SF 0.1 la tabla más grande, `LineItems`, tiene 600 000 filas; para más, otra escala y otro tope:

```bash
./start --sf 1                    # 6 millones de líneas; reemplaza los datos cargados
ROWS=6100000 ./run 17 18 19       # todas (el tope es de un millón)
CUSTOMERS=150000 ./run 20
READERS=16 ROWS=1000000 ./run 22
```

Por streaming, el gateway manda las filas a medida que las lee. En una sola respuesta (la segunda mitad del 21) la primera
llega al final: con muchas filas, subí `ROWS` de a poco. La memoria de cada contenedor se ve en Grafana. En el IDE las
mismas consultas se detienen en las 100 000 filas.

### Agregar uno

Un archivo `cases/17-lo-que-sea.sh`: su primera línea, `# …`, es el título, y `q` ejecuta y muestra una consulta. No hay
que reiniciar nada.

```bash
# Las piezas más caras
q -o table 'Parts.map(p => [p.name, p.retailPrice]).sort(p => desc(p.retailPrice)).page(1, 5)'
```

Dentro de un caso, `as seller 'Customers.page(1, 5)'` hace lo mismo que `q` con otro usuario.

### Con `dgw` directamente

```bash
docker compose exec dgw dgw health
docker compose exec dgw dgw execute 'Regions' -o table

# o con un dgw instalado en tu máquina
export DATA_GATEWAY_URL=http://localhost:28091/tpch DATA_GATEWAY_API_KEY=administrator
dgw execute 'Nations.include(p => p.region)'
```

## Vistas y roles

El modelo (`gateway/workspace/tpch/lambdaORM.yaml`) tiene tres vistas además de `default`, que es todo. Cada una dice qué
entidades existen, y sus roles, qué filas y columnas lee y escribe cada quien. Hay un usuario por rol, y **su contraseña y su
API key son su nombre**:

| Usuario | Vista y rol | Qué puede |
| --- | --- | --- |
| `administrator` | `default`, y todos los de abajo | Todo, y administrar el gateway |
| `sales-manager` | `sales.manager` | Lee todo lo de ventas; escribe clientes, pedidos y líneas |
| `seller` | `sales.seller` | Los clientes de su nación (Alemania), sin saldo y con el teléfono enmascarado |
| `clerk` | `sales.clerk` | Los pedidos que registró; cambia su estado y su prioridad |
| `customer` | `sales.customer` | Sus datos y sus pedidos (es el cliente 7); cambia su dirección y su teléfono |
| `purchasing-manager` | `purchasing.manager` | Lee y escribe piezas, proveedores y ofertas |
| `supplier` | `purchasing.supplier` | Lo que ofrece (es el proveedor 7); cambia su stock, no su costo |
| `analyst` | `reporting.analyst` | Lee todo sin los datos personales de los clientes, hasta 10 000 filas por consulta |

Quién es cada uno (su nación, su número de cliente…) está en su `context`, en `gateway/data-gateway.config.yaml`. Para probarlos:

- **En el IDE:** `administrator` cambia de vista en la página del esquema `tpch`. O agregá otra conexión a
  `data-gateway:9292`, con usuario y contraseña de otro.
- **Con `dgw`:** `--view sales.seller` como `administrator`, o `--api-key seller`.

`seller`, `clerk` y `customer` no ven las líneas de los pedidos: el filtro de un rol solo usa columnas de la propia entidad,
y una línea no dice de qué cliente es.

## El workbench

En el IDE, dentro del esquema `tpch`, *workbench* ya trae lo guardado por caso de uso. En cada elemento, la segunda pestaña
es la consulta, el diagrama o el panel:

| Carpeta | Qué tiene |
| --- | --- |
| `0 Cases of run` | Las mismas consultas de `./run`, con su número y sus datos; todas menos las de concurrencia (11, 12 y 22) |
| `1 Sales` | El diagrama de ventas; mejores clientes, un pedido con sus líneas, un cliente con todo lo suyo, pedidos pendientes |
| `2 Purchasing` | El diagrama de compras; proveedores de una pieza, stock bajo, catálogo de un proveedor, TPC-H Q2 |
| `3 Reporting` | El diagrama completo, un panel con gráficos, pedidos por año y TPC-H Q6 |
| `4 Views and roles` | Los clientes por nación, como dueño y como vendedor, y lo propio de un `clerk`, un cliente y un proveedor (el rol está en sus *options*) |

Son archivos de `gateway/workspace/tpch/workbench`, montados en el gateway: están desde el primer `./start`, y lo que guardes
en el IDE queda ahí, como un cambio de git. El IDE solo muestra este workbench a quien puede guardar en él: `administrator`,
`sales-manager` y `purchasing-manager`; a los demás les ofrece uno propio, en el navegador.

## Un recorrido

1. `./run 4`, y en el IDE del Data Gateway `0 Cases of run` › `04 Nested includes`: *run* la ejecuta y *plan*
   muestra el SQL de cada include.
2. `./run 11 12`, con Grafana abierto: suben las peticiones, y se ven la latencia, las consultas por entidad, el pool y la
   CPU de cada contenedor. Las métricas llegan cada 10 segundos.
3. En el mismo tablero, abajo, las trazas de las peticiones lentas: una lleva de la petición HTTP a cada sentencia SQL.
4. `./run 14 16`: sus trazas aparecen en la tabla de las rechazadas.
5. `./run 17 22`, y en el IDE de oversight la pestaña *History*: un gráfico por métrica; arriba se eligen los servicios, cada
   uno con su color, y las métricas.
6. `./run 15`, y en el IDE las `15 Roles` de `0 Cases of run`: qué ve cada rol.
7. En el IDE de oversight: el estado de cada servicio, el diagrama de cómo se relacionan y, en `data-gateway`, sus métricas,
   logs y trazas. Desde ahí también se para: hacelo con `data-gateway`, lanzá `./run 1` para verlo fallar, y arrancalo.
8. En la pestaña *Diagram*, el lápiz de la barra de arriba acomoda los grupos en una grilla de 12 columnas: arrastrá cada
   uno a su lugar, su esquina para darle tamaño y su ícono para ponerlo horizontal o vertical; o escribilo en el panel de
   la derecha. Al guardar queda en `oversight/diagram/layout.yaml`.

## Cómo está armado

```text
 dgw ───────────────┐
                    ├─► data-gateway ─► postgres (TPC-H)
 data-gateway-ide ──┘        │ OTLP        │
                             ▼             ▼
   docker, la máquina ─► otel-collector ─┬─► métricas ─┐
                                         ├─► logs ─────┼─► grafana
                                         └─► trazas ───┤
                                                       └─► oversight-ops ─┐
 docker (estado y control) ◄── oversight ─────────────────────────────────┴─► oversight-ide
```

- **`tpch`** genera los datos con DuckDB, los carga y termina. Que figure `Exited (0)` es lo normal.
- **`otel-collector`** recibe las trazas, métricas y logs del gateway, y lee por su cuenta el uso de los contenedores, de la
  máquina y de PostgreSQL.
- **`oversight`** ve y controla los contenedores por el socket de Docker. **`oversight-ops`**, que no tiene el socket, lee la
  telemetría con λORM. Los dos, y su IDE, se compilan del código de este repositorio.
- **Los almacenes** de métricas, logs y trazas son los de cada laboratorio. En `victoria`, Grafana lee VictoriaMetrics y
  VictoriaTraces como si fueran Prometheus y Tempo, cuyas API hablan; VictoriaLogs, con su plugin.
- **Los IDE** guardan sus conexiones solo en el navegador: sus imágenes (`tools/`) les agregan un script que escribe la del lab.

| Carpeta | Qué tiene |
| --- | --- |
| `compose.yaml` | Los servicios que comparten los dos laboratorios, sus versiones y sus puertos |
| `stacks/lgtm/`, `stacks/victoria/` | Lo de cada uno: sus almacenes (`compose.yaml`), adónde manda el Collector, los datasources de Grafana y de dónde lee oversight |
| `cases/` | Los casos |
| `gateway/` | La configuración y los usuarios del gateway; en `workspace/tpch`, el modelo con sus vistas y el workbench |
| `oversight/` | El escenario y el catálogo de servicios comunes; en `diagram/layout.yaml`, cómo se acomoda el diagrama |
| `observability/` | El Collector y el tablero de Grafana |
| `tools/` | Las imágenes propias: el cargador de TPC-H, `dgw` y los IDE con su conexión |

Lo que guardes desde el IDE del gateway se escribe en `gateway/workspace`: aparece como un cambio en git.

## Si algo falla

- **Un servicio no arranca:** `docker compose ps -a` y `docker compose logs <servicio>`. Tras cambiar un archivo de
  configuración, `docker compose restart <servicio>`.
- **Un IDE no tiene su conexión, o la cambiaste:** borrá los datos de `localhost:28098` (o `28099`) en el navegador y recargá.
- **`docker compose` dice que falta `LAB_STACK`:** todavía no hay `.env`; lo escribe `./start`.
- **Falta el panel de logs en el Grafana de `victoria`:** no pudo descargar su plugin; con internet, `docker compose restart grafana`.
- **Los gráficos de CPU y memoria del proceso salen vacíos en oversight:** el gateway no publica esas métricas; mirá las del
  contenedor.
- **Faltan trazas tras una carga grande:** el gateway descarta las que no alcanza a exportar, para no frenar las consultas.
- **Empezar de cero:** `./stop --clean && ./start`.
