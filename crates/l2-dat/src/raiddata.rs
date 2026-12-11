use crate::Error;
use crate::reader::DatReader;

/// One row of `raiddata-e.dat` (Interlude).
#[derive(Debug, Clone, PartialEq)]
pub struct RaidData {
    pub id: i32,
    pub npc_id: i32,
    pub level: i32,
    /// A row of `huntingzone-e.dat`.
    pub zone: i32,
    pub loc: [f32; 3],
    pub description: String,
}

pub fn read(body: &[u8]) -> Result<Vec<RaidData>, Error> {
    let mut r = DatReader::new(body);
    let count = r.u32()? as usize;
    let mut rows = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let id = r.i32()?;
        let npc_id = r.i32()?;
        let level = r.i32()?;
        let zone = r.i32()?;
        let loc = [r.f32()?, r.f32()?, r.f32()?];
        let description = r.ascf()?.trim_end_matches('\0').to_string();
        rows.push(RaidData { id, npc_id, level, zone, loc, description });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_head_of_the_interlude_file() {
        let mut body = 2u32.to_le_bytes().to_vec();
        for value in [1i32, 29001, 40, 30] {
            body.extend_from_slice(&value.to_le_bytes());
        }
        for value in [-21610.0f32, 181594.0, -5734.0] {
            body.extend_from_slice(&value.to_le_bytes());
        }
        body.push(0);
        for value in [2i32, 29006, 50, 1] {
            body.extend_from_slice(&value.to_le_bytes());
        }
        body.extend_from_slice(&[0; 12]);
        body.extend_from_slice(b"\x05Core\0");
        let rows = read(&body).unwrap();
        assert_eq!((rows[0].id, rows[0].npc_id, rows[0].level, rows[0].zone), (1, 29001, 40, 30));
        assert_eq!(rows[0].loc, [-21610.0, 181594.0, -5734.0]);
        assert_eq!(rows[0].description, "");
        assert_eq!((rows[1].npc_id, rows[1].description.as_str()), (29006, "Core"));
    }
}
