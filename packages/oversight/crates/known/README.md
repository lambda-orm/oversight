# oversight-known

The services people commonly run, for a service of the scenario to start from (docs/OVERSIGHT.md §5.4).

- `catalog/<category>.yaml`: its services. A new category goes in `CATALOG` of `src/lib.rs`.
- `catalog/icons/<name>.svg`: the logo of the service with that name, if there is one.

Ports, health path and `data` are the ones of the official image by default. The licence is the one of its current version: some
products have changed it, so an older version may have another.

Many of the logos are the ones of [Simple Icons](https://simpleicons.org) (CC0-1.0), in the colour of each brand. Those of Apache
Cassandra, Kafka, NiFi and Solr are Apache-2.0, and Jenkins's is [CC-BY-SA-3.0](https://creativecommons.org/licenses/by-sa/3.0/), by
the [Jenkins project](https://www.jenkins.io/press/), here in one colour.

The logos are trademarks of their owners; they are here only to tell which product a service is.
