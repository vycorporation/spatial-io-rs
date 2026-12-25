<!-- Audit model: ChatGPT (GPT-6.3 Astra, Max) -->
<!-- Audit date: 2026-12-25 -->

# Explicit attribute schemas

`FeatureCollectionV1` carries an ordered `attribute_schema` independently of
the row values in each `FeatureV1`. This is required for faithful interchange:
an all-null column still has a real logical type and nullability that cannot be
inferred from its values.

Each `AttributeFieldV1` declares:

- a non-empty unique name that is not a reserved GeoParquet column;
- one `AttributeType` (`Bool`, `I64`, `U64`, `F64`, `Bytes`, or `String`); and
- whether null or absent values are allowed.

The GeoParquet writer emits attribute columns in declaration order. It rejects
duplicate or reserved declarations, undeclared feature attributes, non-null
values of the wrong type, and null or absent values in non-nullable fields.
It emits a declared nullable column even when every feature value is null.
The bounded writer checks the full schema before asking for another row.
An explicit null is valid only for a declared nullable field and has the same logical byte cost as omission.

For example, the `vectorizer-rs` fixed fitter intentionally has no deviation
guarantee, so every value in its nullable source column is null:

```rust
use spatial_io::{AttributeFieldV1, AttributeType};

let source_schema = vec![AttributeFieldV1 {
    name: "maximum_deviation_working_pixels".to_owned(),
    value_type: AttributeType::F64,
    nullable: true,
}];
```

The producer then includes `AttributeValue::Null` (or omits the value) on each
feature. The resulting Arrow field remains nullable `Float64`; the writer does
not drop it or guess another type.

## Polygon conversion provenance

Polygon topology is explicit rather than inferred. A producer that creates a
`Polygon` or `MultiPolygon` should use the reserved provenance fields on
`FeatureV1` to retain that decision:

- `source_primitive_id` identifies the source curve, path, mask, or other
  primitive;
- `group_id` records the producer's shell/hole or multipart grouping identity;
- `conversion_profile_id` names the polygonization or literal-input contract;
  and
- `conversion_tolerance` records a meaningful positive tolerance when the
  producer used one.

`write_geoparquet` copies these values unchanged for `LineString`, `Polygon`,
and `MultiPolygon` rows. The library validates topology but does not supply a
polygonizer, infer ring roles from winding, or invent conversion provenance.
See [`polygon-topology.md`](polygon-topology.md) for the complete contract.

## Adaptive path conversion provenance

`DerivedLineString` retains the source segment identities in traversal order
and reports the certified tolerance in **input** coordinates. When emitting
one row per path, use a stable path identity in `source_primitive_id`. If the
consumer needs the segment sequence as well, declare an ordinary string
attribute (for example, `source_segment_ids_json`) and store a JSON array in
path order. Do not join IDs with an ambiguous delimiter or duplicate the row
to represent its segments.

`FeatureV1::conversion_tolerance` describes a bound in the *published
geometry's* coordinate space. Copy the input tolerance only when both spaces
are the same. After transforming the geometry, either flatten transformed
controls in the destination space and use that certified tolerance, or leave
the reserved tolerance null. To retain the original guarantee in the latter
case, store the input tolerance and its source coordinate-space identity as
separate declared attributes, alongside any applicable affine provenance.
`transform_line_string` only transforms coordinates; it does not recertify
the error of the transformed geometry.
