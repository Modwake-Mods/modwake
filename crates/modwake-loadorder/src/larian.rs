//! Baldur's Gate 3 load orders: `modsettings.lsx` and the `meta.lsx` each
//! `.pak` mod carries. The package layout follows Norbyte's LSLib (MIT).

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

use modwake_install::xml::{self, Element};

const SIGNATURE: &[u8; 4] = b"LSPK";
const NAME_LEN: usize = 256;
const MAX_LIST: usize = 128 * 1024 * 1024;
const MAX_META: usize = 4 * 1024 * 1024;

/// Modules of the game itself that `modsettings.lsx` may name.
const CAMPAIGNS: &[&str] = &[
    "991c9c7a-fb80-40cb-8f0d-b92d4e80e9b1", // Gustav
    "28ac9ce2-2aba-8cda-b3b5-6e922f71b6b8", // GustavDev
    "cb555efe-2d9e-131f-8195-a89329d218ea", // GustavX
];

/// What mods list as dependencies although the game always has them.
const BUILT_IN: &[&str] = &[
    "Gustav",
    "GustavDev",
    "GustavX",
    "Shared",
    "SharedDev",
    "Honour",
    "HonourX",
    "FW3",
    "MainUI",
    "ModBrowser",
    "CrossplayUI",
    "PhotoMode",
    "Engine",
    "Game",
];

/// A module as `modsettings.lsx` and `meta.lsx` describe it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Module {
    pub uuid: String,
    pub name: String,
    pub folder: String,
    pub md5: String,
    pub publish_handle: String,
    pub version: String,
}

impl Module {
    pub fn is_campaign(&self) -> bool {
        CAMPAIGNS.iter().any(|id| id.eq_ignore_ascii_case(&self.uuid))
    }
}

/// The module of a mod, with the modules it needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PakMeta {
    pub module: Module,
    pub dependencies: Vec<Module>,
}

fn bad(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn u32_at(bytes: &[u8], at: usize) -> io::Result<u32> {
    let part = bytes.get(at..at + 4).ok_or_else(|| bad("cut short"))?;
    Ok(u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
}

fn u64_at(bytes: &[u8], at: usize) -> io::Result<u64> {
    Ok(u64::from(u32_at(bytes, at)?) | u64::from(u32_at(bytes, at + 4)?) << 32)
}

struct Entry {
    offset: u64,
    part: u32,
    method: u8,
    packed: usize,
    size: usize,
}

/// Reads the `meta.lsx` of a mod package. `None`: the package has none, so
/// the game loads it no matter what the list says.
pub fn read_pak(path: &Path) -> io::Result<Option<PakMeta>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut head = [0u8; 40];
    file.read_exact(&mut head)?;
    if &head[..4] != SIGNATURE {
        return Err(bad("not a package"));
    }
    // Entries grew smaller in version 18.
    let entry_len = match u32_at(&head, 4)? {
        15 | 16 => 296,
        18 => 272,
        _ => return Err(bad("unknown package version")),
    };
    let list_offset = u64_at(&head, 8)?;
    if list_offset >= len {
        return Err(bad("bad file list offset"));
    }
    file.seek(SeekFrom::Start(list_offset))?;
    let mut sizes = [0u8; 8];
    file.read_exact(&mut sizes)?;
    let count = u32_at(&sizes, 0)? as usize;
    let packed = u32_at(&sizes, 4)? as usize;
    let unpacked = count.checked_mul(entry_len).ok_or_else(|| bad("bad file list"))?;
    if unpacked > MAX_LIST || packed as u64 > len {
        return Err(bad("file list too large"));
    }
    let mut data = vec![0u8; packed];
    file.read_exact(&mut data)?;
    let list = lz4(&data, unpacked)?;

    for raw in list.chunks_exact(entry_len) {
        let name = raw[..NAME_LEN].split(|b| *b == 0).next().unwrap_or_default();
        let name = String::from_utf8_lossy(name).replace('\\', "/").to_ascii_lowercase();
        let parts: Vec<&str> = name.split('/').collect();
        if !matches!(parts.as_slice(), ["mods", _, "meta.lsx"]) {
            continue;
        }
        let entry = if entry_len == 272 {
            Entry {
                offset: u64::from(u32_at(raw, 256)?) | u64::from(raw[260]) << 32 | u64::from(raw[261]) << 40,
                part: u32::from(raw[262]),
                method: raw[263] & 0x0f,
                packed: u32_at(raw, 264)? as usize,
                size: u32_at(raw, 268)? as usize,
            }
        } else {
            let size = |at| u64_at(raw, at).and_then(|n| usize::try_from(n).map_err(|_| bad("too large")));
            Entry {
                offset: u64_at(raw, 256)?,
                part: u32_at(raw, 280)?,
                method: raw[284] & 0x0f,
                packed: size(264)?,
                size: size(272)?,
            }
        };
        if entry.part != 0 || entry.packed > MAX_META || entry.size > MAX_META {
            return Err(bad("unsupported meta.lsx entry"));
        }
        file.seek(SeekFrom::Start(entry.offset))?;
        let mut data = vec![0u8; entry.packed];
        file.read_exact(&mut data)?;
        let text = match entry.method {
            0 => data,
            1 => {
                let mut out = Vec::new();
                flate2::read::ZlibDecoder::new(data.as_slice())
                    .take(MAX_META as u64)
                    .read_to_end(&mut out)?;
                out
            }
            2 => lz4(&data, entry.size)?,
            3 => {
                let mut out = Vec::new();
                ruzstd::decoding::StreamingDecoder::new(data.as_slice())
                    .map_err(|_| bad("bad zstd data"))?
                    .take(MAX_META as u64)
                    .read_to_end(&mut out)?;
                out
            }
            _ => return Err(bad("unknown compression")),
        };
        return parse_meta(&xml::decode(&text)).map(Some);
    }
    Ok(None)
}

fn lz4(data: &[u8], size: usize) -> io::Result<Vec<u8>> {
    lz4_flex::block::decompress(data, size).map_err(|_| bad("bad lz4 data"))
}

/// The first `<node id="...">` below `element`, at any depth.
fn find<'a>(element: &'a Element, id: &str) -> Option<&'a Element> {
    if element.name == "node" && element.attr("id") == Some(id) {
        return Some(element);
    }
    element.children.iter().find_map(|child| find(child, id))
}

fn collect<'a>(element: &'a Element, id: &str, out: &mut Vec<&'a Element>) {
    if element.name == "node" && element.attr("id") == Some(id) {
        out.push(element);
    }
    for child in &element.children {
        collect(child, id, out);
    }
}

fn module(node: &Element) -> Module {
    let value = |id: &str| {
        node.children_named("attribute")
            .find(|attribute| attribute.attr("id") == Some(id))
            .and_then(|attribute| attribute.attr("value"))
            .unwrap_or_default()
            .to_owned()
    };
    let or = |text: String, other: &str| if text.is_empty() { other.to_owned() } else { text };
    Module {
        uuid: value("UUID"),
        name: value("Name"),
        folder: value("Folder"),
        md5: value("MD5"),
        publish_handle: or(value("PublishHandle"), "0"),
        // `Version` is the older, 32-bit spelling.
        version: or(or(value("Version64"), &value("Version")), "36028797018963968"),
    }
}

fn parse_meta(text: &str) -> io::Result<PakMeta> {
    let root = xml::parse(text).map_err(|err| bad(&err))?;
    let info = find(&root, "ModuleInfo").ok_or_else(|| bad("no ModuleInfo"))?;
    let mut dependencies = Vec::new();
    if let Some(node) = find(&root, "Dependencies") {
        let mut nodes = Vec::new();
        collect(node, "ModuleShortDesc", &mut nodes);
        dependencies = nodes
            .into_iter()
            .map(module)
            .filter(|m| !m.uuid.is_empty() && !is_built_in(&m.name) && !m.is_campaign())
            .collect();
    }
    let module = module(info);
    if module.uuid.is_empty() {
        return Err(bad("the mod has no UUID"));
    }
    Ok(PakMeta { module, dependencies })
}

fn is_built_in(name: &str) -> bool {
    BUILT_IN.contains(&name) || name.starts_with("DiceSet")
}

/// The modules `modsettings.lsx` lists, in load order, the campaign included.
pub fn read_settings(path: &Path) -> io::Result<Vec<Module>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    let root = xml::parse(&xml::decode(&bytes)).map_err(|err| bad(&err))?;
    let mut nodes = Vec::new();
    if let Some(mods) = find(&root, "Mods") {
        collect(mods, "ModuleShortDesc", &mut nodes);
    }
    Ok(nodes.into_iter().map(module).collect())
}

/// The `<version>` line of the current file, so the game's own number stays.
fn version_line(path: &Path) -> Option<String> {
    let root = xml::parse(&xml::decode(&std::fs::read(path).ok()?)).ok()?;
    let version = root.child("version")?;
    let part = |name: &str| version.attr(name)?.parse::<u32>().ok();
    let (major, minor) = (part("major")?, part("minor")?);
    // Older files have another layout; the game accepts the newer one.
    if (major, minor) < (4, 7) {
        return None;
    }
    Some(format!(
        r#"<version major="{major}" minor="{minor}" revision="{}" build="{}"/>"#,
        part("revision").unwrap_or(0),
        part("build").unwrap_or(0)
    ))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Writes `mods` in load order after the campaign the file already names.
pub fn write_settings(path: &Path, mods: &[Module]) -> io::Result<()> {
    let mut modules: Vec<Module> = read_settings(path)
        .unwrap_or_default()
        .into_iter()
        .filter(Module::is_campaign)
        .collect();
    if modules.is_empty() {
        modules.push(Module {
            uuid: CAMPAIGNS[2].into(),
            name: "GustavX".into(),
            folder: "GustavX".into(),
            md5: String::new(),
            publish_handle: "0".into(),
            version: "36028797018963968".into(),
        });
    }
    modules.extend(mods.iter().filter(|m| !m.is_campaign()).cloned());
    let version = version_line(path)
        .unwrap_or_else(|| r#"<version major="4" minor="8" revision="0" build="10"/>"#.into());

    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<save>\n    {version}\n    <region id=\"ModuleSettings\">\n        <node id=\"root\">\n            <children>\n                <node id=\"Mods\">\n                    <children>\n"
    );
    for module in &modules {
        out.push_str("                        <node id=\"ModuleShortDesc\">\n");
        for (id, kind, value) in [
            ("Folder", "LSString", &module.folder),
            ("MD5", "LSString", &module.md5),
            ("Name", "LSString", &module.name),
            ("PublishHandle", "uint64", &module.publish_handle),
            ("UUID", "guid", &module.uuid),
            ("Version64", "int64", &module.version),
        ] {
            out.push_str(&format!(
                "                            <attribute id=\"{id}\" type=\"{kind}\" value=\"{}\"/>\n",
                escape(value)
            ));
        }
        out.push_str("                        </node>\n");
    }
    out.push_str("                    </children>\n                </node>\n            </children>\n        </node>\n    </region>\n</save>\n");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = path.with_extension("lsx.part");
    std::fs::write(&partial, out)?;
    std::fs::rename(&partial, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<save><version major="4" minor="0" revision="9" build="331"/><region id="Config"><node id="root"><children>
<node id="Dependencies"><children>
<node id="ModuleShortDesc"><attribute id="Name" type="LSString" value="GustavDev"/><attribute id="UUID" type="FixedString" value="28ac9ce2-2aba-8cda-b3b5-6e922f71b6b8"/></node>
<node id="ModuleShortDesc"><attribute id="Name" type="LSString" value="ImprovedUI"/><attribute id="UUID" type="FixedString" value="aaaa"/></node>
</children></node>
<node id="ModuleInfo"><attribute id="Name" type="LSString" value="Tom &amp; Co"/><attribute id="Folder" type="LSString" value="TomCo"/><attribute id="UUID" type="FixedString" value="bbbb"/><attribute id="Version64" type="int64" value="7"/></node>
</children></node></region></save>"#;

    fn pak(version: u32, method: u8) -> Vec<u8> {
        let body = match method {
            0 => META.as_bytes().to_vec(),
            _ => lz4_flex::block::compress(META.as_bytes()),
        };
        let mut entry = vec![0u8; if version == 18 { 272 } else { 296 }];
        let name = b"Mods/TomCo/meta.lsx";
        entry[..name.len()].copy_from_slice(name);
        entry[256] = 40;
        let (packed, size) = (body.len() as u32, META.len() as u32);
        if version == 18 {
            entry[263] = 0x20 | method;
            entry[264..268].copy_from_slice(&packed.to_le_bytes());
            entry[268..272].copy_from_slice(&size.to_le_bytes());
        } else {
            entry[264..268].copy_from_slice(&packed.to_le_bytes());
            entry[272..276].copy_from_slice(&size.to_le_bytes());
            entry[284] = 0x20 | method;
        }
        let list = lz4_flex::block::compress(&entry);
        let mut out = b"LSPK".to_vec();
        out.extend(version.to_le_bytes());
        out.extend((40 + body.len() as u64).to_le_bytes());
        out.extend((list.len() as u32 + 8).to_le_bytes());
        out.resize(40, 0);
        out.extend(body);
        out.extend(1u32.to_le_bytes());
        out.extend((list.len() as u32).to_le_bytes());
        out.extend(list);
        out
    }

    #[test]
    fn reads_the_meta_of_packages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mod.pak");
        for (version, method) in [(18, 2), (18, 0), (16, 2), (15, 0)] {
            std::fs::write(&path, pak(version, method)).unwrap();
            let meta = read_pak(&path).unwrap().unwrap();
            assert_eq!(meta.module.uuid, "bbbb");
            assert_eq!(meta.module.name, "Tom & Co");
            assert_eq!(meta.module.version, "7");
            assert_eq!(meta.dependencies.len(), 1);
            assert_eq!(meta.dependencies[0].name, "ImprovedUI");
        }
        std::fs::write(&path, b"LSPK\x12\0\0\0garbage").unwrap();
        assert!(read_pak(&path).is_err());
    }

    #[test]
    fn settings_keep_the_campaign_and_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Public/modsettings.lsx");
        let module = |id: &str| Module { uuid: id.into(), name: format!("A & {id}"), ..Module::default() };
        write_settings(&path, &[module("one"), module("two")]).unwrap();
        let ids = |path: &Path| -> Vec<String> {
            read_settings(path).unwrap().into_iter().map(|m| m.uuid).collect()
        };
        assert_eq!(ids(&path), [CAMPAIGNS[2], "one", "two"]);

        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("build=\"10\"", "build=\"33\"")
            .replace(CAMPAIGNS[2], CAMPAIGNS[1]);
        std::fs::write(&path, text).unwrap();
        write_settings(&path, &[module("two")]).unwrap();
        assert_eq!(ids(&path), [CAMPAIGNS[1], "two"]);
        assert!(std::fs::read_to_string(&path).unwrap().contains("build=\"33\""));
        assert_eq!(read_settings(&path).unwrap()[1].name, "A & two");
    }
}
