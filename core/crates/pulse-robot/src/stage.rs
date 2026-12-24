//! Asks for frames on a thread of its own, at the Mac's rates, and only for the
//! robots that are on view (`RobotMarkView.play`). The window never waits for a
//! frame: it paints what it was last given.
use crate::{
    drawing::{self, Paths},
    rules::{Gesture, Role},
    script::{Ask, Script},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Given each frame as JSON, `{"robot":{...}}`, on the stage's thread.
pub type Sink = Arc<dyn Fn(&str) + Send + Sync>;

/// Thirty frames a second while the figure is busy, fifteen for the calm
/// states, whose motion is a slow breath.
fn interval(state: &str) -> Duration {
    match state {
        "working" | "thinking" | "done" => Duration::from_nanos(1_000_000_000 / 30),
        _ => Duration::from_nanos(1_000_000_000 / 15),
    }
}

/// What a still picture was made of: another is made only when it differs.
#[derive(PartialEq)]
struct Made {
    figure: &'static str,
    state: &'static str,
    happy: bool,
    body: String,
    size: f64,
    room: f64,
}

#[derive(Default)]
struct Drawn {
    /// The gesture last seen, so that one that stays true plays once.
    seen: Option<Gesture>,
    playing: Option<(Gesture, Instant)>,
    due: Option<Instant>,
    made: Option<Made>,
}

impl Drawn {
    fn now(&self, role: &Role, now: Instant) -> (&'static str, bool) {
        let playing = self.playing.filter(|(_, until)| now < *until);
        let state = match playing {
            Some((Gesture::Cheer, _)) => "done",
            _ => role.mood.state(),
        };
        (state, playing.is_some())
    }
}

/// Who is drawn and when. Apart from the thread, so that it can be tested with
/// a clock of its own.
struct Play {
    started: Instant,
    roles: Vec<Role>,
    view: HashSet<String>,
    still: bool,
    drawn: HashMap<String, Drawn>,
    paths: Paths,
    script: Option<Script>,
    /// It failed once, and is not asked again.
    broken: bool,
}

const GONE: &str = r#"{"robot":{"gone":true}}"#;

impl Play {
    fn new(started: Instant) -> Self {
        Self {
            started,
            roles: Vec::new(),
            view: HashSet::new(),
            still: false,
            drawn: HashMap::new(),
            paths: Paths::default(),
            script: None,
            broken: false,
        }
    }

    fn cast(&mut self, roles: Vec<Role>, now: Instant) {
        for gone in self
            .roles
            .iter()
            .filter(|old| roles.iter().all(|role| role.id != old.id))
        {
            self.drawn.remove(&gone.id);
            if let Some(script) = &self.script {
                script.forget(&gone.id);
            }
        }
        for role in &roles {
            let drawn = self.drawn.entry(role.id.clone()).or_default();
            if role.gesture != drawn.seen {
                drawn.seen = role.gesture;
                if let Some(gesture) = role.gesture {
                    drawn.playing =
                        Some((gesture, now + Duration::from_secs_f64(gesture.duration())));
                }
            }
            // A change is seen at once, not at the end of a calm interval.
            let old = self.roles.iter().find(|old| old.id == role.id);
            if old != Some(role) {
                drawn.due = None;
            }
        }
        self.roles = roles;
    }

    fn view(&mut self, ids: Vec<String>, still: bool) {
        self.view = ids.into_iter().collect();
        self.still = still;
        // The window may have nothing kept for them any more.
        for drawn in self.drawn.values_mut() {
            drawn.due = None;
            drawn.made = None;
        }
    }

    /// Makes what is due, and says when there is next something to do.
    fn step(&mut self, now: Instant, tell: &dyn Fn(&str)) -> Option<Instant> {
        if self.broken {
            return None;
        }
        let mut next: Option<Instant> = None;
        for role in &self.roles {
            if !self.view.contains(&role.id) {
                continue;
            }
            let drawn = self.drawn.entry(role.id.clone()).or_default();
            let (state, happy) = drawn.now(role, now);
            let wanted = Made {
                figure: role.figure,
                state,
                happy,
                body: role.body.clone(),
                size: role.size,
                room: role.room,
            };
            let due = if self.still {
                drawn.made.as_ref() != Some(&wanted)
            } else {
                drawn.due.is_none_or(|due| now >= due)
            };
            if due {
                let script = match &self.script {
                    Some(script) => script,
                    None => match Script::load() {
                        Ok(script) => self.script.insert(script),
                        Err(error) => {
                            eprintln!("Pulse: Open Bot Avatar failed: {error}");
                            self.broken = true;
                            tell(GONE);
                            return None;
                        }
                    },
                };
                let elapsed = now.saturating_duration_since(self.started).as_secs_f64();
                let frame = script
                    .frame(&Ask {
                        key: &role.id,
                        figure: role.figure,
                        now: elapsed * 1000.0,
                        time: elapsed + role.phase,
                        state,
                        mood: if happy { "happy" } else { "neutral" },
                        still: self.still,
                        size: role.size,
                        colour: &role.body,
                    })
                    .and_then(|json| {
                        let fit = (role.size, role.room);
                        drawing::read(&role.id, &json, &role.body, role.eyes, fit, &mut self.paths)
                    })
                    .and_then(|drawing| {
                        serde_json::to_string(&drawing).map_err(|error| error.to_string())
                    });
                match frame {
                    Ok(frame) => tell(&format!("{{\"robot\":{frame}}}")),
                    Err(error) => {
                        eprintln!("Pulse: Open Bot Avatar failed: {error}");
                        self.broken = true;
                        self.script = None;
                        tell(GONE);
                        return None;
                    }
                }
                drawn.made = Some(wanted);
                // From when it was due, so that the rate holds; from now when
                // it has fallen behind, so that frames are not made up.
                let step = interval(state);
                drawn.due = Some(
                    drawn
                        .due
                        .map(|due| due + step)
                        .filter(|due| *due > now)
                        .unwrap_or(now + step),
                );
            }
            // A still picture of a cheer or a nod gives way to the mood's own.
            let wake = if self.still {
                drawn
                    .playing
                    .map(|(_, until)| until)
                    .filter(|until| *until > now)
            } else {
                drawn.due
            };
            next = next.into_iter().chain(wake).min();
        }
        next
    }
}

enum Word {
    Cast(Vec<Role>),
    View(Vec<String>, bool),
}

struct Running {
    words: mpsc::Sender<Word>,
    thread: JoinHandle<()>,
}

/// The stage starts no thread and loads no script until there is a robot.
pub struct Stage {
    sink: Sink,
    cast: Vec<Role>,
    view: (Vec<String>, bool),
    running: Option<Running>,
}

impl Stage {
    pub fn new(sink: Sink) -> Self {
        Self {
            sink,
            cast: Vec::new(),
            view: (Vec::new(), false),
            running: None,
        }
    }

    /// Who has a robot and what each shows. Cheap to call with the same again.
    pub fn cast(&mut self, roles: Vec<Role>) {
        if roles == self.cast {
            return;
        }
        self.cast = roles.clone();
        match &self.running {
            Some(running) => {
                let _ = running.words.send(Word::Cast(roles));
            }
            None => self.start(),
        }
    }

    /// Which of them the window is showing, none while the rail is hidden,
    /// tucked into the edge or covered; and whether it may move.
    pub fn view(&mut self, ids: Vec<String>, still: bool) {
        self.view = (ids.clone(), still);
        if let Some(running) = &self.running {
            let _ = running.words.send(Word::View(ids, still));
        }
    }

    fn start(&mut self) {
        let (words, heard) = mpsc::channel::<Word>();
        let sink = self.sink.clone();
        let _ = words.send(Word::View(self.view.0.clone(), self.view.1));
        let _ = words.send(Word::Cast(self.cast.clone()));
        let thread = std::thread::Builder::new()
            .name("pulse-robot".into())
            // The script's parser goes deep.
            .stack_size(4 * 1024 * 1024)
            .spawn(move || run(&heard, &sink));
        // Without the thread the icons stay, which is what an engine that
        // cannot run looks like.
        if let Ok(thread) = thread {
            self.running = Some(Running { words, thread });
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if let Some(Running { words, thread }) = self.running.take() {
            drop(words);
            let _ = thread.join();
        }
    }
}

fn run(words: &mpsc::Receiver<Word>, sink: &Sink) {
    let mut play = Play::new(Instant::now());
    let mut next = None;
    loop {
        let heard = match next {
            Some(at) => words.recv_timeout(Instant::saturating_duration_since(&at, Instant::now())),
            None => words.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match heard {
            Ok(word) => {
                for word in std::iter::once(word).chain(words.try_iter()) {
                    match word {
                        Word::Cast(roles) => play.cast(roles, Instant::now()),
                        Word::View(ids, still) => play.view(ids, still),
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        next = play.step(Instant::now(), sink.as_ref());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::rules::Mood;
    use std::sync::{Mutex, PoisonError};

    fn role(mood: Mood, gesture: Option<Gesture>) -> Role {
        Role {
            id: "codex".into(),
            figure: "mug",
            mood,
            gesture,
            body: "#4285f4".into(),
            eyes: "#151515",
            size: 27.0,
            room: 28.0,
            phase: 0.0,
        }
    }

    fn step(play: &mut Play, now: Instant) -> (Vec<String>, Option<Instant>) {
        let said = Mutex::new(Vec::new());
        let next = play.step(now, &|text: &str| {
            said.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(text.to_owned());
        });
        (said.into_inner().unwrap(), next)
    }

    #[test]
    fn nothing_is_made_for_a_robot_nobody_sees() {
        let now = Instant::now();
        let mut play = Play::new(now);
        play.cast(vec![role(Mood::Working, None)], now);
        assert_eq!(step(&mut play, now), (vec![], None));
        assert!(play.script.is_none());
        play.view(vec!["other".into()], false);
        assert_eq!(step(&mut play, now), (vec![], None));
    }

    #[test]
    fn busy_moods_run_at_thirty_frames_and_calm_ones_at_fifteen() {
        let now = Instant::now();
        let mut play = Play::new(now);
        play.view(vec!["codex".into()], false);
        play.cast(vec![role(Mood::Working, None)], now);
        let (said, next) = step(&mut play, now);
        assert_eq!(said.len(), 1);
        assert!(
            said[0].starts_with(r#"{"robot":{"id":"codex""#),
            "{}",
            said[0]
        );
        assert_eq!(next, Some(now + interval("working")));
        play.cast(vec![role(Mood::Idle, None)], now);
        assert_eq!(
            step(&mut play, now).1,
            Some(now + Duration::from_nanos(66_666_666))
        );
    }

    #[test]
    fn a_still_picture_is_made_once_and_again_after_a_gesture() {
        let now = Instant::now();
        let mut play = Play::new(now);
        play.view(vec!["codex".into()], true);
        play.cast(vec![role(Mood::Idle, Some(Gesture::Cheer))], now);
        let (said, next) = step(&mut play, now);
        let over = now + Duration::from_secs_f64(4.5);
        assert_eq!((said.len(), next), (1, Some(over)));
        assert_eq!(step(&mut play, now + Duration::from_secs(1)).0.len(), 0);
        // The fact stays true past the gesture, which does not play again.
        let (said, next) = step(&mut play, over);
        assert_eq!((said.len(), next), (1, None));
        play.cast(vec![role(Mood::Idle, Some(Gesture::Cheer))], over);
        assert_eq!(step(&mut play, over).0.len(), 0);
    }

    #[test]
    fn frames_come_through_the_thread_and_it_ends() {
        let (said, heard) = mpsc::channel::<String>();
        let mut stage = Stage::new(Arc::new(move |text: &str| {
            let _ = said.send(text.to_owned());
        }));
        stage.view(vec!["codex".into()], false);
        stage.cast(vec![role(Mood::Spent, None)]);
        let frame = heard.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(frame.contains(r#""paths":[["#), "{frame}");
        drop(stage);
    }

    /// What the docs say a frame costs. `cargo test --release -p pulse-robot
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn measure() {
        let start = Instant::now();
        let script = Script::load().unwrap();
        println!("loading the script: {:?}", start.elapsed());
        let (mut firsts, mut frames) = (Vec::new(), Vec::new());
        let mut paths = Paths::default();
        let states = ["idle", "working", "thinking", "waiting", "blocked", "done"];
        let mut bytes = 0;
        for figure in crate::rules::AUTOMATIC {
            for index in 0..=180 {
                let start = Instant::now();
                let json = script
                    .frame(&Ask {
                        key: figure,
                        figure,
                        now: f64::from(index) * 33.3,
                        time: f64::from(index) / 30.0,
                        state: states[(index as usize / 30) % states.len()],
                        mood: "neutral",
                        still: false,
                        size: 27.0,
                        colour: "#4285f4",
                    })
                    .unwrap();
                let fit = (27.0, 28.0);
                let drawing =
                    drawing::read(figure, &json, "#4285f4", "#151515", fit, &mut paths).unwrap();
                let text = serde_json::to_string(&drawing).unwrap();
                let took = start.elapsed().as_secs_f64() * 1000.0;
                if index == 0 {
                    firsts.push(took);
                } else {
                    bytes += text.len();
                    frames.push(took);
                }
            }
        }
        firsts.sort_by(f64::total_cmp);
        frames.sort_by(f64::total_cmp);
        println!(
            "first frame of a figure: {:.0} to {:.0} ms",
            firsts[0],
            firsts[firsts.len() - 1]
        );
        println!(
            "a frame after it: {:.2} ms in the middle, {:.2} ms for 99 of 100, {:.1} ms at most",
            frames[frames.len() / 2],
            frames[frames.len() * 99 / 100],
            frames[frames.len() - 1]
        );
        println!(
            "handed over: {} bytes a frame on average",
            bytes / frames.len()
        );
    }
}
