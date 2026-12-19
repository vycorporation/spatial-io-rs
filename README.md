# spatial-io

`spatial-io` is a reusable Rust library for turning typed spatial primitives
into portable linework and topology-validated polygonal artifacts.
It supports pixel, local, and georeferenced coordinates without assuming that
all spatial data is geographic.

The first release provides:

- deterministic, tolerance-bounded cubic Bézier to `LineString` conversion;
- exact six-coefficient affine transformation with explicit pixel anchoring;
- optional local GeoTIFF spatial-reference reading;
- explicit, validated linear-ring, polygon, and multipolygon contracts;
- optional GeoParquet 1.1 WKB `LineString`, `Polygon`, and `MultiPolygon`
  writing;
- explicitly typed scalar-attribute schemas, including all-null columns, and
  conversion provenance; and
- atomic, attested artifact publication.

The Cargo package is `spatial-io`; Rust code imports it as `spatial_io`.
Default features are empty.

## Why a separate crate?

Spatial conversion is needed by
[`vectorizer-rs`](https://github.com/vycorporation/vectorizer-rs), the
[`vycorporation/rerun`](https://github.com/vycorporation/rerun) graph
workbench, and future headless tools.
This repository keeps that contract independent of raster vectorization,
rendering, graph UI, and database runtimes.

`vectorizer-rs` remains authoritative for canonical cubic output and
`preview.png`.
Rerun remains authoritative for graph, UI, and rendering behavior.
Consumers adapt their native records into crate-owned `spatial-io` types.

## Example

```rust
use spatial_io::{
    Affine2D, CubicBezier, CubicPath, FlattenOptions, PixelAnchor, Point2,
    flatten_cubic_path, transform_line_string,
};

let cubic = CubicBezier::new(
    Point2::new(0.0, 0.0)?,
    Point2::new(20.0, 0.0)?,
    Point2::new(20.0, 20.0)?,
    Point2::new(40.0, 20.0)?,
);
let path = CubicPath::new(vec![cubic])?;
let derived = flatten_cubic_path(
    &path,
    vec!["curve-0".to_owned()],
    FlattenOptions::new(0.25)?,
)?;

let pixel_to_world = Affine2D::new(500_000.0, 0.1, 0.0, 4_400_000.0, 0.0, -0.1)?;
let world_line = transform_line_string(
    &derived.line,
    pixel_to_world,
    PixelAnchor::Corner,
)?;
# Ok::<(), spatial_io::SpatialIoError>(())
```

Enable formats only where needed:

```toml
[dependencies]
spatial-io = { git = "https://github.com/vycorporation/spatial-io-rs", features = ["geotiff", "geoparquet"] }
```

See [`examples/cubic_to_geoparquet.rs`](examples/cubic_to_geoparquet.rs) for
a complete pixel-coordinate export.
See [`docs/attributes.md`](docs/attributes.md) for the exact declared-schema
contract used by integrations such as `vectorizer-rs`.
See [`docs/polygon-topology.md`](docs/polygon-topology.md) before constructing
polygon output; ring roles and multipart grouping are always explicit.
See [`fixtures/interoperability/`](fixtures/interoperability/) for the
checked-in pixel, local, and georeferenced GeoParquet validation matrix and
exact independent-reader commands.

## Adaptive conversion limits

Adaptive flattening accepts a tolerance in the input coordinate units. The
default total work budget is 65,536 examined subcurves per cubic or path.
Callers with a justified larger workload can set an explicit
`FlattenOptions::with_max_examined_subcurves` budget. Exhausting the budget
returns `ResourceLimit` without a partial result or a relaxed tolerance.

## Coordinate and format rules

- Pixel coordinates declare origin, y direction, and whether integers denote
  corners or centers.
- A GeoTIFF reference returns a corner-normalized affine while retaining the
  original `PixelIsArea` or `PixelIsPoint` interpretation.
- Rotation and skew are preserved. GeoTIFF adapter
  `geotiff_reader_0_7_reference_v3` normalizes PixelIsPoint matrix origins by
  half both basis vectors; tiepoint/scale input is already corner-normalized.
  ModelTransformation matrices must have the affine homogeneous row
  `[0, 0, 0, 1]`; the reader returns the horizontal mapping on the raster plane.
- Finite affine invertibility uses the exact determinant sign, independently
  of coefficient units. Non-finite transformed coordinates still fail.
- Unknown, pixel, and local GeoParquet coordinates emit explicit `"crs": null`;
  the writer never accidentally implies OGC:CRS84.
- GeoParquet retains the full spatial reference in versioned `spatial_io`
  file metadata, including pixel conventions, local units, affine provenance,
  and raster interpretation. This metadata is provenance, not an instruction
  to transform geometry that is already in the declared coordinate space.
- CRS and GeoParquet metadata are schema-validated offline before publication.
- Cubic profile `recursive_convex_hull_bound_v2` uses exact subdivision and
  distance predicates against rounded output chords. It fails with a typed
  precision error when endpoint rounding exceeds the requested tolerance.
- EPSG identities resolve to PROJJSON for GeoParquet metadata.
- Closed cubic paths and `LineString` values remain linework unless a producer
  explicitly constructs a validated `Polygon` or `MultiPolygon`.
- Rings must be explicitly closed and simple. Shell/hole roles never come from
  winding, and rejected paths are never repaired or auto-promoted.

## Dependency boundary

The core has no GDAL, C PROJ, GEOS, database, GUI, or rendering dependency.
GeoTIFF and GeoParquet support are optional pure-Rust adapters.
Whitebox Next Gen, DuckDB Spatial, SedonaDB, QGIS, and GeoArrow are useful
interoperability consumers, not required runtimes.
See [`docs/dependencies.md`](docs/dependencies.md).

## Validation

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
git diff --check
```

Ordinary development and release validation use the exact Rust 1.97.1
toolchain declared in `rust-toolchain.toml`.
The crate's MSRV is Rust 1.92 so it remains consumable by the current
`vycorporation/rerun` 0.34 workspace.
The public model remains crate-owned; Arrow and Parquet 58 stay private to the
optional GeoParquet adapter.
The crate uses Rust 2024 and forbids unsafe code.

## Review record

Last reviewed with **Sol 6.1 High** on **2026-10-04**. The initial review covered commit
`f9fd833f39c50303c68aea2b6b46782c14d0a6fa`.
All ten repository validation checks and the Rust 1.92 compatibility check
passed, including 40 integration tests. The review identified five
issues involving cubic flattening tolerance, GeoTIFF CRS identity, PROJJSON
validation, coordinate provenance, and concurrent publication attestation.
Their corrections are recorded in [0.1.1](CHANGELOG.md).
The fixes passed an independent review and all 51 integration tests; see the
[validation record](docs/validation/2026-10-04-sol-review-fixes.md).

## License

Licensed under either Apache-2.0 or MIT, at your option.

### Fixed intervals and bounded LineString output

`sample_cubic(&cubic, UniformSampleOptions::new(60, 61)?)` evaluates
`t = i / 60` and emits 61 vertices, including both exact source endpoints.
It preserves closed and coincident-endpoint linework without joining or snapping.
`uniform_bernstein_intervals_v1` is separate from adaptive certified flattening;
it promises no deviation bound or bitwise Java-runtime parity. Normalize the
producer coordinate frame explicitly before sampling. See
`cargo run --no-default-features --example uniform_line` for a minimal consumer.

With `geoparquet`, `write_line_strings_geoparquet` consumes an iterator of
`Result<FeatureV1, SpatialIoError>`, retaining one conversion batch plus format
buffers. It supports declared zero-row output, typed all-null attributes and
late source/cancellation errors. It publishes only after complete sync and
attestation, never replacing an existing destination. Every row remains an
independent LineString.

Caller row/vertex/attribute ceilings combine with internal admission limits:
256 attribute fields, 64 KiB of field names, 1 MiB of encoded payload per row,
64 MiB accounted conversion payload per batch, 16 profiles and 16,777,216 rows.
Parquet groups contain at most 512 rows; dictionary/page checks use fixed
per-row mini-batches so changing source chunk size preserves output bytes.
These are processing/storage bounds, not a total-RSS promise: Arrow/WKB copies,
Parquet buffers and retained footer metadata are additional. The caller must
also bound construction and storage of input features.
