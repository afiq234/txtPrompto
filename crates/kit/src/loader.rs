//! What to watch while something loads: a golden fox running round, reading
//! or curling up to sleep, or holding still.

use std::sync::{Arc, LazyLock};

use gpui_kit::{
    component::{Sizable, spinner::Spinner},
    prelude::*,
    *,
};

use crate::ActivePalette;

/// Only the fox is drawn: the rest is clear.
static FOX: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(ImageFormat::Webp, include_bytes!("../../../assets/loading/fox.webp").to_vec()))
});
/// The fox with an open book, turning page after page.
static FOX_READING: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(ImageFormat::Webp, include_bytes!("../../../assets/loading/fox-reading.webp").to_vec()))
});
/// The fox curling up to sleep, and waking again.
static FOX_SLEEPING: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(ImageFormat::Webp, include_bytes!("../../../assets/loading/fox-sleeping.webp").to_vec()))
});
/// The running fox at rest, in the middle of its picture.
static FOX_STILL: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../../assets/loading/fox-still.png").to_vec()))
});

/// How much should move while loading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// The fox, running round.
    #[default]
    Fox,
    /// A plain spinner.
    Spinner,
    /// The fox, holding still.
    Still,
    /// The fox with an open book, turning page after page.
    Reading,
    /// The fox curling up to sleep, and waking again.
    Sleeping,
}

/// Shows that something is on its way.
#[derive(IntoElement)]
pub struct Loader {
    id: ElementId,
    size: Pixels,
    motion: Motion,
    label: SharedString,
    caption: bool,
}

impl Loader {
    /// `label` says what is loading, to people and to screen readers.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), size: px(160.0), motion: Motion::default(), label: label.into(), caption: true }
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub fn motion(mut self, motion: Motion) -> Self {
        self.motion = motion;
        self
    }

    /// Leave the words out of sight, for small places.
    pub fn bare(mut self) -> Self {
        self.caption = false;
        self
    }
}

impl RenderOnce for Loader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let (small, muted, side) = (p.small(), p.muted, self.size);
        let picture = |image: &LazyLock<Arc<Image>>| img(ImageSource::Image((*image).clone())).size(side);
        let picture = match self.motion {
            Motion::Spinner => Spinner::new().with_size(side.min(px(32.0))).color(p.accent).into_any_element(),
            Motion::Still => picture(&FOX_STILL).into_any_element(),
            // Without an id an image keeps no state, so it never leaves its first frame.
            Motion::Fox => picture(&FOX).id("fox").into_any_element(),
            Motion::Reading => picture(&FOX_READING).id("fox-reading").into_any_element(),
            Motion::Sleeping => picture(&FOX_SLEEPING).id("fox-sleeping").into_any_element(),
        };
        div()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(self.label.clone())
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(picture)
            .when(self.caption, |s| s.child(div().text_size(small).text_color(muted).child(self.label)))
    }
}
