use crate::{DatReader, Error};

/// One row of `variationeffectgrp`: the emitter class of an augmented weapon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariationEffect {
    /// The levels of the augmentation's two options.
    pub levels: [u32; 2],
    pub enchant_min: u32,
    pub enchant_max: u32,
    pub weapon_type: i32,
    /// Empty when these levels have no emitter.
    pub class: String,
    pub name_prefix: String,
}

pub fn read(body: &[u8]) -> Result<Vec<VariationEffect>, Error> {
    let mut r = DatReader::new(body);
    let count = r.u32()?;
    (0..count)
        .map(|_| {
            Ok(VariationEffect {
                levels: [r.u32()?, r.u32()?],
                enchant_min: r.u32()?,
                enchant_max: r.u32()?,
                weapon_type: r.i32()?,
                class: r.unicode()?,
                name_prefix: r.ascf()?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_names_the_class_for_two_levels_an_enchant_range_and_a_weapon_type() {
        let mut body = Vec::new();
        for value in [1u32, 2, 3, 0, 15, 8, 6] {
            body.extend(value.to_le_bytes());
        }
        body.extend("a.b".encode_utf16().flat_map(u16::to_le_bytes));
        body.extend(b"\x03Au\0");
        let row = VariationEffect {
            levels: [2, 3],
            enchant_min: 0,
            enchant_max: 15,
            weapon_type: 8,
            class: "a.b".into(),
            name_prefix: "Au".into(),
        };
        assert_eq!(read(&body).unwrap(), [row]);
        assert!(read(&body[..body.len() - 1]).is_err());
    }
}
