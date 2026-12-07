//! Shile's logo (docs/shile-logo), drawn as a picture in its own colours (unlike the icons, which
//! take one colour). Two sizes are bundled so it stays crisp: 32 px for small use, 64 px above.

use std::sync::{Arc, LazyLock};

use gpui::{Image, ImageFormat, Img, Pixels, Styled as _, img, px};

static SMALL: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../assets/logo/shile-logo-32.png").to_vec(),
    ))
});

static LARGE: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../assets/logo/shile-logo-64.png").to_vec(),
    ))
});

/// The logo, `size` square on screen. `device_size` is the same size in the screen's own pixels
/// (with Windows' display scaling), which picks the picture to draw from.
pub fn render(size: Pixels, device_size: Pixels) -> Img {
    let source = if device_size <= px(32.) {
        &SMALL
    } else {
        &LARGE
    };
    img(Arc::clone(source)).flex_none().size(size)
}
