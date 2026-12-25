// Audit model: ChatGPT (GPT-6.3 Astra, Max)
// Audit date: 2026-12-25

//! Bounded iterator writer for independent `LineString` values.
use super::{
    bounds, build_batch, build_geo_metadata, build_spatial_metadata, publication_error,
    resolve_crs, validate_feature_metadata, validate_schema,
};
use crate::{AttributeFieldV1, FeatureV1, SpatialReference};
use crate::{AttributeValue, FeatureCollectionV1, GeometryV1, SpatialIoError};
use parquet::{
    arrow::ArrowWriter,
    file::{metadata::KeyValue, properties::WriterProperties},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::File,
    path::{Path, PathBuf},
};

const MAX_ROWS: u64 = 512 * 32_768;

/// Explicit ceilings for the iterator-based `LineString` writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeoParquetStreamOptions {
    /// Maximum number of source rows retained per conversion batch.
    pub batch_rows: usize,
    /// Maximum number of rows admitted in this artifact.
    pub max_features: u64,
    /// Maximum vertices admitted in a single `LineString`, subject to the
    /// smaller limit implied by the encoded row budget.
    pub max_vertices_per_feature: usize,
    /// Maximum logical bytes per row for identities and non-null attributes:
    /// UTF-8 identity and attribute names, string/binary payload lengths, and
    /// eight bytes per fixed scalar. Omitted and explicit nulls cost zero.
    pub max_attribute_bytes_per_feature: usize,
}
impl Default for GeoParquetStreamOptions {
    fn default() -> Self {
        Self {
            batch_rows: 256,
            max_features: 10_000_000,
            max_vertices_per_feature: 65_535,
            max_attribute_bytes_per_feature: 1_048_576,
        }
    }
}
/// Attestation of a completely published bounded `LineString` artifact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeoParquetStreamReport {
    /// Published destination.
    pub path: PathBuf,
    /// Exact row count, including zero for an empty source.
    pub feature_count: u64,
    /// Published file size.
    pub byte_length: u64,
    /// SHA-256 computed from the staged inode before publication.
    pub sha256: String,
    /// Aggregate bounds, absent when there are no rows.
    pub bbox: Option<[f64; 4]>,
    /// Explicit resolved CRS identity.
    pub crs_identity: String,
    /// Sorted conversion profiles present in the output.
    pub conversion_profile_ids: Vec<String>,
}

/// Writes a bounded iterator of independent `LineString` values without collecting the run.
///
/// Row order, typed attributes and metadata are independent of `batch_rows`.
/// Physical row groups use a fixed 512-row limit. At most one caller-sized
/// batch plus Parquet buffers is retained. Callers must bound creation of each
/// input feature too; iterator-owned source storage is outside this writer.
/// Each row is checked against the schema before buffering or polling again.
/// Explicit nullable nulls are dropped after validation and encoded as missing.
/// Empty input produces a typed zero-row file with no aggregate bbox.
/// The writer also caps estimated encoded rows at 1 MiB (9 byte WKB header,
/// 16 bytes per XY vertex, logical identity/attribute bytes, and 16 bytes per
/// declared attribute field), conversion batches at 64 MiB,
/// profiles at 16 and total rows at 16,777,216 (Parquet row-group capacity).
/// The schema is capped at 256 attributes and 64 KiB of field names. These
/// internal ceilings apply even when a caller asks for larger limits. The
/// 64 MiB admission budget is not a total RSS claim: Arrow/WKB copies, Parquet
/// row-group buffers and retained footer metadata consume additional memory;
/// footer storage scales with the bounded number of rows/groups.
///
/// The iterator may return an error for cancellation or source failure. Before
/// publication, errors discard private staging. An existing destination is never
/// replaced. On Unix, a directory-sync failure after publication returns
/// [`SpatialIoError::PublishedDurabilityUnconfirmed`] with the staged byte length
/// and checksum; the output may already be visible. Other platforms do not
/// attempt directory synchronization here.
///
/// # Errors
/// Returns resource, geometry, schema, iterator or publication errors. Supports
/// only `LineString` geometry; no implicit joins or topology conversion occur.
pub fn write_line_strings_geoparquet(
    path: impl AsRef<Path>,
    reference: &SpatialReference,
    attribute_schema: &[AttributeFieldV1],
    features: impl IntoIterator<Item = Result<FeatureV1, SpatialIoError>>,
    options: GeoParquetStreamOptions,
) -> Result<GeoParquetStreamReport, SpatialIoError> {
    validate_options(options)?;
    validate_schema_bounds(attribute_schema)?;
    let path = path.as_ref();
    let mut collection = FeatureCollectionV1 {
        spatial_reference: reference.clone(),
        attribute_schema: attribute_schema.to_vec(),
        features: Vec::new(),
    };
    let declared = validate_schema(attribute_schema)?;
    let schema = build_batch(&collection, &[], &[])?.schema();
    let (crs, crs_identity) = resolve_crs(&reference.coordinate_space)?;
    let spatial_metadata = build_spatial_metadata(reference)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|e| publication_error(path, e))?;
    let properties = WriterProperties::builder()
        .set_created_by(concat!("spatial-io ", env!("CARGO_PKG_VERSION")).to_owned())
        .set_max_row_group_row_count(Some(512))
        .set_write_batch_size(1)
        .build();
    let mut count = 0_u64;
    let mut buffered_bytes = 0_usize;
    let mut bbox: Option<[f64; 4]> = None;
    let mut profiles = BTreeSet::new();
    {
        let mut writer = ArrowWriter::try_new(temporary.as_file_mut(), schema, Some(properties))
            .map_err(|e| parquet_error(&e))?;
        for feature in features {
            let mut feature = feature?;
            if count == options.max_features {
                return Err(limit(
                    "features",
                    usize::try_from(options.max_features).unwrap_or(usize::MAX),
                ));
            }
            // Null values cost zero logical bytes. Validate names first so a
            // source cannot accumulate undeclared keys in a pending batch.
            validate_feature_metadata(&feature, attribute_schema, &declared)?;
            feature
                .attributes
                .retain(|_, value| !matches!(value, AttributeValue::Null));
            let row_bytes = feature_bytes(&feature, options, attribute_schema.len())?;
            if buffered_bytes + row_bytes > 67_108_864 {
                write_batch(&mut writer, &collection)?;
                collection.features.clear();
                buffered_bytes = 0;
            }
            buffered_bytes += row_bytes;
            if let Some(profile) = &feature.conversion_profile_id {
                profiles.insert(profile.clone());
                if profiles.len() > 16 {
                    return Err(limit("conversion profiles", 16));
                }
            }
            let row = bounds(&feature.geometry)?;
            bbox = Some(bbox.map_or(row, |b| {
                [
                    b[0].min(row[0]),
                    b[1].min(row[1]),
                    b[2].max(row[2]),
                    b[3].max(row[3]),
                ]
            }));
            count += 1;
            collection.features.push(feature);
            if collection.features.len() == options.batch_rows {
                write_batch(&mut writer, &collection)?;
                collection.features.clear();
                buffered_bytes = 0;
            }
        }
        if !collection.features.is_empty() {
            write_batch(&mut writer, &collection)?;
        }
        writer.append_key_value_metadata(KeyValue::new(
            "geo".to_owned(),
            Some(build_geo_metadata(&crs, bbox, &["LineString"])?),
        ));
        writer.append_key_value_metadata(KeyValue::new(
            "spatial_io".to_owned(),
            Some(spatial_metadata),
        ));
        writer.close().map_err(|e| parquet_error(&e))?;
    }
    let (byte_length, sha256) =
        super::publish_staged(temporary, path, parent, false, super::sync_parent)?;
    Ok(GeoParquetStreamReport {
        path: path.to_owned(),
        feature_count: count,
        byte_length,
        sha256,
        bbox,
        crs_identity,
        conversion_profile_ids: profiles.into_iter().collect(),
    })
}
fn parquet_error(e: &parquet::errors::ParquetError) -> SpatialIoError {
    SpatialIoError::GeoParquet(e.to_string())
}
fn limit(resource: &'static str, limit: usize) -> SpatialIoError {
    SpatialIoError::ResourceLimit { resource, limit }
}
fn write_batch(
    writer: &mut ArrowWriter<&mut File>,
    collection: &FeatureCollectionV1,
) -> Result<(), SpatialIoError> {
    let geometries = collection
        .features
        .iter()
        .map(|f| &f.geometry)
        .collect::<Vec<_>>();
    let row_bounds = geometries
        .iter()
        .map(|g| bounds(g))
        .collect::<Result<Vec<_>, _>>()?;
    writer
        .write(&build_batch(collection, &geometries, &row_bounds)?)
        .map_err(|e| parquet_error(&e))
}
fn validate_row_size(feature: &FeatureV1, max: usize) -> Result<usize, SpatialIoError> {
    let mut lengths = std::iter::once(feature.feature_id.len())
        .chain(std::iter::once(feature.source_primitive_id.len()))
        .chain(feature.group_id.as_ref().map(String::len))
        .chain(feature.conversion_profile_id.as_ref().map(String::len))
        .chain(feature.attributes.iter().map(|(name, value)| match value {
            AttributeValue::Null => 0,
            AttributeValue::Bytes(v) => name.len().saturating_add(v.len()),
            AttributeValue::String(v) => name.len().saturating_add(v.len()),
            _ => name.len().saturating_add(8),
        }));
    let total = lengths.try_fold(0_usize, usize::checked_add);
    if total.is_none_or(|n| n > max) {
        return Err(limit("attribute bytes per feature", max));
    }
    total.ok_or_else(|| limit("attribute bytes per feature", max))
}

fn validate_options(options: GeoParquetStreamOptions) -> Result<(), SpatialIoError> {
    if options.batch_rows == 0 || options.max_vertices_per_feature < 2 {
        return Err(SpatialIoError::InvalidGeometry(
            "batch_rows must be positive and max_vertices_per_feature at least two".into(),
        ));
    }

    if options.max_features > MAX_ROWS {
        return Err(limit(
            "configured features exceed Parquet row-group capacity",
            16_777_216,
        ));
    }
    Ok(())
}

fn feature_bytes(
    feature: &FeatureV1,
    options: GeoParquetStreamOptions,
    schema_fields: usize,
) -> Result<usize, SpatialIoError> {
    let GeometryV1::LineString(line) = &feature.geometry else {
        return Err(SpatialIoError::UnsupportedPrimitive(
            "bounded writer requires independent LineStrings".into(),
        ));
    };
    if line.points().len() > options.max_vertices_per_feature {
        return Err(limit(
            "vertices per feature",
            options.max_vertices_per_feature,
        ));
    }
    let attribute_bytes = validate_row_size(feature, options.max_attribute_bytes_per_feature)?;
    let row_bytes = line
        .points()
        .len()
        .checked_mul(16)
        .and_then(|n| n.checked_add(9))
        .and_then(|n| n.checked_add(attribute_bytes))
        .and_then(|n| n.checked_add(schema_fields * 16))
        .ok_or_else(|| limit("encoded feature bytes", 1_048_576))?;
    // Keep every 32-bit Arrow offset and the complete batch far below i32::MAX.
    if row_bytes > 1_048_576 {
        return Err(limit("encoded feature bytes", 1_048_576));
    }
    Ok(row_bytes)
}

fn validate_schema_bounds(schema: &[AttributeFieldV1]) -> Result<(), SpatialIoError> {
    if schema.len() > 256 {
        return Err(limit("attribute schema fields", 256));
    }
    let name_bytes = schema
        .iter()
        .try_fold(0_usize, |sum, f| sum.checked_add(f.name.len()));
    if name_bytes.is_none_or(|n| n > 65_536) {
        return Err(limit("attribute schema name bytes", 65_536));
    }
    Ok(())
}
