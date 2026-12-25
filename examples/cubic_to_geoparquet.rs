// Audit model: ChatGPT (GPT-6.3 Astra, Max)
// Audit date: 2026-12-25

//! Exports one pixel-space path to an unused file and prints the staged digest.

#[cfg(feature = "geoparquet")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let output = args.next().map_or_else(
        || std::env::temp_dir().join("spatial-io-example.parquet"),
        std::path::PathBuf::from,
    );
    if args.next().is_some() {
        return Err("usage: cubic_to_geoparquet [OUTPUT_FILE]".into());
    }
    export(&output)
}

#[cfg(feature = "geoparquet")]
fn export(output: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeMap;

    use spatial_io::{
        AttributeFieldV1, AttributeType, AttributeValue, AxisDirection, CoordinateSpace,
        CubicBezier, CubicPath, FeatureCollectionV1, FeatureV1, FlattenOptions,
        GeoParquetWriteOptions, GeometryV1, PixelAnchor, PixelOrigin, Point2, SpatialReference,
        flatten_cubic_path, write_geoparquet,
    };

    let cubic = CubicBezier::new(
        Point2::new(0.0, 0.0)?,
        Point2::new(10.0, 0.0)?,
        Point2::new(10.0, 10.0)?,
        Point2::new(20.0, 10.0)?,
    );
    let continuation = CubicBezier::new(
        Point2::new(20.0, 10.0)?,
        Point2::new(30.0, 10.0)?,
        Point2::new(30.0, 20.0)?,
        Point2::new(40.0, 20.0)?,
    );
    let path = CubicPath::new(vec![cubic, continuation])?;
    let derived = flatten_cubic_path(
        &path,
        vec!["curve-0".to_owned(), "curve-1".to_owned()],
        FlattenOptions::new(0.25)?,
    )?;
    let collection = FeatureCollectionV1 {
        spatial_reference: SpatialReference {
            coordinate_space: CoordinateSpace::Pixel {
                origin: PixelOrigin::TopLeft,
                y_axis: AxisDirection::Down,
                anchor: PixelAnchor::Corner,
            },
            affine: None,
            raster_interpretation: None,
        },
        attribute_schema: vec![
            AttributeFieldV1 {
                name: "class".to_owned(),
                value_type: AttributeType::String,
                nullable: false,
            },
            AttributeFieldV1 {
                name: "source_segment_ids_json".to_owned(),
                value_type: AttributeType::String,
                nullable: false,
            },
        ],
        features: vec![FeatureV1 {
            feature_id: "feature-0".to_owned(),
            source_primitive_id: "path-0".to_owned(),
            geometry: GeometryV1::LineString(derived.line),
            attributes: BTreeMap::from([
                (
                    "class".to_owned(),
                    AttributeValue::String("edge".to_owned()),
                ),
                (
                    "source_segment_ids_json".to_owned(),
                    AttributeValue::String(serde_json::to_string(&derived.source_primitive_ids)?),
                ),
            ]),
            group_id: None,
            conversion_profile_id: Some(derived.profile_id.to_owned()),
            // This export keeps the source pixel frame, so the certified
            // tolerance is already in the published geometry's coordinates.
            conversion_tolerance: Some(derived.tolerance),
        }],
    };
    let report = write_geoparquet(output, &collection, GeoParquetWriteOptions::default())?;
    println!(
        "wrote {} bytes to {} (SHA-256 {})",
        report.byte_length,
        report.path.display(),
        report.sha256
    );
    Ok(())
}

#[cfg(not(feature = "geoparquet"))]
fn main() -> Result<(), &'static str> {
    Err("run with --features geoparquet")
}

#[cfg(feature = "geoparquet")]
#[test]
fn does_not_replace_existing_output() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("existing.parquet");
    std::fs::write(&path, b"original").unwrap();
    assert!(export(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
}
