//! A game's per-level looks (engine split stage E2 batch 5: the per-planet tables moved out of the effect code into
//! the game pack). The effects ask `get()` which draws of a level are water, lava, mud, sludge or ice, where its sky paints a
//! sun, which sky shells turn, how its clouds, stars and fog look; a game pack fills a `Looks` (R&C1: rac1/planet_looks.rs) and
//! hands it over in its `Pack`. Without a game (`NONE`) every level keeps its retail look: no liquids or ice, no painted sun,
//! no turning shells, the retail sky (no volumetric clouds), the fog from the retail fog alone. Level = the loaded level index.

/// The fog floor's defaults (engine/viewer/volfog/floor.rs): a cell's ground reach in cells, the least soft height.
pub use crate::viewer::volfog::floor::{REACH as FLOOR_REACH, SOFT_MIN as FLOOR_SOFT_MIN};

/// A liquid that is no water: the look of `fs_water` (its flow slot, engine/viewer/waterfx/levels.rs) a level ocean or a
/// terrain liquid takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liquid {
	Water,
	Lava,
	Plasma,
	Molten,
	ColdWater,
	Mud,
	Sludge,
	/// Bounded local sheet. No ocean displacement, even on a long river.
	ShallowWater,
	/// Opaque colour already contains the bed. Never blend another floor into it.
	OpaqueWater,
}

/// A frozen pool layer, held still: opaque, or clear like still water.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frozen {
	Opaque,
	Clear,
}

/// Longer fur at one place of a body's rest pose (viewer/studio/winner/crowd/coat.rs).
#[derive(Clone, Copy, Debug)]
pub struct Fur {
	/// How much longer than the strand it has, metres.
	pub grow: f32,
	/// Share of its rise from the skin that is taken out of the way it goes on, and of the strand's own that is laid down.
	pub comb: f32,
	pub lay: f32,
	/// The strands that are there lie down too.
	pub settle: bool,
	/// Blades a strand gets, and how far apart they stand (metres).
	pub blades: u32,
	pub spread: f32,
}
/// Materials of a suit: its strands, the parts round which the fur stays short, and those it may touch.
pub struct FurParts {
	pub hair: u32,
	pub free: &'static [u32],
	pub skin: &'static [u32],
}

/// Complete film programs after the Studio integrations, before and after
/// the shoreline material hooks. The camera test applies only to this pair.
pub struct ShoreFilm {
    pub ordinary: [u8; 32],
    pub shoreline: [u8; 32],
    pub absent: fn(u32, [f32; 3]) -> bool,
}

pub struct Looks {
	/// [PC] Where the fur of the player's suit grows longer (RAC_TUNE fur_len).
	pub fur: Option<(&'static FurParts, fn([f32; 3]) -> Fur)>,
	// Water (engine/viewer/waterfx/levels.rs, shore_ref.rs).
	/// The level ocean is this liquid, not water.
	pub ocean_liquid: fn(usize) -> Option<Liquid>,
	/// The level ocean is a fog sheet (the Enhanced water pass leaves it as retail draws it).
	pub fog_sheet_ocean: fn(usize) -> bool,
	/// A liquid drawn as level terrain: its terrain texture index (tfrag face key) and kind.
	pub terrain_liquid: fn(usize) -> Option<(u32, Liquid)>,
	/// The queue-C pool strips that are water, by fx texture.
	pub pool_water_tex: fn(usize) -> &'static [usize],
	/// Pool strips (level, fx texture, additive, FIX) with the cold look, and those held still as ice.
	pub cold_pool: fn(usize, usize, bool, u8) -> bool,
	pub frozen_pool: fn(usize, usize, bool, u8) -> Option<Frozen>,
	/// The fx textures of a sea, a pond and falling water drawn as effect quads, and of a river.
	pub sea_fx_tex: fn(usize) -> &'static [usize],
	pub pond_fx_tex: fn(usize) -> &'static [usize],
	pub fall_fx_tex: fn(usize) -> &'static [usize],
	pub river_fx_tex: fn(usize) -> Option<usize>,
	/// The level's world strips are water.
	pub strips_are_water: fn(usize) -> bool,
	/// The Studio material pack shades an offshore surface on terrain hits.
	pub studio_offshore: fn(usize) -> bool,
	/// Height multiplier of a live opaque ocean. Zero keeps ordinary pools and lakes.
	pub open_swell: fn(usize) -> f32,
	/// [PC] Our own far rocks of the ray geometry are not wanted on this map: they stand beside the way, where the original has nothing.
	pub no_far_rocks: fn(usize) -> bool,
	/// [PC] Boxes of a map (low corner, high corner; none = the whole map) where the disc's own scenery stands instead of the new bodies.
	pub original_shape: fn(usize) -> Option<&'static [[[f32; 3]; 2]]>,
	/// With it: pictures (key, factor on the linear colour) over which the game lays a second, unlit picture our renderer does not have.
	pub original_tone: fn(usize) -> &'static [(u32, [f32; 3])],
	/// With it: classes of the disc's plant table whose bodies of ours take the colour of the disc's instance.
	pub original_tint: fn(usize) -> &'static [u32],
	/// Bodies of the new scenery (layer, mesh) that stand for a thin soft sheet of the disc with solid things on it: their closed plate is taken
	/// out, the disc's sheet is drawn in its place, the things on it stay (winner/plate_cut.rs, `p5/own.rs` Sheets).
	pub soft_plates: fn(usize) -> &'static [(&'static str, usize)],
	/// Rooms whose lamps and baked light take the colour of the light the disc paints there.
	pub room_hue: fn(usize) -> &'static [crate::viewer::room_hue::Room],
	/// A known pair of opaque offshore base and blended fine texture keys.
	pub offshore_layers: fn(usize) -> Option<[usize;2]>,
	/// The measured tide (lowest, highest plane) of the level's sea.
	pub known_tide: fn(usize) -> Option<(f32, f32)>,
	/// The fogged water quads hold several water meshes at different heights (R&C2: the sea plus small program-10 meshes): the
	/// water pass takes each run of quads at one height as its own draw with its own flat plane (waterfx/draws.rs `height_runs`).
	pub split_water_quads: fn(usize) -> bool,
	/// Enable detailed sludge and reserve two slots for emissive liquids without a lava crust.
	pub advanced_liquids: bool,
	/// Studio profiles that add water outside of the scene draw list.
	pub scenic_water: fn(u32) -> bool,
	pub shore_film: Option<ShoreFilm>,
	pub dome_sources: Option<[[u8;32];2]>,
	/// Lit colour of the low mist on a toxic surface, where fitted.
	pub sludge_air: fn(usize) -> Option<[f32; 3]>,
	pub lava_style: fn(usize) -> Option<LavaStyle>,
	/// Select the enhanced material for a submitted world quad. None leaves the
	/// base draw alone. Packs without a selector use the original texture rule.
	pub quad_surface: Option<fn(usize, &crate::prims::WorldQuad) -> Option<Liquid>>,
	/// Additive world effects which precede the pack's translucent weather pass.
	pub before_haze: fn(usize, &crate::viewer::gpu::layer_fx::WorldTri) -> bool,
	/// [R3 b71 C2] Draw the oceans and the effect quads (lava, far scenery) BEFORE the blended moby texels (retail: a blended glass / haze
	/// moby lies over what is behind it). Default off (R&C1 / R&C2 keep their order). Env `RAC_QUADS_FIRST=0` off / `all` on for every level.
	pub quads_before_blend: fn(usize) -> bool,
	/// On mixed fogged passes, enhance only quads with this texture key.
	/// None retains the full surface list.
	pub water_quad_texture: fn(usize) -> Option<usize>,
	/// [R3 b72 W3] The level's `water_quad_texture` quads are ONE flat opaque surface: the fogged quads wholly under it (seen from
	/// above) are not drawn, as the PS2's opaque water hides them (viewer/gpu/draw/water_cover.rs). Default off (R&C1 / R&C2).
	pub water_covers_below: fn(usize) -> bool,
	// The sky (post.rs, gpu/lighting.rs, gpu/sky_water.rs, star.rs, starfield.rs, volclouds/params.rs).
	/// The direction towards the sun the level's sky paints.
	pub sky_sun: fn(usize) -> Option<[f32; 3]>,
	/// A level whose sky paints no sun the pack knows (`sky_sun` None): Sun rays come from the level's key light instead (the light
	/// Dynamic shadows take, sunshadow.rs `key_light`: the brighter of light 0's pair, off below the horizon or when dim).
	pub rays_from_key: fn(usize) -> bool,
	/// The Enhanced sun (shadows, sky map, fog, clouds) follows the painted sun; `sky_key_lit`: the Enhanced shading too (light
	/// slot 0 of the frame uniforms: moby and hero shading, Metal highlights on the world and mobys, fog glow, smoke).
	pub sky_key: fn(usize) -> bool,
	pub sky_key_lit: fn(usize) -> bool,
	/// Of the `sky_key` levels, those whose water sky map (waterfx/skymap.rs: the water's shading from the ground towards the sun)
	/// follows the painted sun too; the others keep retail's key light there (an approved water look stays as it was).
	pub sky_key_water: fn(usize) -> bool,
	/// The z angle of a sky shell (level, shell, game frame), None for a shell that keeps its orientation.
	pub shell_angle: fn(usize, usize, u32) -> Option<f32>,
	/// The face key (without wrap bits) of the sky patch the animated star takes over.
	pub star: fn(usize) -> Option<u32>,
	/// The star field's twinkle dip depth.
	pub twinkle: fn(usize) -> f32,
	/// The cloud look (None: the retail sky stays), the retail sky shell draws the cloud sky replaces (a bit per draw), and
	/// whether it draws its own sun disc.
	pub clouds: fn(usize) -> Option<CloudLook>,
	pub sky_mask: fn(usize) -> u64,
	pub sun_disc: fn(usize) -> bool,
	/// The sea of clouds a level's towers stand in (viewer/cloudsea.rs); None: the sky's own picture stays.
	pub cloud_sea: fn(usize) -> Option<CloudSea>,
	/// A level with no sun to cast from (space and the ship insides under their roofs): Dynamic shadows draw no cascades there
	/// and the retail shadows stay (sunshadow.rs `casts`).
	pub sunless: fn(usize) -> bool,
	/// A level whose world (terrain, ties, shrubs) casts no Dynamic shadow, only the mobys do: its baked colours do not follow
	/// the key light (R&C2: light 0 lights the mobys; trees and roofs would lay one slab over painted-lit ground, rac2/looks.rs).
	pub sun_mobys_only: fn(usize) -> bool,
	/// [PC] b103 W: on a `sun_mobys_only` level, the objects that cast besides the mobys the pack lists: every tie and every
	/// moby whose world sphere is no bigger than these radii (crates, posts, railings, machines); terrain, shrubs, the world batch
	/// and bigger ties / mobys still cast nothing (their shadows are painted). None: only the listed mobys (sunshadow.rs `lists`).
	pub sun_small_casters: fn(usize) -> Option<SmallCasters>,
	/// [PC] b103 W2 (R&C2 report R60, big buildings cast like R&C1): the lowest elevation (sine) the sun cascades' light may stand at on
	/// `level`; 0 or anything under the engine's own floor (sunshadow.rs `MIN_RISE`, 35 deg) keeps that floor. A steeper light keeps
	/// a tall building's shadow near its foot instead of laying it over a whole square the level paints lit.
	pub sun_min_rise: fn(usize) -> f32,
	/// [PC] b103 W4 (R60 rest): a world surface (terrain, tie, shrub) that faces away from the cascades' light takes no cast shadow
	/// on `level` (sunrecv.wgsl `sun_baked`, smooth over N.L 0..0.25 of the drawn face): its baked colour already holds that side's
	/// shade, and under a raised key light a wall facing away stood in its own shadow (R&C2 Endako 0145). Grass keeps its shadow.
	pub sun_face_test: fn(usize) -> bool,
	/// [PC] b75 SH (R&C3 G8): a world surface with a roof straight above it (the static world seen from straight above,
	/// viewer/sunshadow/roof.rs) takes no cast sun shadow on its baked colour on `level` (sunrecv.wgsl `sun_roof`): the game bakes a
	/// room's own light into its colours, and the cascades laid the roof's shadow over every interior. Open sky above: unchanged.
	pub sun_roof_free: fn(usize) -> bool,
	/// [PC] b75 SH2 (R&C3 "more shadows from the sun"): the sun shadows reach this far on `level` (view metres; 0 = the quality's own reach,
	/// 110 m at High): a 4th cascade from the last split out to it (viewer/sunshadow.rs `with_far`; Medium and High).
	pub sun_far: fn(usize) -> f32,
	// The fog (volfog/density.rs, volfog/floor.rs).
	/// Open-air haze 0..1 on top of the retail fog weight, and the highest world z the fog pool's top may stand at.
	pub air: fn(usize) -> f32,
	/// [PC] Share of a level's air and distance fog that stays with Draw distance High (1 = all of it).
	pub far_air: fn(usize) -> f32,
	/// A level whose fog volume keeps the retail fog's shape: the sky stays clear (retail never fogs the sky: a sky pixel gets no
	/// march and no floor, volfog/scatter.rs `end_depth`, volfog.rs `fs_apply`) and the march starts at the retail fog's near
	/// distance (retail fogs nothing nearer, scatter.rs `fs_march`). R&C2: its fog colours do not match its skies (rac2/looks.rs).
	pub retail_fog_shape: fn(usize) -> bool,
	pub pool_cap: fn(usize) -> f32,
	/// The fog floor's shape, and whether the level's bottom is a liquid (no floor).
	pub fog_floor: fn(usize) -> FogFloor,
	pub liquid_bottom: fn(usize) -> bool,
	// Ice and vegetation (icefx.rs, vegfx/).
	/// The ice textures: (tie keys, shrub keys).
	pub ice_keys: fn(usize) -> (&'static [u32], &'static [u32]),
	/// A dark swamp level (its plants grow on any ground texture), a level whose waters are natural (sea plants).
	pub swamp: fn(usize) -> bool,
	pub natural_water: fn(usize) -> bool,
	/// Lawns are planted as a field (vegfx/lawn.rs `field`).
	pub lawn_field: bool,
	// The retail glow (retail_glow.rs, a pack that feeds glow runs).
	/// [b18 E2] The retail glow also draws under the Enhanced image (post on): R&C3, whose post chain has no glow mask of its own, so
	/// without it the native lamps lose their halo and the GS thread runs the PS2 bloom chain again (gs_bloom.rs `publish_glow`).
	pub retail_glow_post: fn(usize) -> bool,
}

impl Looks {
	/// A `sky_key_lit` level whose water does not follow the painted sun (`sky_key_water` false): the water's bed and mirror
	/// passes keep retail's key light in light slot 0 (gpu/lighting.rs `water_uniforms`), so the approved water stays as it was.
	pub fn water_keeps_key(&self, level: usize) -> bool {
		(self.sky_key_lit)(level) && !(self.sky_key_water)(level)
	}
}

/// No game: every level keeps its retail look.
pub const NONE: Looks = Looks {
	fur: None,
	ocean_liquid: |_| None,
	fog_sheet_ocean: |_| false,
	terrain_liquid: |_| None,
	pool_water_tex: |_| &[],
	cold_pool: |_, _, _, _| false,
	frozen_pool: |_, _, _, _| None,
	sea_fx_tex: |_| &[],
	pond_fx_tex: |_| &[],
	fall_fx_tex: |_| &[],
	river_fx_tex: |_| None,
	strips_are_water: |_| false,
	studio_offshore: |_| false,
	open_swell: |_| 0.,
	no_far_rocks: |_| false,
	original_shape: |_| None,
	original_tone: |_| &[],
	original_tint: |_| &[],
	soft_plates: |_| &[],
	room_hue: |_| &[],
	offshore_layers: |_| None,
	known_tide: |_| None,
	split_water_quads: |_| false,
	advanced_liquids: false,
	scenic_water: |_| false,
	shore_film: None,
	dome_sources: None,
	sludge_air: |_| None,
	lava_style: |_| None,
	quad_surface: None,
	before_haze: |_, _| false,
	quads_before_blend: |_| false,
	water_quad_texture: |_| None,
	water_covers_below: |_| false,
	sky_sun: |_| None,
	rays_from_key: |_| false,
	sky_key: |_| false,
	sky_key_lit: |_| false,
	sky_key_water: |_| false,
	shell_angle: |_, _, _| None,
	cloud_sea: |_| None,
	star: |_| None,
	twinkle: |_| 0.35,
	clouds: |_| None,
	sky_mask: |_| 0,
	sun_disc: |_| false,
	sunless: |_| false,
	sun_mobys_only: |_| false,
	sun_small_casters: |_| None,
	sun_min_rise: |_| 0.0,
	sun_face_test: |_| false,
	sun_roof_free: |_| false,
	sun_far: |_| 0.0,
	air: |_| 1.0,
	far_air: |_| 1.0,
	retail_fog_shape: |_| false,
	pool_cap: |_| f32::INFINITY,
	fog_floor: |_| FogFloor::PLAIN,
	liquid_bottom: |_| false,
	ice_keys: |_| (&[], &[]),
	swamp: |_| false,
	natural_water: |_| false,
	lawn_field: false,
	retail_glow_post: |_| false,
};

/// [PC] b133 LV1: how a level's Enhanced lava looks (viewer/lavafx). The crust tile (lavafx/lavabook.rgba.z) repeats every `tile`
/// world units and flows along `heading` (radians, world x towards y) by `flow` whole tiles per 512 s (the fire clock's period,
/// so the loop has no seam); the lava lights rock and objects within `reach` units of it, up to `height` above it, at `light` gain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LavaStyle {
	pub tile: f32,
	pub heading: f32,
	pub flow: u32,
	pub reach: f32,
	pub height: f32,
	pub light: f32,
}

impl LavaStyle {
	/// The default look: a 9 m tile (plates about 1.3 m) drifting 5 tiles per 512 s (about 0.09 m/s), light 5 m round, 7 m up.
	pub const DEFAULT: LavaStyle = LavaStyle { tile: 9.0, heading: 0.6, flow: 5, reach: 5.0, height: 7.0, light: 1.0 };
}

/// [PC] b103 W: the largest world-sphere radius (world units) of a tie / a moby that still casts on a `sun_mobys_only` level
/// (`Looks::sun_small_casters`); b103 W2: `f32::INFINITY` = every tie / moby (a moby whose sphere is not known too).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmallCasters {
	pub tie: f32,
	pub moby: f32,
	/// [PC] b103 W6: a tie whose box bottom lies more than this many world units above the eased camera height does not cast
	/// (overhead structures: R&C2 Aranos' Flying Lab ties 10..40 m above the glass corridor laid it dark under the raised light);
	/// `f32::INFINITY` = no such rule. Mobys are not asked.
	pub roof: f32,
}

/// A sea of clouds (viewer/cloudsea.rs). Colours as the finished picture has them, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CloudSea {
	/// The sunny tops, the hollows, and what the far sea fades to.
	pub lit: [f32; 3],
	pub dark: [f32; 3],
	pub far: [f32; 3],
	/// Towards the sun, unit length.
	pub sun: [f32; 3],
	/// Metres its mean top lies above the lowest ends of the feet (never more than .6 of a strip).
	pub over: f32,
	/// Height of the lumps (1 = some 15 m up and down) and metres over which the top is soft.
	pub swell: f32,
	pub soft: f32,
	/// Radius of the circle the wind goes round in 512 s, in metres.
	pub wind: f32,
}

/// How a planet's sky takes clouds: the mix of the four genera (engine/viewer/volclouds/genera.rs) and their altitudes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CloudLook {
	/// Coverage (0..1) of each genus: cumulus (single heaps of many sizes, from small puffs to towers), stratocumulus (a broad deck
	/// of soft rolls low in the shell), altocumulus (rippled wave bands higher up), cirrus (thin streaks) and cirrocumulus (small
	/// cells in patches) in the veil at the top.
	pub cu: f32,
	pub sc: f32,
	pub ac: f32,
	pub ci: f32,
	pub cc: f32,
	/// Vertical development of the cumulus: 0 flat fair-weather heaps, 0.5 congestus, 1 cumulonimbus towers to the shell's top.
	pub tower: f32,
	/// Cloud shell base and top (the tallest towers), the altocumulus band and the cirrus veil above the level's reference height
	/// (world units).
	pub base: f32,
	pub top: f32,
	pub mid: f32,
	pub high: f32,
	/// Extinction scale (thicker, darker clouds above 1) and the distance of the aerial haze (world units).
	pub density: f32,
	pub haze: f32,
	/// Wind speed (world units per second) and heading (radians).
	pub wind: f32,
	pub heading: f32,
	/// Sun gain and how far the sun's colour leans to the painted sun's hue (0 the key light's colour, 1 the painted hue).
	pub sun: f32,
	pub hue: f32,
	/// 0 day; 1 dusk: dark bodies lit by the sky away from the low sun, the thin fringes catching it.
	pub dusk: f32,
	/// Gain of the dusk ambient (the sky away from the sun lights the bodies).
	pub dusk_amb: f32,
	/// Gain of the sky ambient on the cloud bodies (brighter bodies against a bright hazy sky above 0.9).
	pub amb: f32,
	/// Scale of the cloud fields and shapes (1 = weather tile 14000, shape tile 3000 world units).
	pub size: f32,
	/// Extra cumulus coverage of the far band low in the sky (on top of `cu`).
	pub farcov: f32,
	/// Grade of the sky model (0 the painted sky's colours; 1 paler, softer, hazier toward the horizon).
	pub pale: f32,
	/// Exposure of the cloud light, and extra soft multi-scattered light in the bodies (softer, lower-contrast shading).
	pub expo: f32,
	pub soft: f32,
	/// The main light's colour in place of the level key light's (night: a cool moonlight; storm: a flat grey), or None.
	pub tint: Option<[f32; 3]>,
	/// Cumulonimbus form (1 on the storm levels: leaning towers of their own height and width with cauliflower crowns, all on the
	/// shell's base; 0 the fair-weather towers of the heaps), the fringe light's gain (times `dusk`), the silver lining (1 the full
	/// forward glow toward the sun, 0 none: an overcast), the undersides' light (below 1 darker) and how soft the cloud surfaces are
	/// (0 crisp painted masses; above 0 diffuse, no hard edges).
	pub form: f32,
	pub rim: f32,
	pub lining: f32,
	pub under: f32,
	pub feather: f32,
}

/// One level's floor shape: `lift` raises the clear top,
/// `soft` is the least soft height, `cap` the most (a short soft top = a crisp fog deck), `reach` the ground map's reach in cells.
pub struct FogFloor {
	pub lift: f32,
	pub soft: f32,
	pub cap: f32,
	pub reach: usize,
	/// How far the floor's colour is pulled from the retail fog colour toward grey (0..1).
	pub desat: f32,
	/// How far it is then pulled toward `under` (0..1): what retail shows under the level (its sky below the horizon, gamma-space
	/// GS bytes), which its alpha-faded bottoms fade into.
	pub to_under: f32,
	pub under: [u8; 3],
	/// One clear top for the whole level (the level's lowest clear top), not the per-cell ground.
	pub flat: bool,
	/// Extinction scale (x `SIGMA`): a thin floor under a tall soft top fades what goes down into it over many units.
	pub sigma: f32,
	/// > 0: the clear top over the void lies this far over the render geometry's bottom there, not at the nearest ground (`lower_voids`).
	pub void_fade: f32,
}

impl FogFloor {
	/// A plain floor: the fog colour, the least soft height, the ground map's reach.
	pub const PLAIN: FogFloor = FogFloor { lift: 0.0, soft: FLOOR_SOFT_MIN, cap: 1.0e9, reach: FLOOR_REACH, desat: 0.0, to_under: 0.0, under: [0; 3], flat: false, sigma: 1.0, void_fade: 0.0 };
}

#[cfg(any(test, feature = "test-api"))]
thread_local! {
	static TEST: std::cell::Cell<Option<&'static Looks>> = const { std::cell::Cell::new(None) };
}

/// Tests: runs `f` with `looks` as this thread's looks.
#[cfg(any(test, feature = "test-api"))]
pub(crate) fn with<R>(looks: &'static Looks, f: impl FnOnce() -> R) -> R {
	TEST.with(|t| t.set(Some(looks)));
	let r = f();
	TEST.with(|t| t.set(None));
	r
}

/// The game's looks (`Pack::looks`), or `NONE`.
#[inline]
pub fn get() -> &'static Looks {
	#[cfg(any(test, feature = "test-api"))]
	if let Some(l) = TEST.with(|t| t.get()) {
		return l;
	}
	crate::pack::get().looks
}
