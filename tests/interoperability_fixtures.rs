// Audit model: ChatGPT (GPT-6.3 Astra, Max)
// Audit date: 2026-12-25

//! Verifies the committed matrix against its byte receipts and decoded geometries.

#![cfg(feature = "geoparquet")]
#![allow(clippy::float_cmp)]

use std::fs::File;
use std::path::{Path, PathBuf};

use arrow_array::{Array, BinaryArray, BooleanArray, Float64Array, StringArray, UInt64Array};
use geoparquet::metadata::GeoParquetMetadata;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::file::reader::{FileReader, SerializedFileReader};
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct Manifest {
    schema: String,
    license: String,
    generator: String,
    geometry_encoding: String,
    fixtures: Vec<FixtureRecord>,
}

#[derive(Deserialize)]
struct FixtureRecord {
    file: String,
    coordinate_space: String,
    expected_crs: Option<String>,
    geometry_types: Vec<String>,
    feature_count: usize,
    bbox: [f64; 4],
    byte_length: u64,
    sha256: String,
}

#[test]
fn checked_in_interoperability_matrix_is_attested_and_schema_valid()
-> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/interoperability");
    let manifest: Manifest = serde_json::from_reader(File::open(root.join("manifest.json"))?)?;

    assert_eq!(
        manifest.schema,
        "spatial_io_interoperability_fixture_matrix_v2"
    );
    assert_eq!(manifest.license, "MIT OR Apache-2.0");
    assert_eq!(
        manifest.generator,
        "examples/generate_interoperability_fixtures.rs"
    );
    assert_eq!(manifest.geometry_encoding, "GeoParquet 1.1 WKB");
    assert_eq!(manifest.fixtures.len(), 5);

    let mut expected_files = manifest
        .fixtures
        .iter()
        .map(|fixture| fixture.file.clone())
        .collect::<Vec<_>>();
    expected_files.sort();
    let mut actual_files = std::fs::read_dir(&root)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "parquet")
        })
        .filter_map(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .collect::<Vec<_>>();
    actual_files.sort();
    assert_eq!(actual_files, expected_files);

    for fixture in &manifest.fixtures {
        verify_fixture(&root.join(&fixture.file), fixture)?;
    }
    Ok(())
}

fn verify_fixture(path: &Path, fixture: &FixtureRecord) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read(path)?;
    assert_eq!(u64::try_from(bytes.len())?, fixture.byte_length);
    assert_eq!(hex::encode(Sha256::digest(&bytes)), fixture.sha256);
    assert_eq!(fixture.geometry_types.len(), 1);

    let file_reader = SerializedFileReader::new(File::open(path)?)?;
    verify_spatial_reference(&file_reader, fixture)?;
    let raw = file_reader
        .metadata()
        .file_metadata()
        .key_value_metadata()
        .unwrap()
        .iter()
        .find(|entry| entry.key == "geo")
        .and_then(|entry| entry.value.as_deref())
        .unwrap();
    let footer: serde_json::Value = serde_json::from_str(raw)?;
    let geo = GeoParquetMetadata::from_parquet_meta(file_reader.metadata().file_metadata())
        .expect("GeoParquet metadata present")?;
    assert_eq!(geo.version, "1.1.0");
    assert_eq!(geo.primary_column, "geometry");
    let column = serde_json::to_value(&geo.columns["geometry"])?;
    assert_eq!(column["encoding"], "WKB");
    assert_eq!(
        column["geometry_types"],
        serde_json::json!(fixture.geometry_types)
    );
    assert_eq!(column["bbox"], serde_json::json!(fixture.bbox));
    match fixture.expected_crs.as_deref() {
        None => assert_eq!(
            footer["columns"]["geometry"].get("crs"),
            Some(&serde_json::Value::Null)
        ),
        Some("EPSG:32618") => {
            assert_eq!(column["crs"]["id"]["authority"], "EPSG");
            assert_eq!(column["crs"]["id"]["code"], 32_618);
        }
        Some(other) => panic!("unexpected fixture CRS {other}"),
    }

    let mut reader = ParquetRecordBatchReaderBuilder::try_new(File::open(path)?)?.build()?;
    let batch = reader.next().expect("one record batch")?;
    assert_eq!(batch.num_rows(), fixture.feature_count);
    for required in [
        "feature_id",
        "source_primitive_id",
        "group_id",
        "conversion_profile_id",
        "conversion_tolerance",
        "class_id",
        "label",
        "score",
        "visible",
        "geometry",
        "bbox",
    ] {
        batch.schema().field_with_name(required)?;
    }
    verify_scalars(&batch, fixture);
    let geometry = batch
        .column_by_name("geometry")
        .expect("geometry column")
        .as_any()
        .downcast_ref::<BinaryArray>()
        .expect("binary WKB geometry");
    for index in 0..geometry.len() {
        let expected = match fixture.geometry_types[0].as_str() {
            "LineString" => wkb::reader::GeometryType::LineString,
            "Polygon" => wkb::reader::GeometryType::Polygon,
            "MultiPolygon" => wkb::reader::GeometryType::MultiPolygon,
            other => panic!("unexpected fixture geometry type {other}"),
        };
        assert_eq!(
            wkb::reader::read_wkb(geometry.value(index))?.geometry_type(),
            expected
        );
    }
    match fixture.file.as_str() {
        "polygon.parquet" | "multipolygon.parquet" => {
            assert_eq!(little_endian_u32(geometry.value(0), 5), 2);
        }
        _ => {}
    }

    assert!(matches!(
        fixture.coordinate_space.as_str(),
        "pixel_top_left_y_down_corner" | "local_millimetre" | "georeferenced"
    ));
    Ok(())
}

fn verify_scalars(batch: &arrow_array::RecordBatch, fixture: &FixtureRecord) {
    let expected: &[(&str, u64, Option<f64>)] = match fixture.file.as_str() {
        "pixel.parquet" => &[("pixel-0", 1, Some(0.9)), ("pixel-1", 2, None)],
        "local.parquet" => &[("local-0", 1, Some(0.75)), ("local-1", 2, None)],
        "epsg-32618.parquet" => &[("utm-0", 1, Some(0.95)), ("utm-1", 2, None)],
        "polygon.parquet" => &[("polygon-0", 3, Some(1.0))],
        "multipolygon.parquet" => &[("multipolygon-0", 4, Some(1.0))],
        other => panic!("Unexpected fixture {other}"),
    };
    let array = |name| batch.column_by_name(name).unwrap().as_any();
    let ids = array("feature_id").downcast_ref::<StringArray>().unwrap();
    let classes = array("class_id").downcast_ref::<UInt64Array>().unwrap();
    let labels = array("label").downcast_ref::<StringArray>().unwrap();
    let scores = array("score").downcast_ref::<Float64Array>().unwrap();
    let visible = array("visible").downcast_ref::<BooleanArray>().unwrap();
    for (index, &(id, class, score)) in expected.iter().enumerate() {
        assert_eq!(ids.value(index), id);
        assert_eq!(classes.value(index), class);
        assert_eq!(labels.value(index), format!("class-{class}"));
        assert_eq!(scores.is_valid(index).then(|| scores.value(index)), score);
        assert!(visible.value(index));
    }
}

fn little_endian_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("four-byte WKB field"),
    )
}

fn verify_spatial_reference(
    file_reader: &SerializedFileReader<File>,
    fixture: &FixtureRecord,
) -> Result<(), Box<dyn std::error::Error>> {
    let provenance: serde_json::Value = serde_json::from_str(
        file_reader
            .metadata()
            .file_metadata()
            .key_value_metadata()
            .unwrap()
            .iter()
            .find(|kv| kv.key == "spatial_io")
            .expect("complete spatial reference")
            .value
            .as_deref()
            .unwrap(),
    )?;
    assert_eq!(provenance["schema"], "spatial_io_spatial_reference_v1");
    let reference: spatial_io::SpatialReference =
        serde_json::from_value(provenance["spatial_reference"].clone())?;
    match fixture.coordinate_space.as_str() {
        "pixel_top_left_y_down_corner" => assert_eq!(
            reference.coordinate_space,
            spatial_io::CoordinateSpace::Pixel {
                origin: spatial_io::PixelOrigin::TopLeft,
                y_axis: spatial_io::AxisDirection::Down,
                anchor: spatial_io::PixelAnchor::Corner
            }
        ),
        "local_millimetre" => assert_eq!(
            reference.coordinate_space,
            spatial_io::CoordinateSpace::Local {
                unit: "millimetre".to_owned()
            }
        ),
        "georeferenced" => assert_eq!(
            reference.coordinate_space,
            spatial_io::CoordinateSpace::Georeferenced {
                crs: spatial_io::Crs::Epsg(32618)
            }
        ),
        other => panic!("unexpected fixture coordinate space {other}"),
    }
    Ok(())
}
