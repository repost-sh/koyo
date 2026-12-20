//! Turns `themes.txt`, which `script/themes` writes, into the catalogue the crate includes: one
//! `Theme` for each of its sections, in its order, and the two Koyo starts on; and `credits.txt`
//! with `licences/<key>.txt` into its credits, one `Credit` for each source the themes come from.
//! A section that lacks a colour, names one that isn't `#rrggbb`, says an appearance other than
//! dark or light, or names a credit there's none of fails the build, saying where.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// The themes Koyo starts on, in the dark appearance and in the light.
const DEFAULT_DARK: &str = "andromeda-default";
const DEFAULT_LIGHT: &str = "kanso-pearl";

/// The colours of a section, by their names in `themes.txt`, in the order `Colors` keeps them.
const COLOURS: [(&str, &str); 7] = [
    ("background", "background"),
    ("foreground", "foreground"),
    ("cursor-color", "cursor"),
    ("cursor-text", "cursor_text"),
    ("selection-background", "selection_background"),
    ("selection-foreground", "selection_foreground"),
    ("accent", "accent"),
];

struct Section {
    id: String,
    fields: BTreeMap<String, String>,
    palette: BTreeMap<u8, String>,
}

fn main() -> Result<(), String> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("themes.txt");
    println!("cargo:rerun-if-changed={}", source.display());
    let text = std::fs::read_to_string(&source).map_err(|error| format!("themes.txt: {error}"))?;
    let sections = sections(&text)?;
    let (mut code, keys) = credits(Path::new(env!("CARGO_MANIFEST_DIR")))?;
    if let Some(section) = (sections.iter()).find(|section| {
        (section.fields.get("credit")).is_none_or(|credit| !keys.contains(credit))
    }) {
        return Err(format!("themes.txt [{}] names no credit credits.txt has", section.id));
    }
    write!(code, 
        "/// Every theme, in the order `themes.txt` lists them: the dark ones, then the light.\n\
         pub static ALL: [Theme; {}] = [\n",
        sections.len()
    )
    .map_err(|e| e.to_string())?;
    for section in &sections {
        code.push_str(&theme(section)?);
    }
    code.push_str("];\n");
    for (name, id) in [("DEFAULT_DARK", DEFAULT_DARK), ("DEFAULT_LIGHT", DEFAULT_LIGHT)] {
        let index = (sections.iter())
            .position(|section| section.id == id)
            .ok_or_else(|| format!("themes.txt has no {id}, which Koyo starts on"))?;
        writeln!(code, "/// The theme Koyo starts on: `{id}`.").map_err(|e| e.to_string())?;
        writeln!(code, "pub static {name}: &Theme = &ALL[{index}];").map_err(|e| e.to_string())?;
    }
    let out = std::env::var("OUT_DIR").map_err(|error| format!("OUT_DIR: {error}"))?;
    std::fs::write(Path::new(&out).join("themes.rs"), code)
        .map_err(|error| format!("writing the catalogue: {error}"))
}

/// The credits of `crate_dir`'s `credits.txt`, each with its licence's text from
/// `licences/<key>.txt`, as the code of `CREDITS`, and their keys.
fn credits(crate_dir: &Path) -> Result<(String, Vec<String>), String> {
    let manifest = crate_dir.join("credits.txt");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rerun-if-changed={}", crate_dir.join("licences").display());
    let text = std::fs::read_to_string(&manifest).map_err(|error| format!("credits.txt: {error}"))?;
    let sections = sections(&text)?;
    let mut code = format!(
        "/// Whose work the themes are: every source they come from, in `credits.txt`'s order.\n\
         pub static CREDITS: [Credit; {}] = [\n",
        sections.len()
    );
    for section in &sections {
        let key = &section.id;
        let field = |name: &str| {
            (section.fields.get(name)).ok_or_else(|| format!("credits.txt [{key}] has no {name}"))
        };
        let licence = crate_dir.join("licences").join(format!("{key}.txt"));
        let words = std::fs::read_to_string(&licence)
            .map_err(|error| format!("{}: {error}", licence.display()))?;
        writeln!(
            code,
            "    Credit {{ key: {key:?}, name: {:?}, repo: {:?}, licence: {:?}, note: {:?}, text: {:?} }},",
            field("name")?,
            field("repo")?,
            field("licence")?,
            section.fields.get("note").map_or("", String::as_str),
            words.trim_end(),
        )
        .map_err(|e| e.to_string())?;
    }
    code.push_str("];\n");
    Ok((code, sections.into_iter().map(|section| section.id).collect()))
}

/// The sections of `text`, each `[id]` and the `key = value` lines under it; `#` starts a line
/// that says nothing to the build.
fn sections(text: &str) -> Result<Vec<Section>, String> {
    let mut sections: Vec<Section> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = || format!("themes.txt:{}", number + 1);
        if let Some(id) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            sections.push(Section {
                id: id.to_owned(),
                fields: BTreeMap::new(),
                palette: BTreeMap::new(),
            });
            continue;
        }
        let section = sections.last_mut().ok_or_else(|| format!("{}: before any [theme]", at()))?;
        let (key, value) = line
            .split_once('=')
            .map(|(key, value)| (key.trim(), value.trim()))
            .ok_or_else(|| format!("{}: no `key = value`", at()))?;
        if key == "palette" {
            let (index, colour) = value
                .split_once('=')
                .ok_or_else(|| format!("{}: a palette entry is `index=#rrggbb`", at()))?;
            let index = index
                .parse()
                .map_err(|error| format!("{}: palette index {index}: {error}", at()))?;
            section.palette.insert(index, colour.to_owned());
        } else {
            section.fields.insert(key.to_owned(), value.to_owned());
        }
    }
    Ok(sections)
}

/// The `Theme` literal of `section`.
fn theme(section: &Section) -> Result<String, String> {
    let id = &section.id;
    let field = |key: &str| {
        (section.fields.get(key)).ok_or_else(|| format!("themes.txt [{id}] has no {key}"))
    };
    let dark = match field("appearance")?.as_str() {
        "dark" => true,
        "light" => false,
        other => return Err(format!("themes.txt [{id}]: appearance {other}")),
    };
    let mut colours = String::new();
    for (key, name) in COLOURS {
        write!(colours, "{name}: {}, ", rgb(id, field(key)?)?).map_err(|e| e.to_string())?;
    }
    let palette = (0..16)
        .map(|index| {
            let colour = (section.palette.get(&index))
                .ok_or_else(|| format!("themes.txt [{id}] has no palette entry {index}"))?;
            rgb(id, colour)
        })
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    Ok(format!(
        "    Theme {{ id: {id:?}, name: {:?}, family: {:?}, variant: {:?}, credit: {:?}, dark: {dark}, colors: Colors {{ {colours}palette: [{palette}] }} }},\n",
        field("name")?,
        field("family")?,
        field("variant")?,
        field("credit")?,
    ))
}

/// `colour`, `#rrggbb`, as the `[r, g, b]` literal it is.
fn rgb(id: &str, colour: &str) -> Result<String, String> {
    let digits = colour
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| format!("themes.txt [{id}]: {colour} is no #rrggbb colour"))?;
    let byte = |at: usize| format!("0x{}", &digits[at..at + 2]);
    Ok(format!("[{}, {}, {}]", byte(0), byte(2), byte(4)))
}
