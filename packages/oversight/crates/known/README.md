# oversight-known

The services people commonly run, for a service of the scenario to start from (docs/OVERSIGHT.md §5.4).

- `catalog/<category>.yaml`: its services. A new category goes in `CATALOG` of `src/lib.rs`.
- `catalog/icons/<name>.svg`: the logo of the service with that name, if there is one.

Ports, health path and `data` are the ones of the official image by default. The licence is the one of its current version: some
products have changed it, so an older version may have another.

The logos come from [dashboard-icons](https://github.com/homarr-labs/dashboard-icons) (Apache-2.0) and
[Simple Icons](https://simpleicons.org) (CC0-1.0, but some logos have a license of their own). Where each one comes from is in
[THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md); a new one has to be there. A logo under the GPL, a share-alike license (CC BY-SA)
or an unknown one cannot go: its service has a neutral icon.

The logos are trademarks of their owners; they are here only to tell which product a service is.
