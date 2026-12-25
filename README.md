<!-- Audit model: ChatGPT (GPT-6.3 Astra, Max) -->
<!-- Audit date: 2026-12-25 -->

# spatial-io

`spatial-io` is a reusable Rust library for turning typed spatial primitives into portable linework and topology-validated polygonal artifacts.
It supports pixel, local, and georeferenced coordinates without assuming that all spatial data is geographic.

## Capabilities

- Deterministic, tolerance-bounded cubic Bézier to `LineString` conversion
- Fixed-interval sampling with explicit interval and vertex budgets
- Exact six-coefficient affine transformation with explicit pixel anchoring
- Optional local GeoTIFF spatial-reference reading
- Explicit, validated linear-ring, polygon, and multipolygon contracts
- Optional GeoParquet 1.1 WKB `LineString`, `Polygon`, and `MultiPolygon` output
- Explicitly typed scalar-attribute schemas, including all-null columns, and conversion provenance
- Atomic, attested artifact publication

Import the Cargo package `spatial-io` as `spatial_io` in Rust.
Default features are empty.

## Why a separate crate?

The crate converts geometry and writes portable files independently of raster vectorization, rendering, graph UI and database runtimes.
Consumers adapt their own records into crate-owned types and retain their original curves and previews.
See [ownership boundaries](CONTEXT.md#ownership-boundaries) for the division of responsibilities.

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

The two optional format adapters can be enabled independently or together.

```toml
[dependencies]
spatial-io = { git = "https://github.com/vycorporation/spatial-io-rs", features = ["geotiff", "geoparquet"] }
```

The [pixel export example](examples/cubic_to_geoparquet.rs) writes one file and prints its size and SHA-256.
Choose an unused path in an existing directory.
Without an argument the example uses `spatial-io-example.parquet` in the process temporary directory.
An existing destination causes an error.

```bash
output=$(mktemp -d) || exit 1
cargo run --locked --features geoparquet --example cubic_to_geoparquet -- "$output/curve.parquet"
```

See [`docs/attributes.md`](docs/attributes.md) for the declared-schema and provenance rules.
See [`docs/polygon-topology.md`](docs/polygon-topology.md) for ring roles and multipart grouping.
See [`fixtures/interoperability/`](fixtures/interoperability/) for the checked-in pixel, local, and georeferenced GeoParquet validation matrix and exact independent-reader commands.

## Adaptive conversion limits

Adaptive flattening accepts a tolerance in the input coordinate units.
The default total work budget is 65,536 examined subcurves per cubic or path.
Callers with a justified larger workload can set an explicit `FlattenOptions::with_max_examined_subcurves` budget.
Exhausting the budget returns `ResourceLimit` without a partial result or a relaxed tolerance.

## Coordinate and format rules

- Pixel coordinates declare origin, y direction, and whether integers denote corners or centers.
- A GeoTIFF reference returns a corner-normalized affine while retaining the original `PixelIsArea` or `PixelIsPoint` interpretation.
- Rotation and skew are preserved.
  GeoTIFF adapter `geotiff_reader_0_7_reference_v3` normalizes PixelIsPoint matrix origins by half both basis vectors.
  The reader already normalizes tiepoint and scale input.
  ModelTransformation matrices must have the affine homogeneous row `[0, 0, 0, 1]`.
  The reader returns the horizontal mapping on the raster plane.
- The base raster and reference must share a TIFF image directory.
  Supply either a finite 4 × 4 matrix or a three-value scale with complete tiepoint tuples.
  All tiepoints must yield exactly the same corner origin.
  Repeated georeferencing tags, duplicate GeoKeys and mixed transform representations are rejected.
  Multiple consistent control points belong in one tiepoint tag.
- Finite affine invertibility uses the exact determinant sign, independently of coefficient units.
  Non-finite transformed coordinates still fail.
- Unknown, pixel, and local GeoParquet coordinates emit explicit `"crs": null` to avoid implying OGC:CRS84.
- GeoParquet retains the full spatial reference in versioned `spatial_io` file metadata, including pixel conventions, local units, affine provenance, and raster interpretation.
  This metadata records provenance.
  Geometry is already in the declared coordinate space.
- CRS and GeoParquet metadata are schema-validated offline before publication.
  Caller PROJJSON must have unique member names in every object, including after escape decoding.
  The names `$serde_json::private::Number` and `$serde_json::private::RawValue` are reserved because optional JSON features can reinterpret an object with either key.
  These strings remain valid as values.
- Cubic profile `recursive_convex_hull_bound_v2` uses exact subdivision and distance predicates against rounded output chords.
  It fails with a typed precision error when endpoint rounding exceeds the requested tolerance.
- EPSG identities resolve to PROJJSON for GeoParquet metadata.
- Closed cubic paths and `LineString` values remain linework unless a producer explicitly constructs a validated `Polygon` or `MultiPolygon`.
- Rings must be explicitly closed and simple.
  Shell/hole roles never come from winding, and rejected paths are never repaired or auto-promoted.

## Fixed intervals and bounded LineString output

`sample_cubic(&cubic, UniformSampleOptions::new(60, 61)?)` evaluates `t = i / 60` and emits 61 vertices, including both exact source endpoints.
It preserves closed and coincident-endpoint linework without joining or snapping.
`uniform_bernstein_intervals_v1` provides fixed sampling without a deviation bound or guaranteed bitwise Java-runtime parity.
Normalize the producer coordinate frame explicitly before sampling.
See `cargo run --no-default-features --example uniform_line` for a minimal consumer.

With `geoparquet`, `write_line_strings_geoparquet` consumes an iterator of `Result<FeatureV1, SpatialIoError>`.
Each row is validated before the next pull, including names with null values.
An omitted nullable attribute and an explicit null produce the same typed cell.
Every row remains an independent LineString.
The writer supports empty input with a declared schema, cancellation and late source errors.
It syncs and hashes the staged file before publication and never replaces an existing destination.
On Unix, `PublishedDurabilityUnconfirmed` means publication succeeded but directory sync failed.
Use the error's size and checksum to verify the visible file before retrying.

The writer enforces ceilings of 256 attribute fields, 64 KiB of field names, 1 MiB of accounted payload per row, 64 MiB per conversion batch, 16 profiles and 16,777,216 rows.
Parquet groups contain at most 512 rows.
Dictionary and page checks use fixed per-row mini-batches to keep the output independent of conversion batch size.
Allow additional memory for Arrow and WKB copies, Parquet buffers and footer metadata.
Callers must also bound construction and storage of input features.

## Dependency boundary

The core has no GDAL, C PROJ, GEOS, database, GUI, or rendering dependency.
GeoTIFF and GeoParquet support are optional pure-Rust adapters.
Whitebox Next Gen, DuckDB Spatial, SedonaDB, QGIS, and GeoArrow are potential external consumers.
See [`docs/dependencies.md`](docs/dependencies.md).

## Validation

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
git diff --check
```

Ordinary development and release validation use the exact Rust 1.97.1 toolchain declared in `rust-toolchain.toml`.
The minimum supported Rust version (MSRV) is 1.92.
Check it with `cargo +1.92.0 check --locked --all-features`.
The optional GeoParquet adapter keeps Arrow and Parquet 58 out of the public model.
The crate uses Rust 2024 and forbids unsafe code.

## Review record

The [repository audit marker](AGENTS.md#latest-audit) links to the latest review.
The initial **Sol 6.1 High** review on **2026-10-04** covered commit `f9fd833f39c50303c68aea2b6b46782c14d0a6fa`.
All ten repository validation checks and the Rust 1.92 compatibility check passed, including 40 integration tests.
The review identified five issues involving cubic flattening tolerance, GeoTIFF CRS identity, PROJJSON validation, coordinate provenance, and concurrent publication attestation.
Their corrections are recorded in [0.1.1](CHANGELOG.md).
The [validation record](docs/validation/2026-10-04-sol-review-fixes.md) documents the independent review and 51 passing integration tests.

## License

Licensed under either Apache-2.0 or MIT, at your option.
