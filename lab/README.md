# Laboratorios: TPC-H con el Data Gateway, supervisado por oversight

Un entorno completo en Docker Compose para probar λORM y mirar qué pasa por dentro: PostgreSQL con los datos de TPC-H, el
Data Gateway y su IDE, y oversight y su IDE. Son cinco laboratorios, que se distinguen en dónde
queda la telemetría y con qué se mira:

| Laboratorio | Métricas | Logs | Trazas | Se mira en |
| --- | --- | --- | --- | --- |
| **`lgtm`** | Prometheus | Loki | Tempo | Grafana y oversight |
| **`victoria`** | VictoriaMetrics | VictoriaLogs | VictoriaTraces | Grafana y oversight |
| **`elk`** | Elasticsearch | Elasticsearch | Elasticsearch | Kibana y oversight |
| **`tig`** | InfluxDB 3 | InfluxDB 3 | InfluxDB 3 | Grafana y oversight |
| **`sentry`** | — | GlitchTip | GlitchTip, y además los errores | GlitchTip |

Todo lo demás es igual en los cinco. Traen 22 casos listos, de una consulta
simple a miles en paralelo, que ejecuta [`dgw`](https://github.com/lambda-orm/data-gateway), el cliente de terminal; tres
vistas de los datos con siete roles; y, en el IDE, consultas, diagramas y un panel guardados por caso de uso.

## Lanzar un laboratorio

Hace falta Linux con Docker y Compose 2.24 o posterior; nada más (`dgw` va en un contenedor). Todo se ejecuta desde esta
carpeta:

```bash
cd lab
```

### `lgtm`: Prometheus, Loki y Tempo

```bash
./start lgtm
```

### `victoria`: VictoriaMetrics, VictoriaLogs y VictoriaTraces

```bash
./start victoria
```

La primera vez, Grafana descarga de grafana.com el plugin de VictoriaLogs.

### `elk`: Elasticsearch y Kibana

```bash
./start elk
```

Usa unos 3 GB de memoria. Kibana no pide usuario; abre con el tablero `TPC-H lab`, y en *Discover* están las métricas, los logs y
las trazas.

### `tig`: Telegraf, InfluxDB y Grafana

```bash
./start tig
```

El Collector manda todo a Telegraf, y Telegraf lo escribe en InfluxDB. El tablero de Grafana tiene los mismos paneles, en SQL.

### `sentry`: errores, con GlitchTip

```bash
./start sentry
```

No es Sentry sino [GlitchTip](https://glitchtip.com), que habla su misma API: Sentry en un servidor propio son más de setenta
contenedores y 16 GB de memoria; GlitchTip, dos. Se entra con **`administrator@example.com`** / `administrator`. `./run 14 16` crea las
primeras incidencias. Sirve para ver errores, y tiene límites:

- No guarda métricas.
- **oversight no lee GlitchTip**: en este laboratorio muestra el estado, el control, el diagrama y los logs de los
  contenedores, sin métricas ni trazas.
- El gateway no usa el SDK de Sentry: un servicio del laboratorio, `issues`, convierte sus peticiones fallidas en errores.

### Y después, en cualquiera

```bash
./run            # la lista de casos
./run 1          # ejecuta el caso 1
./traces off     # sin trazas, para no ocupar disco
./stop           # baja el que esté en marcha; los datos quedan
```

`./start` construye lo que falta, carga TPC-H, espera a que todo responda y muestra las direcciones. La primera vez tarda
unos minutos: descarga las imágenes y compila oversight. Las siguientes, segundos.

### Pasar de uno a otro

Corre **uno a la vez**, en las mismas direcciones. No hace falta `./stop`: con `lgtm` en marcha, `./start elk` lo
reemplaza.

- TPC-H no se vuelve a cargar: todos usan la misma base.
- La telemetría de cada uno queda en sus volúmenes, para cuando vuelvas.
- `./start` sin nombre lanza el último que se usó; la primera vez, `lgtm`.
- Para saber cuál está en marcha: `grep LAB_STACK .env`, que dice el último que se lanzó, y `docker compose ps`.

### Dónde está cada cosa

| Qué | Dónde |
| --- | --- |
| IDE del Data Gateway | http://localhost:28098, con la conexión `TPC-H` ya hecha |
| IDE de oversight | http://localhost:28099, con la conexión `lab` ya hecha. En el árbol, debajo de cada servicio, están los protocolos por los que se abre |
| Grafana (`lgtm`, `victoria`, `tig`) | http://localhost:28030, abre en el tablero `TPC-H lab` |
| Prometheus (`lgtm`) | http://localhost:28090 |
| VictoriaMetrics, VictoriaLogs y VictoriaTraces (`victoria`) | http://localhost:28090/vmui, http://localhost:28094/select/vmui y http://localhost:28095/select/vmui |
| Kibana y Elasticsearch (`elk`) | http://localhost:28096/app/dashboards#/view/lab y http://localhost:28090, sin usuario |
| InfluxDB (`tig`) | http://localhost:28090: solo su API |
| GlitchTip (`sentry`) | http://localhost:28097, con `administrator@example.com` |
| Data Gateway | REST `http://localhost:28091/tpch`, administración `:28092`, WebSocket `ws://localhost:28093/tpch`, MCP `http://localhost:28102/tpch/mcp` |
| PostgreSQL | `localhost:28054`, base `tpch` |
| oversight, para agentes | MCP `http://localhost:28100/mcp` (servicios) y `http://localhost:28101/mcp` (telemetría). [Más abajo](#con-un-agente-de-ia) |

**Usuario y contraseña de todo: `administrator` / `administrator`** (el gateway tiene además [uno por rol](#vistas-y-roles)). Es también la API key del gateway (`X-Api-Key`) y el
token de oversight. Son públicos: por eso todo se publica solo en 127.0.0.1. No lo expongas a una red.

### Opciones

| Comando | Qué hace |
| --- | --- |
| `./start lgtm`, `victoria`, `elk`, `tig` o `sentry` | Cambia de laboratorio, y queda para los próximos `./start` |
| `./start --sf 1` | Otro tamaño de TPC-H: `0.01`, `0.1` (por defecto, 600 000 líneas de pedido), `1` (6 millones) o `10` (60 millones: varios GB). Reemplaza los datos y queda para los próximos `./start` |
| `./run 1 4 11` | Varios casos, uno tras otro |
| `./run all` | Todos; termina con error si alguno falla |
| `LINES_MAX=500 ./run 4` | Más líneas de cada resultado (por defecto, 40) |
| `CALLS=20000 PARALLEL=64 ./run 11` | Cuántas consultas y cuántas a la vez, en los casos 11 y 12 |
| `./traces off`, `on` o `10%` | Apaga las trazas, las prende o guarda solo una parte; sin nada, dice cómo están. [Más abajo](#prender-y-apagar-las-trazas) |
| `./stop --clean` | Baja todo **y borra los datos de todos los laboratorios**: TPC-H, métricas, logs, trazas y lo hecho en Grafana, Kibana y GlitchTip |

¿Un puerto ocupado? Ponelo en `lab/.env`, por ejemplo `GRAFANA_PORT=3000`, y volvé a lanzar `./start`. Las variables:
`GATEWAY_PORT`, `MANAGEMENT_PORT`, `WEBSOCKET_PORT`, `GATEWAY_MCP_PORT`, `GATEWAY_IDE_PORT`, `OVERSIGHT_IDE_PORT`, `OVERSIGHT_PORT`, `OVERSIGHT_OPS_PORT`, `GRAFANA_PORT`,
`PROMETHEUS_PORT`, `VICTORIAMETRICS_PORT`, `VICTORIALOGS_PORT`, `VICTORIATRACES_PORT`,
`ELASTICSEARCH_PORT`, `KIBANA_PORT`, `INFLUXDB_PORT`, `GLITCHTIP_PORT` y `POSTGRES_PORT`.

### Prender y apagar las trazas

Cada petición al gateway deja una traza en el disco; las de su IDE empiezan en él. Si no las necesitás:

```bash
./traces off     # ninguna
./traces 10%     # una de cada diez, al azar
./traces on      # todas (por defecto)
./traces         # cómo están
```

Vale para los cinco laboratorios y queda para los próximos `./start`. Si el laboratorio está en marcha, el gateway y
su IDE se reinician: unos segundos. Las métricas y los logs siguen, con dos excepciones, porque salen de las trazas:

- En `sentry`, los errores: sin su traza, una petición fallida no llega a GlitchTip.
- En `elk` y `tig`, los percentiles de latencia de oversight.

Las trazas ya guardadas no se borran en el momento: en `lgtm` y `victoria` se van solas a los dos días; en `elk` y `tig` quedan
hasta `./stop --clean`.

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
API key son su nombre** (están en `gateway/secrets`):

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

| Proyecto | Qué tiene |
| --- | --- |
| `0 Cases of run` | Las mismas consultas de `./run`, con su número y sus datos; todas menos las de concurrencia (11, 12 y 22) |
| `1 Sales` | El diagrama de ventas; mejores clientes, un pedido con sus líneas, un cliente con todo lo suyo, pedidos pendientes |
| `2 Purchasing` | El diagrama de compras; proveedores de una pieza, stock bajo, catálogo de un proveedor, TPC-H Q2 |
| `3 Reporting` | El diagrama completo, un panel con gráficos, pedidos por año y TPC-H Q6 |
| `4 Views and roles` | Los clientes por nación, como dueño y como vendedor, y lo propio de un `clerk`, un cliente y un proveedor (el rol está en sus *options*) |
| `5 Performance` | [Los tests de performance](#los-tests-de-performance), cada uno con su objetivo, y las consultas que solo usan ellos |

Son archivos de `gateway/workspace/tpch/workbench`, montados en el gateway: `workbench.yaml`, la raíz, con lo que está fuera de los
proyectos y la referencia a cada uno, y un archivo por proyecto en `projects/`. Están desde el primer `./start`, y lo que guardes en el
IDE queda ahí, como un cambio de git. El IDE solo muestra este workbench a quien puede guardar en él: `administrator`,
`sales-manager` y `purchasing-manager`; a los demás les ofrece uno propio, en el navegador.

## Los tests de performance

En el proyecto `5 Performance` del workbench. No se ejecutan solos: abrí uno y lanzalo con *run*. Su primera pestaña dice el objetivo y qué
mirar; *Config* es su texto, que podés cambiar, y *Results* guarda sus reportes y los compara.

| Test | Para qué | Dura |
| --- | --- | --- |
| `01 Baseline, one at a time` | Cuánto tarda cada tipo de lectura sin nadie más: la referencia de todos los demás | depende |
| `02 Short reads, up to where it holds` | Cuántas lecturas cortas a la vez se responden bien: sube la carga hasta el primer nivel que no cumple | hasta 2,5 min |
| `03 A day of work` | Los tiempos que vería una persona un día normal: 40 usuarios que leen cosas distintas y piensan entre una y otra | 3 min |
| `04 What an include costs` | Cuánto agrega cada nivel de includes: los mismos pedidos solos, con sus líneas y con tres niveles | depende |
| `05 Heavy reports at once` | Cuántos reportes sobre casi todas las líneas entran a la vez: ahí el que trabaja es PostgreSQL | hasta 2,5 min |
| `06 Short reads next to reports` | Si quien pide algo chico sufre cuando otro pide reportes | 1 min |
| `07 The connections of the pool` | Qué pasa con más consultas a la vez que conexiones a la base (20) | 1,5 min |
| `08 How many rows in an answer` | Desde cuántas filas cuesta más escribir y enviar que leer, y cuánto cuestan las columnas de más | depende |
| `09 What a role costs` | Cuánto agregan los permisos: la misma consulta como dueño y como vendedor | depende |
| `10 A sudden peak` | Si se recupera solo después de un pico de 200 a la vez | 1 min |
| `11 A long run` | Si a los veinte minutos va igual que al principio: memoria que crece, conexiones que no vuelven | 20 min |
| `12 Writes` | Cuánto cuesta escribir: un pedido entra, cambia y sale, cien veces. **Escribe**: el IDE pregunta antes | depende |

Mientras corre uno, oversight muestra la CPU y la memoria de cada servicio, y sus trazas. Los que piden mucho llenan también el almacén de
trazas: `./traces 10%` lo evita.

## Los backups

En el IDE del Data Gateway, la pestaña **Backups** del source `tpch` o del stage `default` (en `infrastructure`, `out`).
Quedan en `lab/gateway/backups/daily`, que git ignora: `./stop --clean` no los borra.

Esa carpeta es el storage `disk` del gateway. En **Administration → Storages** se agregan otros (una carpeta, un FTP o un S3), y el botón
**Destination…** elige uno, con su path.

El storage dice cómo se guarda, y cada path puede decir otra cosa:

| Path | Compresión | Cifrado |
| --- | --- | --- |
| `daily`, donde van los backups de `tpch` | zstd | no |
| `monthly` | zstd | siempre, y firmado |
| `queries`, para las consultas | gzip | no |

Para probar uno cifrado, elegí `monthly` en **Destination…** y hacé un backup: la lista lo marca con un candado y dice qué claves lo abren. Para
restaurarlo pide una clave privada, que el gateway no tiene: la de `gateway/keys/operation.key`. La otra, `recovery.key`, es la de
reserva. Son públicas, como las contraseñas del laboratorio: **no las uses para nada más**. `lambdaorm backup-keys` hace unas propias.

También están en la pestaña **Actions**: **backup** hace uno y **restore…** muestra los que hay, para elegir cuál restaurar. Reemplazar las
tablas que ya tiene borra lo que haya en ellas.

```bash
curl -X POST -H 'X-Api-Key: administrator' http://localhost:28091/tpch/stages/default/backups   # lo inicia
curl -H 'X-Api-Key: administrator' http://localhost:28091/tpch/stages/default/backups           # cómo va
```

## Las consultas a archivos

En las opciones de una consulta, **Save to file** la guarda en las descargas del navegador o en un storage del gateway: elegí
**in a storage of the gateway**, `disk` y el path `queries`, y dividila en varios archivos si querés. Los escribe el gateway, así que no tiene límite de filas. Quedan en
`lab/gateway/backups/queries/tpch/exports`. Hace falta la acción `export`, que acá tiene `administrator`.

## La configuración y las contraseñas del gateway

**Administration → Settings** muestra la configuración del gateway y la cambia: `gateway/data-gateway.config.yaml` y, por cada
esquema, su carpeta. Desde **Actions** se baja o se sube en un `.zip`, o se lleva a un repositorio de git (*pull* y *push*). Para usar uno:

1. Indicá el tuyo en la pestaña **Repository**.
2. Poné su token en `lab/.env`, que git ignora y `./start` conserva: `LAB_GIT_TOKEN=…`
3. `docker compose up -d data-gateway`

Los archivos no tienen contraseñas, solo variables. Sus valores están en `gateway/secrets`, un archivo por variable, que es lo que
dejaría un script de despliegue o un agente de OpenBao. **Security → Variables** dice de dónde sale cada una.

Para ver una rotación, cambiá `gateway/secrets/CNN_TPCH` (otro usuario de PostgreSQL, o solo `max`): en unos segundos el esquema se carga con
el valor nuevo, sin reiniciar. `docker compose logs data-gateway` lo cuenta. Las claves de los usuarios sí esperan un reinicio.

## Con un agente de IA

oversight se maneja también por MCP: lo que hace su IDE lo puede hacer un agente. Son dos servidores, uno para los servicios y
otro para la telemetría. Con Claude Code:

```bash
claude mcp add --transport http oversight http://localhost:28100/mcp --header "Authorization: Bearer administrator"
claude mcp add --transport http oversight-ops http://localhost:28101/mcp --header "Authorization: Bearer administrator"
```

Para probarlo, pedile:

- "¿Cómo están los servicios?", o el prompt `health_report`.
- "¿Quién se entera si paro postgres?"
- Después de `./run 14 16`: "¿Qué errores tuvo data-gateway en la última hora y dónde empiezan?"
- "Reiniciá data-gateway con cuidado", o el prompt `restart_safely`.

El Data Gateway tiene el suyo, para consultar los datos, guardar una consulta en un storage (`export_query`) y hacer backups (`backup_*`,
`stage_backup_*`):

```bash
claude mcp add --transport http tpch http://localhost:28102/tpch/mcp --header "X-Api-Key: administrator"
```

Por ejemplo: "Guardá los pedidos en el path `queries` del storage, 50.000 por archivo".

Con esa clave un agente puede cambiar los datos y restaurar un backup. Para que haga menos, usá la de [otro rol](#vistas-y-roles).

El token `administrator` deja **parar y reiniciar los contenedores del laboratorio**, y cambiar su herramienta de despliegue. Para que un agente solo mire, agregá
`OVERSIGHT_MCP: read` a `oversight` en `compose.yaml`.

## Un recorrido

Con `lgtm` o `victoria`. En `elk` y `tig` es igual, con el tablero de cada uno y sin los enlaces del IDE del gateway a sus trazas.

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
   la derecha. Al guardar queda en el archivo de la vista, en
   `oversight/views`.
9. A la derecha de las pestañas se elige la **vista**: todo el laboratorio, el gateway con sus datos, o el camino de la telemetría
   de quien la envía a quien la muestra. Cambian la lista, el diagrama, el uso, el histórico y las trazas.
10. En la pestaña **Trazas**, quién llama a quién: ejecutá una consulta en el IDE del gateway y abrí su traza, que va del IDE al
    gateway y a cada sentencia en PostgreSQL.

11. En la pestaña **Alertas**, lo que está saltando ahora. [Acá abajo](#las-alertas), cómo hacer saltar cada una.

## Las alertas

En `lgtm` y `victoria`, Grafana tiene cuatro reglas de ejemplo, en `observability/grafana/alerts.yaml`. oversight las muestra en la pestaña **Alertas** de los
servicios, de cada vista y de cada servicio. Se evalúan cada 20 segundos.

| Alerta | Nivel | Cuándo salta | Para verla |
| --- | --- | --- | --- |
| `Nobody asks the gateway` | info | Nadie pidió datos al gateway en 5 minutos | Con el laboratorio en reposo, ya está. `./run 1` la termina |
| `The gateway refuses or fails` | warning | Respondió con error en los últimos 2 minutos | `./run 14 16` |
| `A service uses more than a core` | warning | Un contenedor usa más de un núcleo durante 30 segundos | `./run 11`, con más `CALLS` si termina antes |
| `The gateway is stopped` | critical | No hay contenedor del gateway | Pararlo desde el IDE de oversight, y volver a arrancarlo |

oversight solo las lee: se cambian y se silencian en Grafana. Nadie recibe un aviso, porque el laboratorio no tiene correo.

## Cómo está armado

```text
 dgw ───────────────┐
                    ├─► data-gateway ─► postgres (TPC-H)
 data-gateway-ide ──┘        │ OTLP        │
                             ▼             ▼
   docker, la máquina ─► otel-collector ─┬─► métricas ─┐
                                         ├─► logs ─────┼─► grafana, kibana…
                                         └─► trazas ───┤
                                                       └─► oversight-ops ─┐
 docker (estado y control) ◄── oversight ─────────────────────────────────┴─► oversight-ide
```

- **`tpch`** genera los datos con DuckDB, los carga y termina. Que figure `Exited (0)` es lo normal.
- **`otel-collector`** recibe las trazas, métricas y logs del gateway y las trazas de su IDE, y lee por su cuenta el uso de los contenedores, de la
  máquina y de PostgreSQL.
- **`oversight`** ve y controla los contenedores por el socket de Docker. **`oversight-ops`**, que no tiene el socket, lee la
  telemetría con λORM. Los dos, y su IDE, se compilan del código de este repositorio.
- **Los almacenes** de métricas, logs y trazas son los de cada laboratorio. En `victoria`, Grafana lee VictoriaMetrics y
  VictoriaTraces como si fueran Prometheus y Tempo, cuyas API hablan; VictoriaLogs, con su plugin. En `elk`, los contadores se guardan
  como lo sumado desde el anterior. Lo de `elk` y `tig` no se borra solo: crece hasta `./stop --clean`.
- **Los IDE** guardan sus conexiones solo en el navegador: sus imágenes (`tools/`) les agregan un script que escribe la del lab.

| Carpeta | Qué tiene |
| --- | --- |
| `compose.yaml` | Los servicios que comparten los laboratorios, sus versiones y sus puertos |
| `stacks/<laboratorio>/` | Lo de cada uno: sus almacenes (`compose.yaml`), adónde manda el Collector, y su tablero o sus datasources |
| `stacks/grafana.yaml`, `stacks/no-explore.yaml` | Grafana, para los que lo tienen; y el gateway sin enlaces a Grafana, para `elk`, `tig` y `sentry` |
| `cases/` | Los casos |
| `gateway/` | La configuración y los usuarios del gateway; en `secrets`, el valor de sus variables; en `keys`, las claves que abren los backups cifrados; en `workspace/tpch`, el modelo con sus vistas y el workbench |
| `oversight/` | Lo que supervisa oversight. En `common.yaml`, lo que comparten los laboratorios: los servicios, su criticidad y cómo se relacionan (`domain`), y, en `infrastructure`, quién mira (`in`: las vistas y sus roles) y a qué llega (`out`); en `<laboratorio>.yaml`, de dónde sale su telemetría. En `sources/`, dónde corren (docker, un host o kubernetes), un archivo por *source*. Todo se puede cambiar desde el IDE de oversight. En `views/`, cada vista: qué servicios muestra, en qué capas (*layers*), cómo se dibujan y qué ve cada rol de cada servicio: logs, métricas, trazas, alertas, uso (`gateway.yaml` tiene tres) |
| `observability/` | El Collector, y el tablero y las reglas de alertas de Grafana de `lgtm` y `victoria` |
| `tools/` | Las imágenes propias: el cargador de TPC-H, `dgw` y los IDE con su conexión |

Lo que guardes desde el IDE del gateway se escribe en `gateway/`, y lo que agregues, cambies o quites desde el de oversight
(servicios, *sources*, vistas, redes…), en `oversight/`: aparecen como un cambio en git.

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
