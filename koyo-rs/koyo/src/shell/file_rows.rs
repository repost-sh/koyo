//! How a file is named wherever Koyo lists or links one: its icon by what its name says it
//! holds, its name, the two side by side, and a palette's row of them.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::{
    Div, ElementId, FontWeight, IntoElement, ParentElement as _, SharedString, Stateful,
    Styled as _, div, px,
};

use super::{ellipsized, icon, row};
use crate::theme::Palette;

/// A palette's row height: tighter than the sidebar's, as a palette shows many.
pub const ROW: f32 = 24.;

/// The icon beside a file's name, by what its name says it holds.
pub fn file_icon(name: &str) -> IconName {
    match name {
        "Cargo.lock" | "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" | "Gemfile.lock"
        | "poetry.lock" | "bun.lockb" | "flake.lock" => return IconName::FileLock,
        "Dockerfile" | "Containerfile" => return IconName::Container,
        "Makefile" | "makefile" | "GNUmakefile" | "Justfile" | "justfile" => {
            return IconName::FileTerminal;
        }
        "LICENSE" | "LICENCE" | "COPYING" => return IconName::FileBadge,
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".editorconfig" | ".env" => {
            return IconName::FileCog;
        }
        _ => {}
    }
    let mut buffer = [0; 8];
    let extension = (name.rsplit_once('.'))
        .and_then(|(_, extension)| buffer.get_mut(..extension.len()).map(|to| (to, extension)))
        .and_then(|(to, extension)| {
            to.copy_from_slice(extension.as_bytes());
            to.make_ascii_lowercase();
            std::str::from_utf8(to).ok()
        });
    match extension {
        Some(
            "rs" | "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "py" | "go" | "c"
            | "h" | "cc" | "cpp" | "cxx" | "hpp" | "java" | "kt" | "kts" | "swift" | "rb" | "zig"
            | "lua" | "php" | "cs" | "scala" | "ex" | "exs" | "hs" | "ml" | "dart" | "vue"
            | "svelte" | "astro" | "html" | "htm" | "css" | "scss" | "sass" | "less" | "graphql"
            | "gql" | "proto",
        ) => IconName::FileCode,
        Some("json" | "jsonc" | "json5") => IconName::FileBraces,
        Some("toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "env" | "plist" | "xml") => {
            IconName::FileCog
        }
        Some("md" | "mdx" | "markdown" | "txt" | "rst" | "adoc") => IconName::FileText,
        Some("sh" | "bash" | "zsh" | "fish" | "ps1" | "bat") => IconName::FileTerminal,
        Some(
            "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico" | "icns" | "bmp" | "tiff"
            | "avif" | "heic",
        ) => IconName::FileImage,
        Some("zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst") => {
            IconName::FileArchive
        }
        Some("mp3" | "wav" | "flac" | "ogg" | "m4a") => IconName::FileMusic,
        Some("mp4" | "mov" | "mkv" | "webm" | "avi") => IconName::FileVideoCamera,
        Some("csv" | "tsv" | "xlsx" | "xls") => IconName::FileSpreadsheet,
        Some("lock") => IconName::FileLock,
        Some("diff" | "patch") => IconName::FileDiff,
        Some("key" | "pem" | "crt" | "cer" | "p12") => IconName::FileKey,
        Some("sql" | "db" | "sqlite") => IconName::Database,
        Some("ttf" | "otf" | "woff" | "woff2") => IconName::FileType,
        _ => IconName::File,
    }
}

/// A file's name, as its tab shows it: the whole path when it has none.
pub fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// `path` as a checkout's files are named: relative to the checkout at `root`, or whole
/// outside it.
pub fn relative(root: &Path, path: &Path) -> SharedString {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative.display().to_string().into()
}

/// A file named: its icon, dimmed, `size` big, and its `name` beside it. The palettes' rows
/// and a link to a file in a chat each draw one.
pub fn file_label(file: IconName, size: f32, name: impl IntoElement, p: Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1p5()
        .min_w_0()
        .child(icon(file, size).flex_shrink_0().text_color(p.muted))
        .child(name)
}

/// A row that names a file, as the palettes list them: its icon, its `name` in bold and its
/// `folder` dimmed after it, with room for what the caller adds after that.
pub fn file_row(
    id: impl Into<ElementId>,
    selected: bool,
    file: IconName,
    name: impl IntoElement,
    folder: impl IntoElement,
    p: Palette,
) -> Stateful<Div> {
    let name = div().font_weight(FontWeight::SEMIBOLD).child(name);
    row(id, selected, p)
        .w_full()
        .h(px(ROW))
        .gap_1p5()
        .rounded(px(5.))
        .child(file_label(file, 14., name, p).flex_shrink_0())
        .child(ellipsized(folder).flex_1().text_color(p.muted))
}

#[cfg(test)]
mod tests {
    use gpui_kit::assets::IconName;

    use super::file_icon;

    #[test]
    fn files_are_told_apart_by_name() {
        assert_eq!(file_icon("lib.rs"), IconName::FileCode);
        assert_eq!(file_icon("Cargo.lock"), IconName::FileLock);
        assert_eq!(file_icon("README.md"), IconName::FileText);
        assert_eq!(file_icon("logo.PNG"), IconName::FileImage);
        assert_eq!(file_icon("Makefile"), IconName::FileTerminal);
        assert_eq!(file_icon("noextension"), IconName::File);
    }
}
