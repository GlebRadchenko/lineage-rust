use crate::Error;
use crate::reader::DatReader;

/// One row of `huntingzone-e.dat` (Interlude).
#[derive(Debug, Clone, PartialEq)]
pub struct HuntingZone {
    pub id: i32,
    /// 0 for a territory, otherwise the kind of place (field, dungeon, town...).
    pub kind: i32,
    pub min_level: i32,
    pub max_level: i32,
    pub loc: [f32; 3],
    pub description: String,
    /// The id of another row.
    pub territory: i32,
    pub name: String,
}

pub fn read(body: &[u8]) -> Result<Vec<HuntingZone>, Error> {
    let mut r = DatReader::new(body);
    let count = r.u32()? as usize;
    let mut rows = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let id = r.i32()?;
        let kind = r.i32()?;
        let min_level = r.i32()?;
        let max_level = r.i32()?;
        let loc = [r.f32()?, r.f32()?, r.f32()?];
        let description = r.ascf()?.trim_end_matches('\0').to_string();
        let territory = r.i32()?;
        let name = r.ascf()?.trim_end_matches('\0').to_string();
        rows.push(HuntingZone { id, kind, min_level, max_level, loc, description, territory, name });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_head_of_the_interlude_file() {
        let mut body = 2u32.to_le_bytes().to_vec();
        for value in [1i32, 0, 0, 0] {
            body.extend_from_slice(&value.to_le_bytes());
        }
        body.extend_from_slice(&[0; 12]);
        body.push(0);
        body.extend_from_slice(&1i32.to_le_bytes());
        body.push(15);
        body.extend_from_slice(b"Dion Territory\0");
        for value in [2i32, 1, 25, 0] {
            body.extend_from_slice(&value.to_le_bytes());
        }
        for value in [50440.0f32, 152408.0, -2656.0] {
            body.extend_from_slice(&value.to_le_bytes());
        }
        body.push(5);
        body.extend_from_slice(b"Hill\0");
        body.extend_from_slice(&1i32.to_le_bytes());
        body.push(18);
        body.extend_from_slice(b"Execution Grounds\0");
        let rows = read(&body).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].id, rows[0].kind, rows[0].name.as_str()), (1, 0, "Dion Territory"));
        assert_eq!((rows[1].id, rows[1].kind, rows[1].min_level, rows[1].territory), (2, 1, 25, 1));
        assert_eq!(rows[1].loc, [50440.0, 152408.0, -2656.0]);
        assert_eq!(rows[1].name, "Execution Grounds");
        assert_eq!((rows[0].description.as_str(), rows[1].description.as_str()), ("", "Hill"));
    }
}
