// Audit model: ChatGPT (GPT-6.3 Astra, Max)
// Audit date: 2026-12-25

//! Optional `GeoTIFF` spatial-reference input.

use std::path::{Path, PathBuf};

use geotiff_core::geokeys;
use geotiff_core::tags::{
    TAG_GEO_ASCII_PARAMS, TAG_GEO_DOUBLE_PARAMS, TAG_GEO_KEY_DIRECTORY, TAG_MODEL_PIXEL_SCALE,
    TAG_MODEL_TIEPOINT, TAG_MODEL_TRANSFORMATION,
};
use geotiff_reader::crs::{CrsKind, ModelType, RasterType};

use crate::{Affine2D, Crs, RasterInterpretation, SpatialIoError};

/// Crate-owned spatial metadata read from a local `GeoTIFF`.
#[derive(Debug, Clone, PartialEq)]
pub struct GeoTiffReference {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Number of storage-domain bands.
    pub band_count: u32,
    /// GDAL nodata text, when present.
    pub nodata: Option<String>,
    /// Exact, corner-normalized six-coefficient affine.
    pub affine: Affine2D,
    /// Original `GeoTIFF` raster-space interpretation.
    pub raster_interpretation: RasterInterpretation,
    /// Supported horizontal CRS identity.
    pub crs: Crs,
    /// Stable adapter provenance.
    pub adapter_id: &'static str,
    /// Source path supplied by the caller.
    pub source_path: PathBuf,
}

/// Reads only spatial-reference and basic raster metadata from a local `GeoTIFF`.
///
/// The reference and base raster must come from the same image directory.
/// Each georeferencing tag may occur only once in that directory.
/// Scale and tiepoint records must agree on one corner-normalized origin.
/// A matrix is an alternative to this pair, never a silent override.
///
/// # Errors
///
/// Returns a typed error for unreadable input, absent or invalid affine
/// metadata, unsupported raster interpretation, or an unsupported CRS.
pub fn read_geotiff_reference(path: impl AsRef<Path>) -> Result<GeoTiffReference, SpatialIoError> {
    let path = path.as_ref();
    let file =
        geotiff_reader::GeoTiffFile::open(path).map_err(|error| SpatialIoError::GeoTiff {
            path: path.to_owned(),
            message: error.to_string(),
        })?;
    validate_reference_directory(&file, path)?;
    let transform = file.transform().ok_or(SpatialIoError::MissingAffine)?;
    let affine = Affine2D::new(
        transform.origin_x,
        transform.pixel_width,
        transform.skew_x,
        transform.origin_y,
        transform.skew_y,
        transform.pixel_height,
    )?;
    let raster_interpretation = match file.crs().raster_type_enum() {
        RasterType::PixelIsArea => RasterInterpretation::PixelIsArea,
        RasterType::PixelIsPoint => RasterInterpretation::PixelIsPoint,
        RasterType::Unknown(code) => {
            return Err(SpatialIoError::GeoTiff {
                path: path.to_owned(),
                message: format!("unsupported raster type code {code}"),
            });
        }
    };
    let affine = validate_affine_source(&file, path, affine, raster_interpretation)?;
    let crs = horizontal_crs(file.crs())?;
    Ok(GeoTiffReference {
        width: file.width(),
        height: file.height(),
        band_count: file.band_count(),
        nodata: file.nodata().map(ToOwned::to_owned),
        affine,
        raster_interpretation,
        crs,
        adapter_id: "geotiff_reader_0_7_reference_v3",
        source_path: path.to_owned(),
    })
}

fn invalid_tag(path: &Path, message: &str) -> SpatialIoError {
    SpatialIoError::GeoTiff {
        path: path.to_owned(),
        message: message.to_owned(),
    }
}

fn validate_keys(path: &Path, directory: &[u16]) -> Result<(), SpatialIoError> {
    let [1, 1, 0 | 1, count, rest @ ..] = directory else {
        return Err(invalid_tag(path, "unsupported GeoKey directory header"));
    };
    let records = rest
        .get(..usize::from(*count) * 4)
        .ok_or_else(|| invalid_tag(path, "incomplete GeoKey directory"))?;
    let mut seen = std::collections::BTreeSet::new();
    for entry in records.chunks_exact(4) {
        if !seen.insert(entry[0]) {
            return Err(invalid_tag(path, "duplicate GeoKey identifier"));
        }
        // A malformed scalar must not become a default raster interpretation
        // or cause a vertical component to disappear during decoding.
        if matches!(
            entry[0],
            geokeys::GT_MODEL_TYPE
                | geokeys::GT_RASTER_TYPE
                | geokeys::GEODETIC_CRS_TYPE
                | geokeys::PROJECTED_CRS_TYPE
                | geokeys::VERTICAL_CS_TYPE
                | geokeys::VERTICAL_DATUM
                | geokeys::VERTICAL_UNITS
        ) && entry[1..3] != [0, 1]
        {
            return Err(invalid_tag(path, "expected one inline SHORT GeoKey"));
        }
    }
    Ok(())
}

fn validate_reference_directory(
    file: &geotiff_reader::GeoTiffFile,
    path: &Path,
) -> Result<(), SpatialIoError> {
    // The pinned reader uses the first directory with GeoKeys, but can take
    // dimensions and bands from a later, full-resolution directory.
    let (index, ifd) = file
        .tiff()
        .ifds()
        .iter()
        .enumerate()
        .find(|(_, ifd)| ifd.tag(TAG_GEO_KEY_DIRECTORY).is_some())
        .ok_or(SpatialIoError::MissingCrs)?;
    if index != file.base_ifd_index() {
        return Err(invalid_tag(
            path,
            "reference and base raster belong to different image directories",
        ));
    }
    // The reader sorts tags by code. A single lookup can select either
    // duplicate, even when the two records describe different coordinates.
    for pair in ifd.tags().windows(2) {
        let code = pair[0].code;
        if code == pair[1].code
            && matches!(
                code,
                TAG_GEO_KEY_DIRECTORY
                    | TAG_GEO_DOUBLE_PARAMS
                    | TAG_GEO_ASCII_PARAMS
                    | TAG_MODEL_PIXEL_SCALE
                    | TAG_MODEL_TIEPOINT
                    | TAG_MODEL_TRANSFORMATION
            )
        {
            return Err(invalid_tag(
                path,
                &format!("duplicate georeferencing tag {code}"),
            ));
        }
    }
    let keys = ifd
        .tag(TAG_GEO_KEY_DIRECTORY)
        .and_then(|tag| tag.value.as_u16_slice())
        .ok_or_else(|| invalid_tag(path, "invalid GeoKey directory type"))?;
    validate_keys(path, keys)
}

fn validate_affine_source(
    file: &geotiff_reader::GeoTiffFile,
    path: &Path,
    affine: Affine2D,
    raster: RasterInterpretation,
) -> Result<Affine2D, SpatialIoError> {
    let ifd = &file.tiff().ifds()[file.base_ifd_index()];
    // Check raw lengths before trusting the fixed-size prefixes decoded by
    // geotiff-reader. Model coordinates are TIFF DOUBLEs (type code 12).
    let metadata = file.metadata();
    let scale = ifd.tag(TAG_MODEL_PIXEL_SCALE);
    let tiepoints = ifd.tag(TAG_MODEL_TIEPOINT);
    if let Some(matrix) = ifd.tag(TAG_MODEL_TRANSFORMATION) {
        if scale.is_some() || tiepoints.is_some() {
            return Err(invalid_tag(
                path,
                "ambiguous matrix and scale or tiepoint tags",
            ));
        }
        let values = metadata
            .transformation
            .filter(|values| {
                matrix.tag_type.to_code() == 12
                    && matrix.count == 16
                    && values.iter().all(|value| value.is_finite())
            })
            .ok_or_else(|| invalid_tag(path, "invalid ModelTransformation matrix"))?;
        // The raster plane fixes K = 0. Only an affine homogeneous row can
        // be represented by the six horizontal coefficients.
        if values[12..] != [0., 0., 0., 1.] {
            return Err(invalid_tag(
                path,
                "ModelTransformation requires an affine homogeneous row",
            ));
        }
        // Only the reader's matrix route retains raw raster coordinates.
        return if raster == RasterInterpretation::PixelIsPoint {
            Affine2D::new(
                affine.origin_x - (0.5 * affine.x_scale + 0.5 * affine.x_skew),
                affine.x_scale,
                affine.x_skew,
                affine.origin_y - (0.5 * affine.y_skew + 0.5 * affine.y_scale),
                affine.y_skew,
                affine.y_scale,
            )
        } else {
            Ok(affine)
        };
    }

    let pixel_scale = metadata
        .pixel_scale
        .filter(|values| {
            scale.is_some_and(|tag| tag.tag_type.to_code() == 12 && tag.count == 3)
                && values.iter().all(|value| value.is_finite())
        })
        .ok_or_else(|| invalid_tag(path, "invalid ModelPixelScale"))?;
    if !tiepoints
        .is_some_and(|tag| tag.tag_type.to_code() == 12 && tag.count > 0 && tag.count % 6 == 0)
        || !metadata
            .tiepoints
            .iter()
            .flatten()
            .all(|value| value.is_finite())
    {
        return Err(invalid_tag(path, "invalid ModelTiepoint tuples"));
    }
    for tiepoint in metadata.tiepoints.iter().skip(1) {
        let other = geotiff_core::GeoTransform::from_tiepoint_and_scale_with_raster_type(
            tiepoint,
            &pixel_scale,
            file.crs().raster_type_enum(),
        );
        if (other.origin_x, other.origin_y) != (affine.origin_x, affine.origin_y) {
            return Err(invalid_tag(path, "conflicting ModelTiepoint origins"));
        }
    }
    Ok(affine)
}

fn horizontal_crs(crs: &geotiff_reader::crs::CrsInfo) -> Result<Crs, SpatialIoError> {
    let code = match crs.crs_kind() {
        CrsKind::Horizontal {
            model_type,
            horizontal,
        } => match model_type {
            ModelType::Projected => horizontal.projected_epsg,
            ModelType::Geographic => horizontal.geodetic_epsg,
            ModelType::Geocentric | ModelType::Unknown(_) => {
                return Err(SpatialIoError::UnsupportedCrs(format!(
                    "GeoTIFF model {model_type:?} cannot georeference supported 2D geometry"
                )));
            }
        },
        CrsKind::Compound { .. } => {
            return Err(SpatialIoError::UnsupportedCrs(
                "compound horizontal/vertical GeoTIFF CRS is not yet supported".to_owned(),
            ));
        }
        CrsKind::Vertical(_) => {
            return Err(SpatialIoError::UnsupportedCrs(
                "vertical-only GeoTIFF CRS cannot georeference 2D linework".to_owned(),
            ));
        }
        CrsKind::Unspecified => return Err(SpatialIoError::MissingCrs),
    }
    .ok_or(SpatialIoError::MissingCrs)?;
    // GeoTIFF 1.1 reserves 1..=1023, uses 32767 for user-defined
    // coordinates, and 32768..=65535 for private CRS identities.
    if !(1024..=32766).contains(&code) {
        return Err(SpatialIoError::UnsupportedCrs(format!(
            "GeoTIFF CRS code {code} is reserved, user-defined, or private"
        )));
    }
    Crs::epsg(u32::from(code))
}
