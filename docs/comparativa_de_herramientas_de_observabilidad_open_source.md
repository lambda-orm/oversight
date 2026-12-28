# Comparativa de Herramientas de Observabilidad, Paneles y Alertas (Open Source)

Esta guía recopila tanto las alternativas clásicas más populares del ecosistema *open source* como las opciones modernas escritas en **Rust**, detallando su arquitectura, capacidades, licencias y mecanismos de persistencia.

---

## 1. Resumen Comparativo Rápido

| Herramienta | Lenguaje | Licencia | Qué cubre | Alertas | Paneles (UI) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Grafana** | Go / TypeScript | AGPLv3 | Visualización y alertas agnósticas | Sí (Unificadas + Alertmanager) | Sí (Referencia del mercado) |
| **OpenObserve** | **Rust** (UI en Vue/TS) | AGPLv3 | Logs, métricas, trazas (Todo en uno) | Sí (Tiempo real y programadas) | Sí (Arribar/soltar, importa Grafana) |
| **GreptimeDB** | **Rust** | Apache 2.0 | BD de observabilidad (Métricas, logs, trazas) | No (Requiere Grafana u otra) | Dashboard básico / Consulta |
| **Quickwit** | **Rust** | AGPLv3 | Motor de búsqueda de logs y trazas | No (Requiere Grafana u otra) | UI de búsqueda básica |
| **Vector** | **Rust** | MPL 2.0 | Recolección, transformación y enrutamiento | No (Solo filtra/enruta eventos) | No (CLI / API) |
| **Prometheus + Alertmanager** | Go | Apache 2.0 | Métricas y enrutamiento de alertas | Sí (Muy potentes) | Básicos (Se suele usar Grafana) |
| **Zabbix** | C / Go / PHP | AGPLv3 | Monitorización clásica todo en uno | Sí (Multinivel y escalados) | Sí (Integrados y plantillas) |
| **Netdata** | C / Go / Rust | GPLv3 | Métricas de alta frecuencia y tiempo real | Sí (Umbrales y anomalías) | Sí (Automáticos en tiempo real) |
| **OpenSearch** | Java / TypeScript | Apache 2.0 | Búsqueda, logs, analítica | Sí (Consultas y anomalías) | Sí (OpenSearch Dashboards) |
| **SigNoz** | Go / TypeScript | Apache 2.0 (Core) | Observabilidad OpenTelemetry | Sí (Reglas sobre señales OTel) | Sí (Integrados) |
| **Uptime Kuma** | JavaScript (Node.js) | MIT | Disponibilidad externa (HTTP, API, SSL) | Sí (Múltiples canales) | Sí (Sencillos y limpios) |
| **Perses** | Go / TypeScript | Apache 2.0 | Dashboards como código (CNCF) | No (Se apoya en externas) | Sí (Estándar para métricas) |

---

## 2. Herramientas Escritas en Rust

### OpenObserve
* **Qué cubre:** Plataforma completa de observabilidad (logs, métricas y trazas) diseñada como reemplazo directo de pilas complejas (ELK, Grafana + Loki + Tempo).
* **Alertas y paneles:** Incluye editor de paneles arrastrar/soltar (compatible con importación de tableros de Grafana) y un motor de alertas tanto en tiempo real como programadas hacia Slack, email, PagerDuty o webhooks.
* **Características:** Se despliega en un único binario con un consumo mínimo de memoria RAM. Utiliza compresión columnar (Parquet) y Apache DataFusion para consultas rápidas.
* **Lenguaje:** Rust (backend) / Vue.js + TypeScript (frontend).
* **Licencia:** AGPLv3.
* **Persistencia:**
  * *Configuración de arranque:* Variables de entorno (`ZO_*`) o `values.yaml` (Helm).
  * *Metadatos (alertas, paneles, usuarios):* SQLite local (modo *standalone*) o PostgreSQL / `etcd` (modo clúster).
  * *Datos (logs, métricas, trazas):* Disco local o Object Storage (S3, MinIO, GCS, Azure Blob).

### GreptimeDB
* **Qué cubre:** Base de datos unificada de series temporales y observabilidad para métricas, logs y trazas.
* **Alertas y paneles:** Orientada a almacenamiento y consulta (soporta SQL y PromQL). Cuenta con una interfaz básica de exploración y consultas, pero en producción suele conectarse a Grafana para visualización y alertas.
* **Características:** Arquitectura distribuida o *standalone*, diseñada para sustituir a Prometheus/Loki/InfluxDB en el backend con un motor eficiente en Rust.
* **Lenguaje:** Rust.
* **Licencia:** Apache 2.0.
* **Persistencia:**
  * *Configuración de arranque:* Ficheros TOML y argumentos CLI.
  * *Metadatos:* Disco local (*standalone*) o componente `Metasrv` (clúster).
  * *Datos:* WAL (Write-Ahead Log) local + ficheros SST en disco local, S3/compatible, GCS, Azure o HDFS.

### Quickwit
* **Qué cubre:** Motor de búsqueda distribuido y ligero para logs y trazas, diseñado específicamente para funcionar sobre almacenamiento de objetos en la nube.
* **Alertas y paneles:** Dispone de una interfaz web para explorar índices y consultas rápidas, pero carece de motor de alertas propio; suele integrarse como fuente de datos en Grafana.
* **Características:** Sin estado (*stateless*) para los nodos de búsqueda, búsquedas en sub-segundos sobre S3 y consumo muy bajo frente a Elasticsearch.
* **Lenguaje:** Rust.
* **Licencia:** AGPLv3.
* **Persistencia:**
  * *Configuración de arranque:* Ficheros YAML y variables de entorno (`QW_*`).
  * *Metadatos (Metastore):* Fichero local (`file://`), S3 o PostgreSQL (`metastore_uri`).
  * *Datos (Índices):* Disco local (`file://`) o Object Storage (`s3://`, `gs://`, `azure://`).

### Vector (por Datadog)
* **Qué cubre:** Pipeline de observabilidad para recolectar, transformar, filtrar y enrutar logs y métricas desde cualquier origen hacia cualquier destino.
* **Alertas y paneles:** No tiene interfaz gráfica de paneles ni motor de alertas final, pero permite filtrar eventos críticos y redirigirlos a sistemas de alerta o webhooks.
* **Características:** Altísimo rendimiento, bajo uso de CPU/RAM y lenguaje de transformación propio (VRL) muy seguro y expresivo.
* **Lenguaje:** Rust.
* **Licencia:** MPL 2.0.
* **Persistencia:**
  * *Configuración de arranque:* Ficheros TOML, YAML o JSON.
  * *Metadatos / Estado:* Búferes en memoria o en disco local para garantizar entregas y evitar pérdida de datos si el destino cae.
  * *Datos:* No almacena datos a largo plazo; los reenvía a destinos como OpenObserve, GreptimeDB, Quickwit, Elasticsearch, S3, etc.

---

## 3. Alternativas Clásicas y Otras Tecnologías

### Grafana
* **Qué cubre:** Plataforma estándar para visualización unificada y gestión de alertas sobre decenas de fuentes de datos.
* **Alertas y paneles:** Motor de alertas unificado (reglas, silencios, políticas de enrutamiento) y el editor de paneles más completo del mercado.
* **Características:** Arquitectura extensible mediante plugins; no almacena métricas ni logs propios.
* **Lenguaje:** Go (backend) / TypeScript (frontend).
* **Licencia:** AGPLv3.
* **Persistencia:**
  * *Configuración de arranque:* Fichero `grafana.ini` o variables de entorno (`GF_*`).
  * *Metadatos (dashboards, alertas, usuarios):* SQLite (por defecto), PostgreSQL o MySQL.
  * *Datos:* No aplica (consulta fuentes externas).

### Prometheus + Alertmanager
* **Qué cubre:** Recolección (pull) y almacenamiento de métricas de series temporales, junto con la gestión avanzada de alertas.
* **Alertas y paneles:** Alertmanager ofrece deduplicación, agrupación, inhibiciones y silencios de nivel empresarial. Paneles web básicos (normalmente se usa Grafana encima).
* **Características:** Estándar de facto en Kubernetes y entornos *cloud-native*, lenguaje de consulta PromQL.
* **Lenguaje:** Go.
* **Licencia:** Apache 2.0.
* **Persistencia:**
  * *Configuración:* Ficheros YAML (`prometheus.yml`, `alertmanager.yml`) y ficheros de reglas.
  * *Datos:* TSDB local en disco (o almacenamiento remoto vía *remote_write* hacia Thanos, Mimir, GreptimeDB, etc.).

### Zabbix
* **Qué cubre:** Monitorización integral *todo en uno* de infraestructura clásica, redes (SNMP), servidores, bases de datos y aplicaciones.
* **Alertas y paneles:** Alertas nativas multinivel con escalados y ventanas de mantenimiento. Paneles y plantillas listas para usar desde el primer minuto.
* **Características:** Agentes ligeros para múltiples SO, descubrimiento automático de red y muy maduro en entornos corporativos.
* **Lenguaje:** C (servidor/proxy), Go (Agent 2), PHP (interfaz web).
* **Licencia:** AGPLv3.
* **Persistencia:**
  * *Configuración:* Ficheros `.conf` (`zabbix_server.conf`).
  * *Metadatos y datos:* Base de datos relacional (PostgreSQL/TimescaleDB, MySQL/MariaDB).

### Netdata
* **Qué cubre:** Monitorización de métricas de sistema y aplicaciones con resolución de hasta 1 segundo.
* **Alertas y paneles:** Paneles generados automáticamente sin configuración previa y cientos de alertas preconfiguradas con detección de anomalías por *machine learning* local.
* **Características:** Instalable en segundos, excelente para diagnóstico en vivo y bajo consumo.
* **Lenguaje:** C (agente principal), Go (colectores), partes modernas en Rust.
* **Licencia:** GPLv3 (agente) / Licencia propietaria en funciones avanzadas de Netdata Cloud.
* **Persistencia:**
  * *Configuración:* Ficheros `.conf` en `/etc/netdata`.
  * *Datos:* Motor de almacenamiento interno (`dbengine`) en disco local con compresión y retención circular.

### OpenSearch (con OpenSearch Dashboards)
* **Qué cubre:** Motor de búsqueda, analítica de logs a gran escala y observabilidad.
* **Alertas y paneles:** Plugin nativo de alertas basado en consultas y detección de anomalías, más paneles completos en OpenSearch Dashboards.
* **Características:** Fork *open source* de Elasticsearch y Kibana impulsado por AWS y la comunidad.
* **Lenguaje:** Java (backend) / TypeScript (dashboards).
* **Licencia:** Apache 2.0.
* **Persistencia:**
  * *Configuración:* `opensearch.yml` y `opensearch_dashboards.yml`.
  * *Metadatos y datos:* Índices en disco local (o *tiered storage* en S3 para índices antiguos/congelados).

### SigNoz
* **Qué cubre:** Plataforma de observabilidad unificada (métricas, logs y trazas) nativa para OpenTelemetry.
* **Alertas y paneles:** Paneles y alertas integrados directamente sobre señales OTel.
* **Características:** Alternativa *open source* a Datadog y New Relic.
* **Lenguaje:** Go / TypeScript.
* **Licencia:** Apache 2.0 (versión *open source* principal).
* **Persistencia:**
  * *Configuración:* Variables de entorno y YAML.
  * *Metadatos:* SQLite o PostgreSQL.
  * *Datos:* Base de datos columnar ClickHouse.

### Uptime Kuma
* **Qué cubre:** Monitorización de disponibilidad externa (HTTP/S, TCP, Ping, DNS, certificados SSL, Docker).
* **Alertas y paneles:** Interfaz muy limpia y moderna con soporte para decenas de canales de notificación (Telegram, Discord, Slack, email, ntfy, etc.).
* **Características:** Muy fácil de desplegar en un solo contenedor Docker; ideal para servicios pequeños o páginas de estado públicas.
* **Lenguaje:** JavaScript (Node.js) / Vue.js.
* **Licencia:** MIT.
* **Persistencia:**
  * *Configuración, metadatos y datos:* Un único fichero SQLite (`/app/data/kuma.db`).

### Perses
* **Qué cubre:** Visualización de dashboards como código (*Dashboards as Code*), proyecto incubado en la CNCF.
* **Alertas y paneles:** Especializado en paneles estandarizados y versionables en Git; no sustituye al motor de alertas.
* **Características:** Formato JSON/YAML abierto diseñado para integrarse en flujos GitOps y ecosistemas Prometheus/Kubernetes.
* **Lenguaje:** Go / TypeScript.
* **Licencia:** Apache 2.0.
* **Persistencia:**
  * *Configuración:* Ficheros YAML.
  * *Metadatos (dashboards y fuentes):* Ficheros locales en disco (ideal para Git) o base de datos relacional (PostgreSQL).