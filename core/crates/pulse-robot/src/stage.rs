//! Asks for frames on a thread of its own, at the Mac's rates, and only for the
//! robots that are on view (`RobotMarkView.play`). The window never waits for a
//! frame: it paints what it was last given.
use crate::{
    drawing::{self, Dress, Frame, Outlines, Paths},
    rules::{Gesture, Role},
    script::{Ask, Script},
    wardrobe::{Coat, Wardrobe},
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

/// Given the frames of one moment as JSON, `{"robot":[...]}`, on the stage's
/// thread.
pub type Sink = Arc<dyn Fn(&str) + Send + Sync>;

/// The moments a frame can be due at. Every rate is made of whole ones, so that
/// the robots of a rail move together: the window is transparent, which means
/// that Windows is handed all of it again for each change in it.
const TICK: Duration = Duration::from_nanos(1_000_000_000 / 30);

/// Thirty frames a second while the figure is busy, fifteen for the calm
/// states, whose motion is a slow breath, as on the Mac. A coat is drawn on the
/// processor, so a fluffy figure gets fifteen and ten.
/// `slow` is a computer without a graphics processor, which paints every frame
/// on the ordinary one: it waits a tick longer.
fn interval(state: &str, fluffy: bool, slow: bool) -> Duration {
    let busy = matches!(state, "working" | "thinking" | "done");
    let ticks = match (busy, fluffy) {
        (true, false) => 1,
        (true, true) | (false, false) => 2,
        (false, true) => 3,
    };
    TICK * (ticks + u32::from(slow))
}

/// The next moment of this interval after `now`. What was missed is not made up.
fn next_due(started: Instant, now: Instant, interval: Duration) -> Instant {
    let gone = now.saturating_duration_since(started).as_nanos() / interval.as_nanos();
    started + interval * u32::try_from(gone + 1).unwrap_or(u32::MAX)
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
    fluffy: bool,
}

#[derive(Default)]
struct Drawn {
    /// The gesture last seen, so that one that stays true plays once.
    seen: Option<Gesture>,
    playing: Option<(Gesture, Instant)>,
    due: Option<Instant>,
    made: Option<Made>,
    /// The last frame sent: the same one again would only be painted again.
    sent: String,
    coat: Coat,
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
    slow: bool,
    /// Pixels a point of the rail, which a coat is drawn at.
    scale: f64,
    drawn: HashMap<String, Drawn>,
    outlines: Outlines,
    paths: Paths,
    /// Only while some robot is fluffy.
    wardrobe: Option<Wardrobe>,
    script: Option<Script>,
    /// It failed once, and is not asked again.
    broken: bool,
}

/// Which robots the window is showing, none while the rail is hidden, tucked
/// into the edge or covered, and how.
#[derive(Clone, Debug)]
pub struct OnView {
    pub ids: Vec<String>,
    /// Windows has animations switched off: each is one still picture.
    pub still: bool,
    /// There is no graphics processor to paint with.
    pub slow: bool,
    /// Screen pixels a point of the rail, which a coat is drawn at.
    pub scale: f64,
}

impl Default for OnView {
    fn default() -> Self {
        Self {
            ids: Vec::new(),
            still: false,
            slow: false,
            scale: 1.0,
        }
    }
}

const GONE: &str = r#"{"robot":[{"gone":true}]}"#;

impl Play {
    fn new(started: Instant) -> Self {
        Self {
            started,
            roles: Vec::new(),
            view: HashSet::new(),
            still: false,
            slow: false,
            scale: 1.0,
            outlines: Outlines::default(),
            drawn: HashMap::new(),
            paths: Paths::default(),
            wardrobe: None,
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
        if self.roles.iter().all(|role| !role.fluffy) {
            self.wardrobe = None;
        }
    }

    fn view(&mut self, on: OnView) {
        let OnView {
            ids,
            still,
            slow,
            scale,
        } = on;
        self.view = ids.into_iter().collect();
        self.still = still;
        self.slow = slow;
        self.scale = scale;
        // The window may have nothing kept for them any more.
        for drawn in self.drawn.values_mut() {
            drawn.due = None;
            drawn.made = None;
            drawn.sent.clear();
            drawn.coat.forget();
        }
        if let Some(wardrobe) = &mut self.wardrobe {
            wardrobe.forget_sent();
        }
    }

    /// Makes what is due, and says when there is next something to do.
    fn step(&mut self, now: Instant, tell: &dyn Fn(&str)) -> Option<Instant> {
        if self.broken {
            return None;
        }
        let mut next: Option<Instant> = None;
        // A mesh that has come is put on at once, even on a still picture.
        if self.wardrobe.as_mut().is_some_and(Wardrobe::collect) {
            for role in self.roles.iter().filter(|role| role.fluffy) {
                if let Some(drawn) = self.drawn.get_mut(&role.id) {
                    drawn.due = None;
                    drawn.made = None;
                }
            }
        }
        let mut frames: Vec<String> = Vec::new();
        let mut fresh = false;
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
                fluffy: role.fluffy,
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
                        fluffy: role.fluffy,
                        all: self.outlines.all(),
                    })
                    .and_then(|json| Frame::parse(&json, &mut self.outlines))
                    .and_then(|frame| {
                        // The window forgets its images with its paths.
                        if self.paths.turn() {
                            fresh = true;
                            drawn.coat.forget();
                            if let Some(wardrobe) = &mut self.wardrobe {
                                wardrobe.forget_sent();
                            }
                        }
                        let (dress, images) = if role.fluffy {
                            let wardrobe = self.wardrobe.get_or_insert_with(Wardrobe::new);
                            // Pixels a unit of the figure's 0 0 100 100 box.
                            let scale = role.size / 100.0 * self.scale;
                            let dress =
                                wardrobe.dress(script, role, &frame, scale, &mut drawn.coat);
                            (dress, wardrobe.take_images())
                        } else {
                            (Dress::default(), Vec::new())
                        };
                        let mut drawing = drawing::read(
                            &role.id,
                            &frame,
                            &dress,
                            &role.body,
                            role.eyes,
                            (role.size, role.room),
                            &mut self.paths,
                        );
                        drawing.images = images;
                        serde_json::to_string(&drawing).map_err(|error| error.to_string())
                    });
                match frame {
                    Ok(frame) if frame == drawn.sent => {}
                    Ok(frame) => {
                        drawn.sent.clone_from(&frame);
                        frames.push(frame);
                    }
                    Err(error) => {
                        eprintln!("Pulse: Open Bot Avatar failed: {error}");
                        self.broken = true;
                        self.script = None;
                        tell(GONE);
                        return None;
                    }
                }
                drawn.made = Some(wanted);
                drawn.due = Some(next_due(
                    self.started,
                    now,
                    interval(state, role.fluffy, self.slow),
                ));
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
        // The window has let go of what the others last showed.
        if fresh {
            for drawn in self.drawn.values_mut() {
                drawn.sent.clear();
                drawn.made = None;
            }
        }
        if !frames.is_empty() {
            tell(&format!("{{\"robot\":[{}]}}", frames.join(",")));
        }
        if self.wardrobe.as_ref().is_some_and(Wardrobe::waiting) {
            next = next
                .into_iter()
                .chain([now + Duration::from_millis(100)])
                .min();
        }
        next
    }
}

enum Word {
    Cast(Vec<Role>),
    View(OnView),
}

struct Running {
    words: mpsc::Sender<Word>,
    thread: JoinHandle<()>,
}

/// The stage starts no thread and loads no script until there is a robot.
pub struct Stage {
    sink: Sink,
    cast: Vec<Role>,
    view: OnView,
    running: Option<Running>,
}

impl Stage {
    pub fn new(sink: Sink) -> Self {
        Self {
            sink,
            cast: Vec::new(),
            view: OnView::default(),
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
    pub fn view(&mut self, on: OnView) {
        self.view = on.clone();
        if let Some(running) = &self.running {
            let _ = running.words.send(Word::View(on));
        }
    }

    fn start(&mut self) {
        let (words, heard) = mpsc::channel::<Word>();
        let sink = self.sink.clone();
        let _ = words.send(Word::View(self.view.clone()));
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
                        Word::View(on) => play.view(on),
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
            fluffy: false,
        }
    }

    fn on(ids: Vec<String>, still: bool, scale: f64) -> OnView {
        OnView {
            ids,
            still,
            slow: false,
            scale,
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

    fn frames(said: &[String]) -> usize {
        said.iter()
            .map(|said| said.matches(r#"{"id":"#).count())
            .sum()
    }

    #[test]
    fn nothing_is_made_for_a_robot_nobody_sees() {
        let now = Instant::now();
        let mut play = Play::new(now);
        play.cast(vec![role(Mood::Working, None)], now);
        assert_eq!(step(&mut play, now), (vec![], None));
        assert!(play.script.is_none());
        play.view(on(vec!["other".into()], false, 1.0));
        assert_eq!(step(&mut play, now), (vec![], None));
    }

    #[test]
    fn busy_moods_run_at_thirty_frames_and_calm_ones_at_fifteen() {
        let now = Instant::now();
        let mut play = Play::new(now);
        play.view(on(vec!["codex".into()], false, 1.0));
        play.cast(vec![role(Mood::Working, None)], now);
        let (said, next) = step(&mut play, now);
        assert_eq!(said.len(), 1);
        assert!(
            said[0].starts_with(r#"{"robot":[{"id":"codex""#),
            "{}",
            said[0]
        );
        assert_eq!(next, Some(now + TICK));
        play.cast(vec![role(Mood::Idle, None)], now);
        assert_eq!(step(&mut play, now).1, Some(now + TICK * 2));
        // A tick longer each without a graphics processor.
        play.view(OnView {
            slow: true,
            ..on(vec!["codex".into()], false, 1.0)
        });
        assert_eq!(step(&mut play, now).1, Some(now + TICK * 3));
    }

    /// However the robots came in, the window has one change to show a tick.
    #[test]
    fn a_rail_of_robots_moves_together() {
        let start = Instant::now();
        let mut play = Play::new(start);
        let moods = [Mood::Working, Mood::Idle, Mood::Working, Mood::Idle];
        let roles: Vec<Role> = ["mug", "cat", "egg", "star"]
            .into_iter()
            .zip(moods)
            .map(|(figure, mood)| Role {
                id: figure.into(),
                figure,
                ..role(mood, None)
            })
            .collect();
        play.view(on(
            roles.iter().map(|role| role.id.clone()).collect(),
            false,
            1.0,
        ));
        for count in 1..=roles.len() {
            play.cast(
                roles[..count].to_vec(),
                start + Duration::from_millis(7) * count as u32,
            );
            step(&mut play, start + Duration::from_millis(7) * count as u32);
        }
        let mut now = start + Duration::from_millis(28);
        let (mut told, mut made) = (0, 0);
        while now < start + Duration::from_secs(1) {
            let (said, next) = step(&mut play, now);
            told += said.len();
            made += frames(&said);
            now = next.unwrap();
        }
        assert!((28..=30).contains(&told), "{told} messages in a second");
        // Two at thirty and two at fifteen.
        assert!((85..=92).contains(&made), "{made} frames in a second");
    }

    #[test]
    fn a_still_picture_is_made_once_and_again_after_a_gesture() {
        let now = Instant::now();
        let mut play = Play::new(now);
        play.view(on(vec!["codex".into()], true, 1.0));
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
    fn a_fluffy_robot_is_flat_until_its_coat_is_built() {
        let start = Instant::now();
        let mut play = Play::new(start);
        play.view(on(vec!["codex".into()], true, 2.0));
        play.cast(vec![role(Mood::Idle, None)], start);
        assert_eq!(step(&mut play, start).0.len(), 1);
        play.cast(
            vec![Role {
                fluffy: true,
                ..role(Mood::Idle, None)
            }],
            start,
        );
        let (said, mut next) = step(&mut play, start);
        assert!(said[0].contains(r#""fill""#) && !said[0].contains("images"));
        // Still, and woken until the mesh has come.
        let mut now = start;
        let coated = loop {
            std::thread::sleep(Duration::from_millis(20));
            now = next.unwrap().max(now);
            assert!(now < start + Duration::from_secs(600));
            let (said, then) = step(&mut play, now);
            next = then;
            if let Some(said) = said.into_iter().next() {
                break said;
            }
        };
        assert!(coated.contains(r#""images":[[1,"#), "{coated}");
        assert!(coated.contains(r#""i":1"#));
        assert_eq!(next, None);
        play.cast(vec![role(Mood::Idle, None)], now);
        assert!(play.wardrobe.is_none());
    }

    #[test]
    fn frames_come_through_the_thread_and_it_ends() {
        let (said, heard) = mpsc::channel::<String>();
        let mut stage = Stage::new(Arc::new(move |text: &str| {
            let _ = said.send(text.to_owned());
        }));
        stage.view(on(vec!["codex".into()], false, 1.0));
        stage.cast(vec![role(Mood::Spent, None)]);
        let frame = heard.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(frame.contains(r#""paths":[["#), "{frame}");
        drop(stage);
    }

    /// What the docs say a rail of fluffy rings costs: the same eight figures
    /// as the Mac's `fluffyCost`, at 200 %. `cargo test --release -p
    /// pulse-robot -- --ignored --nocapture rail`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn rail_measure() {
        for count in [1, 8] {
            for (name, mood) in [("idle", Mood::Idle), ("working", Mood::Working)] {
                let roles: Vec<Role> = crate::rules::AUTOMATIC[..count]
                    .iter()
                    .map(|figure| Role {
                        id: (*figure).into(),
                        figure,
                        fluffy: true,
                        ..role(mood, None)
                    })
                    .collect();
                let start = Instant::now();
                let mut play = Play::new(start);
                play.view(on(
                    roles.iter().map(|role| role.id.clone()).collect(),
                    false,
                    2.0,
                ));
                play.cast(roles, start);
                let mut now = start;
                // Until every coat is on.
                loop {
                    let (said, _) = step(&mut play, now);
                    now += Duration::from_millis(100);
                    let waiting = play.wardrobe.as_ref().is_none_or(Wardrobe::waiting);
                    if !waiting && frames(&said) == count {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                let dressed = start.elapsed();
                // Ten seconds of the stage's own clock, as fast as it can go.
                let (from, work) = (now, Instant::now());
                let mut bytes = 0;
                let mut made = 0;
                while now < from + Duration::from_secs(10) {
                    let (said, next) = step(&mut play, now);
                    made += frames(&said);
                    bytes += said.iter().map(String::len).sum::<usize>();
                    now = next.unwrap();
                }
                let spent = work.elapsed().as_secs_f64();
                println!(
                    "{count} {name}: dressed after {dressed:.1?}; {:.2} ms a frame a ring, \
                     {:.0} % of a core, {:.0} KB/s handed over",
                    spent * 1000.0 / made as f64,
                    spent * 10.0,
                    bytes as f64 / 10_000.0
                );
            }
        }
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
        let (mut paths, mut outlines) = (Paths::default(), Outlines::default());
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
                        fluffy: false,
                        all: outlines.all(),
                    })
                    .unwrap();
                let frame = Frame::parse(&json, &mut outlines).unwrap();
                paths.turn();
                let drawing = drawing::read(
                    figure,
                    &frame,
                    &Dress::default(),
                    "#4285f4",
                    "#151515",
                    (27.0, 28.0),
                    &mut paths,
                );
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
