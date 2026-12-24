//! The `User-Agent` a browser sends, for a site that turns a session away
//! unless it comes with the browser it was signed in with (WorkBuddy). As on
//! the Mac (`BrowserUserAgent.swift`) it is put together from the version, since
//! no browser writes it down; Windows' part of it is frozen in all three.
use super::{Browser, Browsers};

impl Browsers<'_> {
    /// Those to try, the likeliest first. Empty for a browser that sends
    /// Chrome's with a version its own does not give.
    pub fn user_agents(&self, browser: Browser) -> Vec<String> {
        match browser {
            Browser::Brave | Browser::Vivaldi => Vec::new(),
            Browser::Firefox => {
                let mut majors: Vec<u32> = self
                    .profiles(browser)
                    .iter()
                    .filter_map(|profile| {
                        let text = std::fs::read_to_string(profile.join("compatibility.ini"));
                        text.ok()?
                            .lines()
                            .find_map(|line| major(line.strip_prefix("LastVersion=")?))
                    })
                    .collect();
                majors.sort_unstable_by(|a, b| b.cmp(a));
                majors.dedup();
                majors.into_iter().map(firefox).collect()
            }
            Browser::Chrome | Browser::Edge => {
                // What last ran with these profiles; the one before it may
                // still be running after an update.
                let version = self
                    .user_data(browser)
                    .and_then(|folder| std::fs::read_to_string(folder.join("Last Version")).ok())
                    .and_then(|text| major(&text));
                version
                    .into_iter()
                    .flat_map(|major| [major, major.saturating_sub(1)])
                    .filter(|major| *major > 0)
                    .map(|major| match browser {
                        Browser::Edge => format!("{} Edg/{major}.0.0.0", chrome(major)),
                        _ => chrome(major),
                    })
                    .collect()
            }
        }
    }
}

/// Only a number goes into the header.
fn major(version: &str) -> Option<u32> {
    version.trim().split('.').next()?.parse().ok()
}

fn firefox(major: u32) -> String {
    format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:{major}.0) Gecko/20100101 Firefox/{major}.0"
    )
}

fn chrome(major: u32) -> String {
    format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36"
    )
}
