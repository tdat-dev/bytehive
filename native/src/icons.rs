//! The icons the app draws, embedded here: gpui-kit's bundled assets carry only
//! part of Lucide, and a missing path paints nothing with no error.

use std::borrow::Cow;

use anyhow::Result;
use gpui_kit::{AssetSource, SharedString};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[$((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*];
    };
}

icons!(
    "kb-due",
    "kb-checklist",
    "kb-desc",
    "kb-trash",
    "kb-swatch-on",
    "kb-box",
    "kb-close",
    "ft-file",
    "ft-doc",
    "ft-code",
    "ft-markup",
    "ft-braces",
    "ft-hash",
    "ft-gear",
    "ft-term",
    "ft-image",
    "ft-lock",
    "ft-git",
    "ft-db",
    "ft-dir",
    "ft-dir-open",
    "refresh",
    "collapse",
    "eye",
    "hide-panel",
    "back",
    "check",
    "chev-down",
    "folder",
    "chev",
    "chev-open",
    "chevron-down",
    "chevron-up",
    "arrow-up",
    "arrow-down",
    "panel-left",
    "panel-right",
    "plus",
    "sun",
    "moon",
    "copy",
    "reply",
    "pin",
    "user-plus",
    "hash",
    "sliders-horizontal",
    "diamond",
    "dots",
    "focus",
    "grid",
    "home",
    "sessions",
    "memory",
    "chevron-right",
    "circle-question-mark",
    "ellipsis",
    "history",
    "house",
    "layout-grid",
    "minus",
    "notebook-text",
    "prompt",
    "pencil",
    "rectangle-horizontal",
    "rotate-ccw",
    "search",
    "settings",
    "square",
    "x",
);

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS.iter().find(|(name, _)| *name == path).map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS.iter().map(|(name, _)| SharedString::from(*name)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::Icons;
    use gpui_kit::AssetSource;

    #[test]
    fn workspace_chrome_svg_icons_are_embedded_and_valid() {
        let required = [
            "sun",
            "moon",
            "panel-left",
            "panel-right",
            "copy",
            "reply",
            "pin",
            "kb-trash",
            "check",
            "plus",
            "user-plus",
            "hash",
            "sliders-horizontal",
            "arrow-up",
            "ellipsis",
            "search",
            "sessions",
            "settings",
        ];
        for name in required {
            let path = format!("icons/{name}.svg");
            let bytes = Icons.load(&path).expect("asset lookup").unwrap_or_else(|| panic!("missing icon: {path}"));
            let text = std::str::from_utf8(&bytes).expect("utf8 svg");
            assert!(text.contains("<svg"), "invalid svg payload for {path}");
        }
    }
}
