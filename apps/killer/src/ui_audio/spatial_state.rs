use super::AudioError;
use glam::{Mat4,Vec3,Vec4};
use killer_ui::ini::IniFile;

#[derive(Clone, Copy)]
pub struct Config {
    pub rolloff: f32,
    pub doppler: f32,
    pub reverse: bool,
    pub disable_pitch: bool,
}

impl Config {
    pub fn read(ini: &IniFile) -> Result<Self, AudioError> {
        let float = |key| ini.get("ALAudio.ALAudioSubsystem",key).map(super::config::native_atof)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData,format!("ALAudio.{key} ausente")));
        Ok(Self { rolloff:float("Rolloff")?,doppler:float("DopplerFactor")?,
            reverse:ini.bool("ALAudio.ALAudioSubsystem","ReverseStereo").unwrap_or(false),
            disable_pitch:ini.bool("ALAudio.ALAudioSubsystem","DisablePitch").unwrap_or(false) })
    }
}

pub fn coordinates(position: Vec3) -> [f32;3] {
    [position.x*0.04,position.y*0.04,-(position.z*0.04)]
}

/// Front and up of the listener. The camera has +X to the right, +Y up and +Z ahead; `coordinates` mirrors the height,
/// so the axes are mirrored as well. An inverted `up` swaps the two ears.
pub fn orientation(camera_to_world: Mat4, reverse: bool) -> ([f32;3],[f32;3]) {
    let mirrored = |axis: Vec4| [axis.x,axis.y,-axis.z];
    let up = if reverse { -camera_to_world.y_axis } else { camera_to_world.y_axis };
    (mirrored(camera_to_world.z_axis),mirrored(up))
}

pub fn source_velocity(listener_velocity: Vec3) -> [f32;3] {
    let relative = -listener_velocity*0.04;
    if relative.length() > 300.0 {[0.0;3]} else {(relative*0.04).to_array()}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Right, up and front parts of a source as OpenAL and the Web Audio panner see it.
    fn heard(camera_to_world: Mat4, reverse: bool, source: Vec3) -> Vec3 {
        let (front,up) = orientation(camera_to_world,reverse);
        let (front,up) = (Vec3::from(front),Vec3::from(up));
        let source = Vec3::from(coordinates(source*25.0));
        Vec3::new(source.dot(front.cross(up)),source.dot(up),source.dot(front))
    }

    #[test]
    fn a_source_is_heard_on_the_side_of_the_camera_where_it_is() {
        for pitch in [-80.0_f32,-50.0,-45.0,-20.0,0.0,30.0,70.0] {
            for yaw in [0.0_f32,75.0,170.0,-100.0] {
                let ((sin,cos),(rise,flat)) = (yaw.to_radians().sin_cos(),pitch.to_radians().sin_cos());
                let ahead = Vec3::new(cos*flat,sin*flat,rise);
                let right = Vec3::new(-sin,cos,0.0);
                let above = Vec3::new(-cos*rise,-sin*rise,flat);
                let camera = glam::camera::lh::view::look_at_mat4(Vec3::ZERO,ahead,Vec3::Z).inverse();
                for (name,source,wanted) in [
                    ("ahead",ahead,Vec3::Z),("behind",-ahead,-Vec3::Z),("right",right,Vec3::X),("left",-right,-Vec3::X),
                    ("above",above,Vec3::Y),("ahead right",ahead+right,Vec3::new(1.0,0.0,1.0)),
                ] {
                    let got = heard(camera,false,source);
                    assert!(got.abs_diff_eq(wanted,1e-5),"{name}, pitch {pitch}, yaw {yaw}: {got} instead of {wanted}");
                    let got = heard(camera,true,source);
                    let swapped = (got.x+wanted.x).abs() < 1e-5 && (got.z-wanted.z).abs() < 1e-5;
                    assert!(swapped,"{name} with reversed stereo: {got}");
                }
            }
        }
    }
}
