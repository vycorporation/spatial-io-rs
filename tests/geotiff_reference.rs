// Audit model: ChatGPT (GPT-6.3 Astra, Max)
// Audit date: 2026-12-25

//! Exercises reference extraction with real image directories, raster anchors and malformed tags.

#![cfg(feature = "geotiff")]
#![allow(clippy::float_cmp)]

use geotiff_writer::{GeoTiffBuilder, GeoTransform, RasterType, TiffVariant};
use ndarray::Array2;
use spatial_io::{Crs, RasterInterpretation, read_geotiff_reference};

#[test]
fn rejects_independently_read_custom_and_missing_projected_crs_fixtures() {
    use spatial_io::SpatialIoError;
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/reference-regressions");
    assert!(matches!(
        read_geotiff_reference(root.join("user-defined-projected.tif")),
        Err(SpatialIoError::UnsupportedCrs(_))
    ));
    assert!(matches!(
        read_geotiff_reference(root.join("missing-projected-identity.tif")),
        Err(SpatialIoError::MissingCrs)
    ));
}

#[test]
fn rejects_non_authority_crs_codes_and_missing_projected_identity()
-> Result<(), Box<dyn std::error::Error>> {
    use geotiff_writer::ModelType;
    use spatial_io::SpatialIoError;
    let temp = tempfile::tempdir()?;
    let data = Array2::<u8>::zeros((2, 2));
    for code in [32767, 32768, 65535, 1023] {
        let path = temp.path().join(format!("non-authority-{code}.tif"));
        GeoTiffBuilder::new(2, 2)
            .projected_epsg(code)
            .pixel_scale(2.0, 3.0)
            .origin(500_000.0, 4_400_000.0)
            .write_2d(&path, data.view())?;
        assert!(matches!(
            read_geotiff_reference(&path),
            Err(SpatialIoError::UnsupportedCrs(_))
        ));
    }
    let path = temp.path().join("projected-with-base-only.tif");
    GeoTiffBuilder::new(2, 2)
        .geographic_epsg(4326)
        .model_type(ModelType::Projected)
        .pixel_scale(2.0, 3.0)
        .origin(500_000.0, 4_400_000.0)
        .write_2d(&path, data.view())?;
    assert!(matches!(
        read_geotiff_reference(&path),
        Err(SpatialIoError::MissingCrs)
    ));
    for model in [ModelType::Geocentric, ModelType::Unknown(32767)] {
        let path = temp.path().join(format!("{model:?}.tif"));
        GeoTiffBuilder::new(2, 2)
            .geographic_epsg(4326)
            .model_type(model)
            .pixel_scale(2.0, 3.0)
            .origin(100.0, 200.0)
            .write_2d(&path, data.view())?;
        assert!(matches!(
            read_geotiff_reference(&path),
            Err(SpatialIoError::UnsupportedCrs(_))
        ));
    }
    Ok(())
}

#[test]
fn reads_north_up_pixel_is_area_reference() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("area.tif");
    let data = Array2::<u8>::zeros((3, 4));
    GeoTiffBuilder::new(4, 3)
        .projected_epsg(32_618)
        .raster_type(RasterType::PixelIsArea)
        .pixel_scale(2.0, 3.0)
        .origin(100.0, 200.0)
        .nodata("255")
        .write_2d(&path, data.view())?;

    let reference = read_geotiff_reference(&path)?;
    assert_eq!((reference.width, reference.height), (4, 3));
    assert_eq!(reference.band_count, 1);
    assert_eq!(reference.nodata.as_deref(), Some("255"));
    assert_eq!(
        reference.raster_interpretation,
        RasterInterpretation::PixelIsArea
    );
    assert_eq!(reference.crs, Crs::Epsg(32_618));
    assert_eq!(
        [
            reference.affine.origin_x,
            reference.affine.x_scale,
            reference.affine.x_skew,
            reference.affine.origin_y,
            reference.affine.y_skew,
            reference.affine.y_scale,
        ],
        [100.0, 2.0, 0.0, 200.0, 0.0, -3.0]
    );
    Ok(())
}

#[test]
fn preserves_pixel_is_point_and_rotation() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let point_path = temp.path().join("point.tif");
    let data = Array2::<u8>::zeros((2, 2));
    GeoTiffBuilder::new(2, 2)
        .projected_epsg(32_618)
        .raster_type(RasterType::PixelIsPoint)
        .pixel_scale(2.0, 4.0)
        .origin(100.0, 200.0)
        .write_2d(&point_path, data.view())?;
    let point_reference = read_geotiff_reference(&point_path)?;
    assert_eq!(
        point_reference.raster_interpretation,
        RasterInterpretation::PixelIsPoint
    );
    assert_eq!(point_reference.affine.origin_x, 100.0);
    assert_eq!(point_reference.affine.origin_y, 200.0);

    let rotated_path = temp.path().join("rotated.tif");
    let transform = GeoTransform {
        origin_x: 10.0,
        pixel_width: 2.0,
        skew_x: 0.25,
        origin_y: 20.0,
        skew_y: -0.5,
        pixel_height: -3.0,
    };
    GeoTiffBuilder::new(2, 2)
        .projected_epsg(32_618)
        .transform(transform)
        .write_2d(&rotated_path, data.view())?;
    let rotated = read_geotiff_reference(&rotated_path)?;
    assert_eq!(rotated.affine.x_skew, 0.25);
    assert_eq!(rotated.affine.y_skew, -0.5);
    Ok(())
}

#[test]
fn reads_bigtiff_and_tiled_layouts() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let data = Array2::<u8>::zeros((32, 32));
    let bigtiff = temp.path().join("big.tif");
    GeoTiffBuilder::new(32, 32)
        .epsg(4326)
        .pixel_scale(0.1, 0.1)
        .origin(-180.0, 90.0)
        .tiff_variant(TiffVariant::BigTiff)
        .write_2d(&bigtiff, data.view())?;
    assert_eq!(read_geotiff_reference(&bigtiff)?.crs, Crs::Epsg(4326));

    let tiled = temp.path().join("tiled.tif");
    GeoTiffBuilder::new(32, 32)
        .epsg(4326)
        .pixel_scale(0.1, 0.1)
        .origin(-180.0, 90.0)
        .tile_size(16, 16)
        .write_2d(&tiled, data.view())?;
    assert_eq!(read_geotiff_reference(&tiled)?.width, 32);
    Ok(())
}

#[test]
fn normalizes_point_matrix_without_shifting_area_or_tiepoints()
-> Result<(), Box<dyn std::error::Error>> {
    use spatial_io::{PixelAnchor, Point2};
    let temp = tempfile::tempdir()?;
    let data = Array2::<u8>::zeros((2, 2));
    for (raster_type, expected_origin, expected_center) in [
        (RasterType::PixelIsPoint, (8.875, 21.75), (10., 20.)),
        (RasterType::PixelIsArea, (10., 20.), (11.125, 18.25)),
    ] {
        let path = temp.path().join(format!("{raster_type:?}.tif"));
        GeoTiffBuilder::new(2, 2)
            .projected_epsg(32618)
            .raster_type(raster_type)
            .transform(GeoTransform {
                origin_x: 10.,
                pixel_width: 2.,
                skew_x: 0.25,
                origin_y: 20.,
                skew_y: -0.5,
                pixel_height: -3.,
            })
            .write_2d(&path, data.view())?;
        let r = read_geotiff_reference(&path)?;
        assert_eq!((r.affine.origin_x, r.affine.origin_y), expected_origin);
        let center = r
            .affine
            .transform(Point2::new(0., 0.)?, PixelAnchor::Center)?;
        assert_eq!((center.x(), center.y()), expected_center);
    }
    Ok(())
}

#[test]
fn normalizes_north_up_matrix_and_rejects_nonfinite_matrix_terms()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let data = Array2::<u8>::zeros((2, 2));
    let mut matrix = [
        2., 0., 0., 10., 0., -4., 0., 20., 0., 0., 0., 0., 0., 0., 0., 1.,
    ];
    let path = temp.path().join("north-up-point.tif");
    GeoTiffBuilder::new(2, 2)
        .projected_epsg(32618)
        .raster_type(RasterType::PixelIsPoint)
        .transformation_matrix(matrix)
        .write_2d(&path, data.view())?;
    let reference = read_geotiff_reference(&path)?;
    assert_eq!(
        (reference.affine.origin_x, reference.affine.origin_y),
        (9., 22.)
    );
    assert_eq!(reference.adapter_id, "geotiff_reader_0_7_reference_v3");
    matrix[2] = f64::NAN;
    let path = temp.path().join("invalid-point.tif");
    GeoTiffBuilder::new(2, 2)
        .projected_epsg(32618)
        .raster_type(RasterType::PixelIsPoint)
        .transformation_matrix(matrix)
        .write_2d(&path, data.view())?;
    assert!(read_geotiff_reference(&path).is_err());
    Ok(())
}

#[test]
fn rejects_projective_raster_matrix_instead_of_dropping_terms()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let data = Array2::<u8>::zeros((2, 2));
    let valid = [
        2., 0.25, 0., 10., -0.5, -4., 0., 20., 0., 0., 0., 0., 0., 0., 0., 1.,
    ];
    for (term, value) in [(12, 0.125), (13, -0.25), (15, 2.)] {
        let path = temp.path().join(format!("matrix-{term}.tif"));
        let mut matrix = valid;
        matrix[term] = value;
        GeoTiffBuilder::new(2, 2)
            .projected_epsg(32618)
            .transformation_matrix(matrix)
            .write_2d(&path, data.view())?;
        let got = read_geotiff_reference(&path);
        assert!(
            matches!(got, Err(spatial_io::SpatialIoError::GeoTiff { .. })),
            "{got:?}"
        );
    }
    Ok(())
}

#[test]
fn rejects_nonfinite_tiepoint_terms() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let data = Array2::<u8>::zeros((2, 2));
    let path = temp.path().join("bad.tif");
    GeoTiffBuilder::new(2, 2)
        .projected_epsg(32618)
        .pixel_scale(2., 3.)
        .tiepoint([0., 0., 0., 100., 200., f64::NAN])
        .write_2d(&path, data.view())?;
    let result = read_geotiff_reference(&path);
    assert!(
        matches!(result, Err(spatial_io::SpatialIoError::GeoTiff { .. })),
        "{result:?}"
    );
    Ok(())
}

#[test]
fn rejects_incomplete_or_conflicting_tiepoints() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let data = Array2::<u8>::zeros((2, 2));
    let path = temp.path().join("tiepoints.tif");
    GeoTiffBuilder::new(2, 2)
        .projected_epsg(32618)
        .pixel_scale(2., 3.)
        .origin(100., 200.)
        .write_2d(&path, data.view())?;
    // Extend a real, little-endian classic TIFF with an additional control.
    let original = std::fs::read(&path)?;
    let entry = classic_entry(&original, 33_922);
    for (length, x, y, valid) in [
        (12_u32, 999., 999., false),
        (7, 102., 197., false),
        (12, 102., 197., true),
    ] {
        let mut bytes = original.clone();
        let offset = u32::try_from(bytes.len())?;
        bytes[entry + 4..entry + 8].copy_from_slice(&length.to_le_bytes());
        bytes[entry + 8..entry + 12].copy_from_slice(&offset.to_le_bytes());
        for value in [0.0_f64, 0., 0., 100., 200., 0., 1., 1., 0., x, y, 0.] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        std::fs::write(&path, bytes)?;
        let result = read_geotiff_reference(&path);
        if valid {
            let reference = result?;
            assert_eq!(
                (reference.affine.origin_x, reference.affine.origin_y),
                (100., 200.)
            );
        } else {
            assert!(
                matches!(result, Err(spatial_io::SpatialIoError::GeoTiff { .. })),
                "{result:?}"
            );
        }
    }
    Ok(())
}

// Locate a 12-byte tag record in our synthetic little-endian classic TIFF.
fn classic_entry(bytes: &[u8], tag: u16) -> usize {
    assert_eq!(&bytes[..4], b"II*\0");
    let ifd = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes(bytes[ifd..ifd + 2].try_into().unwrap());
    let first = ifd + 2;
    (first..first + 12 * usize::from(count))
        .step_by(12)
        .find(|&i| bytes[i..i + 2] == tag.to_le_bytes())
        .unwrap()
}

// Append a replacement IFD with one more out-of-line tag. Keep the original
// offsets intact and relocate only the extra tag's data from the other TIFF.
fn repeat_tag(original: &[u8], other: &[u8], tag: u16) -> Vec<u8> {
    let ifd = u32::from_le_bytes(original[4..8].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes(original[ifd..ifd + 2].try_into().unwrap());
    let pos = classic_entry(original, tag);
    let extra = classic_entry(other, tag);
    let offset = u32::from_le_bytes(other[extra + 8..extra + 12].try_into().unwrap());
    let mut bytes = original.to_vec();
    let relocated = u32::try_from(bytes.len()).unwrap() + offset;
    bytes.extend_from_slice(other);
    let start = u32::try_from(bytes.len()).unwrap();
    bytes[4..8].copy_from_slice(&start.to_le_bytes());
    bytes.extend((count + 1).to_le_bytes());
    bytes.extend_from_slice(&original[ifd + 2..pos]);
    bytes.extend_from_slice(&other[extra..extra + 8]);
    bytes.extend(relocated.to_le_bytes());
    bytes.extend_from_slice(&original[pos..ifd + 2 + 12 * usize::from(count)]);
    bytes.extend(0_u32.to_le_bytes());
    bytes
}

#[test]
fn rejects_repeated_georeferencing_tags_in_either_order() -> Result<(), Box<dyn std::error::Error>>
{
    use geotiff_writer::GeoKeyValue;
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("reference.tif");
    let data = Array2::<u8>::zeros((2, 2));
    for (matrix, tags) in [
        (false, &[33_550, 33_922, 34_735, 34_736, 34_737][..]),
        (true, &[34_264][..]),
    ] {
        let mut controls = Vec::new();
        for (code, step, x) in [(32618, 2., 100.), (32619, 4., 300.)] {
            let builder = GeoTiffBuilder::new(2, 2)
                .projected_epsg(code)
                .geokey(1026, GeoKeyValue::Ascii(format!("Zone {code}")))
                .geokey(3077, GeoKeyValue::Double(vec![step]));
            let builder = if matrix {
                builder.transformation_matrix([
                    step, 0.25, 0., x, -0.5, -3., 0., 200., 0., 0., 0., 0., 0., 0., 0., 1.,
                ])
            } else {
                builder.pixel_scale(step, 3.).origin(x, 200.)
            };
            builder.write_2d(&path, data.view())?;
            let reference = read_geotiff_reference(&path)?;
            assert_eq!(reference.crs, Crs::Epsg(u32::from(code)));
            assert_eq!(
                (reference.affine.x_scale, reference.affine.origin_x),
                (step, x)
            );
            controls.push(std::fs::read(&path)?);
        }
        for &tag in tags {
            for (a, b) in [(0, 1), (1, 0)] {
                std::fs::write(&path, repeat_tag(&controls[a], &controls[b], tag))?;
                let result = read_geotiff_reference(&path);
                assert!(
                    matches!(&result, Err(spatial_io::SpatialIoError::GeoTiff { path: p, message })
                        if p == &path && message.contains(&tag.to_string())),
                    "tag {tag}, control {a}: {result:?}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn rejects_ambiguous_geokey_directory() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let data = Array2::<u8>::zeros((2, 2));
    let path = temp.path().join("duplicate.tif");
    GeoTiffBuilder::new(2, 2)
        .projected_epsg(32618)
        .pixel_scale(2., 3.)
        .origin(100., 200.)
        .write_2d(&path, data.view())?;
    let mut bytes = std::fs::read(&path)?;
    let tag = classic_entry(&bytes, 34_735);
    let offset = u32::from_le_bytes(bytes[tag + 8..tag + 12].try_into()?) as usize;
    let count = u16::from_le_bytes(bytes[offset + 6..offset + 8].try_into()?);
    let end = offset + 8 * (usize::from(count) + 1);
    let mut keys = bytes[offset..end].to_vec();
    keys[6..8].copy_from_slice(&(count + 1).to_le_bytes());
    for key in [3072_u16, 0, 1, 32619] {
        keys.extend(key.to_le_bytes());
    }
    let start = u32::try_from(bytes.len())?;
    bytes[tag + 4..tag + 8].copy_from_slice(&u32::try_from(keys.len() / 2)?.to_le_bytes());
    bytes[tag + 8..tag + 12].copy_from_slice(&start.to_le_bytes());
    bytes.extend(keys);
    std::fs::write(&path, bytes)?;
    let result = read_geotiff_reference(&path);
    assert!(
        matches!(result, Err(spatial_io::SpatialIoError::GeoTiff { .. })),
        "{result:?}"
    );
    Ok(())
}

#[test]
fn rejects_a_reduced_image_transform_paired_with_base_dimensions()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let data = Array2::<u8>::zeros((2, 2));
    let path = temp.path().join("overview-first.tif");
    GeoTiffBuilder::new(2, 2)
        .projected_epsg(32618)
        .pixel_scale(2., 3.)
        .origin(100., 200.)
        .write_2d(&path, data.view())?;
    // Prepend a 1x1 reduced directory with a different affine to the IFD chain.
    let mut bytes = std::fs::read(&path)?;
    let first = u32::from_le_bytes(bytes[4..8].try_into()?);
    let index = first as usize;
    let count = u16::from_le_bytes(bytes[index..index + 2].try_into()?);
    let start = u32::try_from(bytes.len())?;
    bytes[4..8].copy_from_slice(&start.to_le_bytes());
    bytes.extend((count + 1).to_le_bytes());
    bytes.extend([254, 0, 4, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
    bytes.extend_from_within(index + 2..index + 2 + 12 * usize::from(count));
    bytes.extend(first.to_le_bytes());
    for tag in [256, 257, 278, 279] {
        let pos = classic_entry(&bytes, tag);
        bytes[pos + 8..pos + 12].copy_from_slice(&1_u32.to_le_bytes());
    }
    let scale = classic_entry(&bytes, 33_550);
    let new_offset = u32::try_from(bytes.len())?;
    bytes[scale + 8..scale + 12].copy_from_slice(&new_offset.to_le_bytes());
    for val in [4_f64, 6., 0.] {
        bytes.extend(val.to_le_bytes());
    }
    std::fs::write(&path, bytes)?;
    let result = read_geotiff_reference(&path);
    assert!(
        matches!(result, Err(spatial_io::SpatialIoError::GeoTiff { .. })),
        "{result:?}"
    );
    Ok(())
}
