use crate::{DatReader, Error};
use std::collections::HashMap;

/// `commandname-e.dat`: the text commands of a macro (`/target`, `/delay` and so on).
/// `FL2GameData::CommandDataLoad` (engine.dll) loads it into a map (`FL2GameData+0x3cf8`), which
/// `FL2GameData::GetCommandType` (0x1044c310) uses to classify the first word of a macro command (kind=3 in
/// `SendMacroList`). `token` is the value the macro stepper compares (`NConsoleWnd`'s `FUN_100ab100` @ 0x100ab100,
/// `nwindow.dll`), see `docs/evidence/decompiled/ui/NConsoleWnd_MacroStepper_100ab100.asm` and
/// `FL2GameData_GetCommandType_1044c310.asm`. The decrypted file has 110 records of `u32 id, u32 token, ascf name`.
/// `token` is always `id - 1` in this build, but it is read from the file: nothing guarantees that they agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandName {
    pub id: u32,
    pub token: u32,
    pub name: String,
}

pub fn read(body: &[u8]) -> Result<Vec<CommandName>, Error> {
    let mut reader = DatReader::new(body);
    let count = reader.u32()?;
    (0..count).map(|_| record(&mut reader)).collect()
}

fn record(r: &mut DatReader<'_>) -> Result<CommandName, Error> {
    let id = r.u32()?;
    let token = r.u32()?;
    let name = r.ascf()?;
    Ok(CommandName { id, token, name })
}

/// The key is lowercase: the original client compares the verb without case (`ExecuteCommand` and the tokenizer use
/// `appStricmp`, `docs/evidence/decompiled/ui/NConsoleWnd_MacroStepper_100ab100.asm`).
pub fn by_name(rows: Vec<CommandName>) -> HashMap<String, u32> {
    rows.into_iter().map(|c| (c.name.to_ascii_lowercase(), c.token)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ascf(s: &str) -> Vec<u8> {
        let mut out = vec![(s.len() + 1) as u8];
        out.extend(s.bytes());
        out.push(0);
        out
    }

    #[test]
    fn target_is_token_twelve_matching_the_stepper_group_that_resolves_a_name() {
        let mut body = 2u32.to_le_bytes().to_vec();
        body.extend(1u32.to_le_bytes());
        body.extend(0u32.to_le_bytes());
        body.extend(ascf("loc"));
        body.extend(13u32.to_le_bytes());
        body.extend(12u32.to_le_bytes());
        body.extend(ascf("target"));
        let rows = read(&body).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1], CommandName { id: 13, token: 12, name: "target".into() });
        let map = by_name(rows);
        assert_eq!(map.get("TARGET"), None, "the key is always lowercase");
        assert_eq!(map.get("target"), Some(&12));
        assert_eq!(map.get("loc"), Some(&0));
        assert!(read(&body[..body.len() - 1]).is_err());
    }
}
