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
