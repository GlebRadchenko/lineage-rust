use killer_platform::fs;
use std::io::{Read,Seek,SeekFrom};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn check_platform(files: js_sys::Array) -> Result<String,JsValue> {
    fn require(condition: bool,message: &str) -> Result<(),JsValue> {
        if condition {Ok(())} else {Err(JsValue::from_str(message))}
    }
    fn io(error: std::io::Error) -> JsValue {JsValue::from_str(&error.to_string())}
    require(fs::mount(&files)?==3,"number of files")?;
    require(fs::is_dir("/CLIENT/System"),"virtual directory")?;
    require(!fs::is_dir("/client/missing"),"missing directory")?;
    let entries=fs::read_dir("/client").map_err(io)?.collect::<Result<Vec<_>,_>>().map_err(io)?;
    require(entries.len()==1 && entries[0].path()==std::path::Path::new("/client/system"),"directory index")?;
    let mut file=fs::File::open("/CLIENT/SYSTEM/fixture.bin").map_err(io)?;
    require(file.metadata().map_err(io)?.len()==65537,"size")?;
    let mut all=Vec::new();
    file.read_to_end(&mut all).map_err(io)?;
    require(all.len()==65537 && all.iter().enumerate().all(|(i,b)|*b==(i%251) as u8),"full read")?;
    file.seek(SeekFrom::Start(8191)).map_err(io)?;
    let mut middle=[0;513];
    file.read_exact(&mut middle).map_err(io)?;
    require(middle.iter().enumerate().all(|(i,b)|*b==((i+8191)%251) as u8),"seek and partial read")?;
    file.seek(SeekFrom::End(-1)).map_err(io)?;
    let mut tail=[0;8];
    require(file.read(&mut tail).map_err(io)?==1 && tail[0]==(65536%251) as u8,"last read")?;
    require(file.read(&mut tail).map_err(io)?==0,"EOF")?;
    require(file.seek(SeekFrom::Start(90000)).map_err(io)?==90000 && file.read(&mut tail).map_err(io)?==0,"seek past EOF")?;
    require(file.seek(SeekFrom::Current(-90001)).is_err(),"negative seek")?;
    require(fs::File::open("/client/system/../fixture.bin").is_err(),"traversal")?;
    require(fs::write("/client/system/fixture.bin",[0]).is_err(),"read only")?;
    require(fs::read("/client/system/empty.bin").map_err(io)?.is_empty(),"empty file")?;
    let duplicate=js_sys::Array::new();
    duplicate.push(&files.get(0));
    duplicate.push(&files.get(0));
    require(fs::mount(&duplicate).is_err(),"path collision")?;
    require(fs::File::open("/client/system/fixture.bin").is_ok(),"a refused mount keeps the index")?;
    let mut client=killer_assets::client::Client::open(std::path::Path::new("/client")).map_err(io)?;
    let asset_error=|error: killer_assets::client::AssetError|JsValue::from_str(&error.to_string());
    let original=client.read_system_text("option.ini").map_err(asset_error)?;
    require(original.contains("MyName=True"),"original option")?;
    client.write_system_text("OPTION.INI","[Game]\nMyName=False\n").map_err(asset_error)?;
    require(client.read_system_text("option.ini").map_err(asset_error)?.contains("MyName=False"),"option override")?;
    require(fs::read("/client/system/option.ini").map_err(io)?==original.as_bytes(),"original kept")?;
    require(client.write_system_text("engine.dll","invalid").is_err(),"write outside the preferences")?;
    let saved=killer_platform::settings();
    killer_platform::restore_settings(Default::default()).map_err(JsValue::from_str)?;
    require(client.read_system_text("option.ini").map_err(asset_error)?==original,"return to the original")?;
    killer_platform::restore_settings(saved).map_err(JsValue::from_str)?;
    require(client.read_system_text("option.ini").map_err(asset_error)?.contains("MyName=False"),"preferences restored")?;
    let now=killer_platform::time::Instant::now();
    require(now.elapsed().as_secs()<10,"Worker clock")?;
    Ok("Checks passed: directories, full/partial reads, seek, EOF, empty file, paths, read only, atomic mount, restored preferences, untouched originals and clock.".into())
}

#[wasm_bindgen]
pub async fn check_options() -> Result<String,JsValue> {
    crate::runtime::options::check().await.map_err(|error|JsValue::from_str(&error))
}
