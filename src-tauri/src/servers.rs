use std::fs;
use std::path::Path;

const MAX_DEPTH: usize = 64;
const SERVERS_FILE: &str = "servers.dat";
const DAMAGED_MESSAGE: &str = "Your Minecraft server list looks damaged.";

const TAG_END: u8 = 0;
const TAG_BYTE_ARRAY: u8 = 7;
const TAG_STRING: u8 = 8;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;
const TAG_INT_ARRAY: u8 = 11;
const TAG_LONG_ARRAY: u8 = 12;

#[derive(Debug, Clone, PartialEq)]
enum Tag {
    Raw(u8, Vec<u8>),
    Str(Vec<u8>),
    List(u8, Vec<Tag>),
    Compound(Vec<(Vec<u8>, Tag)>),
}

impl Tag {
    fn id(&self) -> u8 {
        match self {
            Tag::Raw(id, _) => *id,
            Tag::Str(_) => TAG_STRING,
            Tag::List(_, _) => TAG_LIST,
            Tag::Compound(_) => TAG_COMPOUND,
        }
    }
}

struct Cursor<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Cursor { data, position: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self
            .position
            .checked_add(count)
            .ok_or_else(|| DAMAGED_MESSAGE.to_string())?;
        let slice = self
            .data
            .get(self.position..end)
            .ok_or_else(|| DAMAGED_MESSAGE.to_string())?;
        self.position = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        let bytes = self.take(1)?;
        Ok(bytes[0])
    }

    fn read_u16(&mut self) -> Result<u16, String> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn read_length(&mut self) -> Result<usize, String> {
        let bytes = self.take(4)?;
        let value = i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        usize::try_from(value).map_err(|_| DAMAGED_MESSAGE.to_string())
    }

    fn read_name(&mut self) -> Result<Vec<u8>, String> {
        let length = usize::from(self.read_u16()?);
        Ok(self.take(length)?.to_vec())
    }

    fn is_finished(&self) -> bool {
        self.position == self.data.len()
    }
}

fn fixed_payload_size(id: u8) -> Option<usize> {
    match id {
        1 => Some(1),
        2 => Some(2),
        3 => Some(4),
        4 => Some(8),
        5 => Some(4),
        6 => Some(8),
        _ => None,
    }
}

fn array_element_size(id: u8) -> Option<usize> {
    match id {
        TAG_BYTE_ARRAY => Some(1),
        TAG_INT_ARRAY => Some(4),
        TAG_LONG_ARRAY => Some(8),
        _ => None,
    }
}

fn read_payload(cursor: &mut Cursor, id: u8, depth: usize) -> Result<Tag, String> {
    if depth > MAX_DEPTH {
        return Err(DAMAGED_MESSAGE.to_string());
    }
    if let Some(size) = fixed_payload_size(id) {
        return Ok(Tag::Raw(id, cursor.take(size)?.to_vec()));
    }
    if let Some(element_size) = array_element_size(id) {
        let length_bytes = cursor.take(4)?.to_vec();
        let length = i32::from_be_bytes([
            length_bytes[0],
            length_bytes[1],
            length_bytes[2],
            length_bytes[3],
        ]);
        let length = usize::try_from(length).map_err(|_| DAMAGED_MESSAGE.to_string())?;
        let byte_count = length
            .checked_mul(element_size)
            .ok_or_else(|| DAMAGED_MESSAGE.to_string())?;
        let mut payload = length_bytes;
        payload.extend_from_slice(cursor.take(byte_count)?);
        return Ok(Tag::Raw(id, payload));
    }
    match id {
        TAG_STRING => {
            let length = usize::from(cursor.read_u16()?);
            Ok(Tag::Str(cursor.take(length)?.to_vec()))
        }
        TAG_LIST => {
            let element_id = cursor.read_u8()?;
            let length = cursor.read_length()?;
            if element_id > TAG_LONG_ARRAY || (element_id == TAG_END && length > 0) {
                return Err(DAMAGED_MESSAGE.to_string());
            }
            let mut items = Vec::new();
            for _ in 0..length {
                items.push(read_payload(cursor, element_id, depth + 1)?);
            }
            Ok(Tag::List(element_id, items))
        }
        TAG_COMPOUND => {
            let mut entries = Vec::new();
            loop {
                let entry_id = cursor.read_u8()?;
                if entry_id == TAG_END {
                    break;
                }
                let name = cursor.read_name()?;
                let value = read_payload(cursor, entry_id, depth + 1)?;
                entries.push((name, value));
            }
            Ok(Tag::Compound(entries))
        }
        _ => Err(DAMAGED_MESSAGE.to_string()),
    }
}

fn parse_document(bytes: &[u8]) -> Result<(Vec<u8>, Tag), String> {
    let mut cursor = Cursor::new(bytes);
    if cursor.read_u8()? != TAG_COMPOUND {
        return Err(DAMAGED_MESSAGE.to_string());
    }
    let name = cursor.read_name()?;
    let root = read_payload(&mut cursor, TAG_COMPOUND, 0)?;
    if !cursor.is_finished() {
        return Err(DAMAGED_MESSAGE.to_string());
    }
    Ok((name, root))
}

fn write_string(out: &mut Vec<u8>, text: &[u8]) -> Result<(), String> {
    let length = u16::try_from(text.len()).map_err(|_| "A server name is too long.".to_string())?;
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(text);
    Ok(())
}

fn write_payload(out: &mut Vec<u8>, tag: &Tag) -> Result<(), String> {
    match tag {
        Tag::Raw(_, payload) => out.extend_from_slice(payload),
        Tag::Str(text) => write_string(out, text)?,
        Tag::List(element_id, items) => {
            let length = i32::try_from(items.len())
                .map_err(|_| "Your Minecraft server list is too large.".to_string())?;
            out.push(*element_id);
            out.extend_from_slice(&length.to_be_bytes());
            for item in items {
                write_payload(out, item)?;
            }
        }
        Tag::Compound(entries) => {
            for (name, value) in entries {
                out.push(value.id());
                write_string(out, name)?;
                write_payload(out, value)?;
            }
            out.push(TAG_END);
        }
    }
    Ok(())
}

fn write_document(name: &[u8], root: &Tag) -> Result<Vec<u8>, String> {
    let mut out = vec![TAG_COMPOUND];
    write_string(&mut out, name)?;
    write_payload(&mut out, root)?;
    Ok(out)
}

fn new_server(name: &str, address: &str) -> Tag {
    Tag::Compound(vec![
        (b"name".to_vec(), Tag::Str(name.as_bytes().to_vec())),
        (b"ip".to_vec(), Tag::Str(address.as_bytes().to_vec())),
    ])
}

fn has_address(server: &Tag, address: &str) -> bool {
    let Tag::Compound(entries) = server else {
        return false;
    };
    entries.iter().any(|(key, value)| match value {
        Tag::Str(text) => key == b"ip" && text.eq_ignore_ascii_case(address.as_bytes()),
        _ => false,
    })
}

fn add_server(root: &mut Tag, name: &str, address: &str) -> Result<bool, String> {
    let Tag::Compound(entries) = root else {
        return Err(DAMAGED_MESSAGE.to_string());
    };
    let existing = entries.iter_mut().find(|(key, _)| key == b"servers");
    match existing {
        None => {
            entries.push((
                b"servers".to_vec(),
                Tag::List(TAG_COMPOUND, vec![new_server(name, address)]),
            ));
            Ok(true)
        }
        Some((_, Tag::List(element_id, items))) => {
            if *element_id == TAG_END && items.is_empty() {
                *element_id = TAG_COMPOUND;
            }
            if *element_id != TAG_COMPOUND {
                return Err(DAMAGED_MESSAGE.to_string());
            }
            if items.iter().any(|server| has_address(server, address)) {
                return Ok(false);
            }
            items.insert(0, new_server(name, address));
            Ok(true)
        }
        Some(_) => Err(DAMAGED_MESSAGE.to_string()),
    }
}

pub fn ensure(dir: &Path, name: &str, address: &str) -> Result<(), String> {
    if name.len() > usize::from(u16::MAX) || address.len() > usize::from(u16::MAX) {
        return Err("The server name or address is too long.".to_string());
    }
    let path = dir.join(SERVERS_FILE);
    let (root_name, mut root) = if path.exists() {
        let bytes = fs::read(&path)
            .map_err(|error| format!("Could not read your Minecraft server list: {error}"))?;
        parse_document(&bytes)?
    } else {
        fs::create_dir_all(dir)
            .map_err(|error| format!("Could not create the Minecraft folder: {error}"))?;
        (Vec::new(), Tag::Compound(Vec::new()))
    };
    if !add_server(&mut root, name, address)? {
        return Ok(());
    }
    let bytes = write_document(&root_name, &root)?;
    crate::install::write_atomic(&path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let number = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "nana-servers-test-{}-{}",
                std::process::id(),
                number
            ));
            fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join(SERVERS_FILE)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn string_payload(text: &str) -> Vec<u8> {
        let mut out = (text.len() as u16).to_be_bytes().to_vec();
        out.extend_from_slice(text.as_bytes());
        out
    }

    fn named(id: u8, name: &str, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![id];
        out.extend_from_slice(&string_payload(name));
        out.extend_from_slice(payload);
        out
    }

    fn rich_server_bytes() -> Vec<u8> {
        let mut out = named(8, "name", &string_payload("Old"));
        out.extend(named(8, "ip", &string_payload("old.example")));
        out.extend(named(8, "icon", &string_payload("abc")));
        out.extend(named(1, "acceptTextures", &[1]));
        out.push(0);
        out
    }

    fn simple_server_bytes(name: &str, address: &str) -> Vec<u8> {
        let mut out = named(8, "name", &string_payload(name));
        out.extend(named(8, "ip", &string_payload(address)));
        out.push(0);
        out
    }

    fn document(servers: &[Vec<u8>]) -> Vec<u8> {
        let mut list = vec![10];
        list.extend_from_slice(&(servers.len() as i32).to_be_bytes());
        for server in servers {
            list.extend_from_slice(server);
        }
        let mut extra = 2i32.to_be_bytes().to_vec();
        extra.extend_from_slice(&[0, 0, 0, 5, 0, 0, 0, 6]);
        let mut out = vec![10, 0, 0];
        out.extend(named(9, "servers", &list));
        out.extend(named(11, "extra", &extra));
        out.push(0);
        out
    }

    fn server_names(bytes: &[u8]) -> Vec<(String, String)> {
        let (_, root) = parse_document(bytes).unwrap();
        let Tag::Compound(entries) = root else {
            panic!("root is not a compound");
        };
        let (_, list) = entries.iter().find(|(key, _)| key == b"servers").unwrap();
        let Tag::List(_, items) = list else {
            panic!("servers is not a list");
        };
        items
            .iter()
            .map(|item| {
                let Tag::Compound(fields) = item else {
                    panic!("server is not a compound");
                };
                let find = |wanted: &[u8]| match fields.iter().find(|(key, _)| key == wanted) {
                    Some((_, Tag::Str(text))) => String::from_utf8(text.clone()).unwrap(),
                    _ => panic!("missing field"),
                };
                (find(b"name"), find(b"ip"))
            })
            .collect()
    }

    #[test]
    fn creates_file_when_missing() {
        let temp = TempDir::new();
        ensure(&temp.0, "Banana", "bananasandwich.us").unwrap();
        let bytes = fs::read(temp.file()).unwrap();
        assert_eq!(
            server_names(&bytes),
            vec![("Banana".to_string(), "bananasandwich.us".to_string())]
        );
    }

    #[test]
    fn round_trip_is_exact() {
        let bytes = document(&[rich_server_bytes()]);
        let (name, root) = parse_document(&bytes).unwrap();
        assert_eq!(write_document(&name, &root).unwrap(), bytes);
    }

    #[test]
    fn inserts_first_and_preserves_existing_fields() {
        let temp = TempDir::new();
        fs::write(temp.file(), document(&[rich_server_bytes()])).unwrap();
        ensure(&temp.0, "Banana", "bananasandwich.us").unwrap();
        let expected = document(&[
            simple_server_bytes("Banana", "bananasandwich.us"),
            rich_server_bytes(),
        ]);
        assert_eq!(fs::read(temp.file()).unwrap(), expected);
    }

    #[test]
    fn does_not_add_duplicates() {
        let temp = TempDir::new();
        ensure(&temp.0, "Banana", "bananasandwich.us").unwrap();
        let first = fs::read(temp.file()).unwrap();
        ensure(&temp.0, "Banana", "bananasandwich.us").unwrap();
        ensure(&temp.0, "Other", "BananaSandwich.US").unwrap();
        assert_eq!(fs::read(temp.file()).unwrap(), first);
        assert_eq!(server_names(&first).len(), 1);
    }

    #[test]
    fn damaged_file_is_left_alone() {
        let temp = TempDir::new();
        let mut bytes = document(&[rich_server_bytes()]);
        bytes.truncate(bytes.len() - 10);
        fs::write(temp.file(), &bytes).unwrap();
        assert!(ensure(&temp.0, "Banana", "bananasandwich.us").is_err());
        assert_eq!(fs::read(temp.file()).unwrap(), bytes);
    }
}
