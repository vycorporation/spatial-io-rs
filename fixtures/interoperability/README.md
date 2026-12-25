<!-- Audit model: ChatGPT (GPT-6.3 Astra, Max) -->
<!-- Audit date: 2026-12-25 -->

# Interoperability fixture matrix

This directory contains a deliberately small, synthetic, redistributable GeoParquet 1.1 matrix.
It covers the three coordinate-space cases and the topology-validated polygonal types emitted by the current `spatial-io` writer.

| File | Coordinate meaning | CRS metadata | Features |
| --- | --- | --- | ---: |
| `pixel.parquet` | top-left, y-down, corner-anchored pixels | explicit `null` | 2 |
| `local.parquet` | local millimetres | explicit `null` | 2 |
| `epsg-32618.parquet` | georeferenced UTM coordinates | EPSG:32618 PROJJSON | 2 |
| `polygon.parquet` | local millimetres, one shell and one hole | explicit `null` | 1 |
| `multipolygon.parquet` | local millimetres, two disjoint parts | explicit `null` | 1 |

The first three files contain ordered WKB `LineString` geometry.
`polygon.parquet` contains one literal shell with one explicitly assigned hole, and `multipolygon.parquet` contains two explicitly grouped components.
Every file retains stable source and group identities, conversion provenance, non-null scalar attributes, and one nullable floating-point attribute.
Version 0.1.1 also embeds the complete spatial reference in the `spatial_io` metadata key (`spatial_io_spatial_reference_v1`), so pixel conventions and local units can be recovered from each file without the matrix manifest.
`manifest.json` pins geometry types, byte lengths, SHA-256 digests, row counts, extents, coordinate-space meaning, and expected CRS.

The fixtures are generated entirely from literal synthetic coordinates in `examples/generate_interoperability_fixtures.rs`.
They contain no source image, third-party dataset, or proprietary style asset.
They are licensed under MIT OR Apache-2.0, matching the repository.

Run this comparison from the repository root in a shell with `mktemp`.

```bash
set -eu
output=$(mktemp -d)
cargo run --locked --example generate_interoperability_fixtures --features geoparquet -- "$output"
for file in "$output"/*; do
  cmp "$file" "fixtures/interoperability/${file##*/}"
done
cargo test --locked --all-features --test interoperability_fixtures
```

The generator requires one new or empty output directory.
It publishes each artifact without replacement and writes the manifest last.
A failed run can leave an incomplete set in the scratch directory.
Retry in a fresh directory and review any byte differences before proposing a fixture update.

The contract test independently parses GeoParquet metadata, Arrow schema, WKB geometry and polygon ring/component counts, and verifies the manifest attestations.
External validation commands and observed tool behavior are recorded in `docs/validation/2026-07-25-interoperability-fixture-matrix.md`.
