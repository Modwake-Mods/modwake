use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

const RECORD_TYPE: &[u8; 4] = b"TES4";
/// Header size of a record in Skyrim, Fallout 4 and Starfield.
const RECORD_HEADER: usize = 24;
const FLAG_MASTER: u32 = 0x1;
const FLAG_LIGHT: u32 = 0x200;
const MAX_HEADER_DATA: usize = 1 << 20;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginHeader {
    pub master: bool,
    pub light: bool,
    pub masters: Vec<String>,
}

/// Reads the TES4 record at the start of a plugin. The extension also counts:
/// `.esm` is always a master and `.esl` always light.
pub fn read_header(path: &Path) -> io::Result<PluginHeader> {
    let mut file = File::open(path)?;
    let mut head = [0u8; RECORD_HEADER];
    file.read_exact(&mut head)?;
    if &head[0..4] != RECORD_TYPE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a TES4 plugin"));
    }
    let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    let flags = u32::from_le_bytes([head[8], head[9], head[10], head[11]]);
    let mut data = vec![0u8; size.min(MAX_HEADER_DATA)];
    file.read_exact(&mut data)?;

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    Ok(PluginHeader {
        master: flags & FLAG_MASTER != 0 || ext == "esm" || ext == "esl",
        light: flags & FLAG_LIGHT != 0 || ext == "esl",
        masters: masters(&data),
    })
}

/// `MAST` subrecords hold the file names of the masters as zero terminated strings.
fn masters(data: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut pos = 0;
    let mut oversize: Option<usize> = None;
    while pos + 6 <= data.len() {
        let kind = &data[pos..pos + 4];
        let declared = u16::from_le_bytes([data[pos + 4], data[pos + 5]]) as usize;
        let len = oversize.take().unwrap_or(declared);
        pos += 6;
        if pos + len > data.len() {
            break;
        }
        let body = &data[pos..pos + len];
        match kind {
            b"XXXX" if len >= 4 => {
                oversize = Some(u32::from_le_bytes([body[0], body[1], body[2], body[3]]) as usize);
            }
            b"MAST" => {
                let end = body.iter().position(|b| *b == 0).unwrap_or(body.len());
                // Names are Windows-1252; plain ASCII covers nearly every plugin.
                let name: String = body[..end].iter().map(|b| char::from(*b)).collect();
                if !name.is_empty() {
                    out.push(name);
                }
            }
            _ => {}
        }
        pos += len;
    }
    out
}

#[cfg(test)]
pub(crate) fn fake_plugin(flags: u32, masters: &[&str]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend(b"HEDR");
    data.extend(12u16.to_le_bytes());
    data.extend([0u8; 12]);
    for master in masters {
        data.extend(b"MAST");
        data.extend(u16::try_from(master.len() + 1).unwrap().to_le_bytes());
        data.extend(master.as_bytes());
        data.push(0);
        data.extend(b"DATA");
        data.extend(8u16.to_le_bytes());
        data.extend([0u8; 8]);
    }
    let mut out = Vec::new();
    out.extend(RECORD_TYPE);
    out.extend(u32::try_from(data.len()).unwrap().to_le_bytes());
    out.extend(flags.to_le_bytes());
    out.extend([0u8; 12]);
    out.extend(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_flags_and_masters() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Patch.esp");
        std::fs::write(&path, fake_plugin(FLAG_LIGHT, &["Fallout4.esm", "Cool.esp"])).unwrap();
        let header = read_header(&path).unwrap();
        assert!(!header.master);
        assert!(header.light);
        assert_eq!(header.masters, ["Fallout4.esm", "Cool.esp"]);
    }

    #[test]
    fn the_extension_counts_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Base.esm");
        std::fs::write(&path, fake_plugin(0, &[])).unwrap();
        assert!(read_header(&path).unwrap().master);
    }

    #[test]
    fn other_files_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.esp");
        std::fs::write(&path, [0u8; 64]).unwrap();
        assert!(read_header(&path).is_err());
    }
}
