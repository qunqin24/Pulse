//! Open Bot Avatar's own renderer, run in QuickJS. The bundled script is the
//! file the Mac app ships, unchanged.
use rquickjs::{Context, Ctx, Function, Object, Runtime};
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

const SCRIPT: &str = include_str!("../../../../Sources/Pulse/Resources/open-bot-avatar.js");
const GALLERY: &str = include_str!("../../../../Sources/Pulse/Resources/open-bot-avatars.json");

/// What Pulse writes around it (the Mac's `glue`, without the fur): it keeps
/// the validated definitions and one animator a drawing, and returns each frame
/// as JSON.
const GLUE: &str = r#"var PulseAvatars = (function () {
  var OBA = OpenBotAvatar, defs = {}, order = [], animators = {};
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
    delete out.surface;
    return JSON.stringify(out);
  }
  function forget(key) { delete animators[key]; }
  return { load: load, frame: frame, forget: forget };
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

    pub fn forget(&self, key: &str) {
        let _ = self.call("forget", key.to_owned());
    }

    fn call(&self, name: &str, argument: String) -> Result<Option<String>, String> {
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now() + LONGEST;
        self.context.with(|ctx| {
            let run = || -> rquickjs::Result<Option<String>> {
                let host: Object = ctx.globals().get("PulseAvatars")?;
                let function: Function = host.get(name)?;
                function.call((argument,))
            };
            run().map_err(|error| failed(&ctx, error))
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
