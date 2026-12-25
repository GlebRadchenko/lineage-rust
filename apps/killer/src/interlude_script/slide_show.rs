//! `TeaserSlideWnd`: the slides with a voice that a quest shows over the whole screen.

use killer_ui::draw::DrawList;
use killer_ui::window::Rect;
use killer_ui::xdat_view;
use l2_xdat::{Alignment, Anchor, Kind, Node, Texture, Window};

use super::host::Overlay;

pub const WINDOW: &str = "TeaserSlideWnd";
/// The script puts the interface in this state for as long as the slides last. In `interface.xdat` it has no window but
/// this one and no shortcut keys.
pub const UI_STATE: &str = "SlideQuestState";

/// The frame around the slides. The script gives it the focus, which puts it in front of the others.
const FRAME: &str = "OutsideFrame12";

/// `NCObject::LoadTexture` (0x1003f630) takes it for a file that is not there. The slides have three such names: of the
/// back, of the boards at the edges and of the slide before the last emblem.
const BLACK: &str = "Default.BlackTexture";

/// Of `show_anim` and `hide_anim`: the window fades.
const ANIM_FADE: i32 = 3;

fn slides(window: &Window) -> impl DoubleEndedIterator<Item = &Window> {
    window.children.iter().filter_map(|node| match &node.kind {
        Kind::Window(slide) => Some(slide.as_ref()),
        _ => None,
    })
}

fn textures(nodes: &[Node]) -> impl Iterator<Item = (&str, &Texture)> {
    nodes.iter().filter_map(|node| match &node.kind {
        Kind::Texture(texture) => Some((node.base.name.as_str(), texture)),
        _ => None,
    })
}

/// The seconds in which each slide comes and goes.
pub fn fades(window: &Window) -> impl Iterator<Item = (String, (f32, f32))> {
    let seconds = |info: [i32; 2]| f32::from_bits(info[1] as u32);
    slides(window)
        .filter(|slide| slide.show_anim == ANIM_FADE && slide.hide_anim == ANIM_FADE)
        .map(move |slide| (key(slide), (seconds(slide.show_anim_info), seconds(slide.hide_anim_info))))
}

fn key(slide: &Window) -> String {
    format!("{WINDOW}.{}", slide.base.name)
}

/// From the back to the front. The client keeps the windows that are always on top in front of the others. Among them
/// a later one of the file covers an earlier one, among the others an earlier one covers a later one.
fn back_to_front(window: &Window) -> impl Iterator<Item = &Window> {
    let on_top = |slide: &&Window| slide.base.always_on_top > 0;
    let is_frame = |slide: &&Window| slide.base.name == FRAME;
    let back = slides(window).rev().filter(move |slide| !on_top(slide));
    let front = slides(window).filter(move |slide| on_top(slide) && !is_frame(slide));
    back.chain(front).chain(slides(window).filter(is_frame))
}

pub fn paint(list: &mut DrawList, window: &Window, overlay: &Overlay, screen: (i32, i32), missing: &[String]) {
    let mut draw = |texture: &Texture, file: &String, rect: Rect, alpha: i32| {
        let alpha = alpha as f32 / 255.0;
        if missing.contains(file) {
            // its alpha is 0 and it has no alpha flags, so it covers like the images of a page
            list.draw_page_image(rect.x, rect.y, rect.w, rect.h, BLACK, alpha);
        } else {
            stretch(list, texture, file, rect, alpha);
        }
    };
    let whole = Rect::new(0, 0, screen.0, screen.1);
    for (_, texture) in textures(&window.children) {
        draw(texture, &texture.file, whole, 255);
    }
    for slide in back_to_front(window) {
        let key = key(slide);
        let shown = overlay.shown.get(&key).copied().unwrap_or(slide.hidden == 0);
        let alpha = overlay.alphas.get(&key).copied().unwrap_or(if shown { 255 } else { 0 });
        let Some(&size) = overlay.sizes.get(&key).filter(|size| size.0 > 0 && alpha > 0) else { continue };
        // the script puts every slide in the middle and the two boards beside them at the edges
        let side = match slide.base.name.as_str() {
            "billboardleft" => Alignment::CenterLeft,
            "billboardright" => Alignment::CenterRight,
            _ => Alignment::Center,
        };
        let anchor = Anchor { parent: side, this: side, ctrl: String::new(), x: 0, y: 0 };
        let (x, y) = xdat_view::place(Some(&anchor), whole, size);
        let (dx, dy) = overlay.offsets.get(&key).copied().unwrap_or_default();
        for (name, texture) in textures(&slide.children) {
            let file = overlay.textures.get(&format!("{key}.{name}")).unwrap_or(&texture.file);
            draw(texture, file, Rect::new(x + dx, y + dy, size.0, size.1), alpha);
        }
    }
}

fn stretch(list: &mut DrawList, texture: &Texture, file: &str, rect: Rect, alpha: f32) {
    let part = |size: f32, whole: i32| if size > 0.0 { size as i32 } else { whole };
    let (width, height) = (part(texture.u_size, rect.w), part(texture.v_size, rect.h));
    list.draw_texture(rect.x, rect.y, rect.w, rect.h, texture.u, texture.v, width, height, file, alpha);
}
