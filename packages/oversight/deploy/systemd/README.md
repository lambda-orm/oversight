# oversight as a Linux daemon

```bash
sudo useradd --system --no-create-home --shell /usr/sbin/nologin oversight
sudo install -m 0755 oversight /usr/local/bin/oversight            # the binary of the release, or out of the image
sudo install -m 0755 oversight-ops /usr/local/bin/oversight-ops    # only where the telemetry is read (oversight ops serve)
sudo mkdir -p /etc/oversight && sudo cp -r fragments /etc/oversight/  # packages/oversight/fragments
sudo cp scenario.yaml /etc/oversight/config.yaml                    # your scenario
sudo install -m 0644 deploy/systemd/oversight.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now oversight
oversight health && journalctl -u oversight -f
```

- It listens on loopback (`OVERSIGHT_LISTEN`); publish it behind the host's reverse proxy (docs/OVERSIGHT.md §11.3).
- With the `docker` platform it needs the `docker` group (`SupplementaryGroups`): that is control of the engine — give it
  only to this user.
- Secrets the scenario names (`${VAR}`) go in `/etc/oversight/env` (mode 600).
