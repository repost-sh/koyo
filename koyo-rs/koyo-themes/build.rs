//! Turns `themes.txt`, which `script/themes` writes, into the catalogue the crate includes: one
//! `Theme` for each of its sections, in its order, and the two Koyo starts on. A section that
//! lacks a colour, names one that isn't `#rrggbb`, or says an appearance other than dark or light
//! fails the build, saying where.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// The themes Koyo starts on, in the dark appearance and in the light.
const DEFAULT_DARK: &str = "ayu-dark";
const DEFAULT_LIGHT: &str = "ayu-light";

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
    let mut code = format!(
        "/// Every theme, in the order `themes.txt` lists them: the dark ones, then the light.\n\
         pub static ALL: [Theme; {}] = [\n",
        sections.len()
    );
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
        "    Theme {{ id: {id:?}, name: {:?}, family: {:?}, variant: {:?}, dark: {dark}, colors: Colors {{ {colours}palette: [{palette}] }} }},\n",
        field("name")?,
        field("family")?,
        field("variant")?,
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
