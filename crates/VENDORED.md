# Crates vendored from CanastraEngine

Origin: https://github.com/nascimentolh/CanastraEngine, commit 8fe6cf90cbbdaf890d2822a099087a9bf293da9f (2026-09-17 20:11:32 -0300).
License: Canastra Source License 1.0 (file `LICENSE` of each copied crate). Free use, modification and
redistribution are allowed; selling the software is not. The Killer client is free.

Crates: `ue2-core`, `ue2-package`, `ue2-assets`, `ue2-level`, `l2-crypto`, `l2-catalog`.

Metadata added for LOD: `ue2-assets` keeps `SkeletalMesh.material_texture_indices`
and `textures`, already read from ULodMesh; `l2-catalog` keeps the paths in `Skinned.textures`.
This carries the original texture index of each slot without using the position of the section.
Evidence: `docs/evidence/ui-video-app.md`, GetMaterial106799d0/slot1181067ec80.

Local changes (kept minimal; describe each one here):
- `l2-catalog::ColorOp`: seven more D3D arithmetic operations that L2ColorModifier
  needs, carried through the cache and implemented in WGSL;
  `docs/evidence/l2-color-stage.md`. This alone does not enable the class in the catalog.
  Also added: DISABLE/PREMODULATE, MULTIPLYADD with Arg0=CURRENT and
  DOTPRODUCT3; the raw state keeps ColorArg0 without rewriting it in the helper.
- `l2-catalog`: `l2_color_stage` ports the state transformation of `L2ColorModifier`
  (`d3ddrv.dll`, `10004fe0`) and the blocks of the shader and simple callers, keeping
  the raw D3D operations. Connected to `check_material`, to the callers and to the entry
  `l2_modified_material` with an explicit snapshot; the AlphaBlend/RenderTwoSided defaults
  of the two sibling classes corrected to the defaults of Engine.u. Operations that read
  the null texture implicitly are still refused, with no substitute effect.
  The comparator runs the original bodies. Snapshots of the runtime actor are not connected yet.
  Evidence in `docs/evidence/l2-color-stage.md`.
- `ue2-assets`: `Property::names` decodes compact name arrays for the `L2MovementTag` links; `ue2-level::Actor` also keeps `L2MoveEvent`, and `movers::read_tags` converts an old Name to an Array element like `UStruct::SerializeTaggedProperties` (core.dll, 0x10135250).
- `ue2-level`: `movers.rs` reads `MovableStaticMeshActor` and `Mover` of C4, with the states of `physL2Movement`, `InterpolateTo`, `physMovingBrush` and the change of damage degree, and the four sounds of a `Mover`. Evidence in `docs/evidence/task10-movers.md`; the earlier format `L2MovableStaticMeshActor` stays separate. `read_spin` and `Actor::spin` keep the `RotationRate` of a `StaticMeshActor` with `PHYS_Rotating` that `AActor::physicsRotation` turns without end (Interlude engine.dll, 0x106348e0), and `Actor::moves` tells the actors that leave the pose of the level.
- `Cargo.toml` of each crate: explicit `version`/`edition`/`rust-version`/`license` in place of `workspace = true`; section `[lints]` removed.
- `l2-catalog`: folder `Maps` (`.unr`) added to the file index, to resolve heightmaps and textures embedded in the maps.
- `l2-catalog`: `Catalog::open` reads the root of the client once and matches the folders without case (`animations`, `textures`, `systextures`, `staticmeshes` and `maps` of C4 are lowercase).
- ue2-level: Actor.skins becomes Vec<Option<String>> (Null entries kept) to keep the alignment by section.
- `ue2-assets/src/meshes/skeletal/{mod,lod}.rs`: reads the `.ukx` of C4 (version 123, licensee 27) next to path 37: `check_layout` returns the `Layout`; in 27 the section has no bone map, the LOD has no `LineageWedges` and the `SkeletalMesh` ends one i32 earlier; the wedges come from the packed stream `SkinningData` + `SkinPoints`, and the rigid LODs take their weights from the old tables (or `Bip01_head` without them). Evidence in `docs/evidence/ukx-c4.md`. `read_skeletal_mesh_lod` lets the caller choose the level that is kept; the earlier entry still chooses 0. `section_material_slots` keeps the original u16 index of each section of the chosen level. It does not implement the automatic selection of Render yet.
- `ue2-assets`: `l2-crypto` as a dev-dependency and `tests/c4_umodel.rs`, a comparison with the exports of `umodel` (ignored; `KILLER_CLIENT_DIR` + `UMODEL_OUT`).
- `ue2-assets`: `properties.rs` walks through the bytecode before the defaults with `script.rs`, following `UStruct::SerializeExpr` of C4 (core.dll10132200), with a logical counter separate from the position in the file. Evidence and limits in `docs/evidence/class-script.md`; a test covers all classes of Engine.u/LineageWarrior.u.
- `l2-catalog`: `Catalog::texture_raw` (with `RawTexture`/`RawMip`) exposes all mips of a texture with their raw bytes (DXT still compressed), for a direct upload to the GPU without decoding each mip to RGBA.
- ue2-level: `bsp.rs` keeps the BSP tree (`BspNode`/`BspTree::zone_at`), reads `NumSharedSides`, `NumZones` and `Zones[]` (`ZoneActor` + `Connectivity` + `Visibility` + `LastRenderTime`) after `Verts`, and marks each `BspPolygon` with the zone in front of it; `lib.rs` exposes `Level.bsp_tree`, `Level.zones` and `Level.zone_infos` (new `zones.rs`, our code).
- ue2-level: `ZoneProperties.terrain_zone` reads `bTerrainZone` of `ZoneInfo`, so the scene knows which zone is that of the terrain.
- `l2-crypto`: `decrypt_owned` decrypts the file in its own buffer (no second copy) and `Window` decrypts any part of the payload of the XOR schemes (`Ver111`/`Ver121`, byte by byte) without the rest of the file.
- `l2-catalog`: the `Catalog` keeps only the index (`Package` + export names) of each package and reads only the bytes of the requested export from disk (`seek` + `read` + XOR in place) into a reused work buffer; it never holds whole packages (before, it kept the whole file of every opened package for good, more than 500 MB for the `.ukx` of the characters alone). `Ver413` is still decrypted whole. `release_files()` frees the buffer; `cached_bytes()` measures what is in memory.
- ue2-level: `Actor.sun_affect` reads `bSunAffect` (default `false`, as in the class `Actor`); `Light` (`location`, `radius` = 25·(LightRadius+1), `brightness`, `hue`, `saturation`, `light_type`, `effect`) is read by `pub fn light` from every actor with a `LightType` (class `Light` defaults to steady) and collected in `Level.lights`. Evidence in `docs/evidence/hardware-lights.md`.
- `ue2-assets/src/meshes/skeletal/lod.rs`: the fallback bone of the rigid sections (`Bip01_head`) also matches `Bip01 head`: the `MOrc_m000..m003_m00_bh` of `Orc.ukx` name their bones with a space in place of `_`.
- `ue2-assets/src/meshes/skeletal/lod.rs`: `Layout::Interlude` binds the rigid sections through the old tables (wedges + influences), like C4, in place of the `BoneIndex` of the section: in all faces and hair of `DarkElf.ukx`/`Fighter.ukx` of Interlude that index is 0 (the root), and the face stayed in the bind pose, apart from the head. Without tables the face falls back to `Bip01_head`. `Layout::HighFive` still uses the `BoneIndex`.
- `ue2-assets/src/meshes/skeletal/{mod,lod}.rs`: `Layout::Unlicensed` for the custom `.ukx` of L2Killer (version 123, licensee 0): layout 27 without the f32 array and the i32 at the end of the `SkeletalMesh`; for rigid LODs without old tables, a skeleton of a single bone binds to it. `tests/l2killer_custom.rs` (ignored; `KILLER_CLIENT_DIR`). Evidence in `docs/evidence/ukx-c4.md`, the section on custom packages.
- `l2-catalog`: `material.rs` rewritten as the material of `d3ddrv` (`Material { stages, passes, sorting_level }`, tables of `OutputBlending`/`FrameBufferBlending`/flags of `UTexture`, `Shader`/`Combiner`/`FinalBlend`/`ColorModifier`/`OpacityModifier`, multipass specular), new `uv.rs` (`TexPanner`/`TexOscillator`/`TexRotator`/`TexScaler::GetMatrix` and `UTexture::Tick` as `frame_index`), `fade.rs` with `UFadeColor::GetColor` of C4; exports of one package with the same name are told apart by `Group.Name#index` in the paths the catalog returns. Evidence in `docs/evidence/render-spec.md` §1 and `docs/renders/README.md`.
- `ue2-assets`: `Property.index` (the element index of fixed arrays, dropped before) to read `Cubemap.Faces[6]`; `StaticMesh.uvs2` with the second UV channel (dropped before) for `TexCoordSource`.
- `ue2-assets`: `Property::string` for the property of type 13 (zero-terminated string, compact length that counts the terminator): the class defaults of the L2 pawns store `EmitterClass` as a string (`teleport_npc_sm` of `LineageNPC.u` stores `LineageEffect.teleport_small`), not as a class reference. Evidence: the defaults of `LineageNPC.teleport_npc_sm` in the ignored test `class_emitters`.
- ue2-level: `bsp.rs` reads the rest of `UModel` (`Polys`, `Bounds`, `LeafHulls`, `Leaves`, `Lights`, `Sections` with `FBspVertexStream`, `LightMaps`, `TimeLightMapTextures`/`LightMapTextures`) into `BspRender`, the fields `iSection/iFirstVertex/iLightMap` of the node into `NodeDraw` and the normal of the plane into `BspPolygon.normal`; `0x2000` leaves `HIDDEN` (`render-spec.md` §2.7). `Level.bsp_render`.
- ue2-level: `lighting::sector` reads `UTerrainSector` field by field (`render-spec.md` §3a.1.4: `LightInfos`, 8 intensity maps 17×17, `LayerAllCache`, `PassMask`) in place of the heuristic; `terrain.rs` reads `EdgeTurnBitmap`, `Inverted`, pan/rotation/axis of the layers and the native tail of `ATerrainInfo` (`TerrainNative`: `ToWorld`, `ToHeightmap`, `HeightmapX/Y`, `VertexColors`).
- `ue2-assets/src/meshes/static_mesh.rs`: `Section` keeps `primitives` (`NumPrimitives`, what the engine draws) and `strip` in place of `NumTriangles` (statistics only); the reader goes on after the `IndexBuffer` (`WireframeIndexBuffer`, `CollisionModel`, the two `TLazyArray` skipped through `SeekPos` with `Reader::seek`) and reads the L2 tail by `LicenseeVer` (`StaticMesh.lod: MeshLod { mesh01, mesh02, range01, range02, blend }`, `sway: Sway { frequency, max_angle }`, `billboard`). `l2-catalog::Mesh.lod_meshes` resolves the paths of the two LODs. Evidence in `docs/evidence/render-spec.md` §6.1/§6.6.
- ue2-level: `Actor.hidden/is_static/ignored_range/time_reactor` (`bHidden`, `bStatic`, `bIgnoredRange`, `bTimeReactor` + `ShowTime/HideTime`); `Light.emitter_light_type/time_light`; complete `DecoLayer` (`AlignToTerrain`, `ScaleMap`, `DrawOrder`, `LitDirectional`, `bForceRender`) and `Terrain.deco_layer_offset`; `sky.rs` reads `SkyZoneInfo` (`LensFlare[12]`, offsets, scales), `NSun`/`NMoon` (`Radius`, `Skins[0]`, `SunScale`/`MoonScale`, `EnvType`) into `Level.sky`.
- ue2-level: `fog.rs` reads `L2FogInfo` (`AffectRange`, `FogRange1..5`, `TextureDistance`, `Colors[]` with `CloudColor[]`/`HazeRingColor[]`, `CloudTexture`) into `Level.fog_infos`; `*FogInfo` is no longer read as a zone; `Fog.blend_time` (`DistanceFogBlendTime`) and `ZoneProperties.clear_to_fog_color`; `ue2-assets::Property::colors` (array of `Color`).

- `ue2-assets`: `sound::read_sound` reads FileType and the TLazyArray of USound as Engine
  `10503b50/10377710/10375e30` does; `l2-catalog::Catalog::sound` resolves a Sound export by
  its path. A test covers all 341 sounds of ItemSound/InterfaceSound. Evidence in
  `docs/evidence/ui-audio-app.md`, the section on interface sounds and the serialized USound.

- `ue2-core`: ByteWindow keeps absolute offsets without storing the prefix;
  the export readers in `ue2-assets` accept the window. `ue2-package` uses one
  parser for a slice and for Read+Seek; `l2-catalog` indexes the Plain/111/121 formats
  without allocating the whole package and reads only serial_size. `l2-crypto` checks
  the length and CRC of the payload while streaming. A released Ver413 is loaded again when
  needed. Evidence: `docs/evidence/loading-memory.md`.

- `l2-catalog`: file access goes through `killer-platform::fs`. On native
  it is `std::fs` itself; in the WASM worker it uses the files the user selected,
  with `Read + Seek` over Blob/FileReaderSync. Neither the decryption nor the formats change.
  Evidence: `docs/evidence/web-platform.md`.
- `l2-catalog`: `read_index` opens the index of a package with a byte cipher (`Lineage2Ver111`/`121`) without summing the CRC of the
  whole file. `Window::payload_len` (CRC of the whole file, to decide whether the last 20 bytes are the signed footer) runs only when
  reading the tables, or the end of an export, touches those 20 bytes; otherwise the result is the same with either of the
  two lengths. `Catalog::begin_attempt`/`finish_attempt` undo the caches written during a postponed load attempt.
  `l2-crypto::TRAILER_LEN` became public. Measurements and tests in `docs/evidence/web-platform.md`, the section on loading characters without blocking the frame.
- `l2-catalog`: `is_modifier` accepts `glowmodifier` (class `Engine.GlowModifier` of Interlude, which `npcgrp.dat` names as
  the skin of ghost and zombie monsters, for example `orc_fighter_tr_t00` of Ghost of a General): the material draws its `Material`;
  `GlowColor` has no consumer yet. Before, the node fell through as an unknown leaf and the body came out white.

- `ue2-level`: an actor stores only what differs from its class, and three more class defaults are known. `light_defaults`
  gives the light subclasses their steady `LightType`, their `LightEffect` and `bHidden`; a fogged zone without a stored
  `DistanceFogColor` gets (128, 128, 128, 0); mesh, vertex mesh and ribbon emitters have a `StartSizeRange` of 1, and
  `MeshEmitter.UseMeshBlendMode` is true. The values are those of the Interlude `Engine.u` and `GamePlay.u`.
- `ue2-level`: an actor with `bDeleteMe` is skipped (UnrealEd keeps it in the file while something refers to it), and
  `Emitter.unlit` holds `bUnlit`, true by default. `Emitter.life_span` holds `LifeSpan`, 0 for no limit.
- `ue2-level`: `LevelReader` reads a level export by export, and `read_level_in` runs it over all of them. A load that
  shares its thread with the frame can stop between two exports.
- `ue2-assets`: the collision model and the two distance meshes of a static mesh go through `Package::object_at`, so a
  reference outside the tables is an error; a motion without bone indices lays its tracks from its start bone;
  `Notify.import` is the path of a notify that another package holds, with its class taken from the import.
- `l2-catalog`: `mesh_animation` reads the properties of such a notify from the object in its own package.
- `l2-catalog`: groups (exports of the class `Package`) are left out of the name index (`index_objects`), so a name
  without its group means the object and not a group of the same name.
- `ue2-assets`: a skeletal mesh of the older layout, which stores no normals, gets them from its faces.
- The remaining Portuguese comments, messages and test texts of these crates are translated to English, and so is this file.
- `ue2-level`: surfaces with the flag 0x2000 count as hidden (`HIDDEN_SURFACE_FLAGS`).
- `l2-catalog`: `Catalog::texture_uses_alpha` tells whether a texture sets `bAlphaTexture` or `bMasked`.
- `ue2-level`: `ambient.rs` reads `AmbientSoundObject` into `Level.ambient_sounds`, with the class defaults of the
  Interlude `Engine.u` (`AmbientRandom` 100, `SoundRadius` 64, `SoundVolume` 190, `SoundPitch` 64). It is a
  `LevelObject` without a `Level` reference, so it is recognised by its class.
- `l2-catalog`: a package whose read was given up because of the network is not remembered as missing.
- `l2-catalog`: a test empties its folder first, as an earlier run with the same process id can have left files in it.
- `ue2-assets`, `ue2-level`: the vectors of a counted array are as large as the count, they do not grow by doubling.
