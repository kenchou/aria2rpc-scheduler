//! `.torrent` 文件解析（bencode），以及 CLI 需要的文件列表模型。
//!
//! 只实现 aria2rpc-cli.py 用到的字段：`info.name`、多文件的
//! `info.files[].path/length`、单文件的 `info.length`。

use std::collections::BTreeMap;

/// 一个 torrent 内的文件（1 基索引，与 aria2 的 `select-file` 对齐）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentFile {
    pub index: usize,
    pub path: String,
    pub length: u64,
}

/// 解析后的 torrent 概要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentInfo {
    pub name: String,
    /// 单文件 torrent 的长度；多文件为 None。
    pub single_file_length: Option<u64>,
    /// 多文件 torrent 的文件列表；单文件为空。
    pub files: Vec<TorrentFile>,
}

impl TorrentInfo {
    pub fn is_multi_file(&self) -> bool {
        self.single_file_length.is_none()
    }
}

/// 解析 `.torrent` 字节内容。
pub fn parse_torrent(bytes: &[u8]) -> Result<TorrentInfo, String> {
    let root = parse_bencode(bytes)?;
    let dict = root
        .as_dict()
        .ok_or_else(|| "torrent root is not a dictionary".to_string())?;
    let info = dict
        .get(b"info".as_slice())
        .and_then(BValue::as_dict)
        .ok_or_else(|| "torrent has no info dictionary".to_string())?;

    let name = info
        .get(b"name".as_slice())
        .and_then(BValue::as_bytes)
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .unwrap_or_default();

    if let Some(files) = info.get(b"files".as_slice()).and_then(BValue::as_list) {
        let mut parsed = Vec::with_capacity(files.len());
        for (idx, item) in files.iter().enumerate() {
            let file = item
                .as_dict()
                .ok_or_else(|| format!("files[{idx}] is not a dictionary"))?;
            let length = file
                .get(b"length".as_slice())
                .and_then(BValue::as_int)
                .unwrap_or(0)
                .max(0) as u64;
            let path = file
                .get(b"path".as_slice())
                .and_then(BValue::as_list)
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(BValue::as_bytes)
                        .map(|part| String::from_utf8_lossy(part).into_owned())
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .unwrap_or_default();
            parsed.push(TorrentFile {
                index: idx + 1,
                path,
                length,
            });
        }

        return Ok(TorrentInfo {
            name,
            single_file_length: None,
            files: parsed,
        });
    }

    let length = info
        .get(b"length".as_slice())
        .and_then(BValue::as_int)
        .unwrap_or(0)
        .max(0) as u64;

    Ok(TorrentInfo {
        name,
        single_file_length: Some(length),
        files: Vec::new(),
    })
}

/// 从文件路径读取并解析 torrent。
pub fn parse_torrent_file(path: &std::path::Path) -> Result<TorrentInfo, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("read torrent: {error}"))?;
    parse_torrent(&bytes)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BValue {
    Int(i64),
    Bytes(Vec<u8>),
    List(Vec<BValue>),
    Dict(BTreeMap<Vec<u8>, BValue>),
}

impl BValue {
    fn as_dict(&self) -> Option<&BTreeMap<Vec<u8>, BValue>> {
        match self {
            BValue::Dict(dict) => Some(dict),
            _ => None,
        }
    }

    fn as_list(&self) -> Option<&[BValue]> {
        match self {
            BValue::List(list) => Some(list),
            _ => None,
        }
    }

    fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            BValue::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }

    fn as_int(&self) -> Option<i64> {
        match self {
            BValue::Int(value) => Some(*value),
            _ => None,
        }
    }
}

fn parse_bencode(data: &[u8]) -> Result<BValue, String> {
    let mut parser = BencodeParser { data, pos: 0 };
    let value = parser.value()?;
    if parser.pos != data.len() {
        return Err(format!(
            "trailing data at byte {} after torrent root",
            parser.pos
        ));
    }
    Ok(value)
}

struct BencodeParser<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BencodeParser<'a> {
    fn peek(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    fn value(&mut self) -> Result<BValue, String> {
        match self.peek() {
            Some(b'i') => self.integer(),
            Some(b'l') => self.list(),
            Some(b'd') => self.dictionary(),
            Some(b'0'..=b'9') => self.byte_string(),
            Some(byte) => Err(format!(
                "unexpected byte {:?} at position {}",
                byte as char, self.pos
            )),
            None => Err("unexpected end of torrent data".to_string()),
        }
    }

    fn integer(&mut self) -> Result<BValue, String> {
        self.pos += 1; // skip 'i'
        let start = self.pos;
        while let Some(byte) = self.peek() {
            if byte == b'e' {
                let raw = std::str::from_utf8(&self.data[start..self.pos])
                    .map_err(|_| "invalid integer encoding".to_string())?;
                let value = raw
                    .parse::<i64>()
                    .map_err(|_| format!("invalid integer {raw:?}"))?;
                self.pos += 1; // skip 'e'
                return Ok(BValue::Int(value));
            }
            self.pos += 1;
        }
        Err("unterminated integer".to_string())
    }

    fn byte_string(&mut self) -> Result<BValue, String> {
        let start = self.pos;
        while let Some(byte) = self.peek() {
            if byte == b':' {
                let raw = std::str::from_utf8(&self.data[start..self.pos])
                    .map_err(|_| "invalid string length".to_string())?;
                let len = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid string length {raw:?}"))?;
                self.pos += 1; // skip ':'
                let end = self
                    .pos
                    .checked_add(len)
                    .ok_or_else(|| "string length overflow".to_string())?;
                if end > self.data.len() {
                    return Err("byte string extends past end of torrent".to_string());
                }
                let value = self.data[self.pos..end].to_vec();
                self.pos = end;
                return Ok(BValue::Bytes(value));
            }
            if !byte.is_ascii_digit() {
                return Err(format!("invalid byte string at position {start}"));
            }
            self.pos += 1;
        }
        Err("unterminated byte string".to_string())
    }

    fn list(&mut self) -> Result<BValue, String> {
        self.pos += 1; // skip 'l'
        let mut list = Vec::new();
        loop {
            match self.peek() {
                Some(b'e') => {
                    self.pos += 1;
                    return Ok(BValue::List(list));
                }
                Some(_) => list.push(self.value()?),
                None => return Err("unterminated list".to_string()),
            }
        }
    }

    fn dictionary(&mut self) -> Result<BValue, String> {
        self.pos += 1; // skip 'd'
        let mut dict = BTreeMap::new();
        loop {
            match self.peek() {
                Some(b'e') => {
                    self.pos += 1;
                    return Ok(BValue::Dict(dict));
                }
                Some(b'0'..=b'9') => {
                    let key = self.byte_string()?.as_bytes().unwrap_or_default().to_vec();
                    let value = self.value()?;
                    dict.insert(key, value);
                }
                Some(byte) => {
                    return Err(format!(
                        "dictionary key must be a byte string, got {:?}",
                        byte as char
                    ))
                }
                None => return Err("unterminated dictionary".to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_file_torrent() {
        let data = b"d4:infod6:lengthi5e4:name8:test.txtee";
        let info = parse_torrent(data).unwrap();
        assert_eq!(info.name, "test.txt");
        assert_eq!(info.single_file_length, Some(5));
        assert!(info.files.is_empty());
        assert!(!info.is_multi_file());
    }

    #[test]
    fn parses_multi_file_torrent() {
        let data =
            b"d4:infod4:name3:dir5:filesld6:lengthi10e4:pathl5:a.txteed6:lengthi20e4:pathl3:sub5:b.txteeeee";
        let info = parse_torrent(data).unwrap();
        assert_eq!(info.name, "dir");
        assert_eq!(info.single_file_length, None);
        assert_eq!(
            info.files,
            vec![
                TorrentFile {
                    index: 1,
                    path: "a.txt".to_string(),
                    length: 10
                },
                TorrentFile {
                    index: 2,
                    path: "sub/b.txt".to_string(),
                    length: 20
                },
            ]
        );
        assert!(info.is_multi_file());
    }

    #[test]
    fn rejects_invalid_bencode() {
        assert!(parse_torrent(b"not-a-torrent").is_err());
        assert!(parse_torrent(b"d4:infoi1ee").is_err());
        assert!(parse_torrent(b"d4:infod4:name4:abce").is_err());
    }
}
