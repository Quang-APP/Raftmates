cbuffer GlobalParams: register(b0) {
    float4 gamma_ratios;
    float2 global_viewport_size;
    float grayscale_enhanced_contrast;
    float subpixel_enhanced_contrast;
    uint is_bgr;
    float depth_scale;
    float art_time;
    uint global_pad;
};

cbuffer BatchParams: register(b1) {
    uint batch_start_index;
    uint3 batch_pad;
};

Texture2D<float4> t_sprite: register(t0);
SamplerState s_sprite: register(s0);

struct SubpixelSpriteFragmentOutput {
    float4 foreground : SV_Target0;
    float4 alpha : SV_Target1;
};

struct Bounds {
    float2 origin;
    float2 size;
};

struct Corners {
    float top_left;
    float top_right;
    float bottom_right;
    float bottom_left;
};

struct Edges {
    float top;
    float right;
    float bottom;
    float left;
};

struct Hsla {
    float h;
    float s;
    float l;
    float a;
};

struct LinearColorStop {
    Hsla color;
    float percentage;
};

struct Background {
    // 0u is Solid
    // 1u is LinearGradient
    // 2u is PatternSlash
    uint tag;
    // 0u is sRGB color
    // 1u is Oklab color
    uint color_space;
    Hsla solid;
    float gradient_angle_or_pattern_height;
    LinearColorStop colors[2];
    uint pad;
};

struct PreparedBackground {
    nointerpolation float4 color0: COLOR1;
    nointerpolation float4 color1: COLOR2;
    nointerpolation uint tag: TEXCOORD2;
};

struct AtlasTextureId {
    uint index;
    uint kind;
};

struct AtlasBounds {
    int2 origin;
    int2 size;
};

struct AtlasTile {
    AtlasTextureId texture_id;
    uint tile_id;
    uint padding;
    AtlasBounds bounds;
};

struct TransformationMatrix {
    float2x2 rotation_scale;
    float2 translation;
};

static const float M_PI_F = 3.141592653f;
static const float3 GRAYSCALE_FACTORS = float3(0.2126f, 0.7152f, 0.0722f);

static const uint SIMPLE_PRIMITIVE_FLAG = 1u << 31;

float4 to_device_position_impl(float2 position) {
    float2 device_position = position / global_viewport_size * float2(2.0, -2.0) + float2(-1.0, 1.0);
    return float4(device_position, 0., 1.);
}

float4 to_device_position(float2 unit_vertex, Bounds bounds) {
    float2 position = unit_vertex * bounds.size + bounds.origin;
    return to_device_position_impl(position);
}

float quad_depth(uint quad_id) {
    return saturate(float(quad_id + 1u) * depth_scale);
}

static const float4 CULLED_POSITION = float4(0.0, 0.0, 0.0, 1.0);

float4 distance_from_clip_rect_impl(float2 position, Bounds clip_bounds) {
    float2 tl = position - clip_bounds.origin;
    float2 br = clip_bounds.origin + clip_bounds.size - position;
    return float4(tl.x, br.x, tl.y, br.y);
}

float4 distance_from_clip_rect_transformed(float2 unit_vertex, Bounds bounds, Bounds clip_bounds, TransformationMatrix transformation) {
    float2 position = unit_vertex * bounds.size + bounds.origin;
    float2 transformed = mul(position, transformation.rotation_scale) + transformation.translation;
    return distance_from_clip_rect_impl(transformed, clip_bounds);
}

struct ClippedVertex {
    float2 position;
    // The corner as a fraction of the original bounds.
    float2 unit_vertex;
};

ClippedVertex clip_to_mask(float2 unit_vertex, Bounds bounds, Bounds mask) {
    float2 origin = max(bounds.origin, mask.origin);
    float2 corner = min(bounds.origin + bounds.size, mask.origin + mask.size);
    float2 size = max(corner - origin, float2(0.0, 0.0));

    ClippedVertex result;
    result.position = origin + unit_vertex * size;
    result.unit_vertex = (result.position - bounds.origin) / bounds.size;
    return result;
}

// Convert linear RGB to sRGB
float3 linear_to_srgb(float3 color) {
    return pow(color, float3(1.0 / 2.2, 1.0 / 2.2, 1.0 / 2.2));
}

// Convert sRGB to linear RGB
float3 srgb_to_linear(float3 color) {
    return pow(color, float3(2.2, 2.2, 2.2));
}

/// Hsla to sRGB conversion.
float4 hsla_to_rgba(Hsla hsla) {
    float h = hsla.h * 6.0; // Now, it's an angle but scaled in [0, 6) range
    float s = hsla.s;
    float l = hsla.l;
    float a = hsla.a;

    float c = (1.0 - abs(2.0 * l - 1.0)) * s;
    float x = c * (1.0 - abs(fmod(h, 2.0) - 1.0));
    float m = l - c / 2.0;

    float r = 0.0;
    float g = 0.0;
    float b = 0.0;

    if (h >= 0.0 && h < 1.0) {
        r = c;
        g = x;
        b = 0.0;
    } else if (h >= 1.0 && h < 2.0) {
        r = x;
        g = c;
        b = 0.0;
    } else if (h >= 2.0 && h < 3.0) {
        r = 0.0;
        g = c;
        b = x;
    } else if (h >= 3.0 && h < 4.0) {
        r = 0.0;
        g = x;
        b = c;
    } else if (h >= 4.0 && h < 5.0) {
        r = x;
        g = 0.0;
        b = c;
    } else {
        r = c;
        g = 0.0;
        b = x;
    }

    float4 rgba;
    rgba.x = (r + m);
    rgba.y = (g + m);
    rgba.z = (b + m);
    rgba.w = a;
    return rgba;
}

// Converts a sRGB color to the Oklab color space.
// Reference: https://bottosson.github.io/posts/oklab/#converting-from-linear-srgb-to-oklab
float4 srgb_to_oklab(float4 color) {
    // Convert non-linear sRGB to linear sRGB
    color = float4(srgb_to_linear(color.rgb), color.a);

    float l = 0.4122214708 * color.r + 0.5363325363 * color.g + 0.0514459929 * color.b;
    float m = 0.2119034982 * color.r + 0.6806995451 * color.g + 0.1073969566 * color.b;
    float s = 0.0883024619 * color.r + 0.2817188376 * color.g + 0.6299787005 * color.b;

    float l_ = pow(l, 1.0/3.0);
    float m_ = pow(m, 1.0/3.0);
    float s_ = pow(s, 1.0/3.0);

    return float4(
        0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
        1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
        0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
        color.a
    );
}

// Converts an Oklab color to the sRGB color space.
float4 oklab_to_srgb(float4 color) {
    float l_ = color.r + 0.3963377774 * color.g + 0.2158037573 * color.b;
    float m_ = color.r - 0.1055613458 * color.g - 0.0638541728 * color.b;
    float s_ = color.r - 0.0894841775 * color.g - 1.2914855480 * color.b;

    float l = l_ * l_ * l_;
    float m = m_ * m_ * m_;
    float s = s_ * s_ * s_;

    float3 linear_rgb = float3(
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s
    );

    // Convert linear sRGB to non-linear sRGB
    return float4(linear_to_srgb(linear_rgb), color.a);
}

float4 over(float4 below, float4 above) {
    float alpha = above.a + below.a * (1.0 - above.a);
    float3 premultiplied = above.rgb * above.a + below.rgb * below.a * (1.0 - above.a);
    return float4(premultiplied / (alpha == 0.0 ? 1.0 : alpha), alpha);
}

float2 to_tile_position(float2 unit_vertex, AtlasTile tile) {
    float2 atlas_size;
    t_sprite.GetDimensions(atlas_size.x, atlas_size.y);
    return (float2(tile.bounds.origin) + unit_vertex * float2(tile.bounds.size)) / atlas_size;
}

// Selects corner radius based on quadrant.
float pick_corner_radius(float2 center_to_point, Corners corner_radii) {
    if (center_to_point.x < 0.) {
        if (center_to_point.y < 0.) {
            return corner_radii.top_left;
        } else {
            return corner_radii.bottom_left;
        }
    } else {
        if (center_to_point.y < 0.) {
            return corner_radii.top_right;
        } else {
            return corner_radii.bottom_right;
        }
    }
}

float4 to_device_position_transformed(float2 unit_vertex, Bounds bounds,
                                      TransformationMatrix transformation) {
    float2 position = unit_vertex * bounds.size + bounds.origin;
    float2 transformed = mul(position, transformation.rotation_scale) + transformation.translation;
    float2 device_position = transformed / global_viewport_size * float2(2.0, -2.0) + float2(-1.0, 1.0);
    return float4(device_position, 0.0, 1.0);
}

// Implementation of quad signed distance field
float quad_sdf_impl(float2 corner_center_to_point, float corner_radius) {
    if (corner_radius == 0.0) {
        // Fast path for unrounded corners
        return max(corner_center_to_point.x, corner_center_to_point.y);
    } else {
        // Signed distance of the point from a quad that is inset by corner_radius
        // It is negative inside this quad, and positive outside
        float signed_distance_to_inset_quad =
            // 0 inside the inset quad, and positive outside
            length(max(float2(0.0, 0.0), corner_center_to_point)) +
            // 0 outside the inset quad, and negative inside
            min(0.0, max(corner_center_to_point.x, corner_center_to_point.y));

        return signed_distance_to_inset_quad - corner_radius;
    }
}

float quad_sdf(float2 pt, Bounds bounds, Corners corner_radii) {
    float2 half_size = bounds.size / 2.;
    float2 center = bounds.origin + half_size;
    float2 center_to_point = pt - center;
    float corner_radius = pick_corner_radius(center_to_point, corner_radii);
    float2 corner_to_point = abs(center_to_point) - half_size;
    float2 corner_center_to_point = corner_to_point + corner_radius;
    return quad_sdf_impl(corner_center_to_point, corner_radius);
}

PreparedBackground prepare_background(Background background) {
    PreparedBackground output;
    output.tag = background.tag;
    output.color1 = float4(0.0, 0.0, 0.0, 0.0);

    if (background.tag == 1) {
        output.color0 = hsla_to_rgba(background.colors[0].color);
        output.color1 = hsla_to_rgba(background.colors[1].color);
        // Interpolating in Oklab means converting the endpoints once rather
        // than at every stop evaluation.
        if (background.color_space == 1) {
            output.color0 = srgb_to_oklab(output.color0);
            output.color1 = srgb_to_oklab(output.color1);
        }
    } else {
        output.color0 = hsla_to_rgba(background.solid);
    }

    return output;
}

// Ordered (Bayer 4x4) dither threshold, remapped to [-1, +1].
float dither_offset(float2 position) {
    uint2 cell = uint2(position) & 3u;
    uint z = cell.x ^ cell.y;
    uint threshold = ((z & 1u) << 3)
        | ((cell.y & 1u) << 2)
        | (z & 2u)
        | ((cell.y & 2u) >> 1);
    return (float(threshold) + 0.5) * (1.0 / 8.0) - 1.0;
}

float4 background_color(PreparedBackground prepared, Background background, Bounds bounds,
                        float2 position) {
    float4 color = prepared.color0;
    if (prepared.tag == 0u) {
        return color;
    }

    switch (prepared.tag) {
        case 1: {
            // -90 degrees to match the CSS gradient angle.
            float radians = (fmod(background.gradient_angle_or_pattern_height, 360.0) - 90.0)
                * (M_PI_F / 180.0);
            float2 direction = float2(cos(radians), sin(radians));

            // Expand the short side to be the same as the long side
            if (bounds.size.x > bounds.size.y) {
                direction.y *= bounds.size.y / bounds.size.x;
            } else {
                direction.x *= bounds.size.x / bounds.size.y;
            }

            float extent = abs(direction.x) > abs(direction.y)
                ? bounds.size.x
                : bounds.size.y;
            float direction_length = length(direction);
            float span = background.colors[1].percentage - background.colors[0].percentage;
            // The half-extent term is exactly half of `extent`, so the
            // position-independent part reduces to this.
            float offset = 0.5 - background.colors[0].percentage;

            // t = dot(position - center, gradient.xy) + gradient.z
            float3 gradient = float3(0.0, 0.0, 0.0);
            if (direction_length != 0.0 && extent != 0.0) {
                if (span == 0.0) {
                    const float STEP = 1e30;
                    gradient = float3(direction / (direction_length * extent) * STEP, offset * STEP);
                } else {
                    gradient = float3(direction / (direction_length * extent * span), offset / span);
                }
            }
            float2 center = bounds.origin + bounds.size * 0.5;
            float t = saturate(dot(position - center, gradient.xy) + gradient.z);
            color = lerp(prepared.color0, prepared.color1, t);
            if (background.color_space == 1) {
                color = oklab_to_srgb(color);
            }

            // Dither to reduce banding in gradients (especially dark/alpha).
            float dither = dither_offset(position);
            color.rgb += dither * 1.0 / 255.0;
            color.a   += dither * 1.5 / 255.0;
            break;
        }
        case 2: {
            float pattern_height_encoded = background.gradient_angle_or_pattern_height;
            float pattern_width = (pattern_height_encoded / 65535.0) / 255.0;
            float pattern_interval = fmod(pattern_height_encoded, 65535.0) / 255.0;
            float pattern_height = pattern_width + pattern_interval;
            // Only the rotated x coordinate is used, and a row-vector multiply
            // by the rotation reduces it to dot(v, float2(cos a, sin a)).
            float stripe_angle = M_PI_F / 4.0;
            float2 stripe_direction = float2(cos(stripe_angle), sin(stripe_angle));
            float pattern_period = pattern_height * sin(stripe_angle);
            float threshold = pattern_period * (pattern_width / pattern_height) / 2.0;
            float pattern = fmod(dot(position - bounds.origin, stripe_direction), pattern_period);
            float distance = min(pattern, pattern_period - pattern) - threshold;
            color.a *= saturate(0.5 - distance);
            break;
        }
        case 3: {
            // checkerboard
            float cell_size = background.gradient_angle_or_pattern_height;
            float2 relative_position = position - bounds.origin;
            float x_index = floor(relative_position.x / cell_size);
            float y_index = floor(relative_position.y / cell_size);
            color.a *= saturate((x_index + y_index) % 2.0);
            break;
        }
    }

    return color;
}

// Returns the dash velocity of a corner given the dash velocity of the two
// sides, by returning the slower velocity (larger dashes).
//
// Since 0 is used for dash velocity when the border width is 0 (instead of
// +inf), this returns the other dash velocity in that case.
//
// An alternative to this might be to appropriately interpolate the dash
// velocity around the corner, but that seems overcomplicated.
float corner_dash_velocity(float dv1, float dv2) {
    if (dv1 == 0.0) {
        return dv2;
    } else if (dv2 == 0.0) {
        return dv1;
    } else {
        return min(dv1, dv2);
    }
}

// Returns alpha used to render antialiased dashes.
// `t` is within the dash when `fmod(t, period) < length`.
float dash_alpha(
    float t, float period, float length, float dash_velocity,
    float antialias_threshold
) {
    float half_period = period / 2.0;
    float half_length = length / 2.0;
    // Value in [-half_period, half_period]
    // The dash is in [-half_length, half_length]
    float centered = fmod(t + half_period - half_length, period) - half_period;
    // Signed distance for the dash, negative values are inside the dash
    float signed_distance = abs(centered) - half_length;
    // Antialiased alpha based on the signed distance
    return saturate(antialias_threshold - signed_distance / dash_velocity);
}

// This approximates distance to the nearest point to a quarter ellipse in a way
// that is sufficient for anti-aliasing when the ellipse is not very eccentric.
// The components of `point` are expected to be positive.
//
// Negative on the outside and positive on the inside.
float quarter_ellipse_sdf(float2 pt, float2 radii) {
    // Scale the space to treat the ellipse like a unit circle
    float2 circle_vec = pt / radii;
    float unit_circle_sdf = length(circle_vec) - 1.0;
    // Approximate up-scaling of the length by using the average of the radii.
    //
    // TODO: A better solution would be to use the gradient of the implicit
    // function for an ellipse to approximate a scaling factor.
    return unit_circle_sdf * (radii.x + radii.y) * -0.5;
}

/*
**
**              Quads
**
*/

struct Quad {
    uint order;
    uint border_style;
    Bounds bounds;
    Bounds content_mask;
    Background background;
    Hsla border_color;
    Corners corner_radii;
    Edges border_widths;
};

bool has_rounded_corners(Corners corner_radii) {
    return corner_radii.top_left != 0.0
        || corner_radii.top_right != 0.0
        || corner_radii.bottom_right != 0.0
        || corner_radii.bottom_left != 0.0;
}

bool has_border(Edges border_widths) {
    return border_widths.top != 0.0
        || border_widths.right != 0.0
        || border_widths.bottom != 0.0
        || border_widths.left != 0.0;
}

bool is_shaped(Quad quad) {
    return has_rounded_corners(quad.corner_radii) || has_border(quad.border_widths);
}

struct QuadFragmentInput {
    nointerpolation uint quad_id: TEXCOORD0;
    float4 position: SV_Position;
    nointerpolation float4 border_color: COLOR0;
    PreparedBackground background;
};

// Opaque rectangles are drawn by the opaque pass instead of the quad pass.
bool is_opaque_rectangle(Quad quad) {
    return quad.background.tag == 0u
        && quad.background.solid.a >= 1.0
        && !has_rounded_corners(quad.corner_radii)
        && !has_border(quad.border_widths);
}

StructuredBuffer<Quad> quads: register(t1);

QuadFragmentInput quad_vertex(uint vertex_id: SV_VertexID, uint instance_id: SV_InstanceID) {
    uint quad_id = batch_start_index + instance_id;
    Quad quad = quads[quad_id];

    if (is_opaque_rectangle(quad)) {
        QuadFragmentInput culled = (QuadFragmentInput)0;
        culled.position = CULLED_POSITION;
        return culled;
    }

    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    ClippedVertex vertex = clip_to_mask(unit_vertex, quad.bounds, quad.content_mask);
    float4 device_position = to_device_position_impl(vertex.position);

    float4 border_color = hsla_to_rgba(quad.border_color);

    QuadFragmentInput output;
    output.position = device_position;
    output.position.z = quad_depth(quad_id);
    output.border_color = border_color;
    bool simple = !is_shaped(quad) && quad.background.tag == 0u;
    output.quad_id = quad_id | (simple ? SIMPLE_PRIMITIVE_FLAG : 0u);
    output.background = prepare_background(quad.background);
    return output;
}

float4 quad_fragment(QuadFragmentInput input): SV_Target {
    if ((input.quad_id & SIMPLE_PRIMITIVE_FLAG) != 0u) {
        return input.background.color0;
    }

    Quad quad = quads[input.quad_id];
    float4 background =
        background_color(input.background, quad.background, quad.bounds, input.position.xy);
    bool unrounded = !has_rounded_corners(quad.corner_radii);

    float2 size = quad.bounds.size;
    float2 half_size = size / 2.;
    float2 the_point = input.position.xy - quad.bounds.origin;
    float2 center_to_point = the_point - half_size;

    // Signed distance field threshold for inclusion of pixels. 0.5 is the
    // minimum distance between the center of the pixel and the edge.
    const float antialias_threshold = 0.5;

    // Radius of the nearest corner
    float corner_radius = pick_corner_radius(center_to_point, quad.corner_radii);

    float2 border = float2(
        center_to_point.x < 0.0 ? quad.border_widths.left : quad.border_widths.right,
        center_to_point.y < 0.0 ? quad.border_widths.top : quad.border_widths.bottom
    );

    // 0-width borders are reduced so that `inner_sdf >= antialias_threshold`.
    // The purpose of this is to not draw antialiasing pixels in this case.
    float2 reduced_border = float2(
        border.x == 0.0 ? -antialias_threshold : border.x,
        border.y == 0.0 ? -antialias_threshold : border.y
    );

    // Vector from the corner of the quad bounds to the point, after mirroring
    // the point into the bottom right quadrant. Both components are <= 0.
    float2 corner_to_point = abs(center_to_point) - half_size;

    // Vector from the point to the center of the rounded corner's circle, also
    // mirrored into bottom right quadrant.
    float2 corner_center_to_point = corner_to_point + corner_radius;

    // Whether the nearest point on the border is rounded
    bool is_near_rounded_corner =
        corner_center_to_point.x >= 0.0 &&
        corner_center_to_point.y >= 0.0;

    // Vector from straight border inner corner to point.
    //
    // 0-width borders are turned into width -1 so that inner_sdf is > 1.0 near
    // the border. Without this, antialiasing pixels would be drawn.
    float2 straight_border_inner_corner_to_point = corner_to_point + reduced_border;

    // Whether the point is beyond the inner edge of the straight border
    bool is_beyond_inner_straight_border =
        straight_border_inner_corner_to_point.x > 0.0 ||
        straight_border_inner_corner_to_point.y > 0.0;

    // Whether the point is far enough inside the quad, such that the pixels are
    // not affected by the straight border.
    bool is_within_inner_straight_border =
        straight_border_inner_corner_to_point.x < -antialias_threshold &&
        straight_border_inner_corner_to_point.y < -antialias_threshold;

    // Fast path for points that must be part of the background
    if (is_within_inner_straight_border && !is_near_rounded_corner) {
        return background;
    }

    // Signed distance of the point to the outside edge of the quad's border
    float outer_sdf = quad_sdf_impl(corner_center_to_point, corner_radius);

    // Approximate signed distance of the point to the inside edge of the quad's
    // border. It is negative outside this edge (within the border), and
    // positive inside.
    //
    // This is not always an accurate signed distance:
    // * The rounded portions with varying border width use an approximation of
    //   nearest-point-on-ellipse.
    // * When it is quickly known to be outside the edge, -1.0 is used.
    float inner_sdf = 0.0;
    if (corner_center_to_point.x <= 0.0 || corner_center_to_point.y <= 0.0) {
        // Fast paths for straight borders
        inner_sdf = -max(straight_border_inner_corner_to_point.x,
                        straight_border_inner_corner_to_point.y);
    } else if (is_beyond_inner_straight_border) {
        // Fast path for points that must be outside the inner edge
        inner_sdf = -1.0;
    } else if (reduced_border.x == reduced_border.y) {
        // Fast path for circular inner edge.
        inner_sdf = -(outer_sdf + reduced_border.x);
    } else {
        float2 ellipse_radii = max(float2(0.0, 0.0), float2(corner_radius, corner_radius) - reduced_border);
        inner_sdf = quarter_ellipse_sdf(corner_center_to_point, ellipse_radii);
    }

    // Negative when inside the border
    float border_sdf = max(inner_sdf, outer_sdf);

    float4 color = background;
    if (border_sdf < antialias_threshold) {
        float4 border_color = input.border_color;
        // Dashed border logic when border_style == 1
        if (quad.border_style == 1) {
            // Position along the perimeter in "dash space", where each dash
            // period has length 1
            float t = 0.0;

            // Total number of dash periods, so that the dash spacing can be
            // adjusted to evenly divide it
            float max_t = 0.0;

            // Border width is proportional to dash size. This is the behavior
            // used by browsers, but also avoids dashes from different segments
            // overlapping when dash size is smaller than the border width.
            //
            // Dash pattern: (2 * border width) dash, (1 * border width) gap
            const float dash_length_per_width = 2.0;
            const float dash_gap_per_width = 1.0;
            const float dash_period_per_width = dash_length_per_width + dash_gap_per_width;

            // Since the dash size is determined by border width, the density of
            // dashes varies. Multiplying a pixel distance by this returns a
            // position in dash space - it has units (dash period / pixels). So
            // a dash velocity of (1 / 10) is 1 dash every 10 pixels.
            float dash_velocity = 0.0;

            // Dividing this by the border width gives the dash velocity
            const float dv_numerator = 1.0 / dash_period_per_width;

            if (unrounded) {
                // When corners aren't rounded, the dashes are separately laid
                // out on each straight line, rather than around the whole
                // perimeter. This way each line starts and ends with a dash.
                bool is_horizontal = corner_center_to_point.x < corner_center_to_point.y;
                // Choosing the right border width for dashed borders.
                // TODO: A better solution exists taking a look at the whole file.
                // this does not fix single dashed borders at the corners
                float2 dashed_border = float2(
                    max(quad.border_widths.bottom, quad.border_widths.top),
                    max(quad.border_widths.right, quad.border_widths.left)
                );
                float border_width = is_horizontal ? dashed_border.x : dashed_border.y;
                dash_velocity = dv_numerator / border_width;
                t = is_horizontal ? the_point.x : the_point.y;
                t *= dash_velocity;
                max_t = is_horizontal ? size.x : size.y;
                max_t *= dash_velocity;
            } else {
                // When corners are rounded, the dashes are laid out clockwise
                // around the whole perimeter.

                float r_tr = quad.corner_radii.top_right;
                float r_br = quad.corner_radii.bottom_right;
                float r_bl = quad.corner_radii.bottom_left;
                float r_tl = quad.corner_radii.top_left;

                float w_t = quad.border_widths.top;
                float w_r = quad.border_widths.right;
                float w_b = quad.border_widths.bottom;
                float w_l = quad.border_widths.left;

                // Straight side dash velocities
                float dv_t = w_t <= 0.0 ? 0.0 : dv_numerator / w_t;
                float dv_r = w_r <= 0.0 ? 0.0 : dv_numerator / w_r;
                float dv_b = w_b <= 0.0 ? 0.0 : dv_numerator / w_b;
                float dv_l = w_l <= 0.0 ? 0.0 : dv_numerator / w_l;

                // Straight side lengths in dash space
                float s_t = (size.x - r_tl - r_tr) * dv_t;
                float s_r = (size.y - r_tr - r_br) * dv_r;
                float s_b = (size.x - r_br - r_bl) * dv_b;
                float s_l = (size.y - r_bl - r_tl) * dv_l;

                float corner_dash_velocity_tr = corner_dash_velocity(dv_t, dv_r);
                float corner_dash_velocity_br = corner_dash_velocity(dv_b, dv_r);
                float corner_dash_velocity_bl = corner_dash_velocity(dv_b, dv_l);
                float corner_dash_velocity_tl = corner_dash_velocity(dv_t, dv_l);

                // Corner lengths in dash space
                float c_tr = r_tr * (M_PI_F / 2.0) * corner_dash_velocity_tr;
                float c_br = r_br * (M_PI_F / 2.0) * corner_dash_velocity_br;
                float c_bl = r_bl * (M_PI_F / 2.0) * corner_dash_velocity_bl;
                float c_tl = r_tl * (M_PI_F / 2.0) * corner_dash_velocity_tl;

                // Cumulative dash space upto each segment
                float upto_tr = s_t;
                float upto_r = upto_tr + c_tr;
                float upto_br = upto_r + s_r;
                float upto_b = upto_br + c_br;
                float upto_bl = upto_b + s_b;
                float upto_l = upto_bl + c_bl;
                float upto_tl = upto_l + s_l;
                max_t = upto_tl + c_tl;

                if (is_near_rounded_corner) {
                    float radians = atan2(corner_center_to_point.y, corner_center_to_point.x);
                    float corner_t = radians * corner_radius;

                    if (center_to_point.x >= 0.0) {
                        if (center_to_point.y < 0.0) {
                            dash_velocity = corner_dash_velocity_tr;
                            // Subtracted because radians is pi/2 to 0 when
                            // going clockwise around the top right corner,
                            // since the y axis has been flipped
                            t = upto_r - corner_t * dash_velocity;
                        } else {
                            dash_velocity = corner_dash_velocity_br;
                            // Added because radians is 0 to pi/2 when going
                            // clockwise around the bottom-right corner
                            t = upto_br + corner_t * dash_velocity;
                        }
                    } else {
                        if (center_to_point.y >= 0.0) {
                            dash_velocity = corner_dash_velocity_bl;
                            // Subtracted because radians is pi/1 to 0 when
                            // going clockwise around the bottom-left corner,
                            // since the x axis has been flipped
                            t = upto_l - corner_t * dash_velocity;
                        } else {
                            dash_velocity = corner_dash_velocity_tl;
                            // Added because radians is 0 to pi/2 when going
                            // clockwise around the top-left corner, since both
                            // axis were flipped
                            t = upto_tl + corner_t * dash_velocity;
                        }
                    }
                } else {
                    // Straight borders
                    bool is_horizontal = corner_center_to_point.x < corner_center_to_point.y;
                    if (is_horizontal) {
                        if (center_to_point.y < 0.0) {
                            dash_velocity = dv_t;
                            t = (the_point.x - r_tl) * dash_velocity;
                        } else {
                            dash_velocity = dv_b;
                            t = upto_bl - (the_point.x - r_bl) * dash_velocity;
                        }
                    } else {
                        if (center_to_point.x < 0.0) {
                            dash_velocity = dv_l;
                            t = upto_tl - (the_point.y - r_tl) * dash_velocity;
                        } else {
                            dash_velocity = dv_r;
                            t = upto_r + (the_point.y - r_tr) * dash_velocity;
                        }
                    }
                }
            }
            float dash_length = dash_length_per_width / dash_period_per_width;
            float desired_dash_gap = dash_gap_per_width / dash_period_per_width;

            // Straight borders should start and end with a dash, so max_t is
            // reduced to cause this.
            max_t -= unrounded ? dash_length : 0.0;
            if (max_t >= 1.0) {
                // Adjust dash gap to evenly divide max_t
                float dash_count = floor(max_t);
                float dash_period = max_t / dash_count;
                border_color.a *= dash_alpha(t, dash_period, dash_length, dash_velocity, antialias_threshold);
            } else if (unrounded) {
                // When there isn't enough space for the full gap between the
                // two start / end dashes of a straight border, reduce gap to
                // make them fit.
                float dash_gap = max_t - dash_length;
                if (dash_gap > 0.0) {
                    float dash_period = dash_length + dash_gap;
                    border_color.a *= dash_alpha(t, dash_period, dash_length, dash_velocity, antialias_threshold);
                }
            }
        }

        border_color.a *= saturate(antialias_threshold - inner_sdf);
        color = over(background, border_color);
    }

    return color * float4(1.0, 1.0, 1.0, saturate(antialias_threshold - outer_sdf));
}

/*
**
**              Opaque quads
**
*/

struct OpaqueQuadFragmentInput {
    float4 position: SV_Position;
    nointerpolation float4 color: COLOR0;
};

OpaqueQuadFragmentInput opaque_quad_vertex(uint vertex_id: SV_VertexID, uint instance_id: SV_InstanceID) {
    uint quad_id = batch_start_index - instance_id;
    Quad quad = quads[quad_id];

    OpaqueQuadFragmentInput output;
    if (!is_opaque_rectangle(quad)) {
        output.position = CULLED_POSITION;
        output.color = float4(0.0, 0.0, 0.0, 0.0);
        return output;
    }

    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    ClippedVertex vertex = clip_to_mask(unit_vertex, quad.bounds, quad.content_mask);

    output.position = to_device_position_impl(vertex.position);
    output.position.z = quad_depth(quad_id);
    output.color = hsla_to_rgba(quad.background.solid);
    return output;
}

float4 opaque_quad_fragment(OpaqueQuadFragmentInput input): SV_Target {
    return input.color;
}

/*
**
**              Shadows
**
*/

struct Shadow {
    uint order;
    float blur_radius;
    Bounds bounds;
    Corners corner_radii;
    Bounds content_mask;
    Hsla color;
    Bounds shape_bounds;
    Corners shape_corner_radii;
    uint inset;
    uint pad; // align to 8 bytes
};

struct PreparedBlurredRoundedRect {
    nointerpolation float4 shape: TEXCOORD1;
    nointerpolation float4 r1: TEXCOORD2;
    nointerpolation float4 exponent: TEXCOORD3;
    nointerpolation float4 scale: TEXCOORD4;
};

struct ShadowFragmentInput {
    nointerpolation uint shadow_id: TEXCOORD0;
    float4 position: SV_Position;
    nointerpolation float4 color: COLOR;
    PreparedBlurredRoundedRect blur;
};

StructuredBuffer<Shadow> shadows: register(t1);

float erf7(float x) {
    x = clamp(x, -10., 10.) * (2. / sqrt(M_PI_F));
    float xx = x * x;
    x = x + (0.24295 + (0.03395 + 0.0104 * xx) * xx) * (x * xx);
    return x / sqrt(1. + x * x);
}

// Raph Levien's blurred rounded rectangle approximation, whose blur s is sigma * sqrt(2):
// https://raphlinus.github.io/graphics/2020/04/21/blurred-rounded-rects.html
PreparedBlurredRoundedRect prepare_blurred_rounded_rect(float2 size, Corners corner_radii, float sigma) {
    float s = max(sigma * sqrt(2.), 1e-6);
    float s_inv = 1. / s;
    float min_edge = min(size.x, size.y);
    float r_max = 0.5 * min_edge;
    float4 radii = float4(corner_radii.top_left, corner_radii.top_right,
                          corner_radii.bottom_right, corner_radii.bottom_left);
    float4 r0 = min(sqrt(radii * radii + 1.15 * 1.15 * s * s), r_max);
    float4 r1 = min(sqrt(radii * radii + 4. * s * s), r_max);

    float2 half_extent = 0.5 * s_inv * size;
    float delta = 1.25 * s * (exp(-half_extent.x * half_extent.x) - exp(-half_extent.y * half_extent.y));
    float2 adjusted_size = float2(size.x + min(delta, 0.), size.y - max(delta, 0.));
    float4 peak = s_inv * 0.5 * (max(adjusted_size.x, adjusted_size.y) - 0.5 * radii);

    PreparedBlurredRoundedRect output;
    output.shape = float4(0.5 * adjusted_size, s_inv, min_edge);
    output.r1 = r1;
    output.exponent = 2. * r1 / r0;
    output.scale = 0.5 * float4(erf7(peak.x), erf7(peak.y), erf7(peak.z), erf7(peak.w));
    return output;
}

float pick_corner(float2 center_to_point, float4 values) {
    Corners corners = { values.x, values.y, values.z, values.w };
    return pick_corner_radius(center_to_point, corners);
}

float blurred_rounded_rect(float2 center_to_point, PreparedBlurredRoundedRect prepared) {
    float r1 = pick_corner(center_to_point, prepared.r1);
    float exponent = pick_corner(center_to_point, prepared.exponent);
    float scale = pick_corner(center_to_point, prepared.scale);
    float s_inv = prepared.shape.z;
    float min_edge = prepared.shape.w;

    float2 p0 = abs(center_to_point) - (prepared.shape.xy - r1);
    float2 p1 = max(p0, 0.);
    float d_pos;
    [branch] if (p1.x > 0. && p1.y > 0.) {
        d_pos = pow(pow(p1.x, exponent) + pow(p1.y, exponent), 1. / exponent);
    } else {
        d_pos = p1.x + p1.y;
    }

    float d_neg = min(max(p0.x, p0.y), 0.);
    float d = d_pos + d_neg - r1;
    return scale * (erf7(s_inv * (min_edge + d)) - erf7(s_inv * d));
}

ShadowFragmentInput shadow_vertex(uint vertex_id: SV_VertexID, uint instance_id: SV_InstanceID) {
    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    uint shadow_id = batch_start_index + instance_id;
    Shadow shadow = shadows[shadow_id];

    ClippedVertex vertex = clip_to_mask(unit_vertex, shadow.bounds, shadow.content_mask);
    float4 device_position = to_device_position_impl(vertex.position);
    float4 color = hsla_to_rgba(shadow.color);

    ShadowFragmentInput output;
    output.position = device_position;
    output.color = color;
    output.shadow_id = shadow_id;
    output.blur = prepare_blurred_rounded_rect(shadow.shape_bounds.size, shadow.shape_corner_radii, shadow.blur_radius);

    return output;
}

float4 shadow_fragment(ShadowFragmentInput input): SV_TARGET {
    Shadow shadow = shadows[input.shadow_id];

    float alpha;
    if (shadow.blur_radius == 0.) {
        float distance = quad_sdf(input.position.xy, shadow.shape_bounds, shadow.shape_corner_radii);
        alpha = saturate(0.5 - distance);
    } else {
        float2 center = shadow.shape_bounds.origin + shadow.shape_bounds.size / 2.;
        alpha = blurred_rounded_rect(input.position.xy - center, input.blur);
    }

    if (shadow.inset != 0u) {
        // The inset shadow is the complement of the (blurred) hole rect, clipped to the element.
        // `saturate(0.5 - d)` gives a 1-pixel antialiased edge: d <= -0.5 -> 1, d >= 0.5 -> 0.
        alpha = 1.0 - alpha;
        float element_distance = quad_sdf(input.position.xy, shadow.bounds, shadow.corner_radii);
        alpha *= saturate(0.5 - element_distance);
    }

    return input.color * float4(1., 1., 1., alpha);
}

/*
**
**              Path Tiles
**
*/

struct PathCurve {
    float2 p0;
    float2 p1;
    float2 a;
    float2 b;
    float sign;
    uint pad;
};

struct PathTile {
    uint paint;
    uint curve_start;
    uint curve_count;
    int backdrop;
    float2 top_left;
    float2 bottom_right;
    float2 reference;
    float2 curves_top_left;
    float2 curves_bottom_right;
};

struct PathPaint {
    Bounds bounds;
    Bounds content_mask;
    Background color;
    uint even_odd;
    uint pad;
};

StructuredBuffer<PathTile> path_tiles: register(t1);
StructuredBuffer<PathCurve> path_curves: register(t2);
StructuredBuffer<PathPaint> path_paints: register(t3);

struct PathTileFragmentInput {
    float4 position: SV_Position;
    nointerpolation uint tile_id: TEXCOORD0;
    nointerpolation float4 curve_box: TEXCOORD1;
    PreparedBackground background;
};

PathTileFragmentInput path_tile_vertex(uint vertex_id: SV_VertexID, uint tile_id: SV_InstanceID) {
    uint tile_index = batch_start_index + tile_id;
    PathTile tile = path_tiles[tile_index];
    PathPaint paint = path_paints[tile.paint];

    // Neighboring tiles store their shared edge as the same number, so clipping each corner on its
    // own gives them bit-identical edges, which the rasterizer neither overlaps nor leaves gaps
    // between. Interpolating from an origin and a size would not.
    float2 mask_top_left = paint.content_mask.origin;
    float2 mask_bottom_right = paint.content_mask.origin + paint.content_mask.size;
    float2 top_left = clamp(tile.top_left, mask_top_left, mask_bottom_right);
    float2 bottom_right = clamp(tile.bottom_right, top_left, mask_bottom_right);
    float2 position = float2(
        (vertex_id & 1u) != 0u ? bottom_right.x : top_left.x,
        (vertex_id & 2u) != 0u ? bottom_right.y : top_left.y);

    PathTileFragmentInput output;
    output.position = to_device_position_impl(position);
    output.tile_id = tile_index;
    output.curve_box = float4(tile.curves_top_left, tile.curves_bottom_right);
    output.background = prepare_background(paint.color);
    return output;
}

// Solves a*t^2 + b*t + c = 0 for the root in [0, 1] on a monotone piece.
float monotone_quadratic_root(float a, float b, float c, float direction) {
    float discriminant = max(b * b - 4.0 * a * c, 0.0);
    float denominator = b + direction * sqrt(discriminant);
    if (denominator == 0.0) {
        return 0.0;
    }
    return saturate(-2.0 * c / denominator);
}

// Coverage estimate adapted from https://github.com/EricLengyel/Slug/blob/be3c13eb7d63f9e8aa5c583e42d92c374cb91d98/SlugPixelShader.hlsl
// Copyright (c) 2017 Eric Lengyel.
// Licensed under the MIT license.

// Accumulates the curve's winding along the pixel's leftward and upward rays. Like Slug, a crossing
// within half a pixel of the center counts fractionally.
void add_curve_winding(PathCurve curve, float2 center, inout float2 winding, inout float2 weight) {
    float min_x = min(curve.p0.x, curve.p1.x);
    float max_x = max(curve.p0.x, curve.p1.x);

    [branch]
    if (curve.p0.y <= center.y && center.y < curve.p1.y) {
        [branch]
        if (max_x <= center.x - 0.5) {
            winding.x += curve.sign;
        } else {
            float t = monotone_quadratic_root(curve.a.y, curve.b.y, curve.p0.y - center.y, 1.0);
            float x = (curve.a.x * t + curve.b.x) * t + curve.p0.x;
            float distance = center.x - x;
            winding.x += curve.sign * saturate(distance + 0.5);
            weight.x = max(weight.x, saturate(1.0 - 2.0 * abs(distance)));
        }
    }

    [branch]
    if (min_x <= center.x && center.x < max_x) {
        float direction = curve.p1.x > curve.p0.x ? 1.0 : -1.0;
        [branch]
        if (curve.p1.y <= center.y - 0.5) {
            winding.y -= curve.sign * direction;
        } else if (curve.p0.y < center.y + 0.5) {
            float t = monotone_quadratic_root(curve.a.x, curve.b.x, curve.p0.x - center.x, direction);
            float y = (curve.a.y * t + curve.b.y) * t + curve.p0.y;
            float distance = center.y - y;
            winding.y -= curve.sign * direction * saturate(distance + 0.5);
            weight.y = max(weight.y, saturate(1.0 - 2.0 * abs(distance)));
        }
    }
}

// The backdrop gives the unlisted curves' winding along a leftward ray from the tile's reference
// corner. We need it at the current pixel, along both leftward and upward rays. Because paths are
// closed, chains of unlisted curves can only begin or end where a listed curve does. So, we can
// compute the winding at the current pixel by correcting the backdrop for each listed endpoint
// between its ray and the pixel.
void correct_for_endpoint(float2 endpoint, float step, float2 reference, float2 center,
                          inout float2 winding) {
    if (endpoint.x <= reference.x) {
        winding.x -= step * (float(endpoint.y <= center.y) - float(endpoint.y <= reference.y));
    }
    if (endpoint.y <= reference.y && endpoint.x <= center.x) {
        winding.y += step;
    }
}

float4 path_tile_fragment(PathTileFragmentInput input): SV_Target {
    float2 center = floor(input.position.xy) + 0.5;
    if (input.background.tag == 0u
        && (any(center < input.curve_box.xy) || any(center > input.curve_box.zw))) {
        return input.background.color0;
    }
    PathTile tile = path_tiles[input.tile_id];
    PathPaint paint = path_paints[tile.paint];

    float2 winding = float(tile.backdrop);
    float2 weight = float2(0.0, 0.0);
    [loop]
    for (uint i = 0u; i < tile.curve_count; i++) {
        PathCurve curve = path_curves[tile.curve_start + i];
        if (min(curve.p0.x, curve.p1.x) >= center.x + 0.5) {
            break;
        }
        if (curve.p0.y < center.y + 0.5) {
            add_curve_winding(curve, center, winding, weight);
            correct_for_endpoint(curve.p0, curve.sign, tile.reference, center, winding);
            correct_for_endpoint(curve.p1, -curve.sign, tile.reference, center, winding);
        }
    }

    // Weight the winding computed by each ray by its nearest crossing's distance from the pixel center,
    // using Slug's technique.
    float coverage = max(
        abs(dot(winding, weight)) / max(weight.x + weight.y, 1.0 / 65536.0),
        min(abs(winding.x), abs(winding.y)));
    coverage = paint.even_odd != 0u
        ? 1.0 - abs(1.0 - frac(coverage * 0.5) * 2.0)
        : saturate(coverage);

    if (coverage == 0.0) {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    float4 color =
        background_color(input.background, paint.color, paint.bounds, input.position.xy);
    return float4(color.rgb, color.a * coverage);
}

/*
**
**              Underlines
**
*/

struct Underline {
    uint order;
    uint pad;
    Bounds bounds;
    Bounds content_mask;
    Hsla color;
    float thickness;
    uint wavy;
};

struct UnderlineFragmentInput {
  nointerpolation uint underline_id: TEXCOORD0;
  float4 position: SV_Position;
  nointerpolation float4 color: COLOR;
};

StructuredBuffer<Underline> underlines: register(t1);

UnderlineFragmentInput underline_vertex(uint vertex_id: SV_VertexID, uint instance_id: SV_InstanceID) {
    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    uint underline_id = batch_start_index + instance_id;
    Underline underline = underlines[underline_id];
    ClippedVertex vertex = clip_to_mask(unit_vertex, underline.bounds, underline.content_mask);
    float4 device_position = to_device_position_impl(vertex.position);
    float4 color = hsla_to_rgba(underline.color);

    UnderlineFragmentInput output;
    output.position = device_position;
    output.color = color;
    output.underline_id = underline_id | (underline.wavy == 0u ? SIMPLE_PRIMITIVE_FLAG : 0u);
    return output;
}

float4 underline_fragment(UnderlineFragmentInput input): SV_Target {
    const float WAVE_FREQUENCY = 2.0;
    const float WAVE_HEIGHT_RATIO = 0.8;

    if ((input.underline_id & SIMPLE_PRIMITIVE_FLAG) != 0u) {
        return input.color;
    }

    Underline underline = underlines[input.underline_id];
    float half_thickness = underline.thickness * 0.5;
    float2 origin = underline.bounds.origin;

    float2 st = ((input.position.xy - origin) / underline.bounds.size.y) - float2(0., 0.5);
    float frequency = (M_PI_F * WAVE_FREQUENCY * underline.thickness) / underline.bounds.size.y;
    float amplitude = (underline.thickness * WAVE_HEIGHT_RATIO) / underline.bounds.size.y;

    float sine = sin(st.x * frequency) * amplitude;
    float dSine = cos(st.x * frequency) * amplitude * frequency;
    float distance = (st.y - sine) / sqrt(1. + dSine * dSine);
    float distance_in_pixels = distance * underline.bounds.size.y;
    float distance_from_top_border = distance_in_pixels - half_thickness;
    float distance_from_bottom_border = distance_in_pixels + half_thickness;
    float alpha = saturate(
        0.5 - max(-distance_from_bottom_border, distance_from_top_border));
    return input.color * float4(1., 1., 1., alpha);
}

/*
**
**              Monochrome sprites
**
*/

struct MonochromeSprite {
    uint order;
    uint pad;
    AtlasTile tile;
    Bounds bounds;
    Bounds content_mask;
    Hsla color;
    TransformationMatrix transformation;
};

struct MonochromeSpriteFragmentInput {
    float4 position: SV_Position;
    float2 tile_position: POSITION;
    nointerpolation float4 color: COLOR;
    float4 clip_distance: SV_ClipDistance;
};

StructuredBuffer<MonochromeSprite> mono_sprites: register(t1);

MonochromeSpriteFragmentInput monochrome_sprite_vertex(uint vertex_id: SV_VertexID, uint instance_id: SV_InstanceID) {
    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    uint sprite_id = batch_start_index + instance_id;
    MonochromeSprite sprite = mono_sprites[sprite_id];
    float4 device_position =
        to_device_position_transformed(unit_vertex, sprite.bounds, sprite.transformation);
    float4 clip_distance = distance_from_clip_rect_transformed(unit_vertex, sprite.bounds, sprite.content_mask, sprite.transformation);
    float2 tile_position = to_tile_position(unit_vertex, sprite.tile);
    float4 color = hsla_to_rgba(sprite.color);

    MonochromeSpriteFragmentInput output;
    output.position = device_position;
    output.tile_position = tile_position;
    output.color = color;
    output.clip_distance = clip_distance;
    return output;
}

// Adapted from https://github.com/microsoft/terminal/blob/1283c0f5b99a2961673249fa77c6b986efb5086c/src/renderer/atlas/dwrite.hlsl
// Copyright (c) Microsoft Corporation.
// Licensed under the MIT license.

float color_brightness(float3 color) {
    // REC. 601 luminance coefficients for perceived brightness
    return dot(color, float3(0.30f, 0.59f, 0.11f));
}

float light_on_dark_contrast(float enhancedContrast, float3 color) {
    float brightness = color_brightness(color);
    float multiplier = saturate(4.0f * (0.75f - brightness));
    return enhancedContrast * multiplier;
}

float enhance_contrast(float alpha, float k) {
    return alpha * (k + 1.0f) / (alpha * k + 1.0f);
}

float3 enhance_contrast3(float3 alpha, float k) {
    return alpha * (k + 1.0f) / (alpha * k + 1.0f);
}

float apply_alpha_correction(float a, float b, float4 g) {
    float brightness_adjustment = g.x * b + g.y;
    float correction = brightness_adjustment * a + (g.z * b + g.w);
    return a + a * (1.0f - a) * correction;
}

float3 apply_alpha_correction3(float3 a, float3 b, float4 g) {
    float3 brightness_adjustment = g.x * b + g.y;
    float3 correction = brightness_adjustment * a + (g.z * b + g.w);
    return a + a * (1.0f - a) * correction;
}

float apply_contrast_and_gamma_correction(float sample, float3 color, float enhanced_contrast_factor, float4 gamma_ratios) {
    float enhanced_contrast = light_on_dark_contrast(enhanced_contrast_factor, color);
    float brightness = color_brightness(color);

    float contrasted = enhance_contrast(sample, enhanced_contrast);
    return apply_alpha_correction(contrasted, brightness, gamma_ratios);
}

float3 apply_contrast_and_gamma_correction3(float3 sample, float3 color, float enhanced_contrast_factor, float4 gamma_ratios) {
    float enhanced_contrast = light_on_dark_contrast(enhanced_contrast_factor, color);

    float3 contrasted = enhance_contrast3(sample, enhanced_contrast);
    return apply_alpha_correction3(contrasted, color, gamma_ratios);
}

float4 monochrome_sprite_fragment(MonochromeSpriteFragmentInput input): SV_Target {
    float sample = t_sprite.Sample(s_sprite, input.tile_position).r;
    float alpha_corrected = apply_contrast_and_gamma_correction(sample, input.color.rgb, grayscale_enhanced_contrast, gamma_ratios);
    return float4(input.color.rgb, input.color.a * alpha_corrected);
}

MonochromeSpriteFragmentInput subpixel_sprite_vertex(uint vertex_id: SV_VertexID, uint instance_id: SV_InstanceID) {
    return monochrome_sprite_vertex(vertex_id, instance_id);
}

SubpixelSpriteFragmentOutput subpixel_sprite_fragment(MonochromeSpriteFragmentInput input) {
    float3 sample = t_sprite.Sample(s_sprite, input.tile_position).rgb;
    if (is_bgr) {
        sample = sample.bgr;
    }
    float3 alpha_corrected = apply_contrast_and_gamma_correction3(sample, input.color.rgb, subpixel_enhanced_contrast, gamma_ratios);

    SubpixelSpriteFragmentOutput output;
    output.foreground = float4(input.color.rgb, 1.0f);
    output.alpha = float4(input.color.a * alpha_corrected, 1.0f);
    return output;
}

/*
**
**              Polychrome sprites
**
*/

struct PolychromeSprite {
    uint order;
    uint pad;
    AtlasTile tile;
    uint grayscale;
    float opacity;
    Bounds bounds;
    Bounds content_mask;
    Corners corner_radii;
};

struct PolychromeSpriteFragmentInput {
    nointerpolation uint sprite_id: TEXCOORD0;
    float4 position: SV_Position;
    float2 tile_position: POSITION;
    nointerpolation float opacity: TEXCOORD1;
};

StructuredBuffer<PolychromeSprite> poly_sprites: register(t1);

PolychromeSpriteFragmentInput polychrome_sprite_vertex(uint vertex_id: SV_VertexID, uint instance_id: SV_InstanceID) {
    float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    uint sprite_id = batch_start_index + instance_id;
    PolychromeSprite sprite = poly_sprites[sprite_id];
    ClippedVertex vertex = clip_to_mask(unit_vertex, sprite.bounds, sprite.content_mask);
    float4 device_position = to_device_position_impl(vertex.position);
    float2 tile_position = to_tile_position(vertex.unit_vertex, sprite.tile);

    PolychromeSpriteFragmentInput output;
    output.position = device_position;
    output.tile_position = tile_position;
    bool simple = !has_rounded_corners(sprite.corner_radii) && sprite.grayscale == 0u;
    output.sprite_id = sprite_id | (simple ? SIMPLE_PRIMITIVE_FLAG : 0u);
    output.opacity = sprite.opacity;
    return output;
}

float4 polychrome_sprite_fragment(PolychromeSpriteFragmentInput input): SV_Target {
    float4 color = t_sprite.Sample(s_sprite, input.tile_position);
    if ((input.sprite_id & SIMPLE_PRIMITIVE_FLAG) != 0u) {
        return float4(color.rgb, color.a * input.opacity);
    }

    PolychromeSprite sprite = poly_sprites[input.sprite_id];
    if (sprite.grayscale != 0u) {
        color.rgb = dot(color.rgb, GRAYSCALE_FACTORS);
    }
    float distance = quad_sdf(input.position.xy, sprite.bounds, sprite.corner_radii);
    color.a *= input.opacity * saturate(0.5 - distance);
    return color;
}

// --- films --- //

// Local patch (Raftmates): films in BT.709 with rounded corners, made smaller without losing thin lines and larger without blur.
cbuffer FilmParams: register(b2) {
    Bounds film_bounds;
    Bounds film_mask;
    Corners film_radii;
    float2 film_size;
    float film_opacity;
    float film_mirror;
};

Texture2D<float4> t_film_chroma: register(t2);

struct FilmInput {
    float4 position: SV_Position;
    float2 at: TEXCOORD0;
};

FilmInput film_vertex(uint vertex_id: SV_VertexID) {
    ClippedVertex vertex = clip_to_mask(float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u)), film_bounds, film_mask);
    FilmInput output;
    output.position = to_device_position_impl(vertex.position);
    output.at = float2(lerp(vertex.unit_vertex.x, 1.0 - vertex.unit_vertex.x, film_mirror), vertex.unit_vertex.y);
    return output;
}

float film_luma(float2 at) {
    return t_sprite.SampleLevel(s_sprite, at / film_size, 0.0).r;
}

// Catmull-Rom in nine looks: the edges of letters stay edges.
float film_larger(float2 at) {
    float2 middle = floor(at - 0.5) + 0.5;
    float2 f = at - middle;
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    float2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w12 = w1 + w2;
    float2 a = middle - 1.0;
    float2 b = middle + w2 / w12;
    float2 c = middle + 2.0;
    float value = (film_luma(float2(a.x, a.y)) * w0.x + film_luma(float2(b.x, a.y)) * w12.x + film_luma(float2(c.x, a.y)) * w3.x) * w0.y
        + (film_luma(float2(a.x, b.y)) * w0.x + film_luma(float2(b.x, b.y)) * w12.x + film_luma(float2(c.x, b.y)) * w3.x) * w12.y
        + (film_luma(float2(a.x, c.y)) * w0.x + film_luma(float2(b.x, c.y)) * w12.x + film_luma(float2(c.x, c.y)) * w3.x) * w3.y;
    return saturate(value);
}

float4 film_fragment(FilmInput input): SV_Target {
    float2 at = input.at * film_size;
    // How many points of the picture lie under one of the screen.
    float2 points = film_size / max(film_bounds.size, float2(1.0, 1.0));
    float y = 0.0;
    float2 c = float2(0.0, 0.0);
    if (max(points.x, points.y) > 1.05) {
        // One look takes in two by two.
        int2 looks = int2(clamp(ceil(points * 0.5), 2.0, 6.0));
        for (int j = 0; j < looks.y; j++) {
            for (int i = 0; i < looks.x; i++) {
                float2 there = at + points * ((float2(i, j) + 0.5) / float2(looks) - 0.5);
                y += film_luma(there);
                c += t_film_chroma.SampleLevel(s_sprite, there / film_size, 0.0).rg;
            }
        }
        y /= float(looks.x * looks.y);
        c /= float(looks.x * looks.y);
    } else {
        if (min(points.x, points.y) < 0.95) { y = film_larger(at); } else { y = film_luma(at); }
        c = t_film_chroma.SampleLevel(s_sprite, input.at, 0.0).rg;
    }
    float l = 1.1643836 * (y - 16.0 / 255.0);
    float2 uv = c - 128.0 / 255.0;
    float3 color = saturate(float3(l + 1.7927 * uv.y, l - 0.2132 * uv.x - 0.5329 * uv.y, l + 2.1124 * uv.x));
    // The corners are those of the part that shows.
    Bounds shown;
    shown.origin = max(film_bounds.origin, film_mask.origin);
    shown.size = min(film_bounds.origin + film_bounds.size, film_mask.origin + film_mask.size) - shown.origin;
    float distance = quad_sdf(input.position.xy, shown, film_radii);
    return float4(color, film_opacity * saturate(0.5 - distance));
}

// --- art --- //

// Local patch (Raftmates): written by app/tools/art.py. Change app/tools/art.txt instead.

struct Mood {
    float3 a;
    float3 b;
    float3 c;
    float3 d;
    float3 sun;
    float3 glow;
    float3 shade;
    float3 lit;
    float3 deep;
    float3 deep2;
    float3 shine;
    float3 far_isle;
    float3 near_isle;
    float3 haze;
    float3 foam;
    float sun_up;
    float sun_size;
    float halo;
    float clouds;
    float night;
    float mist;
    float path;
};

Mood mood_of(float k) {
    Mood m;
    if (k < 0.5) { // sunset
        m.a = float3(1.000, 0.800, 0.600);
        m.b = float3(0.969, 0.600, 0.451);
        m.c = float3(0.329, 0.502, 0.502);
        m.d = float3(0.055, 0.235, 0.235);
        m.sun = float3(1.000, 0.961, 0.839);
        m.glow = float3(1.000, 0.620, 0.322);
        m.shade = float3(0.929, 0.502, 0.420);
        m.lit = float3(1.000, 0.859, 0.702);
        m.deep = float3(0.075, 0.361, 0.349);
        m.deep2 = float3(0.039, 0.239, 0.243);
        m.shine = float3(0.043, 0.227, 0.204);
        m.far_isle = float3(0.800, 0.561, 0.471);
        m.near_isle = float3(0.329, 0.420, 0.412);
        m.haze = float3(1.000, 0.780, 0.580);
        m.foam = float3(0.859, 0.969, 0.929);
        m.sun_up = 62.00;
        m.sun_size = 40.00;
        m.halo = 1.00;
        m.clouds = 1.00;
        m.night = 0.00;
        m.mist = 0.00;
        m.path = 1.00;
    } else if (k < 1.5) { // aurora
        m.a = float3(0.247, 0.435, 0.525);
        m.b = float3(0.153, 0.286, 0.435);
        m.c = float3(0.086, 0.141, 0.302);
        m.d = float3(0.039, 0.059, 0.165);
        m.sun = float3(0.965, 0.969, 1.000);
        m.glow = float3(0.498, 0.608, 0.847);
        m.shade = float3(0.114, 0.173, 0.333);
        m.lit = float3(0.239, 0.333, 0.514);
        m.deep = float3(0.071, 0.204, 0.353);
        m.deep2 = float3(0.039, 0.102, 0.220);
        m.shine = float3(0.051, 0.227, 0.227);
        m.far_isle = float3(0.165, 0.259, 0.396);
        m.near_isle = float3(0.063, 0.106, 0.220);
        m.haze = float3(0.290, 0.498, 0.580);
        m.foam = float3(0.749, 0.890, 0.949);
        m.sun_up = 250.00;
        m.sun_size = 26.00;
        m.halo = 0.55;
        m.clouds = 0.35;
        m.night = 1.00;
        m.mist = 0.00;
        m.path = 0.75;
    } else if (k < 2.5) { // dawn
        m.a = float3(1.000, 0.890, 0.816);
        m.b = float3(1.000, 0.761, 0.741);
        m.c = float3(0.776, 0.643, 0.812);
        m.d = float3(0.498, 0.561, 0.776);
        m.sun = float3(1.000, 0.980, 0.941);
        m.glow = float3(1.000, 0.718, 0.627);
        m.shade = float3(0.835, 0.608, 0.722);
        m.lit = float3(1.000, 0.941, 0.918);
        m.deep = float3(0.478, 0.525, 0.671);
        m.deep2 = float3(0.290, 0.341, 0.533);
        m.shine = float3(0.353, 0.267, 0.439);
        m.far_isle = float3(0.851, 0.663, 0.741);
        m.near_isle = float3(0.604, 0.525, 0.682);
        m.haze = float3(1.000, 0.863, 0.812);
        m.foam = float3(1.000, 0.965, 0.973);
        m.sun_up = 44.00;
        m.sun_size = 34.00;
        m.halo = 1.10;
        m.clouds = 0.90;
        m.night = 0.00;
        m.mist = 0.45;
        m.path = 0.80;
    } else if (k < 3.5) { // tropic
        m.a = float3(0.851, 0.961, 0.969);
        m.b = float3(0.624, 0.878, 0.941);
        m.c = float3(0.302, 0.706, 0.902);
        m.d = float3(0.102, 0.498, 0.816);
        m.sun = float3(1.000, 0.996, 0.949);
        m.glow = float3(1.000, 0.941, 0.753);
        m.shade = float3(0.737, 0.863, 0.933);
        m.lit = float3(1.000, 1.000, 1.000);
        m.deep = float3(0.090, 0.639, 0.710);
        m.deep2 = float3(0.031, 0.498, 0.624);
        m.shine = float3(0.165, 0.561, 0.502);
        m.far_isle = float3(0.525, 0.765, 0.824);
        m.near_isle = float3(0.247, 0.561, 0.525);
        m.haze = float3(0.894, 0.984, 0.980);
        m.foam = float3(1.000, 1.000, 1.000);
        m.sun_up = 265.00;
        m.sun_size = 34.00;
        m.halo = 1.10;
        m.clouds = 1.25;
        m.night = 0.00;
        m.mist = 0.00;
        m.path = 0.90;
    } else { // ink
        m.a = float3(0.945, 0.925, 0.878);
        m.b = float3(0.902, 0.878, 0.827);
        m.c = float3(0.827, 0.816, 0.776);
        m.d = float3(0.725, 0.729, 0.706);
        m.sun = float3(0.820, 0.251, 0.184);
        m.glow = float3(0.941, 0.851, 0.769);
        m.shade = float3(0.765, 0.757, 0.722);
        m.lit = float3(0.965, 0.949, 0.910);
        m.deep = float3(0.612, 0.639, 0.624);
        m.deep2 = float3(0.373, 0.416, 0.412);
        m.shine = float3(0.110, 0.141, 0.137);
        m.far_isle = float3(0.761, 0.769, 0.741);
        m.near_isle = float3(0.427, 0.463, 0.455);
        m.haze = float3(0.957, 0.937, 0.894);
        m.foam = float3(0.984, 0.976, 0.949);
        m.sun_up = 150.00;
        m.sun_size = 46.00;
        m.halo = 0.25;
        m.clouds = 0.00;
        m.night = 0.00;
        m.mist = 1.00;
        m.path = 0.22;
    }
    return m;
}

// Like smoothstep, and it may also run downwards.
float art_step(float a, float b, float x) { float k = clamp((x - a) / (b - a), 0.0, 1.0); return k * k * (3.0 - 2.0 * k); }
float art_hash(float2 p) { // of whole numbers, in whole numbers, so that every card gives the same and cells meet without a seam
    uint h = uint(int(p.x + 4000.5)) * 2376512323u + uint(int(p.y + 4000.5)) * 3625334849u;
    h = (h ^ (h >> 15u)) * 739982445u; h = (h ^ (h >> 12u)) * 695872825u; h = h ^ (h >> 15u);
    return float(h & 65535u) / 65536.0;
}
float art_noise(float2 p) {
    float2 i = floor(p); float2 f = clamp(p - i, float2(0.0, 0.0), float2(1.0, 1.0)); float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(art_hash(i), art_hash(i + float2(1.0, 0.0)), u.x), lerp(art_hash(i + float2(0.0, 1.0)), art_hash(i + float2(1.0, 1.0)), u.x), u.y);
}
float art_cloud(float2 p0) {
    float2 p = p0; float a = 0.5; float s = 0.0;
    for (int i = 0; i < 4; i++) { s += a * art_noise(p); p = float2(p.x * 1.6 + p.y * 1.2, p.y * 1.6 - p.x * 1.2) + 7.3; a *= 0.5; }
    return s;
}

// The sky, from 0 at the horizon to 1 at the top.
float3 sea_sky(Mood m, float h) {
    float3 k = lerp(lerp(m.a, m.b, art_step(0.0, 0.16, h)), m.c, art_step(0.10, 0.42, h));
    return lerp(k, m.d, art_step(0.32, 0.95, h));
}
// Curtains of light: a wandering line, bright at its foot and drawn out upwards in fine rays.
float3 sea_aurora(float x, float y, float t) {
    float3 col = float3(0.0, 0.0, 0.0);
    for (int i = 0; i < 3; i++) {
        float k = float(i); float q = x * (1.0 + k * 0.23) + k * 3.7;
        float foot = 0.30 + k * 0.13 + 0.10 * sin(q * 1.9 + t * 0.11 + k) + 0.07 * sin(q * 4.3 - t * 0.17) + 0.05 * (art_noise(float2(q * 3.0, t * 0.10 + k * 5.0)) - 0.5);
        float up = y - foot; float long = 0.26 + 0.20 * art_noise(float2(q * 2.1 + 9.0, t * 0.13 + k));
        float rays = 0.45 + 1.35 * art_noise(float2(q * 26.0 + sin(up * 5.0) * 0.4, t * 0.35 + k * 9.0)) * art_noise(float2(q * 7.0 - t * 0.12, k * 4.0));
        float body = art_step(-0.018, 0.022, up) * exp(-max(up, 0.0) / long * 2.6) * rays * art_step(0.12, 0.55, art_noise(float2(q * 1.3 - t * 0.05, 2.0 + k * 6.0)));
        col += body * lerp(float3(0.16, 0.95, 0.62), float3(0.52, 0.28, 0.95), art_step(0.02, 0.34, up)) * (0.80 - k * 0.20);
    }
    return col;
}
// The slope of a few waves that travel in different directions, and their height. `near` lets the fine ones through.
float3 sea_waves(float2 p, float t, float near) {
    float2 s = float2(0.0, 0.0); float h = 0.0; float f = 1.0; float a = 0.5; float2 d = float2(0.35, 0.94); float2 q = p;
    for (int i = 0; i < 10; i++) {
        float w = exp2(-f * 0.10 / near); float x = dot(q, d) * f + t * (0.9 + 0.55 * sqrt(f)); float e = exp(sin(x) - 1.0);
        s += d * (e * cos(x) * a * f * w); h += e * a * w; q += d * (e * cos(x) * a * 0.42);
        f *= 1.47; a *= 0.70; d = float2(d.x * -0.737 - d.y * 0.675, d.x * 0.675 + d.y * -0.737);
    }
    return float3(s, h);
}
// p: pixels from the top left of a picture of this size. horizon and sun: parts of it. raft: the middle of its waterline and half its width, 0 without one. u: pixels in a unit.
float3 sea(float2 p, float2 size, float t, float horizon, float sun, float3 raft, float u, float mood) {
    Mood m = mood_of(floor(mood)); float low = frac(mood) * 2.0; // how far the sun is still below the water
    float hy = size.y * horizon; float3 col = float3(0.0, 0.0, 0.0);
    float2 sp = float2(size.x * sun, hy - lerp(min(m.sun_up * u, hy * 0.62), -(m.sun_size + 60.0) * u, low)); float x = p.x / u;
    if (p.y < hy) {
        float h = (hy - p.y) / hy; float y = (hy - p.y) / u; float ds = distance(p, sp) / u;
        col = sea_sky(m, h) + m.glow * (m.halo * (0.42 * exp(-ds / 105.0) + 0.10 * exp(-ds / 420.0)) * (1.0 - 0.75 * m.mist));
        if (m.night > 0.0) {
            float2 g = float2(x, y) / 13.0; float2 id = floor(g); float n = art_hash(id); float2 o = (float2(art_hash(id + 700.0), art_hash(id + 300.0)) - 0.5) * 0.7;
            float big = max(0.045 + 0.075 * frac(n * 37.0), 0.045 / u); float twinkle = 0.65 + 0.35 * sin(t * (0.8 + 2.0 * frac(n * 91.0)) + n * 60.0);
            col += float3(0.80, 0.88, 1.0) * (step(0.80, n) * art_step(big, big * 0.2, length(frac(g) - 0.5 - o)) * twinkle * art_step(0.08, 0.5, h));
            col += sea_aurora(x / 620.0, h * 1.02, t);
        }
        if (m.clouds > 0.0) {
            // Banks that lie flat and are lit from below.
            float2 cp = float2(x / 210.0 + t * 0.012, h * 7.5 * hy / (420.0 * u)) * float2(1.0, 1.5) + 3.1;
            float n = art_cloud(cp); float n2 = art_cloud(cp + float2(0.08, 0.32));
            float cover = art_step(0.50 - 0.24 * max(m.clouds - 1.0, 0.0), 0.72, n) * art_step(0.02, 0.20, h) * (1.0 - art_step(0.62, 0.98, h)) * min(m.clouds, 1.0);
            float lit = clamp(0.55 + (n - n2) * 5.0, 0.0, 1.0);
            col = lerp(col, lerp(m.shade, m.lit, lit) * lerp(1.0, 0.62, art_step(0.25, 0.8, h) * step(m.clouds, 1.0)), cover * 0.78);
        }
        col = lerp(col, m.sun * (1.0 - 0.10 * m.night * art_noise((p - sp) / (u * 7.0))), art_step(m.sun_size + 1.0 / u, m.sun_size - 1.0 / u, ds));
        // Islands, paler the farther they are.
        float soft = 0.6 / min(u, 1.0);
        float far = 26.0 * art_step(0.42, 0.8, art_noise(float2(x / 170.0 + 11.0, 2.0))) * (0.7 + 0.5 * art_cloud(float2(x / 34.0, 5.0)));
        float nigh = 46.0 * art_step(0.55, 0.95, art_noise(float2(x / 230.0 + 4.3, 9.0))) * (0.6 + 0.7 * art_cloud(float2(x / 22.0, 1.0)));
        col = lerp(col, m.far_isle, art_step(-soft, soft, far - y) * step(0.6, far) * 0.75);
        col = lerp(col, m.near_isle, art_step(-soft, soft, nigh - y) * step(0.6, nigh) * 0.9);
        if (m.mist > 0.5) {
            // Ink on paper: ranges behind ranges, each sunk in mist.
            for (int i = 0; i < 4; i++) {
                float k = float(i); float top = (150.0 - k * 34.0) * (0.35 + 0.95 * art_cloud(float2(x / (150.0 - k * 22.0) + k * 17.3, 3.0 + k))) * art_step(0.30, 0.75, art_noise(float2(x / (330.0 - k * 30.0) + k * 5.1, 8.0 + k)) + 0.14);
                float wet = 0.72 + 0.28 * art_cloud(float2(x / 26.0, y / 40.0 + k * 9.0));
                col = lerp(col, lerp(m.a, m.near_isle, (0.30 + 0.22 * k) * wet), art_step(-soft, soft, top - y) * art_step(0.0, 1.0, y / max(top, 1.0) * 1.1 + 0.05) * 0.92);
            }
        }
        col = lerp(col, m.haze, 0.55 * exp(-y / (7.0 + 26.0 * m.mist)));
    } else {
        float y = (p.y - hy) / u + 1.0; float z = 210.0 / y; // farther up the picture is farther away
        float2 q = float2((p.x - size.x * 0.5) / u * z / 62.0, z * 9.0);
        float near = clamp((y * y / 30000.0 + y / 700.0) * min(u, 1.0), 0.02, 3.5); float3 w = sea_waves(q, t, near);
        float3 n = normalize(float3(-w.x * 0.42, 1.0, -w.y * 0.42));
        float3 v = normalize(float3((p.x - size.x * 0.5) / (900.0 * u), 0.20 + y / 620.0, 1.0));
        float mirror = 0.04 + 0.96 * pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 4.0);
        float up = clamp(0.12 + y / 420.0 + w.y * 0.16 + n.x * 0.2, 0.0, 1.0);
        col = lerp(lerp(m.deep, m.deep2, art_step(20.0, 330.0, y)) + m.shine * (art_step(0.65, 1.9, w.z) * 0.8), sea_sky(m, up), clamp(mirror * 1.05, 0.0, 0.92));
        // The path of the light, broken up by the waves.
        float dx = (p.x - sp.x) / (u * (30.0 + y * 0.30)); float glint = m.path * (1.0 - low) * exp(-dx * dx) * art_step(0.34, 0.95, w.x * 0.40 - w.y * 0.55 + 0.30 + 0.45 * exp(-y / 34.0));
        col += lerp(m.sun, m.glow, 0.6) * (glint * (0.85 * exp(-y / 260.0) + 0.12));
        if (m.night > 0.0) { col += sea_aurora(x / 620.0 + w.x * 0.03, y / 330.0 + 0.10, t) * 0.30; }
        col = lerp(col, m.foam, art_step(1.35, 1.75, w.z + 0.45 * (art_noise(q * 5.0 + t * 0.3) - 0.5)) * art_step(60.0, 260.0, y) * 0.35);
        if (raft.z != 0.0) { // less than nothing: some other thing floats there
            float2 e = (p - raft.xy) / abs(raft.z); float real = step(0.0, raft.z); float wob = w.x * 0.05;
            // Its reflection, with the sails in it, and the foam around the logs.
            float r = e.y / 0.95; float body = art_step(1.03, 0.90, abs(e.x + wob)) * art_step(0.26, 0.05, e.y) * step(-0.05, e.y);
            col = lerp(col, m.deep2 * 0.55 + float3(0.10, 0.07, 0.03), body * 0.72);
            float sail = art_step(0.0, 0.06, 0.60 * (1.0 - r) - abs(e.x + wob * 1.6 - 0.12 * (1.0 - r))) * art_step(0.16, 0.30, e.y) * art_step(0.98, 0.30, e.y);
            col = lerp(col, lerp(float3(0.90, 0.80, 0.70), float3(0.93, 0.40, 0.24), art_step(-0.03, 0.03, e.x + wob * 1.6 + 0.02)), sail * real * (0.34 - 0.20 * m.night) * (0.55 + 0.45 * sin(e.y * 46.0 + t * 2.2 + w.x * 1.5)));
            if (m.night > 0.0) { // the lantern, in the water
                float2 l = (e - float2(0.90 + wob * 2.0, 0.42)) * float2(9.0, 2.4);
                col += float3(1.0, 0.66, 0.25) * (exp(-dot(l, l)) * step(0.0, e.y) * real * (0.45 + 0.35 * sin(e.y * 40.0 + t * 2.0 + w.x)));
            }
            float ring = abs(length(float2(e.x, (e.y - 0.015) * 7.5)) - 1.05 - 0.05 * sin(t * 1.3)); float bits = art_noise(float2(e.x * 13.0 - t * 0.5, e.y * 60.0 + t * 0.2));
            col = lerp(col, m.foam, art_step(0.16, 0.0, ring) * art_step(0.25, 0.75, bits) * step(-0.03, e.y) * 0.8);
        }
        col = lerp(col, m.haze, 0.45 * exp(-y / (9.0 + 40.0 * m.mist)));
    }
    return clamp(col, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
}

// A person without a picture: a glass ball with currents of colour in it. q: from the middle, 1 at the edge.
float3 marble(float2 q, float t, float seed, float3 base, float3 bright, float3 dark) {
    float r2 = min(dot(q, q), 1.0); float2 bulge = q * (0.62 + 0.38 * r2);
    float2 v = bulge * 1.35 + float2(seed * 17.3, seed * 9.1);
    float a = art_cloud(v + float2(t * 0.10, t * 0.05)); float b = art_cloud(v * 1.2 + float2(a * 2.2 - t * 0.07, a * 1.7 + 3.1));
    float c = art_cloud(v * 1.7 + float2(b * 2.0, 5.2 - b * 1.6 + t * 0.06));
    float3 col = lerp(base, bright, art_step(0.42, 0.78, b) * 0.85);
    col = lerp(col, dark, art_step(0.52, 0.80, c) * 0.62);
    float vein = abs(frac(b * 3.0 + a) - 0.5); col += (bright - base * 0.4) * (art_step(0.10, 0.0, vein) * 0.22);
    col = lerp(col, base, 0.62 * exp(-r2 * 2.4)); // quiet behind the letters
    col *= 1.06 - 0.36 * r2 * r2;
    // Light from the upper left, and what the ball gathers at the far side.
    float2 l = q - float2(-0.36, -0.46); col += float3(1.0, 1.0, 1.0) * (0.50 * exp(-dot(l, l) * 13.0));
    float2 e = q - float2(0.42, 0.52); col += bright * (0.26 * exp(-dot(e, e) * 5.0));
    return clamp(col, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
}

// The app's own mark, the size of a tile: behind the raft there are the sky, the sun and a wave, before it another one.
float mark_wave(float x, float base, float high, float turn, float rate) { return base + high * (sin((x * rate + turn) * 6.2831853) + 0.28 * sin((x * rate * 2.0 + turn * 1.7) * 6.2831853)); }
float4 mark(float2 p, float px, float t, float front) {
    float foam = max(0.011, px * 0.8);
    if (front > 0.5) {
        float e = mark_wave(p.x, 0.815, 0.026, 0.05 + t * 0.10, 1.25); float y = p.y - e;
        float3 c = lerp(float3(0.216, 0.722, 0.667), float3(0.047, 0.290, 0.302), pow(clamp(y / 0.19, 0.0, 1.0), 0.7));
        c = lerp(c, float3(0.92, 1.0, 0.965), exp(-(y - foam) * (y - foam) / (foam * foam)) * 0.95); return float4(c, clamp(y / px + 0.5, 0.0, 1.0));
    }
    float h = p.y + 0.02 * sin(p.x * 4.0);
    float3 col = lerp(lerp(float3(0.051, 0.267, 0.278), float3(0.169, 0.490, 0.475), art_step(0.0, 0.30, h)), lerp(float3(0.949, 0.522, 0.373), float3(1.0, 0.749, 0.471), art_step(0.50, 0.66, h)), art_step(0.30, 0.50, h));
    float d = distance(p, float2(0.665, 0.42 + 0.008 * sin(t * 0.7))); col += float3(1.0, 0.69, 0.376) * (0.55 * exp(-pow(d / 0.20, 1.4)) + 0.12 * exp(-d / 0.35));
    col = lerp(col, lerp(float3(1.0, 0.953, 0.788), float3(1.0, 0.812, 0.471), clamp((p.y - 0.25) / 0.45, 0.0, 1.0)), clamp((0.255 - d) / px + 0.5, 0.0, 1.0));
    float y = p.y - mark_wave(p.x, 0.69, 0.018, 0.62 - t * 0.07, 1.1); float3 c = lerp(lerp(float3(0.184, 0.620, 0.588), float3(0.082, 0.376, 0.369), clamp(y / 0.31, 0.0, 1.0)), float3(0.75, 0.953, 0.902), exp(-(y - foam) * (y - foam) / (foam * foam)) * 0.8);
    return float4(lerp(col, c, clamp(y / px + 0.5, 0.0, 1.0)), 1.0);
}

// What lies on a canvas: strokes, shapes and its dotted ground. All in pixels from the corner of the quad.
// The way from the middle of a stroke, a piece of a curve that bends gently, and how far along it that is, from 0 to 1.
float2 art_near(float2 p, float2 a, float2 c, float2 b) {
    float2 d1 = (c - a) * 2.0; float2 d2 = a - c * 2.0 + b; float2 ab = b - a;
    float t = clamp(dot(p - a, ab) / max(dot(ab, ab), 0.0001), 0.0, 1.0);
    if (dot(d2, d2) > 0.04) {
        for (int i = 0; i < 3; i++) {
            float2 q = a + (d1 + d2 * t) * t - p; float2 v = d1 + d2 * (2.0 * t);
            t = clamp(t - dot(q, v) / max(dot(v, v) + max(dot(q, d2) * 2.0, 0.0), 0.0001), 0.0, 1.0);
        }
    }
    return float2(length(a + (d1 + d2 * t) * t - p), t);
}
// Turns a line into dashes with round ends, or dots when the length is below 0. At: how far along, d: how far beside it.
float art_dash(float at, float d, float long, float wide) {
    if (abs(long) < 0.01) { return d; }
    float s = abs(long); float m = abs(at - s * floor(at / s + 0.5));
    return length(float2(max(m - max(long, 0.0) * 0.2, 0.0), d));
}
float2 art_corner(float k, int i) {
    if (k < 1.5) { if (i == 0) { return float2(0.5, 0.0); } if (i == 1) { return float2(1.0, 0.5); } if (i == 2) { return float2(0.5, 1.0); } return float2(0.0, 0.5); }
    if (k < 2.5) { if (i == 0) { return float2(0.5, 0.0); } if (i == 1) { return float2(1.0, 1.0); } return float2(0.0, 1.0); }
    if (i == 0) { return float2(0.22, 0.0); } if (i == 1) { return float2(0.78, 0.0); } if (i == 2) { return float2(1.0, 0.5); } if (i == 3) { return float2(0.78, 1.0); } if (i == 4) { return float2(0.22, 1.0); } return float2(0.0, 0.5);
}
// An oval (0), diamond (1), triangle (2) or hexagon (3): how far outside its edge, and how far along that edge.
float2 art_shape(float2 p0, float2 size0, float k, float round0) {
    float2 p = p0 - 0.5; float2 size = max(size0 - 1.0, float2(1.0, 1.0)); float2 h = size * 0.5; float2 q = p - h;
    if (k < 0.5) {
        float k0 = length(q / h); float k1 = length(q / (h * h));
        if (k0 < 0.05) { return float2(-min(h.x, h.y), 0.0); }
        return float2(k0 * (k0 - 1.0) / max(k1, 0.000001), atan2(q.y / h.y, q.x / h.x) * (h.x + h.y) * 0.5);
    }
    float2 mid = h; float inner = h.x * h.y / length(h); int n = 4;
    if (k > 1.5) {
        n = 3; float s = length(float2(h.x, size.y)); inner = size.x * size.y / (size.x + 2.0 * s); mid = float2(h.x, size.y - inner);
        if (k > 2.5) { n = 6; float2 e = float2(0.22 * size.x, h.y); inner = min(h.y, h.x * h.y / length(e)); mid = h; }
    }
    float r = min(round0, inner * 0.6); float k1 = 1.0 - r / inner;
    float best = 1000000.0; float out_of = -1000000.0; float along = 0.0; float at = 0.0;
    float2 a = mid + (art_corner(k, n - 1) * size - mid) * k1;
    for (int i = 0; i < n; i++) {
        float2 b = mid + (art_corner(k, i) * size - mid) * k1; float2 e = b - a; float l = max(length(e), 0.001);
        float t = clamp(dot(p - a, e) / (l * l), 0.0, 1.0); float d = length(p - a - e * t);
        if (d < best) { best = d; at = along + t * l; }
        out_of = max(out_of, dot(p - a, float2(e.y, -e.x)) / l); along += l; a = b;
    }
    return float2(best * sign(out_of) - r, at);
}
float4 art_board(float2 p, float2 size, float k, float4 n0, float4 n1, float n2, float4 solid) {
    if (k < 3.5) {
        float2 g = art_near(p, n0.xy, n0.zw, n1.xy); float long = (length(n0.zw - n0.xy) + length(n1.xy - n0.zw) + length(n1.xy - n0.xy)) * 0.5;
        return float4(solid.rgb, solid.a * clamp(n1.z * 0.5 + 0.5 - art_dash(n2 + g.y * long, g.x, n1.w, n1.z), 0.0, 1.0));
    }
    if (k < 4.5) {
        float2 g = art_shape(p, size, n0.x, n0.z); float mid = n0.y * 0.5;
        float edge = clamp(mid + 0.5 - art_dash(g.y, abs(g.x + mid), n0.w, n0.y), 0.0, 1.0) * n1.w * step(0.01, n0.y);
        float body = solid.a * clamp(0.5 - g.x, 0.0, 1.0) * (1.0 - edge); float a = body + edge;
        return float4((solid.rgb * body + n1.rgb * edge) / max(a, 0.0001), a);
    }
    float2 q = (p - n0.xy) / n0.z; float d = length((q - floor(q + 0.5)) * n0.z);
    return float4(solid.rgb, solid.a * clamp(n0.w + 0.5 - d, 0.0, 1.0));
}

// What the app asked for, see art.rs. p: from the top left corner, size: of the box, k: which art, n0 to n2: its numbers, solid: its colour.
float4 art(float2 p, float2 size, float t, float k, float4 n0, float4 n1, float n2, float4 solid) {
    if (k < 0.5) {
        float3 col = sea(p, size, t, n0.x, n0.y, float3(n2, n1.x, n1.y), n0.z, n1.z);
        return float4(lerp(solid.rgb, col * n1.w, art_step(0.0, 1.0, p.y / size.y / max(n0.w, 0.001))), solid.a);
    }
    if (k > 2.5) { return art_board(p, size, k, n0, n1, n2, solid); }
    float2 q = (p - size * 0.5) / (size.x * 0.5); float px = 2.0 / size.x;
    if (k < 1.5) { return float4(marble(q, t * n2, n0.x, solid.rgb, n0.yzw, n1.xyz), solid.a); }
    float4 c = mark(p / size, 1.0 / size.x, t, n0.x); return float4(c.rgb, c.a * solid.a);
}
float4 art_fragment(QuadFragmentInput input): SV_Target {
    Quad quad = quads[input.quad_id];
    Background b = quad.background;
    Hsla n0 = b.colors[0].color;
    Hsla n1 = b.colors[1].color;
    float4 c = art(input.position.xy - quad.bounds.origin, quad.bounds.size, art_time + b.gradient_angle_or_pattern_height, b.colors[1].percentage, float4(n0.h, n0.s, n0.l, n0.a), float4(n1.h, n1.s, n1.l, n1.a), b.colors[0].percentage, input.background.color0);
    float grain = dither_offset(input.position.xy) / 255.0;
    float cover = saturate(0.5 - quad_sdf(input.position.xy, quad.bounds, quad.corner_radii));
    return float4(saturate(c.rgb + grain), c.a * cover);
}
// --- end of art --- //
