//! Tier 1 mirrors test_image_max_texture_size.c: the default, the set/get
//! round trips and the boundaries, including the full-width `UINT32_MAX`.

use obs_graphics::image_max_size;

#[test]
fn test_image_max_texture_size_cached_limit() {
    // The C static starts at zero: no known limit until a device publishes one.
    assert_eq!(image_max_size::get(), 0);
    let limits = [1, 7, 8192, 16384, u32::MAX, 0];
    for size in limits {
        image_max_size::set(size);
        assert_eq!(image_max_size::get(), size);
        // Loading the callback repeatedly must not consume or change it.
        assert_eq!(image_max_size::get(), size);
    }
}
