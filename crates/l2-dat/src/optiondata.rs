use crate::{DatReader, Error};

/// One augmentation option of `optiondata_client`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionData {
    pub id: u32,
    pub level: u32,
    /// Which level column of `variationeffectgrp` the option feeds: 1 or 2.
    pub level_slot: u32,
    pub lines: [String; 3],
}

pub fn read(body: &[u8]) -> Result<Vec<OptionData>, Error> {
    let mut r = DatReader::new(body);
    let count = r.u32()?;
    (0..count)
        .map(|_| {
            Ok(OptionData {
                id: r.u32()?,
                level: r.u32()?,
                level_slot: r.u32()?,
                lines: [r.ascf()?, r.ascf()?, r.ascf()?],
            })
        })
        .collect()
}

/// The two options of an augmentation: the packets carry the first in the low word and the second in the high word.
pub fn options(augmentation: i32) -> [u32; 2] {
    let bits = augmentation as u32;
    [bits & 0xffff, bits >> 16]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_keeps_its_level_its_column_and_three_lines() {
        let mut body = Vec::new();
        for value in [1u32, 14_561, 2, 2] {
            body.extend(value.to_le_bytes());
        }
        body.extend(b"\x06Heal.\0\0\0");
        let lines = ["Heal.".to_owned(), String::new(), String::new()];
        assert_eq!(read(&body).unwrap(), [OptionData { id: 14_561, level: 2, level_slot: 2, lines }]);
        assert!(read(&body[..body.len() - 1]).is_err());
    }

    #[test]
    fn an_augmentation_packs_the_first_option_low() {
        assert_eq!(options((16_341 << 16) | 3_000), [3_000, 16_341]);
        assert_eq!(options(-1), [0xffff, 0xffff]);
    }
}
