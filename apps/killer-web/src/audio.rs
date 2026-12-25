#[path = "../../killer/src/ui_audio/lobby.rs"]
pub mod lobby;
#[path = "../../killer/src/ui_audio/ogg.rs"]
pub mod ogg;
#[path = "../../killer/src/ui_audio/spatial_state.rs"]
pub mod spatial_state;
use crate::world_sound::LOOP_FLAG;
use crate::sound_loads::{Arrival,ClientTracks,TrackFiles};
use glam::{Mat4,Vec3};
use killer_platform::deferred_io::Ticket;
#[path = "../../killer/src/ui_audio/music_state.rs"]
pub mod music_state;
pub type AudioError = Box<dyn std::error::Error + Send + Sync>;
#[path = "../../killer/src/ui_audio/types.rs"]
pub mod types;
#[path = "../../killer/src/ui_audio/state.rs"]
pub mod state;
#[path = "../../killer/src/ui_audio/config.rs"]
pub mod config;

pub use types::{AudioVolumes, SourceIdentity};
pub use state::{AudioConfigReader, AudioFrame, InitConfig};
use state::{SourceGain, native_clamp, nonspatial_priority};
use killer_ui::option_audio::AudioChannel;

const OGG_VOICE_FLAGS: u32=0x114;
const WAV_VOICE_FLAGS: u32=0x110;
const MUSIC_LOOP_FLAG: u32=0x80;
const VOICE_RADIUS: f32=1000.0;

pub struct Voice {
    id: u32,
    identity: SourceIdentity,
    gain: SourceGain,
    priority: f32,
    output: f32,
    pitch: f32,
    spatial: Option<(Vec3,(f32,f32))>,
    track: Option<WaitingTrack>,
}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SpatialParams {
    pub position: [f32;3],
    pub reference: f32,
    pub rolloff: f32,
    pub pitch: f32,
}

/// An Ogg file whose bytes are not here yet. Its source is taken, so for everybody else it plays already.
struct WaitingTrack {
    path: std::path::PathBuf,
    ticket: Option<Ticket>,
}

pub enum Command {
    Play { id: u32, encoded: Vec<u8>, gain: f32, spatial: Option<SpatialParams>, looping: bool, stream: bool },
    Listener {position: [f32;3],front: [f32;3],up: [f32;3]},
    Position {id: u32,position: [f32;3],pitch: f32},
    Stop(u32),
    Gain { id: u32, value: f32 },
}

pub struct Audio {
    pub console: Option<lobby::LobbyConsole>,
    intro_started: bool,
    pub config: InitConfig,
    sources: Vec<Option<Voice>>,
    commands: Vec<Command>,
    tracks: Box<dyn TrackFiles>,
    failed_tracks: std::collections::HashSet<std::path::PathBuf>,
    next: u32,
    available: bool,
    /// `AudioMuteOn`: everything plays on at zero, the volumes of `config` stay as the player set them.
    muted: bool,
    previous_time: f64,
    listener: Vec3,
    spatial_config: Option<spatial_state::Config>,
    pub controller: music_state::MusicController,
    /// The volume of the sounds from before the slide show.
    slide_show_volume: Option<f32>,
}

impl Audio {
    pub fn new(config: InitConfig, channels: i32) -> Self {
        Self {console:None,intro_started:false,config,sources:(0..channels.clamp(0,32)).map(|_|None).collect(),commands:Vec::new(),tracks:Box::new(ClientTracks),failed_tracks:Default::default(),next:0,available:false,muted:false,previous_time:0.0,listener:Vec3::ZERO,spatial_config:None,controller:music_state::MusicController::Lineage {field_a34:0,flags_a38:0},slide_show_volume:None}
    }

    pub fn inherit(&mut self, mut previous: Self, reset_lobby: bool) {
        previous.spatial_config=self.spatial_config;
        previous.failed_tracks.clear();
        if reset_lobby {
            previous.stop();
            previous.end_slide_show();
            previous.console=self.console.take();
            previous.intro_started=false;
        }
        *self=previous;
    }

    pub fn configure_lobby(&mut self, ini: &killer_ui::ini::IniFile) {
        self.console=Some(lobby::LobbyConsole::new(lobby::lobby_sound_names(ini)).with_credit_names(lobby::credit_sound_names(ini)));
    }

    pub fn set_credits(&mut self, root: &std::path::Path, frame: AudioFrame, visible: bool, roll: u32) -> Result<(),AudioError> {
        let Some(mut console)=self.console.take() else {return Ok(());};
        let mut backend=MusicBackend {audio:self,root,frame};
        let result=console.set_credits(visible,roll,Some(&mut backend));
        self.console=Some(console);
        result
    }

    pub fn update_lobby(&mut self, root: &std::path::Path, frame: AudioFrame, state: i32, race: Option<i32>) -> Result<(),AudioError> {
        self.update(Some(frame));
        if !self.available {return Ok(());}
        let Some(mut console)=self.console.take() else {return Ok(());};
        let mut backend=MusicBackend {audio:self,root,frame};
        let result=(|| {
            if !backend.audio.intro_started {
                backend.audio.intro_started=true;
                console.play_intro_music(Some(&mut backend))?;
            }
            if console.state_38!=state {console.set_state(state,Some(&mut backend))?;}
            if state==3 && let Some(race)=race {console.set_current_making_race(race,Some(&mut backend))?;}
            Ok(())
        })();
        self.console=Some(console);
        result
    }

    pub fn music(&mut self, root: &std::path::Path, request: music_state::LobbyMusicRequest<'_>, frame: AudioFrame) -> i32 {
        if !self.available || self.config.volumes.music<=0.0 || request.name.is_empty() {return 0;}
        let path=root.join(if request.voice!=0 {"Voice"}else{"Music"}).join(format!("{}.ogg",request.name));
        if self.failed_tracks.contains(&path) {return 0;}
        if self.sources.iter().flatten().filter(|voice|voice.identity.flags&4!=0).count()>=8 {return 0;}
        let mut gain=SourceGain::new(native_clamp(self.config.volumes.music,0.0,1.0),request.fade);
        let priority=nonspatial_priority(frame,1000.0,gain.base,0x1c);
        let Some(index)=state::source_slot(self.config,self.sources.iter().map(|source|source.as_ref().map(|source|(source.identity.flags,source.priority))),priority,0x1c) else {return 0;};
        if let Some(old)=self.sources[index].take() {self.commands.push(Command::Stop(old.id));}
        self.next=self.next.wrapping_add(1);
        let id=self.next;
        let flags=0x1c | if request.looping!=0 {MUSIC_LOOP_FLAG}else{0} | if request.voice!=0 {0x100}else{0};
        let output=gain.initial_gain();
        gain.play_music_adjustment(request.volume);
        self.sources[index]=Some(Voice {id,identity:SourceIdentity {flags,actor:None,sound:Some(u64::from(id))},gain,priority,output,pitch:1.0,spatial:None,track:Some(WaitingTrack {path,ticket:None})});
        self.start_track(index)
    }

    fn track_slot(&mut self,handle: i32) -> Option<&mut Option<Voice>> {
        handle.checked_sub(1).and_then(|index|usize::try_from(index).ok()).and_then(|index|self.sources.get_mut(index))
    }

    fn stop_track(&mut self,handle: i32,fade: f32) {
        let Some(slot)=self.track_slot(handle) else {return;};
        if fade>0.0 && let Some(voice)=slot.as_mut().filter(|voice|voice.track.is_none()) {
            voice.gain.stop(fade);
        } else if let Some(voice)=slot.take() {
            self.commands.push(Command::Stop(voice.id));
        }
    }

    /// The handle of the source, or 0 when its file cannot be read.
    fn start_track(&mut self,index: usize) -> i32 {
        self.load_tracks();
        if self.sources[index].is_some() {index as i32+1} else {0}
    }

    /// Starts the tracks whose bytes have arrived.
    pub fn load_tracks(&mut self) {
        use std::io::Read;
        for slot in &mut self.sources {
            let Some((voice,track))=slot.as_mut().and_then(|voice|{let track=voice.track.take()?;Some((voice,track))}) else {continue;};
            let arrival=track.ticket.as_ref().map_or(Arrival::Here,|ticket|self.tracks.arrival(ticket));
            let read=match arrival {
                Arrival::Waiting=>{voice.track=Some(track);continue;}
                Arrival::Failed=>Err(std::io::Error::other("its bytes did not arrive")),
                Arrival::Here=>match self.tracks.read(&track.path) {
                    Ok(read)=>read,
                    Err(ticket)=>{voice.track=Some(WaitingTrack {ticket:Some(ticket),..track});continue;}
                },
            };
            let mut encoded=Vec::new();
            match read.and_then(|bytes|ogg::ClientOggReader::new(std::io::Cursor::new(bytes))?.read_to_end(&mut encoded)) {
                Ok(_)=>self.commands.push(Command::Play {id:voice.id,encoded,gain:voice.output,spatial:None,looping:voice.identity.flags&MUSIC_LOOP_FLAG!=0,stream:true}),
                Err(error)=>{
                    log::warn!("audio: {}: {error}",track.path.display());
                    self.failed_tracks.insert(track.path);
                    *slot=None;
                }
            }
        }
    }

    /// A track that did not load is asked for again.
    pub fn forget_failed_tracks(&mut self) {self.failed_tracks.clear();}

    pub fn available(&self) -> bool {self.available}

    pub fn set_available(&mut self, available: bool) {
        self.available=available;
        if !available {
            self.stop();
            self.intro_started=false;
            if let Some(console)=self.console.take() {self.console=Some(lobby::LobbyConsole::new(console.names).with_credit_names(console.credit_names));}
        }
    }

    pub fn stop(&mut self) {
        for source in &mut self.sources {
            if let Some(voice)=source.take() {self.commands.push(Command::Stop(voice.id));}
        }
    }

    pub fn ended(&mut self,id: u32) {
        for source in &mut self.sources {
            if source.as_ref().is_some_and(|voice|voice.id==id) {*source=None;break;}
        }
    }

    pub fn drain(&mut self) -> Vec<Command> {
        let mut commands=std::mem::take(&mut self.commands);
        if self.muted {
            for command in &mut commands {
                if let Command::Play {gain:value,..} | Command::Gain {value,..}=command {*value=0.0;}
            }
        }
        commands
    }

    /// The "Mute All Sounds" option.
    pub fn set_muted(&mut self,muted: bool) {
        if self.muted==muted {return;}
        self.muted=muted;
        self.commands.extend(self.sources.iter().flatten().map(|voice|Command::Gain {id:voice.id,value:voice.output}));
    }

    pub fn interface(&mut self,encoded: Vec<u8>,frame: Option<AudioFrame>) -> i32 {
        if !self.available || self.config.volumes.sound<=0.0 {return 0;}
        let Some(frame)=frame else {return 0;};
        let gain=native_clamp(self.config.volumes.sound*self.config.volumes.sound,0.0,1.0);
        if gain==0.0 {return 0;}
        self.play_nonspatial(encoded,0x10,gain,80.0,frame)
    }

    fn play_nonspatial(&mut self,encoded: Vec<u8>,flags: u32,gain: f32,radius: f32,frame: AudioFrame) -> i32 {
        let Some(index)=self.take_nonspatial(None,flags,gain,radius,frame) else {return 0;};
        self.commands.push(Command::Play {id:self.next,encoded,gain,spatial:None,looping:false,stream:false});
        index as i32+1
    }

    fn take_nonspatial(&mut self,track: Option<WaitingTrack>,flags: u32,gain: f32,radius: f32,frame: AudioFrame) -> Option<usize> {
        let priority=nonspatial_priority(frame,radius,gain,flags);
        let candidate=state::source_slot(self.config,self.sources.iter().map(|source|source.as_ref().map(|source|(source.identity.flags,source.priority))),priority,flags);
        let index=candidate?;
        if let Some(previous)=self.sources[index].take() {self.commands.push(Command::Stop(previous.id));}
        self.next=self.next.wrapping_add(1);
        let id=self.next;
        self.sources[index]=Some(Voice {id,identity:SourceIdentity {flags,actor:None,sound:Some(u64::from(id))},gain:SourceGain::new(gain,0.0),priority,output:gain,pitch:1.0,spatial:None,track});
        Some(index)
    }

    pub fn play_wav_voice(&mut self,encoded: Vec<u8>,frame: Option<AudioFrame>) -> i32 {
        let gain=native_clamp(self.config.volumes.wav_voice,0.0,1.0);
        let Some(frame)=frame else {return 0;};
        if !self.available || gain==0.0 {return 0;}
        self.play_nonspatial(encoded,WAV_VOICE_FLAGS,gain,VOICE_RADIUS,frame)
    }

    fn play_ogg_voice(&mut self,root: &std::path::Path,file_name: &str,frame: AudioFrame) -> i32 {
        let gain=native_clamp(self.config.volumes.ogg_voice,0.0,1.0);
        let path=root.join("Voice").join(format!("{file_name}.ogg"));
        if !self.available || gain==0.0 || self.failed_tracks.contains(&path) {return 0;}
        if self.sources.iter().flatten().filter(|voice|voice.identity.flags&4!=0).count()>=8 {return 0;}
        let Some(index)=self.take_nonspatial(Some(WaitingTrack {path,ticket:None}),OGG_VOICE_FLAGS,gain,VOICE_RADIUS,frame) else {return 0;};
        self.start_track(index)
    }

    pub fn fade_out_wav_voices(&mut self,fade: f32) {
        for voice in self.sources.iter_mut().flatten() {
            if voice.identity.matches_channel(AudioChannel::WavVoice) {voice.gain.stop(fade);}
        }
    }

    pub fn configure_spatial(&mut self,config: spatial_state::Config) -> Result<(),AudioError> {
        if !config.doppler.is_finite() || config.doppler<0.0 || !config.rolloff.is_finite() {
            return Err(std::io::Error::other("invalid spatial setup").into());
        }
        self.spatial_config=Some(config);
        Ok(())
    }

    pub fn pickup(&mut self,actor: u64,encoded: &[u8],position: Vec3,volume: f32,frame: Option<AudioFrame>) -> Result<i32,AudioError> {
        self.spatial(actor,None,encoded,position,volume,50.0,1.0,0,frame)
    }

    pub fn world(&mut self,sound: &crate::world_sound::WorldSound,frame: Option<AudioFrame>) -> Result<i32,AudioError> {
        self.spatial(sound.actor,Some(sound.key),&sound.encoded,sound.position,sound.volume,sound.radius,sound.pitch,sound.flags,frame)
    }

    pub fn is_playing(&self,actor: u64,sound: u64) -> bool {
        self.sources.iter().flatten().any(|voice|voice.identity.matches_sound(Some(actor),Some(sound)))
    }

    #[allow(clippy::too_many_arguments)]
    fn spatial(&mut self,actor: u64,key: Option<u64>,encoded: &[u8],position: Vec3,volume: f32,radius: f32,pitch: f32,flags: u32,frame: Option<AudioFrame>) -> Result<i32,AudioError> {
        if !self.available {return Ok(0);}
        let Some(frame)=frame else {return Ok(0);};
        let gain=native_clamp(volume*self.config.volumes.sound,0.0,1.0);
        if gain==0.0 {return Ok(0);}
        let priority=state::sound_priority(frame,position.to_array(),radius,gain,flags);
        let candidate=state::source_slot(self.config,self.sources.iter().map(|source|source.as_ref().map(|source|(source.identity.flags,source.priority))),priority,flags);
        let Some(index)=candidate else{return Ok(0);};
        if let Some(previous)=self.sources[index].take() {self.commands.push(Command::Stop(previous.id));}
        let config=self.spatial_config.ok_or_else(||std::io::Error::other("spatial backend not available"))?;
        let scaled=radius*frame.max_radius_multiplier;
        let distance=Vec3::from(frame.view_actor_location).distance(position);
        let initial=native_clamp((scaled-distance)*gain/scaled,0.0,1.0);
        self.next=self.next.wrapping_add(1);
        let id=self.next;
        let pitch=pitch.clamp(0.5,2.0);
        self.sources[index]=Some(Voice {id,identity:SourceIdentity {flags,actor:Some(actor),sound:Some(key.unwrap_or(u64::from(id)))},gain:SourceGain::new(gain,0.0),priority,output:initial,pitch,spatial:Some((position,(distance,scaled))),track:None});
        self.commands.push(Command::Play {id,encoded:encoded.to_vec(),gain:initial,looping:flags&LOOP_FLAG!=0,stream:false,spatial:Some(SpatialParams {position:spatial_state::coordinates(position),reference:radius.max(1.0)*0.04,rolloff:if config.rolloff<=0.0 {1.0}else{config.rolloff},pitch})});
        Ok(index as i32+1)
    }

    pub fn update_spatial(&mut self,frame: Option<AudioFrame>,camera: Mat4,positions: &std::collections::HashMap<u64,Vec3>) -> Result<(),AudioError> {
        let Some(frame)=frame else {
            for slot in &mut self.sources {
                if slot.as_ref().is_some_and(|voice|voice.spatial.is_some())
                    && let Some(voice)=slot.take() {self.commands.push(Command::Stop(voice.id));}
            }
            return Ok(());
        };
        let listener=Vec3::from(frame.view_actor_location);
        let velocity=(listener-self.listener)/state::update_delta(frame.time,self.previous_time);
        self.listener=listener;
        let Some(config)=self.spatial_config else {return Ok(());};
        if self.available {
            let (front,up)=spatial_state::orientation(camera,config.reverse);
            self.commands.push(Command::Listener {position:spatial_state::coordinates(listener),front,up});
        }
        for slot in &mut self.sources {
            let Some((voice,last,scaled))=slot.as_mut().and_then(|voice|{let (last,(_,scaled))=voice.spatial?;Some((voice,last,scaled))}) else {continue;};
            let Some(position)=voice.identity.follow(positions,last) else {
                self.commands.push(Command::Stop(voice.id));
                *slot=None;
                continue;
            };
            voice.spatial=Some((position,(listener.distance(position),scaled)));
            let pitch=match crate::doppler::pitch(spatial_state::coordinates(listener),spatial_state::coordinates(position),spatial_state::source_velocity(velocity),config.doppler) {
                Ok(pitch)=>pitch,
                Err(error)=>{
                    self.commands.push(Command::Stop(voice.id));
                    *slot=None;
                    return Err(std::io::Error::other(error).into());
                }
            };
            self.commands.push(Command::Position {id:voice.id,position:spatial_state::coordinates(position),pitch:pitch*voice.pitch});
        }
        Ok(())
    }

    pub fn update(&mut self,frame: Option<AudioFrame>) {
        let Some(frame)=frame else {return;};
        if self.config.volumes.ui_values().iter().all(|value|*value<=0.0) {return;}
        let delta=state::update_delta(frame.time,self.previous_time);
        self.previous_time=frame.time;
        for slot in &mut self.sources {
            let Some(voice)=slot.as_mut().filter(|voice|voice.track.is_none()) else {continue;};
            match voice.gain.update(delta,state::channel_gain(voice.identity,self.config.volumes),voice.spatial.map(|(_,attenuation)|attenuation)) {
                Some(value) if value!=voice.output => {
                    voice.output=value;
                    self.commands.push(Command::Gain {id:voice.id,value});
                }
                Some(_) => {}
                None => {
                    self.commands.push(Command::Stop(voice.id));
                    *slot=None;
                    continue;
                }
            }
            let other=if voice.identity.is_sound() {80.0}else{VOICE_RADIUS};
            let (position,radius)=voice.spatial.map_or((Vec3::ZERO,other),|(position,(_,scaled))|(position,scaled/frame.max_radius_multiplier));
            voice.priority=state::sound_priority(frame,position.to_array(),radius,voice.gain.base,voice.identity.flags);
        }
    }

    pub fn set_volume(&mut self,channel: AudioChannel,value: f32) {
        match channel {
            AudioChannel::Sound=>self.set_sound_volume(value),
            AudioChannel::Music=>self.config.volumes.music=value,
            AudioChannel::WavVoice=>self.config.volumes.wav_voice=value,
            AudioChannel::OggVoice=>self.config.volumes.ogg_voice=value,
        }
    }

    /// While `voice` speaks there is no music and no sound, as the script of the slides asks.
    pub fn set_slide_show(&mut self, root: &std::path::Path, voice: Option<&str>, frame: AudioFrame) {
        let Some(name)=voice else {return self.end_slide_show();};
        if self.slide_show_volume.is_some() {return;}
        self.slide_show_volume=Some(self.config.volumes.sound);
        self.set_sound_volume(0.0);
        self.stop_channel(AudioChannel::Music);
        let request=music_state::LobbyMusicRequest {name,fade:0.0,looping:0,voice:1,volume:1.0,force:0};
        self.music(root,request,frame);
    }

    fn end_slide_show(&mut self) {
        if let Some(volume)=self.slide_show_volume.take() {
            self.stop_channel(AudioChannel::OggVoice);
            self.set_sound_volume(volume);
        }
    }

    pub fn stop_channel(&mut self,channel: AudioChannel) {
        for slot in &mut self.sources {
            if slot.as_ref().is_some_and(|source|source.identity.matches_channel(channel))
                && let Some(source)=slot.take() {self.commands.push(Command::Stop(source.id));}
        }
    }

    pub fn set_sound_volume(&mut self,value: f32) {
        let old=self.config.volumes.sound;
        self.config.volumes.sound=value;
        if value<=0.0 {
            // A gain of zero cannot be scaled back: a loop starts again when the volume returns.
            for slot in &mut self.sources {
                if let Some(voice)=slot.take_if(|voice|voice.identity.is_sound() && voice.identity.flags&LOOP_FLAG!=0) {
                    self.commands.push(Command::Stop(voice.id));
                }
            }
        }
        for voice in self.sources.iter_mut().flatten() {
            if voice.identity.is_sound() {
                voice.gain.base=types::rescaled_sound_gain(old,value,voice.gain.base);
                voice.output=voice.gain.base;
                self.commands.push(Command::Gain {id:voice.id,value:voice.gain.base});
            }
        }
    }
}


/// Where the ambient sounds of the maps are played.
pub struct AmbientDevice<'a> {
    pub audio: &'a mut Audio,
    pub frame: AudioFrame,
}

impl crate::ambient_sound::AmbientOut for AmbientDevice<'_> {
    fn is_playing(&self,actor: u64,sound: u64) -> bool {
        self.audio.is_playing(actor,sound)
    }
    fn priority(&self,position: Vec3,radius: f32,volume: f32) -> f32 {
        state::sound_priority(self.frame,position.to_array(),radius,volume,crate::world_sound::AMBIENT_FLAG)
    }
    fn play(&mut self,sound: &crate::world_sound::WorldSound) -> bool {
        match self.audio.world(sound,Some(self.frame)) {
            Ok(source)=>source!=0,
            Err(error)=>{log::warn!("sound {}: {error}",sound.name);true}
        }
    }
}

struct MusicBackend<'a> {
    audio: &'a mut Audio,
    root: &'a std::path::Path,
    frame: AudioFrame,
}

pub struct WorldMusic<'a> {
    pub audio: &'a mut Audio,
    pub root: &'a std::path::Path,
    pub frame: AudioFrame,
    pub voice_suffix: &'a str,
    pub wav_voices: &'a std::collections::HashMap<String,Vec<u8>>,
}

impl WorldMusic<'_> {
    fn playing(&self, channel: AudioChannel) -> bool {
        self.audio.sources.iter().flatten().any(|voice|voice.identity.matches_channel(channel))
    }
}

impl crate::zone_music::MusicOut for WorldMusic<'_> {
    fn music_playing(&self) -> bool {self.playing(AudioChannel::Music)}
    fn ogg_voice_playing(&self) -> bool {self.playing(AudioChannel::OggVoice)}
    fn wav_voice_playing(&self) -> bool {self.playing(AudioChannel::WavVoice)}
    fn voice_finished(&self) -> bool {!self.ogg_voice_playing() && !self.wav_voice_playing()}
    fn play_music(&mut self, name: &str, volume: f32) -> i32 {
        let request=music_state::LobbyMusicRequest {name,fade:0.0,looping:0,voice:0,volume,force:0};
        self.audio.music(self.root,request,self.frame)
    }
    fn stop_music(&mut self, handle: i32, fade: f32) {
        self.audio.stop_track(handle,fade);
    }
    fn set_music_volume(&mut self, handle: i32, volume: f32, fade: f32) {
        let music=self.audio.config.volumes.music;
        if let Some(Some(voice))=self.audio.track_slot(handle) {voice.gain.set_music_volume(music,volume,fade);}
    }
    fn play_voice(&mut self, name: &str, ogg: bool) -> i32 {
        if !ogg {return self.wav_voices.get(name).map_or(0,|encoded|self.audio.play_wav_voice(encoded.clone(),Some(self.frame)));}
        self.audio.play_ogg_voice(self.root,&format!("{name}{}",self.voice_suffix),self.frame)
    }
}

impl lobby::LobbyMusic for MusicBackend<'_> {
    fn music_playing(&self) -> bool {
        self.audio.sources.iter().flatten().any(|voice|voice.identity.flags&8!=0)
    }
    fn sound_volume(&self) -> f32 {
        self.audio.config.volumes.sound
    }
    fn set_sound_volume(&mut self, volume: f32) {
        self.audio.set_sound_volume(volume);
    }
    fn stop_music(&mut self, handle: i32, fade: f32) {
        self.audio.stop_track(handle,fade);
    }
    fn play_music(&mut self, request: music_state::LobbyMusicRequest<'_>) -> Result<i32,AudioError> {
        Ok(self.audio.music(self.root,request,self.frame))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use killer_ui::ini::parse_ini;
    fn audio(channels: i32) -> Audio {
        let option=parse_ini("[Audio]\nSoundVolume=0.5\n");
        let alaudio=parse_ini("");
        let mut audio=Audio::new(InitConfig::read(&config::AudioIni {option:&option,alaudio:&alaudio}),channels);
        audio.set_available(true);
        audio
    }
    fn frame() -> AudioFrame {AudioFrame {time:0.0,view_actor_location:[0.0;3],max_radius_multiplier:50.0,realtime:false,replay_recording:false}}
    #[test]
    #[ignore]
    fn all_original_lobby_tracks_normalize_decode_and_follow_desktop_transitions() {
        let root=std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").unwrap());
        let mut client=killer_assets::client::Client::open(&root).unwrap();
        let ini=parse_ini(&client.read_system_text("alaudio.int").unwrap());
        let names=lobby::lobby_sound_names(&ini);
        let mut audio=audio(32);
        audio.config.volumes.music=0.8;
        let request=|name|music_state::LobbyMusicRequest {name,fade:1.5,looping:1,voice:0,volume:1.0,force:0};
        for name in &names {
            audio.stop();audio.drain();
            assert!(audio.music(&root,request(name),frame())>0);
            let commands=audio.drain();
            let [Command::Play {encoded,gain,looping,stream,..}]=commands.as_slice() else {panic!("music command missing")};
            assert_eq!(*gain,0.0);
            assert!(*looping && *stream);
            assert_eq!(&encoded[..4],b"OggS");
            use std::io::Write;
            let mut decoder=std::process::Command::new("ffmpeg").args(["-v","error","-i","pipe:0","-f","null","-"])
                .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).spawn().unwrap();
            decoder.stdin.take().unwrap().write_all(encoded).unwrap();
            let result=decoder.wait_with_output().unwrap();
            assert!(result.status.success(),"{name}: {}",String::from_utf8_lossy(&result.stderr));
        }
        audio.stop();audio.drain();
        audio.configure_lobby(&ini);
        audio.update_lobby(&root,frame(),2,None).unwrap();
        assert_eq!(audio.console.as_ref().unwrap().selected_48,0);
        assert!(matches!(&audio.drain()[..],[Command::Play {stream:true,..}]));
        for step in 1..=20 {audio.update(Some(AudioFrame {time:f64::from(step)*0.1,..frame()}));}
        let voice=audio.sources.iter().flatten().next().unwrap();
        assert!((voice.output-0.8).abs()<1e-6);
        audio.config.volumes.music=0.4;
        audio.update(Some(AudioFrame {time:2.1,..frame()}));
        assert!((audio.sources.iter().flatten().next().unwrap().output-0.4).abs()<1e-6);
        audio.drain();
        audio.update_lobby(&root,AudioFrame {time:2.2,..frame()},4,None).unwrap();
        assert_eq!(audio.console.as_ref().unwrap().selected_48,1);
        assert!(matches!(&audio.drain()[..],[Command::Stop(_),Command::Play {stream:true,..}]));
        let mut world=Audio::new(audio.config,32);
        world.inherit(audio,false);
        assert_eq!(world.sources.iter().flatten().count(),1);
        assert!(world.drain().is_empty());
        let mut lobby=Audio::new(world.config,32);
        lobby.configure_lobby(&ini);
        lobby.inherit(world,true);
        assert!(matches!(&lobby.drain()[..],[Command::Stop(_)]));
        lobby.update_lobby(&root,frame(),2,None).unwrap();
        assert!(matches!(&lobby.drain()[..],[Command::Play {stream:true,..}]));
    }

    #[test]
    fn interface_10476e70_obeys_frame_gain_channels_and_strict_priority() {
        let mut audio=audio(1);
        assert_eq!(audio.interface(vec![1],None),0);
        assert_eq!(audio.interface(vec![1],Some(frame())),1);
        assert!(matches!(&audio.drain()[..],[Command::Play {gain,..}] if *gain==0.25));
        assert_eq!(audio.interface(vec![2],Some(frame())),0);
        audio.config.volumes.sound=0.8;
        assert_eq!(audio.interface(vec![3],Some(frame())),1);
        assert!(matches!(&audio.drain()[..],[Command::Stop(1),Command::Play {id:2,..}]));
        audio.ended(1);
        assert_eq!(audio.interface(vec![4],Some(frame())),0);
        audio.ended(2);
        assert_eq!(audio.interface(vec![5],Some(frame())),1);
        audio.set_available(false);
        assert_eq!(audio.interface(vec![6],Some(frame())),0);
    }
    #[test]
    fn the_voices_of_the_world_play_at_their_own_volumes() {
        use crate::zone_music::MusicOut;
        let root=std::env::temp_dir().join(format!("killer-web-voices-{}",std::process::id()));
        std::fs::create_dir_all(root.join("Voice")).unwrap();
        std::fs::write(root.join("Voice/tutorial-e.ogg"),b"OggS").unwrap();
        let wav_voices=std::collections::HashMap::from([("Voices.warning".to_owned(),vec![1])]);
        let mut audio=audio(4);
        audio.config.volumes=AudioVolumes {sound:0.0,music:0.0,wav_voice:0.7,ogg_voice:0.6};
        let mut out=WorldMusic {audio:&mut audio,root:&root,frame:frame(),voice_suffix:"-e",wav_voices:&wav_voices};
        assert_eq!(out.play_voice("Voices.warning",false),1);
        assert!(out.wav_voice_playing() && !out.ogg_voice_playing() && !out.voice_finished());
        assert_eq!(out.play_voice("tutorial",true),2);
        assert!(out.ogg_voice_playing() && !out.music_playing());
        assert!(matches!(&out.audio.drain()[..],[
            Command::Play {id:1,gain:0.7,stream:false,..},
            Command::Play {id:2,gain:0.6,stream:true,..},
        ]));
        out.audio.fade_out_wav_voices(0.5);
        out.audio.update(Some(AudioFrame {time:0.9,..frame()}));
        assert!(matches!(&out.audio.drain()[..],[Command::Stop(1)]));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn reserved_slots_and_zero_volume_do_not_play() {
        for channels in [-1,0,1,32,33] {
            let mut audio=audio(channels);
            audio.config.use_ambient_slot=true;
            audio.config.ambient_sound_slot=channels.max(0);
            assert_eq!(audio.interface(vec![1],Some(frame())),0);
            audio.config.use_ambient_slot=false;
            audio.config.volumes.sound=0.0;
            assert_eq!(audio.interface(vec![1],Some(frame())),0);
            assert!(audio.drain().is_empty());
        }
    }
    #[test]
    fn muted_sounds_play_on_at_zero_and_come_back() {
        let mut audio=audio(2);
        assert_eq!(audio.interface(vec![1],Some(frame())),1);
        audio.set_muted(true);
        assert_eq!(audio.interface(vec![2],Some(frame())),2);
        assert!(matches!(&audio.drain()[..],[Command::Play {gain:0.0,..},Command::Gain {id:1,value:0.0},Command::Play {gain:0.0,..}]));
        audio.set_muted(false);
        assert!(matches!(&audio.drain()[..],[Command::Gain {id:1,value:0.25},Command::Gain {id:2,value:0.25}]));
        assert_eq!(audio.config.volumes.sound,0.5);
    }
    #[test]
    fn pickups_share_all_channels_follow_actors_and_release_without_stopping_interface() {
        use std::collections::HashMap;
        let mut audio=audio(32);
        audio.configure_spatial(spatial_state::Config {rolloff:0.5,doppler:1.0,reverse:false,disable_pitch:false}).unwrap();
        let mut positions=HashMap::new();
        for actor in 0..32 {
            positions.insert(actor,Vec3::X*100.0);
            assert_eq!(audio.pickup(actor,&[1],Vec3::X*100.0,1.0,Some(frame())).unwrap(),actor as i32+1);
        }
        assert_eq!(audio.pickup(32,&[1],Vec3::X*100.0,1.0,Some(frame())).unwrap(),0);
        assert!(audio.drain().iter().all(|command|matches!(command,Command::Play {gain,spatial:Some(spatial),..} if (*gain-0.48).abs()<1e-6 && spatial.position==[4.0,0.0,-0.0] && spatial.reference==2.0 && spatial.rolloff==0.5)));
        assert_eq!(audio.interface(vec![2],Some(frame())),1);
        assert!(matches!(&audio.drain()[..],[Command::Stop(1),Command::Play {id:33,spatial:None,..}]));
        let moved=AudioFrame {time:1.0,view_actor_location:[10.0,0.0,0.0],..frame()};
        audio.update_spatial(Some(moved),Mat4::IDENTITY,&positions).unwrap();
        audio.update(Some(moved));
        let commands=audio.drain();
        assert!(commands.iter().any(|command|matches!(command,Command::Position {id:2,position,pitch} if *position==[4.0,0.0,-0.0] && *pitch>1.0)));
        assert!(commands.iter().any(|command|matches!(command,Command::Gain {id:2,value} if (*value-0.482).abs()<1e-6)));
        positions.remove(&1);
        audio.update_spatial(Some(AudioFrame {time:2.0,..moved}),Mat4::IDENTITY,&positions).unwrap();
        let commands=audio.drain();
        assert!(!commands.iter().any(|command|matches!(command,Command::Stop(_))),"the sound plays on without its actor");
        assert!(commands.iter().any(|command|matches!(command,Command::Position {id:2,position,..} if *position==[4.0,0.0,-0.0])));
        audio.update_spatial(None,Mat4::IDENTITY,&positions).unwrap();
        assert_eq!(audio.sources.iter().flatten().count(),1);
        assert!(audio.sources.iter().flatten().all(|voice|voice.id==33));
        assert!(!audio.drain().iter().any(|command|matches!(command,Command::Stop(33))));
    }

    #[test]
    fn a_sound_of_the_login_map_plays_as_long_as_the_camera_hears_it() {
        use crate::ambient_sound::{AmbientSounds,LOBBY,Listener,audible,positions};
        let wind=ue2_level::AmbientSound {sound:"AmbSound.Wind.wind_04".into(),location:[0.0;3],kind:ue2_level::AmbientSoundKind::Always,chance:None,start_time:0.0,radius:64.0,volume:190,pitch:64};
        let heard=|x: f32|audible(std::iter::once((LOBBY,std::slice::from_ref(&wind))),&Listener {position:Vec3::X*x,under_water:false,hour:12.0});
        let mut audio=audio(4);
        audio.configure_spatial(spatial_state::Config {rolloff:0.5,doppler:1.0,reverse:false,disable_pitch:false}).unwrap();
        let mut ambient=AmbientSounds::default();
        let mut commands=|x: f32,time: f64| {
            let frame=AudioFrame {time,view_actor_location:[x,0.0,0.0],..frame()};
            audio.update_spatial(Some(frame),Mat4::IDENTITY,&positions(&heard(x)).collect()).unwrap();
            ambient.play(heard(x),time,|_|Some([1].into()),||0,&mut AmbientDevice {audio:&mut audio,frame});
            let commands=audio.drain();
            let count=|test: fn(&Command)->bool|commands.iter().filter(|command|test(command)).count();
            (count(|command|matches!(command,Command::Play {..})),count(|command|matches!(command,Command::Stop(_))))
        };
        assert_eq!(commands(0.0,1.0),(1,0));
        assert_eq!(commands(10.0,2.0),(0,0));
        assert_eq!(commands(20.0,3.0),(0,0));
        assert_eq!(commands(4000.0,4.0),(0,1));
    }

    #[test]
    fn source_velocity_preserves_original_second_scale_and_teleport_limit() {
        assert_eq!(spatial_state::source_velocity(Vec3::new(100.0,-100.0,50.0)),[-0.16,0.16,-0.08]);
        assert_eq!(spatial_state::source_velocity(Vec3::X*8000.0),[0.0;3]);
        let mut audio=audio(1);
        assert!(audio.configure_spatial(spatial_state::Config {rolloff:0.5,doppler:-1.0,reverse:false,disable_pitch:false}).is_err());
    }

    /// Tracks that arrive when the test says so.
    #[derive(Clone,Default)]
    struct Remote(std::rc::Rc<std::cell::RefCell<RemoteState>>);
    #[derive(Default)]
    struct RemoteState {reads: Vec<String>,here: Vec<String>,failed: bool}
    impl TrackFiles for Remote {
        fn read(&mut self,path: &std::path::Path) -> Result<std::io::Result<Vec<u8>>,Ticket> {
            let mut state=self.0.borrow_mut();
            let name=path.file_stem().unwrap().to_string_lossy().into_owned();
            state.reads.push(name.clone());
            if state.here.contains(&name) {Ok(Ok(b"OggS".to_vec()))} else {Err(Ticket)}
        }
        fn arrival(&self,_: &Ticket) -> Arrival {
            let state=self.0.borrow();
            if state.failed {Arrival::Failed} else if state.here.is_empty() {Arrival::Waiting} else {Arrival::Here}
        }
    }
    fn remote_audio() -> (Audio,Remote) {
        let mut audio=audio(4);
        audio.config.volumes.music=0.5;
        let files=Remote::default();
        audio.tracks=Box::new(files.clone());
        (audio,files)
    }
    /// One frame of the world in the music zone `id`.
    fn music_frame(audio: &mut Audio,music: &mut crate::zone_music::ZoneMusic,time: f64,id: i32) {
        let frame=AudioFrame {time,..frame()};
        audio.update(Some(frame));
        let zone=killer_assets::collision::world::MusicZone {tile:String::new(),index:0,music_id:id,looped:true,force_play:true};
        let pawn=crate::zone_music::Pawn {location:[0.0;3],zone:Some(zone),on_vehicle:false};
        let voices=Default::default();
        let mut out=WorldMusic {audio:&mut *audio,root:std::path::Path::new("client"),frame,voice_suffix:"",wav_voices:&voices};
        music.tick(0.1,Default::default(),Some(&pawn),Some(&mut out),|id|Some(format!("track{id}")));
        audio.load_tracks();
    }
    fn plays(commands: &[Command]) -> usize {commands.iter().filter(|command|matches!(command,Command::Play {..})).count()}
    #[test]
    fn a_track_that_waits_is_asked_for_once_and_not_started_after_the_zone_changed() {
        let ((mut audio,files),mut music)=(remote_audio(),crate::zone_music::ZoneMusic::default());
        music.reset();
        for step in 0..20 {music_frame(&mut audio,&mut music,f64::from(step)*0.1,1);}
        assert_eq!(files.0.borrow().reads,["track1"]);
        for step in 20..40 {music_frame(&mut audio,&mut music,f64::from(step)*0.1,2);}
        assert_eq!(files.0.borrow().reads,["track1","track2"]);
        assert_eq!(plays(&audio.drain()),0);
        files.0.borrow_mut().here=vec!["track1".into(),"track2".into()];
        for step in 40..60 {music_frame(&mut audio,&mut music,f64::from(step)*0.1,2);}
        assert_eq!(files.0.borrow().reads,["track1","track2","track2"]);
        assert!(matches!(&audio.drain()[..],[Command::Play {id:2,gain:0.5,..}]));
    }
    #[test]
    fn the_old_track_fades_out_while_the_new_one_waits() {
        let ((mut audio,files),mut music)=(remote_audio(),crate::zone_music::ZoneMusic::default());
        music.reset();
        files.0.borrow_mut().here=vec!["track1".into()];
        music_frame(&mut audio,&mut music,0.0,1);
        assert_eq!(plays(&audio.drain()),1);
        for step in 1..40 {music_frame(&mut audio,&mut music,f64::from(step)*0.1,2);}
        let commands=audio.drain();
        assert_eq!(plays(&commands),0);
        assert!(commands.iter().any(|command|matches!(command,Command::Gain {id:1,value} if *value>0.0 && *value<0.25)));
        assert!(matches!(commands.last(),Some(Command::Stop(1))));
        files.0.borrow_mut().here.push("track2".into());
        music_frame(&mut audio,&mut music,4.0,2);
        assert_eq!(plays(&audio.drain()),1);
    }
    #[test]
    fn a_track_that_does_not_arrive_is_asked_for_again_only_in_the_next_place() {
        let ((mut audio,files),mut music)=(remote_audio(),crate::zone_music::ZoneMusic::default());
        music.reset();
        music_frame(&mut audio,&mut music,0.0,1);
        files.0.borrow_mut().failed=true;
        for step in 1..50 {music_frame(&mut audio,&mut music,f64::from(step)*0.1,1);}
        assert_eq!(files.0.borrow().reads,["track1"]);
        audio.forget_failed_tracks();
        *files.0.borrow_mut()=RemoteState {here:vec!["track1".into()],..Default::default()};
        for step in 50..60 {music_frame(&mut audio,&mut music,f64::from(step)*0.1,1);}
        assert_eq!(files.0.borrow().reads,["track1"]);
        assert_eq!(plays(&audio.drain()),1);
    }
    #[test]
    fn a_track_that_arrives_while_muted_starts_at_zero_and_comes_back() {
        let ((mut audio,files),mut music)=(remote_audio(),crate::zone_music::ZoneMusic::default());
        music.reset();
        audio.set_muted(true);
        music_frame(&mut audio,&mut music,0.0,1);
        files.0.borrow_mut().here.push("track1".into());
        music_frame(&mut audio,&mut music,0.1,1);
        assert!(matches!(&audio.drain()[..],[Command::Play {id:1,gain:0.0,..}]));
        audio.set_muted(false);
        assert!(matches!(&audio.drain()[..],[Command::Gain {id:1,value:0.5}]));

        audio.set_muted(true);
        for step in 2..40 {music_frame(&mut audio,&mut music,f64::from(step)*0.1,2);}
        audio.set_muted(false);
        audio.drain();
        files.0.borrow_mut().here.push("track2".into());
        music_frame(&mut audio,&mut music,4.0,2);
        assert!(matches!(&audio.drain()[..],[Command::Play {id:2,gain:0.5,..}]));
    }
    #[test]
    fn the_fade_in_of_the_lobby_music_begins_when_the_track_does() {
        let (mut audio,files)=remote_audio();
        audio.console=Some(lobby::LobbyConsole::new(std::array::from_fn(|index|format!("lobby{index}"))));
        for step in 0..30 {
            audio.update_lobby(std::path::Path::new("client"),AudioFrame {time:f64::from(step)*0.1,..frame()},2,None).unwrap();
            audio.load_tracks();
        }
        assert_eq!(files.0.borrow().reads,["lobby0"]);
        assert!(audio.drain().is_empty());
        files.0.borrow_mut().here.push("lobby0".into());
        audio.load_tracks();
        audio.update(Some(AudioFrame {time:3.0,..frame()}));
        assert!(matches!(&audio.drain()[..],[Command::Play {gain:0.0,looping:true,..},Command::Gain {value,..}] if *value>0.0 && *value<0.1));
    }
}
