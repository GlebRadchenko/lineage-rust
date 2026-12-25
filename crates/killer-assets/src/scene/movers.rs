use super::{MeshDraw, props};
use crate::{client::Client, options::ClippingRange, pace::{Pace, at_once}};
use ue2_level::{
    Level, Placement,
    movers::{L2Movement, Mover},
};

#[derive(Debug, Clone, PartialEq)]
pub struct MovingAsset {
    pub name: String,
    pub mesh: Option<String>,
    pub origin: Placement,
    pub movement: Option<L2Movement>,
    pub mover: Option<Mover>,
    /// Rotator units per second of an actor that turns without end.
    pub spin: Option<[i32; 3]>,
    pub draws: Vec<MeshDraw>,
    pub grades: [Vec<MeshDraw>; 7],
    pub attached: Vec<AttachedActor>,
    /// `UStaticMesh::bUseBillBoard`: the engine yaws the actor toward the viewer every frame.
    pub billboard: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttachedActor {
    pub name: String,
    pub origin: Placement,
    pub emitter: Option<usize>,
}

pub fn attached_actors(level: &Level, actor: &ue2_level::Actor) -> Vec<AttachedActor> {
    level
        .actors
        .iter()
        .filter(|child| {
            child.movement_event.as_ref().is_some_and(|event| {
                actor
                    .movement_tags
                    .iter()
                    .take(12)
                    .take_while(|t| !t.eq_ignore_ascii_case("None"))
                    .any(|t| t.eq_ignore_ascii_case(event))
            })
        })
        .map(|child| AttachedActor {
            name: child.name.clone(),
            origin: child.placement,
            emitter: level
                .actors
                .iter()
                .filter(|a| a.class.eq_ignore_ascii_case("Emitter"))
                .position(|a| a.name == child.name),
        })
        .collect()
}

pub fn build(client: &mut Client, level: &Level, clipping: &ClippingRange) -> Vec<MovingAsset> {
    let mut builder = props::Builder::new(level);
    at_once(async |pace| paced(pace, client, level, clipping, &mut builder).await)
}

/// The ids of these actors start after the level's own ones, because they are drawn apart from the static ones: the ids
/// key the renderer's range/LOD view state, so two actors must not share one.
pub(super) async fn paced(
    pace: &Pace,
    client: &mut Client,
    level: &Level,
    clipping: &ClippingRange,
    builder: &mut props::Builder,
) -> Vec<MovingAsset> {
    builder.next_actor = level.actors.len() as u32;
    let actors: Vec<_> = level
        .actors
        .iter()
        .filter_map(|a| {
            let billboard = !a.moves() && builder.billboard(client, a);
            (a.moves() || billboard).then_some((a, billboard))
        })
        .collect();
    let mut moving = Vec::with_capacity(actors.len());
    for (actor, billboard) in actors {
        let draws = builder.build(client, level, clipping, std::iter::once(actor));
        let grades = std::array::from_fn(|i| {
            let Some(path) = actor.mover.as_ref().and_then(|m| m.meshes[i].as_ref()) else {
                return Vec::new();
            };
            let mut grade = actor.clone();
            grade.static_mesh = Some(path.clone());
            grade.lighting.clear();
            builder.build(client, level, clipping, std::iter::once(&grade))
        });
        moving.push(MovingAsset {
            name: actor.name.clone(),
            mesh: actor.static_mesh.clone(),
            origin: actor.placement,
            movement: actor.l2_movement.clone(),
            mover: actor.mover.clone(),
            spin: actor.spin,
            draws,
            grades,
            attached: attached_actors(level, actor),
            billboard,
        });
        pace.rest().await;
    }
    moving
}
