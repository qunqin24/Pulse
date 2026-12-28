//! Open Bot Avatar's own renderer, run in QuickJS. The bundled script is the
//! file the Mac app ships, unchanged.
use crate::fluffy::Raw;
use rquickjs::{Context, Ctx, Function, Object, Runtime, TypedArray};
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

const SCRIPT: &str = include_str!("../../../../Sources/Pulse/Resources/open-bot-avatar.js");
const GALLERY: &str = include_str!("../../../../Sources/Pulse/Resources/open-bot-avatars.json");

/// What Pulse writes around it (the Mac's `glue`): it keeps the validated
/// definitions and one animator a drawing, returns each frame as JSON, and
/// hands the fluffy renderer the original's meshes, sockets and dye.
const GLUE: &str = r#"var PulseAvatars = (function () {
  var OBA = OpenBotAvatar, defs = {}, order = [], animators = {}, told = {};
  function load(galleryText) {
    OBA.examples.concat(JSON.parse(galleryText)).forEach(function (d) {
      var result = OBA.validateAvatar(d);
      if (result.ok && !defs[result.value.id]) {
        defs[result.value.id] = result.value;
        order.push(result.value.id);
      }
    });
    return JSON.stringify(order);
  }
  function frame(askText) {
    var ask = JSON.parse(askText), def = defs[ask.figure];
    if (!def) return null;
    var animator = animators[ask.key] || (animators[ask.key] = OBA.createAnimator());
    var step = animator.step({ now: ask.now, state: ask.state, mood: ask.mood, target: null,
                               reducedMotion: ask.still });
    var out = OBA.liveFrame(def, {
      time: ask.time, state: ask.state, mood: ask.mood, stateAge: step.stateAge,
      motionBlend: step.motionBlend, gaze: step.gaze, reducedMotion: ask.still,
      size: ask.size, color: ask.colour
    });
    if (ask.fluffy) {
      out.sockets = out.surface.eyes.map(function (e) {
        var r = OBA.socketRegion(e.mark);
        return { cx: r.cx, cy: r.cy, w: r.w, h: r.h, span: r.span,
                 exposed: OBA.exposedHeight(r.w, r.h), key: OBA.socketKey(e.mark) };
      });
    } else {
      delete out.surface;
    }
    // An outline is handed over once: a body has dozens, which never change.
    if (ask.all) told = {};
    out.paths = (out.paths || []).filter(function (p) {
      return !told[p.id] && (told[p.id] = true);
    });
    return JSON.stringify(out);
  }
  function forget(key) { delete animators[key]; }
  function describe(shape, m, eyeZ) {
    var b = shape.bounds, from = m.coarse.start;
    return { vertices: m.vertices, indices: m.indices.subarray(from, from + m.coarse.count).slice(),
             roots: m.roots, bounds: [b.minX, b.minY, b.maxX, b.maxY],
             halfDepth: OBA.halfDepth(shape), eyeZ: [eyeZ[0], eyeZ[1]] };
  }
  function mesh(id) {
    var def = defs[id];
    if (!def) return null;
    var vol = OBA.preparedVolume(def).vol;
    return describe(vol, OBA.buildMesh(vol), vol.eyeZ);
  }
  // The model marks.js gives a dot or a bar: a capsule 12 units in radius.
  function markMesh(aspect) {
    var radius = 12, half = radius * aspect;
    var model = { radius: radius, bounds: { minX: -radius, maxX: radius, minY: -half, maxY: half } };
    return describe(model, OBA.buildMesh(model), [0, 0]);
  }
  function ramp(colour) {
    return OBA.dyeRamp([colour >> 16, (colour >> 8) & 255, colour & 255]);
  }
  return { load: load, frame: frame, forget: forget, mesh: mesh, markMesh: markMesh, ramp: ramp };
})();"#;

/// The engine needs about 25 MB with every figure built.
const MEMORY: usize = 96 * 1024 * 1024;
/// A first frame takes about a tenth of a second on a fast computer. Anything
/// this long has run away.
const LONGEST: Duration = Duration::from_secs(10);

/// What one frame is asked for with.
#[derive(serde::Serialize)]
pub struct Ask<'a> {
    pub key: &'a str,
    pub figure: &'a str,
    /// Milliseconds, for easing from one state into the next.
    pub now: f64,
    /// Seconds, the animation's own clock.
    pub time: f64,
    pub state: &'a str,
    pub mood: &'a str,
    pub still: bool,
    pub size: f64,
    pub colour: &'a str,
    /// Whether the body as a surface is wanted too.
    pub fluffy: bool,
    /// Every outline the frame names, not only those of no frame before it.
    pub all: bool,
}

pub struct Script {
    context: Context,
    deadline: Arc<Mutex<Instant>>,
    figures: Vec<String>,
}

/// What the script said when it threw. Figures and states are all it is given,
/// so there is nothing private in it.
fn failed(ctx: &Ctx<'_>, error: rquickjs::Error) -> String {
    if matches!(error, rquickjs::Error::Exception) {
        let thrown = ctx.catch();
        if let Some(exception) = thrown.as_exception() {
            return exception.to_string();
        }
        return format!("{thrown:?}");
    }
    error.to_string()
}

impl Script {
    pub fn load() -> Result<Self, String> {
        Self::over(SCRIPT, MEMORY)
    }

    fn over(script: &str, memory: usize) -> Result<Self, String> {
        let runtime = Runtime::new().map_err(|error| error.to_string())?;
        runtime.set_memory_limit(memory);
        let deadline = Arc::new(Mutex::new(Instant::now() + LONGEST));
        let until = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || {
            Instant::now() > *until.lock().unwrap_or_else(PoisonError::into_inner)
        })));
        let context = Context::full(&runtime).map_err(|error| error.to_string())?;
        let figures = context.with(|ctx| {
            let load = || -> rquickjs::Result<String> {
                ctx.eval::<(), _>(script)?;
                ctx.eval::<(), _>(GLUE)?;
                let host: Object = ctx.globals().get("PulseAvatars")?;
                let load: Function = host.get("load")?;
                load.call((GALLERY,))
            };
            load().map_err(|error| failed(&ctx, error))
        })?;
        Ok(Self {
            context,
            deadline,
            figures: serde_json::from_str(&figures).map_err(|error| error.to_string())?,
        })
    }

    /// The ids of every figure that passed the original's own validation.
    pub fn figures(&self) -> &[String] {
        &self.figures
    }

    /// One frame as the script's JSON.
    pub fn frame(&self, ask: &Ask<'_>) -> Result<String, String> {
        let ask = serde_json::to_string(ask).map_err(|error| error.to_string())?;
        self.call("frame", ask)
            .and_then(|frame| frame.ok_or_else(|| "no such figure".to_owned()))
    }

    /// The original's `buildMesh` for a figure's volume, copied out. It takes
    /// about a second.
    pub fn mesh(&self, figure: &str) -> Result<Raw, String> {
        self.raw("mesh", figure.to_owned())
    }

    /// The same for the capsule of a dot or a bar, `aspect` high to its width.
    pub fn mark_mesh(&self, aspect: f64) -> Result<Raw, String> {
        self.raw("markMesh", aspect)
    }

    /// The original's `dyeRamp` for a colour: what a coat's exposure looks
    /// like, texel by texel.
    pub fn ramp(&self, [r, g, b]: [u8; 3]) -> Result<Vec<[f32; 4]>, String> {
        let colour = u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
        self.with(|host| {
            let ramp: Function = host.get("ramp")?;
            let texels: TypedArray<u8> = ramp.call((colour,))?;
            let bytes: &[u8] = texels.as_ref();
            Ok(bytes
                .chunks_exact(4)
                .map(|texel| std::array::from_fn(|at| f32::from(texel[at]) / 255.0))
                .collect())
        })
    }

    fn raw<A: for<'js> rquickjs::IntoJs<'js>>(
        &self,
        name: &str,
        argument: A,
    ) -> Result<Raw, String> {
        self.with(|host| {
            let build: Function = host.get(name)?;
            let mesh: Object = build.call((argument,))?;
            let floats = |key: &str| -> rquickjs::Result<Vec<f32>> {
                let array: TypedArray<f32> = mesh.get(key)?;
                let values: &[f32] = array.as_ref();
                Ok(values.to_vec())
            };
            let indices: TypedArray<u32> = mesh.get("indices")?;
            let indices: &[u32] = indices.as_ref();
            let bounds: Vec<f64> = mesh.get("bounds")?;
            let eye_z: Vec<f64> = mesh.get("eyeZ")?;
            Ok(Raw {
                vertices: floats("vertices")?,
                indices: indices.to_vec(),
                roots: floats("roots")?,
                bounds: std::array::from_fn(|at| bounds.get(at).copied().unwrap_or(f64::NAN)),
                half_depth: mesh.get("halfDepth")?,
                eye_z: std::array::from_fn(|at| eye_z.get(at).copied().unwrap_or(0.0)),
            })
        })
    }

    fn with<T>(&self, run: impl FnOnce(Object<'_>) -> rquickjs::Result<T>) -> Result<T, String> {
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now() + LONGEST;
        self.context.with(|ctx| {
            ctx.globals()
                .get("PulseAvatars")
                .and_then(run)
                .map_err(|error| failed(&ctx, error))
        })
    }

    pub fn forget(&self, key: &str) {
        let _ = self.call("forget", key.to_owned());
    }

    fn call(&self, name: &str, argument: String) -> Result<Option<String>, String> {
        self.with(|host| {
            let function: Function = host.get(name)?;
            function.call((argument,))
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::rules::AUTOMATIC;

    #[test]
    fn every_figure_offered_is_one_the_script_draws() {
        let script = Script::load().unwrap();
        let mut known: Vec<&str> = script.figures().iter().map(String::as_str).collect();
        let mut offered = AUTOMATIC.to_vec();
        known.sort_unstable();
        offered.sort_unstable();
        assert_eq!(known, offered);
    }

    #[test]
    fn a_script_that_fails_says_so_rather_than_drawing() {
        assert!(Script::over("throw new Error('broken')", MEMORY).is_err());
        assert!(Script::over("var OpenBotAvatar = {", MEMORY).is_err());
    }

    #[test]
    fn memory_is_limited() {
        let hungry = "var a = []; for (;;) a.push(new Array(100000).fill(1));";
        assert!(Script::over(hungry, 8 * 1024 * 1024).is_err());
    }
}
