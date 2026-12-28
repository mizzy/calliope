//! 形式v1（整数はすべてリトルエンディアン、パディングなし）。
//! ヘッダー36バイト:magic[8]="CLPEDICT"、version:u32、読み数:u32、候補数:u32、
//! 読み文字列のバイト数:u32、表記文字列のバイト数:u32、品詞数N:u32、最長読みバイト数:u32。
//! 続いて読み索引[読み数]（16バイト:読みoffset/len、候補first/countを各u32）、
//! 候補[候補数]（14バイト:表記offset/len:u32、lid/rid:u16、cost:i16）、
//! 読みUTF-8、表記UTF-8、接続コスト[N*N]:i16の順。
//! offsetは各文字列領域の先頭からのバイト数。読みは昇順で一度だけ格納し、
//! 候補は読みごとにまとめ、各領域を隙間なく覆う。同じ読みの候補は入力順を保つ。
//! 接続行列はMozcのsrc/data_manager/gen_connection_data.pyのParseConnectionFileに従う。
//! 先頭行を除くarray_indexからrid=array_index//pos_size、lid=array_index%pos_sizeと読む。
//! 先行語のridが行、後続語のlidが列なので、connection_single_column.txtの先頭行を除くr*N+l番目を使う。

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::Path;

const HEADER_SIZE: usize = 36;
const READING_SIZE: usize = 16;
const ENTRY_SIZE: usize = 14;
const MAGIC: &[u8; 8] = b"CLPEDICT";
const VERSION: u32 = 1;

#[derive(Debug)]
pub struct DictError(String);

impl fmt::Display for DictError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for DictError {}

impl From<io::Error> for DictError {
    fn from(error: io::Error) -> Self {
        Self(error.to_string())
    }
}

fn invalid(message: &str) -> DictError {
    DictError(message.to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<'a> {
    pub surface: &'a str,
    pub lid: u16,
    pub rid: u16,
    pub cost: i16,
}

struct ReadingRecord {
    offset: u32,
    len: u32,
    first: u32,
    count: u32,
}

struct StoredEntry {
    offset: u32,
    len: u32,
    lid: u16,
    rid: u16,
    cost: i16,
}

pub struct Dictionary {
    readings: Vec<ReadingRecord>,
    entries: Vec<StoredEntry>,
    reading_text: String,
    surface_text: String,
    connections: Vec<i16>,
    dimension: usize,
    max_reading_bytes: usize,
}

impl Dictionary {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, DictError> {
        let path = path.as_ref();
        let bytes =
            fs::read(path).map_err(|error| DictError(format!("{}: {error}", path.display())))?;
        let mut reader = Reader(&bytes);
        if reader.take(8)? != MAGIC {
            return Err(invalid("Invalid dictionary magic"));
        }
        if reader.u32()? != VERSION {
            return Err(invalid("Unsupported dictionary version"));
        }
        let reading_count = reader.u32()? as usize;
        let entry_count = reader.u32()? as usize;
        let reading_bytes = reader.u32()? as usize;
        let surface_bytes = reader.u32()? as usize;
        let dimension = reader.u32()? as usize;
        let max_reading_bytes = reader.u32()? as usize;
        if dimension == 0 || dimension > usize::from(u16::MAX) + 1 {
            return Err(invalid("Invalid connection matrix dimension"));
        }
        let matrix_count = dimension
            .checked_mul(dimension)
            .ok_or_else(|| invalid("Connection matrix is too large"))?;
        // 個数に基づくメモリ確保より先に、全領域のサイズを検証する。
        let expected = [
            (reading_count, READING_SIZE),
            (entry_count, ENTRY_SIZE),
            (reading_bytes, 1),
            (surface_bytes, 1),
            (matrix_count, 2),
        ]
        .into_iter()
        .try_fold(HEADER_SIZE, |total, (count, size)| {
            count
                .checked_mul(size)
                .and_then(|size| total.checked_add(size))
                .ok_or_else(|| invalid("Dictionary section size overflow"))
        })?;
        if bytes.len() != expected {
            return Err(invalid("Dictionary section sizes do not match file size"));
        }
        let readings = (0..reading_count)
            .map(|_| {
                Ok(ReadingRecord {
                    offset: reader.u32()?,
                    len: reader.u32()?,
                    first: reader.u32()?,
                    count: reader.u32()?,
                })
            })
            .collect::<Result<Vec<_>, DictError>>()?;
        let entries = (0..entry_count)
            .map(|_| {
                Ok(StoredEntry {
                    offset: reader.u32()?,
                    len: reader.u32()?,
                    lid: reader.u16()?,
                    rid: reader.u16()?,
                    cost: reader.i16()?,
                })
            })
            .collect::<Result<Vec<_>, DictError>>()?;
        let reading_text = reader.text(reading_bytes)?;
        let surface_text = reader.text(surface_bytes)?;
        let connections = (0..matrix_count)
            .map(|_| reader.i16())
            .collect::<Result<Vec<_>, _>>()?;
        let dict = Self {
            readings,
            entries,
            reading_text,
            surface_text,
            connections,
            dimension,
            max_reading_bytes,
        };
        dict.validate()?;
        Ok(dict)
    }

    fn validate(&self) -> Result<(), DictError> {
        let (mut text_end, mut entry_end, mut longest) = (0, 0, 0);
        let mut previous = None;
        for record in &self.readings {
            let text = checked_text(&self.reading_text, record.offset, record.len)?;
            if record.offset as usize != text_end
                || record.first as usize != entry_end
                || record.count == 0
                || previous.is_some_and(|previous| previous >= text)
            {
                return Err(invalid("Invalid reading index order or coverage"));
            }
            text_end += text.len();
            entry_end = entry_end
                .checked_add(record.count as usize)
                .filter(|&end| end <= self.entries.len())
                .ok_or_else(|| invalid("Reading entry range is out of bounds"))?;
            longest = longest.max(text.len());
            previous = Some(text);
        }
        if text_end != self.reading_text.len()
            || entry_end != self.entries.len()
            || longest != self.max_reading_bytes
        {
            return Err(invalid("Invalid reading index coverage or maximum length"));
        }
        let mut surface_end = 0;
        for entry in &self.entries {
            let surface = checked_text(&self.surface_text, entry.offset, entry.len)?;
            if entry.offset as usize != surface_end
                || entry.lid as usize >= self.dimension
                || entry.rid as usize >= self.dimension
            {
                return Err(invalid("Invalid surface offset or POS id"));
            }
            surface_end += surface.len();
        }
        if surface_end != self.surface_text.len() {
            return Err(invalid("Invalid surface string coverage"));
        }
        Ok(())
    }

    pub fn lookup<'a>(&'a self, reading: &str) -> impl Iterator<Item = Entry<'a>> + use<'a> {
        let range = match self.readings.binary_search_by(|record| {
            self.reading_text[record.offset as usize..record.offset as usize + record.len as usize]
                .cmp(reading)
        }) {
            Ok(index) => {
                let record = &self.readings[index];
                record.first as usize..record.first as usize + record.count as usize
            }
            Err(_) => 0..0,
        };
        // 各範囲と文字境界はload時に検証済みで、公開後に変更しない。
        self.entries[range].iter().map(|entry| Entry {
            surface: &self.surface_text
                [entry.offset as usize..entry.offset as usize + entry.len as usize],
            lid: entry.lid,
            rid: entry.rid,
            cost: entry.cost,
        })
    }

    pub fn common_prefixes<'a>(
        &'a self,
        text: &'a str,
    ) -> impl Iterator<Item = (usize, Entry<'a>)> {
        text.char_indices()
            .map(|(start, ch)| start + ch.len_utf8())
            .take_while(|&len| len <= self.max_reading_bytes)
            .flat_map(move |len| self.lookup(&text[..len]).map(move |entry| (len, entry)))
    }

    /// 範囲外の品詞IDはエラーとして返す。先行語のrid、後続語のlidの順で渡す。
    pub fn connection_cost(&self, right_id: u16, left_id: u16) -> Result<i16, DictError> {
        let (right, left) = (usize::from(right_id), usize::from(left_id));
        if right >= self.dimension || left >= self.dimension {
            return Err(invalid("POS id is outside the connection matrix"));
        }
        Ok(self.connections[right * self.dimension + left])
    }
}

fn checked_text(text: &str, offset: u32, len: u32) -> Result<&str, DictError> {
    let start = offset as usize;
    let end = start
        .checked_add(len as usize)
        .ok_or_else(|| invalid("String offset overflow"))?;
    text.get(start..end)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| invalid("String range is empty, out of bounds or splits UTF-8"))
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], DictError> {
        let bytes = self
            .0
            .get(..count)
            .ok_or_else(|| invalid("Truncated dictionary"))?;
        self.0 = &self.0[count..];
        Ok(bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DictError> {
        self.take(N)?
            .try_into()
            .map_err(|_| invalid("Invalid integer size"))
    }

    fn u32(&mut self) -> Result<u32, DictError> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn u16(&mut self) -> Result<u16, DictError> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    fn i16(&mut self) -> Result<i16, DictError> {
        Ok(i16::from_le_bytes(self.array()?))
    }

    fn text(&mut self, count: usize) -> Result<String, DictError> {
        String::from_utf8(self.take(count)?.to_vec())
            .map_err(|_| invalid("Invalid UTF-8 in dictionary"))
    }
}

pub fn build(source_dir: impl AsRef<Path>, output_file: impl AsRef<Path>) -> Result<(), DictError> {
    let source_dir = source_dir.as_ref();
    let matrix_path = source_dir.join("connection_single_column.txt");
    let (mut dimension, mut last_line) = (0_usize, 0);
    let mut connections = Vec::new();
    for_each_line(&matrix_path, |line, text| {
        last_line = line;
        if line == 1 {
            dimension = parse_field(text, &matrix_path, line, "matrix dimension")?;
            if dimension == 0 || dimension > usize::from(u16::MAX) + 1 {
                return Err(source_error(&matrix_path, line, "Invalid matrix dimension"));
            }
        } else {
            if connections.len() >= dimension * dimension {
                return Err(source_error(
                    &matrix_path,
                    line,
                    "Too many connection costs",
                ));
            }
            connections.push(parse_field::<i16>(
                text,
                &matrix_path,
                line,
                "connection cost (i16)",
            )?);
        }
        Ok(())
    })?;
    if dimension == 0 || connections.len() != dimension * dimension {
        return Err(source_error(
            &matrix_path,
            last_line + 1,
            "Missing connection costs or dimension",
        ));
    }

    let mut grouped = BTreeMap::<String, Vec<(String, u16, u16, i16)>>::new();
    let mut skipped = 0;
    for index in 0..10 {
        let path = source_dir.join(format!("dictionary{index:02}.txt"));
        for_each_line(&path, |line, text| {
            let fields: Vec<_> = text.split('\t').collect();
            let valid_fields =
                fields.len() == 5 || fields.len() == 6 && fields[5] == "SPELLING_CORRECTION";
            if !valid_fields || fields[0].is_empty() || fields[4].is_empty() {
                return Err(source_error(
                    &path,
                    line,
                    "Expected 5 tab-separated fields (optionally SPELLING_CORRECTION) with nonempty reading and surface",
                ));
            }
            let lid = parse_field::<u16>(fields[1], &path, line, "left POS id")?;
            let rid = parse_field::<u16>(fields[2], &path, line, "right POS id")?;
            let cost = parse_field::<i16>(fields[3], &path, line, "word cost (i16)")?;
            if lid as usize >= dimension || rid as usize >= dimension {
                return Err(source_error(
                    &path,
                    line,
                    "POS id is outside the connection matrix",
                ));
            }
            // 綴りの訂正を示す注釈に対応していないため、該当候補は格納しない。
            if fields.len() == 6 {
                skipped += 1;
                return Ok(());
            }
            grouped.entry(fields[0].to_owned()).or_default().push((
                fields[4].to_owned(),
                lid,
                rid,
                cost,
            ));
            Ok(())
        })?;
    }

    let mut dict = Dictionary {
        readings: Vec::new(),
        entries: Vec::new(),
        reading_text: String::new(),
        surface_text: String::new(),
        connections,
        dimension,
        max_reading_bytes: 0,
    };
    for (reading, entries) in grouped {
        dict.readings.push(ReadingRecord {
            offset: u32_size(dict.reading_text.len())?,
            len: u32_size(reading.len())?,
            first: u32_size(dict.entries.len())?,
            count: u32_size(entries.len())?,
        });
        dict.max_reading_bytes = dict.max_reading_bytes.max(reading.len());
        dict.reading_text.push_str(&reading);
        for (surface, lid, rid, cost) in entries {
            dict.entries.push(StoredEntry {
                offset: u32_size(dict.surface_text.len())?,
                len: u32_size(surface.len())?,
                lid,
                rid,
                cost,
            });
            dict.surface_text.push_str(&surface);
        }
    }
    let output_file = output_file.as_ref();
    let write = || -> Result<(), DictError> {
        let mut output = BufWriter::new(File::create(output_file)?);
        output.write_all(MAGIC)?;
        output.write_all(&VERSION.to_le_bytes())?;
        for value in [
            dict.readings.len(),
            dict.entries.len(),
            dict.reading_text.len(),
            dict.surface_text.len(),
            dict.dimension,
            dict.max_reading_bytes,
        ] {
            output.write_all(&u32_size(value)?.to_le_bytes())?;
        }
        for record in &dict.readings {
            for value in [record.offset, record.len, record.first, record.count] {
                output.write_all(&value.to_le_bytes())?;
            }
        }
        for entry in &dict.entries {
            output.write_all(&entry.offset.to_le_bytes())?;
            output.write_all(&entry.len.to_le_bytes())?;
            output.write_all(&entry.lid.to_le_bytes())?;
            output.write_all(&entry.rid.to_le_bytes())?;
            output.write_all(&entry.cost.to_le_bytes())?;
        }
        output.write_all(dict.reading_text.as_bytes())?;
        output.write_all(dict.surface_text.as_bytes())?;
        for cost in &dict.connections {
            output.write_all(&cost.to_le_bytes())?;
        }
        output.flush()?;
        Ok(())
    };
    write().map_err(|error| DictError(format!("{}: {error}", output_file.display())))?;
    eprintln!(
        "Wrote {} entries; skipped {skipped} SPELLING_CORRECTION entries",
        dict.entries.len()
    );
    Ok(())
}

fn u32_size(value: usize) -> Result<u32, DictError> {
    value
        .try_into()
        .map_err(|_| invalid("Dictionary section exceeds u32 format limit"))
}

fn source_error(path: &Path, line: usize, message: impl fmt::Display) -> DictError {
    DictError(format!("{}:{line}: {message}", path.display()))
}

fn parse_field<T: std::str::FromStr>(
    text: &str,
    path: &Path,
    line: usize,
    field: &str,
) -> Result<T, DictError> {
    text.parse()
        .map_err(|_| source_error(path, line, format!("Invalid {field}: {text}")))
}

fn for_each_line(
    path: &Path,
    mut visit: impl FnMut(usize, &str) -> Result<(), DictError>,
) -> Result<(), DictError> {
    let file =
        File::open(path).map_err(|error| DictError(format!("{}: {error}", path.display())))?;
    for (index, line) in BufReader::new(file).lines().enumerate() {
        let line = line.map_err(|error| source_error(path, index + 1, error))?;
        visit(index + 1, &line)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
