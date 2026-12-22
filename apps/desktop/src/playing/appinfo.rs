//! What Steam's own data on this device says of one app: its type and its
//! names. Steam keeps it in `appcache/appinfo.vdf`, or since version 42 in
//! 256 shards under `appcache/appinfo`. The files hold every app Steam has
//! seen, so a look-up seeks past the others by their size and reads one.
//! The layout is the one https://github.com/ValveResourceFormat/SteamAppInfo
//! documents.
//!
//! Any program may write these files: every size in them is checked before
//! it is used, and an app's data that does not parse to its end is an error.
//! The checksums in the files are not checked.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const V40: u32 = 0x0756_4428;
/// Keys are numbers of a string table from this version on.
const V41: u32 = 0x0756_4429;
const V42: u32 = 0x0756_442A;

/// The most bytes one app's data, or the strings of a whole file, take
/// here.
const MAX_ENTRY: u64 = 16 << 20;
const MAX_STRINGS: u64 = 32 << 20;
/// Steam nests an app's data less than half as deep.
const MAX_DEPTH: usize = 32;

/// What precedes the size in an app's entry of version 40 and 41, and what
/// follows it before the app's data: state, update time, token, two
/// hashes and the change number.
const ENTRY_HEAD: usize = 4 + 4 + 8 + 20 + 4 + 20;
/// The hash before an app's data in a shard.
const SHARD_HEAD: usize = 20;
/// A shard's header.
const SHARD_HEADER: u64 = 11 * 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AppInfo {
    /// `common/type`, as Steam writes it: `game` in one app, `Game` in
    /// another.
    pub kind: String,
    pub name: String,
    /// `common/name_localized/schinese`.
    pub name_zh: Option<String>,
}

/// What the Steam in `dir` knows of `app`; `None` for an app it has no
/// data of.
pub(super) fn look_up(dir: &Path, app: u32) -> io::Result<Option<AppInfo>> {
    let cache = dir.join("appcache");
    let shard = cache.join(format!("appinfo/appinfo_{:02x}.vdf", shard_of(app)));
    // Steam moves the one file into the shards as it first starts with
    // them, so where both are, the shard is the newer.
    for path in [shard, cache.join("appinfo.vdf")] {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if let Some(info) = find(file, app)? {
            return Ok(Some(info));
        }
    }
    Ok(None)
}

/// The shard that holds `app`: the low byte of MurmurHash3's finalizer.
fn shard_of(app: u32) -> u8 {
    let mut h = app;
    h = (h ^ (h >> 16)).wrapping_mul(0x85EB_CA6B);
    h = (h ^ (h >> 13)).wrapping_mul(0xC2B2_AE35);
    (h ^ (h >> 16)) as u8
}

/// `app` in one file, of any version Howl knows.
fn find(file: impl Read + Seek, app: u32) -> io::Result<Option<AppInfo>> {
    let mut file = BufReader::with_capacity(64 << 10, file);
    let magic = read_u32(&mut file)?;
    let _universe = read_u32(&mut file)?;
    let (data, keys) = match magic {
        V40 => match entry(&mut file, app)? {
            Some(data) => (data, Keys::Inline),
            None => return Ok(None),
        },
        V41 => {
            let table = u64::from_le_bytes(read_array(&mut file)?);
            let Some(data) = entry(&mut file, app)? else {
                return Ok(None);
            };
            file.seek(SeekFrom::Start(table))?;
            let count = read_u32(&mut file)?;
            (data, Keys::table(&read_strings(&mut file, None)?, count)?)
        }
        V42 => match shard_entry(&mut file, app)? {
            Some(found) => found,
            None => return Ok(None),
        },
        other => return Err(bad(format!("unknown format {other:#010x}"))),
    };
    parse(&data, &keys, app).map(Some)
}

/// The data of `app` in a file of version 40 or 41, whose entries follow
/// one another until one of app 0.
fn entry(file: &mut BufReader<impl Read + Seek>, app: u32) -> io::Result<Option<Vec<u8>>> {
    loop {
        let id = read_u32(file)?;
        if id == 0 {
            return Ok(None);
        }
        let size = read_u32(file)?;
        if id != app {
            file.seek_relative(size.into())?;
            continue;
        }
        return read_entry(file, size, ENTRY_HEAD).map(Some);
    }
}

/// The data of `app` in a shard, and the shard's keys.
fn shard_entry(
    file: &mut BufReader<impl Read + Seek>,
    app: u32,
) -> io::Result<Option<(Vec<u8>, Keys)>> {
    let mut header = [0u32; 9];
    for field in &mut header {
        *field = read_u32(file)?;
    }
    let [_, _, apps, index_size, strings, strings_size, data_size, ..] = header;
    for _ in 0..apps {
        let [id, offset, size, summary] = [
            read_u32(file)?,
            read_u32(file)?,
            read_u32(file)?,
            read_u32(file)?,
        ];
        if id != app {
            file.seek_relative(summary.into())?;
            continue;
        }
        if u64::from(offset) + u64::from(size) > data_size.into() {
            return Err(bad("an app's data outside the file's"));
        }
        let table = SHARD_HEADER + u64::from(index_size);
        file.seek(SeekFrom::Start(table))?;
        let keys = Keys::table(&read_strings(file, Some(strings_size))?, strings)?;
        let data = table + u64::from(strings_size) + u64::from(offset);
        file.seek(SeekFrom::Start(data))?;
        return Ok(Some((read_entry(file, size, SHARD_HEAD)?, keys)));
    }
    Ok(None)
}

/// An entry of `size` bytes, without the `head` before its data.
fn read_entry(file: &mut impl BufRead, size: u32, head: usize) -> io::Result<Vec<u8>> {
    if u64::from(size) > MAX_ENTRY {
        return Err(bad(format!("an app of {size} bytes")));
    }
    // Grows only as bytes come, whatever the size says.
    let mut data = Vec::new();
    file.take(size.into()).read_to_end(&mut data)?;
    if data.len() != size as usize || data.len() < head {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(data.split_off(head))
}

/// The string table from here: `size` bytes, or up to the file's end.
fn read_strings(file: &mut impl BufRead, size: Option<u32>) -> io::Result<Vec<u8>> {
    let most = size.map_or(MAX_STRINGS + 1, u64::from);
    if size.is_some() && most > MAX_STRINGS {
        return Err(bad("too long a string table"));
    }
    let mut strings = Vec::new();
    file.take(most).read_to_end(&mut strings)?;
    if strings.len() as u64 > MAX_STRINGS {
        return Err(bad("too long a string table"));
    }
    if size.is_some() && strings.len() as u64 != most {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(strings)
}

fn read_array<const N: usize>(file: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn read_u32(file: &mut impl Read) -> io::Result<u32> {
    read_array(file).map(u32::from_le_bytes)
}

fn bad(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.into())
}

/// The keys on the way to what an `AppInfo` holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Root,
    AppId,
    Common,
    Type,
    Name,
    NameLocalized,
    Schinese,
}

impl Key {
    /// Steam compares keys without regard to case.
    fn of(name: &[u8]) -> Option<Self> {
        const NAMES: [(&str, Key); 7] = [
            ("appinfo", Key::Root),
            ("appid", Key::AppId),
            ("common", Key::Common),
            ("type", Key::Type),
            ("name", Key::Name),
            ("name_localized", Key::NameLocalized),
            ("schinese", Key::Schinese),
        ];
        (NAMES.iter())
            .find(|(n, _)| name.eq_ignore_ascii_case(n.as_bytes()))
            .map(|(_, key)| *key)
    }
}

/// How the data of a file writes its keys.
enum Keys {
    /// Each in its place, as text.
    Inline,
    /// By its number among `count` strings.
    Table {
        count: u32,
        known: HashMap<u32, Key>,
    },
}

impl Keys {
    fn table(strings: &[u8], count: u32) -> io::Result<Self> {
        let mut known = HashMap::new();
        let mut rest = Bytes(strings);
        for i in 0..count {
            if let Some(key) = Key::of(rest.string()?) {
                known.insert(i, key);
            }
        }
        Ok(Self::Table { count, known })
    }

    /// The key that comes next in `data`; `None` for one of no interest.
    fn next(&self, data: &mut Bytes) -> io::Result<Option<Key>> {
        match self {
            Self::Inline => Ok(Key::of(data.string()?)),
            Self::Table { count, known } => {
                let i = data.u32()?;
                if i >= *count {
                    return Err(bad("a key outside the string table"));
                }
                Ok(known.get(&i).copied())
            }
        }
    }
}

/// Bytes in memory, read from the front.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (taken, rest) = (self.0.split_at_checked(n)).ok_or(io::ErrorKind::UnexpectedEof)?;
        self.0 = rest;
        Ok(taken)
    }

    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> io::Result<u32> {
        let bytes = self.take(4)?.try_into().expect("four bytes");
        Ok(u32::from_le_bytes(bytes))
    }

    /// Up to a zero byte, which goes too.
    fn string(&mut self) -> io::Result<&'a [u8]> {
        let end = (self.0.iter().position(|b| *b == 0)).ok_or(io::ErrorKind::UnexpectedEof)?;
        let string = self.take(end)?;
        self.take(1)?;
        Ok(string)
    }
}

/// Reads the whole data of `app`, so that data cut short or shifted fails
/// rather than answers.
fn parse(data: &[u8], keys: &Keys, app: u32) -> io::Result<AppInfo> {
    use Key::{AppId, Common, Name, NameLocalized, Root, Schinese, Type};
    let mut data = Bytes(data);
    // The keys of the objects open here, from the root.
    let mut path: Vec<Option<Key>> = Vec::new();
    let (mut id, mut kind, mut name, mut name_zh) = (None, None, None, None);
    loop {
        let tag = data.u8()?;
        if matches!(tag, 8 | 11) {
            // The end of an object, and of the data after the last.
            if path.pop().is_none() {
                break;
            }
            continue;
        }
        let key = keys.next(&mut data)?;
        let mut number = None;
        let mut text = None;
        match tag {
            0 => {
                if path.len() == MAX_DEPTH {
                    return Err(bad("data nested too deep"));
                }
                path.push(key);
                continue;
            }
            1 => text = Some(String::from_utf8_lossy(data.string()?).into_owned()),
            2 => number = Some(data.u32()?),
            // A float, a pointer and a color.
            3 | 4 | 6 => drop(data.take(4)?),
            // UTF-16, with its length in units.
            5 => {
                let units = data.u32()? as usize;
                data.take(units.checked_mul(2).ok_or(io::ErrorKind::UnexpectedEof)?)?;
            }
            7 | 10 => drop(data.take(8)?),
            9 => {
                let size = data.u32()? as usize;
                data.take(size)?;
            }
            other => return Err(bad(format!("unknown value type {other}"))),
        }
        // A name of digits alone, as "140", may be stored as a number.
        let text = text.or(number.map(|n| (n as i32).to_string()));
        match (path.as_slice(), key) {
            ([Some(Root)], Some(AppId)) => id = number,
            ([Some(Root), Some(Common)], Some(Type)) => kind = text,
            ([Some(Root), Some(Common)], Some(Name)) => name = text,
            ([Some(Root), Some(Common), Some(NameLocalized)], Some(Schinese)) => name_zh = text,
            _ => {}
        }
    }
    if !data.0.is_empty() {
        return Err(bad("bytes after an app's data"));
    }
    if id != Some(app) {
        return Err(bad("the data of another app"));
    }
    Ok(AppInfo {
        kind: kind.ok_or_else(|| bad("an app of no type"))?,
        name: name.ok_or_else(|| bad("an app of no name"))?,
        name_zh,
    })
}

#[cfg(test)]
mod tests;
