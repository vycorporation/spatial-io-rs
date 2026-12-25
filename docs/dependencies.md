<!-- Audit model: ChatGPT (GPT-6.3 Astra, Max) -->
<!-- Audit date: 2026-12-25 -->

# Dependency decisions

All public interfaces remain owned by `spatial-io`.
Exact versions below describe the bootstrap and may change only with contract
tests and a reviewed dependency update.

| Dependency | Bootstrap line | Role | Boundary |
| --- | --- | --- | --- |
| `geotiff-reader` / `geotiff-core` | `0.7.0` | Local GeoTIFF, BigTIFF, tiled layout, GeoKeys, full affine, raster interpretation | Optional `geotiff`; copied into crate-owned values |
| Apache Arrow / Parquet | `58` | Typed columns and Parquet publication | Optional `geoparquet`; private |
| `geoparquet` | `0.8` | GeoParquet 1.1 metadata model and independent metadata parsing | Optional `geoparquet`; private |
| `wkb` | `0.9.2` | Little-endian OGC WKB writing and independent fixture decoding | Optional `geoparquet`; private |
| `geo-types` | `0.7.19` | Private adapter into the WKB writer | Optional `geoparquet`; private |
| `epsg-utils` | `0.0.3`, exact | Embedded EPSG-to-PROJJSON lookup | Optional `geoparquet`; isolated behind `Crs` |
| `jsonschema` | `0.47.0`, exact | Complete offline GeoParquet/PROJJSON schema validation | Optional `geoparquet`; default features disabled; private |

The crate targets Rust 1.92 and requires no system GDAL, PROJ, or
GEOS installation.
The young `epsg-utils` dependency is intentionally exact-pinned and exposed
only through crate-owned errors and CRS values.
Caller-provided PROJJSON remains supported so this resolver is replaceable.

`geotiff-reader` is used instead of the current Whitebox high-level raster
adapter for the first reference path because it retains GeoTIFF
`ModelTransformationTag` rotation/skew and raster interpretation.
Whitebox Next Gen remains a useful broader-raster candidate and
interoperability reference.

DuckDB Spatial, SedonaDB, QGIS, and GeoArrow are validation consumers.
Embedding a database engine merely to serialize geometry would enlarge the
runtime without improving the owned conversion contract.

## Upgrade policy

Dependency updates must:

1. preserve the public dependency firewall;
2. pass all feature combinations and strict validation;
3. retain literal GeoTIFF affine and raster-type fixtures;
4. retain independent GeoParquet metadata and WKB reader assertions;
5. keep MSRV at or below the repository declaration; and
6. document any output-affecting change before merge.

## Finite geometry predicates (issue #17)

The core uses private `num-rational` 0.4.2 (`num-bigint`, `num-integer` and
`num-traits` underneath) to represent binary64 inputs exactly for determinant
signs and open-span midpoint predicates. A conservative floating-point filter
handles unambiguous normal determinant signs; cancellation, underflow and
overflow fall back to exact arithmetic. This corrects unit-dependent affine
rejection, translated winding, collinearity and multipart containment defects
without snapping coordinates or exposing dependency-owned types.

This is a pure-Rust numeric dependency, not a topology or geospatial runtime.
Exact midpoint arithmetic is needed because a valid open span can have no
representable binary64 interior point. Validation remains pairwise and is not
intended as a large-polygon spatial-index implementation.
Version 0.1.1 also uses private `num-bigint` 0.4.8 for exact dyadic cubic
subdivision and distance certification at a shared binary scale. It reserves
three denominator bits per subdivision level, so all midpoint divisions are
exact without repeated rational normalization. Output endpoint conversion uses
`num-traits`, with a rational fallback for subnormal or overflowing conversion.
The rounded endpoints are checked against the exact subcurve before accepting
a chord; an unrepresentable tolerance fails with `ApproximationPrecision`.

## Offline schema validation (issue #19)

The optional writer embeds the official GeoParquet 1.1 and PROJJSON v0.7
schemas under `schemas/`, including source hashes and upstream licenses.
`jsonschema` has no default features, HTTP resolver, file resolver, TLS engine,
or Python bindings. An explicit offline registry resolves only the bundled
PROJJSON resource. This keeps structural CRS validation pure Rust and private
without introducing C PROJ or any system geospatial runtime.

Both writers also require a declared CRS to describe their two-dimensional
geometry. They accept two-axis geographic, projected, and planar engineering
systems (including supported derived and bound source systems), not a
vertical, geocentric, compound, or three-dimensional CRS. This validates the
metadata contract; it neither transforms coordinates nor reorders WKB axes.
Local, pixel, and explicitly unknown coordinates still use `crs: null`.

The validator is pinned to 0.47.0 to preserve the consumer's JSON numeric
parsing policy. Later versions unconditionally enable `serde_json/float_roundtrip`
through Cargo feature unification, changing unrelated consumer inputs and
historical fingerprints. A rejecting retriever denies every unbundled HTTP or
file reference; the embedded official schemas and all structural checks remain
enabled. Future validator updates must verify the transitive JSON feature tree
as well as schema conformance. This correction is tracked in issue #21.

Caller PROJJSON is checked for unique decoded member names before conversion to a JSON object.
Both writers repeat this check at the publication boundary because callers can construct `Crs::ProjJson` directly.
The duplicate check leaves numeric conversion to the consumer's selected `serde_json` features.
