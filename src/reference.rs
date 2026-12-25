// Audit model: ChatGPT (GPT-6.3 Astra, Max)
// Audit date: 2026-12-25

//! Coordinate-space, affine, and CRS contracts.

use serde::{Deserialize, Serialize};

use crate::{Point2, SpatialIoError};

/// Origin convention for pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PixelOrigin {
    /// Origin at the top-left of the image.
    TopLeft,
    /// Origin at the bottom-left of the image.
    BottomLeft,
}

/// Direction in which y coordinates increase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AxisDirection {
    /// Y increases downwards.
    Down,
    /// Y increases upwards.
    Up,
}

/// Meaning of an integer-valued pixel coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PixelAnchor {
    /// Integer coordinates denote pixel grid corners.
    Corner,
    /// Integer coordinates denote pixel centers.
    Center,
}

/// `GeoTIFF` raster-space interpretation retained from source metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RasterInterpretation {
    /// Pixels represent areas.
    PixelIsArea,
    /// Pixels represent sample points.
    PixelIsPoint,
}

/// Crate-owned coordinate reference system identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Crs {
    /// EPSG authority code.
    Epsg(u32),
    /// Caller-provided PROJJSON object, schema-validated at the format boundary.
    ProjJson(String),
    /// Explicitly unknown or local CRS.
    Unknown,
}

impl Crs {
    /// Creates a nonzero EPSG authority identity.
    ///
    /// # Errors
    ///
    /// Returns [`SpatialIoError::UnsupportedCrs`] for code zero.
    pub fn epsg(code: u32) -> Result<Self, SpatialIoError> {
        if code == 0 {
            return Err(SpatialIoError::UnsupportedCrs(
                "EPSG code must be greater than zero".to_owned(),
            ));
        }
        Ok(Self::Epsg(code))
    }

    /// Requires a JSON object with unique member names at every level.
    /// Keys are compared after JSON escape decoding. The two reserved
    /// `serde_json` member names for numbers and raw JSON are rejected because
    /// optional parser features can reinterpret the enclosing object.
    /// The original text is retained for provenance.
    /// The `GeoParquet` writer separately validates the complete CRS against
    /// the bundled PROJJSON schema, including nested fields.
    ///
    /// # Errors
    ///
    /// Returns [`SpatialIoError::InvalidProjJson`] for malformed or ambiguous
    /// JSON and for a non-object root.
    pub fn projjson(value: impl Into<String>) -> Result<Self, SpatialIoError> {
        let value = value.into();
        parse_projjson(&value)?;
        Ok(Self::ProjJson(value))
    }
}

// Check decoded names before a Value map can discard duplicate members.
// Keep the actual value parser with serde_json so feature unification in a
// consumer (including arbitrary_precision) preserves its number semantics.
pub(crate) fn parse_projjson(text: &str) -> Result<serde_json::Value, SpatialIoError> {
    let invalid = |error: serde_json::Error| SpatialIoError::InvalidProjJson(error.to_string());
    serde_json::from_str::<UniqueKeys>(text).map_err(invalid)?;
    reject_reserved_members(text).map_err(invalid)?;
    let value: serde_json::Value = serde_json::from_str(text).map_err(invalid)?;
    if !value.is_object() {
        return Err(SpatialIoError::InvalidProjJson(
            "the root value must be an object".to_owned(),
        ));
    }
    Ok(value)
}

// With arbitrary_precision, even a real decimal can reach visit_map as a
// synthetic Number object. Check actual strings in the validated input before
// building a Value. Only a member name is followed by a colon. Let serde_json
// consume each entire string, including escapes and embedded quotes.
fn reject_reserved_members(mut text: &str) -> Result<(), serde_json::Error> {
    use serde::de::Error;

    while let Some(start) = text.find('"') {
        let mut strings = serde_json::Deserializer::from_str(&text[start..]).into_iter::<String>();
        let name = strings
            .next()
            .ok_or_else(|| serde_json::Error::custom("missing JSON string"))??;
        text = &text[start + strings.byte_offset()..];
        if matches!(
            name.as_str(),
            "$serde_json::private::Number" | "$serde_json::private::RawValue"
        ) && text.trim_start().starts_with(':')
        {
            return Err(serde_json::Error::custom("reserved PROJJSON member"));
        }
    }
    Ok(())
}

struct UniqueKeys;

impl<'de> Deserialize<'de> for UniqueKeys {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Self)
    }
}

impl<'de> serde::de::Visitor<'de> for UniqueKeys {
    type Value = Self;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON value with unique object keys")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        let mut seen = std::collections::BTreeSet::new();
        while let Some(name) = map.next_key::<String>()? {
            if !seen.insert(name) {
                return Err(serde::de::Error::custom("duplicate PROJJSON member"));
            }
            map.next_value::<Self>()?;
        }
        Ok(self)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<Self>()?.is_some() {}
        Ok(self)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }
}

/// Coordinate-space meaning for a feature collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum CoordinateSpace {
    /// Image or canvas pixel coordinates.
    Pixel {
        /// Pixel origin.
        origin: PixelOrigin,
        /// Y-axis direction.
        y_axis: AxisDirection,
        /// Pixel anchoring used by the geometry producer.
        anchor: PixelAnchor,
    },
    /// Cartesian coordinates with a caller-defined unit and no assigned CRS.
    Local {
        /// Unit name, such as `millimetre` or `canvas_unit`.
        unit: String,
    },
    /// World coordinates with an explicit CRS.
    Georeferenced {
        /// Coordinate reference system.
        crs: Crs,
    },
}

/// Exact six-coefficient affine mapping input `(x, y)` to output `(x, y)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Affine2DWire")]
pub struct Affine2D {
    /// Output x origin.
    pub origin_x: f64,
    /// X contribution to output x.
    pub x_scale: f64,
    /// Y contribution to output x.
    pub x_skew: f64,
    /// Output y origin.
    pub origin_y: f64,
    /// X contribution to output y.
    pub y_skew: f64,
    /// Y contribution to output y.
    pub y_scale: f64,
}

impl Affine2D {
    /// Creates a finite, invertible affine transform.
    ///
    /// # Errors
    ///
    /// Returns an error for non-finite coefficients or a singular linear
    /// component.
    pub fn new(
        origin_x: f64,
        x_scale: f64,
        x_skew: f64,
        origin_y: f64,
        y_skew: f64,
        y_scale: f64,
    ) -> Result<Self, SpatialIoError> {
        for (field, value) in [
            ("origin_x", origin_x),
            ("x_scale", x_scale),
            ("x_skew", x_skew),
            ("origin_y", origin_y),
            ("y_skew", y_skew),
            ("y_scale", y_scale),
        ] {
            crate::model::validate_finite(field, value)?;
        }
        if crate::numeric::determinant_sign(x_scale, x_skew, y_skew, y_scale)
            == std::cmp::Ordering::Equal
        {
            return Err(SpatialIoError::InvalidAffine(
                "linear component is singular".to_owned(),
            ));
        }
        Ok(Self {
            origin_x,
            x_scale,
            x_skew,
            origin_y,
            y_skew,
            y_scale,
        })
    }

    /// Applies the affine after honoring the input pixel anchor.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid or singular coefficients (including direct
    /// field mutation), or if the transformed coordinate is non-finite.
    pub fn transform(self, point: Point2, anchor: PixelAnchor) -> Result<Point2, SpatialIoError> {
        // Coefficients are public: revalidate even values constructed or mutated
        // without the checked constructor.
        Self::new(
            self.origin_x,
            self.x_scale,
            self.x_skew,
            self.origin_y,
            self.y_skew,
            self.y_scale,
        )?;
        let offset = match anchor {
            PixelAnchor::Corner => 0.0,
            PixelAnchor::Center => 0.5,
        };
        let x = point.x() + offset;
        let y = point.y() + offset;
        Point2::new(
            self.origin_x + self.x_scale.mul_add(x, self.x_skew * y),
            self.origin_y + self.y_skew.mul_add(x, self.y_scale * y),
        )
    }
}

/// Coordinate-space declaration plus optional input-to-world affine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpatialReference {
    /// Meaning of geometry coordinates.
    pub coordinate_space: CoordinateSpace,
    /// Optional affine to another declared space.
    pub affine: Option<Affine2D>,
    /// Optional source raster interpretation.
    pub raster_interpretation: Option<RasterInterpretation>,
}

/// Applies one exact affine to every `LineString` point using the declared anchor.
///
/// # Errors
///
/// Returns the first non-finite transformed coordinate or resulting geometry
/// error.
pub fn transform_line_string(
    line: &crate::LineString,
    affine: Affine2D,
    anchor: PixelAnchor,
) -> Result<crate::LineString, SpatialIoError> {
    line.try_map(|point| affine.transform(point, anchor))
}

#[derive(Deserialize)]
struct Affine2DWire {
    origin_x: f64,
    x_scale: f64,
    x_skew: f64,
    origin_y: f64,
    y_skew: f64,
    y_scale: f64,
}
impl TryFrom<Affine2DWire> for Affine2D {
    type Error = SpatialIoError;
    fn try_from(value: Affine2DWire) -> Result<Self, Self::Error> {
        Self::new(
            value.origin_x,
            value.x_scale,
            value.x_skew,
            value.origin_y,
            value.y_skew,
            value.y_scale,
        )
    }
}
