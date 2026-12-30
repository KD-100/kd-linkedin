//! Opens LinkedIn's pages, by way of the program in `window.rs`.
use crate::place;
use crate::store::{Store, lock};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Notify, oneshot};
use tokio::time::Instant;

/// Agents get one page at a time, this far apart, and so many in a day. Reading
/// faster than a person would is hard on LinkedIn and risky for the account.
const APART: Duration = Duration::from_secs(4);
const PER_DAY: u32 = 150;
/// Without use, the hidden page is closed after this.
const IDLE: Duration = Duration::from_secs(600);

pub struct Page {
    pub url: String,
    pub title: String,
    pub text: String,
    /// Path and words of the links on it
    pub links: Vec<(String, String)>,
}

/// The one page being read, and who wants it
type Waiting = Arc<Mutex<Option<(u64, oneshot::Sender<Value>)>>>;

struct Pages {
    _child: Child,
    stdin: ChildStdin,
    waiting: Waiting,
    ended: Arc<AtomicBool>,
    used: Instant,
}

pub struct Web {
    store: Arc<Store>,
    pages: tokio::sync::Mutex<Option<Pages>>,
    /// Held while a page is read, with the time the last one was opened
    turn: tokio::sync::Mutex<Option<Instant>>,
    next: AtomicU64,
    showing: Arc<AtomicBool>,
    /// The user's window got somewhere that needs a sign-in
    pub arrived: Arc<Notify>,
}

impl Web {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store, pages: Default::default(), turn: Default::default(), next: 1.into(), showing: Default::default(), arrived: Default::default() }
    }

    fn start(&self) -> Result<Pages> {
        let mut child = Command::new(std::env::current_exe()?)
            .args(["window", &self.store.window()?])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else { bail!("LinkedIn's page didn't start") };
        let waiting: Waiting = Default::default();
        let ended: Arc<AtomicBool> = Default::default();
        let (answers, over, showing, store, arrived) = (waiting.clone(), ended.clone(), self.showing.clone(), self.store.clone(), self.arrived.clone());
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                if let Some(open) = v["window"].as_bool() {
                    showing.store(open, Ordering::Relaxed);
                    store.changed();
                } else if let Some(url) = v["at"].as_str() {
                    if place::ours(url) && place::gate(url).is_none() && !store.get().signed_in {
                        arrived.notify_one();
                    }
                } else {
                    let mut waiting = lock(&answers);
                    if waiting.as_ref().is_some_and(|(id, _)| v["id"] == *id)
                        && let Some((_, answer)) = waiting.take()
                    {
                        let _ = answer.send(v);
                    }
                }
            }
            over.store(true, Ordering::Relaxed);
            showing.store(false, Ordering::Relaxed);
            lock(&answers).take();
            store.changed();
        });
        Ok(Pages { _child: child, stdin, waiting, ended, used: Instant::now() })
    }

    async fn tell(&self, v: Value, answer: Option<(u64, oneshot::Sender<Value>)>) -> Result<()> {
        let mut pages = self.pages.lock().await;
        if pages.as_ref().is_some_and(|p| p.ended.load(Ordering::Relaxed)) {
            *pages = None;
        }
        if pages.is_none() {
            *pages = Some(self.start()?);
        }
        let p = pages.as_mut().context("LinkedIn's page didn't start")?;
        p.used = Instant::now();
        if answer.is_some() {
            *lock(&p.waiting) = answer;
        }
        if p.stdin.write_all(format!("{v}\n").as_bytes()).await.is_err() || p.stdin.flush().await.is_err() {
            *pages = None;
            bail!("LinkedIn's page closed. Try again.");
        }
        Ok(())
    }

    /// Opens a page out of sight and returns what it shows.
    async fn open(&self, url: &str, scroll: u64) -> Result<Page> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (answer, heard) = oneshot::channel();
        self.tell(json!({ "do": "read", "id": id, "url": url, "scroll": scroll }), Some((id, answer))).await?;
        let v = match tokio::time::timeout(Duration::from_secs(35 + 8 * scroll), heard).await {
            Ok(Ok(v)) => v,
            Ok(Err(_)) => bail!("LinkedIn's page closed. Try again."),
            Err(_) => bail!("LinkedIn's page didn't open in time. Is this computer online?"),
        };
        if let Some(e) = v["failed"].as_str() {
            bail!("The page couldn't be read: {e}");
        }
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let at = s("url");
        if !place::ours(&at) {
            bail!("LinkedIn led to another site, so nothing was read");
        }
        if let Some(why) = place::gate(&at) {
            self.store.signed_out()?;
            bail!("{why}");
        }
        let links = v["links"].as_array().into_iter().flatten().filter_map(|l| Some((l[0].as_str()?.to_string(), l[1].as_str()?.to_string()))).collect();
        Ok(Page { url: at, title: s("title"), text: s("text"), links })
    }

    /// A page for an agent, in its turn.
    pub async fn read(&self, url: &str, scroll: u64) -> Result<Page> {
        let mut last = self.turn.lock().await;
        // The user may have closed LinkedIn to agents while this one waited.
        if !self.store.get().may_read() {
            bail!("The user has closed LinkedIn to agents.");
        }
        self.store.count(PER_DAY)?;
        if let Some(t) = *last {
            tokio::time::sleep_until(t + APART).await;
        }
        let page = self.open(url, scroll).await;
        *last = Some(Instant::now());
        page
    }

    /// Finds out who is signed in, from the address their own profile leads to.
    pub async fn who(&self) -> Result<()> {
        let mut last = self.turn.lock().await;
        let page = self.open(&format!("{}in/me/", place::base()), 0).await;
        *last = Some(Instant::now());
        let page = page?;
        let slug = place::slug(&page.url).context("LinkedIn didn't say whose sign-in this is. Try “Look again”.")?;
        self.store.signed_in(&slug, &name(&page.title).unwrap_or(slug.clone()))
    }

    // ── The window ────────────────────────────────────────────────
    pub fn showing(&self) -> bool {
        self.showing.load(Ordering::Relaxed)
    }
    pub async fn show(&self, url: Option<&str>) -> Result<()> {
        self.tell(json!({ "do": "show", "url": url }), None).await
    }
    /// Closes the hidden page when nobody has used it for a while.
    pub async fn rest(&self) {
        let mut pages = self.pages.lock().await;
        if !self.showing() && pages.as_ref().is_some_and(|p| p.used.elapsed() > IDLE && lock(&p.waiting).is_none()) {
            *pages = None;
        }
    }
    pub async fn stop(&self) {
        *self.pages.lock().await = None;
    }
    /// Deletes the sign-in from this computer.
    pub async fn forget(&self) -> Result<()> {
        let mut pages = self.pages.lock().await;
        *pages = None;
        // WebKit needs a moment to let go of it.
        for _ in 0..5 {
            tokio::time::sleep(Duration::from_millis(700)).await;
            let done = Command::new(std::env::current_exe()?).args(["forget", &self.store.window()?]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().await?;
            if done.success() {
                return self.store.clear();
            }
        }
        bail!("The sign-in couldn't be deleted. Sign out in the LinkedIn window instead.")
    }
}

/// "(3) Ann Lee | LinkedIn" is Ann Lee's profile.
fn name(title: &str) -> Option<String> {
    let title = title.split(" | ").next()?.trim();
    let title = title.strip_prefix('(').and_then(|t| t.split_once(") ")).filter(|(n, _)| n.trim_end_matches('+').parse::<u32>().is_ok()).map_or(title, |(_, t)| t);
    Some(title.trim().chars().take(60).collect::<String>()).filter(|t| !t.is_empty() && t != "LinkedIn")
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        assert_eq!(super::name("(3) Ann Lee | LinkedIn").as_deref(), Some("Ann Lee"));
        assert_eq!(super::name("Ann (Bo) Lee | LinkedIn").as_deref(), Some("Ann (Bo) Lee"));
        assert_eq!(super::name("LinkedIn"), None);
    }
}
