# Running oversight

The same binary, four ways (each folder has its files):

| How | Files | When |
| --- | --- | --- |
| Linux daemon (systemd) | [systemd/](systemd/README.md) | A host whose Docker engine (or anything its scenario names) it supervises, no container for itself |
| Docker container | [docker/docker-compose.yaml](docker/docker-compose.yaml) | Next to the compose project it supervises (the image `flaviorita/oversight`) |
| Kubernetes pod | [kubernetes/oversight.yaml](kubernetes/oversight.yaml) | One oversight per scenario in a cluster (a Deployment + Service); the `kubernetes` platform is stage A9 |
| Kubernetes daemon | [kubernetes/oversight-daemonset.yaml](kubernetes/oversight-daemonset.yaml) | One per node, each supervising its node's Docker engine |

In every case: the scenario at `OVERSIGHT_CONFIG`, the desired state in `OVERSIGHT_STATE`, the API on `OVERSIGHT_LISTEN`
(loopback by default) published only behind the environment's gateway (docs/OVERSIGHT.md §11.3), and `oversight health`
or `/health/ready` as its check.
